pub mod audio_devices;
pub mod config;
pub mod db;
pub mod game_icons;
pub mod hardware;
pub mod hotkeys;
pub mod installed_games;
pub mod ipc;
pub mod logging;
pub mod media;
pub mod project;
pub mod storage;
pub mod subtitles;

pub use audio_devices::{AudioDevice, AudioDeviceKind, RunningApp};
pub use config::{
    AccessibilitySettings, AppConfig, AudioSettings, CaptureMode, CaptureSettings, Codec,
    GameOverride, HotkeySettings, HotkeyTriggerMode, QualityPreset, Resolution, ResourceEstimate,
    StorageSettings,
};
pub use db::{AudioTrackKind, AudioTrackMeta, ClipEdits, ClipRecord, ClippyDb, ScreenshotRecord};
pub use hardware::{probe_hardware_capabilities, HardwareCapabilities};
pub use installed_games::{discover_installed_games, InstalledGame};
pub use ipc::{DaemonCommand, DaemonStatus, DAEMON_IPC_ADDR};
pub use media::{AspectRatio, ExportOptions, ExportResult, ExportTargetSize};
pub use project::{
    AudioMasteringSettings, ClipTrackMix, CropKeyframe, LocalMediaProbe, ProjectAspect,
    ProjectDocument, ProjectExportOptions, ProjectRecord, TimelineAudioClip, TimelineClip,
    TimelineOverlay, TransitionKind,
};
pub use storage::{list_displays, DisplayInfo, DriveInfo};
pub use subtitles::{
    get_whisper_status, transcribe_clip_subtitles, SubtitleExportPayload, SubtitleStyle,
    SubtitleWord, WhisperStatus,
};
