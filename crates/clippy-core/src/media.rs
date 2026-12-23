use crate::config::AppConfig;
use crate::db::{
    AudioTrackKind, AudioTrackMeta, ClipEdits, ClipRecord, ClippyDb, PrivacyBox, PrivacyBoxStyle,
    ScreenshotRecord,
};
use crate::subtitles::{write_capcut_ass_file, SubtitleExportPayload};
use anyhow::{bail, Context, Result};
use chrono::Local;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, BufWriter, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use uuid::Uuid;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
#[cfg(windows)]
const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ExportTargetSize {
    Original,
    Discord10Mb,
    Discord20Mb,
    Discord25Mb,
    Discord50Mb,
    Discord100Mb,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum AspectRatio {
    #[default]
    Original,
    Vertical9x16,
    Vertical9x16Blur,
    Vertical9x16Split,
    Portrait4x5,
    Square1x1,
}

fn default_speed() -> f32 {
    1.0
}

fn default_crop_x() -> f32 {
    0.5
}

fn default_split_cam_x() -> f32 {
    0.85
}

fn default_split_cam_y() -> f32 {
    0.82
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportOptions {
    pub target_size: ExportTargetSize,
    #[serde(default)]
    pub aspect_ratio: AspectRatio,
    #[serde(default = "default_crop_x")]
    pub crop_x: f32,
    #[serde(default = "default_split_cam_x")]
    pub split_cam_x: f32,
    #[serde(default = "default_split_cam_y")]
    pub split_cam_y: f32,
    #[serde(default = "default_speed")]
    pub speed: f32,
    #[serde(default)]
    pub fade_in_secs: f32,
    #[serde(default)]
    pub fade_out_secs: f32,
    #[serde(default)]
    pub subtitles: Option<SubtitleExportPayload>,
    #[serde(default)]
    pub watermark: bool,
    pub copy_to_clipboard: bool,
    pub output_path: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportResult {
    pub output_path: String,
    pub file_size_bytes: u64,
    pub copied_to_clipboard: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GifExportOptions {
    pub start_secs: f64,
    pub duration_secs: f64,
    pub width: u32,
    pub fps: u32,
    #[serde(default)]
    pub top_text: String,
    #[serde(default)]
    pub bottom_text: String,
    #[serde(default)]
    pub aspect_ratio: AspectRatio,
    #[serde(default = "default_crop_x")]
    pub crop_x: f32,
    #[serde(default = "default_split_cam_x")]
    pub split_cam_x: f32,
    #[serde(default = "default_split_cam_y")]
    pub split_cam_y: f32,
    #[serde(default)]
    pub watermark: bool,
    pub copy_to_clipboard: bool,
    pub output_path: Option<PathBuf>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum AudioExportFormat {
    #[default]
    Mp3,
    Ogg,
    Wav,
    M4a,
    Flac,
}

impl AudioExportFormat {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Mp3 => "mp3",
            Self::Ogg => "ogg",
            Self::Wav => "wav",
            Self::M4a => "m4a",
            Self::Flac => "flac",
        }
    }

    pub fn ffmpeg_args(self) -> &'static [&'static str] {
        match self {
            Self::Mp3 => &["-c:a", "libmp3lame", "-b:a", "320k"],
            Self::Ogg => &["-c:a", "libvorbis", "-q:a", "6"],
            Self::Wav => &["-c:a", "pcm_s16le"],
            Self::M4a => &["-c:a", "aac", "-b:a", "256k", "-movflags", "+faststart"],
            Self::Flac => &["-c:a", "flac"],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioExportOptions {
    #[serde(default)]
    pub format: AudioExportFormat,
    /// `None` exports the active Mixer balance (respecting mutes & volumes);
    /// `Some(track_id)` exports just that single isolated channel.
    #[serde(default)]
    pub track_id: Option<String>,
    #[serde(default = "default_speed")]
    pub speed: f32,
    #[serde(default)]
    pub fade_in_secs: f32,
    #[serde(default)]
    pub fade_out_secs: f32,
    pub copy_to_clipboard: bool,
    pub output_path: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GrabFrameOptions {
    pub timestamp_secs: f64,
    #[serde(default)]
    pub aspect_ratio: AspectRatio,
    #[serde(default = "default_crop_x")]
    pub crop_x: f32,
    #[serde(default = "default_split_cam_x")]
    pub split_cam_x: f32,
    #[serde(default = "default_split_cam_y")]
    pub split_cam_y: f32,
    #[serde(default)]
    pub subtitles: Option<SubtitleExportPayload>,
    #[serde(default)]
    pub top_text: String,
    #[serde(default)]
    pub bottom_text: String,
    #[serde(default)]
    pub watermark: bool,
    pub copy_to_clipboard: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExtractedTrackFile {
    pub track_id: String,
    pub label: String,
    pub kind: AudioTrackKind,
    pub file_path: String,
}

pub fn find_ffmpeg() -> PathBuf {
    if let Ok(exe) = std::env::var("CLIPPY_FFMPEG") {
        let p = PathBuf::from(exe);
        if p.exists() {
            return p;
        }
    }
    // Prefer a bundled ffmpeg.exe shipped alongside Clippy so external PATH updates never break us
    if let Ok(cur) = std::env::current_exe() {
        if let Some(dir) = cur.parent() {
            let bundled = dir.join("ffmpeg.exe");
            if bundled.exists() {
                return bundled;
            }
        }
    }
    if let Ok(output) = new_hidden_cmd("where").arg("ffmpeg").output() {
        if output.status.success() {
            if let Some(first) = String::from_utf8_lossy(&output.stdout).lines().next() {
                let p = PathBuf::from(first.trim());
                if p.exists() {
                    return p;
                }
            }
        }
    }
    PathBuf::from("ffmpeg")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum VideoEncoder {
    Nvenc,
    Amf,
    Qsv,
    X264,
}

static PREFERRED_VIDEO_ENCODER: OnceLock<VideoEncoder> = OnceLock::new();

pub(crate) fn preferred_video_encoder() -> VideoEncoder {
    *PREFERRED_VIDEO_ENCODER.get_or_init(|| {
        let caps = crate::hardware::probe_hardware_capabilities();
        let name = caps.h264_name.unwrap_or_default().to_ascii_lowercase();
        if name.contains("nvidia") {
            VideoEncoder::Nvenc
        } else if name.contains("amd") || name.contains("radeon") {
            VideoEncoder::Amf
        } else if name.contains("intel") || name.contains("quick sync") {
            VideoEncoder::Qsv
        } else {
            VideoEncoder::X264
        }
    })
}

pub(crate) fn push_video_encode_args(
    args: &mut Vec<String>,
    encoder: VideoEncoder,
    target_bitrate_kbps: Option<u32>,
) {
    match (encoder, target_bitrate_kbps) {
        (VideoEncoder::Nvenc, None) => {
            args.extend(
                ["-c:v", "h264_nvenc", "-preset", "p2", "-cq", "20", "-pix_fmt", "yuv420p"]
                    .into_iter()
                    .map(String::from),
            );
        }
        (VideoEncoder::Amf, None) => {
            args.extend(
                [
                    "-c:v", "h264_amf", "-quality", "speed", "-rc", "cqp", "-qp_i", "20",
                    "-qp_p", "20", "-pix_fmt", "yuv420p",
                ]
                .into_iter()
                .map(String::from),
            );
        }
        (VideoEncoder::Qsv, None) => {
            args.extend(
                [
                    "-c:v",
                    "h264_qsv",
                    "-preset",
                    "faster",
                    "-global_quality",
                    "20",
                    "-pix_fmt",
                    "yuv420p",
                ]
                .into_iter()
                .map(String::from),
            );
        }
        (VideoEncoder::X264, None) => {
            args.extend(
                [
                    "-c:v",
                    "libx264",
                    "-preset",
                    "veryfast",
                    "-crf",
                    "20",
                    "-pix_fmt",
                    "yuv420p",
                ]
                .into_iter()
                .map(String::from),
            );
        }
        (enc, Some(video_kbps)) => {
            let maxrate = format!("{}k", (video_kbps as f64 * 1.15) as u32);
            let bufsize = format!("{}k", video_kbps * 2);
            let bv = format!("{video_kbps}k");
            match enc {
                VideoEncoder::Nvenc => {
                    args.extend(
                        [
                            "-c:v", "h264_nvenc", "-preset", "p2", "-b:v", &bv, "-maxrate",
                            &maxrate, "-bufsize", &bufsize, "-pix_fmt", "yuv420p",
                        ]
                        .into_iter()
                        .map(String::from),
                    );
                }
                VideoEncoder::Amf => {
                    args.extend(
                        [
                            "-c:v", "h264_amf", "-quality", "balanced", "-rc", "vbr_peak", "-b:v",
                            &bv, "-maxrate", &maxrate, "-bufsize", &bufsize, "-pix_fmt",
                            "yuv420p",
                        ]
                        .into_iter()
                        .map(String::from),
                    );
                }
                VideoEncoder::Qsv => {
                    args.extend(
                        [
                            "-c:v", "h264_qsv", "-preset", "medium", "-b:v", &bv, "-maxrate",
                            &maxrate, "-bufsize", &bufsize, "-pix_fmt", "yuv420p",
                        ]
                        .into_iter()
                        .map(String::from),
                    );
                }
                VideoEncoder::X264 => {
                    args.extend(
                        [
                            "-c:v", "libx264", "-preset", "veryfast", "-b:v", &bv, "-maxrate",
                            &maxrate, "-bufsize", &bufsize, "-pix_fmt", "yuv420p",
                        ]
                        .into_iter()
                        .map(String::from),
                    );
                }
            }
        }
    }
}

pub fn new_hidden_cmd(program: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS);
    cmd
}

pub fn generate_thumbnail(video_path: &Path, out_jpg: &Path) -> Result<PathBuf> {
    generate_thumbnail_at(video_path, out_jpg, 0.5)
}

/// Captures a single JPEG thumbnail at `timestamp_secs` (clamped safely with a first-frame fallback).
pub fn generate_thumbnail_at(
    video_path: &Path,
    out_jpg: &Path,
    timestamp_secs: f64,
) -> Result<PathBuf> {
    if let Some(parent) = out_jpg.parent() {
        fs::create_dir_all(parent)?;
    }
    let ffmpeg = find_ffmpeg();
    let ts = format!("{:.3}", timestamp_secs.max(0.0));
    let status = new_hidden_cmd(&ffmpeg)
        .args([
            "-y",
            "-v",
            "error",
            "-an",
            "-sn",
            "-dn",
            "-ss",
            &ts,
            "-i",
            &video_path.to_string_lossy(),
            "-frames:v",
            "1",
            "-vf",
            "scale=480:-2",
            "-q:v",
            "4",
            &out_jpg.to_string_lossy(),
        ])
        .status()
        .context("failed spawning ffmpeg for thumbnail")?;

    if !status.success() || !fs::metadata(out_jpg).map(|m| m.len() > 0).unwrap_or(false) {
        // Fallback to first frame for very short clips or edge timestamps
        let status2 = new_hidden_cmd(&ffmpeg)
            .args([
                "-y",
                "-v",
                "error",
                "-an",
                "-sn",
                "-dn",
                "-i",
                &video_path.to_string_lossy(),
                "-frames:v",
                "1",
                "-vf",
                "scale=480:-2",
                "-q:v",
                "4",
                &out_jpg.to_string_lossy(),
            ])
            .status()?;
        if !status2.success() {
            bail!("ffmpeg failed generating thumbnail");
        }
    }
    Ok(out_jpg.to_path_buf())
}

/// Generates a cached horizontal 10-frame filmstrip JPEG for the timeline scrubber.
/// Uses 10 direct keyframe seeks in a single FFmpeg call so even multi-minute recordings
/// decode only 10 frames (~350ms first time, instant from disk cache afterwards).
pub fn generate_filmstrip(clip_id: &str, video_path: &Path, duration_secs: f64) -> Result<PathBuf> {
    let out_dir = AppConfig::cache_dir().join("filmstrips");
    fs::create_dir_all(&out_dir)?;
    let out_jpg = out_dir.join(format!("{clip_id}.jpg"));
    if out_jpg.exists() {
        return Ok(out_jpg);
    }

    const TILES: usize = 10;
    let dur = duration_secs.max(1.0);
    let ffmpeg = find_ffmpeg();
    let video_str = video_path.to_string_lossy().to_string();
    let tmp_jpg = out_dir.join(format!("{clip_id}.{}.tmp.jpg", Uuid::new_v4().simple()));
    let tmp_str = tmp_jpg.to_string_lossy().to_string();

    // Fast path: 10 direct keyframe seeks (decodes only 10 frames total instead of the entire video)
    if dur >= 2.0 {
        let mut args: Vec<String> = vec!["-y".into(), "-v".into(), "error".into()];
        let mut fc = String::with_capacity(768);
        let mut inputs = String::with_capacity(64);
        let max_seek = (dur - 0.5).max(0.0);

        for i in 0..TILES {
            let t = (((i as f64) + 0.5) * (dur / TILES as f64)).min(max_seek);
            args.extend([
                "-an".into(),
                "-sn".into(),
                "-dn".into(),
                "-threads".into(),
                "1".into(),
                "-skip_frame".into(),
                "nokey".into(),
                "-ss".into(),
                format!("{t:.3}"),
                "-noaccurate_seek".into(),
                "-i".into(),
                video_str.clone(),
            ]);
            fc.push_str(&format!(
                "[{i}:v]scale=160:90:force_original_aspect_ratio=increase,crop=160:90[v{i}];"
            ));
            inputs.push_str(&format!("[v{i}]"));
        }
        fc.push_str(&format!("{inputs}hstack=inputs={TILES}"));
        args.extend([
            "-filter_complex".into(),
            fc,
            "-frames:v".into(),
            "1".into(),
            "-q:v".into(),
            "5".into(),
            tmp_str.clone(),
        ]);

        if let Ok(status) = new_hidden_cmd(&ffmpeg).args(&args).status() {
            if status.success() && fs::metadata(&tmp_jpg).map(|m| m.len() > 0).unwrap_or(false) {
                let _ = fs::rename(&tmp_jpg, &out_jpg);
                if out_jpg.exists() {
                    return Ok(out_jpg);
                }
            }
        }
        let _ = fs::remove_file(&tmp_jpg);
    }

    // Fallback for very short clips or containers without a keyframe seek index
    let sample_fps = (TILES as f64 / dur).max(0.05);
    let vf = format!(
        "fps={sample_fps:.4},scale=160:90:force_original_aspect_ratio=increase,crop=160:90,tile={TILES}x1"
    );

    let status = new_hidden_cmd(&ffmpeg)
        .args([
            "-y",
            "-v",
            "error",
            "-an",
            "-sn",
            "-dn",
            "-i",
            &video_str,
            "-vf",
            &vf,
            "-frames:v",
            "1",
            "-q:v",
            "5",
            &tmp_str,
        ])
        .status()
        .context("failed spawning ffmpeg for filmstrip")?;

    if !status.success() || !tmp_jpg.exists() {
        let _ = fs::remove_file(&tmp_jpg);
        bail!("ffmpeg failed generating filmstrip");
    }
    let _ = fs::rename(&tmp_jpg, &out_jpg);
    if !out_jpg.exists() {
        bail!("ffmpeg failed saving filmstrip");
    }
    Ok(out_jpg)
}

/// Computes and caches normalized audio waveform amplitude peaks (`0.0..=1.0`)
/// for Track 0 (Full Mix) so the timeline trimmer visually shows loud moments.
pub fn generate_waveform_peaks(clip_id: &str, video_path: &Path, bars: usize) -> Result<Vec<f32>> {
    let bars = bars.clamp(32, 320);
    let out_dir = AppConfig::cache_dir().join("waveforms");
    fs::create_dir_all(&out_dir)?;
    let cache_path = out_dir.join(format!("{clip_id}_{bars}.json"));

    if cache_path.exists() {
        if let Ok(raw) = fs::read_to_string(&cache_path) {
            if let Ok(cached) = serde_json::from_str::<Vec<f32>>(&raw) {
                if cached.len() == bars {
                    return Ok(cached);
                }
            }
        }
    }

    let ffmpeg = find_ffmpeg();
    let output = new_hidden_cmd(&ffmpeg)
        .args([
            "-v",
            "error",
            "-vn",
            "-sn",
            "-dn",
            "-i",
            &video_path.to_string_lossy(),
            "-map",
            "0:a:0",
            "-ac",
            "1",
            "-ar",
            "2000",
            "-f",
            "f32le",
            "pipe:1",
        ])
        .output()
        .context("failed spawning ffmpeg for audio waveform")?;

    if !output.status.success() || output.stdout.len() < 4 {
        return Ok(vec![0.08; bars]);
    }

    let sample_count = output.stdout.len() / 4;
    let mut samples = Vec::with_capacity(sample_count);
    for chunk in output.stdout.chunks_exact(4) {
        let s = f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
        samples.push(if s.is_finite() { s.abs() } else { 0.0 });
    }

    if samples.is_empty() {
        return Ok(vec![0.08; bars]);
    }

    let mut raw_bars = Vec::with_capacity(bars);
    let mut global_max = 0.0001f32;
    for i in 0..bars {
        let start = (i * samples.len()) / bars;
        let end = (((i + 1) * samples.len()) / bars).max(start + 1).min(samples.len());
        let slice = &samples[start..end];
        let mut sum_sq = 0.0f32;
        let mut peak = 0.0f32;
        for &v in slice {
            sum_sq += v * v;
            if v > peak {
                peak = v;
            }
        }
        let rms = (sum_sq / slice.len().max(1) as f32).sqrt();
        // Blend RMS and transient peaks so both speech and sudden spikes pop clearly
        let level = rms * 0.65 + peak * 0.35;
        if level > global_max {
            global_max = level;
        }
        raw_bars.push(level);
    }

    let peaks: Vec<f32> = raw_bars
        .into_iter()
        .map(|v| {
            let norm = (v / global_max).clamp(0.0, 1.0);
            let shaped = norm.powf(0.72);
            ((shaped.clamp(0.04, 1.0)) * 1000.0).round() / 1000.0
        })
        .collect();

    if let Ok(json) = serde_json::to_string(&peaks) {
        let _ = fs::write(&cache_path, json);
    }
    Ok(peaks)
}

/// Computes and caches normalized amplitude peaks per isolated audio track for Editor Mode.
/// Extracts all tracks in parallel so multi-track clips render in ~200ms instead of serially.
pub fn generate_track_waveforms(
    clip: &ClipRecord,
    bars: usize,
) -> Result<HashMap<String, Vec<f32>>> {
    let bars = bars.clamp(32, 320);
    let cache_dir = AppConfig::cache_dir().join("waveforms");
    fs::create_dir_all(&cache_dir)?;
    let cache_path = cache_dir.join(format!("{}_tracks_{bars}.json", clip.id));
    if cache_path.exists() {
        if let Ok(raw) = fs::read_to_string(&cache_path) {
            if let Ok(map) = serde_json::from_str::<HashMap<String, Vec<f32>>>(&raw) {
                if !map.is_empty() {
                    return Ok(map);
                }
            }
        }
    }

    let isolated: Vec<_> = clip
        .tracks
        .iter()
        .filter(|t| t.kind != AudioTrackKind::Mix)
        .collect();
    let targets = if isolated.is_empty() {
        clip.tracks.iter().collect::<Vec<_>>()
    } else {
        isolated
    };

    let ffmpeg = find_ffmpeg();
    let file_path = clip.file_path.as_str();

    let pairs: Vec<(String, Vec<f32>)> = std::thread::scope(|scope| {
        let handles: Vec<_> = targets
            .into_iter()
            .map(|track| {
                let ffmpeg_ref = &ffmpeg;
                scope.spawn(move || {
                    let output = new_hidden_cmd(ffmpeg_ref)
                        .args([
                            "-v",
                            "error",
                            "-vn",
                            "-sn",
                            "-dn",
                            "-i",
                            file_path,
                            "-map",
                            &format!("0:a:{}", track.stream_index),
                            "-ac",
                            "1",
                            "-ar",
                            "2000",
                            "-f",
                            "f32le",
                            "pipe:1",
                        ])
                        .output();

                    let Ok(out) = output else {
                        return (track.id.clone(), vec![0.0; bars]);
                    };
                    if !out.status.success() || out.stdout.len() < 4 {
                        return (track.id.clone(), vec![0.0; bars]);
                    }

                    let sample_count = out.stdout.len() / 4;
                    let mut samples = Vec::with_capacity(sample_count);
                    for chunk in out.stdout.chunks_exact(4) {
                        let s = f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
                        samples.push(if s.is_finite() { s.abs() } else { 0.0 });
                    }
                    if samples.is_empty() {
                        return (track.id.clone(), vec![0.0; bars]);
                    }

                    let mut raw_bars = Vec::with_capacity(bars);
                    let mut max_val = 0.0f32;
                    for i in 0..bars {
                        let s = (i * samples.len()) / bars;
                        let e = (((i + 1) * samples.len()) / bars)
                            .max(s + 1)
                            .min(samples.len());
                        let slice = &samples[s..e];
                        let mut sum_sq = 0.0f32;
                        let mut peak = 0.0f32;
                        for &v in slice {
                            sum_sq += v * v;
                            if v > peak {
                                peak = v;
                            }
                        }
                        let rms = (sum_sq / slice.len().max(1) as f32).sqrt();
                        let lvl = rms * 0.65 + peak * 0.35;
                        if lvl > max_val {
                            max_val = lvl;
                        }
                        raw_bars.push(lvl);
                    }

                    let peaks: Vec<f32> = if max_val < 0.003 {
                        vec![0.0; bars]
                    } else {
                        let norm_denom = max_val.max(0.05);
                        raw_bars
                            .into_iter()
                            .map(|v| {
                                let norm = (v / norm_denom).clamp(0.0, 1.0);
                                let shaped = norm.powf(0.75);
                                (shaped * 1000.0).round() / 1000.0
                            })
                            .collect()
                    };
                    (track.id.clone(), peaks)
                })
            })
            .collect();

        handles
            .into_iter()
            .filter_map(|h| h.join().ok())
            .collect()
    });

    let result: HashMap<String, Vec<f32>> = pairs.into_iter().collect();

    if let Ok(json) = serde_json::to_string(&result) {
        let _ = fs::write(&cache_path, json);
    }
    Ok(result)
}

/// Demuxes each isolated audio track (Game, Discord, Mic, etc.) into cached `.m4a`
/// files using `-c:a copy` (zero re-encoding, ~30ms) so the UI's Web Audio mixer
/// can independently mute and adjust every track in real time.
pub fn extract_isolated_audio_tracks(clip: &ClipRecord) -> Result<Vec<ExtractedTrackFile>> {
    let cache_dir = AppConfig::cache_dir().join("tracks").join(&clip.id);
    fs::create_dir_all(&cache_dir)?;

    let isolated: Vec<_> = clip
        .tracks
        .iter()
        .filter(|t| t.kind != AudioTrackKind::Mix)
        .collect();

    let tracks_to_extract = if isolated.is_empty() {
        clip.tracks.iter().collect::<Vec<_>>()
    } else {
        isolated
    };

    let ffmpeg = find_ffmpeg();
    let mut results = Vec::new();
    let mut missing_args = Vec::new();

    for track in &tracks_to_extract {
        let out_file = cache_dir.join(format!("{}.m4a", track.id));
        if !out_file.exists() {
            missing_args.push("-map".to_string());
            missing_args.push(format!("0:a:{}", track.stream_index));
            missing_args.push("-c:a".to_string());
            missing_args.push("copy".to_string());
            missing_args.push(out_file.to_string_lossy().to_string());
        }
        results.push(ExtractedTrackFile {
            track_id: track.id.clone(),
            label: track.label.clone(),
            kind: track.kind,
            file_path: out_file.to_string_lossy().to_string(),
        });
    }

    if !missing_args.is_empty() {
        let mut cmd = new_hidden_cmd(&ffmpeg);
        cmd.args(["-y", "-i", &clip.file_path]);
        cmd.args(&missing_args);
        let output = cmd.output().context("failed running ffmpeg track demux")?;
        if !output.status.success() {
            bail!(
                "ffmpeg demux failed: {}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
    }

    Ok(results)
}

/// Appends mathematically irreversible pixel-redaction filters for all `boxes` onto `filter`
/// using a custom label prefix so multiple clips can safely share one `filter_complex` graph.
pub(crate) fn append_privacy_boxes_filter_prefixed(
    filter: &mut String,
    in_label: &str,
    prefix: &str,
    boxes: &[PrivacyBox],
    vid_w: u32,
    vid_h: u32,
) -> String {
    if boxes.is_empty() {
        return in_label.to_string();
    }
    let vw = vid_w.max(16);
    let vh = vid_h.max(16);
    let mut cur = in_label.to_string();

    for (idx, b) in boxes.iter().enumerate() {
        let x = b.x.clamp(0.0, 0.98);
        let y = b.y.clamp(0.0, 0.98);
        let w = b.w.clamp(0.02, 1.0 - x);
        let h = b.h.clamp(0.02, 1.0 - y);

        let mut px = ((x * vw as f64).round() as u32) & !1;
        let mut py = ((y * vh as f64).round() as u32) & !1;
        let mut pw = ((w * vw as f64).round() as u32) & !1;
        let mut ph = ((h * vh as f64).round() as u32) & !1;

        pw = pw.clamp(4, vw);
        ph = ph.clamp(4, vh);
        if px + pw > vw {
            px = vw.saturating_sub(pw) & !1;
        }
        if py + ph > vh {
            py = vh.saturating_sub(ph) & !1;
        }

        let next = format!("{prefix}pbox{idx}");
        match b.style {
            PrivacyBoxStyle::Solid => {
                // Solid opaque fill: 0 bits of original image entropy remain
                filter.push_str(&format!(
                    "[{cur}]drawbox=x={px}:y={py}:w={pw}:h={ph}:color=0x09090b@1.0:t=fill[{next}];"
                ));
            }
            PrivacyBoxStyle::Frosted => {
                // Irreversible frosted mosaic: extreme area-averaging downscale destroys all text
                // and fine detail before upscaling and Gaussian frosting so AI deblur cannot recover it
                let tiny_w = (pw / 28).clamp(2, 10);
                let tiny_h = (ph / 28).clamp(2, 6);
                let sigma = ((pw.min(ph) as f64) * 0.25).clamp(2.0, 14.0);
                filter.push_str(&format!(
                    "[{cur}]split=2[{prefix}pb{idx}][{prefix}ps{idx}];[{prefix}ps{idx}]crop={pw}:{ph}:{px}:{py},scale={tiny_w}:{tiny_h}:flags=area,scale={pw}:{ph}:flags=neighbor,gblur=sigma={sigma:.1}[{prefix}pf{idx}];[{prefix}pb{idx}][{prefix}pf{idx}]overlay={px}:{py}:shortest=1[{next}];"
                ));
            }
        }
        cur = next;
    }

    cur
}

/// Appends mathematically irreversible pixel-redaction filters for all `boxes` onto `filter`.
/// Returns the output pad label (without brackets) to feed into downstream video filters.
pub(crate) fn append_privacy_boxes_filter(
    filter: &mut String,
    in_label: &str,
    boxes: &[PrivacyBox],
    vid_w: u32,
    vid_h: u32,
) -> String {
    append_privacy_boxes_filter_prefixed(filter, in_label, "", boxes, vid_w, vid_h)
}

static IN_FLIGHT_EXPORTS: OnceLock<Mutex<HashMap<String, Arc<Mutex<()>>>>> = OnceLock::new();

fn export_lock_for_key(key: &str) -> Arc<Mutex<()>> {
    let map = IN_FLIGHT_EXPORTS.get_or_init(|| Mutex::new(HashMap::new()));
    let mut guard = map.lock().unwrap_or_else(|e| e.into_inner());
    if guard.len() > 64 {
        guard.retain(|_, v| Arc::strong_count(v) > 1);
    }
    guard
        .entry(key.to_string())
        .or_insert_with(|| Arc::new(Mutex::new(())))
        .clone()
}

fn parse_aspect_ratio_opt(raw: Option<&str>) -> AspectRatio {
    match raw.unwrap_or("original") {
        "vertical9x16" => AspectRatio::Vertical9x16,
        "vertical9x16_blur" => AspectRatio::Vertical9x16Blur,
        "vertical9x16_split" => AspectRatio::Vertical9x16Split,
        "portrait4x5" => AspectRatio::Portrait4x5,
        "square1x1" => AspectRatio::Square1x1,
        _ => AspectRatio::Original,
    }
}

pub(crate) fn build_kept_segments(
    start: f64,
    end: f64,
    cut_ranges: &[crate::db::CutRange],
) -> Vec<(f64, f64)> {
    let mut cuts: Vec<(f64, f64)> = cut_ranges
        .iter()
        .filter_map(|c| {
            let s = c.start.max(start).min(end);
            let e = c.end.max(start).min(end);
            if e - s > 0.05 {
                Some((s, e))
            } else {
                None
            }
        })
        .collect();
    cuts.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut merged_cuts: Vec<(f64, f64)> = Vec::new();
    for (cs, ce) in cuts {
        if let Some(last) = merged_cuts.last_mut() {
            if cs <= last.1 + 0.02 {
                last.1 = last.1.max(ce);
                continue;
            }
        }
        merged_cuts.push((cs, ce));
    }

    let mut kept_segments: Vec<(f64, f64)> = Vec::new();
    let mut cur = start;
    for (cs, ce) in merged_cuts {
        if cs - cur > 0.05 {
            kept_segments.push((cur, cs));
        }
        cur = cur.max(ce);
    }
    if end - cur > 0.05 {
        kept_segments.push((cur, end));
    }
    if kept_segments.is_empty() {
        kept_segments.push((start, end));
    }
    kept_segments
}

pub(crate) fn unique_export_path(dir: &Path, stem: &str, suffix: &str, ext: &str) -> PathBuf {
    let first = dir.join(format!("{stem}_{suffix}.{ext}"));
    if !first.exists() {
        return first;
    }
    for n in 2..=9999 {
        let candidate = dir.join(format!("{stem}_{suffix}_{n}.{ext}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    dir.join(format!(
        "{stem}_{suffix}_{}.{ext}",
        Uuid::new_v4().to_string().split('-').next().unwrap_or("x")
    ))
}

fn compute_export_cache_hash(
    clip: &ClipRecord,
    edits: &ClipEdits,
    options: &ExportOptions,
) -> String {
    let mut h = Sha256::new();
    h.update(b"clippy-export-v3|");
    h.update(clip.id.as_bytes());
    h.update(clip.file_size_bytes.to_le_bytes());
    if let Ok(ej) = serde_json::to_string(edits) {
        h.update(ej.as_bytes());
    }
    if let Ok(ts) = serde_json::to_string(&options.target_size) {
        h.update(ts.as_bytes());
    }
    if let Ok(ar) = serde_json::to_string(&options.aspect_ratio) {
        h.update(ar.as_bytes());
    }
    h.update(options.crop_x.to_bits().to_le_bytes());
    h.update(options.split_cam_x.to_bits().to_le_bytes());
    h.update(options.split_cam_y.to_bits().to_le_bytes());
    h.update(options.speed.to_bits().to_le_bytes());
    h.update(options.fade_in_secs.to_bits().to_le_bytes());
    h.update(options.fade_out_secs.to_bits().to_le_bytes());
    h.update([u8::from(options.watermark)]);
    if let Some(subs) = &options.subtitles {
        if let Ok(sj) = serde_json::to_string(subs) {
            h.update(sj.as_bytes());
        }
    }
    let digest = h.finalize();
    digest[..6].iter().map(|b| format!("{b:02x}")).collect()
}

fn prune_export_cache(exports_dir: &Path, keep_max: usize) {
    let Ok(rd) = fs::read_dir(exports_dir) else {
        return;
    };
    let mut entries: Vec<(PathBuf, std::time::SystemTime)> = rd
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            p.extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("mp4"))
                .unwrap_or(false)
                && !p
                    .file_name()
                    .and_then(|n| n.to_str())
                    .map(|n| n.contains(".tmp."))
                    .unwrap_or(false)
        })
        .filter_map(|p| {
            let mtime = fs::metadata(&p).ok()?.modified().ok()?;
            Some((p, mtime))
        })
        .collect();
    if entries.len() <= keep_max {
        return;
    }
    entries.sort_by(|a, b| b.1.cmp(&a.1));
    for (old_path, _) in entries.into_iter().skip(keep_max) {
        let _ = fs::remove_file(old_path);
    }
}

/// Pre-renders the default clipboard copy of an edited clip in the background right after Save
/// so clicking Copy in the Library or Editor copies to clipboard instantaneously (< 5 ms).
pub fn prewarm_clipboard_export(clip: &ClipRecord, edits: &ClipEdits, watermark: bool) {
    let subtitles = edits
        .subtitles
        .as_ref()
        .filter(|s| s.style.enabled && !s.words.is_empty())
        .cloned();
    let opts = ExportOptions {
        target_size: ExportTargetSize::Original,
        aspect_ratio: parse_aspect_ratio_opt(edits.aspect_ratio.as_deref()),
        crop_x: edits.crop_x.unwrap_or(0.5),
        split_cam_x: edits.split_cam_x.unwrap_or(0.85),
        split_cam_y: edits.split_cam_y.unwrap_or(0.82),
        speed: edits.speed.unwrap_or(1.0),
        fade_in_secs: edits.fade_in_secs.unwrap_or(0.0),
        fade_out_secs: edits.fade_out_secs.unwrap_or(0.0),
        subtitles,
        watermark,
        copy_to_clipboard: true,
        output_path: None,
    };
    let _ = export_edited_clip_inner(clip, edits, &opts, false, None, &mut |_| {});
}

/// Exports a clip applying non-destructive trim + per-track mute/volume mix,
/// optionally targeting Discord's 10MB / 25MB / 50MB upload limits.
pub fn export_edited_clip(
    clip: &ClipRecord,
    edits: &ClipEdits,
    options: &ExportOptions,
) -> Result<ExportResult> {
    export_edited_clip_inner(
        clip,
        edits,
        options,
        options.copy_to_clipboard,
        None,
        &mut |_| {},
    )
}

/// Exports a clip while emitting progress (`0.0..=1.0`) and honoring a cancellation flag.
pub fn export_edited_clip_with_progress<F: FnMut(f32)>(
    clip: &ClipRecord,
    edits: &ClipEdits,
    options: &ExportOptions,
    cancel: Option<&AtomicBool>,
    mut on_progress: F,
) -> Result<ExportResult> {
    export_edited_clip_inner(
        clip,
        edits,
        options,
        options.copy_to_clipboard,
        cancel,
        &mut on_progress,
    )
}

pub(crate) fn run_ffmpeg_monitored(
    ffmpeg: &Path,
    args: &[String],
    out_path: &Path,
    total_duration_secs: f64,
    cancel: Option<&AtomicBool>,
    on_progress: &mut dyn FnMut(f32),
) -> Result<(bool, bool, String)> {
    let mut cmd = new_hidden_cmd(ffmpeg);
    cmd.args(["-progress", "pipe:1", "-nostats"])
        .args(args)
        .arg(out_path)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = cmd.spawn().context("failed spawning ffmpeg export")?;
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    // Drain stderr on a dedicated thread so FFmpeg can never deadlock on a full pipe buffer
    let stderr_handle = std::thread::spawn(move || {
        let mut buf = String::new();
        if let Some(mut err) = stderr {
            let _ = err.read_to_string(&mut buf);
        }
        buf
    });

    let mut cancelled = false;
    let total_us = (total_duration_secs.max(0.1) * 1_000_000.0) as f64;
    if let Some(out) = stdout {
        let reader = BufReader::new(out);
        for line in reader.lines().map_while(Result::ok) {
            if cancel.map(|c| c.load(Ordering::Relaxed)).unwrap_or(false) {
                cancelled = true;
                let _ = child.kill();
                break;
            }
            if let Some(val) = line.strip_prefix("out_time_us=") {
                if let Ok(us) = val.trim().parse::<f64>() {
                    if us >= 0.0 {
                        let pct = (us / total_us).clamp(0.0, 0.99) as f32;
                        on_progress(pct);
                    }
                }
            } else if line.trim() == "progress=end" {
                on_progress(1.0);
            }
        }
    }

    if !cancelled && cancel.map(|c| c.load(Ordering::Relaxed)).unwrap_or(false) {
        cancelled = true;
        let _ = child.kill();
    }

    let status = child.wait().context("failed waiting for ffmpeg export")?;
    let stderr_text = stderr_handle.join().unwrap_or_default();
    Ok((status.success() && !cancelled, cancelled, stderr_text))
}

fn export_edited_clip_inner(
    clip: &ClipRecord,
    edits: &ClipEdits,
    options: &ExportOptions,
    actually_copy_clipboard: bool,
    cancel: Option<&AtomicBool>,
    on_progress: &mut dyn FnMut(f32),
) -> Result<ExportResult> {
    let start = edits.trim_start.max(0.0);
    let end = edits
        .trim_end
        .unwrap_or(clip.duration_secs)
        .min(clip.duration_secs)
        .max(start + 0.1);
    let speed = options.speed.clamp(0.25, 2.0);
    let speed_changed = (speed - 1.0).abs() > 0.01;

    let kept_segments = build_kept_segments(start, end, &edits.cut_ranges);
    let total_kept_secs: f64 = kept_segments.iter().map(|(s, e)| e - s).sum();
    let out_duration = (total_kept_secs / speed as f64).max(0.1);
    let has_cuts = kept_segments.len() > 1
        || (kept_segments[0].0 - start).abs() > 0.05
        || (kept_segments[0].1 - end).abs() > 0.05;

    let cache_hash = if options.output_path.is_none() && options.copy_to_clipboard {
        Some(compute_export_cache_hash(clip, edits, options))
    } else {
        None
    };

    let out_path = match &options.output_path {
        Some(p) => {
            let mut target = p.clone();
            if target.extension().is_none() {
                target.set_extension("mp4");
            }
            let norm = |path: &Path| -> String {
                fs::canonicalize(path)
                    .unwrap_or_else(|_| path.to_path_buf())
                    .to_string_lossy()
                    .replace('/', "\\")
                    .to_ascii_lowercase()
            };
            if norm(&target) == norm(Path::new(&clip.file_path)) {
                anyhow::bail!(
                    "Choose a different filename or folder so your original clip isn't overwritten."
                );
            }
            target
        }
        None => {
            let exports_dir = if options.copy_to_clipboard {
                AppConfig::cache_dir().join("exports")
            } else {
                AppConfig::load_or_default()
                    .map(|c| c.storage.clips_dir.join("Exports"))
                    .unwrap_or_else(|_| AppConfig::cache_dir().join("exports"))
            };
            fs::create_dir_all(&exports_dir)?;
            let safe_title: String = clip
                .title
                .chars()
                .map(|c| {
                    if c.is_alphanumeric() || c == '-' || c == '_' || c == ' ' {
                        c
                    } else {
                        '_'
                    }
                })
                .collect();
            let stem = safe_title.trim().replace(' ', "_");
            let stem = if stem.is_empty() { "clip" } else { stem.as_str() };
            if let Some(ref hash) = cache_hash {
                exports_dir.join(format!("{stem}_{hash}.mp4"))
            } else {
                let suffix = match options.target_size {
                    ExportTargetSize::Original => "edited",
                    ExportTargetSize::Discord10Mb => "discord10mb",
                    ExportTargetSize::Discord20Mb => "discord20mb",
                    ExportTargetSize::Discord25Mb => "discord25mb",
                    ExportTargetSize::Discord50Mb => "discord50mb",
                    ExportTargetSize::Discord100Mb => "discord100mb",
                };
                unique_export_path(&exports_dir, stem, suffix, "mp4")
            }
        }
    };

    // Serialize concurrent requests for the exact same cached clipboard export and return
    // immediately (< 5 ms) if already rendered on disk.
    let cache_lock = cache_hash.as_deref().map(export_lock_for_key);
    let _cache_guard = cache_lock
        .as_ref()
        .map(|l| l.lock().unwrap_or_else(|e| e.into_inner()));
    if cache_hash.is_some() {
        if let Ok(meta) = fs::metadata(&out_path) {
            if meta.len() > 0 {
                let copied = if actually_copy_clipboard {
                    copy_file_to_clipboard(&out_path).is_ok()
                } else {
                    false
                };
                return Ok(ExportResult {
                    output_path: out_path.to_string_lossy().to_string(),
                    file_size_bytes: meta.len(),
                    copied_to_clipboard: copied,
                });
            }
        }
    }

    if let Some(parent) = out_path.parent() {
        fs::create_dir_all(parent)?;
    }

    // Determine which isolated tracks are active (unmuted with gain > 0)
    let isolated: Vec<_> = clip
        .tracks
        .iter()
        .filter(|t| t.kind != AudioTrackKind::Mix)
        .collect();
    let candidate_tracks = if isolated.is_empty() {
        clip.tracks.iter().collect::<Vec<_>>()
    } else {
        isolated
    };

    let active_tracks: Vec<_> = candidate_tracks
        .iter()
        .filter_map(|t| {
            let muted = edits.track_mutes.get(&t.id).copied().unwrap_or(false);
            let vol = edits.track_volumes.get(&t.id).copied().unwrap_or(1.0);
            if muted || vol <= 0.001 {
                None
            } else {
                Some((t.stream_index, vol.clamp(0.0, 2.0)))
            }
        })
        .collect();

    let ffmpeg = find_ffmpeg();
    let mut base_args: Vec<String> = Vec::new();

    let atempo_chain = if !speed_changed {
        String::new()
    } else if speed < 0.5 {
        format!(",atempo=0.5,atempo={:.4}", speed / 0.5)
    } else {
        format!(",atempo={speed:.4}")
    };

    let fade_in = options.fade_in_secs.clamp(0.0, (out_duration as f32 * 0.45).min(5.0));
    let fade_out = options.fade_out_secs.clamp(0.0, (out_duration as f32 * 0.45).min(5.0));
    let mut afade_chain = String::new();
    if fade_in > 0.05 {
        afade_chain.push_str(&format!(",afade=t=in:st=0:d={fade_in:.2}"));
    }
    if fade_out > 0.05 {
        let st = (out_duration - fade_out as f64).max(0.0);
        afade_chain.push_str(&format!(",afade=t=out:st={st:.2}:d={fade_out:.2}"));
    }

    let has_audio = !active_tracks.is_empty();
    let audio_unmodified = has_audio
        && !speed_changed
        && fade_in <= 0.05
        && fade_out <= 0.05
        && clip.tracks.iter().any(|t| t.stream_index == 0)
        && candidate_tracks.iter().all(|t| {
            !edits.track_mutes.get(&t.id).copied().unwrap_or(false)
                && (edits.track_volumes.get(&t.id).copied().unwrap_or(1.0) - 1.0).abs() <= 0.01
        });
    let copy_audio = audio_unmodified && !has_cuts && options.target_size == ExportTargetSize::Original;
    let is_trimmed = has_cuts || start > 0.05 || (clip.duration_secs - end) > 0.05;
    let (play_res_x, play_res_y) = aspect_ratio_output_dims(
        options.aspect_ratio,
        clip.width.max(1280),
        clip.height.max(720),
        None,
    );

    let mut post_vf_parts: Vec<String> = Vec::new();
    if speed_changed {
        post_vf_parts.push(format!("setpts=PTS/{speed:.4}"));
    }

    let mut temp_ass_path: Option<PathBuf> = None;
    if let Some(subs) = options.subtitles.as_ref() {
        if subs.style.enabled && !subs.words.is_empty() {
            let subs_dir = AppConfig::cache_dir().join("subtitles");
            let _ = fs::create_dir_all(&subs_dir);
            let ass_file = subs_dir.join(format!("export_{}.ass", Uuid::new_v4()));
            if write_capcut_ass_file(
                &ass_file,
                subs,
                play_res_x,
                play_res_y,
                start,
                end,
                &kept_segments,
                speed,
            )
            .is_ok()
            {
                let escaped = ass_file
                    .to_string_lossy()
                    .replace('\\', "/")
                    .replace(':', "\\:")
                    .replace('\'', "\\'");
                post_vf_parts.push(format!("ass='{escaped}'"));
                temp_ass_path = Some(ass_file);
            }
        }
    }

    let has_privacy_boxes = !edits.privacy_boxes.is_empty();
    let has_aspect_change = options.aspect_ratio != AspectRatio::Original;
    let has_post_vf = !post_vf_parts.is_empty();
    let has_video_graph =
        has_privacy_boxes || has_aspect_change || has_post_vf || options.watermark;
    let needs_video_reencode = is_trimmed || has_video_graph;
    let audio_kbps = if has_audio { 128u32 } else { 0u32 };

    let append_video_pipeline = |filter: &mut String, src_label: &str| {
        let v_redacted = append_privacy_boxes_filter(
            filter,
            src_label,
            &edits.privacy_boxes,
            clip.width,
            clip.height,
        );
        let (v_framed, out_w, out_h) = append_aspect_ratio_filter(
            filter,
            &v_redacted,
            options.aspect_ratio,
            clip.width,
            clip.height,
            None,
            options.crop_x,
            options.split_cam_x,
            options.split_cam_y,
        );
        let v_post = if has_post_vf {
            filter.push_str(&format!("[{v_framed}]{}[vpost];", post_vf_parts.join(",")));
            "vpost".to_string()
        } else {
            v_framed
        };
        let v_final = if options.watermark {
            append_watermark_filter(filter, &v_post, out_w, out_h)
        } else {
            v_post
        };
        filter.push_str(&format!("[{v_final}]null[vout]"));
    };

    if has_cuts {
        // Multi-segment cut & concat inside a single filter_complex graph.
        // Fast-seek past leading trimmed footage so FFmpeg never decodes discarded minutes.
        let seek_base = if kept_segments[0].0 > 1.0 {
            kept_segments[0].0
        } else {
            0.0
        };
        if seek_base > 0.0 {
            base_args.extend(
                ["-y", "-ss", &format!("{seek_base:.3}"), "-i", &clip.file_path]
                    .into_iter()
                    .map(String::from),
            );
        } else {
            base_args.extend(["-y", "-i", &clip.file_path].into_iter().map(String::from));
        }
        let mut filter = String::new();
        let mut concat_inputs = String::new();

        // Mix active audio tracks first into [amix_all] so each cut segment trims the clean mix
        if has_audio {
            if active_tracks.len() == 1 {
                let (idx, vol) = active_tracks[0];
                filter.push_str(&format!("[0:a:{idx}]volume={vol:.3}[amix_all];"));
            } else {
                let mut inputs = String::new();
                for (i, (idx, vol)) in active_tracks.iter().enumerate() {
                    filter.push_str(&format!("[0:a:{idx}]volume={vol:.3}[at{i}];"));
                    inputs.push_str(&format!("[at{i}]"));
                }
                filter.push_str(&format!(
                    "{inputs}amix=inputs={}:duration=longest:dropout_transition=0:normalize=0,alimiter=limit=0.95:attack=5:release=50[amix_all];",
                    active_tracks.len()
                ));
            }
            if kept_segments.len() > 1 {
                let mut split_labels = String::new();
                for i in 0..kept_segments.len() {
                    split_labels.push_str(&format!("[asrc{i}]"));
                }
                filter.push_str(&format!(
                    "[amix_all]asplit={}{split_labels};",
                    kept_segments.len()
                ));
            }
        }

        for (i, (seg_s, seg_e)) in kept_segments.iter().enumerate() {
            let rel_s = (seg_s - seek_base).max(0.0);
            let rel_e = (seg_e - seek_base).max(rel_s + 0.05);
            filter.push_str(&format!(
                "[0:v:0]trim=start={rel_s:.3}:end={rel_e:.3},setpts=PTS-STARTPTS[vs{i}];"
            ));
            concat_inputs.push_str(&format!("[vs{i}]"));
            if has_audio {
                let src = if kept_segments.len() > 1 {
                    format!("[asrc{i}]")
                } else {
                    "[amix_all]".to_string()
                };
                filter.push_str(&format!(
                    "{src}atrim=start={rel_s:.3}:end={rel_e:.3},asetpts=PTS-STARTPTS[as{i}];"
                ));
                concat_inputs.push_str(&format!("[as{i}]"));
            }
        }

        if has_audio {
            filter.push_str(&format!(
                "{concat_inputs}concat=n={}:v=1:a=1[vcat][acat];",
                kept_segments.len()
            ));
            append_video_pipeline(&mut filter, "vcat");
            filter.push(';');
            let a_post = format!("{atempo_chain}{afade_chain}");
            if a_post.is_empty() {
                filter.push_str("[acat]anull[aout]");
            } else {
                filter.push_str(&format!("[acat]{}[aout]", a_post.trim_start_matches(',')));
            }
            base_args.extend(
                ["-filter_complex", &filter, "-map", "[vout]", "-map", "[aout]"]
                    .into_iter()
                    .map(String::from),
            );
        } else {
            filter.push_str(&format!(
                "{concat_inputs}concat=n={}:v=1:a=0[vcat];",
                kept_segments.len()
            ));
            append_video_pipeline(&mut filter, "vcat");
            base_args.extend(
                ["-filter_complex", &filter, "-map", "[vout]", "-an"]
                    .into_iter()
                    .map(String::from),
            );
        }
    } else {
        let start_s = format!("{start:.3}");
        let end_s = format!("{end:.3}");
        base_args.extend(
            ["-y", "-ss", &start_s, "-to", &end_s, "-i", &clip.file_path]
                .into_iter()
                .map(String::from),
        );

        if has_video_graph {
            let mut filter = String::new();
            append_video_pipeline(&mut filter, "0:v:0");

            if copy_audio {
                base_args.extend(
                    ["-filter_complex", &filter, "-map", "[vout]", "-map", "0:a:0"]
                        .into_iter()
                        .map(String::from),
                );
            } else if has_audio {
                filter.push(';');
                if active_tracks.len() == 1 {
                    let (idx, vol) = active_tracks[0];
                    filter.push_str(&format!(
                        "[0:a:{idx}]volume={vol:.3}{atempo_chain}{afade_chain}[aout]"
                    ));
                } else {
                    let mut inputs = String::new();
                    for (i, (idx, vol)) in active_tracks.iter().enumerate() {
                        filter.push_str(&format!("[0:a:{idx}]volume={vol:.3}[a{i}];"));
                        inputs.push_str(&format!("[a{i}]"));
                    }
                    filter.push_str(&format!(
                        "{inputs}amix=inputs={}:duration=longest:dropout_transition=0:normalize=0,alimiter=limit=0.95:attack=5:release=50{atempo_chain}{afade_chain}[aout]",
                        active_tracks.len()
                    ));
                }
                base_args.extend(
                    ["-filter_complex", &filter, "-map", "[vout]", "-map", "[aout]"]
                        .into_iter()
                        .map(String::from),
                );
            } else {
                base_args.extend(
                    ["-filter_complex", &filter, "-map", "[vout]", "-an"]
                        .into_iter()
                        .map(String::from),
                );
            }
        } else if copy_audio {
            base_args.extend(
                ["-map", "0:v:0", "-map", "0:a:0"]
                    .into_iter()
                    .map(String::from),
            );
        } else if has_audio {
            if active_tracks.len() == 1 {
                let (idx, vol) = active_tracks[0];
                let fc = format!("[0:a:{idx}]volume={vol:.3}{atempo_chain}{afade_chain}[aout]");
                base_args.extend(
                    ["-filter_complex", &fc, "-map", "0:v:0", "-map", "[aout]"]
                        .into_iter()
                        .map(String::from),
                );
            } else {
                let mut filter = String::new();
                let mut inputs = String::new();
                for (i, (idx, vol)) in active_tracks.iter().enumerate() {
                    filter.push_str(&format!("[0:a:{idx}]volume={vol:.3}[a{i}];"));
                    inputs.push_str(&format!("[a{i}]"));
                }
                filter.push_str(&format!(
                    "{inputs}amix=inputs={}:duration=longest:dropout_transition=0:normalize=0,alimiter=limit=0.95:attack=5:release=50{atempo_chain}{afade_chain}[aout]",
                    active_tracks.len()
                ));
                base_args.extend(
                    ["-filter_complex", &filter, "-map", "0:v:0", "-map", "[aout]"]
                        .into_iter()
                        .map(String::from),
                );
            }
        } else {
            base_args.extend(["-map", "0:v:0", "-an"].into_iter().map(String::from));
        }
    }

    let (copy_video, target_video_kbps) = match options.target_size {
        ExportTargetSize::Original if !needs_video_reencode => (true, None),
        ExportTargetSize::Original => (false, None),
        target => {
            let max_mb = match target {
                ExportTargetSize::Discord10Mb => 9.5,
                ExportTargetSize::Discord20Mb => 19.0,
                ExportTargetSize::Discord25Mb => 24.0,
                ExportTargetSize::Discord50Mb => 48.5,
                ExportTargetSize::Discord100Mb => 96.0,
                ExportTargetSize::Original => unreachable!(),
            };
            let total_kbps = ((max_mb * 8.0 * 1024.0) / out_duration).floor() as u32;
            let video_kbps = total_kbps.saturating_sub(audio_kbps).max(350);
            (false, Some(video_kbps))
        }
    };

    // Write cached clipboard exports via an atomic temp file so concurrent callers never see partial files
    let write_path = if cache_hash.is_some() {
        let tmp_name = format!(
            "{}.{}.tmp.mp4",
            out_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("clip"),
            Uuid::new_v4().simple()
        );
        out_path.with_file_name(tmp_name)
    } else {
        out_path.clone()
    };

    let mut run_export = |encoder: Option<VideoEncoder>| -> Result<(bool, bool, String)> {
        let mut args = base_args.clone();
        match encoder {
            None => {
                args.push("-c:v".to_string());
                args.push("copy".to_string());
            }
            Some(enc) => {
                push_video_encode_args(&mut args, enc, target_video_kbps);
            }
        }
        if copy_audio {
            args.extend(["-c:a", "copy"].into_iter().map(String::from));
        } else if has_audio {
            args.extend(
                ["-c:a", "aac", "-b:a", &format!("{audio_kbps}k")]
                    .into_iter()
                    .map(String::from),
            );
        }
        args.push("-movflags".to_string());
        args.push("+faststart".to_string());
        run_ffmpeg_monitored(&ffmpeg, &args, &write_path, out_duration, cancel, on_progress)
    };

    let (ok, cancelled, stderr_msg) = if copy_video {
        run_export(None)?
    } else {
        let pref = preferred_video_encoder();
        let (first_ok, first_cancel, first_err) = run_export(Some(pref))?;
        if !first_ok && !first_cancel && pref != VideoEncoder::X264 {
            run_export(Some(VideoEncoder::X264))?
        } else {
            (first_ok, first_cancel, first_err)
        }
    };
    if let Some(ass_p) = temp_ass_path {
        let _ = fs::remove_file(ass_p);
    }
    if cancelled {
        let _ = fs::remove_file(&write_path);
        bail!("Export cancelled");
    }
    if !ok {
        let _ = fs::remove_file(&write_path);
        bail!("ffmpeg export failed: {stderr_msg}");
    }

    if write_path != out_path {
        if fs::rename(&write_path, &out_path).is_err() {
            let _ = fs::copy(&write_path, &out_path);
            let _ = fs::remove_file(&write_path);
        }
        if let Some(dir) = out_path.parent() {
            prune_export_cache(dir, 16);
        }
    }

    let size = fs::metadata(&out_path)?.len();
    let copied = if actually_copy_clipboard {
        copy_file_to_clipboard(&out_path).is_ok()
    } else {
        false
    };

    Ok(ExportResult {
        output_path: out_path.to_string_lossy().to_string(),
        file_size_bytes: size,
        copied_to_clipboard: copied,
    })
}

/// Encodes a tight-packed BGRA8 frame directly to a lossless PNG file in pure Rust.
pub fn save_bgra_png(path: &Path, width: u32, height: u32, bgra: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let expected = (width as usize) * (height as usize) * 4;
    if bgra.len() < expected {
        bail!("BGRA buffer too small for {}x{}", width, height);
    }

    let mut rgba = Vec::with_capacity(expected);
    for px in bgra[..expected].chunks_exact(4) {
        rgba.push(px[2]); // R
        rgba.push(px[1]); // G
        rgba.push(px[0]); // B
        rgba.push(255);   // opaque A
    }

    let file = File::create(path)?;
    let w = BufWriter::new(file);
    let mut encoder = png::Encoder::new(w, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(&rgba)?;
    Ok(())
}

/// Stitches 2 or more clips into a single seamless MP4 montage and registers it in SQLite.
/// Honors every clip's saved trim, middle cut ranges, irreversible privacy blur boxes,
/// per-track audio mutes/volumes (with limiter), and burned-in subtitles.
pub fn stitch_clips(clips: &[ClipRecord], title: &str, config: &AppConfig) -> Result<ClipRecord> {
    if clips.len() < 2 {
        bail!("select at least 2 clips to stitch");
    }

    let first = &clips[0];
    let target_w = first.width.max(1280) & !1;
    let target_h = first.height.max(720) & !1;
    let target_fps = first.fps.max(30);

    let now = Local::now();
    let stamp = now.format("%Y-%m-%d_%H-%M-%S").to_string();
    let clean_title = if title.trim().is_empty() {
        format!("Montage — {}", now.format("%b %d %H:%M"))
    } else {
        title.trim().to_string()
    };

    let out_dir = config.clip_output_dir("Montages");
    fs::create_dir_all(&out_dir)?;
    let out_mp4 = unique_export_path(&out_dir, &format!("Montage_{stamp}"), "stitch", "mp4");

    let ffmpeg = find_ffmpeg();
    let mut base_args: Vec<String> = vec!["-y".to_string()];
    let mut filter = String::new();
    let mut concat_inputs = String::new();
    let mut total_dur = 0.0f64;
    let mut temp_ass_files: Vec<PathBuf> = Vec::new();

    for (i, c) in clips.iter().enumerate() {
        let s = c.edits.trim_start.max(0.0);
        let e = c
            .edits
            .trim_end
            .unwrap_or(c.duration_secs)
            .min(c.duration_secs)
            .max(s + 0.1);
        let kept_segments = build_kept_segments(s, e, &c.edits.cut_ranges);
        let clip_kept_dur: f64 = kept_segments.iter().map(|(a, b)| (b - a).max(0.05)).sum();
        total_dur += clip_kept_dur;

        let has_cuts = kept_segments.len() > 1
            || (kept_segments[0].0 - s).abs() > 0.05
            || (kept_segments[0].1 - e).abs() > 0.05;

        let seek_base = if has_cuts {
            if kept_segments[0].0 > 1.0 {
                kept_segments[0].0
            } else {
                0.0
            }
        } else {
            s
        };

        if has_cuts {
            if seek_base > 0.0 {
                base_args.extend(
                    ["-ss", &format!("{seek_base:.3}"), "-i", &c.file_path]
                        .into_iter()
                        .map(String::from),
                );
            } else {
                base_args.extend(["-i", &c.file_path].into_iter().map(String::from));
            }
        } else {
            base_args.extend(
                [
                    "-ss",
                    &format!("{s:.3}"),
                    "-to",
                    &format!("{e:.3}"),
                    "-i",
                    &c.file_path,
                ]
                .into_iter()
                .map(String::from),
            );
        }

        // Resolve active audio tracks honoring per-track mutes & volumes
        let isolated: Vec<_> = c
            .tracks
            .iter()
            .filter(|t| t.kind != AudioTrackKind::Mix)
            .collect();
        let candidates = if isolated.is_empty() {
            c.tracks.iter().collect::<Vec<_>>()
        } else {
            isolated
        };
        let active_tracks: Vec<(usize, f32)> = candidates
            .iter()
            .filter_map(|t| {
                let muted = c.edits.track_mutes.get(&t.id).copied().unwrap_or(false);
                let vol = c.edits.track_volumes.get(&t.id).copied().unwrap_or(1.0);
                if muted || vol <= 0.001 {
                    None
                } else {
                    Some((t.stream_index, vol.clamp(0.0, 2.0)))
                }
            })
            .collect();

        // 1) Prepare per-clip video + audio after middle cuts
        let (v_after_cuts, a_after_cuts) = if has_cuts {
            if active_tracks.len() == 1 {
                let (idx, vol) = active_tracks[0];
                filter.push_str(&format!("[{i}:a:{idx}]volume={vol:.3}[c{i}_amix];"));
            } else if active_tracks.len() > 1 {
                let mut a_in = String::new();
                for (ti, (idx, vol)) in active_tracks.iter().enumerate() {
                    filter.push_str(&format!("[{i}:a:{idx}]volume={vol:.3}[c{i}_at{ti}];"));
                    a_in.push_str(&format!("[c{i}_at{ti}]"));
                }
                filter.push_str(&format!(
                    "{a_in}amix=inputs={}:duration=longest:dropout_transition=0:normalize=0,alimiter=limit=0.95:attack=5:release=50[c{i}_amix];",
                    active_tracks.len()
                ));
            }
            if !active_tracks.is_empty() && kept_segments.len() > 1 {
                let mut splits = String::new();
                for si in 0..kept_segments.len() {
                    splits.push_str(&format!("[c{i}_asrc{si}]"));
                }
                filter.push_str(&format!(
                    "[c{i}_amix]asplit={}{splits};",
                    kept_segments.len()
                ));
            }

            let mut seg_concat = String::new();
            for (si, (seg_s, seg_e)) in kept_segments.iter().enumerate() {
                let rel_s = (seg_s - seek_base).max(0.0);
                let rel_e = (seg_e - seek_base).max(rel_s + 0.05);
                filter.push_str(&format!(
                    "[{i}:v:0]trim=start={rel_s:.3}:end={rel_e:.3},setpts=PTS-STARTPTS[c{i}_vs{si}];"
                ));
                seg_concat.push_str(&format!("[c{i}_vs{si}]"));
                if !active_tracks.is_empty() {
                    let asrc = if kept_segments.len() > 1 {
                        format!("[c{i}_asrc{si}]")
                    } else {
                        format!("[c{i}_amix]")
                    };
                    filter.push_str(&format!(
                        "{asrc}atrim=start={rel_s:.3}:end={rel_e:.3},asetpts=PTS-STARTPTS[c{i}_as{si}];"
                    ));
                    seg_concat.push_str(&format!("[c{i}_as{si}]"));
                }
            }
            if !active_tracks.is_empty() {
                filter.push_str(&format!(
                    "{seg_concat}concat=n={}:v=1:a=1[c{i}_vcut][c{i}_acut];",
                    kept_segments.len()
                ));
                (format!("c{i}_vcut"), Some(format!("c{i}_acut")))
            } else {
                filter.push_str(&format!(
                    "{seg_concat}concat=n={}:v=1:a=0[c{i}_vcut];",
                    kept_segments.len()
                ));
                (format!("c{i}_vcut"), None)
            }
        } else {
            let a_lbl = if active_tracks.len() == 1 {
                let (idx, vol) = active_tracks[0];
                filter.push_str(&format!("[{i}:a:{idx}]volume={vol:.3}[c{i}_acut];"));
                Some(format!("c{i}_acut"))
            } else if active_tracks.len() > 1 {
                let mut a_in = String::new();
                for (ti, (idx, vol)) in active_tracks.iter().enumerate() {
                    filter.push_str(&format!("[{i}:a:{idx}]volume={vol:.3}[c{i}_at{ti}];"));
                    a_in.push_str(&format!("[c{i}_at{ti}]"));
                }
                filter.push_str(&format!(
                    "{a_in}amix=inputs={}:duration=longest:dropout_transition=0:normalize=0,alimiter=limit=0.95:attack=5:release=50[c{i}_acut];",
                    active_tracks.len()
                ));
                Some(format!("c{i}_acut"))
            } else {
                None
            };
            (format!("{i}:v:0"), a_lbl)
        };

        // 2) Apply irreversible privacy blur boxes BEFORE scaling
        let v_redacted = append_privacy_boxes_filter_prefixed(
            &mut filter,
            &v_after_cuts,
            &format!("c{i}_"),
            &c.edits.privacy_boxes,
            c.width,
            c.height,
        );

        // 3) Optional burned-in subtitles per clip (honoring middle cuts)
        let mut sub_filter = String::new();
        if let Some(subs) = c.edits.subtitles.as_ref() {
            if subs.style.enabled && !subs.words.is_empty() {
                let subs_dir = AppConfig::cache_dir().join("subtitles");
                let _ = fs::create_dir_all(&subs_dir);
                let ass_file = subs_dir.join(format!("stitch_{i}_{}.ass", Uuid::new_v4()));
                if write_capcut_ass_file(
                    &ass_file,
                    subs,
                    target_w,
                    target_h,
                    s,
                    e,
                    &kept_segments,
                    1.0,
                )
                .is_ok()
                {
                    let escaped = ass_file
                        .to_string_lossy()
                        .replace('\\', "/")
                        .replace(':', "\\:")
                        .replace('\'', "\\'");
                    sub_filter = format!(",ass='{escaped}'");
                    temp_ass_files.push(ass_file);
                }
            }
        }

        filter.push_str(&format!(
            "[{v_redacted}]scale={target_w}:{target_h}:force_original_aspect_ratio=decrease:flags=lanczos,pad={target_w}:{target_h}:(ow-iw)/2:(oh-ih)/2,fps={target_fps},setsar=1{sub_filter}[v{i}];"
        ));

        if let Some(a_lbl) = a_after_cuts {
            filter.push_str(&format!(
                "[{a_lbl}]aformat=sample_rates=48000:channel_layouts=stereo[a{i}];"
            ));
        } else {
            // Clip had all tracks muted or no audio: emit clean matching silence so concat never fails
            filter.push_str(&format!(
                "anullsrc=r=48000:cl=stereo,atrim=duration={clip_kept_dur:.3},asetpts=PTS-STARTPTS[a{i}];"
            ));
        }
        concat_inputs.push_str(&format!("[v{i}][a{i}]"));
    }

    filter.push_str(&format!(
        "{concat_inputs}concat=n={}:v=1:a=1[vout][aout]",
        clips.len()
    ));

    base_args.extend(
        ["-filter_complex", &filter, "-map", "[vout]", "-map", "[aout]"]
            .into_iter()
            .map(String::from),
    );

    let run_stitch = |enc: VideoEncoder| -> Result<std::process::Output> {
        let mut args = base_args.clone();
        push_video_encode_args(&mut args, enc, None);
        args.extend(
            ["-c:a", "aac", "-b:a", "160k", "-movflags", "+faststart"]
                .into_iter()
                .map(String::from),
        );
        let mut cmd = new_hidden_cmd(&ffmpeg);
        cmd.args(&args).arg(&out_mp4);
        cmd.output().context("failed running ffmpeg stitch")
    };

    let pref = preferred_video_encoder();
    let first_try = run_stitch(pref)?;
    let output = if !first_try.status.success() && pref != VideoEncoder::X264 {
        run_stitch(VideoEncoder::X264)?
    } else {
        first_try
    };
    for p in temp_ass_files {
        let _ = fs::remove_file(p);
    }
    if !output.status.success() {
        bail!(
            "ffmpeg stitch failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    let clip_id = Uuid::new_v4().to_string();
    let size = fs::metadata(&out_mp4)?.len();
    let thumb_path = AppConfig::cache_dir()
        .join("thumbs")
        .join(format!("{clip_id}.jpg"));
    let thumbnail_path = generate_thumbnail(&out_mp4, &thumb_path)
        .ok()
        .map(|p| p.to_string_lossy().to_string());

    let record = ClipRecord {
        id: clip_id,
        title: clean_title,
        game_name: first.game_name.clone(),
        process_name: first.process_name.clone(),
        file_path: out_mp4.to_string_lossy().to_string(),
        thumbnail_path,
        created_at: now.to_rfc3339(),
        duration_secs: (total_dur * 10.0).round() / 10.0,
        file_size_bytes: size,
        width: target_w,
        height: target_h,
        fps: target_fps,
        codec: "h264".to_string(),
        favorite: false,
        clip_type: "montage".to_string(),
        tags: vec!["montage".to_string()],
        tracks: vec![AudioTrackMeta {
            id: "mix".to_string(),
            stream_index: 0,
            label: "Full Mix".to_string(),
            kind: AudioTrackKind::Mix,
            process_name: None,
        }],
        edits: ClipEdits::default(),
        bookmarks: Vec::new(),
    };

    let db = ClippyDb::open(&AppConfig::db_path())?;
    db.insert_clip(&record)?;
    Ok(record)
}

#[cfg(windows)]
pub fn copy_file_to_clipboard(path: &Path) -> Result<()> {
    use std::ffi::OsStr;
    use std::mem::size_of;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::copy_nonoverlapping;
    use windows::Win32::Foundation::{HANDLE, HGLOBAL};
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
    };
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GHND};
    use windows::Win32::System::Ole::CF_HDROP;
    use windows::Win32::UI::Shell::DROPFILES;

    let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let cleaned = canonical
        .to_string_lossy()
        .trim_start_matches(r"\\?\")
        .to_string();

    let mut wide: Vec<u16> = OsStr::new(&cleaned).encode_wide().collect();
    wide.push(0); // null-terminate path
    wide.push(0); // double-null terminate list

    let total_bytes = size_of::<DROPFILES>() + wide.len() * size_of::<u16>();

    unsafe {
        OpenClipboard(None).context("OpenClipboard failed")?;
        let res = (|| -> Result<()> {
            EmptyClipboard().context("EmptyClipboard failed")?;
            let hglobal: HGLOBAL = GlobalAlloc(GHND, total_bytes).context("GlobalAlloc failed")?;
            let ptr = GlobalLock(hglobal) as *mut u8;
            if ptr.is_null() {
                bail!("GlobalLock returned null");
            }
            let dropfiles = DROPFILES {
                pFiles: size_of::<DROPFILES>() as u32,
                pt: Default::default(),
                fNC: false.into(),
                fWide: true.into(),
            };
            copy_nonoverlapping(
                &dropfiles as *const DROPFILES as *const u8,
                ptr,
                size_of::<DROPFILES>(),
            );
            copy_nonoverlapping(
                wide.as_ptr() as *const u8,
                ptr.add(size_of::<DROPFILES>()),
                wide.len() * size_of::<u16>(),
            );
            let _ = GlobalUnlock(hglobal);
            SetClipboardData(CF_HDROP.0 as u32, HANDLE(hglobal.0))
                .context("SetClipboardData failed")?;
            Ok(())
        })();
        let _ = CloseClipboard();
        res
    }
}

#[cfg(not(windows))]
pub fn copy_file_to_clipboard(_path: &Path) -> Result<()> {
    bail!("clipboard file copy is only supported on Windows")
}

/// Synthesizes Clippy's default warm double-tap confirmation chime as a 16-bit PCM WAV.
fn build_success_chime_wav(volume: f32) -> Vec<u8> {
    const SAMPLE_RATE: u32 = 44_100;
    const DURATION_SECS: f32 = 0.24;
    let vol = volume.clamp(0.0, 1.0);
    let total_samples = (SAMPLE_RATE as f32 * DURATION_SECS) as usize;
    let mut pcm: Vec<i16> = Vec::with_capacity(total_samples);

    for i in 0..total_samples {
        let t = i as f32 / SAMPLE_RATE as f32;
        let mut s = 0.0f32;

        if t < 0.11 {
            let attack = (t / 0.012).min(1.0);
            let decay = (-t * 28.0).exp();
            let tone = (2.0 * std::f32::consts::PI * 392.0 * t).sin();
            s += tone * attack * decay * 0.22;
        }

        if t >= 0.055 {
            let t2 = t - 0.055;
            let attack = (t2 / 0.014).min(1.0);
            let decay = (-t2 * 18.0).exp();
            let tone = (2.0 * std::f32::consts::PI * 587.33 * t2).sin();
            let warmth = 0.12 * (2.0 * std::f32::consts::PI * 293.66 * t2).sin();
            s += (tone + warmth) * attack * decay * 0.24;
        }

        pcm.push(((s * vol).clamp(-1.0, 1.0) * 32767.0) as i16);
    }

    let data_bytes = (pcm.len() * 2) as u32;
    let mut wav = Vec::with_capacity(44 + data_bytes as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    wav.extend_from_slice(b"WAVE");
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    wav.extend_from_slice(&(SAMPLE_RATE * 2).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_bytes.to_le_bytes());
    for sample in pcm {
        wav.extend_from_slice(&sample.to_le_bytes());
    }
    wav
}

/// Scales a 16-bit PCM RIFF WAV buffer in memory by `volume` (`0.0..=1.0`).
/// Properly locates the `fmt ` and `data` chunks even when FFmpeg inserts metadata chunks.
fn scale_pcm16_wav_in_memory(raw: &[u8], volume: f32) -> Option<Vec<u8>> {
    if raw.len() < 44 || &raw[0..4] != b"RIFF" || &raw[8..12] != b"WAVE" {
        return None;
    }
    let vol = volume.clamp(0.0, 1.0);
    let mut pos = 12usize;
    let mut is_pcm16 = false;
    let mut data_range: Option<(usize, usize)> = None;

    while pos + 8 <= raw.len() {
        let id = &raw[pos..pos + 4];
        let size = u32::from_le_bytes([raw[pos + 4], raw[pos + 5], raw[pos + 6], raw[pos + 7]]) as usize;
        let payload_start = pos + 8;
        let payload_end = payload_start.saturating_add(size).min(raw.len());
        if id == b"fmt " && payload_end - payload_start >= 16 {
            let fmt_tag = u16::from_le_bytes([raw[payload_start], raw[payload_start + 1]]);
            let bps = u16::from_le_bytes([raw[payload_start + 14], raw[payload_start + 15]]);
            is_pcm16 = fmt_tag == 1 && bps == 16;
        } else if id == b"data" {
            data_range = Some((payload_start, payload_end));
            break;
        }
        // Chunks are word-aligned (padded to even byte boundaries)
        pos = payload_start.saturating_add(size + (size & 1));
    }

    let (d_start, d_end) = data_range?;
    if !is_pcm16 || d_end <= d_start {
        return None;
    }

    let mut out = raw.to_vec();
    let mut i = d_start;
    while i + 1 < d_end {
        let sample = i16::from_le_bytes([out[i], out[i + 1]]) as f32;
        let scaled = (sample * vol).clamp(i16::MIN as f32, i16::MAX as f32) as i16;
        let bytes = scaled.to_le_bytes();
        out[i] = bytes[0];
        out[i + 1] = bytes[1];
        i += 2;
    }
    Some(out)
}

/// Converts any user-chosen sound file (`.wav`, `.mp3`, `.ogg`, `.m4a`, `.flac`) into a
/// trimmed (max 5s) 44.1kHz 16-bit PCM WAV cached in Clippy's cache folder for instant playback.
pub fn prepare_custom_save_sound(source_path: &Path) -> Result<String> {
    if !source_path.exists() {
        bail!("Selected sound file does not exist");
    }
    let cache_dir = AppConfig::cache_dir();
    fs::create_dir_all(&cache_dir)?;
    let out_wav = cache_dir.join("custom_save_sound.wav");

    let ffmpeg = find_ffmpeg();
    let out = new_hidden_cmd(&ffmpeg)
        .args([
            "-y",
            "-i",
            &source_path.to_string_lossy(),
            "-t",
            "5.0",
            "-vn",
            "-ar",
            "44100",
            "-ac",
            "2",
            "-c:a",
            "pcm_s16le",
            &out_wav.to_string_lossy(),
        ])
        .output()
        .context("failed running ffmpeg to convert custom sound")?;

    if !out.status.success() || !out_wav.exists() {
        bail!(
            "Could not load sound file: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    Ok(out_wav.to_string_lossy().to_string())
}

// Keeps the latest WAV buffer alive across PlaySoundW SND_ASYNC playback
static ACTIVE_SAVE_WAV: OnceLock<Mutex<Vec<u8>>> = OnceLock::new();

#[cfg(windows)]
pub fn play_save_sound(volume: f32, custom_path: Option<&str>) {
    if volume <= 0.01 {
        return;
    }
    use windows::core::PCWSTR;
    use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};

    const MAX_CUSTOM_SOUND_BYTES: u64 = 10 * 1024 * 1024;
    let wav_bytes = custom_path
        .filter(|p| !p.trim().is_empty())
        .filter(|p| {
            fs::metadata(p)
                .map(|m| m.is_file() && m.len() <= MAX_CUSTOM_SOUND_BYTES)
                .unwrap_or(false)
        })
        .and_then(|p| fs::read(p).ok())
        .and_then(|raw| scale_pcm16_wav_in_memory(&raw, volume))
        .unwrap_or_else(|| build_success_chime_wav(volume));

    let cell = ACTIVE_SAVE_WAV.get_or_init(|| Mutex::new(Vec::new()));
    let mut guard = cell.lock().unwrap();
    unsafe {
        let _ = PlaySoundW(PCWSTR::null(), None, SND_ASYNC);
    }
    *guard = wav_bytes;
    unsafe {
        let _ = PlaySoundW(
            PCWSTR(guard.as_ptr() as *const u16),
            None,
            SND_MEMORY | SND_ASYNC | SND_NODEFAULT,
        );
    }
}

#[cfg(not(windows))]
pub fn play_save_sound(_volume: f32, _custom_path: Option<&str>) {}

pub(crate) fn find_caption_font_escaped() -> String {
    let candidates = [
        r"C:\Windows\Fonts\impact.ttf",
        r"C:\Windows\Fonts\arialbd.ttf",
        r"C:\Windows\Fonts\segoeuib.ttf",
    ];
    let chosen = candidates
        .iter()
        .find(|p| Path::new(p).exists())
        .copied()
        .unwrap_or(r"C:\Windows\Fonts\arialbd.ttf");
    chosen.replace('\\', "/").replace(':', "\\:")
}

pub(crate) fn escape_ffmpeg_drawtext(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 8);
    for ch in input.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            ':' => out.push_str("\\:"),
            '\'' => out.push('\u{2019}'), // curly apostrophe avoids FFmpeg single-quote termination
            '%' => out.push_str("\\%"),
            '\n' | '\r' => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

fn wrap_caption_lines(text: &str, max_chars: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        if current.is_empty() {
            current.push_str(word);
        } else if current.chars().count() + 1 + word.chars().count() <= max_chars {
            current.push(' ');
            current.push_str(word);
        } else {
            lines.push(std::mem::take(&mut current));
            current.push_str(word);
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

pub(crate) fn build_caption_drawtext_filters(
    top_text: &str,
    bottom_text: &str,
    target_width: u32,
) -> Vec<String> {
    let mut filters = Vec::new();
    let font = find_caption_font_escaped();
    let font_size = ((target_width as f32) * 0.068).round().clamp(20.0, 76.0) as u32;
    let border_w = ((font_size as f32) * 0.09).round().clamp(2.0, 5.0) as u32;
    let line_step = ((font_size as f32) * 1.18).round() as u32;
    let max_chars = ((target_width as f32 * 0.88) / (font_size as f32 * 0.56))
        .round()
        .clamp(14.0, 32.0) as usize;

    let top = top_text.trim().to_uppercase();
    if !top.is_empty() {
        for (idx, line) in wrap_caption_lines(&top, max_chars).iter().enumerate() {
            let esc = escape_ffmpeg_drawtext(line);
            let y_off = (idx as u32) * line_step;
            filters.push(format!(
                "drawtext=fontfile='{font}':text='{esc}':fontcolor=white:fontsize={font_size}:borderw={border_w}:bordercolor=black:x=(w-text_w)/2:y=max(10\\,h*0.04)+{y_off}"
            ));
        }
    }
    let bottom = bottom_text.trim().to_uppercase();
    if !bottom.is_empty() {
        let lines = wrap_caption_lines(&bottom, max_chars);
        let count = lines.len();
        for (idx, line) in lines.iter().enumerate() {
            let esc = escape_ffmpeg_drawtext(line);
            let from_bottom = ((count - 1 - idx) as u32) * line_step;
            filters.push(format!(
                "drawtext=fontfile='{font}':text='{esc}':fontcolor=white:fontsize={font_size}:borderw={border_w}:bordercolor=black:x=(w-text_w)/2:y=h-text_h-max(12\\,h*0.05)-{from_bottom}"
            ));
        }
    }
    filters
}

/// Computes target `(width, height)` for an export aspect ratio (always even pixels).
pub(crate) fn aspect_ratio_output_dims(
    aspect_ratio: AspectRatio,
    src_w: u32,
    src_h: u32,
    gif_target_width: Option<u32>,
) -> (u32, u32) {
    let even = |v: u32| -> u32 { (v.max(2) / 2) * 2 };
    match (aspect_ratio, gif_target_width) {
        (AspectRatio::Original, Some(gw)) => {
            let w = even(gw);
            let h = if src_w > 0 && src_h > 0 {
                even(((w as f64) * (src_h as f64) / (src_w as f64)).round() as u32)
            } else {
                even((w * 9) / 16)
            };
            (w, h)
        }
        (AspectRatio::Original, None) => (even(src_w.max(1280)), even(src_h.max(720))),
        (
            AspectRatio::Vertical9x16 | AspectRatio::Vertical9x16Blur | AspectRatio::Vertical9x16Split,
            Some(gw),
        ) => {
            let w = even(gw);
            let h = even(((w as f64) * 16.0 / 9.0).round() as u32);
            (w, h)
        }
        (
            AspectRatio::Vertical9x16 | AspectRatio::Vertical9x16Blur | AspectRatio::Vertical9x16Split,
            None,
        ) => (1080, 1920),
        (AspectRatio::Portrait4x5, Some(gw)) => {
            let w = even(gw);
            let h = even(((w as f64) * 5.0 / 4.0).round() as u32);
            (w, h)
        }
        (AspectRatio::Portrait4x5, None) => (1080, 1350),
        (AspectRatio::Square1x1, Some(gw)) => {
            let s = even(gw);
            (s, s)
        }
        (AspectRatio::Square1x1, None) => (1080, 1080),
    }
}

/// Appends aspect-ratio framing (pannable crop, blurred 9:16 fit, or stacked Gameplay + HUD/Cam)
/// onto a `filter_complex` graph, always normalizing to `setsar=1`.
pub(crate) fn append_aspect_ratio_filter(
    filter: &mut String,
    in_label: &str,
    aspect_ratio: AspectRatio,
    src_w: u32,
    src_h: u32,
    gif_target_width: Option<u32>,
    crop_x: f32,
    split_cam_x: f32,
    split_cam_y: f32,
) -> (String, u32, u32) {
    let (out_w, out_h) = aspect_ratio_output_dims(aspect_ratio, src_w, src_h, gif_target_width);
    let cx = crop_x.clamp(0.0, 1.0);
    match aspect_ratio {
        AspectRatio::Original => (in_label.to_string(), out_w, out_h),
        AspectRatio::Vertical9x16 => {
            filter.push_str(&format!(
                "[{in_label}]crop=w=trunc(min(iw\\,ih*9/16)/2)*2:h=trunc(min(ih\\,iw*16/9)/2)*2:x=trunc((iw-out_w)*{cx:.4}/2)*2:y=trunc((ih-out_h)/4)*2,scale={out_w}:{out_h}:flags=lanczos,setsar=1[ar_out];"
            ));
            ("ar_out".to_string(), out_w, out_h)
        }
        AspectRatio::Vertical9x16Blur => {
            let sigma = ((out_h as f32) * 0.015).round().clamp(10.0, 28.0) as u32;
            filter.push_str(&format!(
                "[{in_label}]split=2[ar_bg_src][ar_fg_src];\
                 [ar_bg_src]scale={out_w}:{out_h}:force_original_aspect_ratio=increase:flags=lanczos,crop={out_w}:{out_h},gblur=sigma={sigma},eq=brightness=-0.12:saturation=0.9,setsar=1[ar_bg];\
                 [ar_fg_src]scale={out_w}:{out_h}:force_original_aspect_ratio=decrease:flags=lanczos,setsar=1[ar_fg];\
                 [ar_bg][ar_fg]overlay=(W-w)/2:(H-h)/2,setsar=1[ar_out];"
            ));
            ("ar_out".to_string(), out_w, out_h)
        }
        AspectRatio::Vertical9x16Split => {
            // Top 62%: pannable gameplay frame; Bottom 38%: zoomed HUD / facecam region
            let top_h = ((out_h * 62 / 100) / 2) * 2;
            let bot_h = out_h.saturating_sub(top_h).max(2);
            let top_ratio = out_w as f64 / top_h as f64;
            let bot_ratio = out_w as f64 / bot_h as f64;
            let cam_x = split_cam_x.clamp(0.0, 1.0);
            let cam_y = split_cam_y.clamp(0.0, 1.0);
            filter.push_str(&format!(
                "[{in_label}]split=2[ar_top_src][ar_bot_src];\
                 [ar_top_src]crop=w=trunc(min(iw\\,ih*{top_ratio:.4})/2)*2:h=trunc(min(ih\\,iw/{top_ratio:.4})/2)*2:x=trunc((iw-out_w)*{cx:.4}/2)*2:y=trunc((ih-out_h)/4)*2,scale={out_w}:{top_h}:flags=lanczos,setsar=1[ar_top];\
                 [ar_bot_src]crop=w=trunc(min(iw*0.42\\,ih*0.38*{bot_ratio:.4})/2)*2:h=trunc(min(ih*0.38\\,iw*0.42/{bot_ratio:.4})/2)*2:x=trunc(max(0\\,min(iw-out_w\\,iw*{cam_x:.4}-out_w/2))/2)*2:y=trunc(max(0\\,min(ih-out_h\\,ih*{cam_y:.4}-out_h/2))/2)*2,scale={out_w}:{bot_h}:flags=lanczos,setsar=1[ar_bot];\
                 [ar_top][ar_bot]vstack=inputs=2,setsar=1[ar_out];"
            ));
            ("ar_out".to_string(), out_w, out_h)
        }
        AspectRatio::Portrait4x5 => {
            filter.push_str(&format!(
                "[{in_label}]crop=w=trunc(min(iw\\,ih*4/5)/2)*2:h=trunc(min(ih\\,iw*5/4)/2)*2:x=trunc((iw-out_w)*{cx:.4}/2)*2:y=trunc((ih-out_h)/4)*2,scale={out_w}:{out_h}:flags=lanczos,setsar=1[ar_out];"
            ));
            ("ar_out".to_string(), out_w, out_h)
        }
        AspectRatio::Square1x1 => {
            filter.push_str(&format!(
                "[{in_label}]crop=w=trunc(min(iw\\,ih)/2)*2:h=trunc(min(iw\\,ih)/2)*2:x=trunc((iw-out_w)*{cx:.4}/2)*2:y=trunc((ih-out_h)/4)*2,scale={out_w}:{out_h}:flags=lanczos,setsar=1[ar_out];"
            ));
            ("ar_out".to_string(), out_w, out_h)
        }
    }
}

const WATERMARK_LOGO_PNG: &[u8] = include_bytes!("../../../apps/ui/src-tauri/icons/icon.png");

fn ensure_watermark_logo_escaped() -> Option<String> {
    let dir = AppConfig::cache_dir();
    fs::create_dir_all(&dir).ok()?;
    let path = dir.join("clippy-watermark-logo.png");
    let needs_write = fs::metadata(&path)
        .map(|m| m.len() != WATERMARK_LOGO_PNG.len() as u64)
        .unwrap_or(true);
    if needs_write {
        fs::write(&path, WATERMARK_LOGO_PNG).ok()?;
    }
    Some(
        path.to_string_lossy()
            .replace('\\', "/")
            .replace(':', "\\:")
            .replace('\'', "\\'"),
    )
}

/// Appends a clean floating Clippy logo + "CLIPPY" wordmark positioned bottom-left,
/// raised ~13.5% from the bottom so Discord/web media controls never cover it.
pub(crate) fn append_watermark_filter(
    filter: &mut String,
    in_label: &str,
    out_w: u32,
    out_h: u32,
) -> String {
    let font = find_caption_font_escaped();
    let short_side = out_w.min(out_h).max(320) as f32;
    let icon_sz = (short_side * 0.026).round().clamp(14.0, 38.0) as u32;
    let font_size = (icon_sz as f32 * 0.78).round().clamp(11.0, 30.0) as u32;
    let margin_x = (short_side * 0.026).round().clamp(10.0, 36.0) as u32;
    let bottom_offset = ((out_h as f32) * 0.135).round().clamp(36.0, 260.0) as u32;
    let y_logo = out_h.saturating_sub(icon_sz + bottom_offset);
    let y_text = y_logo + icon_sz.saturating_sub(font_size) / 2;

    if let Some(logo_esc) = ensure_watermark_logo_escaped() {
        let gap = (icon_sz as f32 * 0.28).round().clamp(4.0, 12.0) as u32;
        let text_x = margin_x + icon_sz + gap;
        filter.push_str(&format!(
            "movie='{logo_esc}',scale={icon_sz}:{icon_sz}:flags=lanczos,format=rgba,colorchannelmixer=aa=0.80[wmlogo];\
             [{in_label}][wmlogo]overlay=x={margin_x}:y={y_logo}[wm_icon];\
             [wm_icon]drawtext=fontfile='{font}':text='CLIPPY':fontsize={font_size}:fontcolor=white@0.80:borderw=1:bordercolor=black@0.45:shadowcolor=black@0.65:shadowx=1:shadowy=2:x={text_x}:y={y_text}[wm_out];"
        ));
    } else {
        filter.push_str(&format!(
            "[{in_label}]drawtext=fontfile='{font}':text='CLIPPY':fontsize={font_size}:fontcolor=white@0.80:borderw=1:bordercolor=black@0.45:shadowcolor=black@0.65:shadowx=1:shadowy=2:x={margin_x}:y={y_text}[wm_out];"
        ));
    }
    "wm_out".to_string()
}

pub(crate) fn clamp_gif_window(
    clip_duration: f64,
    start_secs: f64,
    duration_secs: f64,
) -> (f64, f64) {
    let max_start = (clip_duration - 0.5).max(0.0);
    let start = start_secs.clamp(0.0, max_start);
    let max_dur = (clip_duration - start).clamp(0.5, 10.0);
    let min_dur = max_dur.min(1.0);
    let duration = duration_secs.clamp(min_dur, max_dur);
    (start, duration)
}

/// Exports a crisp looping GIF (1–10s) using FFmpeg two-stage palette optimization,
/// applying Blur boxes, aspect crop, and optional top/bottom caption text.
pub fn export_clip_gif(
    clip: &ClipRecord,
    edits: &ClipEdits,
    options: &GifExportOptions,
) -> Result<ExportResult> {
    let (start, duration) =
        clamp_gif_window(clip.duration_secs, options.start_secs, options.duration_secs);
    let width = (options.width.clamp(240, 800)) & !1;
    let fps = options.fps.clamp(8, 25);

    let out_path = match &options.output_path {
        Some(p) => {
            let mut target = p.clone();
            if target.extension().is_none() {
                target.set_extension("gif");
            }
            target
        }
        None => {
            let exports_dir = if options.copy_to_clipboard {
                AppConfig::cache_dir().join("exports")
            } else {
                AppConfig::load_or_default()
                    .map(|c| c.storage.clips_dir.join("Exports"))
                    .unwrap_or_else(|_| AppConfig::cache_dir().join("exports"))
            };
            fs::create_dir_all(&exports_dir)?;
            let safe_title: String = clip
                .title
                .chars()
                .map(|c| {
                    if c.is_alphanumeric() || c == '-' || c == '_' || c == ' ' {
                        c
                    } else {
                        '_'
                    }
                })
                .collect();
            exports_dir.join(format!(
                "{}_{}.gif",
                safe_title.trim().replace(' ', "_"),
                Uuid::new_v4().to_string().split('-').next().unwrap_or("gif")
            ))
        }
    };
    if let Some(parent) = out_path.parent() {
        fs::create_dir_all(parent)?;
    }

    let mut filter = String::new();
    let v_after_blur = append_privacy_boxes_filter(
        &mut filter,
        "0:v:0",
        &edits.privacy_boxes,
        clip.width,
        clip.height,
    );

    let (v_framed, out_w, out_h) = append_aspect_ratio_filter(
        &mut filter,
        &v_after_blur,
        options.aspect_ratio,
        clip.width,
        clip.height,
        Some(width),
        options.crop_x,
        options.split_cam_x,
        options.split_cam_y,
    );

    let mut post: Vec<String> = Vec::new();
    if options.aspect_ratio == AspectRatio::Original {
        post.push(format!("scale={width}:-2:flags=lanczos,setsar=1"));
    }
    post.push(format!("fps={fps}"));
    post.extend(build_caption_drawtext_filters(
        &options.top_text,
        &options.bottom_text,
        out_w,
    ));

    filter.push_str(&format!("[{v_framed}]{}[gpre];", post.join(",")));
    let v_gif_src = if options.watermark {
        append_watermark_filter(&mut filter, "gpre", out_w, out_h)
    } else {
        "gpre".to_string()
    };

    filter.push_str(&format!(
        "[{v_gif_src}]split[g0][g1];[g0]palettegen=stats_mode=diff[gp];[g1][gp]paletteuse=dither=sierra2_4a[gout]"
    ));

    let ffmpeg = find_ffmpeg();
    let output = new_hidden_cmd(&ffmpeg)
        .args([
            "-y",
            "-ss",
            &format!("{start:.3}"),
            "-t",
            &format!("{duration:.3}"),
            "-i",
            &clip.file_path,
            "-filter_complex",
            &filter,
            "-map",
            "[gout]",
            "-loop",
            "0",
        ])
        .arg(&out_path)
        .output()
        .context("failed running ffmpeg GIF export")?;

    if !output.status.success() {
        bail!(
            "GIF export failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    let size = fs::metadata(&out_path)?.len();
    let copied = if options.copy_to_clipboard {
        copy_file_to_clipboard(&out_path).is_ok()
    } else {
        false
    };

    Ok(ExportResult {
        output_path: out_path.to_string_lossy().to_string(),
        file_size_bytes: size,
        copied_to_clipboard: copied,
    })
}

/// Exports audio-only from a clip (either the active Mixer balance or one specific track),
/// applying trim, middle cuts, playback speed, and smooth fades in MP3, OGG, WAV, M4A, or FLAC.
pub fn export_clip_audio(
    clip: &ClipRecord,
    edits: &ClipEdits,
    options: &AudioExportOptions,
) -> Result<ExportResult> {
    let start = edits.trim_start.max(0.0);
    let end = edits
        .trim_end
        .unwrap_or(clip.duration_secs)
        .min(clip.duration_secs)
        .max(start + 0.1);
    let speed = options.speed.clamp(0.25, 2.0);
    let speed_changed = (speed - 1.0).abs() > 0.01;

    // Build kept intervals by subtracting any middle cut_ranges from [start, end]
    let mut cuts: Vec<(f64, f64)> = edits
        .cut_ranges
        .iter()
        .filter_map(|c| {
            let s = c.start.max(start).min(end);
            let e = c.end.max(start).min(end);
            if e - s > 0.05 {
                Some((s, e))
            } else {
                None
            }
        })
        .collect();
    cuts.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut merged_cuts: Vec<(f64, f64)> = Vec::new();
    for (cs, ce) in cuts {
        if let Some(last) = merged_cuts.last_mut() {
            if cs <= last.1 + 0.02 {
                last.1 = last.1.max(ce);
                continue;
            }
        }
        merged_cuts.push((cs, ce));
    }

    let mut kept_segments: Vec<(f64, f64)> = Vec::new();
    let mut cur = start;
    for (cs, ce) in merged_cuts {
        if cs - cur > 0.05 {
            kept_segments.push((cur, cs));
        }
        cur = cur.max(ce);
    }
    if end - cur > 0.05 {
        kept_segments.push((cur, end));
    }
    if kept_segments.is_empty() {
        kept_segments.push((start, end));
    }

    let total_kept_secs: f64 = kept_segments.iter().map(|(s, e)| e - s).sum();
    let out_duration = (total_kept_secs / speed as f64).max(0.1);
    let has_cuts = kept_segments.len() > 1
        || (kept_segments[0].0 - start).abs() > 0.05
        || (kept_segments[0].1 - end).abs() > 0.05;

    // Select either a single requested track or all unmuted tracks from the Mixer
    let active_tracks: Vec<(usize, f32)> = if let Some(ref tid) = options.track_id {
        let track = clip
            .tracks
            .iter()
            .find(|t| t.id == *tid)
            .ok_or_else(|| anyhow::anyhow!("Selected audio track not found in this clip"))?;
        let vol = edits.track_volumes.get(&track.id).copied().unwrap_or(1.0).clamp(0.05, 2.0);
        vec![(track.stream_index, vol)]
    } else {
        let isolated: Vec<_> = clip
            .tracks
            .iter()
            .filter(|t| t.kind != AudioTrackKind::Mix)
            .collect();
        let candidates = if isolated.is_empty() {
            clip.tracks.iter().collect::<Vec<_>>()
        } else {
            isolated
        };
        candidates
            .into_iter()
            .filter_map(|t| {
                let muted = edits.track_mutes.get(&t.id).copied().unwrap_or(false);
                let vol = edits.track_volumes.get(&t.id).copied().unwrap_or(1.0);
                if muted || vol <= 0.001 {
                    None
                } else {
                    Some((t.stream_index, vol.clamp(0.0, 2.0)))
                }
            })
            .collect()
    };

    if active_tracks.is_empty() {
        bail!("All audio tracks are muted — unmute at least one track or pick a specific channel.");
    }

    let ext = options.format.extension();
    let out_path = match &options.output_path {
        Some(p) => {
            let mut target = p.clone();
            if target.extension().is_none() {
                target.set_extension(ext);
            }
            target
        }
        None => {
            let exports_dir = if options.copy_to_clipboard {
                AppConfig::cache_dir().join("exports")
            } else {
                AppConfig::load_or_default()
                    .map(|c| c.storage.clips_dir.join("Exports"))
                    .unwrap_or_else(|_| AppConfig::cache_dir().join("exports"))
            };
            fs::create_dir_all(&exports_dir)?;
            let safe_title: String = clip
                .title
                .chars()
                .map(|c| {
                    if c.is_alphanumeric() || c == '-' || c == '_' || c == ' ' {
                        c
                    } else {
                        '_'
                    }
                })
                .collect();
            let track_tag = options
                .track_id
                .as_deref()
                .and_then(|id| clip.tracks.iter().find(|t| t.id == id))
                .map(|t| {
                    t.label
                        .chars()
                        .map(|c| if c.is_alphanumeric() { c } else { '_' })
                        .collect::<String>()
                })
                .unwrap_or_else(|| "audio".to_string());
            exports_dir.join(format!(
                "{}_{}_{}.{ext}",
                safe_title.trim().replace(' ', "_"),
                track_tag,
                Uuid::new_v4().to_string().split('-').next().unwrap_or("aud")
            ))
        }
    };
    if let Some(parent) = out_path.parent() {
        fs::create_dir_all(parent)?;
    }

    let atempo_chain = if !speed_changed {
        String::new()
    } else if speed < 0.5 {
        format!(",atempo=0.5,atempo={:.4}", speed / 0.5)
    } else {
        format!(",atempo={speed:.4}")
    };

    let fade_in = options.fade_in_secs.clamp(0.0, (out_duration as f32 * 0.45).min(5.0));
    let fade_out = options.fade_out_secs.clamp(0.0, (out_duration as f32 * 0.45).min(5.0));
    let mut afade_chain = String::new();
    if fade_in > 0.05 {
        afade_chain.push_str(&format!(",afade=t=in:st=0:d={fade_in:.2}"));
    }
    if fade_out > 0.05 {
        let st = (out_duration - fade_out as f64).max(0.0);
        afade_chain.push_str(&format!(",afade=t=out:st={st:.2}:d={fade_out:.2}"));
    }

    let ffmpeg = find_ffmpeg();
    let mut cmd = new_hidden_cmd(&ffmpeg);

    if has_cuts {
        cmd.args(["-y", "-i", &clip.file_path]);
        let mut filter = String::new();
        if active_tracks.len() == 1 {
            let (idx, vol) = active_tracks[0];
            filter.push_str(&format!("[0:a:{idx}]volume={vol:.3}[amix_all];"));
        } else {
            let mut inputs = String::new();
            for (i, (idx, vol)) in active_tracks.iter().enumerate() {
                filter.push_str(&format!("[0:a:{idx}]volume={vol:.3}[at{i}];"));
                inputs.push_str(&format!("[at{i}]"));
            }
            filter.push_str(&format!(
                "{inputs}amix=inputs={}:duration=longest:dropout_transition=0:normalize=0,alimiter=limit=0.95:attack=5:release=50[amix_all];",
                active_tracks.len()
            ));
        }
        if kept_segments.len() > 1 {
            let mut splits = String::new();
            for i in 0..kept_segments.len() {
                splits.push_str(&format!("[asrc{i}]"));
            }
            filter.push_str(&format!(
                "[amix_all]asplit={}{splits};",
                kept_segments.len()
            ));
        }
        let mut concat_inputs = String::new();
        for (i, (seg_s, seg_e)) in kept_segments.iter().enumerate() {
            let src = if kept_segments.len() > 1 {
                format!("[asrc{i}]")
            } else {
                "[amix_all]".to_string()
            };
            filter.push_str(&format!(
                "{src}atrim=start={seg_s:.3}:end={seg_e:.3},asetpts=PTS-STARTPTS[as{i}];"
            ));
            concat_inputs.push_str(&format!("[as{i}]"));
        }
        filter.push_str(&format!(
            "{concat_inputs}concat=n={}:v=0:a=1[acat];",
            kept_segments.len()
        ));
        let post = format!("{atempo_chain}{afade_chain}");
        if post.is_empty() {
            filter.push_str("[acat]anull[aout]");
        } else {
            filter.push_str(&format!("[acat]{}[aout]", post.trim_start_matches(',')));
        }
        cmd.args(["-filter_complex", &filter, "-map", "[aout]", "-vn"]);
    } else {
        cmd.args([
            "-y",
            "-ss",
            &format!("{start:.3}"),
            "-to",
            &format!("{end:.3}"),
            "-i",
            &clip.file_path,
        ]);
        let filter = if active_tracks.len() == 1 {
            let (idx, vol) = active_tracks[0];
            format!("[0:a:{idx}]volume={vol:.3}{atempo_chain}{afade_chain}[aout]")
        } else {
            let mut f = String::new();
            let mut inputs = String::new();
            for (i, (idx, vol)) in active_tracks.iter().enumerate() {
                f.push_str(&format!("[0:a:{idx}]volume={vol:.3}[a{i}];"));
                inputs.push_str(&format!("[a{i}]"));
            }
            f.push_str(&format!(
                "{inputs}amix=inputs={}:duration=longest:dropout_transition=0:normalize=0,alimiter=limit=0.95:attack=5:release=50{atempo_chain}{afade_chain}[aout]",
                active_tracks.len()
            ));
            f
        };
        cmd.args(["-filter_complex", &filter, "-map", "[aout]", "-vn"]);
    }

    cmd.args(options.format.ffmpeg_args());
    cmd.arg(&out_path);

    let output = cmd.output().context("failed running ffmpeg audio export")?;
    if !output.status.success() {
        bail!(
            "Audio export failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    let size = fs::metadata(&out_path)?.len();
    let copied = if options.copy_to_clipboard {
        copy_file_to_clipboard(&out_path).is_ok()
    } else {
        false
    };

    Ok(ExportResult {
        output_path: out_path.to_string_lossy().to_string(),
        file_size_bytes: size,
        copied_to_clipboard: copied,
    })
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ProbedVideoMeta {
    pub duration_secs: f64,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub codec: String,
    pub audio_streams: usize,
}

/// Parses duration, dimensions, fps, codec, and audio stream count from `ffmpeg -i` stderr
/// so Clippy needs only its single bundled `ffmpeg.exe` (no extra `ffprobe.exe`).
pub(crate) fn parse_ffmpeg_probe_output(stderr: &str) -> ProbedVideoMeta {
    let mut duration_secs = 0.0f64;
    let mut width = 1920u32;
    let mut height = 1080u32;
    let mut fps = 60u32;
    let mut codec = "h264".to_string();
    let mut audio_streams = 0usize;

    for line in stderr.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("Duration:") {
            if let Some(hms) = rest.split(',').next() {
                let parts: Vec<&str> = hms.trim().split(':').collect();
                if parts.len() == 3 {
                    let h: f64 = parts[0].parse().unwrap_or(0.0);
                    let m: f64 = parts[1].parse().unwrap_or(0.0);
                    let s: f64 = parts[2].parse().unwrap_or(0.0);
                    duration_secs = (h * 3600.0 + m * 60.0 + s).max(0.0);
                }
            }
        } else if trimmed.starts_with("Stream #") && trimmed.contains("Video:") {
            if let Some(after_vid) = trimmed.split("Video:").nth(1) {
                let first_tok = after_vid.trim().split(|c: char| c.is_whitespace() || c == ',' || c == '(').next().unwrap_or("h264");
                if !first_tok.is_empty() {
                    codec = first_tok.to_ascii_lowercase();
                }
                for seg in after_vid.split(',') {
                    let s = seg.trim();
                    // Match WxH like "1920x1080" or "1920x1080 [SAR 1:1 DAR 16:9]"
                    if let Some(dim_tok) = s.split_whitespace().next() {
                        if let Some((ws, hs)) = dim_tok.split_once('x') {
                            if let (Ok(w), Ok(h)) = (ws.parse::<u32>(), hs.parse::<u32>()) {
                                if w >= 160 && h >= 120 {
                                    width = w;
                                    height = h;
                                }
                            }
                        }
                    }
                    if let Some(fps_str) = s.strip_suffix(" fps") {
                        if let Ok(f) = fps_str.trim().parse::<f64>() {
                            if f >= 1.0 && f <= 240.0 {
                                fps = f.round() as u32;
                            }
                        }
                    }
                }
            }
        } else if trimmed.starts_with("Stream #") && trimmed.contains("Audio:") {
            audio_streams += 1;
        }
    }

    ProbedVideoMeta {
        duration_secs: if duration_secs > 0.1 { (duration_secs * 10.0).round() / 10.0 } else { 1.0 },
        width,
        height,
        fps,
        codec,
        audio_streams,
    }
}

/// Imports an external video file (from Medal, NVIDIA, SteelSeries, Discord, OBS, etc.)
/// cleanly into Clippy's library with thumbnail generation and metadata probing.
pub fn import_external_clip(
    source_path: &Path,
    game_name: Option<&str>,
    config: &AppConfig,
) -> Result<ClipRecord> {
    if !source_path.exists() || !source_path.is_file() {
        bail!("File not found: {}", source_path.display());
    }
    let ext = source_path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    if !matches!(ext.as_str(), "mp4" | "mkv" | "webm" | "mov" | "m4v" | "avi") {
        bail!("Unsupported video format '.{ext}'");
    }

    let stem = source_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Imported Clip")
        .trim()
        .to_string();
    let clean_game = game_name
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or("Imported")
        .to_string();

    let out_dir = config.clip_output_dir(&clean_game);
    fs::create_dir_all(&out_dir)?;
    let now = Local::now();
    let short_id = Uuid::new_v4().to_string();
    let short_prefix = short_id.split('-').next().unwrap_or("imp");
    let safe_stem: String = stem
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' || c == ' ' { c } else { '_' })
        .collect();
    let out_mp4 = out_dir.join(format!("{}_{short_prefix}.mp4", safe_stem.trim().replace(' ', "_")));

    let ffmpeg = find_ffmpeg();
    if ext == "mp4" || ext == "m4v" {
        fs::copy(source_path, &out_mp4).context("failed copying video file into library")?;
    } else {
        // Fast stream-copy remux to MP4 first; if container codecs aren't MP4-friendly (e.g. VP9 WebM), transcode
        let copy_out = new_hidden_cmd(&ffmpeg)
            .args([
                "-y",
                "-i",
                &source_path.to_string_lossy(),
                "-map",
                "0:v:0",
                "-map",
                "0:a?",
                "-c",
                "copy",
                "-movflags",
                "+faststart",
            ])
            .arg(&out_mp4)
            .output()
            .context("failed remuxing imported clip")?;
        if !copy_out.status.success() || !out_mp4.exists() {
            let mut args = vec![
                "-y".to_string(),
                "-i".to_string(),
                source_path.to_string_lossy().to_string(),
                "-map".to_string(),
                "0:v:0".to_string(),
                "-map".to_string(),
                "0:a?".to_string(),
            ];
            push_video_encode_args(&mut args, preferred_video_encoder(), None);
            args.extend(
                ["-c:a", "aac", "-b:a", "192k", "-movflags", "+faststart"]
                    .into_iter()
                    .map(String::from),
            );
            let trans = new_hidden_cmd(&ffmpeg)
                .args(&args)
                .arg(&out_mp4)
                .output()
                .context("failed converting imported clip to MP4")?;
            if !trans.status.success() {
                bail!(
                    "Could not import clip: {}",
                    String::from_utf8_lossy(&trans.stderr)
                );
            }
        }
    }

    let probe_out = new_hidden_cmd(&ffmpeg)
        .args(["-i", &out_mp4.to_string_lossy()])
        .output()
        .context("failed probing imported video")?;
    let meta = parse_ffmpeg_probe_output(&String::from_utf8_lossy(&probe_out.stderr));

    let size = fs::metadata(&out_mp4)?.len();
    let thumb_path = AppConfig::cache_dir()
        .join("thumbs")
        .join(format!("{short_id}.jpg"));
    let thumbnail_path = generate_thumbnail(&out_mp4, &thumb_path)
        .ok()
        .map(|p| p.to_string_lossy().to_string());

    let mut tracks = Vec::new();
    for i in 0..meta.audio_streams.max(1) {
        if meta.audio_streams == 0 {
            break;
        }
        tracks.push(AudioTrackMeta {
            id: if i == 0 { "mix".to_string() } else { format!("track_{i}") },
            stream_index: i,
            label: if i == 0 {
                "Full Mix".to_string()
            } else {
                format!("Audio Track {}", i + 1)
            },
            kind: if i == 0 { AudioTrackKind::Mix } else { AudioTrackKind::App },
            process_name: None,
        });
    }

    let record = ClipRecord {
        id: short_id,
        title: if stem.is_empty() { "Imported Clip".to_string() } else { stem },
        game_name: clean_game,
        process_name: "imported".to_string(),
        file_path: out_mp4.to_string_lossy().to_string(),
        thumbnail_path,
        created_at: now.to_rfc3339(),
        duration_secs: meta.duration_secs,
        file_size_bytes: size,
        width: meta.width,
        height: meta.height,
        fps: meta.fps,
        codec: meta.codec,
        favorite: false,
        clip_type: "clip".to_string(),
        tags: vec!["imported".to_string()],
        tracks,
        edits: ClipEdits::default(),
        bookmarks: Vec::new(),
    };

    let db = ClippyDb::open(&AppConfig::db_path())?;
    db.insert_clip(&record)?;
    Ok(record)
}

/// Extracts a standalone highlight clip centered around `bookmark_secs` (`±half_window_secs`)
/// without altering the original clip or Full Session recording, preserving all audio tracks.
pub fn extract_bookmark_clip(
    clip: &ClipRecord,
    bookmark_secs: f64,
    half_window_secs: f64,
    config: &AppConfig,
) -> Result<ClipRecord> {
    let half = half_window_secs.clamp(3.0, 120.0);
    let start = (bookmark_secs - half).max(0.0);
    let end = (bookmark_secs + half).min(clip.duration_secs).max(start + 1.0);
    let dur = (end - start).max(1.0);

    let out_dir = config.clip_output_dir(&clip.game_name);
    fs::create_dir_all(&out_dir)?;
    let now = Local::now();
    let clip_id = Uuid::new_v4().to_string();
    let short_prefix = clip_id.split('-').next().unwrap_or("bm");
    let stamp = now.format("%Y-%m-%d_%H-%M-%S").to_string();
    let safe_game: String = clip
        .game_name
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '_' })
        .collect();
    let out_mp4 = out_dir.join(format!("{safe_game}_highlight_{stamp}_{short_prefix}.mp4"));

    let ffmpeg = find_ffmpeg();
    let output = new_hidden_cmd(&ffmpeg)
        .args([
            "-y",
            "-ss",
            &format!("{start:.3}"),
            "-to",
            &format!("{end:.3}"),
            "-i",
            &clip.file_path,
            "-map",
            "0:v:0",
            "-map",
            "0:a?",
            "-c",
            "copy",
            "-movflags",
            "+faststart",
        ])
        .arg(&out_mp4)
        .output()
        .context("failed extracting bookmark clip")?;

    if !output.status.success() || !out_mp4.exists() {
        bail!(
            "Could not extract bookmark clip: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    let size = fs::metadata(&out_mp4)?.len();
    let thumb_path = AppConfig::cache_dir()
        .join("thumbs")
        .join(format!("{clip_id}.jpg"));
    let thumbnail_path = generate_thumbnail(&out_mp4, &thumb_path)
        .ok()
        .map(|p| p.to_string_lossy().to_string());

    let bm_mins = (bookmark_secs as u64) / 60;
    let bm_secs = (bookmark_secs as u64) % 60;
    let record = ClipRecord {
        id: clip_id,
        title: format!("{} · Highlight ({bm_mins}:{bm_secs:02})", clip.game_name),
        game_name: clip.game_name.clone(),
        process_name: clip.process_name.clone(),
        file_path: out_mp4.to_string_lossy().to_string(),
        thumbnail_path,
        created_at: now.to_rfc3339(),
        duration_secs: (dur * 10.0).round() / 10.0,
        file_size_bytes: size,
        width: clip.width,
        height: clip.height,
        fps: clip.fps,
        codec: clip.codec.clone(),
        favorite: false,
        clip_type: "clip".to_string(),
        tags: vec!["bookmark".to_string()],
        tracks: clip.tracks.clone(),
        edits: ClipEdits {
            privacy_boxes: clip.edits.privacy_boxes.clone(),
            track_volumes: clip.edits.track_volumes.clone(),
            track_mutes: clip.edits.track_mutes.clone(),
            ..ClipEdits::default()
        },
        bookmarks: vec![(bookmark_secs - start).max(0.0)],
    };

    let db = ClippyDb::open(&AppConfig::db_path())?;
    db.insert_clip(&record)?;
    Ok(record)
}

/// Captures a single full-resolution PNG frame from a clip at `options.timestamp_secs`,
/// applying Blur boxes, aspect crop, active subtitles, and optional caption text,
/// and saves it straight into the Screenshots library.
pub fn grab_clip_frame(
    clip: &ClipRecord,
    edits: &ClipEdits,
    options: &GrabFrameOptions,
) -> Result<ScreenshotRecord> {
    let ts = options
        .timestamp_secs
        .clamp(0.0, (clip.duration_secs - 0.05).max(0.0));
    let cfg = AppConfig::load_or_default()?;
    let now = Local::now();
    let stamp = now.format("%Y-%m-%d_%H-%M-%S").to_string();
    let safe_game: String = clip
        .game_name
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '_' })
        .collect();
    let out_dir = cfg.screenshots_output_dir(&clip.game_name);
    fs::create_dir_all(&out_dir)?;
    let out_png = out_dir.join(format!("{safe_game}_frame_{stamp}.png"));

    let mut filter = String::new();
    let v_after_blur = append_privacy_boxes_filter(
        &mut filter,
        "0:v:0",
        &edits.privacy_boxes,
        clip.width,
        clip.height,
    );

    let (v_framed, out_w, out_h) = append_aspect_ratio_filter(
        &mut filter,
        &v_after_blur,
        options.aspect_ratio,
        clip.width,
        clip.height,
        None,
        options.crop_x,
        options.split_cam_x,
        options.split_cam_y,
    );

    let mut post: Vec<String> = Vec::new();
    let mut temp_ass_path: Option<PathBuf> = None;
    if let Some(subs) = options.subtitles.as_ref() {
        if subs.style.enabled && !subs.words.is_empty() {
            let subs_dir = AppConfig::cache_dir().join("subtitles");
            let _ = fs::create_dir_all(&subs_dir);
            let ass_file = subs_dir.join(format!("frame_{}.ass", Uuid::new_v4()));
            if write_capcut_ass_file(&ass_file, subs, out_w, out_h, ts, ts + 2.0, &[], 1.0).is_ok() {
                let escaped = ass_file
                    .to_string_lossy()
                    .replace('\\', "/")
                    .replace(':', "\\:")
                    .replace('\'', "\\'");
                post.push(format!("ass='{escaped}'"));
                temp_ass_path = Some(ass_file);
            }
        }
    }

    post.extend(build_caption_drawtext_filters(
        &options.top_text,
        &options.bottom_text,
        out_w,
    ));

    let v_post = if post.is_empty() {
        v_framed
    } else {
        filter.push_str(&format!("[{v_framed}]{}[fpost];", post.join(",")));
        "fpost".to_string()
    };
    let v_final = if options.watermark {
        append_watermark_filter(&mut filter, &v_post, out_w, out_h)
    } else {
        v_post
    };
    filter.push_str(&format!("[{v_final}]null[fout]"));

    let ffmpeg = find_ffmpeg();
    let output = new_hidden_cmd(&ffmpeg)
        .args([
            "-y",
            "-ss",
            &format!("{ts:.3}"),
            "-i",
            &clip.file_path,
            "-filter_complex",
            &filter,
            "-map",
            "[fout]",
            "-frames:v",
            "1",
        ])
        .arg(&out_png)
        .output()
        .context("failed running ffmpeg frame grab")?;

    if let Some(ass_p) = temp_ass_path {
        let _ = fs::remove_file(ass_p);
    }
    if !output.status.success() {
        bail!(
            "Frame capture failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    let size = fs::metadata(&out_png)?.len();
    if options.copy_to_clipboard {
        let _ = copy_file_to_clipboard(&out_png);
    }

    let record = ScreenshotRecord {
        id: Uuid::new_v4().to_string(),
        title: format!("{} — Frame {}", clip.title, now.format("%H:%M:%S")),
        game_name: clip.game_name.clone(),
        process_name: clip.process_name.clone(),
        file_path: out_png.to_string_lossy().to_string(),
        created_at: now.to_rfc3339(),
        file_size_bytes: size,
        width: out_w,
        height: out_h,
        favorite: false,
    };

    let db = ClippyDb::open(&AppConfig::db_path())?;
    db.insert_screenshot(&record)?;
    Ok(record)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_wav_scaler_handles_metadata_chunks_and_volume() {
        let base = build_success_chime_wav(1.0);
        let scaled = scale_pcm16_wav_in_memory(&base, 0.5).expect("should scale valid PCM16 WAV");
        assert_eq!(scaled.len(), base.len());
        assert_eq!(&scaled[0..4], b"RIFF");
        // Verify muted volume zeros PCM data payload
        let muted = scale_pcm16_wav_in_memory(&base, 0.0).expect("should mute");
        assert!(muted[44..].iter().all(|&b| b == 0));
    }

    #[test]
    fn parses_ffmpeg_probe_metadata_for_imports() {
        let sample = r#"
  Duration: 00:01:23.45, start: 0.000000, bitrate: 14500 kb/s
  Stream #0:0[0x1](und): Video: h264 (High) (avc1 / 0x31637661), yuv420p(tv), 2560x1440 [SAR 1:1 DAR 16:9], 60 fps, 60 tbr
  Stream #0:1[0x2](und): Audio: aac (LC) (mp4a / 0x6134706D), 48000 Hz, stereo, fltp, 192 kb/s
  Stream #0:2[0x3](und): Audio: aac (LC) (mp4a / 0x6134706D), 48000 Hz, stereo, fltp, 160 kb/s
"#;
        let meta = parse_ffmpeg_probe_output(sample);
        assert!((meta.duration_secs - 83.5).abs() < 0.1);
        assert_eq!(meta.width, 2560);
        assert_eq!(meta.height, 1440);
        assert_eq!(meta.fps, 60);
        assert_eq!(meta.codec, "h264");
        assert_eq!(meta.audio_streams, 2);
    }

    #[test]
    fn audio_export_formats_map_extensions_and_codecs() {
        assert_eq!(AudioExportFormat::Mp3.extension(), "mp3");
        assert!(AudioExportFormat::Mp3.ffmpeg_args().contains(&"libmp3lame"));
        assert_eq!(AudioExportFormat::Ogg.extension(), "ogg");
        assert!(AudioExportFormat::Ogg.ffmpeg_args().contains(&"libvorbis"));
        assert_eq!(AudioExportFormat::Wav.extension(), "wav");
        assert!(AudioExportFormat::Wav.ffmpeg_args().contains(&"pcm_s16le"));
        assert_eq!(AudioExportFormat::M4a.extension(), "m4a");
        assert_eq!(AudioExportFormat::Flac.extension(), "flac");
    }

    #[test]
    fn gif_window_clamp_never_panics_near_clip_end() {
        let (start, dur) = clamp_gif_window(10.0, 9.8, 3.0);
        assert!((start - 9.5).abs() < 0.001);
        assert!((dur - 0.5).abs() < 0.001);

        let (s2, d2) = clamp_gif_window(0.3, 0.0, 5.0);
        assert_eq!(s2, 0.0);
        assert!((d2 - 0.5).abs() < 0.001);
    }

    #[test]
    fn caption_drawtext_escapes_quotes_and_colons_cleanly() {
        let filters = build_caption_drawtext_filters("WHAT A SAVE: 100%", "Can't believe it!", 480);
        assert_eq!(filters.len(), 2);
        assert!(filters[0].contains("WHAT A SAVE\\: 100\\%"));
        assert!(filters[1].contains("CAN\u{2019}T BELIEVE IT!"));

        // Long caption wraps into multiple stacked drawtext lines
        let wrapped = build_caption_drawtext_filters(
            "THIS IS A VERY LONG CAPTION THAT SHOULD WRAP CLEANLY",
            "",
            480,
        );
        assert!(wrapped.len() >= 2, "long GIF caption must wrap across lines");
    }

    #[test]
    fn privacy_box_filter_builds_irreversible_frosted_and_solid_chains() {
        let boxes = vec![
            PrivacyBox {
                id: "b1".into(),
                x: 0.70,
                y: 0.05,
                w: 0.25,
                h: 0.20,
                style: PrivacyBoxStyle::Frosted,
            },
            PrivacyBox {
                id: "b2".into(),
                x: 0.02,
                y: 0.80,
                w: 0.30,
                h: 0.15,
                style: PrivacyBoxStyle::Solid,
            },
        ];
        let mut filter = String::new();
        let out = append_privacy_boxes_filter(&mut filter, "0:v:0", &boxes, 1920, 1080);
        assert_eq!(out, "pbox1");
        assert!(filter.contains("flags=area"), "frosted box must area-downsample irreversibly");
        assert!(filter.contains("gblur=sigma="));
        assert!(filter.contains("overlay="));
        assert!(filter.contains("drawbox="), "solid box must use opaque drawbox");
        assert!(filter.contains("color=0x09090b@1.0:t=fill"));
    }

    #[test]
    fn aspect_ratio_filters_produce_exact_hd_dims_and_square_sar() {
        let mut f_vert = String::new();
        let (lbl_v, vw, vh) = append_aspect_ratio_filter(
            &mut f_vert,
            "0:v:0",
            AspectRatio::Vertical9x16,
            1920,
            1080,
            None,
            0.25,
            0.85,
            0.82,
        );
        assert_eq!((lbl_v.as_str(), vw, vh), ("ar_out", 1080, 1920));
        assert!(f_vert.contains("scale=1080:1920:flags=lanczos,setsar=1"));
        assert!(f_vert.contains("0.2500"), "crop_x offset must be encoded in crop filter");

        let mut f_blur = String::new();
        let (lbl_b, bw, bh) = append_aspect_ratio_filter(
            &mut f_blur,
            "0:v:0",
            AspectRatio::Vertical9x16Blur,
            1920,
            1080,
            None,
            0.5,
            0.85,
            0.82,
        );
        assert_eq!((lbl_b.as_str(), bw, bh), ("ar_out", 1080, 1920));
        assert!(f_blur.contains("gblur=sigma="));
        assert!(f_blur.contains("overlay=(W-w)/2:(H-h)/2,setsar=1"));

        let mut f_split = String::new();
        let (lbl_s, sw, sh) = append_aspect_ratio_filter(
            &mut f_split,
            "0:v:0",
            AspectRatio::Vertical9x16Split,
            1920,
            1080,
            None,
            0.5,
            0.85,
            0.82,
        );
        assert_eq!((lbl_s.as_str(), sw, sh), ("ar_out", 1080, 1920));
        assert!(f_split.contains("vstack=inputs=2,setsar=1"));

        let mut f_45 = String::new();
        let (_, pw, ph) = append_aspect_ratio_filter(
            &mut f_45,
            "0:v:0",
            AspectRatio::Portrait4x5,
            1920,
            1080,
            None,
            0.5,
            0.85,
            0.82,
        );
        assert_eq!((pw, ph), (1080, 1350));
        assert!(f_45.contains("scale=1080:1350:flags=lanczos,setsar=1"));

        let mut f_wm = String::new();
        let wm_out = append_watermark_filter(&mut f_wm, "vpost", 1920, 1080);
        assert_eq!(wm_out, "wm_out");
        assert!(f_wm.contains("text='CLIPPY'"));
        assert!(f_wm.contains("overlay=x="));
        assert!(f_wm.contains("clippy-watermark-logo.png"));
    }
}
