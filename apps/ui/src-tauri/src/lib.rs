mod stream_deck;
mod updater;

use clippy_core::audio_devices::{
    get_audio_device_levels, list_audio_devices, list_running_apps, AudioDevice, RunningApp,
};
use clippy_core::config::{AppConfig, ResourceEstimate};
use clippy_core::db::{ClipEdits, ClipRecord, ClippyDb, ScreenshotRecord};
use clippy_core::game_icons::resolve_game_icons;
use clippy_core::hardware::{probe_hardware_capabilities, HardwareCapabilities};
use clippy_core::installed_games::{
    discover_installed_games as core_discover_installed_games, InstalledGame,
};
use clippy_core::ipc::{
    CaptureTargetOverride, DaemonCommand, DaemonStatus, DAEMON_IPC_ADDR, IPC_TOKEN_HEADER,
};
use clippy_core::media::{
    copy_file_to_clipboard, export_clip_audio as core_export_clip_audio,
    export_clip_gif as core_export_clip_gif, export_edited_clip_with_progress,
    extract_bookmark_clip as core_extract_bookmark_clip, extract_isolated_audio_tracks,
    generate_filmstrip, generate_thumbnail_at, generate_track_waveforms, generate_waveform_peaks,
    grab_clip_frame as core_grab_clip_frame, import_external_clip as core_import_external_clip,
    play_save_sound, prepare_custom_save_sound as core_prepare_custom_save_sound,
    prewarm_clipboard_export, stitch_clips,
    AudioExportOptions, ExportOptions, ExportResult, ExtractedTrackFile, GifExportOptions,
    GrabFrameOptions,
};
use clippy_core::storage::{
    dir_size_bytes, list_capture_windows as core_list_capture_windows, list_displays, list_drives,
    CaptureWindowInfo, DisplayInfo, DriveInfo,
};
use clippy_core::subtitles::{
    get_whisper_status as core_whisper_status, transcribe_clip_subtitles, SubtitleWord,
    WhisperStatus,
};
use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, State};
use updater::{UpdateState, UpdaterManager, CURRENT_VERSION};

static NEXT_EXPORT_JOB_ID: AtomicU64 = AtomicU64::new(1);
static MEDIA_PREP_SEMAPHORE: std::sync::OnceLock<Arc<tokio::sync::Semaphore>> =
    std::sync::OnceLock::new();

fn media_prep_semaphore() -> Arc<tokio::sync::Semaphore> {
    MEDIA_PREP_SEMAPHORE
        .get_or_init(|| Arc::new(tokio::sync::Semaphore::new(2)))
        .clone()
}

fn cache_key_for_path(path: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(path.as_bytes());
    let digest = h.finalize();
    format!(
        "m_{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        digest[0], digest[1], digest[2], digest[3], digest[4], digest[5], digest[6], digest[7]
    )
}

#[derive(Default)]
struct ActiveExports {
    jobs: Mutex<HashMap<String, Arc<AtomicBool>>>,
}

#[derive(Clone, serde::Serialize)]
struct ExportProgressPayload {
    job_id: String,
    percent: f32,
}

#[derive(serde::Serialize)]
struct StorageOverview {
    drives: Vec<DriveInfo>,
    clips_dir: String,
    clippy_used_bytes: u64,
    clip_count: usize,
}

#[tauri::command]
fn get_config() -> Result<AppConfig, String> {
    AppConfig::load_or_default().map_err(|e| e.to_string())
}

#[cfg(windows)]
fn sync_windows_startup(enabled: bool) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    if enabled {
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                let bg = dir.join("clippy-background.exe");
                if bg.exists() {
                    let val = format!("\"{}\"", bg.to_string_lossy());
                    let _ = Command::new("reg")
                        .args([
                            "add",
                            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
                            "/v",
                            "Clippy",
                            "/t",
                            "REG_SZ",
                            "/d",
                            &val,
                            "/f",
                        ])
                        .creation_flags(CREATE_NO_WINDOW)
                        .status();
                }
            }
        }
    } else {
        let _ = Command::new("reg")
            .args([
                "delete",
                r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
                "/v",
                "Clippy",
                "/f",
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .status();
    }
}

#[cfg(not(windows))]
fn sync_windows_startup(_enabled: bool) {}

#[tauri::command]
async fn save_config(mut config: AppConfig) -> Result<AppConfig, String> {
    config.capture.capture_mode_migrated = true;
    let prev_dir = AppConfig::load_or_default()
        .ok()
        .map(|c| c.storage.clips_dir);
    let _ = std::fs::create_dir_all(AppConfig::app_data_dir());
    let _ = std::fs::create_dir_all(AppConfig::cache_dir());
    // Only fail the whole save on clips_dir creation if the user actually changed the folder.
    if prev_dir.as_ref() != Some(&config.storage.clips_dir) {
        std::fs::create_dir_all(&config.storage.clips_dir)
            .map_err(|e| format!("Could not access clip folder: {e}"))?;
    } else {
        let _ = std::fs::create_dir_all(&config.storage.clips_dir);
    }
    config.save().map_err(|e| e.to_string())?;
    sync_windows_startup(config.launch_on_startup);
    // Notify running daemon to hot-reload settings & keybinds
    let _ = send_daemon_command(DaemonCommand::ReloadConfig).await;
    Ok(config)
}

#[tauri::command]
fn estimate_resources(config: AppConfig) -> ResourceEstimate {
    config.estimate_resources()
}

#[tauri::command]
fn get_storage_overview(clips_dir: Option<String>) -> Result<StorageOverview, String> {
    let cfg = AppConfig::load_or_default().map_err(|e| e.to_string())?;
    let target_dir = clips_dir
        .map(PathBuf::from)
        .unwrap_or_else(|| cfg.storage.clips_dir.clone());
    let drives = list_drives().map_err(|e| e.to_string())?;
    let clippy_used_bytes = dir_size_bytes(&target_dir);
    let clip_count = ClippyDb::open(&AppConfig::db_path())
        .and_then(|db| db.list_clips())
        .map(|c| c.len())
        .unwrap_or(0);

    Ok(StorageOverview {
        drives,
        clips_dir: target_dir.to_string_lossy().to_string(),
        clippy_used_bytes,
        clip_count,
    })
}

#[tauri::command]
fn get_displays() -> Result<Vec<DisplayInfo>, String> {
    list_displays().map_err(|e| e.to_string())
}

#[tauri::command]
fn list_capture_windows() -> Vec<CaptureWindowInfo> {
    core_list_capture_windows()
}

#[tauri::command]
async fn set_capture_override(target: CaptureTargetOverride) -> Result<(), String> {
    send_daemon_command(DaemonCommand::SetCaptureOverride { target }).await
}

#[tauri::command]
async fn import_clips(
    paths: Vec<String>,
    game_name: Option<String>,
) -> Result<Vec<ClipRecord>, String> {
    tokio::task::spawn_blocking(move || {
        let cfg = AppConfig::load_or_default().map_err(|e| e.to_string())?;
        let mut imported = Vec::new();
        let mut last_err: Option<String> = None;
        for p in paths {
            match core_import_external_clip(&PathBuf::from(p), game_name.as_deref(), &cfg) {
                Ok(rec) => imported.push(rec),
                Err(e) => last_err = Some(e.to_string()),
            }
        }
        if imported.is_empty() {
            if let Some(err) = last_err {
                return Err(err);
            }
        }
        Ok(imported)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn extract_bookmark_clip(
    clip_id: String,
    bookmark_secs: f64,
    half_window_secs: Option<f64>,
) -> Result<ClipRecord, String> {
    tokio::task::spawn_blocking(move || {
        let cfg = AppConfig::load_or_default().map_err(|e| e.to_string())?;
        let db = ClippyDb::open(&AppConfig::db_path()).map_err(|e| e.to_string())?;
        let clip = db
            .get_clip(&clip_id)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "Clip not found".to_string())?;
        core_extract_bookmark_clip(&clip, bookmark_secs, half_window_secs.unwrap_or(15.0), &cfg)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn get_hardware_capabilities() -> HardwareCapabilities {
    probe_hardware_capabilities()
}

#[tauri::command]
fn get_audio_devices() -> Result<Vec<AudioDevice>, String> {
    list_audio_devices().map_err(|e| e.to_string())
}

#[tauri::command]
fn get_running_apps() -> Result<Vec<RunningApp>, String> {
    list_running_apps().map_err(|e| e.to_string())
}

const KNOWN_STEAM_COVER_IDS: &[(&str, &str)] = &[
    ("grandtheftautov", "271590"),
    ("grandtheftautovlegacy", "271590"),
    ("grandtheftautovenhanced", "3240220"),
    ("reddeadredemption2", "1174180"),
    ("rocketleague", "252950"),
    ("rainbowsixsiege", "359550"),
    ("tomclancysrainbowsixsiege", "359550"),
    ("callofduty", "1938090"),
    ("apexlegends", "1172470"),
    ("overwatch2", "2357570"),
    ("cyberpunk2077", "1091500"),
    ("eldenring", "1245620"),
    ("rust", "252490"),
    ("helldivers2", "553850"),
    ("destiny2", "1085660"),
    ("warframe", "230410"),
    ("readyornot", "1144200"),
    ("marvelrivals", "2767030"),
    ("baldursgate3", "1086940"),
    ("palworld", "1623730"),
    ("counterstrike2", "730"),
    ("dota2", "570"),
    ("deadlock", "1422450"),
    ("pubgbattlegrounds", "578080"),
    ("thefinals", "2073850"),
    ("dayz", "221100"),
    ("arcraiders", "1808500"),
];

fn normalize_cover_slug(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

static FAILED_COVER_SLUGS: std::sync::OnceLock<std::sync::Mutex<std::collections::HashSet<String>>> =
    std::sync::OnceLock::new();

async fn hydrate_missing_game_covers(games: &mut [InstalledGame]) {
    let cache_dir = AppConfig::cache_dir().join("game-covers");
    let _ = std::fs::create_dir_all(&cache_dir);
    let failed_cache = FAILED_COVER_SLUGS
        .get_or_init(|| std::sync::Mutex::new(std::collections::HashSet::new()));

    let mut to_fetch: Vec<(usize, String, PathBuf, String)> = Vec::new();
    for (idx, g) in games.iter_mut().enumerate() {
        if g.cover_path.is_some() {
            continue;
        }
        let slug = normalize_cover_slug(&g.name);
        if slug.is_empty() {
            continue;
        }
        let cached = cache_dir.join(format!("{slug}.jpg"));
        if cached.exists() {
            g.cover_path = Some(cached.to_string_lossy().to_string());
            continue;
        }
        if failed_cache
            .lock()
            .map(|set| set.contains(&slug))
            .unwrap_or(false)
        {
            continue;
        }
        if let Some((_, appid)) = KNOWN_STEAM_COVER_IDS.iter().find(|(k, _)| *k == slug) {
            let url = format!(
                "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/{appid}/header.jpg"
            );
            to_fetch.push((idx, slug, cached, url));
        }
    }

    if to_fetch.is_empty() {
        return;
    }

    let Ok(client) = reqwest::Client::builder()
        .user_agent("Clippy")
        .timeout(std::time::Duration::from_secs(2))
        .build()
    else {
        return;
    };

    let futs = to_fetch.into_iter().map(|(idx, slug, dest, url)| {
        let client = client.clone();
        async move {
            let Some(resp) = client.get(&url).send().await.ok() else {
                return (idx, slug, None);
            };
            if !resp.status().is_success() {
                return (idx, slug, None);
            }
            let is_image = resp
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .map(|ct| ct.starts_with("image/"))
                .unwrap_or(false);
            if !is_image {
                return (idx, slug, None);
            }
            let Some(bytes) = resp.bytes().await.ok() else {
                return (idx, slug, None);
            };
            if bytes.is_empty() || bytes.len() > 4 * 1024 * 1024 {
                return (idx, slug, None);
            }
            if std::fs::write(&dest, &bytes).is_err() {
                return (idx, slug, None);
            }
            (idx, slug, Some(dest.to_string_lossy().to_string()))
        }
    });

    for (idx, slug, path) in futures_util::future::join_all(futs).await {
        if let Some(p) = path {
            games[idx].cover_path = Some(p);
        } else if let Ok(mut set) = failed_cache.lock() {
            set.insert(slug);
        }
    }
}

#[tauri::command]
async fn discover_installed_games() -> Result<Vec<InstalledGame>, String> {
    let mut games = tokio::task::spawn_blocking(core_discover_installed_games)
        .await
        .map_err(|e| e.to_string())?;
    hydrate_missing_game_covers(&mut games).await;
    Ok(games)
}

#[tauri::command]
fn get_game_icons() -> Result<std::collections::HashMap<String, String>, String> {
    let db = ClippyDb::open(&AppConfig::db_path()).map_err(|e| e.to_string())?;
    let mut pairs: Vec<(String, String)> = Vec::new();
    if let Ok(clips) = db.list_clips() {
        for c in clips {
            pairs.push((c.game_name, c.process_name));
        }
    }
    if let Ok(shots) = db.list_screenshots() {
        for s in shots {
            pairs.push((s.game_name, s.process_name));
        }
    }
    Ok(resolve_game_icons(&pairs))
}

#[tauri::command]
fn list_clips() -> Result<Vec<ClipRecord>, String> {
    let db = ClippyDb::open(&AppConfig::db_path()).map_err(|e| e.to_string())?;
    db.list_clips().map_err(|e| e.to_string())
}

#[tauri::command]
async fn save_clip_edits(clip_id: String, edits: ClipEdits) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        let db = ClippyDb::open(&AppConfig::db_path()).map_err(|e| e.to_string())?;
        let existing = db.get_clip(&clip_id).map_err(|e| e.to_string())?;
        db.save_clip_edits(&clip_id, &edits)
            .map_err(|e| e.to_string())?;

        // Regenerate thumbnail at the new trim start so the library card reflects trimmed clips
        if let Some(clip) = existing {
            let safe_id = !clip.id.is_empty()
                && clip
                    .id
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
            let prev_start = if clip.edits.trim_start.is_finite() {
                clip.edits.trim_start.max(0.0)
            } else {
                0.0
            };
            let next_start = if edits.trim_start.is_finite() {
                edits.trim_start.max(0.0)
            } else {
                0.0
            };
            let thumb_missing = clip
                .thumbnail_path
                .as_deref()
                .map(|p| !PathBuf::from(p).exists())
                .unwrap_or(true);
            if safe_id && ((next_start - prev_start).abs() > 0.05 || thumb_missing) {
                let thumb_ts = if next_start > 0.05 {
                    next_start.min((clip.duration_secs - 0.1).max(0.0))
                } else {
                    0.5_f64.min((clip.duration_secs - 0.1).max(0.0))
                };
                let thumbs_dir = AppConfig::cache_dir().join("thumbs");
                let out_jpg = if next_start > 0.05 {
                    let ms = (next_start * 1000.0).round() as u64;
                    thumbs_dir.join(format!("{}_t{ms}.jpg", clip.id))
                } else {
                    thumbs_dir.join(format!("{}.jpg", clip.id))
                };
                if let Ok(new_thumb) =
                    generate_thumbnail_at(&PathBuf::from(&clip.file_path), &out_jpg, thumb_ts)
                {
                    let new_str = new_thumb.to_string_lossy().to_string();
                    if let Some(old_thumb) = clip.thumbnail_path.as_deref() {
                        if old_thumb != new_str {
                            if let (Ok(canon_dir), Ok(canon_old)) =
                                (std::fs::canonicalize(&thumbs_dir), std::fs::canonicalize(old_thumb))
                            {
                                let is_img = canon_old
                                    .extension()
                                    .and_then(|e| e.to_str())
                                    .map(|e| {
                                        e.eq_ignore_ascii_case("jpg")
                                            || e.eq_ignore_ascii_case("jpeg")
                                            || e.eq_ignore_ascii_case("png")
                                    })
                                    .unwrap_or(false);
                                if is_img && canon_old.starts_with(&canon_dir) {
                                    let _ = std::fs::remove_file(&canon_old);
                                }
                            }
                        }
                    }
                    let _ = db.update_clip_thumbnail(&clip.id, &new_str);
                }
            }

            // Pre-warm cached trimmed/edited export in the background so clicking Copy is instant
            let has_edits = next_start > 0.05
                || edits
                    .trim_end
                    .map(|te| clip.duration_secs - te > 0.05)
                    .unwrap_or(false)
                || !edits.cut_ranges.is_empty()
                || !edits.privacy_boxes.is_empty()
                || edits.track_mutes.values().any(|&m| m)
                || edits.track_volumes.values().any(|&v| (v - 1.0).abs() > 0.01)
                || edits
                    .aspect_ratio
                    .as_deref()
                    .map(|a| !a.is_empty() && a != "original")
                    .unwrap_or(false)
                || edits
                    .speed
                    .map(|s| (s - 1.0).abs() > 0.01)
                    .unwrap_or(false)
                || edits.fade_in_secs.unwrap_or(0.0) > 0.05
                || edits.fade_out_secs.unwrap_or(0.0) > 0.05
                || edits
                    .subtitles
                    .as_ref()
                    .map(|s| s.style.enabled && !s.words.is_empty())
                    .unwrap_or(false);
            if has_edits {
                let watermark = AppConfig::load_or_default()
                    .map(|c| c.export_watermark)
                    .unwrap_or(true);
                let clip_for_bg = clip;
                let edits_for_bg = edits;
                std::thread::spawn(move || {
                    prewarm_clipboard_export(&clip_for_bg, &edits_for_bg, watermark);
                });
            }
        }
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn rename_clip(clip_id: String, title: String) -> Result<(), String> {
    let db = ClippyDb::open(&AppConfig::db_path()).map_err(|e| e.to_string())?;
    db.update_clip_title(&clip_id, &title)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn toggle_favorite(clip_id: String, favorite: bool) -> Result<(), String> {
    let db = ClippyDb::open(&AppConfig::db_path()).map_err(|e| e.to_string())?;
    db.set_favorite(&clip_id, favorite)
        .map_err(|e| e.to_string())
}

#[derive(serde::Serialize)]
struct CleanupResult {
    deleted_count: usize,
    freed_bytes: u64,
}

#[tauri::command]
fn delete_clip(clip_id: String) -> Result<bool, String> {
    let db = ClippyDb::open(&AppConfig::db_path()).map_err(|e| e.to_string())?;
    db.delete_clip(&clip_id, true).map_err(|e| e.to_string())
}

#[tauri::command]
fn get_audio_levels(device_ids: Vec<String>) -> std::collections::HashMap<String, f32> {
    get_audio_device_levels(&device_ids)
}

#[tauri::command]
fn update_clip_tags(clip_id: String, tags: Vec<String>) -> Result<(), String> {
    let db = ClippyDb::open(&AppConfig::db_path()).map_err(|e| e.to_string())?;
    db.update_clip_tags(&clip_id, &tags)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn update_clip_bookmarks(clip_id: String, bookmarks: Vec<f64>) -> Result<(), String> {
    let db = ClippyDb::open(&AppConfig::db_path()).map_err(|e| e.to_string())?;
    db.update_clip_bookmarks(&clip_id, &bookmarks)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_clips_bulk(clip_ids: Vec<String>) -> Result<CleanupResult, String> {
    let db = ClippyDb::open(&AppConfig::db_path()).map_err(|e| e.to_string())?;
    let (deleted_count, freed_bytes) = db
        .delete_clips_bulk(&clip_ids)
        .map_err(|e| e.to_string())?;
    Ok(CleanupResult {
        deleted_count,
        freed_bytes,
    })
}

#[tauri::command]
fn set_favorites_bulk(clip_ids: Vec<String>, favorite: bool) -> Result<(), String> {
    let db = ClippyDb::open(&AppConfig::db_path()).map_err(|e| e.to_string())?;
    db.set_favorites_bulk(&clip_ids, favorite)
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn prepare_clip_track_waveforms(
    clip_id: String,
    bars: Option<usize>,
) -> Result<std::collections::HashMap<String, Vec<f32>>, String> {
    tokio::task::spawn_blocking(move || {
        let db = ClippyDb::open(&AppConfig::db_path()).map_err(|e| e.to_string())?;
        let clip = db
            .get_clip(&clip_id)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "clip not found".to_string())?;
        generate_track_waveforms(&clip, bars.unwrap_or(140)).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn cleanup_clips(
    game_name: Option<String>,
    older_than_days: Option<u32>,
    keep_favorites: bool,
) -> Result<CleanupResult, String> {
    let db = ClippyDb::open(&AppConfig::db_path()).map_err(|e| e.to_string())?;
    let (deleted_count, freed_bytes) = db
        .cleanup_clips(game_name.as_deref(), older_than_days, keep_favorites)
        .map_err(|e| e.to_string())?;
    Ok(CleanupResult {
        deleted_count,
        freed_bytes,
    })
}

#[tauri::command]
async fn prepare_clip_filmstrip(clip_id: String) -> Result<String, String> {
    tokio::task::spawn_blocking(move || {
        let db = ClippyDb::open(&AppConfig::db_path()).map_err(|e| e.to_string())?;
        let clip = db
            .get_clip(&clip_id)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "clip not found".to_string())?;
        let path = generate_filmstrip(&clip.id, &PathBuf::from(&clip.file_path), clip.duration_secs)
            .map_err(|e| e.to_string())?;
        Ok(path.to_string_lossy().to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn prepare_clip_waveform(clip_id: String, bars: Option<usize>) -> Result<Vec<f32>, String> {
    tokio::task::spawn_blocking(move || {
        let db = ClippyDb::open(&AppConfig::db_path()).map_err(|e| e.to_string())?;
        let clip = db
            .get_clip(&clip_id)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "clip not found".to_string())?;
        generate_waveform_peaks(&clip.id, &PathBuf::from(&clip.file_path), bars.unwrap_or(160))
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn prepare_clip_audio_tracks(clip_id: String) -> Result<Vec<ExtractedTrackFile>, String> {
    tokio::task::spawn_blocking(move || {
        let db = ClippyDb::open(&AppConfig::db_path()).map_err(|e| e.to_string())?;
        let clip = db
            .get_clip(&clip_id)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "clip not found".to_string())?;
        extract_isolated_audio_tracks(&clip).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn get_whisper_status() -> WhisperStatus {
    core_whisper_status()
}

#[tauri::command]
async fn generate_clip_subtitles(
    clip_id: String,
    stream_index: usize,
    model: Option<String>,
) -> Result<Vec<SubtitleWord>, String> {
    tokio::task::spawn_blocking(move || {
        let db = ClippyDb::open(&AppConfig::db_path()).map_err(|e| e.to_string())?;
        let clip = db
            .get_clip(&clip_id)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "clip not found".to_string())?;
        let tier = model.as_deref().unwrap_or("base");
        transcribe_clip_subtitles(&clip.id, &PathBuf::from(&clip.file_path), stream_index, tier)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn export_clip(
    app: AppHandle,
    active_exports: State<'_, Arc<ActiveExports>>,
    clip_id: String,
    edits: ClipEdits,
    options: ExportOptions,
    job_id: Option<String>,
) -> Result<ExportResult, String> {
    let cancel_flag = Arc::new(AtomicBool::new(false));
    let job_key = job_id.unwrap_or_else(|| {
        format!(
            "job-{}",
            NEXT_EXPORT_JOB_ID.fetch_add(1, Ordering::Relaxed)
        )
    });
    {
        let mut guard = active_exports.jobs.lock().unwrap_or_else(|e| e.into_inner());
        guard.insert(job_key.clone(), cancel_flag.clone());
    }
    let exports_cleanup = active_exports.inner().clone();
    let job_key_clean = job_key.clone();
    let app_clone = app.clone();

    let res = tokio::task::spawn_blocking(move || {
        let db = ClippyDb::open(&AppConfig::db_path()).map_err(|e| e.to_string())?;
        let clip = db
            .get_clip(&clip_id)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "clip not found".to_string())?;
        let _ = db.save_clip_edits(&clip_id, &edits);
        let mut last_emitted = -1.0f32;
        export_edited_clip_with_progress(&clip, &edits, &options, Some(&cancel_flag), |pct| {
            let clamped = (pct * 100.0).clamp(0.0, 100.0);
            if (clamped - last_emitted).abs() >= 1.5 || clamped >= 100.0 {
                last_emitted = clamped;
                let _ = app_clone.emit(
                    "export-progress",
                    ExportProgressPayload {
                        job_id: job_key.clone(),
                        percent: clamped,
                    },
                );
            }
        })
        .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?;

    if let Ok(mut guard) = exports_cleanup.jobs.lock() {
        guard.remove(&job_key_clean);
    }
    res
}

#[tauri::command]
fn cancel_export(active_exports: State<'_, Arc<ActiveExports>>, job_id: String) -> bool {
    if let Ok(guard) = active_exports.jobs.lock() {
        if let Some(flag) = guard.get(&job_id) {
            flag.store(true, Ordering::Relaxed);
            return true;
        }
    }
    false
}

#[tauri::command]
fn list_projects() -> Result<Vec<clippy_core::ProjectRecord>, String> {
    let db = ClippyDb::open(&AppConfig::db_path()).map_err(|e| e.to_string())?;
    db.list_projects().map_err(|e| e.to_string())
}

#[tauri::command]
fn save_project(project: clippy_core::ProjectRecord) -> Result<(), String> {
    let db = ClippyDb::open(&AppConfig::db_path()).map_err(|e| e.to_string())?;
    db.save_project(&project).map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_project(project_id: String) -> Result<bool, String> {
    let db = ClippyDb::open(&AppConfig::db_path()).map_err(|e| e.to_string())?;
    db.delete_project(&project_id).map_err(|e| e.to_string())
}

#[tauri::command]
async fn probe_local_media(file_path: String) -> Result<clippy_core::LocalMediaProbe, String> {
    tokio::task::spawn_blocking(move || {
        clippy_core::project::probe_local_media(std::path::Path::new(&file_path))
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn prepare_media_filmstrip(
    file_path: String,
    duration_secs: f64,
) -> Result<String, String> {
    let _permit = media_prep_semaphore()
        .acquire_owned()
        .await
        .map_err(|e| e.to_string())?;
    tokio::task::spawn_blocking(move || {
        let key = cache_key_for_path(&file_path);
        let p = generate_filmstrip(&key, &PathBuf::from(&file_path), duration_secs.max(0.5))
            .map_err(|e| e.to_string())?;
        Ok(p.to_string_lossy().to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn prepare_media_waveform(
    file_path: String,
    bars: Option<usize>,
) -> Result<Vec<f32>, String> {
    let _permit = media_prep_semaphore()
        .acquire_owned()
        .await
        .map_err(|e| e.to_string())?;
    tokio::task::spawn_blocking(move || {
        let key = cache_key_for_path(&file_path);
        generate_waveform_peaks(&key, &PathBuf::from(&file_path), bars.unwrap_or(140))
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn render_project(
    app: AppHandle,
    active_exports: State<'_, Arc<ActiveExports>>,
    project: clippy_core::ProjectRecord,
    options: clippy_core::ProjectExportOptions,
    job_id: Option<String>,
) -> Result<ExportResult, String> {
    use tauri::Emitter;
    let job_key = job_id.unwrap_or_else(|| {
        format!(
            "proj-{}",
            NEXT_EXPORT_JOB_ID.fetch_add(1, Ordering::Relaxed)
        )
    });
    let cancel_flag = Arc::new(AtomicBool::new(false));
    if let Ok(mut guard) = active_exports.jobs.lock() {
        guard.insert(job_key.clone(), cancel_flag.clone());
    }
    let exports_cleanup = active_exports.inner().clone();
    let job_key_clean = job_key.clone();

    let res = tokio::task::spawn_blocking(move || {
        let cfg = AppConfig::load_or_default().map_err(|e| e.to_string())?;
        let db = ClippyDb::open(&AppConfig::db_path()).map_err(|e| e.to_string())?;
        // Only fetch the ClipRecords actually referenced by this project
        let mut clips_map: std::collections::HashMap<String, ClipRecord> =
            std::collections::HashMap::new();
        for c in &project.document.clips {
            if let Some(ref cid) = c.source_clip_id {
                if !clips_map.contains_key(cid) {
                    if let Ok(Some(rec)) = db.get_clip(cid) {
                        clips_map.insert(cid.clone(), rec);
                    }
                }
            }
        }
        let out_dir = cfg.storage.clips_dir.join("Exports");
        let app_clone = app.clone();
        let mut last_emitted = -1.0f32;
        clippy_core::project::render_project_with_progress(
            &project,
            &clips_map,
            &options,
            &out_dir,
            Some(&cancel_flag),
            |frac| {
                // run_ffmpeg_monitored reports 0.0..=1.0; convert to 0..=100%
                let pct = (frac * 100.0).clamp(0.0, 100.0);
                if (pct - last_emitted).abs() >= 0.8 || pct >= 99.9 {
                    last_emitted = pct;
                    let _ = app_clone.emit(
                        "export-progress",
                        ExportProgressPayload {
                            job_id: job_key.clone(),
                            percent: pct,
                        },
                    );
                }
            },
        )
        .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?;

    if let Ok(mut guard) = exports_cleanup.jobs.lock() {
        guard.remove(&job_key_clean);
    }
    res
}

#[tauri::command]
fn export_project_edl(
    project: clippy_core::ProjectRecord,
    output_path: String,
) -> Result<String, String> {
    let mut p = PathBuf::from(&output_path);
    if !p
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("edl"))
    {
        p.set_extension("edl");
    }
    clippy_core::project::export_project_edl(&project, &p).map_err(|e| e.to_string())?;
    Ok(p.to_string_lossy().to_string())
}

#[tauri::command]
fn list_screenshots() -> Result<Vec<ScreenshotRecord>, String> {
    let db = ClippyDb::open(&AppConfig::db_path()).map_err(|e| e.to_string())?;
    db.list_screenshots().map_err(|e| e.to_string())
}

#[tauri::command]
fn rename_screenshot(id: String, title: String) -> Result<(), String> {
    let db = ClippyDb::open(&AppConfig::db_path()).map_err(|e| e.to_string())?;
    db.update_screenshot_title(&id, &title)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn toggle_screenshot_favorite(id: String, favorite: bool) -> Result<(), String> {
    let db = ClippyDb::open(&AppConfig::db_path()).map_err(|e| e.to_string())?;
    db.set_screenshot_favorite(&id, favorite)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_screenshot(id: String) -> Result<bool, String> {
    let db = ClippyDb::open(&AppConfig::db_path()).map_err(|e| e.to_string())?;
    db.delete_screenshot(&id, true).map_err(|e| e.to_string())
}

#[tauri::command]
async fn stitch_selected_clips(clip_ids: Vec<String>, title: String) -> Result<ClipRecord, String> {
    tokio::task::spawn_blocking(move || {
        let cfg = AppConfig::load_or_default().map_err(|e| e.to_string())?;
        let db = ClippyDb::open(&AppConfig::db_path()).map_err(|e| e.to_string())?;
        let mut selected = Vec::new();
        for id in clip_ids {
            if let Some(c) = db.get_clip(&id).map_err(|e| e.to_string())? {
                selected.push(c);
            }
        }
        stitch_clips(&selected, &title, &cfg).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn copy_clip_to_clipboard(file_path: String) -> Result<(), String> {
    copy_file_to_clipboard(&PathBuf::from(file_path)).map_err(|e| e.to_string())
}

#[tauri::command]
async fn prepare_custom_save_sound(source_path: String) -> Result<String, String> {
    tokio::task::spawn_blocking(move || {
        core_prepare_custom_save_sound(&PathBuf::from(source_path)).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn preview_save_sound(volume: f32, custom_path: Option<String>) {
    play_save_sound(volume, custom_path.as_deref());
}

#[tauri::command]
async fn export_clip_gif(
    clip_id: String,
    edits: ClipEdits,
    options: GifExportOptions,
) -> Result<ExportResult, String> {
    tokio::task::spawn_blocking(move || {
        let db = ClippyDb::open(&AppConfig::db_path()).map_err(|e| e.to_string())?;
        let clip = db
            .get_clip(&clip_id)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "Clip not found".to_string())?;
        core_export_clip_gif(&clip, &edits, &options).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn export_clip_audio(
    clip_id: String,
    edits: ClipEdits,
    options: AudioExportOptions,
) -> Result<ExportResult, String> {
    tokio::task::spawn_blocking(move || {
        let db = ClippyDb::open(&AppConfig::db_path()).map_err(|e| e.to_string())?;
        let clip = db
            .get_clip(&clip_id)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "Clip not found".to_string())?;
        core_export_clip_audio(&clip, &edits, &options).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn grab_clip_frame(
    clip_id: String,
    edits: ClipEdits,
    options: GrabFrameOptions,
) -> Result<ScreenshotRecord, String> {
    tokio::task::spawn_blocking(move || {
        let db = ClippyDb::open(&AppConfig::db_path()).map_err(|e| e.to_string())?;
        let clip = db
            .get_clip(&clip_id)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "Clip not found".to_string())?;
        core_grab_clip_frame(&clip, &edits, &options).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn get_daemon_status() -> DaemonStatus {
    let url = format!("http://{DAEMON_IPC_ADDR}/status");
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_millis(600))
        .build()
        .ok();
    if let Some(client) = client {
        if let Ok(resp) = client.get(&url).send().await {
            if let Ok(status) = resp.json::<DaemonStatus>().await {
                return status;
            }
        }
    }
    DaemonStatus::default()
}

#[tauri::command]
async fn send_daemon_command(command: DaemonCommand) -> Result<(), String> {
    let url = format!("http://{DAEMON_IPC_ADDR}/command");
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(2))
        .build()
        .map_err(|e| e.to_string())?;
    let mut req = client.post(&url).json(&command);
    if let Some(token) = AppConfig::read_ipc_token() {
        req = req.header(IPC_TOKEN_HEADER, token);
    }
    let resp = req
        .send()
        .await
        .map_err(|e| format!("daemon not reachable: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("daemon returned HTTP {}", resp.status()));
    }
    Ok(())
}

#[tauri::command]
fn start_daemon() -> Result<bool, String> {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let candidate = dir.join("clippy-background.exe");
            if candidate.exists() {
                Command::new(candidate)
                    .spawn()
                    .map_err(|e| format!("failed spawning background recorder: {e}"))?;
                return Ok(true);
            }
        }
    }
    for rel in [
        r"..\..\..\target\release\clippy-background.exe",
        r"..\..\..\target\debug\clippy-background.exe",
    ] {
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                let p = dir.join(rel);
                if p.exists() {
                    Command::new(p)
                        .spawn()
                        .map_err(|e| format!("failed spawning background recorder: {e}"))?;
                    return Ok(true);
                }
            }
        }
    }
    Ok(false)
}

#[tauri::command]
fn get_stream_deck_status() -> stream_deck::StreamDeckStatus {
    stream_deck::get_status()
}

#[tauri::command]
fn install_stream_deck_plugin() -> Result<stream_deck::StreamDeckStatus, String> {
    stream_deck::install_plugin()
}

#[tauri::command]
fn uninstall_stream_deck_plugin() -> Result<stream_deck::StreamDeckStatus, String> {
    stream_deck::uninstall_plugin()
}

#[tauri::command]
async fn restart_stream_deck() -> Result<bool, String> {
    tokio::task::spawn_blocking(stream_deck::restart_stream_deck_app)
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
fn get_app_version() -> String {
    CURRENT_VERSION.to_string()
}

#[tauri::command]
fn open_logs_folder() -> Result<String, String> {
    let dir = clippy_core::logging::logs_dir();
    let _ = std::fs::create_dir_all(&dir);
    #[cfg(windows)]
    {
        let _ = Command::new("explorer.exe").arg(&dir).spawn();
    }
    Ok(dir.to_string_lossy().to_string())
}

#[tauri::command]
async fn get_debug_info() -> Result<String, String> {
    let status = get_daemon_status().await;
    tokio::task::spawn_blocking(move || {
        let cfg = AppConfig::load_or_default().unwrap_or_default();
        let sys = clippy_core::hardware::probe_system_debug_info();
        let hw = probe_hardware_capabilities();

        let daemon_ver = match (status.running, status.daemon_version.as_deref()) {
            (true, Some(v)) => format!("v{v} (running)"),
            (true, None) => "running (legacy/unknown version)".to_string(),
            (false, _) => "not running".to_string(),
        };
        let capture_mode = match cfg.capture.capture_mode {
            clippy_core::config::CaptureMode::ActiveGame => "Game Window",
            clippy_core::config::CaptureMode::PrimaryMonitor => "Full Screen",
        };
        let codec_label = match cfg.capture.codec {
            clippy_core::config::Codec::H264 => "H.264",
            clippy_core::config::Codec::Hevc => "HEVC",
            clippy_core::config::Codec::Av1 => "AV1",
        };
        let gpu_lines = if sys.gpus.is_empty() {
            "None detected".to_string()
        } else {
            sys.gpus
                .iter()
                .map(|g| {
                    let disp = if g.displays == 1 {
                        "1 display".to_string()
                    } else {
                        format!("{} displays", g.displays)
                    };
                    format!("{} ({:.1} GB VRAM, {})", g.name, g.vram_gb, disp)
                })
                .collect::<Vec<_>>()
                .join(" | ")
        };
        let mut codecs = Vec::new();
        if let Some(n) = hw.h264_name.as_deref() {
            codecs.push(format!("H.264 ({n})"));
        }
        if let Some(n) = hw.hevc_name.as_deref() {
            codecs.push(format!("HEVC ({n})"));
        }
        if let Some(n) = hw.av1_name.as_deref() {
            codecs.push(format!("AV1 ({n})"));
        }
        let encoders_str = if codecs.is_empty() {
            "None detected".to_string()
        } else {
            codecs.join(", ")
        };
        let active_encoder = if status.encoder_name.trim().is_empty() {
            "Idle".to_string()
        } else {
            status.encoder_name.clone()
        };

        let mut lines = vec![
            "```".to_string(),
            format!("Clippy UI:      v{CURRENT_VERSION}"),
            format!("Clippy Daemon:  {daemon_ver}"),
            format!("OS:             {}", sys.os),
            format!("CPU:            {} ({} threads)", sys.cpu, sys.cpu_threads),
            format!("RAM:            {} GB", sys.ram_gb),
            format!("GPUs:           {gpu_lines}"),
            format!("HW Encoders:    {encoders_str}"),
            format!(
                "Capture:        {} | {} @ {}fps | {} kbps | {}",
                capture_mode,
                cfg.capture.resolution.label(),
                cfg.capture.fps,
                cfg.capture.bitrate_kbps,
                codec_label
            ),
            format!(
                "Options:        Replay {}s | OnlyGames={} | FullSession={} | HDRToneMap={} | GameEvents={}",
                cfg.capture.replay_duration_secs,
                if cfg.capture.only_capture_games { "on" } else { "off" },
                if cfg.capture.full_session_recording { "on" } else { "off" },
                if cfg.capture.hdr_tone_mapping { "on" } else { "off" },
                if cfg.game_events.enabled { "on" } else { "off" },
            ),
            format!(
                "Live Status:    capturing={} | encoder={} | hdr={} | dropped={} | avg={:.1}ms",
                status.capturing,
                active_encoder,
                status.hdr_active || hw.hdr_display_active,
                status.dropped_frames,
                status.encoder_avg_ms,
            ),
        ];
        if let Some(err) = status.last_error.as_deref().filter(|s| !s.is_empty()) {
            lines.push(format!("Last Error:     {err}"));
        }
        if let Some(warn_msg) = status.capture_warning.as_deref().filter(|s| !s.is_empty()) {
            lines.push(format!("Warning:        {warn_msg}"));
        }
        lines.push("```".to_string());
        lines.join("\n")
    })
    .await
    .map_err(|e| e.to_string())
}

#[derive(Default)]
struct KeybindCaptureState {
    active_cancel: parking_lot::Mutex<Option<Arc<std::sync::atomic::AtomicBool>>>,
}

#[tauri::command]
async fn capture_next_keybind(
    state: State<'_, Arc<KeybindCaptureState>>,
    allow_clear: Option<bool>,
) -> Result<Option<String>, String> {
    let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
    {
        let mut guard = state.active_cancel.lock();
        if let Some(prev) = guard.replace(cancel.clone()) {
            prev.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }
    let state_done = state.inner().clone();
    let cancel_worker = cancel.clone();
    let allow_clear = allow_clear.unwrap_or(true);
    let res = tokio::task::spawn_blocking(move || {
        clippy_core::hotkeys::capture_next_keybind(&cancel_worker, allow_clear)
    })
    .await
    .map_err(|e| e.to_string())?;
    {
        let mut guard = state_done.active_cancel.lock();
        if guard.as_ref().is_some_and(|cur| Arc::ptr_eq(cur, &cancel)) {
            *guard = None;
        }
    }
    res
}

#[tauri::command]
fn cancel_keybind_capture(state: State<'_, Arc<KeybindCaptureState>>) {
    if let Some(prev) = state.active_cancel.lock().take() {
        prev.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

#[tauri::command]
fn get_update_state(updater: State<'_, Arc<UpdaterManager>>) -> UpdateState {
    updater.current_state()
}

#[tauri::command]
fn check_for_updates(app: AppHandle, updater: State<'_, Arc<UpdaterManager>>) {
    updater.spawn_check(app, true);
}

#[tauri::command]
async fn install_update(
    app: AppHandle,
    updater: State<'_, Arc<UpdaterManager>>,
) -> Result<(), String> {
    updater.install_and_restart(&app).await
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    use tauri::{LogicalSize, Manager};

    clippy_core::logging::init_file_logging("clippy-ui");

    let updater_mgr = Arc::new(UpdaterManager::default());
    let updater_for_setup = updater_mgr.clone();
    let active_exports = Arc::new(ActiveExports::default());
    let keybind_capture = Arc::new(KeybindCaptureState::default());

    tauri::Builder::default()
        .manage(updater_mgr)
        .manage(active_exports)
        .manage(keybind_capture)
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(win) = app.get_webview_window("main") {
                let _ = win.unminimize();
                let _ = win.show();
                let _ = win.set_always_on_top(true);
                let _ = win.set_focus();
                let _ = win.set_always_on_top(false);
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(move |app| {
            // Scale initial window generously to the user's monitor (e.g. ~1680x1020 on 1440p)
            if let Some(win) = app.get_webview_window("main") {
                if let Ok(Some(mon)) = win.current_monitor() {
                    let scale = mon.scale_factor();
                    let mon_w = mon.size().width as f64 / scale;
                    let mon_h = mon.size().height as f64 / scale;
                    let target_w = (mon_w * 0.76).clamp(1240.0, 1840.0);
                    let target_h = (mon_h * 0.80).clamp(780.0, 1120.0);
                    let _ = win.set_size(LogicalSize::new(target_w, target_h));
                    let _ = win.center();
                }
                let _ = win.unminimize();
                let _ = win.show();
                let _ = win.set_always_on_top(true);
                let _ = win.set_focus();
                let _ = win.set_always_on_top(false);
            }

            // Silently keep an already-installed Stream Deck plugin in sync on startup
            std::thread::spawn(|| {
                stream_deck::auto_sync_if_installed();
            });

            // Graceful startup update check + 15-minute background poll (respects auto_check_updates)
            let handle = app.handle().clone();
            let poll_mgr = updater_for_setup.clone();
            let auto_updates = AppConfig::load_or_default()
                .map(|c| c.auto_check_updates)
                .unwrap_or(true);
            if auto_updates {
                updater_for_setup.spawn_check(handle.clone(), true);
            }
            tauri::async_runtime::spawn(async move {
                let mut interval = tokio::time::interval(std::time::Duration::from_secs(15 * 60));
                interval.tick().await; // skip immediate tick
                loop {
                    interval.tick().await;
                    let enabled = AppConfig::load_or_default()
                        .map(|c| c.auto_check_updates)
                        .unwrap_or(true);
                    if enabled {
                        poll_mgr.spawn_check(handle.clone(), true);
                    }
                }
            });

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_config,
            save_config,
            estimate_resources,
            get_storage_overview,
            get_displays,
            list_capture_windows,
            set_capture_override,
            import_clips,
            extract_bookmark_clip,
            get_hardware_capabilities,
            get_audio_devices,
            get_audio_levels,
            get_running_apps,
            discover_installed_games,
            get_game_icons,
            list_clips,
            save_clip_edits,
            rename_clip,
            toggle_favorite,
            update_clip_tags,
            update_clip_bookmarks,
            delete_clip,
            delete_clips_bulk,
            set_favorites_bulk,
            cleanup_clips,
            prepare_clip_filmstrip,
            prepare_clip_waveform,
            prepare_clip_track_waveforms,
            prepare_clip_audio_tracks,
            get_whisper_status,
            generate_clip_subtitles,
            export_clip,
            cancel_export,
            export_clip_gif,
            export_clip_audio,
            grab_clip_frame,
            list_projects,
            save_project,
            delete_project,
            probe_local_media,
            prepare_media_filmstrip,
            prepare_media_waveform,
            render_project,
            export_project_edl,
            prepare_custom_save_sound,
            preview_save_sound,
            list_screenshots,
            rename_screenshot,
            toggle_screenshot_favorite,
            delete_screenshot,
            stitch_selected_clips,
            copy_clip_to_clipboard,
            get_daemon_status,
            send_daemon_command,
            start_daemon,
            get_app_version,
            open_logs_folder,
            get_debug_info,
            capture_next_keybind,
            cancel_keybind_capture,
            get_stream_deck_status,
            install_stream_deck_plugin,
            uninstall_stream_deck_plugin,
            restart_stream_deck,
            get_update_state,
            check_for_updates,
            install_update,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Clippy UI");
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::Path;

    fn collect_ts_files(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                collect_ts_files(&path, out);
            } else if matches!(
                path.extension().and_then(|e| e.to_str()),
                Some("ts" | "tsx")
            ) {
                out.push(path);
            }
        }
    }

    #[test]
    fn tauri_capabilities_cover_all_frontend_window_apis() {
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let cap_raw = fs::read_to_string(manifest_dir.join("capabilities/default.json"))
            .expect("read capabilities/default.json");
        let cap_json: serde_json::Value =
            serde_json::from_str(&cap_raw).expect("parse capabilities/default.json");
        let perms: Vec<&str> = cap_json["permissions"]
            .as_array()
            .expect("permissions array")
            .iter()
            .filter_map(|v| v.as_str())
            .collect();

        let mut files = Vec::new();
        collect_ts_files(&manifest_dir.join("../src"), &mut files);
        let mut all_src = String::new();
        for f in files {
            if let Ok(text) = fs::read_to_string(f) {
                all_src.push_str(&text);
                all_src.push('\n');
            }
        }

        // Prevent silent Tauri v2 capability rejections (like onCloseRequested blocking X)
        let checks = [
            ("onCloseRequested(", "core:window:allow-destroy"),
            (".destroy(", "core:window:allow-destroy"),
            (".close(", "core:window:allow-close"),
            (".minimize(", "core:window:allow-minimize"),
            (".toggleMaximize(", "core:window:allow-toggle-maximize"),
            (".isMaximized(", "core:window:allow-is-maximized"),
        ];
        for (needle, required_perm) in checks {
            if all_src.contains(needle) {
                assert!(
                    perms.contains(&required_perm),
                    "Frontend calls `{needle}` but capabilities/default.json is missing `{required_perm}`"
                );
            }
        }
    }

    #[test]
    fn stream_deck_bundled_version_matches_manifest() {
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let raw = fs::read_to_string(
            manifest_dir.join("../../../plugins/stream-deck/com.grav.clippy.sdPlugin/manifest.json"),
        )
        .expect("read Stream Deck manifest.json");
        let json: serde_json::Value = serde_json::from_str(&raw).expect("parse manifest");
        let ver = json["Version"].as_str().expect("Version string");
        assert_eq!(
            ver,
            stream_deck::BUNDLED_PLUGIN_VERSION,
            "BUNDLED_PLUGIN_VERSION in stream_deck.rs must match Stream Deck manifest.json"
        );
    }
}
