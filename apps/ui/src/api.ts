import { invoke, convertFileSrc } from "@tauri-apps/api/core";
import { open, save } from "@tauri-apps/plugin-dialog";
import { openUrl, revealItemInDir } from "@tauri-apps/plugin-opener";
import type {
  AppConfig,
  AudioDevice,
  CaptureTargetOverride,
  CaptureWindowInfo,
  CleanupResult,
  ClipEdits,
  ClipRecord,
  DaemonStatus,
  DisplayInfo,
  ExportOptions,
  ExportResult,
  ExtractedTrackFile,
  GifExportOptions,
  GrabFrameOptions,
  HardwareCapabilities,
  InstalledGame,
  LocalMediaProbe,
  ProjectExportOptions,
  ProjectRecord,
  ResourceEstimate,
  RunningApp,
  ScreenshotRecord,
  StorageOverview,
  StreamDeckStatus,
  SubtitleWord,
  WhisperStatus,
} from "./types";

export const api = {
  getConfig: () => invoke<AppConfig>("get_config"),
  saveConfig: (config: AppConfig) => invoke<AppConfig>("save_config", { config }),
  estimateResources: (config: AppConfig) =>
    invoke<ResourceEstimate>("estimate_resources", { config }),
  getStorageOverview: (clipsDir?: string) =>
    invoke<StorageOverview>("get_storage_overview", { clipsDir: clipsDir ?? null }),
  getDisplays: () => invoke<DisplayInfo[]>("get_displays"),
  getHardwareCapabilities: () =>
    invoke<HardwareCapabilities>("get_hardware_capabilities"),
  getAudioDevices: () => invoke<AudioDevice[]>("get_audio_devices"),
  getAudioLevels: (deviceIds: string[]) =>
    invoke<Record<string, number>>("get_audio_levels", { deviceIds }),
  getRunningApps: () => invoke<RunningApp[]>("get_running_apps"),
  discoverInstalledGames: () => invoke<InstalledGame[]>("discover_installed_games"),
  listCaptureWindows: () => invoke<CaptureWindowInfo[]>("list_capture_windows"),
  setCaptureOverride: (target: CaptureTargetOverride) =>
    invoke<void>("set_capture_override", { target }),
  importClips: (paths: string[], gameName?: string | null) =>
    invoke<ClipRecord[]>("import_clips", { paths, gameName: gameName ?? null }),
  extractBookmarkClip: (
    clipId: string,
    bookmarkSecs: number,
    halfWindowSecs?: number
  ) =>
    invoke<ClipRecord>("extract_bookmark_clip", {
      clipId,
      bookmarkSecs,
      halfWindowSecs: halfWindowSecs ?? 15,
    }),
  getGameIcons: () => invoke<Record<string, string>>("get_game_icons"),
  listClips: () => invoke<ClipRecord[]>("list_clips"),
  saveClipEdits: (clipId: string, edits: ClipEdits) =>
    invoke<void>("save_clip_edits", { clipId, edits }),
  renameClip: (clipId: string, title: string) =>
    invoke<void>("rename_clip", { clipId, title }),
  toggleFavorite: (clipId: string, favorite: boolean) =>
    invoke<void>("toggle_favorite", { clipId, favorite }),
  updateClipTags: (clipId: string, tags: string[]) =>
    invoke<void>("update_clip_tags", { clipId, tags }),
  updateClipBookmarks: (clipId: string, bookmarks: number[]) =>
    invoke<void>("update_clip_bookmarks", { clipId, bookmarks }),
  deleteClip: (clipId: string) => invoke<boolean>("delete_clip", { clipId }),
  deleteClipsBulk: (clipIds: string[]) =>
    invoke<CleanupResult>("delete_clips_bulk", { clipIds }),
  setFavoritesBulk: (clipIds: string[], favorite: boolean) =>
    invoke<void>("set_favorites_bulk", { clipIds, favorite }),
  cleanupClips: (
    gameName: string | null,
    olderThanDays: number | null,
    keepFavorites: boolean
  ) =>
    invoke<CleanupResult>("cleanup_clips", {
      gameName,
      olderThanDays,
      keepFavorites,
    }),
  prepareClipFilmstrip: (clipId: string) =>
    invoke<string>("prepare_clip_filmstrip", { clipId }),
  prepareClipWaveform: (clipId: string, bars?: number) =>
    invoke<number[]>("prepare_clip_waveform", { clipId, bars: bars ?? 140 }),
  prepareClipTrackWaveforms: (clipId: string, bars?: number) =>
    invoke<Record<string, number[]>>("prepare_clip_track_waveforms", {
      clipId,
      bars: bars ?? 140,
    }),
  prepareClipAudioTracks: (clipId: string) =>
    invoke<ExtractedTrackFile[]>("prepare_clip_audio_tracks", { clipId }),
  getWhisperStatus: () => invoke<WhisperStatus>("get_whisper_status"),
  generateClipSubtitles: (
    clipId: string,
    streamIndex: number,
    model: "base" | "small" | "turbo" = "base"
  ) =>
    invoke<SubtitleWord[]>("generate_clip_subtitles", {
      clipId,
      streamIndex,
      model,
    }),
  exportClip: (
    clipId: string,
    edits: ClipEdits,
    options: ExportOptions,
    jobId?: string | null
  ) =>
    invoke<ExportResult>("export_clip", {
      clipId,
      edits,
      options,
      jobId: jobId ?? null,
    }),
  cancelExport: (jobId: string) => invoke<boolean>("cancel_export", { jobId }),
  exportClipGif: (clipId: string, edits: ClipEdits, options: GifExportOptions) =>
    invoke<ExportResult>("export_clip_gif", { clipId, edits, options }),
  exportClipAudio: (
    clipId: string,
    edits: ClipEdits,
    options: import("./types").AudioExportOptions
  ) => invoke<ExportResult>("export_clip_audio", { clipId, edits, options }),
  grabClipFrame: (clipId: string, edits: ClipEdits, options: GrabFrameOptions) =>
    invoke<ScreenshotRecord>("grab_clip_frame", { clipId, edits, options }),
  prepareCustomSaveSound: (sourcePath: string) =>
    invoke<string>("prepare_custom_save_sound", { sourcePath }),
  previewSaveSound: (volume: number, customPath: string | null) =>
    invoke<void>("preview_save_sound", { volume, customPath }),
  listScreenshots: () => invoke<ScreenshotRecord[]>("list_screenshots"),
  renameScreenshot: (id: string, title: string) =>
    invoke<void>("rename_screenshot", { id, title }),
  toggleScreenshotFavorite: (id: string, favorite: boolean) =>
    invoke<void>("toggle_screenshot_favorite", { id, favorite }),
  deleteScreenshot: (id: string) => invoke<boolean>("delete_screenshot", { id }),
  stitchSelectedClips: (clipIds: string[], title: string) =>
    invoke<ClipRecord>("stitch_selected_clips", { clipIds, title }),
  copyClipToClipboard: (filePath: string) =>
    invoke<void>("copy_clip_to_clipboard", { filePath }),
  getDaemonStatus: () => invoke<DaemonStatus>("get_daemon_status"),
  sendDaemonCommand: (type: string) =>
    invoke<void>("send_daemon_command", { command: { type } }),
  startDaemon: () => invoke<boolean>("start_daemon"),
  getAppVersion: () => invoke<string>("get_app_version"),
  openLogsFolder: () => invoke<string>("open_logs_folder"),
  getDebugInfo: () => invoke<string>("get_debug_info"),
  captureNextKeybind: (allowClear = true) =>
    invoke<string | null>("capture_next_keybind", { allowClear }),
  cancelKeybindCapture: () => invoke<void>("cancel_keybind_capture"),
  getStreamDeckStatus: () => invoke<StreamDeckStatus>("get_stream_deck_status"),
  installStreamDeckPlugin: () =>
    invoke<StreamDeckStatus>("install_stream_deck_plugin"),
  uninstallStreamDeckPlugin: () =>
    invoke<StreamDeckStatus>("uninstall_stream_deck_plugin"),
  restartStreamDeck: () => invoke<boolean>("restart_stream_deck"),
  getUpdateState: () => invoke<import("./types").UpdateState>("get_update_state"),
  checkForUpdates: () => invoke<void>("check_for_updates"),
  installUpdate: () => invoke<void>("install_update"),

  pickFolder: async (defaultPath?: string): Promise<string | null> => {
    const selected = await open({
      directory: true,
      multiple: false,
      defaultPath,
      title: "Choose Clippy Storage Folder",
    });
    return typeof selected === "string" ? selected : null;
  },

  pickExportPath: async (defaultFileName: string): Promise<string | null> => {
    const selected = await save({
      title: "Export Clip",
      defaultPath: defaultFileName,
      filters: [{ name: "MP4 Video", extensions: ["mp4"] }],
    });
    return typeof selected === "string" ? selected : null;
  },

  pickGifPath: async (defaultFileName: string): Promise<string | null> => {
    const selected = await save({
      title: "Save GIF",
      defaultPath: defaultFileName,
      filters: [{ name: "Animated GIF", extensions: ["gif"] }],
    });
    return typeof selected === "string" ? selected : null;
  },

  pickAudioExportPath: async (
    defaultFileName: string,
    ext: string
  ): Promise<string | null> => {
    const labelMap: Record<string, string> = {
      mp3: "MP3 Audio",
      ogg: "OGG Vorbis Audio",
      wav: "WAV Lossless Audio",
      m4a: "M4A AAC Audio",
      flac: "FLAC Lossless Audio",
    };
    const selected = await save({
      title: "Export Audio",
      defaultPath: defaultFileName,
      filters: [{ name: labelMap[ext] ?? "Audio File", extensions: [ext] }],
    });
    return typeof selected === "string" ? selected : null;
  },

  pickCustomSound: async (): Promise<string | null> => {
    const selected = await open({
      multiple: false,
      title: "Choose Custom Clip Sound",
      filters: [
        { name: "Audio Files", extensions: ["wav", "mp3", "ogg", "m4a", "flac"] },
      ],
    });
    return typeof selected === "string" ? selected : null;
  },

  pickImportVideos: async (): Promise<string[]> => {
    const selected = await open({
      multiple: true,
      title: "Import Video Clips",
      filters: [
        {
          name: "Video Files",
          extensions: ["mp4", "mkv", "webm", "mov", "m4v", "avi"],
        },
      ],
    });
    if (Array.isArray(selected)) return selected;
    return typeof selected === "string" ? [selected] : [];
  },

  listProjects: () => invoke<ProjectRecord[]>("list_projects"),

  saveProject: (project: ProjectRecord) =>
    invoke<void>("save_project", { project }),

  deleteProject: (projectId: string) =>
    invoke<boolean>("delete_project", { projectId }),

  probeLocalMedia: (filePath: string) =>
    invoke<LocalMediaProbe>("probe_local_media", { filePath }),

  prepareMediaFilmstrip: (filePath: string, durationSecs: number) =>
    invoke<string>("prepare_media_filmstrip", {
      filePath,
      durationSecs,
    }),

  prepareMediaWaveform: (filePath: string, bars = 120) =>
    invoke<number[]>("prepare_media_waveform", { filePath, bars }),

  renderProject: (
    project: ProjectRecord,
    options: ProjectExportOptions,
    jobId?: string
  ) => invoke<ExportResult>("render_project", { project, options, jobId }),

  exportProjectEdl: (project: ProjectRecord, outputPath: string) =>
    invoke<string>("export_project_edl", { project, outputPath }),

  pickProjectAssets: async (): Promise<string[]> => {
    const selected = await open({
      multiple: true,
      title: "Import Videos, Audio, or Overlays",
      filters: [
        {
          name: "Media Assets",
          extensions: [
            "mp4",
            "mkv",
            "webm",
            "mov",
            "mp3",
            "wav",
            "ogg",
            "m4a",
            "flac",
            "png",
            "jpg",
            "jpeg",
            "webp",
          ],
        },
      ],
    });
    if (Array.isArray(selected)) return selected;
    return typeof selected === "string" ? [selected] : [];
  },

  pickEdlExportPath: async (defaultFileName: string): Promise<string | null> => {
    const selected = await save({
      title: "Export Premiere / DaVinci Resolve EDL",
      defaultPath: defaultFileName,
      filters: [{ name: "CMX 3600 EDL", extensions: ["edl"] }],
    });
    return typeof selected === "string" ? selected : null;
  },

  revealInExplorer: (path: string) => revealItemInDir(path),

  openExternalUrl: (url: string) => openUrl(url),

  mediaUrl: (filePath: string) => convertFileSrc(filePath),
};

export function formatBytes(bytes: number): string {
  if (bytes <= 0) return "0 B";
  const units = ["B", "KB", "MB", "GB", "TB"];
  const idx = Math.min(Math.floor(Math.log(bytes) / Math.log(1024)), units.length - 1);
  const val = bytes / Math.pow(1024, idx);
  return `${val >= 100 ? val.toFixed(0) : val >= 10 ? val.toFixed(1) : val.toFixed(2)} ${units[idx]}`;
}

export function formatDuration(secs: number): string {
  const s = Math.max(0, Math.floor(secs));
  const mins = Math.floor(s / 60);
  const rem = s % 60;
  return `${mins}:${rem.toString().padStart(2, "0")}`;
}

export function clipHasSavedEdits(clip: ClipRecord): boolean {
  const e = clip.edits;
  if (!e) return false;
  if ((e.trim_start ?? 0) > 0.05) return true;
  if (
    e.trim_end !== null &&
    e.trim_end !== undefined &&
    clip.duration_secs - e.trim_end > 0.05
  ) {
    return true;
  }
  if ((e.cut_ranges?.length ?? 0) > 0) return true;
  if ((e.privacy_boxes?.length ?? 0) > 0) return true;
  if (Object.values(e.track_mutes ?? {}).some(Boolean)) return true;
  if (Object.values(e.track_volumes ?? {}).some((v) => Math.abs(v - 1) > 0.01)) {
    return true;
  }
  if (e.aspect_ratio && e.aspect_ratio !== "original") return true;
  if (e.speed && Math.abs(e.speed - 1) > 0.01) return true;
  if ((e.fade_in_secs ?? 0) > 0.05 || (e.fade_out_secs ?? 0) > 0.05) return true;
  if (e.subtitles?.style?.enabled && (e.subtitles.words?.length ?? 0) > 0) {
    return true;
  }
  return false;
}

/**
 * Formats the subtitle metadata for a Game Event clip, dropping any leading segments
 * already shown in the clip title (e.g. "Died" or "Kill · Pistol").
 */
export function formatEventSummary(clip: ClipRecord): string | null {
  const firstNote = (clip.edits?.bookmark_entries ?? [])
    .map((b) => b.note?.trim())
    .find((n): n is string => Boolean(n));
  if (!firstNote) return null;

  const titleParts = new Set(
    clip.title
      .split(" · ")
      .map((p) => p.trim().toLowerCase())
      .filter(Boolean)
  );
  const parts = firstNote
    .split(" · ")
    .map((p) => p.trim())
    .filter(Boolean);
  while (parts.length > 0 && titleParts.has(parts[0].toLowerCase())) {
    parts.shift();
  }
  return parts.length > 0 ? parts.join(" · ") : null;
}
