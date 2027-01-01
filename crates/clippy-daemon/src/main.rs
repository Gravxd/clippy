#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
mod buffer;
mod capture;
mod discord_rpc;
mod encoder;
mod game_detect;
mod game_events;
mod gamepad;
mod hdr;
mod hotkeys;
mod notify;
mod tray;
mod voice_trigger;
mod win_sync;

use anyhow::Result;
use audio::{start_multi_track_audio, MultiTrackAudioHandle};
use buffer::{
    collect_crashed_session_dirs, mux_disk_session_to_clip, recover_crashed_sessions,
    save_snapshot_to_clip, ClipExtras, DiskSessionMeta, FinalizedDiskSession, ReplayBuffer,
};
use capture::{
    monitor_handle_for_display, monitor_handle_for_window, start_wgc_capture, CaptureSessionHandle,
    CaptureTelemetry, WgcTarget,
};
use discord_rpc::DiscordRpcHandle;
use chrono::Local;
use clippy_core::config::{AppConfig, CaptureMode, Codec, GameEventAction};
use clippy_core::db::{ClippyDb, ScreenshotRecord};
use clippy_core::ipc::{
    CaptureTargetOverride, DaemonCommand, DaemonStatus, DAEMON_IPC_ADDR, IPC_TOKEN_HEADER,
};
use clippy_core::media::save_bgra_png;
use crossbeam_channel::unbounded;
use game_detect::{
    detect_best_game_target, find_comms_root_pid, find_root_pids_for_apps,
    is_window_visible_on_monitor, list_running_game_names, list_running_process_names,
};
use game_events::{
    action_label, bookmark_note, clip_cooldown, clip_delay, clip_extras, is_cfx_nui_origin,
    is_fivem_game_process, parse_event, record_status, resolve_action, status_shows_fivem,
    AcceptedGameEvent, EventLimiter, PendingEventClip, MAX_BODY_BYTES,
};
use gamepad::spawn_gamepad_thread;
use hotkeys::{spawn_hotkey_thread, HotkeyAction};
use notify::{
    play_clip_saved_chime, show_overlay_toast, show_progress_toast, spawn_recording_indicator,
    RecordingIndicatorHandle,
};
use uuid::Uuid;
use parking_lot::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tiny_http::{Header, Method, Request, Response, Server};
use tracing::{error, info, warn};
use tray::{create_tray, launch_ui_executable, TrayAction};
use voice_trigger::{sanitize_voice_phrase, start_voice_trigger, VoiceTriggerHandle};

struct SharedState {
    config: AppConfig,
    status: DaemonStatus,
    capture_telemetry: Option<Arc<CaptureTelemetry>>,
    active_hwnd: Option<isize>,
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

    let dur_label = if dur >= 3600 {
        format!("{}h {}m", dur / 3600, (dur % 3600) / 60)
    } else if dur >= 60 {
        format!("{}m {}s", dur / 60, dur % 60)
    } else {
        format!("{dur}s")
    };
    let saved_title = if part.is_some() {
        "Session Saved"
    } else {
        "Recording Saved"
    };
    let saving_title = if part.is_some() {
        "Saving Session..."
    } else {
        "Saving Recording..."
    };
    let detail = match part {
        Some(p) if p > 1 => format!("{game} · Part {p} ({dur_label})"),
        _ => format!("{game} · {dur_label}"),
    };

    let toast = if is_final && cfg.capture.show_clip_notification {
        Some(show_progress_toast(
            saving_title.to_string(),
            detail.clone(),
            cfg.capture.toast_position,
        ))
    } else {
        None
    };

    std::thread::spawn(move || match mux_disk_session_to_clip(finalized, &cfg, false) {
        Ok(rec) => {
            {
                let mut s = shared.lock();
                s.status.last_clip_id = Some(rec.id);
                s.status.last_clip_at = Some(rec.created_at);
                s.status.last_error = None;
            }
            if is_final && cfg.capture.save_sound {
                play_clip_saved_chime(
                    cfg.capture.save_sound_volume,
                    cfg.capture.save_sound_custom_path.as_deref(),
                );
            }
            if let Some(t) = toast {
                t.finish_saved(saved_title.to_string(), detail);
            }
            info!("saved disk recording for {game}");
        }
        Err(e) => {
            error!("failed saving disk recording: {e}");
            shared.lock().status.last_error = Some(e.to_string());
            if let Some(t) = toast {
                t.finish_error(
                    "Recording Save Failed".to_string(),
                    "Check storage space or Clippy logs.".to_string(),
                );
            }
        }
    })
}

const GAME_EVENTS_PATH: &str = "/events/game";

#[derive(Debug, PartialEq, Eq)]
enum IpcGate {
    Local,
    GameEvents(String),
    Forbidden,
}

fn is_local_host(host: &str) -> bool {
    let host = host.trim();
    host.eq_ignore_ascii_case(DAEMON_IPC_ADDR)
        || host.eq_ignore_ascii_case("localhost:47821")
        || host.eq_ignore_ascii_case("[::1]:47821")
}

/// DNS-rebinding guard: every Host header present must name the loopback listener.
fn host_is_local(headers: &[Header]) -> bool {
    headers
        .iter()
        .filter(|h| h.field.equiv("Host"))
        .all(|h| is_local_host(h.value.as_str()))
}

fn header_value<'a>(headers: &'a [Header], name: &'static str) -> Option<&'a str> {
    headers
        .iter()
        .find(|h| h.field.equiv(name))
        .map(|h| h.value.as_str().trim())
}

fn origin_header(headers: &[Header]) -> Option<&str> {
    header_value(headers, "Origin")
}

/// FiveM's CEF NUI frames sometimes serialize cross-scheme POSTs to loopback as `Origin: null`.
/// Only accept `Origin: null` when browser-protected headers prove the caller is FiveM CEF
/// (regular websites in Chrome/Edge/Firefox cannot spoof `User-Agent` or `Referer`).
fn is_fivem_cef_null_origin(headers: &[Header]) -> bool {
    if let Some(referer) = header_value(headers, "Referer") {
        let base = referer.split(['/', '?', '#']).take(3).collect::<Vec<_>>().join("/");
        if is_cfx_nui_origin(&base) {
            return true;
        }
    }
    if let Some(ua) = header_value(headers, "User-Agent") {
        if ua.contains("CitizenFX") {
            return true;
        }
    }
    false
}

/// Browser content may only reach `/events/game`, and only from a FiveM NUI page.
/// Every other route rejects any request that carries an Origin header.
fn ipc_gate(path: &str, headers: &[Header]) -> IpcGate {
    if !host_is_local(headers) {
        return IpcGate::Forbidden;
    }
    let has_host = headers.iter().any(|h| h.field.equiv("Host"));
    match (path == GAME_EVENTS_PATH, origin_header(headers)) {
        (true, Some(origin))
            if has_host
                && (is_cfx_nui_origin(origin)
                    || (origin == "null" && is_fivem_cef_null_origin(headers))) =>
        {
            IpcGate::GameEvents(origin.to_string())
        }
        (false, None) => IpcGate::Local,
        _ => IpcGate::Forbidden,
    }
}

fn has_valid_ipc_token(headers: &[Header], expected: &str) -> bool {
    for h in headers {
        if h.field.equiv(IPC_TOKEN_HEADER) {
            return h.value.as_str().trim() == expected;
        }
    }
    false
}

fn command_requires_auth(cmd: &DaemonCommand) -> bool {
    matches!(
        cmd,
        DaemonCommand::Shutdown
            | DaemonCommand::ReloadConfig
            | DaemonCommand::SetCaptureOverride { .. }
    )
}

struct GameEventGate {
    limiter: EventLimiter,
    fivem_checked: Option<(Instant, bool)>,
}

impl GameEventGate {
    fn new() -> Self {
        Self {
            limiter: EventLimiter::new(Instant::now()),
            fivem_checked: None,
        }
    }

    /// Process-list fallback for when capture is not following FiveM, cached for 5 s.
    fn fivem_running(&mut self, now: Instant) -> bool {
        if let Some((at, running)) = self.fivem_checked {
            if now.saturating_duration_since(at) < Duration::from_secs(5) {
                return running;
            }
        }
        let running = list_running_process_names()
            .iter()
            .any(|p| is_fivem_game_process(p));
        self.fivem_checked = Some((now, running));
        running
    }
}

fn respond_game_event(req: Request, origin: &str, status: u16, body: &str) {
    let mut res = Response::from_string(body).with_status_code(status);
    let headers: [(&[u8], &[u8]); 4] = [
        (b"Access-Control-Allow-Origin", origin.as_bytes()),
        (b"Vary", b"Origin"),
        (b"Content-Type", b"application/json"),
        (b"Access-Control-Allow-Private-Network", b"true"),
    ];
    for (k, v) in headers {
        if let Ok(h) = Header::from_bytes(k, v) {
            res.add_header(h);
        }
    }
    if status == 204 {
        let preflight: [(&[u8], &[u8]); 3] = [
            (b"Access-Control-Allow-Methods", b"POST"),
            (b"Access-Control-Allow-Headers", b"Content-Type"),
            (b"Access-Control-Max-Age", b"600"),
        ];
        for (k, v) in preflight {
            if let Ok(h) = Header::from_bytes(k, v) {
                res.add_header(h);
            }
        }
    }
    let _ = req.respond(res);
}

fn handle_game_event(
    mut req: Request,
    origin: &str,
    gate: &mut GameEventGate,
    state: &Mutex<SharedState>,
    buffer: &ReplayBuffer,
    ev_tx: &crossbeam_channel::Sender<AcceptedGameEvent>,
    on_wake: &(dyn Fn() + Send + Sync),
) {
    match req.method() {
        Method::Options => return respond_game_event(req, origin, 204, ""),
        Method::Post => {}
        _ => return respond_game_event(req, origin, 405, r#"{"error":"method"}"#),
    }

    let long_recording = buffer.is_long_recording().is_some();
    let (settings, fivem_in_status, recording, capture, capturing_window, active_hwnd) = {
        let s = state.lock();
        let capturing_window =
            matches!(s.status.capture_override, CaptureTargetOverride::Window { .. })
                || (matches!(s.status.capture_override, CaptureTargetOverride::Auto)
                    && s.config.capture.capture_mode == CaptureMode::ActiveGame);
        (
            s.config.game_events.clone(),
            status_shows_fivem(&s.status),
            s.status.capturing && !s.status.paused,
            s.config.capture.clone(),
            capturing_window,
            s.active_hwnd,
        )
    };
    if !settings.enabled {
        return respond_game_event(req, origin, 403, r#"{"enabled":false}"#);
    }

    let mut body = Vec::with_capacity(512);
    let mut limited = std::io::Read::take(req.as_reader(), MAX_BODY_BYTES as u64 + 1);
    if std::io::Read::read_to_end(&mut limited, &mut body).is_err() {
        return respond_game_event(req, origin, 400, r#"{"error":"invalid"}"#);
    }
    if body.len() > MAX_BODY_BYTES {
        return respond_game_event(req, origin, 413, r#"{"error":"too_large"}"#);
    }
    // An empty event doubles as the integration's connection check, so it learns what it can offer.
    let Some(ev) = parse_event(&body) else {
        let body = format!(
            r#"{{"error":"invalid","actions":true,"full_session":{},"replay_secs":{}}}"#,
            capture.full_session_recording || long_recording,
            capture.replay_duration_secs
        );
        return respond_game_event(req, origin, 400, &body);
    };

    let now = Instant::now();
    if !fivem_in_status && !gate.fivem_running(now) {
        return respond_game_event(req, origin, 409, r#"{"error":"game_not_running"}"#);
    }
    if !settings.server_allowed(&ev.server_name, &ev.server_endpoint) {
        return respond_game_event(req, origin, 403, r#"{"enabled":false}"#);
    }
    if !gate.limiter.admit(&ev.event, now) {
        return respond_game_event(req, origin, 429, r#"{"error":"rate_limited"}"#);
    }

    let mut action = if recording {
        resolve_action(&ev, &settings, long_recording)
    } else {
        GameEventAction::Off
    };
    // When capturing the full monitor (not directly the game window), skip auto-clips if the game
    // window is minimized or covered by another app on the same monitor so desktop/Discord isn't
    // clipped. Focusing another window on a second monitor still clips normally.
    if action == GameEventAction::Clip
        && !capturing_window
        && !active_hwnd.is_some_and(is_window_visible_on_monitor)
    {
        info!(
            "skipping game event '{}' clip: game window is minimized or covered on the captured monitor",
            ev.event
        );
        action = GameEventAction::Off;
    }
    let mut new_clip = false;
    if action == GameEventAction::Clip {
        match gate.limiter.clip(
            now,
            clip_delay(&settings),
            clip_cooldown(&settings),
            settings.max_event_clips_per_hour.clamp(1, 120),
        ) {
            Some(is_new) => new_clip = is_new,
            None => action = GameEventAction::Bookmark,
        }
    }

    record_status(&mut state.lock().status, &ev, action);
    if action != GameEventAction::Off {
        let _ = ev_tx.send(AcceptedGameEvent {
            note: bookmark_note(&ev, &settings),
            event: ev,
            action,
            new_clip,
            received_at: now,
        });
        on_wake();
    }
    respond_game_event(
        req,
        origin,
        202,
        &format!(r#"{{"accepted":true,"action":"{}"}}"#, action_label(action)),
    );
}

fn spawn_ipc_server(
    state: Arc<Mutex<SharedState>>,
    buffer: ReplayBuffer,
    cmd_tx: crossbeam_channel::Sender<DaemonCommand>,
    ev_tx: crossbeam_channel::Sender<AcceptedGameEvent>,
    ipc_token: String,
    shutdown: Arc<AtomicBool>,
    on_wake: Arc<dyn Fn() + Send + Sync>,
) -> Option<Arc<Server>> {
    let server = match Server::http(DAEMON_IPC_ADDR) {
        Ok(s) => Arc::new(s),
        Err(e) => {
            error!("failed binding daemon IPC server on {DAEMON_IPC_ADDR}: {e}");
            return None;
        }
    };
    let server_thread = server.clone();
    std::thread::spawn(move || {
        info!("daemon IPC listening on http://{DAEMON_IPC_ADDR}");

        let json_header = Header::from_bytes(&b"Content-Type"[..], &b"application/json"[..]).unwrap();
        let mut game_gate = GameEventGate::new();

        while !shutdown.load(Ordering::Relaxed) {
            // Blocking recv (0 wakeups/sec when idle); Shutdown calls server.unblock().
            let Ok(mut req) = server_thread.recv() else {
                break;
            };
            if shutdown.load(Ordering::Relaxed) {
                break;
            }

            let url = req.url().to_string();
            let path = url.split('?').next().unwrap_or_default();
            match ipc_gate(path, req.headers()) {
                IpcGate::Local => {}
                IpcGate::GameEvents(origin) => {
                    handle_game_event(req, &origin, &mut game_gate, &state, &buffer, &ev_tx, &*on_wake);
                    continue;
                }
                IpcGate::Forbidden => {
                    if path == GAME_EVENTS_PATH {
                        let host = header_value(req.headers(), "Host");
                        let origin = origin_header(req.headers());
                        let referer = header_value(req.headers(), "Referer");
                        let ua = header_value(req.headers(), "User-Agent");
                        warn!(
                            "rejected {GAME_EVENTS_PATH} request (method={}, host={host:?}, origin={origin:?}, referer={referer:?}, ua={ua:?})",
                            req.method()
                        );
                    }
                    let _ = req.respond(Response::from_string("forbidden").with_status_code(403));
                    continue;
                }
            }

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
                    let (mut st, tel) = {
                        let s = state.lock();
                        (s.status.clone(), s.capture_telemetry.clone())
                    };
                    st.buffer_seconds_filled = secs;
                    st.buffer_ram_mb = mb;
                    st.long_recording = long_rec.is_some();
                    st.long_recording_secs = long_rec.unwrap_or(0.0);
                    if let Some(t) = tel {
                        st.dropped_frames = t.dropped_frames.load(Ordering::Relaxed);
                        let avg_us = t.encoder_avg_us.load(Ordering::Relaxed);
                        st.encoder_avg_ms = (avg_us as f32 / 100.0).round() / 10.0;
                        st.capture_warning = t.warning.lock().clone();
                    }
                    let body = serde_json::to_string(&st).unwrap_or_else(|_| "{}".to_string());
                    let _ = req.respond(
                        Response::from_string(body).with_header(json_header.clone()),
                    );
                }
                (Method::Post, "/command") => {
                    let authed = has_valid_ipc_token(req.headers(), &ipc_token);
                    let mut raw = String::new();
                    let mut limited = std::io::Read::take(req.as_reader(), 8 * 1024);
                    let _ = std::io::Read::read_to_string(&mut limited, &mut raw);
                    match serde_json::from_str::<DaemonCommand>(&raw) {
                        Ok(cmd) => {
                            if command_requires_auth(&cmd) && !authed {
                                let _ = req.respond(
                                    Response::from_string(r#"{"error":"unauthorized"}"#)
                                        .with_status_code(401)
                                        .with_header(json_header.clone()),
                                );
                                continue;
                            }
                            let _ = cmd_tx.send(cmd);
                            on_wake();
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
    Some(server)
}

/// Saves the replay buffer as a clip on a worker thread, with the usual chime and toast.
/// `max_secs` shortens it below the configured replay length.
fn save_replay_clip(
    shared: &Arc<Mutex<SharedState>>,
    buffer: &ReplayBuffer,
    extras: ClipExtras,
    max_secs: Option<u32>,
) {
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
    let target_dur = max_secs.map_or(eff_cap.replay_duration_secs, |s| {
        s.min(eff_cap.replay_duration_secs)
    });
    if !buffer.has_ready_clip() {
        warn!("SaveClip requested, but replay buffer has no keyframe yet");
        if cfg.capture.show_clip_notification {
            show_overlay_toast(
                "Replay Buffer Starting".to_string(),
                "Try again in a moment once frames fill.".to_string(),
                cfg.capture.toast_position,
            );
        }
        return;
    }

    // Launch the live-morphing toast immediately (~10ms from keypress) before PCM snapshot + FFmpeg muxing
    let toast = if cfg.capture.show_clip_notification {
        let initial_dur = if target_dur >= 60 && target_dur % 60 == 0 {
            format!("{}m", target_dur / 60)
        } else {
            format!("{target_dur}s")
        };
        Some(show_progress_toast(
            "Saving Clip...".to_string(),
            format!("{game} · {initial_dur}"),
            cfg.capture.toast_position,
        ))
    } else {
        None
    };

    let buf_c = buffer.clone();
    let shared_c = shared.clone();
    std::thread::spawn(move || {
        let Some(snapshot) = buf_c.snapshot(target_dur) else {
            if let Some(t) = toast {
                t.finish_error(
                    "Replay Buffer Starting".to_string(),
                    "Try again in a moment once frames fill.".to_string(),
                );
            }
            return;
        };

        let dur_secs = snapshot.duration_secs.round().max(1.0) as u32;
        let dur_label = if dur_secs >= 60 && dur_secs % 60 == 0 {
            format!("{}m", dur_secs / 60)
        } else if dur_secs >= 60 {
            format!("{}m {}s", dur_secs / 60, dur_secs % 60)
        } else {
            format!("{dur_secs}s")
        };
        let subtitle = format!("{game} · {dur_label}");

        match save_snapshot_to_clip(
            snapshot,
            &cfg,
            &game,
            &proc_name,
            w,
            h,
            eff_cap.fps,
            active_codec,
            extras.clip_type_override.as_deref().unwrap_or("clip"),
            &extras,
        ) {
            Ok(rec) => {
                {
                    let mut s = shared_c.lock();
                    s.status.last_clip_id = Some(rec.id);
                    s.status.last_clip_at = Some(rec.created_at);
                    s.status.last_error = None;
                }
                if extras.play_sound.unwrap_or(true) && cfg.capture.save_sound {
                    play_clip_saved_chime(
                        cfg.capture.save_sound_volume,
                        cfg.capture.save_sound_custom_path.as_deref(),
                    );
                }
                if let Some(t) = toast {
                    t.finish_saved("Clip Saved".to_string(), subtitle);
                }
            }
            Err(e) => {
                error!("failed saving clip: {e}");
                shared_c.lock().status.last_error = Some(e.to_string());
                if let Some(t) = toast {
                    t.finish_error(
                        "Clip Save Failed".to_string(),
                        "Check storage space or Clippy logs.".to_string(),
                    );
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
            daemon_version: Some(env!("CARGO_PKG_VERSION").to_string()),
            mic_muted: config.audio.mic_muted,
            ..Default::default()
        },
        capture_telemetry: None,
        active_hwnd: None,
        output_width: config.capture.resolution.dimensions().map(|d| d.0).unwrap_or(1920),
        output_height: config.capture.resolution.dimensions().map(|d| d.1).unwrap_or(1080),
        active_codec: config.capture.codec,
    }));

    #[cfg(windows)]
    let main_wake = win_sync::WinEvent::new_auto().map(Arc::new);
    #[cfg(windows)]
    let wake_fn: Arc<dyn Fn() + Send + Sync> = {
        let ev = main_wake.clone();
        Arc::new(move || {
            if let Some(ref e) = ev {
                e.signal();
            }
        })
    };
    #[cfg(not(windows))]
    let wake_fn: Arc<dyn Fn() + Send + Sync> = Arc::new(|| {});

    let ipc_token = AppConfig::read_or_create_ipc_token();
    let (cmd_tx, cmd_rx) = unbounded::<DaemonCommand>();
    let (hk_tx, hk_rx) = unbounded::<HotkeyAction>();
    let (tray_tx, tray_rx) = unbounded::<TrayAction>();
    let (ev_tx, ev_rx) = unbounded::<AcceptedGameEvent>();

    let ipc_server = spawn_ipc_server(
        shared.clone(),
        buffer.clone(),
        cmd_tx.clone(),
        ev_tx,
        ipc_token,
        shutdown.clone(),
        wake_fn.clone(),
    );

    let mut hk_stop = Arc::new(AtomicBool::new(false));
    let mut hk_handle =
        spawn_hotkey_thread(config.hotkeys.clone(), hk_tx.clone(), hk_stop.clone(), wake_fn.clone());
    let mut gp_handle = spawn_gamepad_thread(
        config.hotkeys.controller_save_clip.clone(),
        hk_tx.clone(),
        hk_stop.clone(),
        wake_fn.clone(),
    );
    let _tray = create_tray(tray_tx, wake_fn.clone());
    let discord_rpc = DiscordRpcHandle::spawn();
    let mut last_discord_presence: Option<(bool, Option<String>, Option<String>, Option<u32>, bool)> =
        None;
    let mut sync_discord =
        |enabled: bool, game: Option<&str>, proc: Option<&str>, pid: Option<u32>, paused: bool| {
            let key = (
                enabled,
                game.map(String::from),
                proc.map(String::from),
                pid,
                paused,
            );
            if last_discord_presence.as_ref() != Some(&key) {
                discord_rpc.update(enabled, game, proc, pid, paused);
                last_discord_presence = Some(key);
            }
        };
    let mut voice_trigger: Option<VoiceTriggerHandle> = if config.capture.voice_clip_enabled {
        let tx_v = cmd_tx.clone();
        let w_v = wake_fn.clone();
        Some(start_voice_trigger(
            &config.capture.voice_clip_phrase,
            mic_muted.clone(),
            move || {
                let _ = tx_v.send(DaemonCommand::SaveClip);
                w_v();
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
    let mut last_save_clip = Instant::now() - Duration::from_secs(10);
    let mut pending_event_clip: Option<PendingEventClip> = None;

    info!(
        "Clippy daemon started ({} @ {}fps / {}s replay buffer ready)",
        config.capture.resolution.label(),
        config.capture.fps,
        config.capture.replay_duration_secs
    );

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
                    // Debounce rapid hotkey presses (1.5s) so hammering F8 doesn't queue redundant muxes
                    if last_save_clip.elapsed() < Duration::from_millis(1500) {
                        continue;
                    }
                    last_save_clip = Instant::now();
                    save_replay_clip(&shared, &buffer, ClipExtras::default(), None);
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
                                    let shot_id = Uuid::new_v4().to_string();
                                    let short_id = shot_id.split('-').next().unwrap_or("shot");
                                    let out_dir = cfg.screenshots_output_dir(&game);
                                    let out_png = out_dir.join(format!("{safe}_{stamp}_{short_id}.png"));
                                    if let Err(e) =
                                        save_bgra_png(&out_png, frame.width, frame.height, &frame.bgra)
                                    {
                                        error!("failed writing screenshot PNG: {e}");
                                        return;
                                    }
                                    let size = std::fs::metadata(&out_png)
                                        .map(|m| m.len())
                                        .unwrap_or(0);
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
                        sync_discord(
                            s.config.discord_rich_presence,
                            s.status.active_game.as_deref(),
                            s.status.active_process.as_deref(),
                            current_target_pid,
                            next,
                        );
                    }
                    if let Some(ref v) = voice_trigger {
                        v.set_suspended(next || active_capture.is_none());
                    }
                    info!("recording paused = {next}");
                }
                DaemonCommand::ToggleMicMute => {
                    let next = !mic_muted.load(Ordering::Relaxed);
                    mic_muted.store(next, Ordering::Relaxed);
                    shared.lock().status.mic_muted = next;
                    if let Some(ref v) = voice_trigger {
                        v.notify_state_change();
                    }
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
                        let video_format_changed = oc.resolution != nc.resolution
                            || oc.fps != nc.fps
                            || oc.bitrate_kbps != nc.bitrate_kbps
                            || oc.codec != nc.codec
                            || oc.capture_cursor != nc.capture_cursor
                            || oc.capture_mode != nc.capture_mode
                            || oc.display_id != nc.display_id
                            || oc.hdr_tone_mapping != nc.hdr_tone_mapping
                            || oc.only_capture_games != nc.only_capture_games;
                        let capture_changed = video_format_changed
                            || oc.full_session_recording != nc.full_session_recording;
                        let audio_changed = serde_json::to_string(&old_cfg.audio).ok()
                            != serde_json::to_string(&new_cfg.audio).ok();
                        let games_changed = serde_json::to_string(&old_cfg.games).ok()
                            != serde_json::to_string(&new_cfg.games).ok();

                        buffer.set_duration_secs(new_cfg.capture.replay_duration_secs);
                        mic_muted.store(new_cfg.audio.mic_muted, Ordering::Relaxed);
                        if let Some(ref v) = voice_trigger {
                            v.notify_state_change();
                        }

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
                            let w_v = wake_fn.clone();
                            let vh = start_voice_trigger(
                                &want_phrase,
                                mic_muted.clone(),
                                move || {
                                    let _ = tx_v.send(DaemonCommand::SaveClip);
                                    w_v();
                                },
                            );
                            vh.set_suspended(paused.load(Ordering::Relaxed) || active_capture.is_none());
                            voice_trigger = Some(vh);
                        }

                        if hotkeys_changed {
                            hk_stop.store(true, Ordering::Relaxed);
                            hk_handle.stop();
                            let _ = gp_handle.join();
                            hk_stop = Arc::new(AtomicBool::new(false));
                            hk_handle = spawn_hotkey_thread(
                                new_cfg.hotkeys.clone(),
                                hk_tx.clone(),
                                hk_stop.clone(),
                                wake_fn.clone(),
                            );
                            gp_handle = spawn_gamepad_thread(
                                new_cfg.hotkeys.controller_save_clip.clone(),
                                hk_tx.clone(),
                                hk_stop.clone(),
                                wake_fn.clone(),
                            );
                        }

                        {
                            let mut s = shared.lock();
                            s.config = new_cfg;
                            sync_discord(
                                s.config.discord_rich_presence,
                                s.status.active_game.as_deref(),
                                s.status.active_process.as_deref(),
                                current_target_pid,
                                s.status.paused,
                            );
                        }

                        // Restart ONLY the subsystem that actually changed so tweaking audio or game lists
                        // does not needlessly wipe the in-memory video replay buffer.
                        if video_format_changed {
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
                            shared.lock().capture_telemetry = None;
                            if let Some(a) = active_audio.take() {
                                a.stop();
                            }
                            buffer.clear();
                            current_wgc_target = None;
                            last_scan = Instant::now() - Duration::from_secs(10);
                            info!("reloaded Clippy config (restarting video+audio pipeline)");
                        } else if audio_changed {
                            if let Some(a) = active_audio.take() {
                                a.stop();
                            }
                            last_scan = Instant::now() - Duration::from_secs(10);
                            info!("reloaded Clippy config (restarting audio only, video buffer preserved)");
                        } else if capture_changed || games_changed {
                            last_scan = Instant::now() - Duration::from_secs(10);
                            info!("reloaded Clippy config (rescanning game state, buffer preserved)");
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

        while let Ok(accepted) = ev_rx.try_recv() {
            let settings = shared.lock().config.clone();
            let ts_us = accepted.received_at.saturating_duration_since(epoch).as_micros() as i64
                - accepted.event.ago_ms as i64 * 1000;
            buffer.add_bookmark_with(ts_us, accepted.event.kind, &accepted.note);
            match accepted.action {
                GameEventAction::Clip => {
                    let now = Instant::now();
                    let delay = clip_delay(&settings.game_events);
                    match (pending_event_clip.as_mut(), accepted.new_clip) {
                        (Some(p), false) => p.join(accepted.event, now, delay),
                        // The clip it would have joined is already saved; the bookmark stands.
                        (None, false) => {}
                        (_, true) => {
                            if let Some(prev) = pending_event_clip.take() {
                                save_replay_clip(
                                    &shared,
                                    &buffer,
                                    clip_extras(&prev.events, &settings.game_events),
                                    prev.clip_secs(),
                                );
                            }
                            pending_event_clip =
                                Some(PendingEventClip::new(accepted.event, now, delay));
                        }
                    }
                }
                GameEventAction::Bookmark if settings.game_events.toast_on_bookmark => {
                    show_overlay_toast(
                        "Event Bookmarked".to_string(),
                        accepted.event.label,
                        settings.capture.toast_position,
                    );
                }
                _ => {}
            }
        }
        if pending_event_clip
            .as_ref()
            .is_some_and(|p| Instant::now() >= p.deadline)
        {
            if let Some(p) = pending_event_clip.take() {
                let settings = shared.lock().config.game_events.clone();
                save_replay_clip(
                    &shared,
                    &buffer,
                    clip_extras(&p.events, &settings),
                    p.clip_secs(),
                );
            }
        }

        // Auto-recover if the capture thread detected GPU device-lost, mid-session HDR toggle, or Native resize
        if active_capture
            .as_ref()
            .map(|c| c.needs_restart())
            .unwrap_or(false)
        {
            if let Some(c) = active_capture.take() {
                c.stop();
            }
            shared.lock().capture_telemetry = None;
            current_wgc_target = None;
            last_scan = Instant::now() - Duration::from_secs(10);
            info!("restarting WGC capture after device/HDR/resolution change");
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
            shared.lock().active_hwnd = current_sticky_game_hwnd;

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
                        if !target_changed
                            && prev_auto
                                .as_ref()
                                .is_some_and(|s| s.game_name == game_name && s.process_name == proc_name)
                        {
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
                    shared.lock().capture_telemetry = None;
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
                            let tel_arc = handle.telemetry.clone();
                            let mut s = shared.lock();
                            s.output_width = out_w;
                            s.output_height = out_h;
                            s.active_codec = out_codec;
                            s.capture_telemetry = Some(tel_arc);
                            s.status.capturing = true;
                            s.status.encoder_name = handle.encoder_name.clone();
                            s.status.hdr_active = handle.hdr_active;
                            s.status.active_game = Some(game_name.clone());
                            s.status.active_process = Some(proc_name.clone());
                            s.status.active_comms_pid = comms_pid;
                            s.status.last_error = None;
                            sync_discord(
                                s.config.discord_rich_presence,
                                if is_game_running { Some(&game_name) } else { None },
                                if is_game_running { Some(&proc_name) } else { None },
                                if is_game_running { target_pid } else { None },
                                s.status.paused,
                            );
                            if let Some(ref v) = voice_trigger {
                                v.set_suspended(s.status.paused);
                            }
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
                    sync_discord(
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
                    } else if (!is_game_running || !cfg.capture.full_session_recording)
                        && auto_session.is_some()
                    {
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
                    } else if auto_session
                        .as_ref()
                        .is_some_and(|s| is_game_running && (s.game_name != game_name || s.process_name != proc_name))
                    {
                        // Switched straight from Game A to Game B: save Game A and open a clean Part 1 for Game B
                        if let Some(old_sess) = auto_session.take() {
                            let next_meta = build_disk_meta(
                                &game_name,
                                &proc_name,
                                out_w,
                                out_h,
                                eff_cap.fps,
                                out_codec,
                                None,
                            );
                            if let Some(finalized) = buffer.rotate_disk_recording(next_meta) {
                                if finalized.duration_secs >= 2.0 {
                                    let _ = spawn_disk_session_save(
                                        finalized,
                                        cfg.clone(),
                                        Some(old_sess.part),
                                        true,
                                        shared.clone(),
                                    );
                                } else {
                                    let _ = std::fs::remove_dir_all(&finalized.dir);
                                }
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
                            info!("switched full-session auto-recording to {game_name}");
                        }
                    } else if let Some(ref mut sess) = auto_session {
                        // Auto-split when an interval is configured (0 = never split, record 1 continuous file)
                        if cfg.capture.full_session_split_mins > 0 {
                            let split_secs = (cfg.capture.full_session_split_mins as f64) * 60.0;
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
                    shared.lock().capture_telemetry = None;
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
                sync_discord(
                    s.config.discord_rich_presence,
                    None,
                    None,
                    None,
                    s.status.paused,
                );
                if let Some(ref v) = voice_trigger {
                    v.set_suspended(true);
                }
            }
        }

        if !shutdown.load(Ordering::Relaxed) {
            let now = Instant::now();
            let next_scan_ms = Duration::from_secs(2)
                .saturating_sub(last_scan.elapsed())
                .as_millis() as u32;
            let mut wait_ms = if active_capture.is_some() {
                next_scan_ms.min(500)
            } else {
                next_scan_ms
            };
            if let Some(ref p) = pending_event_clip {
                let rem = p.deadline.saturating_duration_since(now).as_millis() as u32;
                wait_ms = wait_ms.min(rem);
            }
            if wait_ms > 0 {
                #[cfg(windows)]
                if let Some(ref ev) = main_wake {
                    ev.wait_for_messages(wait_ms);
                } else {
                    std::thread::sleep(Duration::from_millis(wait_ms.min(50) as u64));
                }
                #[cfg(not(windows))]
                std::thread::sleep(Duration::from_millis(wait_ms.min(50) as u64));
            }
        }
    }

    if let Some(srv) = ipc_server {
        srv.unblock();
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
    hk_handle.stop();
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

    fn header(k: &str, v: &str) -> Header {
        Header::from_bytes(k.as_bytes(), v.as_bytes()).unwrap()
    }

    #[test]
    fn blocks_browser_csrf_and_dns_rebinding_headers() {
        let local_host = header("Host", "127.0.0.1:47821");
        assert_eq!(ipc_gate("/command", std::slice::from_ref(&local_host)), IpcGate::Local);

        let origin = header("Origin", "https://evil.example");
        assert_eq!(ipc_gate("/command", &[local_host, origin]), IpcGate::Forbidden);

        let rebind_host = header("Host", "evil.example:47821");
        assert_eq!(ipc_gate("/status", &[rebind_host]), IpcGate::Forbidden);
    }

    #[test]
    fn cfx_nui_origin_only_unlocks_game_events_route() {
        let host = header("Host", "127.0.0.1:47821");
        let cfx = header("Origin", "https://cfx-nui-clippy_fivem");

        assert_eq!(ipc_gate("/command", &[host.clone(), cfx.clone()]), IpcGate::Forbidden);
        assert_eq!(ipc_gate("/status", &[host.clone(), cfx.clone()]), IpcGate::Forbidden);
        assert_eq!(
            ipc_gate(GAME_EVENTS_PATH, &[host.clone(), cfx.clone()]),
            IpcGate::GameEvents("https://cfx-nui-clippy_fivem".into())
        );

        assert_eq!(ipc_gate(GAME_EVENTS_PATH, std::slice::from_ref(&host)), IpcGate::Forbidden);
        assert_eq!(ipc_gate(GAME_EVENTS_PATH, std::slice::from_ref(&cfx)), IpcGate::Forbidden);
        for bad in ["https://evil.example", "http://cfx-nui-x", "https://cfx-nui-x.evil.com", "null"] {
            assert_eq!(
                ipc_gate(GAME_EVENTS_PATH, &[host.clone(), header("Origin", bad)]),
                IpcGate::Forbidden,
                "{bad}"
            );
        }
        let null_origin = header("Origin", "null");
        let cfx_ua = header("User-Agent", "Mozilla/5.0 Chrome/103.0 CitizenFX/1");
        let chrome_ua = header("User-Agent", "Mozilla/5.0 Chrome/130.0 Safari/537.36");
        assert_eq!(
            ipc_gate(GAME_EVENTS_PATH, &[host.clone(), null_origin.clone(), cfx_ua.clone()]),
            IpcGate::GameEvents("null".into())
        );
        assert_eq!(
            ipc_gate("/command", &[host.clone(), null_origin.clone(), cfx_ua]),
            IpcGate::Forbidden
        );
        assert_eq!(
            ipc_gate(GAME_EVENTS_PATH, &[host.clone(), null_origin, chrome_ua]),
            IpcGate::Forbidden
        );
        let rebind = header("Host", "evil.example:47821");
        assert_eq!(ipc_gate(GAME_EVENTS_PATH, &[rebind, cfx]), IpcGate::Forbidden);
    }
}
