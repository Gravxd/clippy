#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
mod buffer;
mod capture;
mod discord_rpc;
mod encoder;
mod game_detect;
mod gamepad;
mod hdr;
mod hotkeys;
mod notify;
mod tray;
mod voice_trigger;

use anyhow::Result;
use audio::{start_multi_track_audio, MultiTrackAudioHandle};
use buffer::{
    collect_crashed_session_dirs, mux_disk_session_to_clip, recover_crashed_sessions,
    save_snapshot_to_clip, DiskSessionMeta, FinalizedDiskSession, ReplayBuffer,
};
use capture::{
    monitor_handle_for_display, monitor_handle_for_window, start_wgc_capture, CaptureSessionHandle,
    WgcTarget,
};
use discord_rpc::DiscordRpcHandle;
use chrono::Local;
use clippy_core::config::{AppConfig, CaptureMode, Codec};
use clippy_core::db::{ClippyDb, ScreenshotRecord};
use clippy_core::ipc::{CaptureTargetOverride, DaemonCommand, DaemonStatus, DAEMON_IPC_ADDR};
use clippy_core::media::save_bgra_png;
use crossbeam_channel::unbounded;
use game_detect::{
    detect_best_game_target, find_comms_root_pid, find_root_pids_for_apps,
    list_running_game_names, list_running_process_names,
};
use gamepad::spawn_gamepad_thread;
use hotkeys::{spawn_hotkey_thread, HotkeyAction};
use notify::{
    play_clip_saved_chime, show_clip_saved_toast, show_overlay_toast, spawn_recording_indicator,
    RecordingIndicatorHandle,
};
use uuid::Uuid;
use parking_lot::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tiny_http::{Header, Method, Response, Server};
use tracing::{error, info, warn};
use tray::{create_tray, launch_ui_executable, TrayAction};
use voice_trigger::{sanitize_voice_phrase, start_voice_trigger, VoiceTriggerHandle};

struct SharedState {
    config: AppConfig,
    status: DaemonStatus,
    output_width: u32,
    output_height: u32,
    active_codec: Codec,
}

struct AutoSessionState {
    game_name: String,
    process_name: String,
    width: u32,
    height: u32,
    fps: u32,
    codec: Codec,
    part: u32,
}

fn build_disk_meta(
    game_name: &str,
    process_name: &str,
    width: u32,
    height: u32,
    fps: u32,
    codec: Codec,
    title_override: Option<String>,
) -> DiskSessionMeta {
    DiskSessionMeta {
        session_id: Uuid::new_v4().to_string(),
        game_name: game_name.to_string(),
        process_name: process_name.to_string(),
        width,
        height,
        fps,
        codec,
        tracks: Vec::new(),
        title_override,
        started_at: Local::now().to_rfc3339(),
    }
}

fn spawn_disk_session_save(
    mut finalized: FinalizedDiskSession,
    cfg: AppConfig,
    part: Option<u32>,
    is_final: bool,
    shared: Arc<Mutex<SharedState>>,
) -> std::thread::JoinHandle<()> {
    let game = finalized.meta.game_name.clone();
    let dur = finalized.duration_secs.round() as u32;

    if let Some(p) = part {
        if p > 1 || !is_final {
            finalized.meta.title_override = Some(format!(
                "{game} — Part {p} · {}",
                Local::now().format("%b %d %H:%M")
            ));
        }
    }

    if is_final {
        if cfg.capture.save_sound {
            play_clip_saved_chime(
                cfg.capture.save_sound_volume,
                cfg.capture.save_sound_custom_path.as_deref(),
            );
        }
        if cfg.capture.show_clip_notification {
            let dur_label = if dur >= 60 {
                format!("{}m {}s", dur / 60, dur % 60)
            } else {
                format!("{dur}s")
            };
            let title = if part.is_some() {
                "Session Saved"
            } else {
                "Recording Saved"
            };
            let detail = match part {
                Some(p) if p > 1 => format!("{game} · Part {p} ({dur_label})"),
                _ => format!("{game} · {dur_label}"),
            };
            show_overlay_toast(title.to_string(), detail, cfg.capture.toast_position);
        }
    }

    std::thread::spawn(move || match mux_disk_session_to_clip(finalized, &cfg, false) {
        Ok(rec) => {
            let mut s = shared.lock();
            s.status.last_clip_id = Some(rec.id);
            s.status.last_clip_at = Some(rec.created_at);
            s.status.last_error = None;
            info!("saved disk recording for {game}");
        }
        Err(e) => {
            error!("failed saving disk recording: {e}");
            shared.lock().status.last_error = Some(e.to_string());
        }
    })
}

fn is_allowed_local_ipc_request(headers: &[Header]) -> bool {
    for h in headers {
        if h.field.equiv("Origin") {
            return false;
        }
        if h.field.equiv("Host") {
            let host = h.value.as_str().trim();
            let valid = host.eq_ignore_ascii_case(DAEMON_IPC_ADDR)
                || host.eq_ignore_ascii_case("localhost:47821")
                || host.eq_ignore_ascii_case("[::1]:47821");
            if !valid {
                return false;
            }
        }
    }
    true
}

fn spawn_ipc_server(
    state: Arc<Mutex<SharedState>>,
    buffer: ReplayBuffer,
    cmd_tx: crossbeam_channel::Sender<DaemonCommand>,
    shutdown: Arc<AtomicBool>,
) {
    std::thread::spawn(move || {
        let server = match Server::http(DAEMON_IPC_ADDR) {
            Ok(s) => s,
            Err(e) => {
                error!("failed binding daemon IPC server on {DAEMON_IPC_ADDR}: {e}");
                return;
            }
        };
        info!("daemon IPC listening on http://{DAEMON_IPC_ADDR}");

        let json_header = Header::from_bytes(&b"Content-Type"[..], &b"application/json"[..]).unwrap();

        while !shutdown.load(Ordering::Relaxed) {
            let Ok(Some(mut req)) = server.recv_timeout(Duration::from_millis(200)) else {
                continue;
            };

            if !is_allowed_local_ipc_request(req.headers()) {
                let _ = req.respond(Response::from_string("forbidden").with_status_code(403));
                continue;
            }

            let url = req.url().to_string();
            let method = req.method().clone();

            match (method, url.as_str()) {
                (Method::Get, "/health") => {
                    let _ = req.respond(
                        Response::from_string(r#"{"ok":true}"#).with_header(json_header.clone()),
                    );
                }
                (Method::Get, "/status") => {
                    let (secs, mb) = buffer.stats();
                    let long_rec = buffer.is_long_recording();
                    let mut st = state.lock().status.clone();
                    st.buffer_seconds_filled = secs;
                    st.buffer_ram_mb = mb;
                    st.long_recording = long_rec.is_some();
                    st.long_recording_secs = long_rec.unwrap_or(0.0);
                    let body = serde_json::to_string(&st).unwrap_or_else(|_| "{}".to_string());
                    let _ = req.respond(
                        Response::from_string(body).with_header(json_header.clone()),
                    );
                }
                (Method::Post, "/command") => {
                    let mut raw = String::new();
                    let mut limited = std::io::Read::take(req.as_reader(), 8 * 1024);
                    let _ = std::io::Read::read_to_string(&mut limited, &mut raw);
                    match serde_json::from_str::<DaemonCommand>(&raw) {
                        Ok(cmd) => {
                            let _ = cmd_tx.send(cmd);
                            let _ = req.respond(
                                Response::from_string(r#"{"accepted":true}"#)
                                    .with_header(json_header.clone()),
                            );
                        }
                        Err(e) => {
                            let _ = req.respond(
                                Response::from_string(format!(r#"{{"error":"{e}"}}"#))
                                    .with_status_code(400)
                                    .with_header(json_header.clone()),
                            );
                        }
                    }
                }
                _ => {
                    let _ = req.respond(Response::from_string("not found").with_status_code(404));
                }
            }
        }
    });
}

// Sound & toast live in notify.rs

fn main() -> Result<()> {
    // Critical for 1440p/4K monitors with Windows scaling (125%/150%):
    // ensures WGC & Win32 return true physical pixels instead of zoomed virtualized coords.
    #[cfg(windows)]
    unsafe {
        use windows::Win32::UI::HiDpi::{
            SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        };
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    // Ensure only one Clippy background daemon can run at a time
    #[cfg(windows)]
    let _single_instance_mutex = unsafe {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
        use windows::Win32::System::Threading::CreateMutexW;

        let name: Vec<u16> = OsStr::new("Local\\ClippyDaemonSingleInstance")
            .encode_wide()
            .chain(Some(0))
            .collect();
        let handle = CreateMutexW(None, false, PCWSTR(name.as_ptr())).ok();
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return Ok(());
        }
        handle
    };

    clippy_core::logging::init_file_logging("clippy-background");

    let config = AppConfig::load_or_default()?;
    config.ensure_dirs()?;

    // Snapshot leftover session dirs synchronously BEFORE any new recording starts so
    // background recovery can never race with an active session created after boot.
    let crashed_dirs = collect_crashed_session_dirs();
    if !crashed_dirs.is_empty() {
        let recovery_cfg = config.clone();
        std::thread::spawn(move || {
            recover_crashed_sessions(crashed_dirs, &recovery_cfg);
        });
    }

    let epoch = Instant::now();
    let buffer = ReplayBuffer::new(config.capture.replay_duration_secs);
    let paused = Arc::new(AtomicBool::new(false));
    let mic_muted = Arc::new(AtomicBool::new(config.audio.mic_muted));
    let shutdown = Arc::new(AtomicBool::new(false));

    let shared = Arc::new(Mutex::new(SharedState {
        config: config.clone(),
        status: DaemonStatus {
            running: true,
            mic_muted: config.audio.mic_muted,
            ..Default::default()
        },
        output_width: config.capture.resolution.dimensions().map(|d| d.0).unwrap_or(1280),
        output_height: config.capture.resolution.dimensions().map(|d| d.1).unwrap_or(720),
        active_codec: config.capture.codec,
    }));

    let (cmd_tx, cmd_rx) = unbounded::<DaemonCommand>();
    let (hk_tx, hk_rx) = unbounded::<HotkeyAction>();
    let (tray_tx, tray_rx) = unbounded::<TrayAction>();

    spawn_ipc_server(shared.clone(), buffer.clone(), cmd_tx.clone(), shutdown.clone());

    let mut hk_stop = Arc::new(AtomicBool::new(false));
    let mut hk_handle = spawn_hotkey_thread(config.hotkeys.clone(), hk_tx.clone(), hk_stop.clone());
    let mut gp_handle = spawn_gamepad_thread(
        config.hotkeys.controller_save_clip.clone(),
        hk_tx.clone(),
        hk_stop.clone(),
    );
    let _tray = create_tray(tray_tx);
    let discord_rpc = DiscordRpcHandle::spawn();
    let mut voice_trigger: Option<VoiceTriggerHandle> = if config.capture.voice_clip_enabled {
        let tx_v = cmd_tx.clone();
        Some(start_voice_trigger(
            &config.capture.voice_clip_phrase,
            mic_muted.clone(),
            move || {
                let _ = tx_v.send(DaemonCommand::SaveClip);
            },
        ))
    } else {
        None
    };

    let mut active_capture: Option<CaptureSessionHandle> = None;
    let mut active_audio: Option<MultiTrackAudioHandle> = None;
    let mut active_rec_indicator: Option<RecordingIndicatorHandle> = None;
    let mut auto_session: Option<AutoSessionState> = None;
    let mut current_wgc_target: Option<WgcTarget> = None;
    let mut current_capture_profile: Option<(clippy_core::config::Resolution, u32, u32)> = None;
    let mut current_sticky_game_hwnd: Option<isize> = None;
    let mut current_override: CaptureTargetOverride = CaptureTargetOverride::Auto;
    let mut current_target_pid: Option<u32> = None;
    let mut current_comms_pid: Option<u32> = None;
    let mut current_excluded_pids: Vec<u32> = Vec::new();

    let mut last_scan = Instant::now() - Duration::from_secs(10);

    info!("Clippy daemon started (720p60 / 30s default replay buffer ready)");

    while !shutdown.load(Ordering::Relaxed) {
        // Pump Win32 tray events on main thread
        #[cfg(windows)]
        unsafe {
            use windows::Win32::UI::WindowsAndMessaging::{
                DispatchMessageW, PeekMessageW, TranslateMessage, MSG, PM_REMOVE,
            };
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        // Convert hotkey / tray events into DaemonCommands
        while let Ok(action) = hk_rx.try_recv() {
            let cmd = match action {
                HotkeyAction::SaveClip => DaemonCommand::SaveClip,
                HotkeyAction::TakeScreenshot => DaemonCommand::TakeScreenshot,
                HotkeyAction::ToggleLongRecording => DaemonCommand::ToggleLongRecording,
                HotkeyAction::BookmarkMoment => DaemonCommand::AddBookmark,
            };
            let _ = cmd_tx.send(cmd);
        }
        while let Ok(action) = tray_rx.try_recv() {
            match action {
                TrayAction::OpenUi => launch_ui_executable(),
                TrayAction::SaveClip => {
                    let _ = cmd_tx.send(DaemonCommand::SaveClip);
                }
                TrayAction::TogglePause => {
                    let _ = cmd_tx.send(DaemonCommand::TogglePause);
                }
                TrayAction::Quit => {
                    let _ = cmd_tx.send(DaemonCommand::Shutdown);
                }
            }
        }

        // Process pending commands
        while let Ok(cmd) = cmd_rx.try_recv() {
            match cmd {
                DaemonCommand::SaveClip => {
                    let (cfg, game, proc_name, w, h, active_codec) = {
                        let s = shared.lock();
                        (
                            s.config.clone(),
                            s.status
                                .active_game
                                .clone()
                                .unwrap_or_else(|| "Desktop".to_string()),
                            s.status
                                .active_process
                                .clone()
                                .unwrap_or_else(|| "desktop".to_string()),
                            s.output_width,
                            s.output_height,
                            s.active_codec,
                        )
                    };
                    let eff_cap = cfg.effective_capture_for_target(&proc_name, &game);
                    if let Some(snapshot) = buffer.snapshot(eff_cap.replay_duration_secs) {
                        if cfg.capture.save_sound {
                            play_clip_saved_chime(
                cfg.capture.save_sound_volume,
                cfg.capture.save_sound_custom_path.as_deref(),
            );
                        }
                        if cfg.capture.show_clip_notification {
                            show_clip_saved_toast(
                                game.clone(),
                                eff_cap.replay_duration_secs,
                                cfg.capture.toast_position,
                            );
                        }
                        let shared_c = shared.clone();
                        std::thread::spawn(move || {
                            match save_snapshot_to_clip(
                                snapshot,
                                &cfg,
                                &game,
                                &proc_name,
                                w,
                                h,
                                eff_cap.fps,
                                active_codec,
                                "clip",
                                None,
                            ) {
                                Ok(rec) => {
                                    let mut s = shared_c.lock();
                                    s.status.last_clip_id = Some(rec.id);
                                    s.status.last_clip_at = Some(rec.created_at);
                                    s.status.last_error = None;
                                }
                                Err(e) => {
                                    error!("failed saving clip: {e}");
                                    shared_c.lock().status.last_error = Some(e.to_string());
                                }
                            }
                        });
                    } else {
                        warn!("SaveClip requested, but replay buffer has no keyframe yet");
                    }
                }
                DaemonCommand::TakeScreenshot => {
                    if let Some(cap) = active_capture.as_ref() {
                        let (cfg, game, proc_name) = {
                            let s = shared.lock();
                            (
                                s.config.clone(),
                                s.status
                                    .active_game
                                    .clone()
                                    .unwrap_or_else(|| "Desktop".to_string()),
                                s.status
                                    .active_process
                                    .clone()
                                    .unwrap_or_else(|| "desktop".to_string()),
                            )
                        };
                        match cap.grab_screenshot() {
                            Ok(frame) => {
                                if cfg.capture.save_sound {
                                    play_clip_saved_chime(
                cfg.capture.save_sound_volume,
                cfg.capture.save_sound_custom_path.as_deref(),
            );
                                }
                                if cfg.capture.show_clip_notification {
                                    show_overlay_toast(
                                        "Screenshot Saved".to_string(),
                                        game.clone(),
                                        cfg.capture.toast_position,
                                    );
                                }
                                let shared_c = shared.clone();
                                std::thread::spawn(move || {
                                    let now = Local::now();
                                    let stamp = now.format("%Y-%m-%d_%H-%M-%S").to_string();
                                    let safe: String = game
                                        .chars()
                                        .map(|c| if c.is_alphanumeric() { c } else { '_' })
                                        .collect();
                                    let out_dir = cfg.screenshots_output_dir(&game);
                                    let out_png = out_dir.join(format!("{safe}_{stamp}.png"));
                                    if let Err(e) =
                                        save_bgra_png(&out_png, frame.width, frame.height, &frame.bgra)
                                    {
                                        error!("failed writing screenshot PNG: {e}");
                                        return;
                                    }
                                    let size = std::fs::metadata(&out_png)
                                        .map(|m| m.len())
                                        .unwrap_or(0);
                                    let shot_id = Uuid::new_v4().to_string();
                                    let record = ScreenshotRecord {
                                        id: shot_id.clone(),
                                        title: format!("{game} — {}", now.format("%b %d %H:%M")),
                                        game_name: game,
                                        process_name: proc_name,
                                        file_path: out_png.to_string_lossy().to_string(),
                                        created_at: now.to_rfc3339(),
                                        file_size_bytes: size,
                                        width: frame.width,
                                        height: frame.height,
                                        favorite: false,
                                    };
                                    if let Ok(db) = ClippyDb::open(&AppConfig::db_path()) {
                                        let _ = db.insert_screenshot(&record);
                                    }
                                    shared_c.lock().status.last_screenshot_id = Some(shot_id);
                                });
                            }
                            Err(e) => warn!("screenshot capture failed: {e}"),
                        }
                    }
                }
                DaemonCommand::ToggleLongRecording => {
                    let (cfg, game, proc_name, w, h, active_codec) = {
                        let s = shared.lock();
                        (
                            s.config.clone(),
                            s.status
                                .active_game
                                .clone()
                                .unwrap_or_else(|| "Desktop".to_string()),
                            s.status
                                .active_process
                                .clone()
                                .unwrap_or_else(|| "desktop".to_string()),
                            s.output_width,
                            s.output_height,
                            s.active_codec,
                        )
                    };
                    let eff_cap = cfg.effective_capture_for_target(&proc_name, &game);
                    if buffer.is_long_recording().is_some() {
                        auto_session = None;
                        if let Some(ind) = active_rec_indicator.take() {
                            ind.stop();
                        }
                        if let Some(finalized) = buffer.stop_disk_recording() {
                            let _ = spawn_disk_session_save(finalized, cfg, None, true, shared.clone());
                        } else {
                            info!("stopped short long recording (<0.5s, discarded)");
                        }
                    } else {
                        let meta = build_disk_meta(
                            &game,
                            &proc_name,
                            w,
                            h,
                            eff_cap.fps,
                            active_codec,
                            None,
                        );
                        if let Err(e) = buffer.start_disk_recording(meta) {
                            error!("failed starting disk recording: {e}");
                        } else {
                            if cfg.capture.show_recording_indicator {
                                if let Some(ind) = active_rec_indicator.take() {
                                    ind.stop();
                                }
                                active_rec_indicator =
                                    Some(spawn_recording_indicator(cfg.capture.toast_position));
                            }
                            if cfg.capture.save_sound {
                                play_clip_saved_chime(
                                    cfg.capture.save_sound_volume,
                                    cfg.capture.save_sound_custom_path.as_deref(),
                                );
                            }
                            info!("started crash-safe disk long recording");
                        }
                    }
                }
                DaemonCommand::TogglePause => {
                    let next = !paused.load(Ordering::Relaxed);
                    paused.store(next, Ordering::Relaxed);
                    {
                        let mut s = shared.lock();
                        s.status.paused = next;
                        discord_rpc.update(
                            s.config.discord_rich_presence,
                            s.status.active_game.as_deref(),
                            s.status.active_process.as_deref(),
                            current_target_pid,
                            next,
                        );
                    }
                    info!("recording paused = {next}");
                }
                DaemonCommand::ToggleMicMute => {
                    let next = !mic_muted.load(Ordering::Relaxed);
                    mic_muted.store(next, Ordering::Relaxed);
                    shared.lock().status.mic_muted = next;
                    info!("mic muted = {next}");
                }
                DaemonCommand::AddBookmark => {
                    buffer.add_bookmark(epoch.elapsed().as_micros() as i64);
                    info!("added timeline bookmark");
                }
                DaemonCommand::ReloadConfig => {
                    if let Ok(new_cfg) = AppConfig::load_or_default() {
                        let _ = new_cfg.ensure_dirs();
                        let old_cfg = shared.lock().config.clone();

                        let hotkeys_changed = serde_json::to_string(&old_cfg.hotkeys).ok()
                            != serde_json::to_string(&new_cfg.hotkeys).ok();
                        let oc = &old_cfg.capture;
                        let nc = &new_cfg.capture;
                        let capture_changed = oc.resolution != nc.resolution
                            || oc.fps != nc.fps
                            || oc.bitrate_kbps != nc.bitrate_kbps
                            || oc.codec != nc.codec
                            || oc.capture_cursor != nc.capture_cursor
                            || oc.capture_mode != nc.capture_mode
                            || oc.display_id != nc.display_id
                            || oc.hdr_tone_mapping != nc.hdr_tone_mapping
                            || oc.only_capture_games != nc.only_capture_games
                            || oc.full_session_recording != nc.full_session_recording;
                        let audio_changed = serde_json::to_string(&old_cfg.audio).ok()
                            != serde_json::to_string(&new_cfg.audio).ok();
                        let games_changed = serde_json::to_string(&old_cfg.games).ok()
                            != serde_json::to_string(&new_cfg.games).ok();

                        buffer.set_duration_secs(new_cfg.capture.replay_duration_secs);
                        mic_muted.store(new_cfg.audio.mic_muted, Ordering::Relaxed);

                        // Sync offline voice trigger ("Clippy, clip that") without interrupting GPU capture
                        let want_voice = new_cfg.capture.voice_clip_enabled;
                        let want_phrase = sanitize_voice_phrase(&new_cfg.capture.voice_clip_phrase);
                        let current_matches = voice_trigger
                            .as_ref()
                            .map(|h| h.phrase() == want_phrase)
                            .unwrap_or(false);
                        if !want_voice {
                            if let Some(v) = voice_trigger.take() {
                                v.stop();
                                info!("stopped offline voice trigger");
                            }
                        } else if !current_matches {
                            if let Some(v) = voice_trigger.take() {
                                v.stop();
                            }
                            let tx_v = cmd_tx.clone();
                            voice_trigger = Some(start_voice_trigger(
                                &want_phrase,
                                mic_muted.clone(),
                                move || {
                                    let _ = tx_v.send(DaemonCommand::SaveClip);
                                },
                            ));
                        }

                        if hotkeys_changed {
                            hk_stop.store(true, Ordering::Relaxed);
                            let _ = hk_handle.join();
                            let _ = gp_handle.join();
                            hk_stop = Arc::new(AtomicBool::new(false));
                            hk_handle = spawn_hotkey_thread(
                                new_cfg.hotkeys.clone(),
                                hk_tx.clone(),
                                hk_stop.clone(),
                            );
                            gp_handle = spawn_gamepad_thread(
                                new_cfg.hotkeys.controller_save_clip.clone(),
                                hk_tx.clone(),
                                hk_stop.clone(),
                            );
                        }

                        {
                            let mut s = shared.lock();
                            s.config = new_cfg;
                            discord_rpc.update(
                                s.config.discord_rich_presence,
                                s.status.active_game.as_deref(),
                                s.status.active_process.as_deref(),
                                current_target_pid,
                                s.status.paused,
                            );
                        }

                        // Only restart GPU capture/audio when capture, audio, or game rules actually changed
                        // (UI-only changes like Accessibility, Startup, or Storage never interrupt recording)
                        if capture_changed || audio_changed || games_changed {
                            // Flush any active full-session or manual disk recording cleanly before restarting pipeline
                            let part_opt = auto_session.take().map(|s| s.part);
                            if let Some(finalized) = buffer.stop_disk_recording() {
                                if let Some(ind) = active_rec_indicator.take() {
                                    ind.stop();
                                }
                                if finalized.duration_secs >= 2.0 {
                                    let cfg_snap = shared.lock().config.clone();
                                    let _ = spawn_disk_session_save(
                                        finalized,
                                        cfg_snap,
                                        part_opt,
                                        true,
                                        shared.clone(),
                                    );
                                } else {
                                    let _ = std::fs::remove_dir_all(&finalized.dir);
                                }
                            }
                            if let Some(c) = active_capture.take() {
                                c.stop();
                            }
                            if let Some(a) = active_audio.take() {
                                a.stop();
                            }
                            buffer.clear();
                            current_wgc_target = None;
                            last_scan = Instant::now() - Duration::from_secs(10);
                            info!("reloaded Clippy config (restarting capture pipeline)");
                        } else {
                            info!("reloaded Clippy config (no capture restart needed)");
                        }
                    }
                }
                DaemonCommand::SetCaptureOverride { target } => {
                    info!("capture target override changed: {:?}", target);
                    current_override = target.clone();
                    shared.lock().status.capture_override = target;
                    last_scan = Instant::now() - Duration::from_secs(10);
                }
                DaemonCommand::Shutdown => {
                    info!("shutting down Clippy daemon");
                    shutdown.store(true, Ordering::Relaxed);
                }
            }
        }

        // Periodically inspect active game + comms app (Discord) and ensure capture is running
        if last_scan.elapsed() >= Duration::from_secs(2) {
            last_scan = Instant::now();
            let cfg = shared.lock().config.clone();

            let comms_pid = if cfg.audio.capture_comms_track {
                let comms_list: Vec<String> = if cfg.audio.comms_apps.is_empty() {
                    vec![
                        "Discord.exe".to_string(),
                        "DiscordPTB.exe".to_string(),
                        "DiscordCanary.exe".to_string(),
                    ]
                } else {
                    cfg.audio.comms_apps.clone()
                };
                find_comms_root_pid(&comms_list)
            } else {
                None
            };
            let excluded_pids = find_root_pids_for_apps(&cfg.audio.excluded_apps);
            let detected_game = detect_best_game_target(&cfg, current_sticky_game_hwnd);
            current_sticky_game_hwnd = detected_game.as_ref().map(|g| g.hwnd);

            // Auto-revert Window override if the pinned window was closed
            #[cfg(windows)]
            if let CaptureTargetOverride::Window { hwnd, .. } = &current_override {
                let alive = unsafe {
                    windows::Win32::UI::WindowsAndMessaging::IsWindow(
                        windows::Win32::Foundation::HWND(*hwnd as *mut _),
                    )
                    .as_bool()
                };
                if !alive {
                    info!("pinned capture window closed — reverting to Auto capture");
                    current_override = CaptureTargetOverride::Auto;
                    shared.lock().status.capture_override = CaptureTargetOverride::Auto;
                }
            }

            // (wgc_target, target_pid, game_name, proc_name, is_game_running)
            let desired: Option<(WgcTarget, Option<u32>, String, String, bool)> = match &current_override {
                CaptureTargetOverride::FullScreen { display_id, label } => {
                    let hmon = monitor_handle_for_display(
                        display_id.as_deref().or(cfg.capture.display_id.as_deref()),
                    );
                    if let Some(t) = detected_game.clone() {
                        Some((WgcTarget::Monitor(hmon), Some(t.pid), t.game_name, t.process_name, true))
                    } else {
                        let name = label
                            .clone()
                            .filter(|s| !s.trim().is_empty())
                            .unwrap_or_else(|| "Desktop".to_string());
                        Some((WgcTarget::Monitor(hmon), None, name, "desktop".to_string(), false))
                    }
                }
                CaptureTargetOverride::Window {
                    hwnd,
                    title,
                    process_name,
                } => {
                    #[cfg(windows)]
                    let win_pid = {
                        let mut p = 0u32;
                        unsafe {
                            windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(
                                windows::Win32::Foundation::HWND(*hwnd as *mut _),
                                Some(&mut p),
                            );
                        }
                        if p != 0 { Some(p) } else { None }
                    };
                    #[cfg(not(windows))]
                    let win_pid: Option<u32> = None;
                    Some((
                        WgcTarget::Window(*hwnd),
                        win_pid,
                        title.clone(),
                        process_name.clone(),
                        false,
                    ))
                }
                CaptureTargetOverride::Auto => match cfg.capture.capture_mode {
                    CaptureMode::PrimaryMonitor => {
                        if let Some(t) = detected_game.clone() {
                            // Smart Full Screen: follow the monitor the active game is on
                            let hmon = monitor_handle_for_window(t.hwnd);
                            Some((WgcTarget::Monitor(hmon), Some(t.pid), t.game_name, t.process_name, true))
                        } else if cfg.capture.only_capture_games {
                            None
                        } else {
                            let hmon = monitor_handle_for_display(cfg.capture.display_id.as_deref());
                            Some((
                                WgcTarget::Monitor(hmon),
                                None,
                                "Desktop".to_string(),
                                "desktop".to_string(),
                                false,
                            ))
                        }
                    }
                    CaptureMode::ActiveGame => {
                        if let Some(t) = detected_game.clone() {
                            Some((WgcTarget::Window(t.hwnd), Some(t.pid), t.game_name, t.process_name, true))
                        } else if cfg.capture.only_capture_games {
                            None
                        } else {
                            let hmon = monitor_handle_for_display(cfg.capture.display_id.as_deref());
                            Some((
                                WgcTarget::Monitor(hmon),
                                None,
                                "Desktop".to_string(),
                                "desktop".to_string(),
                                false,
                            ))
                        }
                    }
                },
            };

            if let Some((wgc_target, target_pid, game_name, proc_name, is_game_running)) = desired {
                // Evaluate per-application overrides across ALL running apps (not window focus);
                // when multiple override apps are running, the highest override settings win.
                let eff_cap = if cfg.games.overrides.is_empty() {
                    cfg.capture.clone()
                } else {
                    let running_procs = list_running_process_names();
                    let mut running_names = list_running_game_names(&cfg);
                    if !game_name.is_empty()
                        && !running_names.iter().any(|n| n.eq_ignore_ascii_case(&game_name))
                    {
                        running_names.push(game_name.clone());
                    }
                    cfg.effective_capture_for_running_apps(&running_procs, &running_names)
                };
                let eff_profile = (eff_cap.resolution, eff_cap.fps, eff_cap.bitrate_kbps);
                let needs_video_restart = active_capture.is_none()
                    || Some(wgc_target) != current_wgc_target
                    || Some(eff_profile) != current_capture_profile;
                let needs_audio_restart = active_audio.is_none()
                    || comms_pid != current_comms_pid
                    || excluded_pids != current_excluded_pids
                    || (cfg.audio.game_audio_only && target_pid != current_target_pid);

                if needs_video_restart {
                    // Flush ANY active disk recording (full-session OR manual) BEFORE restarting
                    // video capture so resolution, codec, or target never mix inside one file.
                    let target_changed = Some(wgc_target) != current_wgc_target;
                    let mut resume_auto_part: Option<u32> = None;
                    if buffer.is_long_recording().is_some() {
                        let prev_auto = auto_session.take();
                        let part_num = prev_auto.as_ref().map(|s| s.part);
                        if !target_changed {
                            resume_auto_part = part_num.map(|p| p + 1);
                        }
                        if let Some(ind) = active_rec_indicator.take() {
                            ind.stop();
                        }
                        if let Some(finalized) = buffer.stop_disk_recording() {
                            if finalized.duration_secs >= 2.0 {
                                let _ = spawn_disk_session_save(
                                    finalized,
                                    cfg.clone(),
                                    part_num,
                                    resume_auto_part.is_none(),
                                    shared.clone(),
                                );
                            } else {
                                let _ = std::fs::remove_dir_all(&finalized.dir);
                            }
                        }
                    }

                    if let Some(c) = active_capture.take() {
                        c.stop();
                    }
                    if let Some(a) = active_audio.take() {
                        a.stop();
                    }
                    buffer.clear();

                    buffer.set_duration_secs(eff_cap.replay_duration_secs);

                    match start_wgc_capture(
                        wgc_target,
                        eff_cap.clone(),
                        buffer.clone(),
                        epoch,
                        paused.clone(),
                    ) {
                        Ok(handle) => {
                            let audio_handle = start_multi_track_audio(
                                &cfg.audio,
                                target_pid,
                                comms_pid,
                                &excluded_pids,
                                buffer.clone(),
                                epoch,
                                mic_muted.clone(),
                            );
                            let out_w = handle.output_width;
                            let out_h = handle.output_height;
                            let out_codec = handle.actual_codec;
                            let mut s = shared.lock();
                            s.output_width = out_w;
                            s.output_height = out_h;
                            s.active_codec = out_codec;
                            s.status.capturing = true;
                            s.status.encoder_name = handle.encoder_name.clone();
                            s.status.hdr_active = handle.hdr_active;
                            s.status.active_game = Some(game_name.clone());
                            s.status.active_process = Some(proc_name.clone());
                            s.status.active_comms_pid = comms_pid;
                            s.status.last_error = None;
                            discord_rpc.update(
                                s.config.discord_rich_presence,
                                if is_game_running { Some(&game_name) } else { None },
                                if is_game_running { Some(&proc_name) } else { None },
                                if is_game_running { target_pid } else { None },
                                s.status.paused,
                            );
                            active_capture = Some(handle);
                            active_audio = Some(audio_handle);
                            current_wgc_target = Some(wgc_target);
                            current_capture_profile = Some(eff_profile);
                            current_target_pid = target_pid;
                            current_comms_pid = comms_pid;
                            current_excluded_pids = excluded_pids;

                            // Auto-start crash-safe disk Full Session Recording when a game launches
                            if is_game_running
                                && cfg.capture.full_session_recording
                                && auto_session.is_none()
                                && buffer.is_long_recording().is_none()
                            {
                                let meta = build_disk_meta(
                                    &game_name,
                                    &proc_name,
                                    out_w,
                                    out_h,
                                    eff_cap.fps,
                                    out_codec,
                                    None,
                                );
                                if let Err(e) = buffer.start_disk_recording(meta) {
                                    warn!("failed starting full-session disk recording: {e}");
                                } else {
                                    if cfg.capture.show_recording_indicator {
                                        if let Some(ind) = active_rec_indicator.take() {
                                            ind.stop();
                                        }
                                        active_rec_indicator =
                                            Some(spawn_recording_indicator(cfg.capture.toast_position));
                                    }
                                    auto_session = Some(AutoSessionState {
                                        game_name: game_name.clone(),
                                        process_name: proc_name.clone(),
                                        width: out_w,
                                        height: out_h,
                                        fps: eff_cap.fps,
                                        codec: out_codec,
                                        part: resume_auto_part.unwrap_or(1),
                                    });
                                    info!("started crash-safe full-session auto-recording for {game_name}");
                                }
                            }
                        }
                        Err(e) => {
                            warn!("could not start WGC capture: {e}");
                            let mut s = shared.lock();
                            s.status.capturing = false;
                            s.status.last_error = Some(e.to_string());
                        }
                    }
                } else {
                    // Continuous video buffer: only swap audio capture if audio targets changed,
                    // without interrupting GPU video encoding or clearing the replay buffer.
                    if needs_audio_restart {
                        if let Some(a) = active_audio.take() {
                            a.stop();
                        }
                        let audio_handle = start_multi_track_audio(
                            &cfg.audio,
                            target_pid,
                            comms_pid,
                            &excluded_pids,
                            buffer.clone(),
                            epoch,
                            mic_muted.clone(),
                        );
                        active_audio = Some(audio_handle);
                        current_comms_pid = comms_pid;
                        current_excluded_pids = excluded_pids;
                        shared.lock().status.active_comms_pid = comms_pid;
                    }

                    // Seamless metadata, buffer length & Full Session sync (zero flicker / zero buffer reset!)
                    let (out_w, out_h, out_codec, is_paused) = {
                        let mut s = shared.lock();
                        if s.status.active_game.as_deref() != Some(game_name.as_str())
                            || s.status.active_process.as_deref() != Some(proc_name.as_str())
                        {
                            s.status.active_game = Some(game_name.clone());
                            s.status.active_process = Some(proc_name.clone());
                        }
                        (s.output_width, s.output_height, s.active_codec, s.status.paused)
                    };
                    current_target_pid = target_pid;
                    discord_rpc.update(
                        cfg.discord_rich_presence,
                        if is_game_running { Some(&game_name) } else { None },
                        if is_game_running { Some(&proc_name) } else { None },
                        if is_game_running { target_pid } else { None },
                        is_paused,
                    );

                    // Handle Full Session start/stop transitions without resetting the monitor capture
                    buffer.set_duration_secs(eff_cap.replay_duration_secs);
                    if is_game_running
                        && cfg.capture.full_session_recording
                        && auto_session.is_none()
                        && buffer.is_long_recording().is_none()
                    {
                        let meta = build_disk_meta(
                            &game_name,
                            &proc_name,
                            out_w,
                            out_h,
                            eff_cap.fps,
                            out_codec,
                            None,
                        );
                        if let Err(e) = buffer.start_disk_recording(meta) {
                            warn!("failed starting full-session disk recording: {e}");
                        } else {
                            if cfg.capture.show_recording_indicator {
                                if let Some(ind) = active_rec_indicator.take() {
                                    ind.stop();
                                }
                                active_rec_indicator =
                                    Some(spawn_recording_indicator(cfg.capture.toast_position));
                            }
                            auto_session = Some(AutoSessionState {
                                game_name: game_name.clone(),
                                process_name: proc_name.clone(),
                                width: out_w,
                                height: out_h,
                                fps: eff_cap.fps,
                                codec: out_codec,
                                part: 1,
                            });
                            info!("started crash-safe full-session auto-recording for {game_name}");
                        }
                    } else if !is_game_running && auto_session.is_some() {
                        if let Some(sess) = auto_session.take() {
                            if let Some(ind) = active_rec_indicator.take() {
                                ind.stop();
                            }
                            if let Some(finalized) = buffer.stop_disk_recording() {
                                if finalized.duration_secs >= 2.0 {
                                    let _ = spawn_disk_session_save(
                                        finalized,
                                        cfg.clone(),
                                        Some(sess.part),
                                        true,
                                        shared.clone(),
                                    );
                                } else {
                                    let _ = std::fs::remove_dir_all(&finalized.dir);
                                }
                            }
                        }
                    } else if let Some(ref mut sess) = auto_session {
                        // Check if current Full Session interval is ready to split & save
                        let split_secs = (cfg.capture.full_session_split_mins.max(1) as f64) * 60.0;
                        if let Some(elapsed_secs) = buffer.is_long_recording() {
                            if elapsed_secs >= split_secs {
                                let next_meta = build_disk_meta(
                                    &sess.game_name,
                                    &sess.process_name,
                                    sess.width,
                                    sess.height,
                                    sess.fps,
                                    sess.codec,
                                    None,
                                );
                                if let Some(finalized) = buffer.rotate_disk_recording(next_meta) {
                                    let part_num = sess.part;
                                    let _ = spawn_disk_session_save(
                                        finalized,
                                        cfg.clone(),
                                        Some(part_num),
                                        false,
                                        shared.clone(),
                                    );
                                    sess.part += 1;
                                }
                            }
                        }
                    }
                }
            } else {
                // Game closed while in game-only mode: flush any active full-session recording FIRST!
                if let Some(sess) = auto_session.take() {
                    if let Some(ind) = active_rec_indicator.take() {
                        ind.stop();
                    }
                    if let Some(finalized) = buffer.stop_disk_recording() {
                        if finalized.duration_secs >= 2.0 {
                            let _ = spawn_disk_session_save(
                                finalized,
                                cfg.clone(),
                                Some(sess.part),
                                true,
                                shared.clone(),
                            );
                        } else {
                            let _ = std::fs::remove_dir_all(&finalized.dir);
                        }
                    }
                }
                // Game-only capture mode: stay completely idle (0% GPU) until a game launches
                if active_capture.is_some() || active_audio.is_some() {
                    if let Some(c) = active_capture.take() {
                        c.stop();
                    }
                    if let Some(a) = active_audio.take() {
                        a.stop();
                    }
                    buffer.clear();
                    current_wgc_target = None;
                    current_capture_profile = None;
                    current_target_pid = None;
                    current_comms_pid = None;
                    current_excluded_pids.clear();
                    info!("game-only mode idle — capture stopped until a game launches");
                }
                let mut s = shared.lock();
                if s.status.capturing || s.status.active_game.is_some() || s.status.last_error.is_some() {
                    s.status.capturing = false;
                    s.status.active_game = None;
                    s.status.active_process = None;
                    s.status.active_comms_pid = None;
                    s.status.last_error = None;
                }
                discord_rpc.update(
                    s.config.discord_rich_presence,
                    None,
                    None,
                    None,
                    s.status.paused,
                );
            }
        }

        std::thread::sleep(Duration::from_millis(25));
    }

    // Flush any active full-session or manual disk recording completely before exiting
    let final_part = auto_session.take().map(|s| s.part);
    if let Some(finalized) = buffer.stop_disk_recording() {
        if let Some(ind) = active_rec_indicator.take() {
            ind.stop();
        }
        if finalized.duration_secs >= 2.0 {
            let cfg_snap = shared.lock().config.clone();
            let handle = spawn_disk_session_save(finalized, cfg_snap, final_part, true, shared.clone());
            let _ = handle.join();
        } else {
            let _ = std::fs::remove_dir_all(&finalized.dir);
        }
    }

    if let Some(v) = voice_trigger.take() {
        v.stop();
    }
    hk_stop.store(true, Ordering::Relaxed);
    let _ = hk_handle.join();
    let _ = gp_handle.join();
    if let Some(c) = active_capture.take() {
        c.stop();
    }
    if let Some(a) = active_audio.take() {
        a.stop();
    }
    discord_rpc.stop();

    Ok(())
}

#[cfg(test)]
mod ipc_tests {
    use super::*;

    #[test]
    fn blocks_browser_csrf_and_dns_rebinding_headers() {
        let local_host = Header::from_bytes(&b"Host"[..], &b"127.0.0.1:47821"[..]).unwrap();
        assert!(is_allowed_local_ipc_request(&[local_host.clone()]));

        let origin = Header::from_bytes(&b"Origin"[..], &b"https://evil.example"[..]).unwrap();
        assert!(!is_allowed_local_ipc_request(&[local_host, origin]));

        let rebind_host = Header::from_bytes(&b"Host"[..], &b"evil.example:47821"[..]).unwrap();
        assert!(!is_allowed_local_ipc_request(&[rebind_host]));
    }
}
