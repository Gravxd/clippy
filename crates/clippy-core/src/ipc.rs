use serde::{Deserialize, Serialize};

pub const DAEMON_IPC_ADDR: &str = "127.0.0.1:47821";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum CaptureTargetOverride {
    #[default]
    Auto,
    FullScreen {
        #[serde(default)]
        display_id: Option<String>,
        #[serde(default)]
        label: Option<String>,
    },
    Window {
        hwnd: isize,
        title: String,
        process_name: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DaemonStatus {
    pub running: bool,
    pub capturing: bool,
    pub paused: bool,
    #[serde(default)]
    pub long_recording: bool,
    #[serde(default)]
    pub long_recording_secs: f64,
    pub mic_muted: bool,
    pub active_game: Option<String>,
    pub active_process: Option<String>,
    pub active_comms_pid: Option<u32>,
    #[serde(default)]
    pub capture_override: CaptureTargetOverride,
    pub buffer_seconds_filled: f64,
    pub buffer_ram_mb: f64,
    pub encoder_name: String,
    #[serde(default)]
    pub hdr_active: bool,
    pub last_clip_id: Option<String>,
    pub last_clip_at: Option<String>,
    #[serde(default)]
    pub last_screenshot_id: Option<String>,
    pub last_error: Option<String>,
}

impl Default for DaemonStatus {
    fn default() -> Self {
        Self {
            running: false,
            capturing: false,
            paused: false,
            long_recording: false,
            long_recording_secs: 0.0,
            mic_muted: false,
            active_game: None,
            active_process: None,
            active_comms_pid: None,
            capture_override: CaptureTargetOverride::Auto,
            buffer_seconds_filled: 0.0,
            buffer_ram_mb: 0.0,
            encoder_name: "Offline".to_string(),
            hdr_active: false,
            last_clip_id: None,
            last_clip_at: None,
            last_screenshot_id: None,
            last_error: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum DaemonCommand {
    SaveClip,
    TakeScreenshot,
    ToggleLongRecording,
    TogglePause,
    ToggleMicMute,
    AddBookmark,
    SetCaptureOverride { target: CaptureTargetOverride },
    ReloadConfig,
    Shutdown,
}
