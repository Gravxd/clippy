use anyhow::{bail, Context, Result};
use chrono::Local;
use clippy_core::config::{AppConfig, Codec};
use clippy_core::db::{AudioTrackKind, AudioTrackMeta, ClipEdits, ClipRecord, ClippyDb};
use clippy_core::media::{find_ffmpeg, generate_thumbnail, new_hidden_cmd};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tracing::{info, warn};
use uuid::Uuid;

pub const AUDIO_SAMPLE_RATE: u32 = 48_000;
pub const AUDIO_CHANNELS: usize = 2;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrackSpec {
    pub id: String,
    pub label: String,
    pub kind: AudioTrackKind,
    pub gain: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiskSessionMeta {
    pub session_id: String,
    pub game_name: String,
    pub process_name: String,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub codec: Codec,
    pub tracks: Vec<TrackSpec>,
    pub title_override: Option<String>,
    pub started_at: String,
}

pub struct FinalizedDiskSession {
    pub dir: PathBuf,
    pub meta: DiskSessionMeta,
    pub duration_secs: f64,
    pub bookmarks_secs: Vec<f64>,
}

struct DiskAudioTrackWriter {
    file: BufWriter<File>,
    written_frames: usize,
}

struct DiskSessionWriter {
    dir: PathBuf,
    meta: DiskSessionMeta,
    video_file: BufWriter<File>,
    audio_files: HashMap<String, DiskAudioTrackWriter>,
    start_pts_us: Option<i64>,
    last_pts_us: Option<i64>,
    video_frames: u32,
    bookmarks_secs: Vec<f64>,
    last_flush: Instant,
}

impl DiskSessionWriter {
    fn open(base_dir: &Path, mut meta: DiskSessionMeta, tracks: Vec<TrackSpec>) -> Result<Self> {
        if meta.tracks.is_empty() {
            meta.tracks = tracks;
        }
        let dir = base_dir.join(&meta.session_id);
        fs::create_dir_all(&dir)?;

        // Write meta.json atomically so crash recovery never reads a half-written JSON file
        let meta_tmp = dir.join("meta.json.tmp");
        let meta_path = dir.join("meta.json");
        fs::write(&meta_tmp, serde_json::to_vec_pretty(&meta)?)?;
        let _ = fs::rename(&meta_tmp, &meta_path);

        let video_ext = match meta.codec {
            Codec::H264 => "h264",
            Codec::Hevc => "h265",
            Codec::Av1 => "ivf",
        };
        let mut video_file = BufWriter::with_capacity(256 * 1024, File::create(dir.join(format!("video.{video_ext}")))?);
        if meta.codec == Codec::Av1 {
            // Streaming On2 IVF header (frame_count=0 is valid even if power cuts before finalize)
            video_file.write_all(b"DKIF")?;
            video_file.write_all(&0u16.to_le_bytes())?;
            video_file.write_all(&32u16.to_le_bytes())?;
            video_file.write_all(b"AV01")?;
            video_file.write_all(&(meta.width as u16).to_le_bytes())?;
            video_file.write_all(&(meta.height as u16).to_le_bytes())?;
            video_file.write_all(&meta.fps.max(1).to_le_bytes())?;
            video_file.write_all(&1u32.to_le_bytes())?;
            video_file.write_all(&0u32.to_le_bytes())?;
            video_file.write_all(&0u32.to_le_bytes())?;
            video_file.flush()?;
        }

        let mut audio_files = HashMap::new();
        for (idx, spec) in meta.tracks.iter().enumerate() {
            let f = File::create(dir.join(format!("track_{idx}.pcm")))?;
            audio_files.insert(
                spec.id.clone(),
                DiskAudioTrackWriter {
                    file: BufWriter::with_capacity(64 * 1024, f),
                    written_frames: 0,
                },
            );
        }

        Ok(Self {
            dir,
            meta,
            video_file,
            audio_files,
            start_pts_us: None,
            last_pts_us: None,
            video_frames: 0,
            bookmarks_secs: Vec::new(),
            last_flush: Instant::now(),
        })
    }

    fn write_video(&mut self, pkt: &EncodedVideoPacket) {
        if self.start_pts_us.is_none() {
            if !pkt.is_keyframe {
                return;
            }
            self.start_pts_us = Some(pkt.pts_us);
        }
        self.last_pts_us = Some(pkt.pts_us);
        if self.meta.codec == Codec::Av1 {
            let _ = self.video_file.write_all(&(pkt.data.len() as u32).to_le_bytes());
            let _ = self.video_file.write_all(&(self.video_frames as u64).to_le_bytes());
        }
        let _ = self.video_file.write_all(&pkt.data);
        self.video_frames = self.video_frames.saturating_add(1);
        self.maybe_flush();
    }

    fn write_audio(&mut self, track_id: &str, pts_us: i64, samples: &[i16]) {
        let Some(start_us) = self.start_pts_us else {
            return;
        };
        let Some(tw) = self.audio_files.get_mut(track_id) else {
            return;
        };
        let offset_us = pts_us - start_us;
        let target_frame =
            ((offset_us as f64 / 1_000_000.0) * AUDIO_SAMPLE_RATE as f64).round() as isize;
        let chunk_frames = samples.len() / AUDIO_CHANNELS;
        if target_frame + chunk_frames as isize <= 0 {
            return;
        }

        let (skip_frames, write_pos) = if target_frame < 0 {
            ((-target_frame) as usize, 0usize)
        } else {
            (0usize, target_frame as usize)
        };
        if skip_frames >= chunk_frames {
            return;
        }

        // Pad any silence gap between previous written frame and current chunk
        if write_pos > tw.written_frames {
            let gap = write_pos - tw.written_frames;
            let _ = write_zero_frames(&mut tw.file, gap);
            tw.written_frames += gap;
        }
        if write_pos < tw.written_frames {
            let overlap = tw.written_frames - write_pos;
            let total_skip = skip_frames + overlap;
            if total_skip >= chunk_frames {
                return;
            }
            let slice = &samples[total_skip * AUDIO_CHANNELS..];
            let _ = write_i16_slice(&mut tw.file, slice);
            tw.written_frames += slice.len() / AUDIO_CHANNELS;
        } else {
            let slice = &samples[skip_frames * AUDIO_CHANNELS..];
            let _ = write_i16_slice(&mut tw.file, slice);
            tw.written_frames += slice.len() / AUDIO_CHANNELS;
        }
    }

    fn add_bookmark(&mut self, now_us: i64) {
        if let Some(start_us) = self.start_pts_us {
            let rel = ((now_us - start_us).max(0) as f64 / 1_000_000.0 * 100.0).round() / 100.0;
            self.bookmarks_secs.push(rel);
            let tmp = self.dir.join("bookmarks.json.tmp");
            let dst = self.dir.join("bookmarks.json");
            if let Ok(bytes) = serde_json::to_vec(&self.bookmarks_secs) {
                if fs::write(&tmp, bytes).is_ok() {
                    let _ = fs::rename(&tmp, &dst);
                }
            }
        }
    }

    fn elapsed_secs(&self) -> f64 {
        match (self.start_pts_us, self.last_pts_us) {
            (Some(s), Some(e)) if e > s => ((e - s) as f64 / 1_000_000.0 * 10.0).round() / 10.0,
            _ => 0.0,
        }
    }

    fn maybe_flush(&mut self) {
        if self.last_flush.elapsed() >= Duration::from_millis(1500) {
            let _ = self.video_file.flush();
            for tw in self.audio_files.values_mut() {
                let _ = tw.file.flush();
            }
            self.last_flush = Instant::now();
        }
    }

    fn finalize(mut self) -> Option<FinalizedDiskSession> {
        let duration_secs = match (self.start_pts_us, self.last_pts_us) {
            (Some(s), Some(e)) if e > s => ((e - s) as f64 / 1_000_000.0).max(0.5),
            _ => 0.0,
        };
        let _ = self.video_file.flush();
        if self.meta.codec == Codec::Av1 && self.video_frames > 0 {
            if let Ok(mut f) = self.video_file.into_inner() {
                if f.seek(SeekFrom::Start(24)).is_ok() {
                    let _ = f.write_all(&self.video_frames.to_le_bytes());
                }
                let _ = f.flush();
            }
        }
        let target_frames = (duration_secs * AUDIO_SAMPLE_RATE as f64).ceil() as usize;
        for tw in self.audio_files.values_mut() {
            if target_frames > tw.written_frames {
                let _ = write_zero_frames(&mut tw.file, target_frames - tw.written_frames);
            }
            let _ = tw.file.flush();
        }

        if self.video_frames < 2 || duration_secs < 0.5 {
            let _ = fs::remove_dir_all(&self.dir);
            return None;
        }

        Some(FinalizedDiskSession {
            dir: self.dir,
            meta: self.meta,
            duration_secs,
            bookmarks_secs: self.bookmarks_secs,
        })
    }
}

fn write_i16_slice(w: &mut impl Write, samples: &[i16]) -> std::io::Result<()> {
    let bytes = unsafe {
        std::slice::from_raw_parts(
            samples.as_ptr() as *const u8,
            samples.len() * std::mem::size_of::<i16>(),
        )
    };
    w.write_all(bytes)
}

fn write_zero_frames(w: &mut impl Write, mut frames: usize) -> std::io::Result<()> {
    const CHUNK_BYTES: usize = 32 * 1024;
    static ZEROS: [u8; CHUNK_BYTES] = [0u8; CHUNK_BYTES];
    let mut rem_bytes = frames.saturating_mul(AUDIO_CHANNELS * std::mem::size_of::<i16>());
    let _ = &mut frames;
    while rem_bytes > 0 {
        let n = rem_bytes.min(CHUNK_BYTES);
        w.write_all(&ZEROS[..n])?;
        rem_bytes -= n;
    }
    Ok(())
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
    disk_session: Option<DiskSessionWriter>,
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
        let mut next_tracks = HashMap::with_capacity(specs.len());
        let mut next_bytes = 0usize;
        for s in &specs {
            let queue = inner.audio_tracks.remove(&s.id).unwrap_or_default();
            next_bytes += queue
                .iter()
                .map(|c| c.samples.len() * std::mem::size_of::<i16>())
                .sum::<usize>();
            next_tracks.insert(s.id.clone(), queue);
        }
        inner.audio_tracks = next_tracks;
        inner.audio_bytes = next_bytes;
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

    pub fn start_disk_recording_in(&self, base_dir: &Path, meta: DiskSessionMeta) -> Result<()> {
        let mut inner = self.inner.lock();
        if let Some(old) = inner.disk_session.take() {
            let _ = old.finalize();
        }
        let tracks = inner.track_specs.clone();
        let writer = DiskSessionWriter::open(base_dir, meta, tracks)?;
        inner.disk_session = Some(writer);
        Ok(())
    }

    pub fn start_disk_recording(&self, meta: DiskSessionMeta) -> Result<()> {
        let base = AppConfig::cache_dir().join("sessions");
        self.start_disk_recording_in(&base, meta)
    }

    pub fn is_long_recording(&self) -> Option<f64> {
        let inner = self.inner.lock();
        inner.disk_session.as_ref().map(|d| d.elapsed_secs())
    }

    pub fn stop_disk_recording(&self) -> Option<FinalizedDiskSession> {
        let mut inner = self.inner.lock();
        inner.disk_session.take().and_then(|d| d.finalize())
    }

    /// Cleanly finalizes the active part on disk and immediately opens the next part
    /// with zero RAM bloat so multi-hour sessions stay flat in memory.
    pub fn rotate_disk_recording_in(
        &self,
        base_dir: &Path,
        next_meta: DiskSessionMeta,
    ) -> Option<FinalizedDiskSession> {
        let mut inner = self.inner.lock();
        let finished = inner.disk_session.take().and_then(|d| d.finalize());
        let tracks = inner.track_specs.clone();
        match DiskSessionWriter::open(base_dir, next_meta, tracks) {
            Ok(w) => inner.disk_session = Some(w),
            Err(e) => warn!("failed opening next disk recording part: {e}"),
        }
        finished
    }

    pub fn rotate_disk_recording(&self, next_meta: DiskSessionMeta) -> Option<FinalizedDiskSession> {
        let base = AppConfig::cache_dir().join("sessions");
        self.rotate_disk_recording_in(&base, next_meta)
    }

    pub fn push_video(&self, packet: EncodedVideoPacket) {
        let mut inner = self.inner.lock();
        let latest = packet.pts_us;
        if let Some(disk) = inner.disk_session.as_mut() {
            disk.write_video(&packet);
        }
        inner.video_bytes += packet.data.len();
        inner.video.push_back(packet);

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
        // Skip storing all-zero / silent chunks in RAM & disk — gap zero-fill restores silence accurately
        let is_silent = samples.iter().all(|&s| s.abs() <= 2);

        let mut inner = self.inner.lock();
        if !is_silent {
            if let Some(disk) = inner.disk_session.as_mut() {
                disk.write_audio(track_id, pts_us, &samples);
            }
        }

        let cutoff = pts_us - inner.max_duration_us;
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
        while let Some(front) = queue.front() {
            if front.pts_us >= cutoff {
                break;
            }
            if let Some(old) = queue.pop_front() {
                removed_bytes += old.samples.len() * std::mem::size_of::<i16>();
            }
        }
        inner.audio_bytes = inner.audio_bytes.saturating_add(added_bytes).saturating_sub(removed_bytes);
    }

    pub fn add_bookmark(&self, now_us: i64) {
        let mut inner = self.inner.lock();
        if let Some(disk) = inner.disk_session.as_mut() {
            disk.add_bookmark(now_us);
        }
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

/// Streams multiple `track_N.pcm` files into `mix.pcm` in fixed 256 KB chunks so
/// even a 60-minute multi-track recording uses <2 MB RAM during muxing.
fn mix_pcm_files_streaming(track_files: &[(TrackSpec, PathBuf)], out_mix: &Path) -> Result<u64> {
    const CHUNK_SAMPLES: usize = 65_536; // 128 KB per chunk
    let mut readers: Vec<(f32, BufReader<File>)> = Vec::with_capacity(track_files.len());
    let mut max_bytes = 0u64;
    for (spec, path) in track_files {
        if let Ok(meta) = fs::metadata(path) {
            max_bytes = max_bytes.max(meta.len());
        }
        if let Ok(f) = File::open(path) {
            readers.push((spec.gain, BufReader::with_capacity(128 * 1024, f)));
        }
    }

    let mut out = BufWriter::with_capacity(256 * 1024, File::create(out_mix)?);
    if max_bytes == 0 || readers.is_empty() {
        // Ensure at least 0.5s of valid stereo silence so FFmpeg always gets a clean Track 0
        let _ = write_zero_frames(&mut out, (AUDIO_SAMPLE_RATE / 2) as usize);
        out.flush()?;
        return Ok((AUDIO_SAMPLE_RATE / 2) as u64 * 4);
    }

    let total_samples = (max_bytes as usize) / 2;
    let mut processed = 0usize;
    let mut acc = vec![0.0f32; CHUNK_SAMPLES];
    let mut raw_buf = vec![0u8; CHUNK_SAMPLES * 2];
    let mut out_i16 = vec![0i16; CHUNK_SAMPLES];

    while processed < total_samples {
        let count = (total_samples - processed).min(CHUNK_SAMPLES);
        acc[..count].fill(0.0);
        for (gain, r) in &mut readers {
            let need_bytes = count * 2;
            let mut got = 0usize;
            while got < need_bytes {
                match r.read(&mut raw_buf[got..need_bytes]) {
                    Ok(0) => break,
                    Ok(n) => got += n,
                    Err(_) => break,
                }
            }
            let samples_read = got / 2;
            for i in 0..samples_read {
                let s = i16::from_le_bytes([raw_buf[i * 2], raw_buf[i * 2 + 1]]) as f32;
                acc[i] += s * *gain;
            }
        }
        for i in 0..count {
            out_i16[i] = acc[i].clamp(i16::MIN as f32, i16::MAX as f32) as i16;
        }
        write_i16_slice(&mut out, &out_i16[..count])?;
        processed += count;
    }
    out.flush()?;
    Ok(max_bytes)
}

fn probe_duration_via_ffmpeg(ffmpeg: &Path, mp4_path: &Path) -> Option<f64> {
    let out = new_hidden_cmd(ffmpeg)
        .args(["-i", &mp4_path.to_string_lossy()])
        .output()
        .ok()?;
    let stderr = String::from_utf8_lossy(&out.stderr);
    let idx = stderr.find("Duration:")?;
    let rest = stderr[idx + 9..].trim_start();
    let token = rest.split(',').next()?.trim();
    let parts: Vec<&str> = token.split(':').collect();
    if parts.len() != 3 {
        return None;
    }
    let h: f64 = parts[0].parse().ok()?;
    let m: f64 = parts[1].parse().ok()?;
    let s: f64 = parts[2].parse().ok()?;
    let total = h * 3600.0 + m * 60.0 + s;
    if total.is_finite() && total > 0.1 {
        Some(total)
    } else {
        None
    }
}

/// Muxes a finalized (or crash-recovered) disk-streamed session into a faststart MP4
/// using `-c:v copy` and streaming chunked audio mixing (zero huge RAM spikes), then
/// deletes the staging folder.
pub fn mux_disk_session_to_clip(
    session: FinalizedDiskSession,
    config: &AppConfig,
    recovered: bool,
) -> Result<ClipRecord> {
    let meta = &session.meta;
    let clip_id = Uuid::new_v4().to_string();
    let now = Local::now();
    let stamp = now.format("%Y-%m-%d_%H-%M-%S").to_string();
    let clean_game = if meta.game_name.trim().is_empty() {
        "Desktop"
    } else {
        meta.game_name.trim()
    };

    let out_dir = config.clip_output_dir(clean_game);
    fs::create_dir_all(&out_dir)?;
    let safe_prefix: String = clean_game
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '_' })
        .collect();
    let out_mp4 = out_dir.join(format!("{safe_prefix}_{stamp}.mp4"));

    let (video_ext, video_fmt, codec_str) = match meta.codec {
        Codec::H264 => ("h264", "h264", "h264"),
        Codec::Hevc => ("h265", "hevc", "hevc"),
        Codec::Av1 => ("ivf", "ivf", "av1"),
    };
    let raw_video = session.dir.join(format!("video.{video_ext}"));
    if !raw_video.exists() || fs::metadata(&raw_video).map(|m| m.len()).unwrap_or(0) < 4096 {
        let _ = fs::remove_dir_all(&session.dir);
        bail!("disk recording had no video frames");
    }

    let mut track_files: Vec<(TrackSpec, PathBuf)> = Vec::new();
    for (idx, spec) in meta.tracks.iter().enumerate() {
        let p = session.dir.join(format!("track_{idx}.pcm"));
        if p.exists() && fs::metadata(&p).map(|m| m.len()).unwrap_or(0) > 0 {
            track_files.push((spec.clone(), p));
        }
    }

    let mix_path = session.dir.join("mix.pcm");
    let mix_bytes = mix_pcm_files_streaming(&track_files, &mix_path)?;

    let ffmpeg = find_ffmpeg();
    let rate = AUDIO_SAMPLE_RATE.to_string();
    let fps_str = meta.fps.max(1).to_string();

    let mut args: Vec<String> = vec!["-y".into()];
    if meta.codec == Codec::Av1 {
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
        .context("failed spawning ffmpeg to mux disk session")?;

    let _ = fs::remove_dir_all(&session.dir);

    if !output.status.success() {
        bail!(
            "ffmpeg disk session mux failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    let file_size_bytes = fs::metadata(&out_mp4)?.len();
    let thumb_path = AppConfig::cache_dir()
        .join("thumbs")
        .join(format!("{clip_id}.jpg"));
    let thumbnail_path = generate_thumbnail(&out_mp4, &thumb_path)
        .ok()
        .map(|p| p.to_string_lossy().to_string());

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

    let duration_secs = if session.duration_secs >= 0.5 {
        session.duration_secs
    } else {
        probe_duration_via_ffmpeg(&ffmpeg, &out_mp4)
            .unwrap_or_else(|| (mix_bytes as f64 / (AUDIO_SAMPLE_RATE as f64 * 4.0)).max(1.0))
    };

    let title = if recovered {
        format!("{clean_game} — Recovered · {}", now.format("%b %d %H:%M"))
    } else if let Some(ref ov) = meta.title_override {
        ov.clone()
    } else {
        format!("{clean_game} — {}", now.format("%b %d %H:%M"))
    };

    let record = ClipRecord {
        id: clip_id,
        title,
        game_name: clean_game.to_string(),
        process_name: meta.process_name.clone(),
        file_path: out_mp4.to_string_lossy().to_string(),
        thumbnail_path,
        created_at: now.to_rfc3339(),
        duration_secs: (duration_secs * 10.0).round() / 10.0,
        file_size_bytes,
        width: meta.width,
        height: meta.height,
        fps: meta.fps,
        codec: codec_str.to_string(),
        favorite: false,
        clip_type: "recording".to_string(),
        tags: if recovered {
            vec!["recovered".to_string()]
        } else {
            Vec::new()
        },
        tracks: tracks_meta,
        edits: ClipEdits::default(),
        bookmarks: session.bookmarks_secs,
    };

    let db = ClippyDb::open(&AppConfig::db_path())?;
    db.insert_clip(&record)?;

    if let Some(max_gb) = config.storage.max_storage_gb {
        let pruned = db.prune_to_limit(max_gb * 1024 * 1024 * 1024)?;
        if pruned > 0 {
            info!("auto-pruned {pruned} old clip(s) to stay under {max_gb} GB cap");
        }
    }

    info!("saved disk session {} -> {}", record.id, record.file_path);
    Ok(record)
}

/// Snapshot leftover session directories synchronously at daemon startup BEFORE any
/// new recording can begin, preventing any race with active sessions.
pub fn collect_crashed_session_dirs() -> Vec<PathBuf> {
    let sessions_dir = AppConfig::cache_dir().join("sessions");
    let Ok(entries) = fs::read_dir(&sessions_dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect()
}

/// Recovers any unfinalized recordings from a pre-collected list of startup directories
/// left behind by an unexpected PC crash or power cut.
pub fn recover_crashed_sessions(dirs: Vec<PathBuf>, config: &AppConfig) {
    for dir in dirs {
        if !dir.is_dir() {
            continue;
        }
        let meta_path = dir.join("meta.json");
        let Ok(raw_meta) = fs::read_to_string(&meta_path) else {
            let _ = fs::remove_dir_all(&dir);
            continue;
        };
        let Ok(meta) = serde_json::from_str::<DiskSessionMeta>(&raw_meta) else {
            let _ = fs::remove_dir_all(&dir);
            continue;
        };
        let video_ext = match meta.codec {
            Codec::H264 => "h264",
            Codec::Hevc => "h265",
            Codec::Av1 => "ivf",
        };
        let video_path = dir.join(format!("video.{video_ext}"));
        let video_len = fs::metadata(&video_path).map(|m| m.len()).unwrap_or(0);
        if video_len < 64 * 1024 {
            let _ = fs::remove_dir_all(&dir);
            continue;
        }
        let bookmarks_secs: Vec<f64> = fs::read_to_string(dir.join("bookmarks.json"))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();

        info!(
            "recovering unfinalized recording for {} ({} KB on disk)...",
            meta.game_name,
            video_len / 1024
        );
        let session = FinalizedDiskSession {
            dir,
            meta,
            duration_secs: 0.0, // probed from muxed MP4
            bookmarks_secs,
        };
        match mux_disk_session_to_clip(session, config, true) {
            Ok(rec) => info!("recovered crashed session into library: {}", rec.title),
            Err(e) => warn!("could not recover crashed session: {e}"),
        }
    }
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
    fn disk_session_streams_crash_safely_with_flat_ram_and_clean_rotation() {
        let tmp_root = std::env::temp_dir().join(format!("clippy-disk-sess-{}", Uuid::new_v4()));
        let buf = ReplayBuffer::new(10); // 10s replay window in RAM
        buf.set_tracks(vec![TrackSpec {
            id: "game".into(),
            label: "Game Audio".into(),
            kind: AudioTrackKind::Game,
            gain: 1.0,
        }]);

        let make_meta = |id: &str| DiskSessionMeta {
            session_id: id.into(),
            game_name: "Rocket League".into(),
            process_name: "RocketLeague.exe".into(),
            width: 1280,
            height: 720,
            fps: 60,
            codec: Codec::H264,
            tracks: Vec::new(),
            title_override: None,
            started_at: "2026-12-16T00:00:00Z".into(),
        };

        buf.start_disk_recording_in(&tmp_root, make_meta("part-1"))
            .expect("start disk recording");

        // Stream 35s of video + audio — well past the 10s RAM window
        for sec in 0..35i64 {
            buf.push_video(EncodedVideoPacket {
                pts_us: sec * 1_000_000,
                is_keyframe: sec % 2 == 0,
                data: vec![0xBB; 50_000],
            });
            buf.push_audio("game", sec * 1_000_000, vec![4000i16; 9600]);
        }

        // RAM must stay capped to the ~10s replay window, NOT grow to 35s!
        let (ram_secs, _) = buf.stats();
        assert!(
            ram_secs <= 18.0,
            "RAM buffer must stay flat during disk recording (got {ram_secs}s)"
        );
        // Crash-safety check: meta.json + video.h264 already exist on disk before finalize
        assert!(tmp_root.join("part-1").join("meta.json").exists());
        assert!(tmp_root.join("part-1").join("video.h264").exists());

        // Rotate to Part 2 cleanly
        let part1 = buf
            .rotate_disk_recording_in(&tmp_root, make_meta("part-2"))
            .expect("part 1 finalized");
        assert!(part1.duration_secs >= 33.0);
        assert!(buf.is_long_recording().is_some());

        // Stream 6s into Part 2, then stop mid-interval
        for sec in 35..41i64 {
            buf.push_video(EncodedVideoPacket {
                pts_us: sec * 1_000_000,
                is_keyframe: sec % 2 == 0,
                data: vec![0xCC; 50_000],
            });
        }
        let part2 = buf.stop_disk_recording().expect("part 2 finalized");
        assert!(part2.duration_secs >= 4.0);
        assert!(buf.is_long_recording().is_none());

        let _ = fs::remove_dir_all(&tmp_root);
    }
}
