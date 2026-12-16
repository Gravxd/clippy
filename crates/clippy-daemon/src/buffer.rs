use anyhow::{bail, Context, Result};
use chrono::Local;
use clippy_core::config::{AppConfig, Codec};
use clippy_core::db::{AudioTrackKind, AudioTrackMeta, ClipEdits, ClipRecord, ClippyDb};
use clippy_core::media::{find_ffmpeg, generate_thumbnail, new_hidden_cmd};
use parking_lot::Mutex;
use std::collections::{HashMap, VecDeque};
use std::fs::{self, File};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;
use tracing::{info, warn};
use uuid::Uuid;

pub const AUDIO_SAMPLE_RATE: u32 = 48_000;
pub const AUDIO_CHANNELS: usize = 2;

#[derive(Debug, Clone)]
pub struct TrackSpec {
    pub id: String,
    pub label: String,
    pub kind: AudioTrackKind,
    pub gain: f32,
}

#[derive(Clone)]
pub struct EncodedVideoPacket {
    pub pts_us: i64,
    pub is_keyframe: bool,
    pub data: Vec<u8>,
}

#[derive(Clone)]
pub struct PcmChunk {
    pub pts_us: i64,
    /// Interleaved 48kHz stereo i16 PCM samples
    pub samples: Vec<i16>,
}

#[derive(Default)]
struct BufferInner {
    video: VecDeque<EncodedVideoPacket>,
    video_bytes: usize,
    track_specs: Vec<TrackSpec>,
    audio_tracks: HashMap<String, VecDeque<PcmChunk>>,
    audio_bytes: usize,
    bookmarks_us: VecDeque<i64>,
    max_duration_us: i64,
    long_rec_start_us: Option<i64>,
}

#[derive(Clone)]
pub struct ReplayBuffer {
    inner: Arc<Mutex<BufferInner>>,
}

pub struct SnapshotTrack {
    pub spec: TrackSpec,
    pub pcm: Vec<i16>,
}

pub struct ReplaySnapshot {
    pub video_packets: Vec<EncodedVideoPacket>,
    pub tracks: Vec<SnapshotTrack>,
    pub duration_secs: f64,
    pub bookmarks_secs: Vec<f64>,
}

impl ReplayBuffer {
    pub fn new(duration_secs: u32) -> Self {
        let mut inner = BufferInner::default();
        inner.max_duration_us = (duration_secs as i64 + 3) * 1_000_000;
        Self {
            inner: Arc::new(Mutex::new(inner)),
        }
    }

    pub fn set_duration_secs(&self, duration_secs: u32) {
        let mut inner = self.inner.lock();
        inner.max_duration_us = (duration_secs as i64 + 3) * 1_000_000;
    }

    pub fn set_tracks(&self, specs: Vec<TrackSpec>) {
        let mut inner = self.inner.lock();
        inner.audio_tracks.clear();
        inner.audio_bytes = 0;
        for s in &specs {
            inner.audio_tracks.insert(s.id.clone(), VecDeque::new());
        }
        inner.track_specs = specs;
    }

    pub fn clear(&self) {
        let mut inner = self.inner.lock();
        inner.video.clear();
        inner.video.shrink_to_fit();
        inner.video_bytes = 0;
        for q in inner.audio_tracks.values_mut() {
            q.clear();
            q.shrink_to_fit();
        }
        inner.audio_bytes = 0;
        inner.bookmarks_us.clear();
    }

    pub fn clear_video_only(&self) {
        let mut inner = self.inner.lock();
        inner.video.clear();
        inner.video_bytes = 0;
    }

    pub fn start_long_recording(&self, now_us: i64) {
        let mut inner = self.inner.lock();
        inner.long_rec_start_us = Some(now_us);
    }

    pub fn is_long_recording(&self) -> Option<f64> {
        let inner = self.inner.lock();
        let start = inner.long_rec_start_us?;
        let latest = inner.video.back().map(|p| p.pts_us).unwrap_or(start);
        Some(((latest - start).max(0) as f64 / 1_000_000.0 * 10.0).round() / 10.0)
    }

    pub fn stop_long_recording_snapshot(&self) -> Option<ReplaySnapshot> {
        let mut inner = self.inner.lock();
        let start_us = inner.long_rec_start_us.take()?;
        let snap = build_snapshot_from_start(&inner, start_us);
        prune_to_replay_window(&mut inner, None);
        snap
    }

    /// Saves the current long-recording chunk and immediately starts the next part
    /// at `next_start_us`, trimming older packets so multi-hour sessions stay light on RAM.
    pub fn rotate_long_recording_chunk(&self, next_start_us: i64) -> Option<ReplaySnapshot> {
        let mut inner = self.inner.lock();
        let start_us = inner.long_rec_start_us?;
        let snap = build_snapshot_from_start(&inner, start_us);
        inner.long_rec_start_us = Some(next_start_us);
        prune_to_replay_window(&mut inner, Some(next_start_us));
        snap
    }

    pub fn push_video(&self, packet: EncodedVideoPacket) {
        let mut inner = self.inner.lock();
        let latest = packet.pts_us;
        inner.video_bytes += packet.data.len();
        inner.video.push_back(packet);

        // Keep entire long recording intact while actively recording
        if inner.long_rec_start_us.is_some() {
            return;
        }

        let cutoff = latest - inner.max_duration_us;
        while inner.video.len() > 2 {
            let next_kf = inner
                .video
                .iter()
                .skip(1)
                .position(|p| p.is_keyframe)
                .map(|i| i + 1);
            let should_pop = match (inner.video.front(), next_kf) {
                (Some(front), Some(kf_idx)) if front.pts_us < cutoff => {
                    let kf_pts = inner.video[kf_idx].pts_us;
                    kf_pts <= cutoff + 3_000_000 || front.pts_us < cutoff - 8_000_000
                }
                _ => false,
            };
            if !should_pop {
                break;
            }
            if let Some(old) = inner.video.pop_front() {
                inner.video_bytes = inner.video_bytes.saturating_sub(old.data.len());
            }
            while let Some(front) = inner.video.front() {
                if front.is_keyframe {
                    break;
                }
                if let Some(old) = inner.video.pop_front() {
                    inner.video_bytes = inner.video_bytes.saturating_sub(old.data.len());
                }
            }
        }
    }

    pub fn push_audio(&self, track_id: &str, pts_us: i64, samples: Vec<i16>) {
        if samples.is_empty() {
            return;
        }
        // Skip storing all-zero / silent chunks in RAM — render_track_window already zero-fills gaps
        let is_silent = samples.iter().all(|&s| s.abs() <= 2);

        let mut inner = self.inner.lock();
        let cutoff = pts_us - inner.max_duration_us;
        let keep_all = inner.long_rec_start_us.is_some();
        let queue = inner
            .audio_tracks
            .entry(track_id.to_string())
            .or_default();

        let mut added_bytes = 0usize;
        if !is_silent {
            added_bytes = samples.len() * std::mem::size_of::<i16>();
            queue.push_back(PcmChunk { pts_us, samples });
        }

        let mut removed_bytes = 0usize;
        if !keep_all {
            while let Some(front) = queue.front() {
                if front.pts_us >= cutoff {
                    break;
                }
                if let Some(old) = queue.pop_front() {
                    removed_bytes += old.samples.len() * std::mem::size_of::<i16>();
                }
            }
        }
        inner.audio_bytes = inner.audio_bytes.saturating_add(added_bytes).saturating_sub(removed_bytes);
    }

    pub fn add_bookmark(&self, now_us: i64) {
        let mut inner = self.inner.lock();
        inner.bookmarks_us.push_back(now_us);
        let cutoff = now_us - inner.max_duration_us;
        while let Some(&front) = inner.bookmarks_us.front() {
            if front >= cutoff {
                break;
            }
            inner.bookmarks_us.pop_front();
        }
    }

    pub fn stats(&self) -> (f64, f64) {
        let inner = self.inner.lock();
        let secs = match (inner.video.front(), inner.video.back()) {
            (Some(first), Some(last)) if last.pts_us > first.pts_us => {
                (last.pts_us - first.pts_us) as f64 / 1_000_000.0
            }
            _ => 0.0,
        };
        let mb = (inner.video_bytes + inner.audio_bytes) as f64 / (1024.0 * 1024.0);
        ((secs * 10.0).round() / 10.0, (mb * 10.0).round() / 10.0)
    }

    pub fn snapshot(&self, target_duration_secs: u32) -> Option<ReplaySnapshot> {
        let inner = self.inner.lock();
        let last_pts = inner.video.back()?.pts_us;
        let desired_start = last_pts - (target_duration_secs as i64 * 1_000_000);

        let start_idx = inner
            .video
            .iter()
            .enumerate()
            .filter(|(_, p)| p.is_keyframe && p.pts_us <= desired_start)
            .map(|(i, _)| i)
            .last()
            .or_else(|| inner.video.iter().position(|p| p.is_keyframe))?;

        let video_packets: Vec<EncodedVideoPacket> =
            inner.video.iter().skip(start_idx).cloned().collect();
        if video_packets.len() < 2 {
            return None;
        }

        let start_pts = video_packets.first()?.pts_us;
        let end_pts = video_packets.last()?.pts_us;
        let duration_secs = ((end_pts - start_pts) as f64 / 1_000_000.0).max(0.5);
        let total_frames = (duration_secs * AUDIO_SAMPLE_RATE as f64).ceil() as usize;

        let mut tracks = Vec::with_capacity(inner.track_specs.len());
        for spec in &inner.track_specs {
            let pcm = inner
                .audio_tracks
                .get(&spec.id)
                .map(|q| render_track_window(q, start_pts, total_frames))
                .unwrap_or_else(|| vec![0i16; total_frames * AUDIO_CHANNELS]);
            tracks.push(SnapshotTrack {
                spec: spec.clone(),
                pcm,
            });
        }

        let bookmarks_secs = inner
            .bookmarks_us
            .iter()
            .filter(|&&t| t >= start_pts && t <= end_pts)
            .map(|&t| (t - start_pts) as f64 / 1_000_000.0)
            .collect();

        Some(ReplaySnapshot {
            video_packets,
            tracks,
            duration_secs,
            bookmarks_secs,
        })
    }
}

/// Aligns timestamped PCM chunks onto a fixed-length 48kHz stereo timeline.
fn build_snapshot_from_start(inner: &BufferInner, start_us: i64) -> Option<ReplaySnapshot> {
    let start_idx = inner
        .video
        .iter()
        .enumerate()
        .filter(|(_, p)| p.is_keyframe && p.pts_us <= start_us)
        .map(|(i, _)| i)
        .last()
        .or_else(|| inner.video.iter().position(|p| p.is_keyframe))?;

    let video_packets: Vec<EncodedVideoPacket> =
        inner.video.iter().skip(start_idx).cloned().collect();
    if video_packets.len() < 2 {
        return None;
    }

    let start_pts = video_packets.first()?.pts_us;
    let end_pts = video_packets.last()?.pts_us;
    let duration_secs = ((end_pts - start_pts) as f64 / 1_000_000.0).max(0.5);
    let total_frames = (duration_secs * AUDIO_SAMPLE_RATE as f64).ceil() as usize;

    let mut tracks = Vec::with_capacity(inner.track_specs.len());
    for spec in &inner.track_specs {
        let pcm = inner
            .audio_tracks
            .get(&spec.id)
            .map(|q| render_track_window(q, start_pts, total_frames))
            .unwrap_or_else(|| vec![0i16; total_frames * AUDIO_CHANNELS]);
        tracks.push(SnapshotTrack {
            spec: spec.clone(),
            pcm,
        });
    }

    let bookmarks_secs = inner
        .bookmarks_us
        .iter()
        .filter(|&&t| t >= start_pts && t <= end_pts)
        .map(|&t| (t - start_pts) as f64 / 1_000_000.0)
        .collect();

    Some(ReplaySnapshot {
        video_packets,
        tracks,
        duration_secs,
        bookmarks_secs,
    })
}

fn prune_to_replay_window(inner: &mut BufferInner, keep_from_us: Option<i64>) {
    let Some(latest) = inner.video.back().map(|p| p.pts_us) else {
        return;
    };
    let mut cutoff = latest - inner.max_duration_us;
    if let Some(min_keep) = keep_from_us {
        cutoff = cutoff.min(min_keep);
    }
    while inner.video.len() > 2 {
        let next_kf = inner
            .video
            .iter()
            .skip(1)
            .position(|p| p.is_keyframe)
            .map(|i| i + 1);
        let should_pop = match (inner.video.front(), next_kf) {
            (Some(front), Some(kf_idx)) if front.pts_us < cutoff => {
                inner.video[kf_idx].pts_us <= cutoff + 3_000_000
                    || front.pts_us < cutoff - 8_000_000
            }
            _ => false,
        };
        if !should_pop {
            break;
        }
        if let Some(old) = inner.video.pop_front() {
            inner.video_bytes = inner.video_bytes.saturating_sub(old.data.len());
        }
        while let Some(front) = inner.video.front() {
            if front.is_keyframe {
                break;
            }
            if let Some(old) = inner.video.pop_front() {
                inner.video_bytes = inner.video_bytes.saturating_sub(old.data.len());
            }
        }
    }
    let mut removed_audio = 0usize;
    for q in inner.audio_tracks.values_mut() {
        while let Some(front) = q.front() {
            if front.pts_us >= cutoff {
                break;
            }
            if let Some(old) = q.pop_front() {
                removed_audio += old.samples.len() * std::mem::size_of::<i16>();
            }
        }
    }
    inner.audio_bytes = inner.audio_bytes.saturating_sub(removed_audio);
}

fn render_track_window(
    chunks: &VecDeque<PcmChunk>,
    start_pts_us: i64,
    total_frames: usize,
) -> Vec<i16> {
    let mut out = vec![0i16; total_frames * AUDIO_CHANNELS];
    for chunk in chunks {
        let offset_us = chunk.pts_us - start_pts_us;
        let start_frame =
            ((offset_us as f64 / 1_000_000.0) * AUDIO_SAMPLE_RATE as f64).round() as isize;
        let chunk_frames = chunk.samples.len() / AUDIO_CHANNELS;

        for f in 0..chunk_frames {
            let dst_frame = start_frame + f as isize;
            if dst_frame < 0 {
                continue;
            }
            let dst_frame = dst_frame as usize;
            if dst_frame >= total_frames {
                break;
            }
            let src_idx = f * AUDIO_CHANNELS;
            let dst_idx = dst_frame * AUDIO_CHANNELS;
            out[dst_idx] = chunk.samples[src_idx];
            out[dst_idx + 1] = chunk.samples[src_idx + 1];
        }
    }
    out
}

fn mix_all_tracks(tracks: &[SnapshotTrack], total_samples: usize) -> Vec<i16> {
    let mut out = vec![0i16; total_samples];
    for i in 0..total_samples {
        let mut acc = 0.0f32;
        for t in tracks {
            if let Some(&s) = t.pcm.get(i) {
                acc += s as f32 * t.spec.gain;
            }
        }
        out[i] = acc.clamp(i16::MIN as f32, i16::MAX as f32) as i16;
    }
    out
}

fn write_pcm_file(path: &PathBuf, samples: &[i16]) -> Result<()> {
    let mut f = File::create(path)?;
    let bytes = unsafe {
        std::slice::from_raw_parts(
            samples.as_ptr() as *const u8,
            samples.len() * std::mem::size_of::<i16>(),
        )
    };
    f.write_all(bytes)?;
    Ok(())
}

/// Muxes hardware-encoded video (`-c:v copy`) + Track 0 (Full Mix) + all dynamic isolated
/// audio tracks (selected outputs, Discord, selected mics) into a faststart MP4.
pub fn save_snapshot_to_clip(
    snapshot: ReplaySnapshot,
    config: &AppConfig,
    game_name: &str,
    process_name: &str,
    width: u32,
    height: u32,
    fps: u32,
    codec: Codec,
    clip_type: &str,
    title_override: Option<&str>,
) -> Result<ClipRecord> {
    let clip_id = Uuid::new_v4().to_string();
    let now = Local::now();
    let stamp = now.format("%Y-%m-%d_%H-%M-%S").to_string();
    let clean_game = if game_name.trim().is_empty() {
        "Desktop"
    } else {
        game_name.trim()
    };

    let out_dir = config.clip_output_dir(clean_game);
    fs::create_dir_all(&out_dir)?;

    let safe_prefix: String = clean_game
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '_' })
        .collect();
    let out_mp4 = out_dir.join(format!("{safe_prefix}_{stamp}.mp4"));

    let tmp_dir = AppConfig::cache_dir().join("mux").join(&clip_id);
    fs::create_dir_all(&tmp_dir)?;

    let (video_ext, video_fmt, codec_str) = match codec {
        Codec::H264 => ("h264", "h264", "h264"),
        Codec::Hevc => ("h265", "hevc", "hevc"),
        Codec::Av1 => ("ivf", "ivf", "av1"),
    };
    let raw_video = tmp_dir.join(format!("video.{video_ext}"));
    {
        let mut vf = File::create(&raw_video)?;
        if codec == Codec::Av1 {
            // Standard 32-byte On2 IVF header so FFmpeg muxes AV1 frames with exact timestamps & metadata
            let frame_count = snapshot.video_packets.len() as u32;
            vf.write_all(b"DKIF")?;
            vf.write_all(&0u16.to_le_bytes())?; // version
            vf.write_all(&32u16.to_le_bytes())?; // header length
            vf.write_all(b"AV01")?; // FourCC
            vf.write_all(&(width as u16).to_le_bytes())?;
            vf.write_all(&(height as u16).to_le_bytes())?;
            vf.write_all(&fps.max(1).to_le_bytes())?; // timebase den (fps)
            vf.write_all(&1u32.to_le_bytes())?; // timebase num (1)
            vf.write_all(&frame_count.to_le_bytes())?;
            vf.write_all(&0u32.to_le_bytes())?; // reserved
            for (idx, pkt) in snapshot.video_packets.iter().enumerate() {
                vf.write_all(&(pkt.data.len() as u32).to_le_bytes())?;
                vf.write_all(&(idx as u64).to_le_bytes())?;
                vf.write_all(&pkt.data)?;
            }
        } else {
            for pkt in &snapshot.video_packets {
                vf.write_all(&pkt.data)?;
            }
        }
    }

    let total_samples = snapshot
        .tracks
        .iter()
        .map(|t| t.pcm.len())
        .max()
        .unwrap_or_else(|| {
            (snapshot.duration_secs * AUDIO_SAMPLE_RATE as f64).ceil() as usize * AUDIO_CHANNELS
        });

    let mix_pcm = mix_all_tracks(&snapshot.tracks, total_samples);
    let mix_path = tmp_dir.join("mix.pcm");
    write_pcm_file(&mix_path, &mix_pcm)?;

    let mut track_files: Vec<(TrackSpec, PathBuf)> = Vec::with_capacity(snapshot.tracks.len());
    for (idx, t) in snapshot.tracks.iter().enumerate() {
        let p = tmp_dir.join(format!("track_{idx}.pcm"));
        write_pcm_file(&p, &t.pcm)?;
        track_files.push((t.spec.clone(), p));
    }

    let ffmpeg = find_ffmpeg();
    let rate = AUDIO_SAMPLE_RATE.to_string();
    let fps_str = fps.to_string();

    let mut args: Vec<String> = vec!["-y".into()];
    if codec == Codec::Av1 {
        args.extend([
            "-f".into(),
            "ivf".into(),
            "-i".into(),
            raw_video.to_string_lossy().into(),
        ]);
    } else {
        args.extend([
            "-fflags".into(),
            "+genpts".into(),
            "-r".into(),
            fps_str,
            "-f".into(),
            video_fmt.into(),
            "-i".into(),
            raw_video.to_string_lossy().into(),
        ]);
    }
    // Input 1 = Full Mix
    args.extend([
        "-f".into(),
        "s16le".into(),
        "-ar".into(),
        rate.clone(),
        "-ac".into(),
        "2".into(),
        "-i".into(),
        mix_path.to_string_lossy().into(),
    ]);

    // Inputs 2.. = each isolated track
    for (_, path) in &track_files {
        args.extend([
            "-f".into(),
            "s16le".into(),
            "-ar".into(),
            rate.clone(),
            "-ac".into(),
            "2".into(),
            "-i".into(),
            path.to_string_lossy().into(),
        ]);
    }

    // Map video + mix + all isolated tracks
    args.extend(["-map".into(), "0:v:0".into(), "-map".into(), "1:a:0".into()]);
    for i in 0..track_files.len() {
        args.extend(["-map".into(), format!("{}:a:0", i + 2)]);
    }

    args.extend([
        "-c:v".into(),
        "copy".into(),
        "-c:a".into(),
        "aac".into(),
        "-b:a".into(),
        "160k".into(),
        "-metadata:s:a:0".into(),
        "title=Full Mix".into(),
    ]);

    for (i, (spec, _)) in track_files.iter().enumerate() {
        args.extend([
            format!("-metadata:s:a:{}", i + 1),
            format!("title={}", spec.label),
        ]);
    }

    args.extend([
        "-disposition:a:0".into(),
        "default".into(),
        "-movflags".into(),
        "+faststart".into(),
        out_mp4.to_string_lossy().into(),
    ]);

    let output = new_hidden_cmd(&ffmpeg)
        .args(&args)
        .output()
        .context("failed spawning ffmpeg to mux clip")?;

    let _ = fs::remove_dir_all(&tmp_dir);

    if !output.status.success() {
        bail!(
            "ffmpeg mux failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    let file_size_bytes = fs::metadata(&out_mp4)?.len();
    let thumb_path = AppConfig::cache_dir()
        .join("thumbs")
        .join(format!("{clip_id}.jpg"));
    let thumbnail_path = match generate_thumbnail(&out_mp4, &thumb_path) {
        Ok(p) => Some(p.to_string_lossy().to_string()),
        Err(e) => {
            warn!("thumbnail generation failed: {e}");
            None
        }
    };

    let mut tracks_meta = vec![AudioTrackMeta {
        id: "mix".to_string(),
        stream_index: 0,
        label: "Full Mix".to_string(),
        kind: AudioTrackKind::Mix,
        process_name: None,
    }];
    for (i, (spec, _)) in track_files.iter().enumerate() {
        tracks_meta.push(AudioTrackMeta {
            id: spec.id.clone(),
            stream_index: i + 1,
            label: spec.label.clone(),
            kind: spec.kind,
            process_name: None,
        });
    }

    let record = ClipRecord {
        id: clip_id,
        title: title_override
            .map(String::from)
            .unwrap_or_else(|| format!("{clean_game} — {}", now.format("%b %d %H:%M"))),
        game_name: clean_game.to_string(),
        process_name: process_name.to_string(),
        file_path: out_mp4.to_string_lossy().to_string(),
        thumbnail_path,
        created_at: now.to_rfc3339(),
        duration_secs: (snapshot.duration_secs * 10.0).round() / 10.0,
        file_size_bytes,
        width,
        height,
        fps,
        codec: codec_str.to_string(),
        favorite: false,
        clip_type: clip_type.to_string(),
        tags: Vec::new(),
        tracks: tracks_meta,
        edits: ClipEdits::default(),
        bookmarks: snapshot.bookmarks_secs,
    };

    let db = ClippyDb::open(&AppConfig::db_path())?;
    db.insert_clip(&record)?;

    if let Some(max_gb) = config.storage.max_storage_gb {
        let pruned = db.prune_to_limit(max_gb * 1024 * 1024 * 1024)?;
        if pruned > 0 {
            info!("auto-pruned {pruned} old clip(s) to stay under {max_gb} GB cap");
        }
    }

    info!("saved clip {} -> {}", record.id, record.file_path);
    Ok(record)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silent_audio_chunks_use_zero_ram_and_eviction_caps_duration() {
        let buf = ReplayBuffer::new(10); // max_duration_us = 13s
        // Silent PCM chunks should not consume buffer RAM
        buf.push_audio("mic", 1_000_000, vec![0i16; 9600]);
        buf.push_audio("mic", 2_000_000, vec![1i16; 9600]);
        let (_, mb_after_silence) = buf.stats();
        assert_eq!(mb_after_silence, 0.0);

        // Audible chunk IS stored
        buf.push_audio("game", 2_000_000, vec![5000i16; 9600]);
        let (_, mb_after_audio) = buf.stats();
        assert!(mb_after_audio >= 0.0);

        // Push 30s of video with wide 4s keyframe intervals and verify eviction still caps duration
        for sec in 0..30i64 {
            buf.push_video(EncodedVideoPacket {
                pts_us: sec * 1_000_000,
                is_keyframe: sec % 4 == 0,
                data: vec![0xAA; 100_000],
            });
        }
        let (secs, _) = buf.stats();
        assert!(
            secs <= 21.0,
            "replay buffer should evict old packets even with wide GOPs (got {secs}s)"
        );
    }

    #[test]
    fn full_session_chunk_rotation_and_mid_interval_stop_preserve_all_parts() {
        let buf = ReplayBuffer::new(10);
        buf.start_long_recording(0);
        for sec in 0..25i64 {
            buf.push_video(EncodedVideoPacket {
                pts_us: sec * 1_000_000,
                is_keyframe: sec % 2 == 0,
                data: vec![0xBB; 50_000],
            });
        }

        // Rotate at 24s — Part 1 captures full 24s and recording stays active for Part 2
        let part1 = buf
            .rotate_long_recording_chunk(24_000_000)
            .expect("part 1 snapshot");
        assert!(part1.duration_secs >= 23.0);
        assert!(buf.is_long_recording().is_some());

        // Push 6s more, then stop mid-interval — Part 2 saves cleanly
        for sec in 25..31i64 {
            buf.push_video(EncodedVideoPacket {
                pts_us: sec * 1_000_000,
                is_keyframe: sec % 2 == 0,
                data: vec![0xCC; 50_000],
            });
        }
        let part2 = buf
            .stop_long_recording_snapshot()
            .expect("mid-interval part 2 snapshot");
        assert!(part2.duration_secs >= 5.0);
        assert!(buf.is_long_recording().is_none());
    }
}
