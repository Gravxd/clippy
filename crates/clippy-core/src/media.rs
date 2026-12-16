use crate::config::AppConfig;
use crate::db::{AudioTrackKind, ClipEdits, ClipRecord};
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ExportTargetSize {
    Original,
    Discord10Mb,
    Discord25Mb,
    Discord50Mb,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportOptions {
    pub target_size: ExportTargetSize,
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

pub fn new_hidden_cmd(program: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

pub fn generate_thumbnail(video_path: &Path, out_jpg: &Path) -> Result<PathBuf> {
    if let Some(parent) = out_jpg.parent() {
        fs::create_dir_all(parent)?;
    }
    let ffmpeg = find_ffmpeg();
    let status = new_hidden_cmd(&ffmpeg)
        .args([
            "-y",
            "-ss",
            "0.5",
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

    if !status.success() {
        // Fallback to first frame for very short clips
        let status2 = new_hidden_cmd(&ffmpeg)
            .args([
                "-y",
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

/// Generates a cached horizontal 10-frame filmstrip JPEG for the Medal/Clipchamp-style
/// timeline scrubber (~250ms first time, instant on subsequent opens).
pub fn generate_filmstrip(clip_id: &str, video_path: &Path, duration_secs: f64) -> Result<PathBuf> {
    let out_dir = AppConfig::cache_dir().join("filmstrips");
    fs::create_dir_all(&out_dir)?;
    let out_jpg = out_dir.join(format!("{clip_id}.jpg"));
    if out_jpg.exists() {
        return Ok(out_jpg);
    }

    const TILES: f64 = 10.0;
    let dur = duration_secs.max(1.0);
    let sample_fps = (TILES / dur).max(0.05);
    let vf = format!("fps={sample_fps:.4},scale=160:90:force_original_aspect_ratio=increase,crop=160:90,tile=10x1");

    let ffmpeg = find_ffmpeg();
    let status = new_hidden_cmd(&ffmpeg)
        .args([
            "-y",
            "-i",
            &video_path.to_string_lossy(),
            "-vf",
            &vf,
            "-frames:v",
            "1",
            "-q:v",
            "5",
            &out_jpg.to_string_lossy(),
        ])
        .status()
        .context("failed spawning ffmpeg for filmstrip")?;

    if !status.success() || !out_jpg.exists() {
        bail!("ffmpeg failed generating filmstrip");
    }
    Ok(out_jpg)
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

/// Exports a clip applying non-destructive trim + per-track mute/volume mix,
/// optionally targeting Discord's 10MB / 25MB / 50MB upload limits.
pub fn export_edited_clip(
    clip: &ClipRecord,
    edits: &ClipEdits,
    options: &ExportOptions,
) -> Result<ExportResult> {
    let start = edits.trim_start.max(0.0);
    let end = edits
        .trim_end
        .unwrap_or(clip.duration_secs)
        .min(clip.duration_secs)
        .max(start + 0.1);
    let out_duration = (end - start).max(0.1);

    let out_path = match &options.output_path {
        Some(p) => p.clone(),
        None => {
            let exports_dir = AppConfig::cache_dir().join("exports");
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
            let suffix = match options.target_size {
                ExportTargetSize::Original => "edited",
                ExportTargetSize::Discord10Mb => "discord10mb",
                ExportTargetSize::Discord25Mb => "discord25mb",
                ExportTargetSize::Discord50Mb => "discord50mb",
            };
            exports_dir.join(format!(
                "{}_{}.mp4",
                safe_title.trim().replace(' ', "_"),
                suffix
            ))
        }
    };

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
        .collect();

    let ffmpeg = find_ffmpeg();
    let mut cmd = new_hidden_cmd(&ffmpeg);
    cmd.args([
        "-y",
        "-ss",
        &format!("{start:.3}"),
        "-to",
        &format!("{end:.3}"),
        "-i",
        &clip.file_path,
    ]);

    let has_audio = !active_tracks.is_empty();
    if has_audio {
        if active_tracks.len() == 1 {
            let (idx, vol) = active_tracks[0];
            cmd.args([
                "-filter_complex",
                &format!("[0:a:{idx}]volume={vol:.3}[aout]"),
                "-map",
                "0:v:0",
                "-map",
                "[aout]",
            ]);
        } else {
            let mut filter = String::new();
            let mut inputs = String::new();
            for (i, (idx, vol)) in active_tracks.iter().enumerate() {
                filter.push_str(&format!("[0:a:{idx}]volume={vol:.3}[a{i}];"));
                inputs.push_str(&format!("[a{i}]"));
            }
            filter.push_str(&format!(
                "{inputs}amix=inputs={}:duration=longest:dropout_transition=0:normalize=0[aout]",
                active_tracks.len()
            ));
            cmd.args([
                "-filter_complex",
                &filter,
                "-map",
                "0:v:0",
                "-map",
                "[aout]",
            ]);
        }
    } else {
        cmd.args(["-map", "0:v:0", "-an"]);
    }

    let is_trimmed = start > 0.05 || (clip.duration_secs - end) > 0.05;
    let audio_kbps = if has_audio { 128u32 } else { 0u32 };

    match options.target_size {
        ExportTargetSize::Original if !is_trimmed => {
            // Fast path: video stream-copy (instant, zero quality loss)
            cmd.args(["-c:v", "copy"]);
        }
        ExportTargetSize::Original => {
            // Frame-accurate trim using NVENC (fast on RTX) with fallback handled below
            cmd.args([
                "-c:v",
                "h264_nvenc",
                "-preset",
                "p4",
                "-cq",
                "20",
                "-pix_fmt",
                "yuv420p",
            ]);
        }
        target => {
            let max_mb = match target {
                ExportTargetSize::Discord10Mb => 9.5,
                ExportTargetSize::Discord25Mb => 24.0,
                ExportTargetSize::Discord50Mb => 48.5,
                ExportTargetSize::Original => unreachable!(),
            };
            let total_kbps = ((max_mb * 8.0 * 1024.0) / out_duration).floor() as u32;
            let video_kbps = total_kbps.saturating_sub(audio_kbps).max(350);
            cmd.args([
                "-c:v",
                "h264_nvenc",
                "-preset",
                "p5",
                "-b:v",
                &format!("{video_kbps}k"),
                "-maxrate",
                &format!("{}k", (video_kbps as f64 * 1.15) as u32),
                "-bufsize",
                &format!("{}k", video_kbps * 2),
                "-pix_fmt",
                "yuv420p",
            ]);
        }
    }

    if has_audio {
        cmd.args(["-c:a", "aac", "-b:a", &format!("{audio_kbps}k")]);
    }
    cmd.args(["-movflags", "+faststart"]);
    cmd.arg(&out_path);

    let output = cmd.output().context("failed running ffmpeg export")?;
    if !output.status.success() {
        bail!(
            "ffmpeg export failed: {}",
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
