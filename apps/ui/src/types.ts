export type Resolution = "p720" | "p1080" | "p1440" | "p2160" | "native";
export type Codec = "h264" | "hevc" | "av1";
export type CaptureMode = "active_game" | "primary_monitor";
export type QualityPreset = "compact" | "balanced" | "high" | "custom";
export type ToastPosition = "top_right" | "bottom_right" | "top_left" | "bottom_left";

export interface CaptureSettings {
  preset: QualityPreset;
  resolution: Resolution;
  fps: number;
  replay_duration_secs: number;
  bitrate_kbps: number;
  codec: Codec;
  capture_cursor: boolean;
  auto_record_games: boolean;
  capture_mode: CaptureMode;
  capture_mode_migrated?: boolean;
  save_sound: boolean;
  save_sound_volume?: number;
  save_sound_custom_path?: string | null;
  save_sound_custom_name?: string | null;
  show_clip_notification: boolean;
  toast_position?: ToastPosition;
  show_recording_indicator?: boolean;
  display_id: string | null;
  hdr_tone_mapping?: boolean;
  only_capture_games?: boolean;
  full_session_recording?: boolean;
  full_session_split_mins?: number;
  voice_clip_enabled?: boolean;
  voice_clip_phrase?: string;
}

export interface AudioSettings {
  capture_game_track: boolean;
  capture_comms_track: boolean;
  comms_apps: string[];
  capture_mic_track: boolean;
  output_device_id: string | null;
  mic_device_id: string | null;
  output_device_ids: string[];
  input_device_ids: string[];
  device_gains: Record<string, number>;
  game_audio_only?: boolean;
  excluded_apps?: string[];
  game_gain: number;
  comms_gain: number;
  mic_gain: number;
  mic_muted: boolean;
  mic_noise_gate?: boolean;
  mic_noise_gate_db?: number;
  mic_push_to_talk_key?: string;
}

export type HotkeyTriggerMode = "tap" | "hold";

export interface HotkeySettings {
  save_clip: string;
  save_clip_extra?: string[];
  toggle_mic_mute: string;
  bookmark_moment: string;
  long_recording: string;
  long_recording_mode: HotkeyTriggerMode;
  take_screenshot: string;
  controller_save_clip: string;
}

export interface GameOverride {
  process_name: string;
  display_name: string;
  resolution: Resolution;
  fps: number;
  replay_duration_secs: number;
  bitrate_kbps: number;
}

export interface StorageSettings {
  clips_dir: string;
  organize_by_game: boolean;
  max_storage_gb: number | null;
}

export interface GameSettings {
  ignored_executables: string[];
  custom_game_executables: string[];
  overrides: GameOverride[];
}

export interface AccessibilitySettings {
  reduced_motion: boolean;
  high_contrast: boolean;
  text_scale: string;
}

export interface AppConfig {
  wizard_completed: boolean;
  launch_on_startup: boolean;
  start_minimized: boolean;
  minimize_to_tray: boolean;
  discord_rich_presence?: boolean;
  auto_check_updates?: boolean;
  export_watermark?: boolean;
  accessibility: AccessibilitySettings;
  capture: CaptureSettings;
  audio: AudioSettings;
  hotkeys: HotkeySettings;
  storage: StorageSettings;
  games: GameSettings;
  game_events: GameEventSettings;
}

export type GameEventAction = "off" | "bookmark" | "clip";
export type ServerFilterMode = "allow_all" | "allow_list" | "block_list";

export interface GameEventSettings {
  enabled: boolean;
  rules: Record<string, GameEventAction>;
  custom_default: GameEventAction;
  clip_delay_secs: number;
  clip_cooldown_secs?: number;
  max_event_clips_per_hour: number;
  rename_clips: boolean;
  add_tags: boolean;
  play_sound?: boolean;
  store_context_notes: boolean;
  store_player_names: boolean;
  toast_on_bookmark: boolean;
  server_filter: ServerFilterMode;
  servers: string[];
}

export interface GameEventSummary {
  event: string;
  label: string;
  server: string | null;
  action: "none" | "bookmark" | "clip";
  at: string;
}

export interface ResourceEstimate {
  ram_buffer_mb: number;
  clip_file_mb: number;
  audio_tracks: number;
}

export interface DisplayInfo {
  id: string;
  name: string;
  width: number;
  height: number;
  is_primary: boolean;
}

export interface HardwareCapabilities {
  h264: boolean;
  hevc: boolean;
  av1: boolean;
  h264_name: string | null;
  hevc_name: string | null;
  av1_name: string | null;
  hdr_display_active: boolean;
}

export interface DriveInfo {
  letter: string;
  label: string;
  mount_path: string;
  total_bytes: number;
  free_bytes: number;
  used_bytes: number;
  used_percent: number;
  drive_type: string;
}

export interface StorageOverview {
  drives: DriveInfo[];
  clips_dir: string;
  clippy_used_bytes: number;
  clip_count: number;
}

export interface CleanupResult {
  deleted_count: number;
  freed_bytes: number;
}

export interface AudioDevice {
  id: string;
  name: string;
  kind: "output" | "input";
  is_default: boolean;
}

export interface RunningApp {
  exe_name: string;
  pid: number;
}

export interface InstalledGame {
  id: string;
  name: string;
  process_name: string;
  launcher: string;
  cover_path: string | null;
  icon_path: string | null;
  install_dir: string | null;
}

export interface CaptureWindowInfo {
  hwnd: number;
  title: string;
  process_name: string;
}

export type CaptureTargetOverride =
  | { mode: "auto" }
  | { mode: "full_screen"; display_id?: string | null; label?: string | null }
  | { mode: "window"; hwnd: number; title: string; process_name: string };

export type AudioTrackKind = "mix" | "game" | "comms" | "mic" | "app";

export interface AudioTrackMeta {
  id: string;
  stream_index: number;
  label: string;
  kind: AudioTrackKind;
  process_name: string | null;
}

export interface CutRange {
  start: number;
  end: number;
}

export type PrivacyBoxStyle = "frosted" | "solid";

export interface PrivacyBox {
  id: string;
  /** Normalized 0..1 coordinates relative to the clip video frame */
  x: number;
  y: number;
  w: number;
  h: number;
  style: PrivacyBoxStyle;
}

export type BookmarkKind = "highlight" | "kill" | "death" | "mistake" | "event";

export interface BookmarkEntry {
  time_secs: number;
  kind: BookmarkKind;
  note: string;
}

export interface ClipEdits {
  trim_start: number;
  trim_end: number | null;
  track_volumes: Record<string, number>;
  track_mutes: Record<string, boolean>;
  cut_ranges?: CutRange[];
  subtitles?: SubtitleExportPayload | null;
  privacy_boxes?: PrivacyBox[];
  aspect_ratio?: AspectRatio | null;
  crop_x?: number | null;
  split_cam_x?: number | null;
  split_cam_y?: number | null;
  speed?: number | null;
  fade_in_secs?: number | null;
  fade_out_secs?: number | null;
  split_points?: number[];
  bookmark_entries?: BookmarkEntry[];
}

export interface ClipRecord {
  id: string;
  title: string;
  game_name: string;
  process_name: string;
  file_path: string;
  thumbnail_path: string | null;
  created_at: string;
  duration_secs: number;
  file_size_bytes: number;
  width: number;
  height: number;
  fps: number;
  codec: string;
  favorite: boolean;
  clip_type?: "clip" | "recording" | "montage" | "event";
  tags: string[];
  tracks: AudioTrackMeta[];
  edits: ClipEdits;
  bookmarks: number[];
}

export interface ExtractedTrackFile {
  track_id: string;
  label: string;
  kind: AudioTrackKind;
  file_path: string;
}

export interface ScreenshotRecord {
  id: string;
  title: string;
  game_name: string;
  process_name: string;
  file_path: string;
  created_at: string;
  file_size_bytes: number;
  width: number;
  height: number;
  favorite: boolean;
}

export type AudioExportFormat = "mp3" | "ogg" | "wav" | "m4a" | "flac";

export interface AudioExportOptions {
  format: AudioExportFormat;
  track_id?: string | null;
  speed?: number;
  fade_in_secs?: number;
  fade_out_secs?: number;
  copy_to_clipboard: boolean;
  output_path?: string | null;
}

export type AspectRatio =
  | "original"
  | "vertical9x16"
  | "vertical9x16_blur"
  | "vertical9x16_split"
  | "portrait4x5"
  | "square1x1";

export type ExportTargetSize =
  | "original"
  | "discord10_mb"
  | "discord20_mb"
  | "discord25_mb"
  | "discord50_mb"
  | "discord100_mb";

export interface SubtitleWord {
  text: string;
  start_secs: number;
  end_secs: number;
}

export interface SubtitleStyle {
  enabled: boolean;
  preset: "capcut_pop" | "clean_bar" | "neon_glow";
  font_family: string;
  highlight_color: string;
  text_color: string;
  font_size: number;
  position_y: number;
  words_per_line: number;
  uppercase: boolean;
}

export interface SubtitleExportPayload {
  words: SubtitleWord[];
  style: SubtitleStyle;
}

export interface WhisperStatus {
  installed: boolean;
  binary_ready: boolean;
  model_ready: boolean;
}

export interface StreamDeckStatus {
  stream_deck_installed: boolean;
  plugin_installed: boolean;
  installed_version: string | null;
  bundled_version: string;
  plugin_dir: string;
}

export interface ExportOptions {
  target_size: ExportTargetSize;
  aspect_ratio: AspectRatio;
  crop_x?: number;
  split_cam_x?: number;
  split_cam_y?: number;
  speed?: number;
  fade_in_secs?: number;
  fade_out_secs?: number;
  subtitles?: SubtitleExportPayload | null;
  watermark?: boolean;
  copy_to_clipboard: boolean;
  output_path: string | null;
}

export interface ExportResult {
  output_path: string;
  file_size_bytes: number;
  copied_to_clipboard: boolean;
}

export interface GifExportOptions {
  start_secs: number;
  duration_secs: number;
  width: number;
  fps: number;
  top_text: string;
  bottom_text: string;
  aspect_ratio: AspectRatio;
  crop_x?: number;
  split_cam_x?: number;
  split_cam_y?: number;
  watermark?: boolean;
  copy_to_clipboard: boolean;
  output_path: string | null;
}

export interface GrabFrameOptions {
  timestamp_secs: number;
  aspect_ratio: AspectRatio;
  crop_x?: number;
  split_cam_x?: number;
  split_cam_y?: number;
  subtitles?: SubtitleExportPayload | null;
  top_text: string;
  bottom_text: string;
  watermark?: boolean;
  copy_to_clipboard: boolean;
}

export type UpdateState =
  | { state: "idle" }
  | { state: "checking" }
  | { state: "up_to_date"; current_version: string }
  | { state: "available"; version: string; notes: string }
  | {
      state: "downloading";
      version: string;
      percent: number;
      transferred: number;
      total: number;
    }
  | { state: "ready"; version: string; notes: string }
  | { state: "error"; message: string };
export interface DaemonStatus {
  running: boolean;
  capturing: boolean;
  paused: boolean;
  long_recording: boolean;
  long_recording_secs: number;
  mic_muted: boolean;
  active_game: string | null;
  active_process: string | null;
  active_comms_pid: number | null;
  capture_override?: CaptureTargetOverride;
  buffer_seconds_filled: number;
  buffer_ram_mb: number;
  encoder_name: string;
  hdr_active?: boolean;
  dropped_frames?: number;
  encoder_avg_ms?: number;
  capture_warning?: string | null;
  last_clip_id: string | null;
  last_clip_at: string | null;
  last_screenshot_id: string | null;
  last_error: string | null;
  last_game_event?: GameEventSummary | null;
  recent_game_events?: string[];
  recent_game_servers?: string[];
}

export type ProjectAspect =
  | "landscape16x9"
  | "vertical9x16"
  | "portrait4x5"
  | "square1x1";

export type ClipFrameMode = "crop" | "blur_fit" | "split_cam";

export type TransitionKind =
  | "none"
  | "fade"
  | "fade_black"
  | "fade_white"
  | "wipe_left"
  | "wipe_right"
  | "wipe_up"
  | "wipe_down"
  | "slide_left"
  | "slide_right"
  | "slide_up"
  | "slide_down"
  | "smooth_left"
  | "smooth_right"
  | "zoom_in"
  | "circle_open"
  | "circle_close"
  | "radial"
  | "pixelize"
  | "diag_tl";

export interface CropKeyframe {
  time_secs: number;
  crop_x: number;
  zoom: number;
  source_time_based?: boolean;
}

export interface ClipTrackMix {
  track_id: string;
  stream_index: number;
  kind: AudioTrackKind;
  label: string;
  volume: number;
  muted: boolean;
}

export interface TimelineClip {
  id: string;
  source_clip_id?: string | null;
  file_path: string;
  label: string;
  source_duration: number;
  trim_start: number;
  trim_end: number;
  speed: number;
  volume: number;
  muted: boolean;
  audio_fade_in?: number;
  audio_fade_out?: number;
  audio_tracks?: ClipTrackMix[];
  subtitles?: SubtitleExportPayload | null;
  frame_mode: ClipFrameMode;
  crop_x: number;
  zoom: number;
  split_cam_x: number;
  split_cam_y: number;
  keyframes: CropKeyframe[];
  transition_in: TransitionKind;
  transition_duration: number;
  has_audio?: boolean | null;
}

export type OverlayKind = "text" | "image";

export interface TimelineOverlay {
  id: string;
  kind: OverlayKind;
  lane?: number;
  start_secs: number;
  duration_secs: number;
  x: number;
  y: number;
  scale: number;
  text: string;
  color: string;
  font_size: number;
  background_pill: boolean;
  image_path?: string | null;
}

export interface TimelineAudioClip {
  id: string;
  lane?: number;
  file_path: string;
  label: string;
  source_duration: number;
  start_secs: number;
  trim_start: number;
  duration_secs: number;
  volume: number;
  muted: boolean;
  fade_in_secs: number;
  fade_out_secs: number;
  auto_duck: boolean;
}

export interface AudioMasteringSettings {
  normalize_loudness: boolean;
  target_lufs: number;
  voice_cleanup: boolean;
  auto_duck_db: number;
}

export interface ProjectDocument {
  version: number;
  aspect: ProjectAspect;
  fps: number;
  clips: TimelineClip[];
  overlays: TimelineOverlay[];
  audio_clips: TimelineAudioClip[];
  beat_markers?: number[];
  safe_zone?: "none" | "tiktok" | "shorts" | "reels" | "threads";
  mastering: AudioMasteringSettings;
  watermark: boolean;
}

export interface ProjectRecord {
  id: string;
  name: string;
  created_at: string;
  updated_at: string;
  document: ProjectDocument;
}

export interface ProjectExportOptions {
  target_size: ExportTargetSize;
  copy_to_clipboard: boolean;
  output_path?: string | null;
}

export interface LocalMediaProbe {
  file_path: string;
  label: string;
  duration_secs: number;
  width: number;
  height: number;
  fps: number;
  has_audio: boolean;
  audio_streams?: number;
  media_kind: "video" | "audio" | "image";
}
