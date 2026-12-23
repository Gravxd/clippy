use anyhow::{Context, Result};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Resolution {
    P720,
    P1080,
    P1440,
    P2160,
    Native,
}

impl Resolution {
    pub fn dimensions(self) -> Option<(u32, u32)> {
        match self {
            Resolution::P720 => Some((1280, 720)),
            Resolution::P1080 => Some((1920, 1080)),
            Resolution::P1440 => Some((2560, 1440)),
            Resolution::P2160 => Some((3840, 2160)),
            Resolution::Native => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Resolution::P720 => "720p",
            Resolution::P1080 => "1080p",
            Resolution::P1440 => "1440p",
            Resolution::P2160 => "4K (2160p)",
            Resolution::Native => "Native",
        }
    }

    pub fn rank(self) -> u32 {
        match self {
            Resolution::P720 => 720,
            Resolution::P1080 => 1080,
            Resolution::P1440 => 1440,
            Resolution::P2160 => 2160,
            Resolution::Native => 10_000,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Codec {
    H264,
    Hevc,
    Av1,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CaptureMode {
    ActiveGame,
    PrimaryMonitor,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum QualityPreset {
    Compact,
    Balanced,
    High,
    Custom,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaptureSettings {
    pub preset: QualityPreset,
    pub resolution: Resolution,
    pub fps: u32,
    pub replay_duration_secs: u32,
    pub bitrate_kbps: u32,
    pub codec: Codec,
    pub capture_cursor: bool,
    pub auto_record_games: bool,
    pub capture_mode: CaptureMode,
    #[serde(default)]
    pub capture_mode_migrated: bool,
    pub save_sound: bool,
    #[serde(default = "default_sound_volume")]
    pub save_sound_volume: f32,
    #[serde(default)]
    pub save_sound_custom_path: Option<String>,
    #[serde(default)]
    pub save_sound_custom_name: Option<String>,
    #[serde(default = "default_true")]
    pub show_clip_notification: bool,
    #[serde(default)]
    pub toast_position: ToastPosition,
    #[serde(default)]
    pub show_recording_indicator: bool,
    #[serde(default)]
    pub display_id: Option<String>,
    #[serde(default = "default_true")]
    pub hdr_tone_mapping: bool,
    #[serde(default)]
    pub only_capture_games: bool,
    #[serde(default)]
    pub full_session_recording: bool,
    #[serde(default = "default_full_session_split_mins")]
    pub full_session_split_mins: u32,
    #[serde(default)]
    pub voice_clip_enabled: bool,
    #[serde(default = "default_voice_clip_phrase")]
    pub voice_clip_phrase: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ToastPosition {
    TopRight,
    BottomRight,
    TopLeft,
    BottomLeft,
}

impl Default for ToastPosition {
    fn default() -> Self {
        ToastPosition::TopRight
    }
}

fn default_true() -> bool {
    true
}

fn default_sound_volume() -> f32 {
    0.8
}

fn default_noise_gate_db() -> f32 {
    -42.0
}

fn default_full_session_split_mins() -> u32 {
    15
}

fn default_voice_clip_phrase() -> String {
    "clippy clip that".to_string()
}

impl Default for CaptureSettings {
    fn default() -> Self {
        Self {
            preset: QualityPreset::Balanced,
            resolution: Resolution::P1080,
            fps: 60,
            replay_duration_secs: 30,
            bitrate_kbps: 16_000,
            codec: Codec::H264,
            capture_cursor: true,
            auto_record_games: true,
            capture_mode: CaptureMode::ActiveGame,
            capture_mode_migrated: true,
            save_sound: true,
            save_sound_volume: 0.8,
            save_sound_custom_path: None,
            save_sound_custom_name: None,
            show_clip_notification: true,
            toast_position: ToastPosition::TopRight,
            show_recording_indicator: false,
            display_id: None,
            hdr_tone_mapping: true,
            only_capture_games: false,
            full_session_recording: false,
            full_session_split_mins: 15,
            voice_clip_enabled: false,
            voice_clip_phrase: default_voice_clip_phrase(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioSettings {
    pub capture_game_track: bool,
    pub capture_comms_track: bool,
    pub comms_apps: Vec<String>,
    pub capture_mic_track: bool,
    pub output_device_id: Option<String>,
    pub mic_device_id: Option<String>,
    #[serde(default)]
    pub output_device_ids: Vec<String>,
    #[serde(default)]
    pub input_device_ids: Vec<String>,
    #[serde(default)]
    pub device_gains: HashMap<String, f32>,
    #[serde(default)]
    pub game_audio_only: bool,
    #[serde(default)]
    pub excluded_apps: Vec<String>,
    pub game_gain: f32,
    pub comms_gain: f32,
    pub mic_gain: f32,
    pub mic_muted: bool,
    #[serde(default)]
    pub mic_noise_gate: bool,
    #[serde(default = "default_noise_gate_db")]
    pub mic_noise_gate_db: f32,
    #[serde(default)]
    pub mic_push_to_talk_key: String,
}

impl Default for AudioSettings {
    fn default() -> Self {
        Self {
            capture_game_track: true,
            capture_comms_track: false,
            comms_apps: Vec::new(),
            capture_mic_track: true,
            output_device_id: None,
            mic_device_id: None,
            output_device_ids: Vec::new(),
            input_device_ids: Vec::new(),
            device_gains: HashMap::new(),
            game_audio_only: false,
            excluded_apps: Vec::new(),
            game_gain: 1.0,
            comms_gain: 1.0,
            mic_gain: 1.0,
            mic_muted: false,
            mic_noise_gate: false,
            mic_noise_gate_db: -42.0,
            mic_push_to_talk_key: String::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum HotkeyTriggerMode {
    Tap,
    Hold,
}

impl Default for HotkeyTriggerMode {
    fn default() -> Self {
        HotkeyTriggerMode::Hold
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HotkeySettings {
    pub save_clip: String,
    #[serde(default)]
    pub save_clip_extra: Vec<String>,
    pub toggle_mic_mute: String,
    pub bookmark_moment: String,
    #[serde(default)]
    pub long_recording: String,
    #[serde(default)]
    pub long_recording_mode: HotkeyTriggerMode,
    #[serde(default)]
    pub take_screenshot: String,
    #[serde(default)]
    pub controller_save_clip: String,
}

impl Default for HotkeySettings {
    fn default() -> Self {
        Self {
            save_clip: "F12".to_string(),
            save_clip_extra: Vec::new(),
            toggle_mic_mute: String::new(),
            bookmark_moment: String::new(),
            long_recording: String::new(),
            long_recording_mode: HotkeyTriggerMode::Hold,
            take_screenshot: String::new(),
            controller_save_clip: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StorageSettings {
    pub clips_dir: PathBuf,
    pub organize_by_game: bool,
    pub max_storage_gb: Option<u64>,
}

impl Default for StorageSettings {
    fn default() -> Self {
        let clips_dir = directories::UserDirs::new()
            .and_then(|u| u.video_dir().map(|v| v.join("Clippy")))
            .unwrap_or_else(|| PathBuf::from(r"C:\Clips\Clippy"));
        Self {
            clips_dir,
            organize_by_game: true,
            max_storage_gb: Some(50),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameOverride {
    pub process_name: String,
    pub display_name: String,
    pub resolution: Resolution,
    pub fps: u32,
    pub replay_duration_secs: u32,
    pub bitrate_kbps: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameSettings {
    pub ignored_executables: Vec<String>,
    pub custom_game_executables: Vec<String>,
    #[serde(default)]
    pub overrides: Vec<GameOverride>,
}

impl Default for GameSettings {
    fn default() -> Self {
        Self {
            ignored_executables: vec![
                "chrome.exe".to_string(),
                "msedge.exe".to_string(),
                "firefox.exe".to_string(),
                "brave.exe".to_string(),
                "opera.exe".to_string(),
                "Discord.exe".to_string(),
                "DiscordPTB.exe".to_string(),
                "DiscordCanary.exe".to_string(),
                "Code.exe".to_string(),
                "explorer.exe".to_string(),
                "Spotify.exe".to_string(),
                "clippy-ui.exe".to_string(),
                "clippy-background.exe".to_string(),
                "clippy-daemon.exe".to_string(),
                "T3 Code.exe".to_string(),
                "T3 Code (Beta).exe".to_string(),
                "t3-code.exe".to_string(),
                "WindowsTerminal.exe".to_string(),
                "cmd.exe".to_string(),
                "powershell.exe".to_string(),
                "pwsh.exe".to_string(),
                "Taskmgr.exe".to_string(),
                "ApplicationFrameHost.exe".to_string(),
                "SearchHost.exe".to_string(),
                "ShellExperienceHost.exe".to_string(),
                "TextInputHost.exe".to_string(),
                "msedgewebview2.exe".to_string(),
                "steamwebhelper.exe".to_string(),
                "EpicGamesLauncher.exe".to_string(),
                "Medal.exe".to_string(),
            ],
            custom_game_executables: Vec::new(),
            overrides: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResourceEstimate {
    pub ram_buffer_mb: f64,
    pub clip_file_mb: f64,
    pub audio_tracks: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccessibilitySettings {
    pub reduced_motion: bool,
    pub high_contrast: bool,
    pub text_scale: String,
}

impl Default for AccessibilitySettings {
    fn default() -> Self {
        Self {
            reduced_motion: false,
            high_contrast: false,
            text_scale: "100".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub wizard_completed: bool,
    pub launch_on_startup: bool,
    #[serde(default = "default_true")]
    pub start_minimized: bool,
    pub minimize_to_tray: bool,
    #[serde(default = "default_true")]
    pub discord_rich_presence: bool,
    #[serde(default = "default_true")]
    pub auto_check_updates: bool,
    #[serde(default = "default_true")]
    pub export_watermark: bool,
    #[serde(default)]
    pub accessibility: AccessibilitySettings,
    pub capture: CaptureSettings,
    pub audio: AudioSettings,
    pub hotkeys: HotkeySettings,
    pub storage: StorageSettings,
    pub games: GameSettings,
    #[serde(default)]
    pub game_events: GameEventSettings,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum GameEventAction {
    Off,
    Bookmark,
    Clip,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ServerFilterMode {
    #[default]
    AllowAll,
    AllowList,
    BlockList,
}

/// Rules for events posted by in-game integrations (e.g. the clippy_fivem resource).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct GameEventSettings {
    pub enabled: bool,
    pub rules: BTreeMap<String, GameEventAction>,
    pub custom_default: GameEventAction,
    pub clip_delay_secs: u32,
    pub clip_cooldown_secs: u32,
    pub max_event_clips_per_hour: u32,
    pub rename_clips: bool,
    pub add_tags: bool,
    pub play_sound: bool,
    pub store_context_notes: bool,
    pub store_player_names: bool,
    pub toast_on_bookmark: bool,
    pub server_filter: ServerFilterMode,
    pub servers: Vec<String>,
}

impl Default for GameEventSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            rules: BTreeMap::from([
                ("kill".to_string(), GameEventAction::Clip),
                ("death".to_string(), GameEventAction::Clip),
            ]),
            custom_default: GameEventAction::Bookmark,
            clip_delay_secs: 4,
            clip_cooldown_secs: 20,
            max_event_clips_per_hour: 120,
            rename_clips: true,
            add_tags: false,
            play_sound: true,
            store_context_notes: true,
            store_player_names: false,
            toast_on_bookmark: false,
            server_filter: ServerFilterMode::AllowAll,
            servers: Vec::new(),
        }
    }
}

impl GameEventSettings {
    pub fn action_for(&self, event: &str) -> GameEventAction {
        let key = match event {
            "downed" => "death",
            "headshot" => "kill",
            other => other,
        };
        self.rules
            .get(key)
            .copied()
            .unwrap_or(self.custom_default)
    }

    /// Matches a server by endpoint first, then by name (case-insensitive),
    /// including combined `"Name (endpoint)"` entries stored by the UI.
    pub fn server_allowed(&self, name: &str, endpoint: &str) -> bool {
        let listed = self.servers.iter().map(|s| s.trim()).any(|s| {
            if s.is_empty() {
                return false;
            }
            if (!endpoint.is_empty() && s.eq_ignore_ascii_case(endpoint))
                || (!name.is_empty() && s.eq_ignore_ascii_case(name))
            {
                return true;
            }
            if let Some(open) = s.rfind('(') {
                if s.ends_with(')') {
                    let stored_name = s[..open].trim();
                    let stored_end = s[open + 1..s.len() - 1].trim();
                    return (!endpoint.is_empty()
                        && !stored_end.is_empty()
                        && stored_end.eq_ignore_ascii_case(endpoint))
                        || (!name.is_empty()
                            && !stored_name.is_empty()
                            && stored_name.eq_ignore_ascii_case(name));
                }
            }
            false
        });
        match self.server_filter {
            ServerFilterMode::AllowAll => true,
            ServerFilterMode::AllowList => listed,
            ServerFilterMode::BlockList => !listed,
        }
    }
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            wizard_completed: false,
            launch_on_startup: true,
            start_minimized: true,
            minimize_to_tray: true,
            discord_rich_presence: true,
            auto_check_updates: true,
            export_watermark: true,
            accessibility: AccessibilitySettings::default(),
            capture: CaptureSettings::default(),
            audio: AudioSettings::default(),
            hotkeys: HotkeySettings::default(),
            storage: StorageSettings::default(),
            games: GameSettings::default(),
            game_events: GameEventSettings::default(),
        }
    }
}

impl AppConfig {
    pub fn app_data_dir() -> PathBuf {
        ProjectDirs::from("gg", "Clippy", "Clippy")
            .map(|p| p.data_dir().to_path_buf())
            .unwrap_or_else(|| PathBuf::from(r"C:\ProgramData\Clippy"))
    }

    pub fn config_path() -> PathBuf {
        Self::app_data_dir().join("config.json")
    }

    pub fn db_path() -> PathBuf {
        Self::app_data_dir().join("clippy.db")
    }

    pub fn cache_dir() -> PathBuf {
        Self::app_data_dir().join("cache")
    }

    pub fn ipc_token_path() -> PathBuf {
        Self::app_data_dir().join("ipc.token")
    }

    /// Reads the per-user local IPC auth token from AppData, or generates a fresh 256-bit token.
    pub fn read_or_create_ipc_token() -> String {
        let path = Self::ipc_token_path();
        if let Ok(raw) = fs::read_to_string(&path) {
            let trimmed = raw.trim();
            if trimmed.len() >= 32 {
                return trimmed.to_string();
            }
        }
        let token = format!(
            "{}{}",
            uuid::Uuid::new_v4().simple(),
            uuid::Uuid::new_v4().simple()
        );
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::write(&path, &token);
        token
    }

    pub fn read_ipc_token() -> Option<String> {
        fs::read_to_string(Self::ipc_token_path())
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| s.len() >= 32)
    }

    pub fn load_or_default() -> Result<Self> {
        let path = Self::config_path();
        if !path.exists() {
            return Ok(Self::default());
        }
        let raw = fs::read_to_string(&path)
            .with_context(|| format!("failed reading config at {}", path.display()))?;
        let mut cfg: Self = match serde_json::from_str(&raw) {
            Ok(c) => c,
            Err(e) => {
                // Back up the corrupted config and recover with defaults instead of locking the user out.
                let stamp = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                let backup = path.with_file_name(format!("config.json.corrupt-{stamp}"));
                let _ = fs::rename(&path, &backup);
                eprintln!(
                    "Clippy config at {} was unreadable ({e}); backed up to {} and reset to defaults",
                    path.display(),
                    backup.display()
                );
                let fallback = Self::default();
                let _ = fallback.save();
                return Ok(fallback);
            }
        };
        if !cfg.capture.capture_mode_migrated {
            cfg.capture.capture_mode_migrated = true;
            let _ = cfg.save();
        }
        Ok(cfg)
    }

    pub fn save(&self) -> Result<()> {
        let path = Self::config_path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self)?;
        let tmp = path.with_file_name(format!("config.json.tmp-{}", std::process::id()));
        {
            use std::io::Write;
            let mut f = fs::File::create(&tmp)
                .with_context(|| format!("failed creating temp config at {}", tmp.display()))?;
            f.write_all(json.as_bytes())?;
            let _ = f.sync_all();
        }
        if fs::rename(&tmp, &path).is_err() {
            // Fallback on Windows if target exists and MoveFileEx semantics block rename.
            let _ = fs::copy(&tmp, &path)
                .with_context(|| format!("failed writing config to {}", path.display()))?;
            let _ = fs::remove_file(&tmp);
        }
        Ok(())
    }

    pub fn ensure_dirs(&self) -> Result<()> {
        fs::create_dir_all(Self::app_data_dir())?;
        fs::create_dir_all(Self::cache_dir())?;
        fs::create_dir_all(&self.storage.clips_dir)?;
        Ok(())
    }

    pub fn estimate_resources(&self) -> ResourceEstimate {
        let secs = self.capture.replay_duration_secs as f64;
        // Encoded video bytes in RAM & on disk
        let video_mb = (self.capture.bitrate_kbps as f64 * 1000.0 / 8.0) * secs / (1024.0 * 1024.0);

        let out_count = if self.audio.output_device_ids.is_empty() {
            usize::from(self.audio.capture_game_track)
        } else {
            self.audio.output_device_ids.len()
        };
        let in_count = if self.audio.input_device_ids.is_empty() {
            usize::from(self.audio.capture_mic_track)
        } else {
            self.audio.input_device_ids.len()
        };
        let comms_count = usize::from(self.audio.capture_comms_track);
        let tracks = (out_count + in_count + comms_count).max(1);

        // Uncompressed 48kHz stereo i16 PCM in RAM (~0.183 MB/s per track)
        let pcm_ram_mb = (48_000.0 * 2.0 * 2.0 * secs * tracks as f64) / (1024.0 * 1024.0);
        // Encoded AAC on disk (Track 0 mix + N isolated tracks @ 160 kbps)
        let aac_disk_mb =
            (160_000.0 / 8.0) * secs * (tracks as f64 + 1.0) / (1024.0 * 1024.0);

        ResourceEstimate {
            ram_buffer_mb: ((video_mb + pcm_ram_mb) * 10.0).round() / 10.0,
            clip_file_mb: ((video_mb + aac_disk_mb) * 10.0).round() / 10.0,
            audio_tracks: tracks,
        }
    }

    pub fn clip_output_dir(&self, game_name: &str) -> PathBuf {
        if self.storage.organize_by_game && !game_name.trim().is_empty() {
            let safe: String = game_name
                .chars()
                .map(|c| match c {
                    '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
                    _ => c,
                })
                .collect();
            self.storage.clips_dir.join(safe.trim())
        } else {
            self.storage.clips_dir.clone()
        }
    }

    pub fn screenshots_output_dir(&self, game_name: &str) -> PathBuf {
        let base = self.storage.clips_dir.join("Screenshots");
        if self.storage.organize_by_game && !game_name.trim().is_empty() {
            let safe: String = game_name
                .chars()
                .map(|c| match c {
                    '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
                    _ => c,
                })
                .collect();
            base.join(safe.trim())
        } else {
            base
        }
    }

    pub fn effective_capture_for_process(&self, process_name: &str) -> CaptureSettings {
        self.effective_capture_for_target(process_name, "")
    }

    pub fn effective_capture_for_target(
        &self,
        process_name: &str,
        game_name: &str,
    ) -> CaptureSettings {
        let procs = if process_name.is_empty() {
            Vec::new()
        } else {
            vec![process_name]
        };
        let names = if game_name.is_empty() {
            Vec::new()
        } else {
            vec![game_name]
        };
        self.effective_capture_for_running_apps(&procs, &names)
    }

    /// Resolves effective capture settings across all currently running applications.
    /// Overrides apply whenever an override app is running (independent of window focus).
    /// When multiple override apps are running at once, the one with the highest override
    /// settings (resolution -> fps -> bitrate -> buffer duration) takes priority.
    pub fn effective_capture_for_running_apps<P: AsRef<str>, N: AsRef<str>>(
        &self,
        running_processes: &[P],
        running_game_names: &[N],
    ) -> CaptureSettings {
        if self.games.overrides.is_empty() {
            return self.capture.clone();
        }

        let norm = |s: &str| -> String {
            s.chars()
                .filter(|c| c.is_ascii_alphanumeric())
                .map(|c| c.to_ascii_lowercase())
                .collect()
        };

        let norm_names: Vec<String> = running_game_names
            .iter()
            .map(|n| norm(n.as_ref()))
            .filter(|n| !n.is_empty())
            .collect();

        let best = self
            .games
            .overrides
            .iter()
            .filter(|o| {
                let proc_match = !o.process_name.is_empty() && {
                    let ov_proc = o.process_name.to_ascii_lowercase();
                    let ov_is_fivem = ov_proc.starts_with("fivem");
                    running_processes.iter().any(|rp| {
                        let rp_l = rp.as_ref().to_ascii_lowercase();
                        rp_l == ov_proc
                            || (ov_is_fivem
                                && (rp_l == "fivem_gtaprocess.exe"
                                    || rp_l.starts_with("fivem_b")
                                    || rp_l == "fivem.exe"))
                    })
                };
                if proc_match {
                    return true;
                }
                let norm_ov = norm(&o.display_name);
                !norm_ov.is_empty() && norm_names.iter().any(|n| n == &norm_ov)
            })
            .max_by(|a, b| {
                let ka = (
                    a.resolution.rank(),
                    a.fps,
                    a.bitrate_kbps,
                    a.replay_duration_secs,
                );
                let kb = (
                    b.resolution.rank(),
                    b.fps,
                    b.bitrate_kbps,
                    b.replay_duration_secs,
                );
                ka.cmp(&kb).then_with(|| {
                    b.display_name
                        .to_ascii_lowercase()
                        .cmp(&a.display_name.to_ascii_lowercase())
                        .then_with(|| {
                            b.process_name
                                .to_ascii_lowercase()
                                .cmp(&a.process_name.to_ascii_lowercase())
                        })
                })
            });

        if let Some(ov) = best {
            let mut c = self.capture.clone();
            c.resolution = ov.resolution;
            c.fps = ov.fps;
            c.replay_duration_secs = ov.replay_duration_secs;
            c.bitrate_kbps = ov.bitrate_kbps;
            c
        } else {
            self.capture.clone()
        }
    }
}

pub fn ensure_dir(path: &Path) -> Result<()> {
    fs::create_dir_all(path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_override(
        proc_name: &str,
        display_name: &str,
        res: Resolution,
        fps: u32,
        bitrate: u32,
        duration: u32,
    ) -> GameOverride {
        GameOverride {
            process_name: proc_name.to_string(),
            display_name: display_name.to_string(),
            resolution: res,
            fps,
            replay_duration_secs: duration,
            bitrate_kbps: bitrate,
        }
    }

    #[test]
    fn running_overrides_pick_highest_settings_regardless_of_focus() {
        let mut cfg = AppConfig::default();
        cfg.capture.resolution = Resolution::P1080;
        cfg.capture.fps = 60;
        cfg.capture.bitrate_kbps = 18_000;
        cfg.capture.replay_duration_secs = 30;

        cfg.games.overrides = vec![
            sample_override("low.exe", "Low Game", Resolution::P720, 30, 8_000, 15),
            sample_override("FiveM.exe", "FiveM", Resolution::P1080, 60, 24_000, 120),
            sample_override("cs2.exe", "Counter-Strike 2", Resolution::P1440, 60, 30_000, 60),
        ];

        // No override running -> global defaults
        let eff_none = cfg.effective_capture_for_running_apps(&["chrome.exe"], &["Desktop"]);
        assert_eq!(eff_none.resolution, Resolution::P1080);
        assert_eq!(eff_none.replay_duration_secs, 30);

        // Single lower override running -> respects intentional lower override
        let eff_low = cfg.effective_capture_for_running_apps(&["low.exe"], &["Desktop"]);
        assert_eq!(eff_low.resolution, Resolution::P720);
        assert_eq!(eff_low.fps, 30);
        assert_eq!(eff_low.replay_duration_secs, 15);

        // FiveM variant exe matches even when Desktop/Discord is focused
        let eff_fivem = cfg.effective_capture_for_running_apps(
            &["Discord.exe", "FiveM_b3095_GTAProcess.exe"],
            &["Desktop"],
        );
        assert_eq!(eff_fivem.bitrate_kbps, 24_000);
        assert_eq!(eff_fivem.replay_duration_secs, 120);

        // Multiple overrides running -> highest settings (CS2 1440p > FiveM 1080p > Low 720p) win
        let eff_multi = cfg.effective_capture_for_running_apps(
            &["low.exe", "FiveM_b3095_GTAProcess.exe", "cs2.exe"],
            &["Desktop"],
        );
        assert_eq!(eff_multi.resolution, Resolution::P1440);
        assert_eq!(eff_multi.bitrate_kbps, 30_000);
        assert_eq!(eff_multi.replay_duration_secs, 60);
    }

    #[test]
    fn running_overrides_break_same_quality_ties_by_longer_duration() {
        let mut cfg = AppConfig::default();
        cfg.games.overrides = vec![
            sample_override("a.exe", "Game A", Resolution::P1080, 60, 18_000, 45),
            sample_override("b.exe", "Game B", Resolution::P1080, 60, 18_000, 120),
        ];
        let eff = cfg.effective_capture_for_running_apps(&["a.exe", "b.exe"], &[] as &[&str]);
        assert_eq!(eff.replay_duration_secs, 120);
    }

    #[test]
    fn legacy_config_without_game_events_loads_disabled() {
        let mut value = serde_json::to_value(AppConfig::default()).unwrap();
        value.as_object_mut().unwrap().remove("game_events");
        let cfg: AppConfig = serde_json::from_value(value).unwrap();
        assert!(!cfg.game_events.enabled);
        assert_eq!(cfg.game_events, GameEventSettings::default());

        let partial: GameEventSettings =
            serde_json::from_str(r#"{"enabled":true,"server_filter":"block_list"}"#).unwrap();
        assert!(partial.enabled);
        assert_eq!(partial.server_filter, ServerFilterMode::BlockList);
        assert_eq!(partial.action_for("headshot"), GameEventAction::Clip);
    }

    #[test]
    fn game_event_settings_roundtrip_and_resolve() {
        let mut ev = GameEventSettings::default();
        ev.rules.insert("heist:complete".into(), GameEventAction::Clip);
        ev.custom_default = GameEventAction::Off;
        let back: GameEventSettings =
            serde_json::from_str(&serde_json::to_string(&ev).unwrap()).unwrap();
        assert_eq!(back, ev);
        assert_eq!(back.action_for("heist:complete"), GameEventAction::Clip);
        assert_eq!(back.action_for("downed"), GameEventAction::Clip);
        assert_eq!(back.action_for("unknown"), GameEventAction::Off);
    }

    #[test]
    fn server_filter_matches_endpoint_then_name() {
        let mut ev = GameEventSettings {
            servers: vec!["1.2.3.4:30120".into(), "Example RP".into()],
            ..Default::default()
        };
        assert!(ev.server_allowed("Other", "9.9.9.9:30120"));
        ev.server_filter = ServerFilterMode::AllowList;
        assert!(ev.server_allowed("", "1.2.3.4:30120"));
        assert!(ev.server_allowed("example rp", ""));
        assert!(!ev.server_allowed("Other", "9.9.9.9:30120"));
        ev.server_filter = ServerFilterMode::BlockList;
        assert!(!ev.server_allowed("EXAMPLE RP", "5.5.5.5:1"));
        assert!(ev.server_allowed("Other", ""));
    }
}
