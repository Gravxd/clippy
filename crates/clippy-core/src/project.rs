use crate::db::{AudioTrackKind, ClipRecord, PrivacyBox};
use crate::media::{
    append_privacy_boxes_filter_prefixed, append_watermark_filter, copy_file_to_clipboard,
    find_caption_font_escaped, find_ffmpeg, new_hidden_cmd, parse_ffmpeg_probe_output,
    preferred_video_encoder, push_video_encode_args, run_ffmpeg_monitored, unique_export_path,
    ExportResult, ExportTargetSize, VideoEncoder,
};
use crate::subtitles::{write_capcut_ass_file, SubtitleExportPayload, SubtitleStyle, SubtitleWord};
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

fn default_version() -> u32 {
    2
}
fn default_fps() -> u32 {
    60
}
fn default_one_f32() -> f32 {
    1.0
}
fn default_half_f32() -> f32 {
    0.5
}
fn default_split_cam_x() -> f32 {
    0.85
}
fn default_split_cam_y() -> f32 {
    0.82
}
fn default_transition_secs() -> f64 {
    0.35
}
fn default_text_color() -> String {
    "#FFFFFF".to_string()
}
fn default_font_size() -> u32 {
    56
}
fn default_lufs() -> f32 {
    -14.0
}
fn default_duck_db() -> f32 {
    -10.0
}
fn default_target_size() -> ExportTargetSize {
    ExportTargetSize::Original
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ProjectAspect {
    #[default]
    Landscape16x9,
    Vertical9x16,
    Portrait4x5,
    Square1x1,
}

impl ProjectAspect {
    pub fn dims(self) -> (u32, u32) {
        match self {
            Self::Landscape16x9 => (1920, 1080),
            Self::Vertical9x16 => (1080, 1920),
            Self::Portrait4x5 => (1080, 1350),
            Self::Square1x1 => (1080, 1080),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ClipFrameMode {
    #[default]
    Crop,
    BlurFit,
    SplitCam,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum TransitionKind {
    #[default]
    None,
    Fade,
    FadeBlack,
    FadeWhite,
    WipeLeft,
    WipeRight,
    WipeUp,
    WipeDown,
    SlideLeft,
    SlideRight,
    SlideUp,
    SlideDown,
    SmoothLeft,
    SmoothRight,
    ZoomIn,
    CircleOpen,
    CircleClose,
    Radial,
    Pixelize,
    DiagTl,
}

impl TransitionKind {
    pub fn xfade_name(self) -> Option<&'static str> {
        match self {
            Self::None => None,
            Self::Fade => Some("fade"),
            Self::FadeBlack => Some("fadeblack"),
            Self::FadeWhite => Some("fadewhite"),
            Self::WipeLeft => Some("wipeleft"),
            Self::WipeRight => Some("wiperight"),
            Self::WipeUp => Some("wipeup"),
            Self::WipeDown => Some("wipedown"),
            Self::SlideLeft => Some("slideleft"),
            Self::SlideRight => Some("slideright"),
            Self::SlideUp => Some("slideup"),
            Self::SlideDown => Some("slidedown"),
            Self::SmoothLeft => Some("smoothleft"),
            Self::SmoothRight => Some("smoothright"),
            Self::ZoomIn => Some("zoomin"),
            Self::CircleOpen => Some("circleopen"),
            Self::CircleClose => Some("circleclose"),
            Self::Radial => Some("radial"),
            Self::Pixelize => Some("pixelize"),
            Self::DiagTl => Some("diagtl"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CropKeyframe {
    /// Timestamp in seconds. When `source_time_based` is true (v2+), this is source media time
    /// so left-trimming never shifts keyframes onto different footage.
    pub time_secs: f64,
    #[serde(default = "default_half_f32")]
    pub crop_x: f32,
    #[serde(default = "default_one_f32")]
    pub zoom: f32,
    #[serde(default)]
    pub source_time_based: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ClipTrackMix {
    pub track_id: String,
    pub stream_index: usize,
    pub kind: AudioTrackKind,
    pub label: String,
    #[serde(default = "default_one_f32")]
    pub volume: f32,
    #[serde(default)]
    pub muted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TimelineClip {
    pub id: String,
    #[serde(default)]
    pub source_clip_id: Option<String>,
    pub file_path: String,
    pub label: String,
    pub source_duration: f64,
    #[serde(default)]
    pub trim_start: f64,
    pub trim_end: f64,
    #[serde(default = "default_one_f32")]
    pub speed: f32,
    #[serde(default = "default_one_f32")]
    pub volume: f32,
    #[serde(default)]
    pub muted: bool,
    #[serde(default)]
    pub audio_fade_in: f32,
    #[serde(default)]
    pub audio_fade_out: f32,
    #[serde(default)]
    pub audio_tracks: Vec<ClipTrackMix>,
    #[serde(default)]
    pub frame_mode: ClipFrameMode,
    #[serde(default = "default_half_f32")]
    pub crop_x: f32,
    #[serde(default = "default_one_f32")]
    pub zoom: f32,
    #[serde(default = "default_split_cam_x")]
    pub split_cam_x: f32,
    #[serde(default = "default_split_cam_y")]
    pub split_cam_y: f32,
    #[serde(default)]
    pub keyframes: Vec<CropKeyframe>,
    #[serde(default)]
    pub subtitles: Option<SubtitleExportPayload>,
    #[serde(default)]
    pub transition_in: TransitionKind,
    #[serde(default = "default_transition_secs")]
    pub transition_duration: f64,
    #[serde(default)]
    pub has_audio: Option<bool>,
}

impl TimelineClip {
    pub fn effective_duration(&self) -> f64 {
        let speed = (self.speed as f64).clamp(0.25, 4.0);
        let raw = (self.trim_end - self.trim_start).max(0.1);
        (raw / speed).max(0.1)
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum OverlayKind {
    Text,
    Image,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TimelineOverlay {
    pub id: String,
    pub kind: OverlayKind,
    #[serde(default)]
    pub lane: usize,
    pub start_secs: f64,
    pub duration_secs: f64,
    #[serde(default = "default_half_f32")]
    pub x: f32,
    #[serde(default = "default_half_f32")]
    pub y: f32,
    #[serde(default = "default_one_f32")]
    pub scale: f32,
    #[serde(default)]
    pub text: String,
    #[serde(default = "default_text_color")]
    pub color: String,
    #[serde(default = "default_font_size")]
    pub font_size: u32,
    #[serde(default)]
    pub background_pill: bool,
    #[serde(default)]
    pub image_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TimelineAudioClip {
    pub id: String,
    #[serde(default)]
    pub lane: usize,
    pub file_path: String,
    pub label: String,
    pub source_duration: f64,
    #[serde(default)]
    pub start_secs: f64,
    #[serde(default)]
    pub trim_start: f64,
    pub duration_secs: f64,
    #[serde(default = "default_one_f32")]
    pub volume: f32,
    #[serde(default)]
    pub muted: bool,
    #[serde(default)]
    pub fade_in_secs: f32,
    #[serde(default)]
    pub fade_out_secs: f32,
    #[serde(default)]
    pub auto_duck: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioMasteringSettings {
    #[serde(default)]
    pub normalize_loudness: bool,
    #[serde(default = "default_lufs")]
    pub target_lufs: f32,
    #[serde(default)]
    pub voice_cleanup: bool,
    #[serde(default = "default_duck_db")]
    pub auto_duck_db: f32,
}

impl Default for AudioMasteringSettings {
    fn default() -> Self {
        Self {
            normalize_loudness: true,
            target_lufs: -14.0,
            voice_cleanup: false,
            auto_duck_db: -10.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectDocument {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default)]
    pub aspect: ProjectAspect,
    #[serde(default = "default_fps")]
    pub fps: u32,
    #[serde(default)]
    pub clips: Vec<TimelineClip>,
    #[serde(default)]
    pub overlays: Vec<TimelineOverlay>,
    #[serde(default)]
    pub audio_clips: Vec<TimelineAudioClip>,
    #[serde(default)]
    pub beat_markers: Vec<f64>,
    #[serde(default)]
    pub safe_zone: Option<String>,
    #[serde(default)]
    pub mastering: AudioMasteringSettings,
    #[serde(default)]
    pub watermark: bool,
}

impl Default for ProjectDocument {
    fn default() -> Self {
        Self {
            version: 2,
            aspect: ProjectAspect::Landscape16x9,
            fps: 60,
            clips: Vec::new(),
            overlays: Vec::new(),
            audio_clips: Vec::new(),
            beat_markers: Vec::new(),
            safe_zone: None,
            mastering: AudioMasteringSettings::default(),
            watermark: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectRecord {
    pub id: String,
    pub name: String,
    pub created_at: String,
    pub updated_at: String,
    pub document: ProjectDocument,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectExportOptions {
    #[serde(default = "default_target_size")]
    pub target_size: ExportTargetSize,
    #[serde(default)]
    pub copy_to_clipboard: bool,
    #[serde(default)]
    pub output_path: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalMediaProbe {
    pub file_path: String,
    pub label: String,
    pub duration_secs: f64,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub has_audio: bool,
    #[serde(default)]
    pub audio_streams: usize,
    pub media_kind: String, // "video" | "audio" | "image"
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlacedTimelineClip {
    pub index: usize,
    pub start: f64,
    pub end: f64,
    pub duration: f64,
    pub overlap_in: f64,
}

/// Single shared timeline layout calculation used identically by `project_total_duration`,
/// `render_project_with_progress`, `export_project_edl`, and mirrored 1:1 in `timelineMath.ts`.
pub fn compute_clip_layout(clips: &[TimelineClip]) -> (Vec<PlacedTimelineClip>, f64) {
    let mut placed: Vec<PlacedTimelineClip> = Vec::with_capacity(clips.len());
    let mut cursor = 0.0f64;

    for (idx, clip) in clips.iter().enumerate() {
        let duration = clip.effective_duration();
        let mut overlap_in = 0.0f64;
        if idx > 0 && clip.transition_in != TransitionKind::None {
            let prev_dur = placed[idx - 1].duration;
            let max_ov = (duration * 0.45).min(prev_dur * 0.45).max(0.1);
            overlap_in = clip.transition_duration.clamp(0.1, max_ov);
        }
        let start = (cursor - overlap_in).max(0.0);
        let end = start + duration;
        placed.push(PlacedTimelineClip {
            index: idx,
            start,
            end,
            duration,
            overlap_in,
        });
        cursor = end;
    }

    (placed, cursor)
}

pub fn project_total_duration(doc: &ProjectDocument) -> f64 {
    compute_clip_layout(&doc.clips).1
}

pub fn probe_local_media(path: &Path) -> Result<LocalMediaProbe> {
    if !path.exists() {
        bail!("file does not exist: {}", path.display());
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let label = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Media")
        .to_string();

    if matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp" | "bmp") {
        return Ok(LocalMediaProbe {
            file_path: path.to_string_lossy().to_string(),
            label,
            duration_secs: 4.0,
            width: 0,
            height: 0,
            fps: 0,
            has_audio: false,
            audio_streams: 0,
            media_kind: "image".to_string(),
        });
    }

    let ffmpeg = find_ffmpeg();
    let out = new_hidden_cmd(&ffmpeg)
        .args(["-hide_banner", "-i"])
        .arg(path)
        .output()
        .context("failed probing media file with ffmpeg")?;
    let stderr = String::from_utf8_lossy(&out.stderr);
    let probed = parse_ffmpeg_probe_output(&stderr);
    let is_audio = matches!(ext.as_str(), "mp3" | "wav" | "ogg" | "m4a" | "flac" | "aac");

    Ok(LocalMediaProbe {
        file_path: path.to_string_lossy().to_string(),
        label,
        duration_secs: probed.duration_secs.max(0.5),
        width: if is_audio { 0 } else { probed.width },
        height: if is_audio { 0 } else { probed.height },
        fps: if is_audio { 0 } else { probed.fps },
        has_audio: probed.audio_streams > 0 || is_audio,
        audio_streams: if is_audio {
            probed.audio_streams.max(1)
        } else {
            probed.audio_streams
        },
        media_kind: if is_audio { "audio" } else { "video" }.to_string(),
    })
}

fn atempo_chain(speed: f64) -> String {
    let mut rem = speed.clamp(0.25, 4.0);
    let mut parts = Vec::new();
    while rem > 2.0 + 1e-6 {
        parts.push("atempo=2.0".to_string());
        rem /= 2.0;
    }
    while rem < 0.5 - 1e-6 {
        parts.push("atempo=0.5".to_string());
        rem /= 0.5;
    }
    parts.push(format!("atempo={rem:.4}"));
    parts.join(",")
}

fn escape_drawtext_val(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('\'', "\\'")
        .replace(':', "\\:")
        .replace('%', "\\%")
        .replace('\r', "")
        .replace('\n', "\\n")
}

fn escape_filter_path(p: &Path) -> String {
    p.to_string_lossy()
        .replace('\\', "/")
        .replace(':', "\\:")
        .replace('\'', "\\'")
}

fn keyframe_output_time(kf: &CropKeyframe, trim_start: f64, speed: f64) -> f64 {
    let local = if kf.source_time_based {
        kf.time_secs - trim_start
    } else {
        kf.time_secs
    };
    (local / speed.clamp(0.25, 4.0)).max(0.0)
}

/// Builds a smoothstep piecewise-linear FFmpeg expression over per-frame `t`.
fn build_smoothstep_expr(points: &[(f64, f64)], fallback: f64) -> String {
    let mut pts = points.to_vec();
    pts.sort_by(|a, b| a.0.total_cmp(&b.0));
    pts.dedup_by(|a, b| (a.0 - b.0).abs() < 0.01);

    if pts.is_empty() {
        return format!("{fallback:.4}");
    }
    if pts.len() == 1 {
        return format!("{:.4}", pts[0].1);
    }

    let last_v = pts.last().unwrap().1;
    let mut expr = format!("{last_v:.4}");
    for win in pts.windows(2).rev() {
        let (t0, v0) = win[0];
        let (t1, v1) = win[1];
        let dt = (t1 - t0).max(0.001);
        // Smoothstep: u*u*(3 - 2*u) with u = clip((t - t0)/dt, 0, 1)
        let u = format!("clip((t-{t0:.4})/{dt:.4}\\,0\\,1)");
        let seg = format!("({v0:.4}+({v1:.4}-{v0:.4})*({u}*{u}*(3-2*{u})))");
        expr = format!("if(lt(t\\,{t1:.4})\\,{seg}\\,{expr})");
    }
    let (t_first, v_first) = pts[0];
    format!("if(lt(t\\,{t_first:.4})\\,{v_first:.4}\\,{expr})")
}

pub(crate) fn build_pan_x_expr(
    keyframes: &[CropKeyframe],
    fallback_cx: f32,
    trim_start: f64,
    speed: f64,
) -> String {
    let pts: Vec<(f64, f64)> = keyframes
        .iter()
        .map(|k| {
            (
                keyframe_output_time(k, trim_start, speed),
                k.crop_x.clamp(0.0, 1.0) as f64,
            )
        })
        .collect();
    let frac = build_smoothstep_expr(&pts, fallback_cx.clamp(0.0, 1.0) as f64);
    format!("(iw-out_w)*({frac})")
}

pub(crate) fn build_zoom_expr(
    keyframes: &[CropKeyframe],
    fallback_zoom: f32,
    trim_start: f64,
    speed: f64,
) -> (String, bool) {
    let base = fallback_zoom.clamp(1.0, 2.5) as f64;
    let pts: Vec<(f64, f64)> = keyframes
        .iter()
        .map(|k| {
            (
                keyframe_output_time(k, trim_start, speed),
                k.zoom.clamp(1.0, 2.5) as f64,
            )
        })
        .collect();
    let max_z = pts
        .iter()
        .map(|(_, z)| *z)
        .fold(base, f64::max);
    let active = max_z > 1.005;
    (build_smoothstep_expr(&pts, base), active)
}

fn sanitize_hex_color(raw: &str) -> String {
    let trimmed = raw.trim().trim_start_matches('#');
    if trimmed.len() == 6 && trimmed.chars().all(|c| c.is_ascii_hexdigit()) {
        format!("0x{}", trimmed.to_ascii_uppercase())
    } else {
        "0xFFFFFF".to_string()
    }
}

struct TempFileCleanup(Vec<PathBuf>);
impl Drop for TempFileCleanup {
    fn drop(&mut self) {
        for p in &self.0 {
            let _ = fs::remove_file(p);
        }
    }
}

/// Collects enabled subtitles from all timeline clips and remaps word timestamps onto
/// the unified output timeline so captions work seamlessly across multi-clip edits.
fn collect_project_subtitles(
    clips: &[TimelineClip],
    placed: &[PlacedTimelineClip],
) -> Option<SubtitleExportPayload> {
    let mut style_opt: Option<SubtitleStyle> = None;
    let mut words: Vec<SubtitleWord> = Vec::new();

    for (clip, pl) in clips.iter().zip(placed.iter()) {
        let Some(ref sub) = clip.subtitles else {
            continue;
        };
        if !sub.style.enabled || sub.words.is_empty() {
            continue;
        }
        if style_opt.is_none() {
            style_opt = Some(sub.style.clone());
        }
        let speed = (clip.speed as f64).clamp(0.25, 4.0);
        let t_in = clip.trim_start.max(0.0);
        let t_out = clip.trim_end.max(t_in + 0.1);

        for w in &sub.words {
            if w.end_secs <= t_in || w.start_secs >= t_out {
                continue;
            }
            let clamped_s = w.start_secs.max(t_in) - t_in;
            let clamped_e = w.end_secs.min(t_out) - t_in;
            let out_s = pl.start + clamped_s / speed;
            let out_e = pl.start + clamped_e / speed;
            if out_e - out_s >= 0.03 {
                words.push(SubtitleWord {
                    text: w.text.clone(),
                    start_secs: out_s,
                    end_secs: out_e,
                });
            }
        }
    }

    words.sort_by(|a, b| a.start_secs.total_cmp(&b.start_secs));
    style_opt.filter(|_| !words.is_empty()).map(|style| SubtitleExportPayload {
        words,
        style,
    })
}

/// Renders a complete Video Editor multi-track project via FFmpeg `-filter_complex_script`
/// with fast per-input seeking, true animated zoom+pan, isolated multi-track audio mixing,
/// project-wide captions, live progress, and cancellation.
pub fn render_project_with_progress(
    project: &ProjectRecord,
    clips_by_id: &HashMap<String, ClipRecord>,
    options: &ProjectExportOptions,
    output_dir: &Path,
    cancel: Option<&AtomicBool>,
    mut on_progress: impl FnMut(f32),
) -> Result<ExportResult> {
    let doc = &project.document;
    if doc.clips.is_empty() {
        bail!("project timeline has no video clips to render");
    }

    let (out_w, out_h) = doc.aspect.dims();
    let fps = doc.fps.clamp(24, 120);
    let (placed, total_dur_raw) = compute_clip_layout(&doc.clips);
    let total_dur = total_dur_raw.max(0.1);
    let ffmpeg = find_ffmpeg();
    let mut temp_files = TempFileCleanup(Vec::new());

    for c in &doc.clips {
        if !Path::new(&c.file_path).exists() {
            bail!("missing clip file on disk: {}", c.file_path);
        }
    }
    let active_audio: Vec<&TimelineAudioClip> = doc
        .audio_clips
        .iter()
        .filter(|a| !a.muted && a.duration_secs > 0.05 && Path::new(&a.file_path).exists())
        .collect();
    let active_img_overlays: Vec<(usize, &TimelineOverlay)> = doc
        .overlays
        .iter()
        .enumerate()
        .filter(|(_, o)| {
            o.kind == OverlayKind::Image
                && o.duration_secs > 0.05
                && o.image_path
                    .as_deref()
                    .map(|p| !p.is_empty() && Path::new(p).exists())
                    .unwrap_or(false)
        })
        .collect();

    let mut base_args: Vec<String> = vec![
        "-y".into(),
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
    ];

    // Fast per-input demuxer seek (-ss / -t) for every V1 clip so trimming deep into long clips is instant
    for c in &doc.clips {
        let start = c.trim_start.max(0.0);
        let raw_dur = (c.trim_end - start).max(0.1);
        if start > 0.01 {
            base_args.push("-ss".into());
            base_args.push(format!("{start:.4}"));
        }
        base_args.push("-t".into());
        base_args.push(format!("{raw_dur:.4}"));
        base_args.push("-i".into());
        base_args.push(c.file_path.clone());
    }

    let audio_input_offset = doc.clips.len();
    for a in &active_audio {
        let a_start = a.trim_start.max(0.0);
        let a_dur = a.duration_secs.max(0.1).min((total_dur - a.start_secs).max(0.1));
        if a_start > 0.01 {
            base_args.push("-ss".into());
            base_args.push(format!("{a_start:.4}"));
        }
        base_args.push("-t".into());
        base_args.push(format!("{a_dur:.4}"));
        base_args.push("-i".into());
        base_args.push(a.file_path.clone());
    }

    let img_input_offset = audio_input_offset + active_audio.len();
    for (_, ov) in &active_img_overlays {
        base_args.push("-i".into());
        base_args.push(ov.image_path.clone().unwrap_or_default());
    }

    // Probe audio stream count for each clip so stream indices are always in bounds
    let clip_audio_streams: Vec<usize> = doc
        .clips
        .iter()
        .map(|c| {
            if let Some(cid) = c.source_clip_id.as_deref() {
                if let Some(rec) = clips_by_id.get(cid) {
                    if !rec.tracks.is_empty() {
                        return rec.tracks.len();
                    }
                }
            }
            if c.has_audio == Some(false) {
                return 0;
            }
            probe_local_media(Path::new(&c.file_path))
                .map(|p| p.audio_streams)
                .unwrap_or(0)
        })
        .collect();

    let mut filter = String::new();
    let ar_ratio = out_w as f64 / out_h as f64;

    // 1) Normalize each V1 clip into [v{i}] (exact out_w x out_h @ fps) and [a{i}] (48kHz stereo)
    for (i, c) in doc.clips.iter().enumerate() {
        let start = c.trim_start.max(0.0);
        let speed = (c.speed as f64).clamp(0.25, 4.0);
        let dur = placed[i].duration;

        let mut v_cur = format!("vtrim_{i}");
        filter.push_str(&format!(
            "[{i}:v]setpts=(PTS-STARTPTS)/{speed:.4},trim=duration={dur:.4},setpts=PTS-STARTPTS[{v_cur}];\n"
        ));

        let src_rec = c
            .source_clip_id
            .as_deref()
            .and_then(|id| clips_by_id.get(id));
        let privacy_boxes: &[PrivacyBox] = src_rec
            .map(|r| r.edits.privacy_boxes.as_slice())
            .unwrap_or(&[]);

        if !privacy_boxes.is_empty() {
            let vid_w = src_rec.map(|r| r.width).unwrap_or(1920).max(160);
            let vid_h = src_rec.map(|r| r.height).unwrap_or(1080).max(120);
            v_cur = append_privacy_boxes_filter_prefixed(
                &mut filter,
                &v_cur,
                &format!("p{i}_"),
                privacy_boxes,
                vid_w,
                vid_h,
            );
        }

        let x_expr = build_pan_x_expr(&c.keyframes, c.crop_x, start, speed);
        let (zoom_expr, has_zoom) = build_zoom_expr(&c.keyframes, c.zoom, start, speed);
        let zoom_stage = if has_zoom {
            format!(
                ",scale=w='trunc({out_w}*({zoom_expr})/2)*2':h='trunc({out_h}*({zoom_expr})/2)*2':eval=frame:flags=bicubic,crop={out_w}:{out_h}:x='(iw-{out_w})/2':y='(ih-{out_h})/2'"
            )
        } else {
            String::new()
        };

        match c.frame_mode {
            ClipFrameMode::BlurFit => {
                let sigma = ((out_h as f32) * 0.015).round().clamp(10.0, 28.0) as u32;
                filter.push_str(&format!(
                    "[{v_cur}]split=2[bgsrc_{i}][fgsrc_{i}];\n\
                     [bgsrc_{i}]scale={out_w}:{out_h}:force_original_aspect_ratio=increase:flags=lanczos,crop={out_w}:{out_h},gblur=sigma={sigma},eq=brightness=-0.12:saturation=0.9,setsar=1[bg_{i}];\n\
                     [fgsrc_{i}]scale={out_w}:{out_h}:force_original_aspect_ratio=decrease:flags=lanczos,setsar=1[fg_{i}];\n\
                     [bg_{i}][fg_{i}]overlay=(W-w)/2:(H-h)/2{zoom_stage},fps={fps},format=yuv420p,setsar=1[v{i}];\n"
                ));
            }
            ClipFrameMode::SplitCam => {
                let top_h = ((out_h * 62 / 100) / 2) * 2;
                let bot_h = out_h.saturating_sub(top_h).max(2);
                let top_ratio = out_w as f64 / top_h as f64;
                let bot_ratio = out_w as f64 / bot_h as f64;
                let cam_x = c.split_cam_x.clamp(0.0, 1.0);
                let cam_y = c.split_cam_y.clamp(0.0, 1.0);
                filter.push_str(&format!(
                    "[{v_cur}]split=2[topsrc_{i}][botsrc_{i}];\n\
                     [topsrc_{i}]crop=w=trunc(min(iw\\,ih*{top_ratio:.4})/2)*2:h=trunc(min(ih\\,iw/{top_ratio:.4})/2)*2:x='{x_expr}':y=trunc((ih-out_h)/4)*2,scale={out_w}:{top_h}:flags=lanczos,setsar=1[top_{i}];\n\
                     [botsrc_{i}]crop=w=trunc(min(iw*0.42\\,ih*0.38*{bot_ratio:.4})/2)*2:h=trunc(min(ih*0.38\\,iw*0.42/{bot_ratio:.4})/2)*2:x=trunc(max(0\\,min(iw-out_w\\,iw*{cam_x:.4}-out_w/2))/2)*2:y=trunc(max(0\\,min(ih-out_h\\,ih*{cam_y:.4}-out_h/2))/2)*2,scale={out_w}:{bot_h}:flags=lanczos,setsar=1[bot_{i}];\n\
                     [top_{i}][bot_{i}]vstack=inputs=2{zoom_stage},fps={fps},format=yuv420p,setsar=1[v{i}];\n"
                ));
            }
            ClipFrameMode::Crop => {
                filter.push_str(&format!(
                    "[{v_cur}]crop=w=trunc(min(iw\\,ih*{ar_ratio:.4})/2)*2:h=trunc(min(ih\\,iw/{ar_ratio:.4})/2)*2:x='{x_expr}':y=trunc((ih-out_h)/4)*2,scale={out_w}:{out_h}:flags=lanczos{zoom_stage},fps={fps},format=yuv420p,setsar=1[v{i}];\n"
                ));
            }
        }

        // Multi-track isolated audio mixing per clip (never double-mix Mix with isolated tracks)
        let stream_count = clip_audio_streams[i];
        let isolated_tracks: Vec<&ClipTrackMix> = c
            .audio_tracks
            .iter()
            .filter(|t| t.kind != AudioTrackKind::Mix && t.stream_index < stream_count)
            .collect();

        let tempo = if (speed - 1.0).abs() > 0.01 {
            format!(",{}", atempo_chain(speed))
        } else {
            String::new()
        };
        let mut fades = String::new();
        if c.audio_fade_in > 0.05 {
            let fi = (c.audio_fade_in as f64).min(dur * 0.45);
            fades.push_str(&format!(",afade=t=in:st=0:d={fi:.3}"));
        }
        if c.audio_fade_out > 0.05 {
            let fo = (c.audio_fade_out as f64).min(dur * 0.45);
            let fo_st = (dur - fo).max(0.0);
            fades.push_str(&format!(",afade=t=out:st={fo_st:.3}:d={fo:.3}"));
        }

        let master_vol = c.volume.clamp(0.0, 2.5);
        if stream_count == 0 || c.muted || master_vol <= 0.001 {
            filter.push_str(&format!(
                "anullsrc=channel_layout=stereo:sample_rate=48000,atrim=duration={dur:.4},asetpts=PTS-STARTPTS[a{i}];\n"
            ));
        } else if !isolated_tracks.is_empty() {
            let active_iso: Vec<&ClipTrackMix> = isolated_tracks
                .into_iter()
                .filter(|t| !t.muted && t.volume > 0.001)
                .collect();
            if active_iso.is_empty() {
                filter.push_str(&format!(
                    "anullsrc=channel_layout=stereo:sample_rate=48000,atrim=duration={dur:.4},asetpts=PTS-STARTPTS[a{i}];\n"
                ));
            } else if active_iso.len() == 1 {
                let t = active_iso[0];
                let gain = (t.volume.clamp(0.0, 2.5) * master_vol).clamp(0.0, 4.0);
                filter.push_str(&format!(
                    "[{i}:a:{}]asetpts=PTS-STARTPTS{tempo},atrim=duration={dur:.4},asetpts=PTS-STARTPTS,volume={gain:.3}{fades},aformat=sample_fmts=fltp:sample_rates=48000:channel_layouts=stereo[a{i}];\n",
                    t.stream_index
                ));
            } else {
                let mut labels = Vec::with_capacity(active_iso.len());
                for (ti, t) in active_iso.iter().enumerate() {
                    let lbl = format!("c{i}_t{ti}");
                    let tv = t.volume.clamp(0.0, 2.5);
                    filter.push_str(&format!(
                        "[{i}:a:{}]asetpts=PTS-STARTPTS,volume={tv:.3},aformat=sample_fmts=fltp:sample_rates=48000:channel_layouts=stereo[{lbl}];\n",
                        t.stream_index
                    ));
                    labels.push(lbl);
                }
                let ins: String = labels.iter().map(|l| format!("[{l}]")).collect();
                filter.push_str(&format!(
                    "{ins}amix=inputs={}:duration=longest:dropout_transition=0:normalize=0{tempo},atrim=duration={dur:.4},asetpts=PTS-STARTPTS,volume={master_vol:.3}{fades},aformat=sample_fmts=fltp:sample_rates=48000:channel_layouts=stereo[a{i}];\n",
                    labels.len()
                ));
            }
        } else {
            filter.push_str(&format!(
                "[{i}:a:0]asetpts=PTS-STARTPTS{tempo},atrim=duration={dur:.4},asetpts=PTS-STARTPTS,volume={master_vol:.3}{fades},aformat=sample_fmts=fltp:sample_rates=48000:channel_layouts=stereo[a{i}];\n"
            ));
        }
    }

    // 2) Stitch V1 clips using exact shared layout offsets (1:1 parity with preview)
    let mut cur_v = "v0".to_string();
    let mut cur_a = "a0".to_string();

    for i in 1..doc.clips.len() {
        let next_v = format!("vm_{i}");
        let next_a = format!("am_{i}");

        if let Some(xfade) = doc.clips[i].transition_in.xfade_name() {
            let td = placed[i].overlap_in;
            let offset = placed[i].start;
            filter.push_str(&format!(
                "[{cur_v}][v{i}]xfade=transition={xfade}:duration={td:.4}:offset={offset:.4},format=yuv420p[{next_v}];\n\
                 [{cur_a}][a{i}]acrossfade=d={td:.4}:c1=tri:c2=tri[{next_a}];\n"
            ));
        } else {
            filter.push_str(&format!(
                "[{cur_v}][v{i}]concat=n=2:v=1:a=0[{next_v}];\n\
                 [{cur_a}][a{i}]concat=n=2:v=0:a=1[{next_a}];\n"
            ));
        }
        cur_v = next_v;
        cur_a = next_a;
    }

    // 3) Apply V2 image overlays (exact center-anchored WYSIWYG coordinates)
    for (idx, (_, ov)) in active_img_overlays.iter().enumerate() {
        let inp = img_input_offset + idx;
        let target_w = (((out_w as f32) * ov.scale.clamp(0.08, 0.95)) as u32 / 2 * 2).max(16);
        let cx = ov.x.clamp(0.0, 1.0);
        let cy = ov.y.clamp(0.0, 1.0);
        let t0 = ov.start_secs.max(0.0);
        let t1 = (t0 + ov.duration_secs.max(0.1)).min(total_dur + 1.0);
        let next_v = format!("vimg_{idx}");
        filter.push_str(&format!(
            "[{inp}:v]scale={target_w}:-2:flags=lanczos,format=rgba[ovimg_{idx}];\n\
             [{cur_v}][ovimg_{idx}]overlay=x='max(0\\,min(W-w\\,W*{cx:.4}-w/2))':y='max(0\\,min(H-h\\,H*{cy:.4}-h/2))':enable='between(t\\,{t0:.3}\\,{t1:.3})'[{next_v}];\n"
        ));
        cur_v = next_v;
    }

    // 4) Apply V2 text callout overlays (exact center-anchored WYSIWYG coordinates)
    let font_esc = find_caption_font_escaped();
    for (idx, ov) in doc
        .overlays
        .iter()
        .filter(|o| {
            o.kind == OverlayKind::Text && !o.text.trim().is_empty() && o.duration_secs > 0.05
        })
        .enumerate()
    {
        let txt = escape_drawtext_val(ov.text.trim());
        let color = sanitize_hex_color(&ov.color);
        let fsize = ((ov.font_size as f32) * ov.scale.clamp(0.4, 2.5))
            .round()
            .clamp(16.0, 180.0) as u32;
        let cx = ov.x.clamp(0.05, 0.95);
        let cy = ov.y.clamp(0.05, 0.95);
        let t0 = ov.start_secs.max(0.0);
        let t1 = (t0 + ov.duration_secs.max(0.1)).min(total_dur + 1.0);
        let box_cfg = if ov.background_pill {
            ":box=1:boxcolor=0x000000@0.68:boxborderw=14"
        } else {
            ""
        };
        let next_v = format!("vtxt_{idx}");
        filter.push_str(&format!(
            "[{cur_v}]drawtext=fontfile='{font_esc}':text='{txt}':fontcolor={color}:fontsize={fsize}:borderw=3:bordercolor=0x000000@0.9{box_cfg}:x='max(0\\,min(w-text_w\\,w*{cx:.4}-text_w/2))':y='max(0\\,min(h-text_h\\,h*{cy:.4}-text_h/2))':enable='between(t\\,{t0:.3}\\,{t1:.3})'[{next_v}];\n"
        ));
        cur_v = next_v;
    }

    // 5) Project-wide Whisper Auto-Captions burn-in (if any clip has enabled subtitles)
    if let Some(sub_payload) = collect_project_subtitles(&doc.clips, &placed) {
        let ass_path = std::env::temp_dir()
            .join(format!("clippy-proj-sub-{}.ass", uuid::Uuid::new_v4()));
        write_capcut_ass_file(
            &ass_path,
            &sub_payload,
            out_w,
            out_h,
            0.0,
            total_dur,
            &[(0.0, total_dur)],
            1.0,
        )?;
        let ass_esc = escape_filter_path(&ass_path);
        temp_files.0.push(ass_path);
        let next_v = "vsub".to_string();
        filter.push_str(&format!("[{cur_v}]ass='{ass_esc}'[{next_v}];\n"));
        cur_v = next_v;
    }

    // 6) Optional Clippy watermark
    if doc.watermark {
        cur_v = append_watermark_filter(&mut filter, &cur_v, out_w, out_h);
    }

    // 7) Voice cleanup on main timeline audio (optional)
    if doc.mastering.voice_cleanup {
        let next_a = "a1_clean".to_string();
        filter.push_str(&format!(
            "[{cur_a}]highpass=f=80,afftdn=nf=-25[{next_a}];\n"
        ));
        cur_a = next_a;
    }

    // 8) Mix Music & SFX tracks (with optional auto-ducking via sidechaincompress)
    if !active_audio.is_empty() {
        let mut music_labels = Vec::new();
        let mut any_duck = false;
        for (idx, a) in active_audio.iter().enumerate() {
            let inp = audio_input_offset + idx;
            let a_dur = a.duration_secs.max(0.1).min((total_dur - a.start_secs).max(0.1));
            let delay_ms = (a.start_secs.max(0.0) * 1000.0).round() as u64;
            let vol = a.volume.clamp(0.0, 2.5);
            let mut chain = format!(
                "[{inp}:a:0]atrim=duration={a_dur:.4},asetpts=PTS-STARTPTS,volume={vol:.3}"
            );
            if a.fade_in_secs > 0.05 {
                let fi = (a.fade_in_secs as f64).min(a_dur * 0.45);
                chain.push_str(&format!(",afade=t=in:st=0:d={fi:.3}"));
            }
            if a.fade_out_secs > 0.05 {
                let fo = (a.fade_out_secs as f64).min(a_dur * 0.45);
                let fo_st = (a_dur - fo).max(0.0);
                chain.push_str(&format!(",afade=t=out:st={fo_st:.3}:d={fo:.3}"));
            }
            if delay_ms > 0 {
                chain.push_str(&format!(",adelay={delay_ms}|{delay_ms}"));
            }
            let lbl = format!("mus_{idx}");
            chain.push_str(&format!(
                ",aformat=sample_fmts=fltp:sample_rates=48000:channel_layouts=stereo[{lbl}];\n"
            ));
            filter.push_str(&chain);
            music_labels.push(lbl);
            if a.auto_duck {
                any_duck = true;
            }
        }

        let music_bus = if music_labels.len() == 1 {
            music_labels[0].clone()
        } else {
            let inputs: String = music_labels.iter().map(|l| format!("[{l}]")).collect();
            filter.push_str(&format!(
                "{inputs}amix=inputs={}:duration=longest:dropout_transition=0:normalize=0[music_bus];\n",
                music_labels.len()
            ));
            "music_bus".to_string()
        };

        if any_duck {
            let ratio = (doc.mastering.auto_duck_db.abs() / 2.0).clamp(2.5, 10.0);
            filter.push_str(&format!(
                "[{cur_a}]asplit=2[a1_mix][a1_sc];\n\
                 [{music_bus}][a1_sc]sidechaincompress=threshold=0.04:ratio={ratio:.2}:attack=25:release=320[music_ducked];\n\
                 [a1_mix][music_ducked]amix=inputs=2:duration=first:dropout_transition=0:normalize=0[a_mixed];\n"
            ));
        } else {
            filter.push_str(&format!(
                "[{cur_a}][{music_bus}]amix=inputs=2:duration=first:dropout_transition=0:normalize=0[a_mixed];\n"
            ));
        }
        cur_a = "a_mixed".to_string();
    }

    // 9) Audio mastering: optional loudnorm (+ aresample=48000 since single-pass loudnorm upsamples to 192 kHz)
    if doc.mastering.normalize_loudness {
        let lufs = doc.mastering.target_lufs.clamp(-24.0, -9.0);
        filter.push_str(&format!(
            "[{cur_a}]loudnorm=I={lufs:.1}:TP=-1.5:LRA=11,aresample=48000,alimiter=limit=0.95:attack=5:release=50[a_final]"
        ));
    } else {
        filter.push_str(&format!(
            "[{cur_a}]alimiter=limit=0.95:attack=5:release=50[a_final]"
        ));
    }
    cur_a = "a_final".to_string();

    // Write filter_complex to a temp file so long timelines never hit Windows' 32 KB command-line limit
    let script_path = std::env::temp_dir()
        .join(format!("clippy-fc-{}.txt", uuid::Uuid::new_v4()));
    fs::write(&script_path, &filter).context("failed writing FFmpeg filter_complex_script")?;
    temp_files.0.push(script_path.clone());

    base_args.push("-filter_complex_script".into());
    base_args.push(script_path.to_string_lossy().to_string());
    base_args.push("-map".into());
    base_args.push(format!("[{cur_v}]"));
    base_args.push("-map".into());
    base_args.push(format!("[{cur_a}]"));

    let audio_kbps = 192u32;
    let target_video_kbps: Option<u32> = match options.target_size {
        ExportTargetSize::Original => None,
        ExportTargetSize::Discord10Mb => {
            let total_kbits = (9.3 * 1024.0 * 8.0) / total_dur.max(0.5);
            Some((total_kbits as u32).saturating_sub(audio_kbps).clamp(450, 22_000))
        }
        ExportTargetSize::Discord20Mb => {
            let total_kbits = (18.8 * 1024.0 * 8.0) / total_dur.max(0.5);
            Some((total_kbits as u32).saturating_sub(audio_kbps).clamp(600, 28_000))
        }
        ExportTargetSize::Discord25Mb => {
            let total_kbits = (23.8 * 1024.0 * 8.0) / total_dur.max(0.5);
            Some((total_kbits as u32).saturating_sub(audio_kbps).clamp(700, 32_000))
        }
        ExportTargetSize::Discord50Mb => {
            let total_kbits = (47.5 * 1024.0 * 8.0) / total_dur.max(0.5);
            Some((total_kbits as u32).saturating_sub(audio_kbps).clamp(900, 42_000))
        }
        ExportTargetSize::Discord100Mb => {
            let total_kbits = (95.0 * 1024.0 * 8.0) / total_dur.max(0.5);
            Some((total_kbits as u32).saturating_sub(audio_kbps).clamp(1200, 50_000))
        }
    };

    let safe_stem: String = project
        .name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let stem = if safe_stem.trim_matches('_').is_empty() {
        "clippy_project"
    } else {
        safe_stem.trim_matches('_')
    };

    let out_path = if let Some(ref custom) = options.output_path {
        if let Some(parent) = custom.parent() {
            fs::create_dir_all(parent)?;
        }
        let norm = |p: &Path| -> String {
            fs::canonicalize(p)
                .unwrap_or_else(|_| p.to_path_buf())
                .to_string_lossy()
                .replace('/', "\\")
                .to_ascii_lowercase()
        };
        let out_norm = norm(custom);
        let collides_input = doc
            .clips
            .iter()
            .map(|c| Path::new(&c.file_path))
            .chain(doc.audio_clips.iter().map(|a| Path::new(&a.file_path)))
            .chain(
                doc.overlays
                    .iter()
                    .filter_map(|o| o.image_path.as_deref().map(Path::new)),
            )
            .any(|p| norm(p) == out_norm);
        if collides_input {
            bail!("Choose a different filename or folder so a source clip isn't overwritten.");
        }
        custom.clone()
    } else {
        fs::create_dir_all(output_dir)?;
        unique_export_path(output_dir, stem, "edit", "mp4")
    };

    // Render into a sibling temp file first so failed or cancelled renders never clobber an existing file.
    let tmp_out_path = out_path.with_file_name(format!(
        ".{}.clippy-tmp-{}.mp4",
        out_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("export"),
        uuid::Uuid::new_v4().simple()
    ));

    let primary = preferred_video_encoder();
    let encoders = if primary == VideoEncoder::X264 {
        vec![VideoEncoder::X264]
    } else {
        vec![primary, VideoEncoder::X264]
    };

    let mut last_err = String::new();
    let mut rendered = false;
    for enc in encoders {
        let mut args = base_args.clone();
        push_video_encode_args(&mut args, enc, target_video_kbps);
        args.extend(
            [
                "-c:a",
                "aac",
                "-b:a",
                &format!("{audio_kbps}k"),
                "-movflags",
                "+faststart",
            ]
            .into_iter()
            .map(String::from),
        );

        match run_ffmpeg_monitored(
            &ffmpeg,
            &args,
            &tmp_out_path,
            total_dur,
            cancel,
            &mut on_progress,
        ) {
            Ok((true, false, _)) => {
                rendered = true;
                break;
            }
            Ok((_, true, _)) => {
                let _ = fs::remove_file(&tmp_out_path);
                bail!("Export cancelled");
            }
            Ok((false, false, stderr)) => {
                let _ = fs::remove_file(&tmp_out_path);
                last_err = stderr.trim().to_string();
            }
            Err(e) => {
                let _ = fs::remove_file(&tmp_out_path);
                last_err = format!("{e:#}");
            }
        }
    }

    if !rendered {
        let _ = fs::remove_file(&tmp_out_path);
        bail!("Video export failed: {last_err}");
    }

    if out_path.exists() {
        let _ = fs::remove_file(&out_path);
    }
    fs::rename(&tmp_out_path, &out_path).with_context(|| {
        let _ = fs::remove_file(&tmp_out_path);
        format!("failed finalizing export at {}", out_path.display())
    })?;

    let size = fs::metadata(&out_path).map(|m| m.len()).unwrap_or(0);
    let copied = if options.copy_to_clipboard {
        copy_file_to_clipboard(&out_path)?;
        true
    } else {
        false
    };

    Ok(ExportResult {
        output_path: out_path.to_string_lossy().to_string(),
        file_size_bytes: size,
        copied_to_clipboard: copied,
    })
}

fn secs_to_smpte(secs: f64, fps: u32) -> String {
    let fps_f = fps.max(1) as f64;
    let total_frames = (secs.max(0.0) * fps_f).round() as u64;
    let f = total_frames % (fps.max(1) as u64);
    let total_secs = total_frames / (fps.max(1) as u64);
    let s = total_secs % 60;
    let m = (total_secs / 60) % 60;
    let h = total_secs / 3600;
    format!("{h:02}:{m:02}:{s:02}:{f:02}")
}

/// Exports a CMX 3600 EDL timeline aligned with `compute_clip_layout` (transition-aware).
pub fn export_project_edl(project: &ProjectRecord, out_path: &Path) -> Result<()> {
    let doc = &project.document;
    let fps = doc.fps.clamp(24, 60);
    let (placed, _) = compute_clip_layout(&doc.clips);
    let mut edl = String::new();
    edl.push_str(&format!("TITLE: {}\r\n", project.name.to_uppercase()));
    edl.push_str("FCM: NON-DROP FRAME\r\n\r\n");

    for (idx, (clip, pl)) in doc.clips.iter().zip(placed.iter()).enumerate() {
        let num = idx + 1;
        let src_in = clip.trim_start.max(0.0);
        let src_out = clip.trim_end.max(src_in + 0.1);
        let reel = format!("CL{num:04}");

        edl.push_str(&format!(
            "{num:03}  {reel:<8} AA/V  C        {} {} {} {}\r\n",
            secs_to_smpte(src_in, fps),
            secs_to_smpte(src_out, fps),
            secs_to_smpte(pl.start, fps),
            secs_to_smpte(pl.end, fps),
        ));
        edl.push_str(&format!("* FROM CLIP NAME: {}\r\n", clip.label));
        edl.push_str(&format!("* SOURCE FILE: {}\r\n\r\n", clip.file_path));
    }

    if let Some(parent) = out_path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(out_path, edl)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pan_and_zoom_exprs_and_shared_layout_match_parity() {
        let kfs = vec![
            CropKeyframe {
                time_secs: 1.0,
                crop_x: 0.2,
                zoom: 1.0,
                source_time_based: true,
            },
            CropKeyframe {
                time_secs: 3.0,
                crop_x: 0.8,
                zoom: 1.35,
                source_time_based: true,
            },
        ];
        let pan = build_pan_x_expr(&kfs, 0.5, 1.0, 1.0);
        assert!(pan.contains("0.2000"));
        assert!(pan.contains("0.8000"));
        let (zoom, active) = build_zoom_expr(&kfs, 1.0, 1.0, 1.0);
        assert!(active);
        assert!(zoom.contains("1.3500"));

        let doc = ProjectDocument {
            clips: vec![
                TimelineClip {
                    id: "c1".into(),
                    source_clip_id: None,
                    file_path: "a.mp4".into(),
                    label: "A".into(),
                    source_duration: 4.0,
                    trim_start: 0.0,
                    trim_end: 4.0,
                    speed: 1.0,
                    volume: 1.0,
                    muted: false,
                    audio_fade_in: 0.0,
                    audio_fade_out: 0.0,
                    audio_tracks: vec![],
                    frame_mode: ClipFrameMode::Crop,
                    crop_x: 0.5,
                    zoom: 1.0,
                    split_cam_x: 0.85,
                    split_cam_y: 0.82,
                    keyframes: vec![],
                    subtitles: None,
                    transition_in: TransitionKind::None,
                    transition_duration: 0.4,
                    has_audio: Some(true),
                },
                TimelineClip {
                    id: "c2".into(),
                    source_clip_id: None,
                    file_path: "b.mp4".into(),
                    label: "B".into(),
                    source_duration: 4.0,
                    trim_start: 0.0,
                    trim_end: 4.0,
                    speed: 2.0,
                    volume: 1.0,
                    muted: false,
                    audio_fade_in: 0.0,
                    audio_fade_out: 0.0,
                    audio_tracks: vec![],
                    frame_mode: ClipFrameMode::Crop,
                    crop_x: 0.5,
                    zoom: 1.0,
                    split_cam_x: 0.85,
                    split_cam_y: 0.82,
                    keyframes: vec![],
                    subtitles: None,
                    transition_in: TransitionKind::Fade,
                    transition_duration: 0.5,
                    has_audio: Some(true),
                },
            ],
            ..ProjectDocument::default()
        };
        let (placed, dur) = compute_clip_layout(&doc.clips);
        assert!((placed[1].start - 3.5).abs() < 0.01);
        assert!((dur - 5.5).abs() < 0.01);
    }

    #[test]
    fn clippycut_renders_multiclip_animated_zoom_multitrack_captions_and_music_e2e() {
        let ffmpeg = find_ffmpeg();
        if new_hidden_cmd(&ffmpeg).arg("-version").output().is_err() {
            return;
        }
        let tmp = std::env::temp_dir().join(format!("clippycut-v2-e2e-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&tmp).unwrap();
        let clip_a = tmp.join("a.mp4");
        let clip_b = tmp.join("b.mp4");
        let music = tmp.join("bgm.wav");
        let out_mp4 = tmp.join("final.mp4");

        // Clip A has 3 audio streams (0=Mix, 1=Game, 2=Mic) just like Clippy's real recorder
        let st_a = new_hidden_cmd(&ffmpeg)
            .args([
                "-y",
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=s=640x360:r=30:d=2.0",
                "-f",
                "lavfi",
                "-i",
                "sine=f=440:d=2.0",
                "-f",
                "lavfi",
                "-i",
                "sine=f=550:d=2.0",
                "-f",
                "lavfi",
                "-i",
                "sine=f=660:d=2.0",
                "-map",
                "0:v",
                "-map",
                "1:a",
                "-map",
                "2:a",
                "-map",
                "3:a",
                "-c:v",
                "libx264",
                "-preset",
                "ultrafast",
                "-c:a",
                "aac",
            ])
            .arg(&clip_a)
            .status()
            .expect("gen clip_a");
        assert!(st_a.success());

        let st_b = new_hidden_cmd(&ffmpeg)
            .args([
                "-y",
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=s=640x360:r=30:d=1.5",
                "-f",
                "lavfi",
                "-i",
                "sine=f=880:d=1.5",
                "-c:v",
                "libx264",
                "-preset",
                "ultrafast",
                "-c:a",
                "aac",
            ])
            .arg(&clip_b)
            .status()
            .expect("gen clip_b");
        assert!(st_b.success());

        let st_m = new_hidden_cmd(&ffmpeg)
            .args([
                "-y",
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "sine=f=220:d=3",
            ])
            .arg(&music)
            .status()
            .expect("gen music");
        assert!(st_m.success());

        let project = ProjectRecord {
            id: "proj-v2-e2e".into(),
            name: "Clutch Montage".into(),
            created_at: "2026-12-18T00:00:00Z".into(),
            updated_at: "2026-12-18T00:00:00Z".into(),
            document: ProjectDocument {
                version: 2,
                aspect: ProjectAspect::Vertical9x16,
                fps: 30,
                clips: vec![
                    TimelineClip {
                        id: "t1".into(),
                        source_clip_id: None,
                        file_path: clip_a.to_string_lossy().to_string(),
                        label: "Clip A".into(),
                        source_duration: 2.0,
                        trim_start: 0.3,
                        trim_end: 1.8,
                        speed: 1.0,
                        volume: 1.0,
                        muted: false,
                        audio_fade_in: 0.1,
                        audio_fade_out: 0.1,
                        audio_tracks: vec![
                            ClipTrackMix {
                                track_id: "game".into(),
                                stream_index: 1,
                                kind: AudioTrackKind::Game,
                                label: "Game Audio".into(),
                                volume: 0.8,
                                muted: false,
                            },
                            ClipTrackMix {
                                track_id: "mic".into(),
                                stream_index: 2,
                                kind: AudioTrackKind::Mic,
                                label: "Microphone".into(),
                                volume: 1.2,
                                muted: false,
                            },
                        ],
                        frame_mode: ClipFrameMode::Crop,
                        crop_x: 0.5,
                        zoom: 1.0,
                        split_cam_x: 0.85,
                        split_cam_y: 0.82,
                        keyframes: vec![
                            CropKeyframe {
                                time_secs: 0.4,
                                crop_x: 0.2,
                                zoom: 1.0,
                                source_time_based: true,
                            },
                            CropKeyframe {
                                time_secs: 1.2,
                                crop_x: 0.8,
                                zoom: 1.35,
                                source_time_based: true,
                            },
                        ],
                        subtitles: Some(SubtitleExportPayload {
                            words: vec![
                                SubtitleWord {
                                    text: "INSANE".into(),
                                    start_secs: 0.5,
                                    end_secs: 0.9,
                                },
                                SubtitleWord {
                                    text: "CLUTCH".into(),
                                    start_secs: 0.9,
                                    end_secs: 1.4,
                                },
                            ],
                            style: SubtitleStyle {
                                enabled: true,
                                ..SubtitleStyle::default()
                            },
                        }),
                        transition_in: TransitionKind::None,
                        transition_duration: 0.3,
                        has_audio: Some(true),
                    },
                    TimelineClip {
                        id: "t2".into(),
                        source_clip_id: None,
                        file_path: clip_b.to_string_lossy().to_string(),
                        label: "Clip B".into(),
                        source_duration: 1.5,
                        trim_start: 0.0,
                        trim_end: 1.5,
                        speed: 1.0,
                        volume: 1.0,
                        muted: false,
                        audio_fade_in: 0.0,
                        audio_fade_out: 0.0,
                        audio_tracks: vec![],
                        frame_mode: ClipFrameMode::SplitCam,
                        crop_x: 0.5,
                        zoom: 1.0,
                        split_cam_x: 0.85,
                        split_cam_y: 0.82,
                        keyframes: vec![],
                        subtitles: None,
                        transition_in: TransitionKind::ZoomIn,
                        transition_duration: 0.3,
                        has_audio: Some(true),
                    },
                ],
                overlays: vec![TimelineOverlay {
                    id: "ov1".into(),
                    kind: OverlayKind::Text,
                    lane: 0,
                    start_secs: 0.2,
                    duration_secs: 1.2,
                    x: 0.5,
                    y: 0.2,
                    scale: 1.0,
                    text: "BOOM".into(),
                    color: "#FACC15".into(),
                    font_size: 48,
                    background_pill: true,
                    image_path: None,
                }],
                audio_clips: vec![TimelineAudioClip {
                    id: "a1".into(),
                    lane: 0,
                    file_path: music.to_string_lossy().to_string(),
                    label: "BGM".into(),
                    source_duration: 3.0,
                    start_secs: 0.0,
                    trim_start: 0.2,
                    duration_secs: 2.2,
                    volume: 0.35,
                    muted: false,
                    fade_in_secs: 0.2,
                    fade_out_secs: 0.3,
                    auto_duck: true,
                }],
                beat_markers: vec![0.5, 1.5],
                safe_zone: Some("tiktok".into()),
                mastering: AudioMasteringSettings {
                    normalize_loudness: true,
                    target_lufs: -14.0,
                    voice_cleanup: false,
                    auto_duck_db: -10.0,
                },
                watermark: false,
            },
        };

        // Pass clip_a's 3-stream metadata via clips_by_id or probe fallback
        let res = render_project_with_progress(
            &project,
            &HashMap::new(),
            &ProjectExportOptions {
                target_size: ExportTargetSize::Original,
                copy_to_clipboard: false,
                output_path: Some(out_mp4.clone()),
            },
            &tmp,
            None,
            |_| {},
        )
        .expect("ClippyCut v2 E2E render should succeed");

        assert!(res.file_size_bytes > 5_000);
        let probed = probe_local_media(&out_mp4).expect("probe output");
        assert_eq!(probed.width, 1080);
        assert_eq!(probed.height, 1920);
        assert!(probed.has_audio);
        assert!(probed.duration_secs >= 2.2);

        let edl_path = tmp.join("timeline.edl");
        export_project_edl(&project, &edl_path).expect("export edl");
        let edl_text = fs::read_to_string(&edl_path).unwrap();
        assert!(edl_text.contains("001  CL0001"));
        assert!(edl_text.contains("002  CL0002"));

        let _ = fs::remove_dir_all(&tmp);
    }
}
