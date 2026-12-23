import { useEffect, useRef, useState } from "react";
import {
  ArrowDownCircle,
  Check,
  ChevronDown,
  Cog,
  FileText,
  FolderOpen,
  Gamepad2,
  HardDrive,
  Headphones,
  Keyboard,
  Loader2,
  Monitor,
  Music,
  Play,
  Plus,
  RefreshCw,
  RotateCcw,
  Search,
  Sparkles,
  Star,
  Trash2,
  Video,
  X,
} from "lucide-react";
import type {
  AppConfig,
  AudioDevice,
  ClipRecord,
  DaemonStatus,
  DisplayInfo,
  DriveInfo,
  GameOverride,
  HardwareCapabilities,
  InstalledGame,
  ResourceEstimate,
  RunningApp,
  StorageOverview,
  ToastPosition,
  UpdateState,
} from "../types";
import { api, formatBytes } from "../api";
import { DriveBar } from "./DriveBar";
import { KeybindRecorder } from "./KeybindRecorder";
import { AudioDevicePicker } from "./AudioDevicePicker";
import { ConfirmModal } from "./ConfirmModal";
import { Select } from "./Select";
import { ToggleSwitch } from "./ToggleSwitch";
import { GameEventsSettings } from "./GameEventsSettings";
import { formatLengthLabel } from "./OnboardingWizard";

interface SettingsViewProps {
  config: AppConfig;
  daemon?: DaemonStatus;
  clips: ClipRecord[];
  updateState: UpdateState;
  initialSection?: SettingsSection;
  initialTab?: string;
  onInstallUpdate: () => void;
  onConfigSaved: (next: AppConfig) => void;
  onClipsChanged: () => void;
  onNotify: (msg: string) => void;
  onRerunWizard: () => void;
  onOpenChangelog?: () => void;
}

export type SettingsSection =
  | "capture"
  | "audio"
  | "hotkeys"
  | "storage"
  | "games"
  | "system"
  | "accessibility";

const SECTION_TABS: Record<SettingsSection, { id: string; label: string }[]> = {
  capture: [
    { id: "quality", label: "Video Quality" },
    { id: "source", label: "Source & Behavior" },
    { id: "modes", label: "Recording Modes" },
    { id: "alerts", label: "Alerts & Sounds" },
  ],
  audio: [
    { id: "output", label: "Output & Apps" },
    { id: "input", label: "Microphone" },
  ],
  hotkeys: [
    { id: "recording", label: "Clipping & Recording" },
    { id: "utilities", label: "Utilities & Controller" },
  ],
  games: [
    { id: "installed", label: "Installed Games" },
    { id: "events", label: "Game Events" },
    { id: "overrides", label: "Quality Overrides" },
    { id: "detection", label: "Detection & Exclusions" },
  ],
  storage: [
    { id: "location", label: "Folder & Limit" },
    { id: "cleanup", label: "Usage & Cleanup" },
  ],
  accessibility: [{ id: "display", label: "Display & Motion" }],
  system: [
    { id: "general", label: "Startup & Integrations" },
    { id: "updates", label: "Updates & Logs" },
  ],
};

const SECTIONS: {
  id: SettingsSection;
  label: string;
  title: string;
  subtitle: string;
  icon: typeof Video;
  group: "Capture" | "Preferences";
}[] = [
  {
    id: "capture",
    label: "Capture",
    title: "Capture & Quality",
    subtitle: "Resolution, framerate, bitrate, and recording behavior.",
    icon: Video,
    group: "Capture",
  },
  {
    id: "audio",
    label: "Audio",
    title: "Audio & Devices",
    subtitle: "Separate output and microphone settings. Each enabled device records on its own track.",
    icon: Headphones,
    group: "Capture",
  },
  {
    id: "hotkeys",
    label: "Keybinds",
    title: "Capture Keybinds",
    subtitle: "Customize shortcuts for instant clips, long recordings, and timeline bookmarks.",
    icon: Keyboard,
    group: "Capture",
  },
  {
    id: "games",
    label: "Games",
    title: "Games",
    subtitle: "Click any installed game to customize its quality and clip length without launching it first.",
    icon: Gamepad2,
    group: "Capture",
  },
  {
    id: "storage",
    label: "Storage",
    title: "Storage & Cleanup",
    subtitle: "Choose where clips are saved, set a storage cap, or clear older footage.",
    icon: HardDrive,
    group: "Preferences",
  },
  {
    id: "accessibility",
    label: "Accessibility",
    title: "Accessibility",
    subtitle: "Adjust motion, contrast, and interface scaling for your display.",
    icon: Cog,
    group: "Preferences",
  },
  {
    id: "system",
    label: "System",
    title: "System",
    subtitle: "Windows startup behavior, Discord Rich Presence, logs, and updates.",
    icon: Monitor,
    group: "Preferences",
  },
];

interface SettingSearchItem {
  id: string;
  section: SettingsSection;
  tab: string;
  title: string;
  description: string;
  keywords: string;
}

const SETTINGS_INDEX: SettingSearchItem[] = [
  // Capture
  { id: "capture-resolution", section: "capture", tab: "quality", title: "Resolution & Framerate", description: "720p, 1080p, 1440p, 4K (2160p), Native and 30/60/120 fps", keywords: "quality 720p 1080p 1440p 2160p 4k native fps framerate" },
  { id: "capture-source", section: "capture", tab: "source", title: "Capture Source & Display", description: "Full Screen (shows overlays & notifications) or Game Window only, plus monitor", keywords: "capture source mode full screen monitor window game overlay notification privacy display" },
  { id: "capture-length", section: "capture", tab: "quality", title: "Clip Length", description: "Instant replay duration from 15s up to 10m", keywords: "duration replay buffer seconds minutes length" },
  { id: "capture-bitrate", section: "capture", tab: "quality", title: "Video Quality (Bitrate)", description: "Adjust sharpness vs file size in Mbps", keywords: "bitrate mbps sharpness compression quality" },
  { id: "capture-game-only", section: "capture", tab: "source", title: "Only Capture While a Game Is Running", description: "Use 0% GPU on Desktop and start automatically when a game launches", keywords: "game only idle gpu desktop zero usage battery power" },
  { id: "capture-full-session", section: "capture", tab: "modes", title: "Full Session Recording", description: "Auto-record entire game sessions from launch to close (single file or split parts)", keywords: "full session auto record whole game entire hour continuous single file parts interval split medal long recording" },
  { id: "capture-voice-clip", section: "capture", tab: "modes", title: "Voice Command (\"Clippy, clip that\")", description: "Hands-free offline voice trigger to save clips (off by default)", keywords: "voice command speech say clippy clip that hands free auto microphone" },
  { id: "capture-notifications", section: "capture", tab: "alerts", title: "In-Game Clip Notification", description: "Subtle popup over your game when a clip saves", keywords: "toast alert popup notification overlay banner" },
  { id: "capture-rec-pill", section: "capture", tab: "alerts", title: "Long Recording Corner Indicator", description: "Tiny pulsing REC timer pill while Long Recording is active", keywords: "rec indicator pill overlay long recording" },
  { id: "capture-sound", section: "capture", tab: "alerts", title: "Clip Saved Sound, Custom Audio & Volume", description: "Default chime or custom .wav/.mp3 sound and volume slider", keywords: "chime audio sound volume ding custom wav mp3 ogg" },
  { id: "capture-cursor", section: "capture", tab: "source", title: "Show Mouse Cursor", description: "Include your mouse pointer inside saved clips", keywords: "mouse pointer cursor" },
  { id: "capture-overlay-pos", section: "capture", tab: "alerts", title: "Overlay Corner Position", description: "Choose which screen corner popups and REC appear in", keywords: "toast corner position top bottom left right" },
  // Audio
  { id: "audio-devices", section: "audio", tab: "output", title: "Output Audio Devices", description: "Multi-track speakers, headsets, and Wave Link outputs", keywords: "speakers headset headphones output wave link devices volume" },
  { id: "audio-noise-gate", section: "audio", tab: "input", title: "Mic Noise Gate", description: "Keep keyboard clatter and background hum out of your mic", keywords: "microphone cleanup threshold noise gate keyboard fan input" },
  { id: "audio-ptt", section: "audio", tab: "input", title: "Push-to-Talk Key", description: "Only record your mic while holding a chosen key", keywords: "ptt push to talk mic hotkey keybind input" },
  { id: "audio-game-only", section: "audio", tab: "output", title: "Record Game Audio Only", description: "Silence browsers, Spotify, YouTube Music, and alerts", keywords: "game audio only music spotify youtube chrome" },
  { id: "audio-isolate-discord", section: "audio", tab: "output", title: "Isolate Discord on Separate Track", description: "Record Discord voice chat on its own track for the mixer", keywords: "discord voice chat comms separate track isolate" },
  { id: "audio-mute-apps", section: "audio", tab: "output", title: "Mute Specific Apps in Clips", description: "Exclude Spotify, Chrome, Edge, Firefox, or Brave audio", keywords: "mute exclude apps spotify chrome youtube music firefox brave" },
  // Keybinds
  { id: "hotkey-save", section: "hotkeys", tab: "recording", title: "Save Clip Keybinds", description: "Primary & secondary shortcuts (keyboard or mouse) to save a clip", keywords: "hotkey shortcut keybind f12 win mouse4 mouse5 secondary multiple extra save clip" },
  { id: "hotkey-long-rec", section: "hotkeys", tab: "recording", title: "Start / Stop Long Recording", description: "Tap or Hold shortcut for full-session recordings", keywords: "long recording full session hold tap hotkey keybind" },
  { id: "hotkey-screenshot", section: "hotkeys", tab: "utilities", title: "Take Screenshot Keybind", description: "Global shortcut for full-resolution PNG screenshots", keywords: "screenshot png photo win alt s keybind" },
  { id: "hotkey-bookmark", section: "hotkeys", tab: "utilities", title: "Bookmark Moment Keybind", description: "Drop a timeline highlight marker while playing", keywords: "bookmark marker timeline keybind" },
  { id: "hotkey-controller", section: "hotkeys", tab: "utilities", title: "Controller Clip Shortcut", description: "Xbox / XInput gamepad button combo to save a clip", keywords: "controller gamepad xbox lb rb combo" },
  // Storage
  { id: "storage-location", section: "storage", tab: "location", title: "Storage Location & Drives", description: "Pick where clips are saved with live drive bars", keywords: "folder path drive disk ssd hdd clips dir" },
  { id: "storage-limit", section: "storage", tab: "location", title: "Storage Limit (GB)", description: "Auto-prune oldest clips past a preset or custom GB cap", keywords: "limit cap quota custom gb auto delete prune" },
  { id: "storage-breakdown", section: "storage", tab: "cleanup", title: "Space Used by Game", description: "Visual storage breakdown across your games", keywords: "breakdown usage size per game" },
  { id: "storage-cleanup", section: "storage", tab: "cleanup", title: "Manual Cleanup", description: "Delete clips by game and timeframe while keeping favorites", keywords: "cleanup delete old months days free space" },
  // Games
  { id: "games-installed", section: "games", tab: "installed", title: "Installed Games (Auto-Detected)", description: "Auto-detected Steam, Epic, Riot, Xbox, and FiveM game cards with 1-click quality overrides", keywords: "installed games steam epic riot xbox fivem cards auto detect scan nvidia" },
  { id: "games-events-enabled", section: "games", tab: "events", title: "Game Events (Beta · FiveM Only)", description: "Allow FiveM servers running Clippy's resource to auto-clip or bookmark kills and deaths", keywords: "game events beta fivem kill death auto clip bookmark server resource" },
  { id: "games-events-rules", section: "games", tab: "events", title: "Game Event Triggers", description: "Toggle automatic clipping or bookmarking for kills and deaths", keywords: "rules kill death downed fivem events" },
  { id: "games-events-clips", section: "games", tab: "events", title: "Game Event Cooldown, Sound & Delay", description: "Post-event recording delay, cooldown between clips, auto-naming, and sound toggle", keywords: "event clip cooldown rate limit delay aftermath sound chime rename" },
  { id: "games-events-servers", section: "games", tab: "events", title: "Blocked Game Servers", description: "Block specific FiveM servers you've clipped on from sending events", keywords: "server block deny list fivem filter" },
  { id: "games-custom", section: "games", tab: "detection", title: "Custom Games", description: "Manually add game executables for auto-detection", keywords: "custom exe add game detect" },
  { id: "games-overrides", section: "games", tab: "overrides", title: "Per-Game Quality Overrides", description: "Custom resolution, fps, quality tier, and length per game", keywords: "override per game resolution fps bitrate ultra high" },
  { id: "games-ignored", section: "games", tab: "detection", title: "Ignored Apps", description: "Apps never treated as games (launchers, wallpapers)", keywords: "ignore exclude apps launcher wallpaper" },
  // System
  { id: "system-startup", section: "system", tab: "general", title: "Windows Startup & Tray", description: "Run on Windows startup, start minimized, keep clipping", keywords: "startup boot tray minimized background close" },
  { id: "system-discord-rpc", section: "system", tab: "general", title: "Discord Rich Presence", description: "Show \"Clipping [Game]\" with game art & Download Clippy on Discord", keywords: "discord rich presence rpc status profile game art" },
  { id: "system-auto-updates", section: "system", tab: "updates", title: "Automatically Check for Updates", description: "Check GitHub Releases quietly in the background (safe offline)", keywords: "auto update check startup background offline" },
  { id: "system-logs", section: "system", tab: "updates", title: "Error & Crash Logs", description: "Open rotating AppData logs for troubleshooting", keywords: "logs crash diagnostics debug appdata" },
  { id: "system-updates", section: "system", tab: "updates", title: "Updates, Version & What's New", description: "Check for updates, view changelog, or re-run Setup Wizard", keywords: "update version about changelog whats new wizard github" },
  // Accessibility
  { id: "a11y-motion", section: "accessibility", tab: "display", title: "Reduce Motion", description: "Minimize UI animations and transitions", keywords: "reduced motion animations" },
  { id: "a11y-contrast", section: "accessibility", tab: "display", title: "High-Contrast Borders", description: "Stronger card outlines and control borders", keywords: "high contrast borders readability" },
  { id: "a11y-scale", section: "accessibility", tab: "display", title: "Interface Scale", description: "Smooth 80%–125% UI & text size slider", keywords: "scale text font size zoom ui" },
];

const DURATIONS: { secs: number; label: string }[] = [
  { secs: 15, label: "15s" },
  { secs: 30, label: "30s" },
  { secs: 60, label: "1m" },
  { secs: 120, label: "2m" },
  { secs: 180, label: "3m" },
  { secs: 300, label: "5m" },
  { secs: 600, label: "10m" },
];

const STORAGE_LIMIT_PRESETS = [25, 50, 100, 250, 500, 1000] as const;

const CLEANUP_TIMEFRAMES: { value: string; label: string; days: number | null }[] = [
  { value: "7", label: "Older than 7 days", days: 7 },
  { value: "30", label: "Older than 30 days", days: 30 },
  { value: "90", label: "Older than 3 months", days: 90 },
  { value: "180", label: "Older than 6 months", days: 180 },
  { value: "365", label: "Older than 1 year", days: 365 },
  { value: "all", label: "All clips (any age)", days: null },
];

function recommendedBitrateKbps(
  resolution: AppConfig["capture"]["resolution"],
  fps: number
): number {
  const base60: Record<AppConfig["capture"]["resolution"], number> = {
    p720: 10_000,
    p1080: 18_000,
    p1440: 30_000,
    p2160: 44_000,
    native: 34_000,
  };
  const fpsFactor = fps <= 30 ? 0.65 : fps >= 120 ? 1.55 : 1.0;
  const raw = base60[resolution] * fpsFactor;
  // Snap cleanly to 2 Mbps increments within 4–80 Mbps
  return Math.max(4_000, Math.min(80_000, Math.round(raw / 2_000) * 2_000));
}

function overrideBitrateKbps(
  resolution: AppConfig["capture"]["resolution"],
  fps: number,
  tier: "standard" | "high" | "ultra"
): number {
  const base = recommendedBitrateKbps(resolution, fps);
  const mult = tier === "ultra" ? 1.55 : tier === "high" ? 1.25 : 1.0;
  return Math.max(4_000, Math.min(80_000, Math.round((base * mult) / 2_000) * 2_000));
}

function bitratePresetOptions(
  resolution: AppConfig["capture"]["resolution"],
  fps: number
): { id: string; label: string; kbps: number }[] {
  const rec = recommendedBitrateKbps(resolution, fps);
  const snap = (mult: number) =>
    Math.max(4_000, Math.min(80_000, Math.round((rec * mult) / 2_000) * 2_000));
  const compact = Math.min(snap(0.65), Math.max(4_000, rec - 2_000));
  const high = Math.max(snap(1.4), Math.min(80_000, rec + 4_000));
  const ultra = Math.max(snap(1.85), Math.min(80_000, high + 6_000));
  return [
    { id: "compact", label: "Compact", kbps: compact },
    { id: "recommended", label: "Recommended", kbps: rec },
    { id: "high", label: "High", kbps: high },
    { id: "ultra", label: "Ultra", kbps: ultra },
  ];
}

function describeBitrate(
  kbps: number,
  resolution: AppConfig["capture"]["resolution"],
  fps: number
): { tag: string; color: string } {
  const rec = recommendedBitrateKbps(resolution, fps);
  if (kbps < rec * 0.75) return { tag: "Smaller files", color: "text-amber-400" };
  if (kbps <= rec * 1.25) return { tag: "Recommended", color: "text-emerald-400" };
  return { tag: "Ultra sharp · larger files", color: "text-sky-400" };
}

let cachedInstalledGames: InstalledGame[] | null = null;

export function SettingsView({
  config: initial,
  daemon,
  clips,
  updateState,
  initialSection,
  initialTab,
  onInstallUpdate,
  onConfigSaved,
  onClipsChanged,
  onNotify,
  onRerunWizard,
  onOpenChangelog,
}: SettingsViewProps) {
  const [section, setSection] = useState<SettingsSection>(
    initialSection ?? "capture"
  );
  const [subTab, setSubTab] = useState<string>(
    initialTab ?? SECTION_TABS[initialSection ?? "capture"][0]?.id ?? ""
  );
  const scrollBodyRef = useRef<HTMLDivElement | null>(null);
  const [search, setSearch] = useState("");
  const [paletteOpen, setPaletteOpen] = useState(false);
  const [paletteIdx, setPaletteIdx] = useState(0);
  const [highlightedId, setHighlightedId] = useState<string | null>(null);
  const searchBoxRef = useRef<HTMLDivElement | null>(null);
  const searchInputRef = useRef<HTMLInputElement | null>(null);
  const highlightTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const [draft, setDraft] = useState<AppConfig>(initial);
  const [estimate, setEstimate] = useState<ResourceEstimate | null>(null);
  const [storage, setStorage] = useState<StorageOverview | null>(null);
  const [displays, setDisplays] = useState<DisplayInfo[]>([]);
  const [hwCaps, setHwCaps] = useState<HardwareCapabilities | null>(null);
  const [appVersion, setAppVersion] = useState<string>("");
  const [manualCheckPhase, setManualCheckPhase] = useState<
    "idle" | "checking" | "checked"
  >("idle");
  const checkTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const [devices, setDevices] = useState<AudioDevice[]>([]);
  const [audioLevels, setAudioLevels] = useState<Record<string, number>>({});
  const [runningApps, setRunningApps] = useState<RunningApp[]>([]);
  const [installedGames, setInstalledGames] = useState<InstalledGame[]>(
    () => cachedInstalledGames ?? []
  );
  const [gamesScanned, setGamesScanned] = useState(() => cachedInstalledGames !== null);
  const [scanningGames, setScanningGames] = useState(false);
  const [gameCardFilter, setGameCardFilter] = useState("");
  const [editingGame, setEditingGame] = useState<InstalledGame | null>(null);
  const [modalOverrideOn, setModalOverrideOn] = useState(false);
  const [modalRes, setModalRes] =
    useState<AppConfig["capture"]["resolution"]>("p1080");
  const [modalFps, setModalFps] = useState<number>(60);
  const [modalTier, setModalTier] = useState<"standard" | "high" | "ultra">(
    "standard"
  );
  const [modalDur, setModalDur] = useState<number>(60);
  const [modalIgnored, setModalIgnored] = useState(false);
  const [newGameApp, setNewGameApp] = useState("");
  const [newIgnoredApp, setNewIgnoredApp] = useState("");
  const [showAllIgnored, setShowAllIgnored] = useState(false);
  const [showAdvancedVideo, setShowAdvancedVideo] = useState(false);
  const [newExcludedApp, setNewExcludedApp] = useState("");
  const [ovExe, setOvExe] = useState("");
  const [ovRes, setOvRes] = useState<AppConfig["capture"]["resolution"]>("p1080");
  const [ovFps, setOvFps] = useState<number>(60);
  const [ovDur, setOvDur] = useState<number>(60);
  const [ovTier, setOvTier] = useState<"standard" | "high" | "ultra">("standard");
  const [customLimitActive, setCustomLimitActive] = useState<boolean>(() => {
    const cap = initial.storage.max_storage_gb;
    return (
      cap !== null &&
      !(STORAGE_LIMIT_PRESETS as readonly number[]).includes(cap)
    );
  });
  const [customLimitInput, setCustomLimitInput] = useState<string>(() =>
    initial.storage.max_storage_gb ? String(initial.storage.max_storage_gb) : "150"
  );
  const [cleanupGame, setCleanupGame] = useState<string>("__all__");
  const [cleanupTimeframe, setCleanupTimeframe] = useState<string>("180");
  const [cleanupKeepFavorites, setCleanupKeepFavorites] = useState<boolean>(true);
  const [cleanupConfirmOpen, setCleanupConfirmOpen] = useState<boolean>(false);
  const [cleaningUp, setCleaningUp] = useState<boolean>(false);
  const [savedVisible, setSavedVisible] = useState(false);
  const saveTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const saveSeqRef = useRef(0);

  useEffect(() => {
    setDraft(initial);
  }, [initial]);

  useEffect(() => {
    if (initialSection) {
      setSection(initialSection);
      setSubTab(initialTab ?? SECTION_TABS[initialSection][0]?.id ?? "");
      scrollBodyRef.current?.scrollTo({ top: 0 });
    }
  }, [initialSection, initialTab]);

  const selectSection = (next: SettingsSection) => {
    setSearch("");
    setSection(next);
    setSubTab(SECTION_TABS[next][0]?.id ?? "");
    scrollBodyRef.current?.scrollTo({ top: 0 });
  };

  useEffect(() => {
    api.estimateResources(draft).then(setEstimate).catch(() => {});
  }, [draft]);

  useEffect(() => {
    api
      .getStorageOverview(draft.storage.clips_dir)
      .then(setStorage)
      .catch(() => {});
  }, [draft.storage.clips_dir]);

  useEffect(() => {
    api.getDisplays().then(setDisplays).catch(() => {});
    api.getHardwareCapabilities().then(setHwCaps).catch(() => {});
    api.getAppVersion().then(setAppVersion).catch(() => {});
    api.getAudioDevices().then(setDevices).catch(() => {});
    api.getRunningApps().then(setRunningApps).catch(() => {});
  }, []);

  // On-demand local installed game discovery when opening Games settings (0% background overhead)
  const scanInstalledGames = async () => {
    setScanningGames(true);
    try {
      const list = await api.discoverInstalledGames();
      cachedInstalledGames = list;
      setInstalledGames(list);
      setGamesScanned(true);
    } catch {
      setGamesScanned(true);
    } finally {
      setScanningGames(false);
    }
  };

  useEffect(() => {
    if ((section === "games" || search.trim().length > 0) && !gamesScanned && !scanningGames) {
      void scanInstalledGames();
    }
  }, [section, search, gamesScanned, scanningGames]);

  const normGameKey = (s: string) =>
    s.toLowerCase().replace(/[^a-z0-9]/g, "");

  const findOverrideForGame = (g: InstalledGame): GameOverride | undefined => {
    const gKey = normGameKey(g.name);
    return (draft.games.overrides ?? []).find(
      (o) =>
        (g.process_name &&
          o.process_name.toLowerCase() === g.process_name.toLowerCase()) ||
        (gKey && normGameKey(o.display_name) === gKey)
    );
  };

  const isGameIgnored = (g: InstalledGame): boolean => {
    if (!g.process_name) return false;
    return (draft.games.ignored_executables ?? []).some(
      (x) => x.toLowerCase() === g.process_name.toLowerCase()
    );
  };

  const inferTierForBitrate = (
    res: AppConfig["capture"]["resolution"],
    fps: number,
    kbps: number
  ): "standard" | "high" | "ultra" => {
    const ultra = overrideBitrateKbps(res, fps, "ultra");
    const high = overrideBitrateKbps(res, fps, "high");
    if (kbps >= (high + ultra) / 2) return "ultra";
    if (kbps >= (overrideBitrateKbps(res, fps, "standard") + high) / 2) {
      return "high";
    }
    return "standard";
  };

  const openGameCardModal = (g: InstalledGame) => {
    const existing = findOverrideForGame(g);
    setEditingGame(g);
    setModalOverrideOn(Boolean(existing));
    const res = existing?.resolution ?? draft.capture.resolution;
    const fps = existing?.fps ?? draft.capture.fps;
    setModalRes(res);
    setModalFps(fps);
    setModalTier(
      existing
        ? inferTierForBitrate(res, fps, existing.bitrate_kbps)
        : "standard"
    );
    setModalDur(existing?.replay_duration_secs ?? draft.capture.replay_duration_secs);
    setModalIgnored(isGameIgnored(g));
  };

  const saveGameCardModal = async () => {
    if (!editingGame) return;
    const g = editingGame;
    const gKey = normGameKey(g.name);
    const cleanedOverrides = (draft.games.overrides ?? []).filter(
      (o) =>
        !(
          (g.process_name &&
            o.process_name.toLowerCase() === g.process_name.toLowerCase()) ||
          (gKey && normGameKey(o.display_name) === gKey)
        )
    );
    const nextOverrides = modalOverrideOn
      ? [
          ...cleanedOverrides,
          {
            process_name: g.process_name || `${gKey}.exe`,
            display_name: g.name,
            resolution: modalRes,
            fps: modalFps,
            replay_duration_secs: modalDur,
            bitrate_kbps: overrideBitrateKbps(modalRes, modalFps, modalTier),
          },
        ]
      : cleanedOverrides;

    let nextIgnored = draft.games.ignored_executables ?? [];
    if (g.process_name) {
      const hasIt = nextIgnored.some(
        (x) => x.toLowerCase() === g.process_name.toLowerCase()
      );
      if (modalIgnored && !hasIt) {
        nextIgnored = [g.process_name, ...nextIgnored];
      } else if (!modalIgnored && hasIt) {
        nextIgnored = nextIgnored.filter(
          (x) => x.toLowerCase() !== g.process_name.toLowerCase()
        );
      }
    }

    setEditingGame(null);
    await persist({
      ...draft,
      games: {
        ...draft.games,
        overrides: nextOverrides,
        ignored_executables: nextIgnored,
      },
    });
    onNotify(
      modalOverrideOn
        ? `Saved custom settings for ${g.name}`
        : `Reset ${g.name} to global defaults`
    );
  };

  // Poll live WASAPI peak levels ONLY while the Audio settings section is visible
  useEffect(() => {
    const audioVisible = search.trim().length > 0 || section === "audio";
    if (!audioVisible || devices.length === 0) return;
    let cancelled = false;
    const ids = devices.map((d) => d.id);
    const tick = () => {
      api
        .getAudioLevels(ids)
        .then((lv) => {
          if (!cancelled) setAudioLevels(lv);
        })
        .catch(() => {});
    };
    tick();
    const handle = setInterval(tick, 120);
    return () => {
      cancelled = true;
      clearInterval(handle);
    };
  }, [section, search, devices]);

  useEffect(() => {
    if (
      manualCheckPhase === "checking" &&
      updateState.state !== "checking" &&
      updateState.state !== "idle"
    ) {
      if (checkTimerRef.current) clearTimeout(checkTimerRef.current);
      checkTimerRef.current = setTimeout(() => {
        setManualCheckPhase("checked");
        if (updateState.state === "up_to_date") {
          checkTimerRef.current = setTimeout(
            () => setManualCheckPhase("idle"),
            3200
          );
        }
      }, 450);
    }
  }, [updateState.state, manualCheckPhase]);

  const handleCheckUpdates = () => {
    if (
      manualCheckPhase === "checking" ||
      updateState.state === "checking" ||
      updateState.state === "downloading"
    ) {
      return;
    }
    setManualCheckPhase("checking");
    api.checkForUpdates().catch(() => setManualCheckPhase("idle"));
  };

  const persist = async (next: AppConfig) => {
    const seq = ++saveSeqRef.current;
    setDraft(next);
    try {
      const saved = await api.saveConfig(next);
      if (seq !== saveSeqRef.current) return;
      onConfigSaved(saved);
      setSavedVisible(true);
      if (saveTimerRef.current) clearTimeout(saveTimerRef.current);
      saveTimerRef.current = setTimeout(() => setSavedVisible(false), 1600);
    } catch (e) {
      if (seq !== saveSeqRef.current) return;
      setDraft(initial);
      onNotify(`Could not save setting: ${String(e)}`);
    }
  };

  const outputs = devices.filter((d) => d.kind === "output");
  const inputs = devices.filter((d) => d.kind === "input");
  const activeDrive = draft.storage.clips_dir.slice(0, 2).toUpperCase();
  const primaryDisplay =
    displays.find((d) => d.is_primary) ?? displays[0] ?? null;
  const has4kDisplay = displays.some(
    (d) => d.height >= 2160 || d.width >= 3840
  );

  // Storage breakdown by game for visual bar in Settings -> Storage
  const storageByGame = Array.from(
    clips.reduce((acc, c) => {
      const name = c.game_name || "Desktop";
      const prev = acc.get(name) ?? { bytes: 0, count: 0 };
      acc.set(name, {
        bytes: prev.bytes + c.file_size_bytes,
        count: prev.count + 1,
      });
      return acc;
    }, new Map<string, { bytes: number; count: number }>())
  )
    .map(([name, info]) => ({ name, ...info }))
    .sort((a, b) => b.bytes - a.bytes);
  const totalGameBytes = storageByGame.reduce((s, g) => s + g.bytes, 0);
  const BREAKDOWN_COLORS = [
    "bg-accent",
    "bg-sky-400",
    "bg-emerald-400",
    "bg-amber-400",
    "bg-rose-400",
    "bg-fuchsia-400",
  ];

  // Unique games present in the clip library for Manual Cleanup
  const cleanupGames = Array.from(
    clips.reduce((acc, c) => {
      acc.set(c.game_name, (acc.get(c.game_name) ?? 0) + 1);
      return acc;
    }, new Map<string, number>())
  ).sort((a, b) => b[1] - a[1]);

  const selectedTimeframe =
    CLEANUP_TIMEFRAMES.find((t) => t.value === cleanupTimeframe) ??
    CLEANUP_TIMEFRAMES[3];

  const matchingCleanupClips = clips.filter((c) => {
    if (cleanupGame !== "__all__" && c.game_name !== cleanupGame) return false;
    if (cleanupKeepFavorites && c.favorite) return false;
    if (selectedTimeframe.days !== null) {
      const cutoffMs =
        Date.now() - selectedTimeframe.days * 24 * 60 * 60 * 1000;
      const createdMs = Date.parse(c.created_at);
      if (!Number.isFinite(createdMs) || createdMs >= cutoffMs) return false;
    }
    return true;
  });

  const matchingCleanupBytes = matchingCleanupClips.reduce(
    (sum, c) => sum + c.file_size_bytes,
    0
  );

  const runManualCleanup = async () => {
    setCleaningUp(true);
    setCleanupConfirmOpen(false);
    try {
      const res = await api.cleanupClips(
        cleanupGame === "__all__" ? null : cleanupGame,
        selectedTimeframe.days,
        cleanupKeepFavorites
      );
      onClipsChanged();
      api
        .getStorageOverview(draft.storage.clips_dir)
        .then(setStorage)
        .catch(() => {});
      if (res.deleted_count > 0) {
        onNotify(
          `Cleaned up ${res.deleted_count} ${res.deleted_count === 1 ? "clip" : "clips"} (${formatBytes(res.freed_bytes)} freed)`
        );
      } else {
        onNotify("No matching clips found to remove");
      }
    } catch (e) {
      onNotify(`Cleanup failed: ${String(e)}`);
    } finally {
      setCleaningUp(false);
    }
  };

  // Command-palette search results ranked cleanly across all sections
  const paletteResults = (() => {
    const q = search.trim().toLowerCase();
    if (!q) return [];
    const tokens = q.split(/\s+/).filter(Boolean);
    return SETTINGS_INDEX.map((item) => {
      const titleL = item.title.toLowerCase();
      const hay = `${titleL} ${item.description.toLowerCase()} ${item.keywords.toLowerCase()} ${item.section}`;
      if (!tokens.every((t) => hay.includes(t))) return null;
      const score = titleL.startsWith(q)
        ? 3
        : titleL.includes(q)
          ? 2
          : 1;
      return { item, score };
    })
      .filter((x): x is { item: SettingSearchItem; score: number } => x !== null)
      .sort((a, b) => b.score - a.score)
      .slice(0, 8)
      .map((x) => x.item);
  })();

  useEffect(() => {
    setPaletteIdx(0);
  }, [search]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement | null;
      const inEditable =
        target instanceof HTMLInputElement ||
        target instanceof HTMLTextAreaElement ||
        target instanceof HTMLSelectElement ||
        Boolean(target?.isContentEditable);

      if (
        ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") ||
        (!inEditable && !e.ctrlKey && !e.metaKey && !e.altKey && e.key === "/")
      ) {
        e.preventDefault();
        searchInputRef.current?.focus();
        searchInputRef.current?.select();
        setPaletteOpen(true);
      }
    };
    const onClickOutside = (e: MouseEvent) => {
      if (
        searchBoxRef.current &&
        !searchBoxRef.current.contains(e.target as Node)
      ) {
        setPaletteOpen(false);
      }
    };
    window.addEventListener("keydown", onKey);
    window.addEventListener("mousedown", onClickOutside);
    return () => {
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("mousedown", onClickOutside);
    };
  }, []);

  const jumpToSetting = (item: SettingSearchItem) => {
    setSection(item.section);
    setSubTab(item.tab);
    setPaletteOpen(false);
    setSearch("");
    setHighlightedId(item.id);
    if (highlightTimerRef.current) clearTimeout(highlightTimerRef.current);
    highlightTimerRef.current = setTimeout(() => setHighlightedId(null), 1800);
    setTimeout(() => {
      const el = document.querySelector(`[data-setting-id="${item.id}"]`);
      if (el instanceof HTMLElement) {
        el.scrollIntoView({ behavior: "smooth", block: "center" });
      }
    }, 60);
  };

  const highlightRing = (id: string) =>
    highlightedId === id
      ? "ring-2 ring-accent/90 bg-accent/[0.08] transition-all duration-300"
      : "transition-all duration-300";

  const matchesSearch = (_keywords: string) => true;

  const showSection = (id: SettingsSection) => section === id;

  return (
    <div className="h-full flex flex-col overflow-hidden bg-surface-1">
      {/* Header */}
      <header className="px-7 py-4 border-b border-white/[0.06] flex items-center justify-between gap-4 shrink-0">
        <div className="flex items-center gap-3">
          <div>
            <h1 className="text-xl font-bold text-white tracking-tight">Settings</h1>
            <p className="text-xs text-zinc-400 mt-0.5">
              Changes apply immediately without restarting.
            </p>
          </div>
          {/* Always mounted, smooth opacity fade in/out with zero layout shift */}
          <span
            className={`px-2 py-0.5 rounded bg-emerald-500/15 text-emerald-400 text-xs font-semibold flex items-center gap-1 transition-opacity duration-300 ${
              savedVisible ? "opacity-100" : "opacity-0 pointer-events-none"
            }`}
          >
            <Check className="w-3 h-3" /> Saved
          </span>
        </div>

        <div className="flex items-center gap-2.5">
          <div ref={searchBoxRef} className="relative w-72">
            <Search className="w-4 h-4 text-zinc-500 absolute left-3 top-1/2 -translate-y-1/2 pointer-events-none" />
            <input
              ref={searchInputRef}
              type="text"
              placeholder="Find a setting..."
              value={search}
              onFocus={() => setPaletteOpen(true)}
              onChange={(e) => {
                setSearch(e.target.value);
                setPaletteOpen(true);
              }}
              onKeyDown={(e) => {
                if (e.key === "Escape") {
                  setPaletteOpen(false);
                  searchInputRef.current?.blur();
                } else if (e.key === "ArrowDown" && paletteResults.length > 0) {
                  e.preventDefault();
                  setPaletteIdx((i) => (i + 1) % paletteResults.length);
                } else if (e.key === "ArrowUp" && paletteResults.length > 0) {
                  e.preventDefault();
                  setPaletteIdx(
                    (i) => (i - 1 + paletteResults.length) % paletteResults.length
                  );
                } else if (e.key === "Enter" && paletteResults.length > 0) {
                  e.preventDefault();
                  jumpToSetting(paletteResults[paletteIdx] ?? paletteResults[0]);
                }
              }}
              className="w-full bg-surface-0 border border-white/[0.07] rounded-md pl-9 pr-16 py-2 text-xs text-zinc-100 placeholder:text-zinc-500 focus:outline-none focus:border-accent transition-colors"
            />
            {search.trim() ? (
              <button
                type="button"
                onClick={() => {
                  setSearch("");
                  searchInputRef.current?.focus();
                }}
                className="absolute right-2.5 top-1/2 -translate-y-1/2 p-1 rounded text-zinc-500 hover:text-zinc-200"
              >
                <X className="w-3.5 h-3.5" />
              </button>
            ) : (
              <span className="absolute right-2 top-1/2 -translate-y-1/2 flex items-center gap-1 pointer-events-none">
                <kbd className="px-1.5 py-0.5 rounded bg-surface-2 font-mono text-[10px] font-semibold text-zinc-400">
                  /
                </kbd>
                <kbd className="px-1.5 py-0.5 rounded bg-surface-2 font-mono text-[10px] font-semibold text-zinc-400">
                  Ctrl K
                </kbd>
              </span>
            )}

            {/* Command Palette Results Popover */}
            {paletteOpen && search.trim().length > 0 && (
              <div className="animate-menu-pop absolute right-0 mt-2 w-[26rem] max-w-[90vw] rounded-lg bg-surface-2 border border-white/[0.1] shadow-2xl shadow-black/60 overflow-hidden z-50">
                {paletteResults.length === 0 ? (
                  <div className="px-4 py-5 text-center text-xs text-zinc-500">
                    No settings matched &ldquo;{search.trim()}&rdquo;
                  </div>
                ) : (
                  <div className="py-1.5 max-h-80 overflow-y-auto">
                    {paletteResults.map((item, idx) => {
                      const secMeta = SECTIONS.find((s) => s.id === item.section);
                      const SecIcon = secMeta?.icon ?? Search;
                      const active = idx === paletteIdx;
                      return (
                        <button
                          key={item.id}
                          type="button"
                          onMouseEnter={() => setPaletteIdx(idx)}
                          onClick={() => jumpToSetting(item)}
                          className={`w-full px-3.5 py-2.5 text-left flex items-center justify-between gap-3 transition-colors ${
                            active ? "bg-accent/18 text-white" : "text-zinc-200 hover:bg-surface-2/80"
                          }`}
                        >
                          <div className="flex items-start gap-2.5 min-w-0">
                            <div
                              className={`w-7 h-7 rounded-lg flex items-center justify-center shrink-0 mt-0.5 ${
                                active
                                  ? "bg-accent/25 text-accent"
                                  : "bg-surface-2 text-zinc-400"
                              }`}
                            >
                              <SecIcon className="w-3.5 h-3.5" />
                            </div>
                            <div className="min-w-0">
                              <div className="text-xs font-semibold text-white truncate">
                                {item.title}
                              </div>
                              <div className="text-[11px] text-zinc-400 truncate mt-0.5">
                                {item.description}
                              </div>
                            </div>
                          </div>
                          <span className="px-2 py-0.5 rounded-md bg-surface-0 border border-zinc-800 text-[10px] font-semibold text-zinc-400 shrink-0">
                            {secMeta?.label}
                          </span>
                        </button>
                      );
                    })}
                  </div>
                )}
              </div>
            )}
          </div>
          <button
            type="button"
            onClick={onRerunWizard}
            className="px-3 py-2 rounded-md bg-surface-2 hover:bg-surface-3 text-xs font-semibold text-zinc-200 hover:text-white flex items-center gap-1.5 transition-colors"
          >
            <Sparkles className="w-3.5 h-3.5 text-zinc-400" />
            Setup Wizard
          </button>
        </div>
      </header>

      <div className="flex-1 overflow-hidden flex">
        {/* Sub-nav: clean fixed 7-item category rail (zero layout shift) */}
        <nav className="w-52 bg-[#17181d] border-r border-white/[0.06] p-3 space-y-4 overflow-y-auto shrink-0">
          {(["Capture", "Preferences"] as const).map((groupName) => (
            <div key={groupName} className="space-y-0.5">
              <div className="px-2.5 pb-1 text-[10px] font-semibold uppercase tracking-wider text-zinc-500">
                {groupName}
              </div>
              {SECTIONS.filter((s) => s.group === groupName).map((s) => {
                const Icon = s.icon;
                const active = section === s.id;
                return (
                  <button
                    key={s.id}
                    type="button"
                    onClick={() => selectSection(s.id)}
                    className={`w-full flex items-center gap-2.5 px-2.5 py-2 rounded-md text-xs font-medium transition-colors ${
                      active
                        ? "bg-white/[0.09] text-white font-semibold"
                        : "text-zinc-400 hover:text-zinc-100 hover:bg-white/[0.04]"
                    }`}
                  >
                    <Icon
                      className={`w-4 h-4 ${active ? "text-white" : "text-zinc-500"}`}
                    />
                    {s.label}
                  </button>
                );
              })}
            </div>
          ))}
        </nav>

        {/* Right column: pinned section header (fixed position across every tab) + underline sub-tabs */}
        <div className="flex-1 min-w-0 flex flex-col overflow-hidden">
          {(() => {
            const activeMeta = SECTIONS.find((s) => s.id === section) ?? SECTIONS[0];
            const tabs = SECTION_TABS[section] ?? [];
            return (
              <div className="px-10 pt-6 border-b border-white/[0.06] bg-surface-1 shrink-0">
                <div className="max-w-3xl mx-auto">
                  <div
                    className={`flex items-start justify-between gap-4 ${
                      tabs.length > 1 ? "pb-3.5" : "pb-4"
                    }`}
                  >
                    <div>
                      <h2 className="text-lg font-bold text-white tracking-tight">
                        {activeMeta.title}
                      </h2>
                      <p className="text-xs text-zinc-400 mt-0.5">
                        {activeMeta.subtitle}
                      </p>
                    </div>
                    {section === "storage" && storage && (
                      <span className="px-3 py-1.5 rounded-md bg-surface-2 text-xs text-zinc-400 shrink-0 tabular-nums">
                        Using{" "}
                        <strong className="text-white font-mono">
                          {formatBytes(storage.clippy_used_bytes)}
                        </strong>{" "}
                        · {storage.clip_count} clips
                      </span>
                    )}
                  </div>

                  {tabs.length > 1 && (
                    <div className="flex items-center gap-6 overflow-x-auto -mb-px">
                      {tabs.map((t) => {
                        const active = subTab === t.id;
                        return (
                          <button
                            key={t.id}
                            type="button"
                            onClick={() => {
                              setSubTab(t.id);
                              scrollBodyRef.current?.scrollTo({ top: 0 });
                            }}
                            className={`pb-2.5 pt-1 text-xs font-medium whitespace-nowrap border-b-2 transition-colors ${
                              active
                                ? "border-accent text-white font-semibold"
                                : "border-transparent text-zinc-400 hover:text-zinc-100"
                            }`}
                          >
                            {t.label}
                          </button>
                        );
                      })}
                    </div>
                  )}
                </div>
              </div>
            );
          })()}

          {/* Body — clean spacious desktop Settings layout */}
          <div
            ref={scrollBodyRef}
            className="flex-1 overflow-y-auto px-10 py-6"
          >
          <div key={`${section}-${subTab}`} className="max-w-3xl mx-auto space-y-5 animate-panel-in">
          {/* CAPTURE */}
          {showSection("capture") &&
            matchesSearch(
              "capture quality resolution fps bitrate format 720p 1080p 1440p 2160p 4k duration length cursor sound notification alert display monitor desktop screen av1 hevc hdr tone mapping"
            ) && (
              <section className="space-y-5">
                {subTab === "quality" && (
                  <>
                <div className="text-[10px] font-semibold uppercase tracking-wider text-zinc-500 -mb-2.5">
                  Video Quality
                </div>

                <div
                  data-setting-id="capture-resolution"
                  className={`rounded-lg bg-surface-2 divide-y divide-white/[0.06] ${highlightRing("capture-resolution")}`}
                >
                  <div className="px-4 py-3 flex items-center justify-between gap-4 flex-wrap">
                    <div>
                      <div className="text-xs font-semibold text-zinc-100">Resolution</div>
                      <div className="text-[11px] text-zinc-400 mt-0.5">
                        Higher looks sharper; 720p keeps clips small and fast to share.
                      </div>
                    </div>
                    <div className="inline-flex p-0.5 rounded-md bg-surface-0">
                      {(
                        [
                          { value: "p720", label: "720p" },
                          { value: "p1080", label: "1080p" },
                          { value: "p1440", label: "1440p" },
                          { value: "p2160", label: "4K" },
                          {
                            value: "native",
                            label: primaryDisplay ? "Native" : "Native",
                          },
                        ] as const
                      ).map((opt) => {
                        const active = draft.capture.resolution === opt.value;
                        return (
                          <button
                            key={opt.value}
                            type="button"
                            title={
                              opt.value === "native" && primaryDisplay
                                ? `Native (${primaryDisplay.width}×${primaryDisplay.height})`
                                : opt.value === "p2160" && has4kDisplay
                                  ? "Matches your 4K display"
                                  : undefined
                            }
                            onClick={() =>
                              persist({
                                ...draft,
                                capture: {
                                  ...draft.capture,
                                  preset: "custom",
                                  resolution: opt.value,
                                  bitrate_kbps: recommendedBitrateKbps(
                                    opt.value,
                                    draft.capture.fps
                                  ),
                                },
                              })
                            }
                            className={`px-2.5 py-1.5 rounded text-xs font-semibold transition-colors ${
                              active
                                ? "bg-accent text-white"
                                : "text-zinc-400 hover:text-zinc-100"
                            }`}
                          >
                            {opt.label}
                          </button>
                        );
                      })}
                    </div>
                  </div>

                  <div className="px-4 py-3 flex items-center justify-between gap-4 flex-wrap">
                    <div>
                      <div className="text-xs font-semibold text-zinc-100">Framerate</div>
                      <div className="text-[11px] text-zinc-400 mt-0.5">
                        60 fps is smooth for most games; 120–240 fps for high-refresh play.
                      </div>
                    </div>
                    <div className="inline-flex p-0.5 rounded-md bg-surface-0">
                      {([30, 60, 120, 144, 240] as const).map((fps) => {
                        const active = draft.capture.fps === fps;
                        return (
                          <button
                            key={fps}
                            type="button"
                            onClick={() =>
                              persist({
                                ...draft,
                                capture: {
                                  ...draft.capture,
                                  fps,
                                  bitrate_kbps: recommendedBitrateKbps(
                                    draft.capture.resolution,
                                    fps
                                  ),
                                },
                              })
                            }
                            className={`px-2.5 py-1.5 rounded text-xs font-semibold tabular-nums transition-colors ${
                              active
                                ? "bg-accent text-white"
                                : "text-zinc-400 hover:text-zinc-100"
                            }`}
                          >
                            {fps}
                          </button>
                        );
                      })}
                    </div>
                  </div>
                </div>

                <div className="rounded-lg bg-surface-2 divide-y divide-white/[0.06]">
                  <div
                    data-setting-id="capture-length"
                    className={`px-4 py-3.5 space-y-2.5 ${highlightRing("capture-length")}`}
                  >
                    <div className="flex justify-between text-xs">
                      <span className="font-semibold text-zinc-100">
                        Clip Length
                      </span>
                      <span className="font-mono font-semibold text-zinc-200 tabular-nums">
                        {formatLengthLabel(draft.capture.replay_duration_secs)}
                      </span>
                    </div>
                    <div className="grid grid-cols-7 gap-1 p-1 rounded-md bg-surface-0">
                      {DURATIONS.map((d) => {
                        const active =
                          draft.capture.replay_duration_secs === d.secs;
                        return (
                          <button
                            key={d.secs}
                            type="button"
                            onClick={() =>
                              persist({
                                ...draft,
                                capture: {
                                  ...draft.capture,
                                  replay_duration_secs: d.secs,
                                },
                              })
                            }
                            className={`py-1.5 rounded text-xs font-semibold transition-colors ${
                              active
                                ? "bg-accent text-white"
                                : "text-zinc-400 hover:text-zinc-100"
                            }`}
                          >
                            {d.label}
                          </button>
                        );
                      })}
                    </div>
                  </div>

                  {/* Quick Full-Session Recording toggle right beneath Clip Length for easy discovery */}
                  <div className="px-4 py-3.5 flex items-center justify-between gap-4">
                    <div>
                      <div className="text-xs font-semibold text-zinc-100">
                        Auto-Record Full Game Sessions
                      </div>
                      <div className="text-[11px] text-zinc-400 mt-0.5">
                        Automatically record from game launch to close while Instant Replay clips still work.{" "}
                        <button
                          type="button"
                          onClick={() => setSubTab("modes")}
                          className="text-accent hover:underline font-medium"
                        >
                          Split options
                        </button>
                      </div>
                    </div>
                    <ToggleSwitch
                      checked={draft.capture.full_session_recording ?? false}
                      onChange={(v) =>
                        persist({
                          ...draft,
                          capture: { ...draft.capture, full_session_recording: v },
                        })
                      }
                      ariaLabel="Auto-Record Full Game Sessions"
                    />
                  </div>
                </div>

                {/* Collapsible Advanced Video Options (Codec + Bitrate) so casual setup stays uncluttered */}
                <div className="rounded-lg bg-surface-2 border border-white/[0.06] overflow-hidden">
                  <button
                    type="button"
                    aria-expanded={showAdvancedVideo || highlightedId === "capture-bitrate"}
                    onClick={() => setShowAdvancedVideo((v) => !v)}
                    className="w-full px-4 py-3 flex items-center justify-between gap-3 text-left hover:bg-white/[0.03] transition-colors"
                  >
                    <div>
                      <div className="text-xs font-semibold text-zinc-100">
                        Advanced Video Options
                      </div>
                      <div className="text-[11px] text-zinc-400 mt-0.5 tabular-nums">
                        {draft.capture.codec.toUpperCase()} · {(draft.capture.bitrate_kbps / 1000).toFixed(0)} Mbps
                        {estimate ? ` · ~${estimate.clip_file_mb.toFixed(0)} MB per clip` : ""}
                      </div>
                    </div>
                    <ChevronDown
                      className={`w-4 h-4 text-zinc-400 transition-transform ${
                        showAdvancedVideo || highlightedId === "capture-bitrate"
                          ? "rotate-180 text-white"
                          : ""
                      }`}
                    />
                  </button>

                  {(showAdvancedVideo || highlightedId === "capture-bitrate") && (
                    <div className="border-t border-white/[0.06] divide-y divide-white/[0.06]">
                      <div className="px-4 py-3 flex items-center justify-between gap-4 flex-wrap">
                        <div>
                          <div className="text-xs font-semibold text-zinc-100">Video Format</div>
                          <div className="text-[11px] text-zinc-400 mt-0.5">
                            H.264 plays everywhere; H.265 &amp; AV1 save disk space.
                          </div>
                        </div>
                        <Select
                          className="w-48"
                          value={draft.capture.codec}
                          onChange={(codec) =>
                            persist({
                              ...draft,
                              capture: { ...draft.capture, codec },
                            })
                          }
                          options={[
                            {
                              value: "h264",
                              label: "H.264",
                              hint: "Best compatibility everywhere",
                            },
                            {
                              value: "hevc",
                              label: "H.265 / HEVC",
                              hint:
                                hwCaps && !hwCaps.hevc
                                  ? "Not supported on this GPU"
                                  : "Smaller files, sharp quality",
                              disabled: hwCaps ? !hwCaps.hevc : false,
                            },
                            {
                              value: "av1",
                              label: "AV1",
                              hint:
                                hwCaps && !hwCaps.av1
                                  ? "Requires RTX 40/50, RX 7000+, or Intel Arc"
                                  : "Crispest quality & smallest files",
                              disabled: hwCaps ? !hwCaps.av1 : false,
                            },
                          ]}
                        />
                      </div>

                      <div
                        data-setting-id="capture-bitrate"
                        className={`px-4 py-3.5 space-y-3 ${highlightRing("capture-bitrate")}`}
                      >
                    <div className="flex items-center justify-between text-xs">
                      <span className="font-semibold text-zinc-100">
                        Bitrate
                      </span>
                      <div className="flex items-center gap-2">
                        {(() => {
                          const info = describeBitrate(
                            draft.capture.bitrate_kbps,
                            draft.capture.resolution,
                            draft.capture.fps
                          );
                          return (
                            <span className="text-[11px] text-zinc-400">
                              {info.tag}
                            </span>
                          );
                        })()}
                        <span className="font-mono font-semibold text-white tabular-nums">
                          {(draft.capture.bitrate_kbps / 1000).toFixed(0)} Mbps
                        </span>
                      </div>
                    </div>

                    {/* Resolution-aware preset buttons (flat, zero glow) */}
                    <div className="grid grid-cols-4 gap-1 p-1 rounded-md bg-surface-0">
                      {bitratePresetOptions(
                        draft.capture.resolution,
                        draft.capture.fps
                      ).map((tier) => {
                        const active = draft.capture.bitrate_kbps === tier.kbps;
                        return (
                          <button
                            key={tier.id}
                            type="button"
                            onClick={() =>
                              persist({
                                ...draft,
                                capture: {
                                  ...draft.capture,
                                  preset: "custom",
                                  bitrate_kbps: tier.kbps,
                                },
                              })
                            }
                            className={`px-2 py-1.5 rounded text-center transition-colors ${
                              active
                                ? "bg-accent text-white"
                                : "text-zinc-400 hover:text-zinc-100 hover:bg-white/[0.04]"
                            }`}
                          >
                            <div className="text-[11px] font-semibold leading-tight">
                              {tier.label}
                            </div>
                            <div
                              className={`text-[10px] font-mono tabular-nums mt-0.5 ${
                                active ? "text-white/80" : "text-zinc-500"
                              }`}
                            >
                              {(tier.kbps / 1000).toFixed(0)} Mbps
                            </div>
                          </button>
                        );
                      })}
                    </div>

                    <input
                      type="range"
                      min={4000}
                      max={80000}
                      step={2000}
                      value={draft.capture.bitrate_kbps}
                      style={{
                        background: `linear-gradient(to right, #7c5cff ${((draft.capture.bitrate_kbps - 4000) / (80000 - 4000)) * 100}%, #131418 ${((draft.capture.bitrate_kbps - 4000) / (80000 - 4000)) * 100}%)`,
                      }}
                      onChange={(e) => {
                        const val = Number(e.target.value);
                        setDraft((prev) => ({
                          ...prev,
                          capture: {
                            ...prev.capture,
                            preset: "custom",
                            bitrate_kbps: val,
                          },
                        }));
                      }}
                      onPointerUp={(e) => {
                        const val = Number(e.currentTarget.value);
                        persist({
                          ...draft,
                          capture: {
                            ...draft.capture,
                            preset: "custom",
                            bitrate_kbps: val,
                          },
                        });
                      }}
                      onKeyUp={(e) => {
                        const val = Number(e.currentTarget.value);
                        persist({
                          ...draft,
                          capture: {
                            ...draft.capture,
                            preset: "custom",
                            bitrate_kbps: val,
                          },
                        });
                      }}
                      className="w-full h-1 rounded-full clippy-slider"
                    />

                    {estimate && (
                      <div className="flex items-center gap-6 pt-1 text-[11px] text-zinc-400 tabular-nums">
                        <span>
                          Est. clip size:{" "}
                          <strong className="text-zinc-200 font-mono">
                            ~{estimate.clip_file_mb.toFixed(0)} MB
                          </strong>
                        </span>
                        <span>
                          Background RAM:{" "}
                          <strong className="text-zinc-200 font-mono">
                            ~{estimate.ram_buffer_mb.toFixed(0)} MB
                          </strong>
                        </span>
                      </div>
                    )}
                  </div>
                    </div>
                  )}
                </div>
                  </>
                )}

                {subTab === "source" && (
                  <>
                <div className="text-[10px] font-semibold uppercase tracking-wider text-zinc-500 -mb-2.5">
                  Source &amp; Behavior
                </div>
                <div
                  data-setting-id="capture-source"
                  className={`rounded-lg bg-surface-2 divide-y divide-white/[0.06] ${highlightRing("capture-source")}`}
                >
                  <div className="px-4 py-3.5 flex items-center justify-between gap-4 flex-wrap">
                    <div className="min-w-0 flex-1">
                      <div className="text-xs font-semibold text-zinc-100">
                        Capture Source
                      </div>
                      <div className="text-[11px] text-zinc-400 mt-0.5">
                        {draft.capture.capture_mode === "active_game"
                          ? "Records only the game window. Keeps notifications, Discord, and alt-tabbed apps private."
                          : "Records the full monitor your game is on, including overlays and notifications. Clips still auto-tag with the game."}
                      </div>
                    </div>
                    <div className="inline-flex p-0.5 rounded-md bg-surface-0 shrink-0">
                      {(
                        [
                          { value: "active_game", label: "Game Window" },
                          { value: "primary_monitor", label: "Full Screen" },
                        ] as const
                      ).map((opt) => {
                        const active = draft.capture.capture_mode === opt.value;
                        return (
                          <button
                            key={opt.value}
                            type="button"
                            onClick={() =>
                              persist({
                                ...draft,
                                capture: {
                                  ...draft.capture,
                                  capture_mode: opt.value,
                                },
                              })
                            }
                            className={`px-3 py-1.5 rounded text-xs font-semibold transition-colors ${
                              active
                                ? "bg-accent text-white"
                                : "text-zinc-400 hover:text-zinc-100"
                            }`}
                          >
                            {opt.label}
                          </button>
                        );
                      })}
                    </div>
                  </div>

                  <div className="px-4 py-3.5 flex items-center justify-between gap-4 flex-wrap">
                    <div>
                      <div className="text-xs font-semibold text-zinc-100">
                        Capture Display
                      </div>
                      <div className="text-[11px] text-zinc-400 mt-0.5">
                        Fallback monitor when no game is running. Full Screen automatically follows your game's monitor.
                      </div>
                    </div>
                    <Select
                      className="w-64"
                      value={draft.capture.display_id ?? ""}
                      onChange={(val) =>
                        persist({
                          ...draft,
                          capture: {
                            ...draft.capture,
                            display_id: val ? val : null,
                          },
                        })
                      }
                      options={[
                        { value: "", label: "Windows Primary Display (Default)" },
                        ...displays.map((d) => ({
                          value: d.id,
                          label: d.is_primary ? `${d.name} (Primary)` : d.name,
                        })),
                      ]}
                    />
                  </div>

                  {[
                    {
                      settingId: "capture-game-only",
                      label: "Only Capture While a Game Is Running",
                      sub: "Stay idle (0% GPU) on Desktop and start automatically when a game launches.",
                      val: draft.capture.only_capture_games ?? false,
                      onChange: (v: boolean) =>
                        persist({
                          ...draft,
                          capture: { ...draft.capture, only_capture_games: v },
                        }),
                    },
                    {
                      label: "Auto HDR Tone-Mapping",
                      sub: hwCaps?.hdr_display_active
                        ? "HDR display active. Automatically converts HDR gameplay into accurate colors."
                        : "Automatically converts HDR gameplay into vibrant colors instead of washed-out footage.",
                      val: draft.capture.hdr_tone_mapping ?? true,
                      onChange: (v: boolean) =>
                        persist({
                          ...draft,
                          capture: { ...draft.capture, hdr_tone_mapping: v },
                        }),
                    },
                    {
                      settingId: "capture-cursor",
                      label: "Show Mouse Cursor",
                      sub: "Include your mouse pointer inside saved clips.",
                      val: draft.capture.capture_cursor,
                      onChange: (v: boolean) =>
                        persist({
                          ...draft,
                          capture: { ...draft.capture, capture_cursor: v },
                        }),
                    },
                  ].map((item) => (
                    <div
                      key={item.label}
                      data-setting-id={"settingId" in item ? item.settingId : undefined}
                      className={`flex items-center justify-between gap-4 px-4 py-3.5 ${
                        "settingId" in item && item.settingId
                          ? highlightRing(item.settingId)
                          : ""
                      }`}
                    >
                      <div>
                        <div className="text-xs font-semibold text-zinc-100">
                          {item.label}
                        </div>
                        <div className="text-[11px] text-zinc-400 mt-0.5">
                          {item.sub}
                        </div>
                      </div>
                      <ToggleSwitch
                        checked={item.val}
                        onChange={item.onChange}
                        ariaLabel={item.label}
                      />
                    </div>
                  ))}
                </div>
                  </>
                )}

                {subTab === "modes" && (
                  <>
                <div className="text-[10px] font-semibold uppercase tracking-wider text-zinc-500 -mb-2.5">
                  Recording Modes &amp; Hands-Free
                </div>
                <div className="rounded-lg bg-surface-2 divide-y divide-white/[0.06]">
                  <div
                    data-setting-id="capture-full-session"
                    className={`px-4 py-3.5 space-y-3 ${highlightRing("capture-full-session")}`}
                  >
                    <div className="flex items-center justify-between gap-4">
                      <div>
                        <div className="text-xs font-semibold text-zinc-100">
                          Full Session Recording
                        </div>
                        <div className="text-[11px] text-zinc-400 mt-0.5">
                          Auto-record entire game sessions from launch to close — either as one continuous file or split into clean parts.
                        </div>
                      </div>
                      <ToggleSwitch
                        checked={draft.capture.full_session_recording ?? false}
                        onChange={(v) =>
                          persist({
                            ...draft,
                            capture: { ...draft.capture, full_session_recording: v },
                          })
                        }
                        ariaLabel="Full Session Recording"
                      />
                    </div>
                    {(draft.capture.full_session_recording ?? false) && (
                      <div className="pt-3 border-t border-white/[0.06] flex flex-wrap items-center justify-between gap-3">
                        <div>
                          <div className="text-[11px] font-semibold text-zinc-200">
                            Auto-Split Interval
                          </div>
                          <div className="text-[11px] text-zinc-500">
                            {(draft.capture.full_session_split_mins ?? 15) === 0
                              ? "Records the whole session into one single file until the game closes."
                              : "Saves a new part automatically. Instant Replay clips still work while recording."}
                          </div>
                        </div>
                        <div className="inline-flex p-0.5 rounded-md bg-surface-0">
                          {[0, 5, 10, 15, 30, 60].map((mins) => {
                            const active = (draft.capture.full_session_split_mins ?? 15) === mins;
                            return (
                              <button
                                key={mins}
                                type="button"
                                onClick={() =>
                                  persist({
                                    ...draft,
                                    capture: {
                                      ...draft.capture,
                                      full_session_split_mins: mins,
                                    },
                                  })
                                }
                                className={`px-2.5 py-1 rounded text-xs font-semibold transition-colors ${
                                  active
                                    ? "bg-accent text-white"
                                    : "text-zinc-400 hover:text-zinc-100"
                                }`}
                              >
                                {mins === 0 ? "Off (1 file)" : `${mins}m`}
                              </button>
                            );
                          })}
                        </div>
                      </div>
                    )}
                  </div>

                  <div
                    data-setting-id="capture-voice-clip"
                    className={`px-4 py-3.5 space-y-3 ${highlightRing("capture-voice-clip")}`}
                  >
                    <div className="flex items-center justify-between gap-4">
                      <div>
                        <div className="flex items-center gap-2">
                          <span className="text-xs font-semibold text-zinc-100">
                            Voice Clip Command
                          </span>
                          <span className="px-1.5 py-0.2 rounded bg-amber-500/15 text-[9px] font-bold uppercase tracking-wide text-amber-300">
                            Beta
                          </span>
                        </div>
                        <div className="text-[11px] text-zinc-400 mt-0.5">
                          Say your wake phrase hands-free to save a clip using Windows offline speech recognition.
                        </div>
                      </div>
                      <ToggleSwitch
                        checked={draft.capture.voice_clip_enabled ?? false}
                        onChange={(v) =>
                          persist({
                            ...draft,
                            capture: { ...draft.capture, voice_clip_enabled: v },
                          })
                        }
                        ariaLabel="Voice Clip Command"
                      />
                    </div>

                    {(draft.capture.voice_clip_enabled ?? false) && (
                      <div className="pt-3 border-t border-white/[0.06] flex flex-wrap items-center justify-between gap-3">
                        <div>
                          <div className="text-[11px] font-semibold text-zinc-200">
                            Wake Phrase
                          </div>
                          <div className="text-[11px] text-zinc-500">
                            Short 2–4 word phrases work best (8s cooldown between saves).
                          </div>
                        </div>
                        <input
                          type="text"
                          value={draft.capture.voice_clip_phrase ?? "clippy clip that"}
                          maxLength={48}
                          onChange={(e) =>
                            setDraft((prev) => ({
                              ...prev,
                              capture: {
                                ...prev.capture,
                                voice_clip_phrase: e.target.value,
                              },
                            }))
                          }
                          onBlur={() =>
                            persist({
                              ...draft,
                              capture: {
                                ...draft.capture,
                                voice_clip_phrase:
                                  draft.capture.voice_clip_phrase?.trim() ||
                                  "clippy clip that",
                              },
                            })
                          }
                          placeholder="clippy clip that"
                          className="w-56 px-3 py-1.5 rounded-md bg-surface-0 border border-white/[0.08] focus:border-accent focus:outline-none text-xs font-medium text-zinc-100"
                        />
                      </div>
                    )}
                  </div>
                </div>
                  </>
                )}

                {subTab === "alerts" && (
                  <>
                <div className="text-[10px] font-semibold uppercase tracking-wider text-zinc-500 -mb-2.5">
                  Alerts &amp; Sounds
                </div>
                <div className="rounded-lg bg-surface-2 divide-y divide-white/[0.06]">
                  {[
                    {
                      settingId: "capture-notifications",
                      label: "In-Game Clip Notification",
                      sub: "Show a subtle banner over your game when a clip saves.",
                      val: draft.capture.show_clip_notification,
                      onChange: (v: boolean) =>
                        persist({
                          ...draft,
                          capture: {
                            ...draft.capture,
                            show_clip_notification: v,
                          },
                        }),
                    },
                    {
                      settingId: "capture-rec-pill",
                      label: "Long Recording Corner Indicator",
                      sub: "Show a tiny pulsing REC timer pill in the corner while Long Recording is active.",
                      val: draft.capture.show_recording_indicator ?? false,
                      onChange: (v: boolean) =>
                        persist({
                          ...draft,
                          capture: {
                            ...draft.capture,
                            show_recording_indicator: v,
                          },
                        }),
                    },
                    {
                      settingId: "capture-sound",
                      label: "Clip Saved Sound",
                      sub: "Play a soft chime when a clip is saved.",
                      val: draft.capture.save_sound,
                      onChange: (v: boolean) =>
                        persist({
                          ...draft,
                          capture: { ...draft.capture, save_sound: v },
                        }),
                    },
                  ].map((item) => (
                    <div
                      key={item.label}
                      data-setting-id={item.settingId}
                      className={`flex items-center justify-between gap-4 px-4 py-3.5 ${highlightRing(item.settingId)}`}
                    >
                      <div>
                        <div className="text-xs font-semibold text-zinc-100">
                          {item.label}
                        </div>
                        <div className="text-[11px] text-zinc-400 mt-0.5">
                          {item.sub}
                        </div>
                      </div>
                      <ToggleSwitch
                        checked={item.val}
                        onChange={item.onChange}
                        ariaLabel={item.label}
                      />
                    </div>
                  ))}

                  {(draft.capture.show_clip_notification ||
                    draft.capture.show_recording_indicator) && (
                    <div
                      data-setting-id="capture-overlay-pos"
                      className={`flex items-center justify-between gap-4 px-4 py-3.5 ${highlightRing("capture-overlay-pos")}`}
                    >
                      <div>
                        <div className="text-xs font-semibold text-zinc-100">
                          Overlay Corner Position
                        </div>
                        <div className="text-[11px] text-zinc-400 mt-0.5">
                          Choose which screen corner in-game popups and the REC pill appear in.
                        </div>
                      </div>
                      <Select<ToastPosition>
                        className="w-44"
                        value={draft.capture.toast_position ?? "top_right"}
                        onChange={(toast_position) =>
                          persist({
                            ...draft,
                            capture: { ...draft.capture, toast_position },
                          })
                        }
                        options={[
                          { value: "top_right", label: "Top Right" },
                          { value: "bottom_right", label: "Bottom Right" },
                          { value: "top_left", label: "Top Left" },
                          { value: "bottom_left", label: "Bottom Left" },
                        ]}
                      />
                    </div>
                  )}

                  {draft.capture.save_sound && (
                    <div className="px-4 py-3.5 space-y-3">
                      <div className="space-y-2">
                        <div className="flex items-center justify-between text-xs">
                          <div>
                            <div className="font-semibold text-zinc-100">
                              Save Sound Volume
                            </div>
                            <div className="text-[11px] text-zinc-400 mt-0.5">
                              Adjust how loud the clip-saved sound plays.
                            </div>
                          </div>
                          <span className="font-mono font-semibold text-zinc-200 tabular-nums">
                            {Math.round((draft.capture.save_sound_volume ?? 0.8) * 100)}%
                          </span>
                        </div>
                        <input
                          type="range"
                          min={0.1}
                          max={1}
                          step={0.05}
                          value={draft.capture.save_sound_volume ?? 0.8}
                          onChange={(e) => {
                            const val = parseFloat(e.target.value);
                            setDraft((prev) => ({
                              ...prev,
                              capture: {
                                ...prev.capture,
                                save_sound_volume: val,
                              },
                            }));
                          }}
                          onPointerUp={(e) => {
                            const val = parseFloat(e.currentTarget.value);
                            persist({
                              ...draft,
                              capture: {
                                ...draft.capture,
                                save_sound_volume: val,
                              },
                            });
                          }}
                          onKeyUp={(e) => {
                            const val = parseFloat(e.currentTarget.value);
                            persist({
                              ...draft,
                              capture: {
                                ...draft.capture,
                                save_sound_volume: val,
                              },
                            });
                          }}
                          className="w-full clippy-slider"
                        />
                      </div>

                      <div className="pt-2.5 border-t border-white/[0.06] flex flex-wrap items-center justify-between gap-3">
                        <div className="flex items-center gap-2.5 min-w-0">
                          <div className="w-7 h-7 rounded-md bg-surface-0 text-zinc-300 flex items-center justify-center shrink-0">
                            <Music className="w-3.5 h-3.5" />
                          </div>
                          <div className="min-w-0">
                            <div className="text-xs font-semibold text-zinc-100 truncate">
                              {draft.capture.save_sound_custom_name || "Default Clippy Chime"}
                            </div>
                            <div className="text-[11px] text-zinc-500">
                              Custom audio file (.wav, .mp3, .ogg, up to 5s)
                            </div>
                          </div>
                        </div>

                        <div className="flex items-center gap-1.5 shrink-0">
                          <button
                            type="button"
                            onClick={() =>
                              api
                                .previewSaveSound(
                                  draft.capture.save_sound_volume ?? 0.8,
                                  draft.capture.save_sound_custom_path ?? null
                                )
                                .catch(() => {})
                            }
                            className="px-2.5 py-1.5 rounded-md bg-surface-0 hover:bg-surface-3 text-[11px] font-semibold text-zinc-200 flex items-center gap-1 transition-colors"
                          >
                            <Play className="w-3 h-3 text-emerald-400 fill-emerald-400" />
                            Test
                          </button>
                          <button
                            type="button"
                            onClick={async () => {
                              const picked = await api.pickCustomSound();
                              if (!picked) return;
                              try {
                                const cachedPath =
                                  await api.prepareCustomSaveSound(picked);
                                const fileName =
                                  picked.split(/[\\/]/).pop() || "Custom Sound";
                                await persist({
                                  ...draft,
                                  capture: {
                                    ...draft.capture,
                                    save_sound_custom_path: cachedPath,
                                    save_sound_custom_name: fileName,
                                  },
                                });
                                api
                                  .previewSaveSound(
                                    draft.capture.save_sound_volume ?? 0.8,
                                    cachedPath
                                  )
                                  .catch(() => {});
                                onNotify(`Custom clip sound set to ${fileName}`);
                              } catch (err) {
                                onNotify(`Could not load sound: ${String(err)}`);
                              }
                            }}
                            className="px-2.5 py-1.5 rounded-md bg-accent hover:bg-accent-hover text-[11px] font-semibold text-white transition-colors"
                          >
                            Choose File
                          </button>
                          {draft.capture.save_sound_custom_path && (
                            <button
                              type="button"
                              onClick={() =>
                                persist({
                                  ...draft,
                                  capture: {
                                    ...draft.capture,
                                    save_sound_custom_path: null,
                                    save_sound_custom_name: null,
                                  },
                                })
                              }
                              title="Reset to default Clippy chime"
                              className="p-1.5 rounded-md bg-surface-0 hover:bg-surface-3 text-zinc-400 hover:text-white transition-colors"
                            >
                              <RotateCcw className="w-3 h-3" />
                            </button>
                          )}
                        </div>
                      </div>
                    </div>
                  )}
                </div>
                  </>
                )}
              </section>
            )}

          {/* AUDIO — Grouped cleanly into Output (Game & Desktop) and Input (Microphone) */}
          {showSection("audio") &&
            matchesSearch(
              "audio input output mic microphone speaker headset volume device track mute youtube music spotify chrome browser exclude app game only discord noise gate push to talk meter"
            ) && (
              <section className="space-y-5">
                {/* OUTPUT SUB-CATEGORY */}
                {subTab === "output" && (
                  <>
                <div
                  data-setting-id="audio-devices"
                  className={`text-[10px] font-semibold uppercase tracking-wider text-zinc-500 -mb-2.5 scroll-mt-4 ${highlightRing("audio-devices")}`}
                >
                  Output (Game &amp; Desktop)
                </div>

                <AudioDevicePicker
                  title="Output Devices"
                  subtitle="Select 1 or more outputs (e.g. Game headset + Chat output)"
                  kind="output"
                  devices={outputs}
                  selectedIds={draft.audio.output_device_ids ?? []}
                  deviceGains={draft.audio.device_gains ?? {}}
                  levels={audioLevels}
                  onChangeSelected={(output_device_ids) =>
                    persist({
                      ...draft,
                      audio: {
                        ...draft.audio,
                        output_device_ids,
                        output_device_id: output_device_ids[0] ?? null,
                      },
                    })
                  }
                  onChangeGain={(id, gain) =>
                    persist({
                      ...draft,
                      audio: {
                        ...draft.audio,
                        device_gains: {
                          ...(draft.audio.device_gains ?? {}),
                          [id]: gain,
                        },
                      },
                    })
                  }
                />

                {/* App Audio Filtering — Output routing */}
                <div className="rounded-lg bg-surface-2 divide-y divide-white/[0.06]">
                  <div
                    data-setting-id="audio-game-only"
                    className={`flex items-center justify-between gap-4 px-4 py-3.5 ${highlightRing("audio-game-only")}`}
                  >
                    <div>
                      <div className="text-xs font-semibold text-zinc-100">
                        Record Game Audio Only
                      </div>
                      <div className="text-[11px] text-zinc-400 mt-0.5">
                        Records only the active game and silences YouTube Music, Spotify, browsers, and Windows alerts.
                      </div>
                    </div>
                    <ToggleSwitch
                      checked={draft.audio.game_audio_only ?? false}
                      onChange={(game_audio_only) =>
                        persist({
                          ...draft,
                          audio: { ...draft.audio, game_audio_only },
                        })
                      }
                      ariaLabel="Record Game Audio Only"
                    />
                  </div>

                  <div
                    data-setting-id="audio-isolate-discord"
                    className={`flex items-center justify-between gap-4 px-4 py-3.5 ${highlightRing("audio-isolate-discord")}`}
                  >
                    <div>
                      <div className="text-xs font-semibold text-zinc-100">
                        Isolate Discord on Separate Track
                      </div>
                      <div className="text-[11px] text-zinc-400 mt-0.5">
                        Records Discord voice chat on its own track so you can mute or rebalance friends in the editor.
                      </div>
                    </div>
                    <ToggleSwitch
                      checked={draft.audio.capture_comms_track}
                      onChange={(capture_comms_track) =>
                        persist({
                          ...draft,
                          audio: { ...draft.audio, capture_comms_track },
                        })
                      }
                      ariaLabel="Isolate Discord on Separate Track"
                    />
                  </div>

                  {/* Quick-Mute Apps */}
                  <div
                    data-setting-id="audio-mute-apps"
                    className={`px-4 py-3.5 space-y-2.5 ${highlightRing("audio-mute-apps")}`}
                  >
                    <div>
                      <div className="text-xs font-semibold text-zinc-100">
                        Mute Specific Apps in Clips
                      </div>
                      <div className="text-[11px] text-zinc-400 mt-0.5">
                        Keep music players or browsers out of your clips without virtual audio cables.
                      </div>
                    </div>
                    <div className="flex flex-wrap gap-1.5">
                      {[
                        { label: "YouTube Music / Chrome", exe: "chrome.exe" },
                        { label: "Spotify", exe: "Spotify.exe" },
                        { label: "Edge", exe: "msedge.exe" },
                        { label: "Firefox", exe: "firefox.exe" },
                        { label: "Brave", exe: "brave.exe" },
                      ].map((preset) => {
                        const list = draft.audio.excluded_apps ?? [];
                        const active = list.some(
                          (x) => x.toLowerCase() === preset.exe.toLowerCase()
                        );
                        return (
                          <button
                            key={preset.exe}
                            type="button"
                            onClick={() => {
                              const next = active
                                ? list.filter(
                                    (x) =>
                                      x.toLowerCase() !==
                                      preset.exe.toLowerCase()
                                  )
                                : [...list, preset.exe];
                              persist({
                                ...draft,
                                audio: { ...draft.audio, excluded_apps: next },
                              });
                            }}
                            className={`px-2.5 py-1.5 rounded-md text-xs font-semibold border transition-colors ${
                              active
                                ? "bg-rose-500/18 border-rose-500/45 text-rose-300"
                                : "bg-surface-0 border-white/[0.07] text-zinc-400 hover:text-zinc-100 hover:border-white/[0.14]"
                            }`}
                          >
                            {active ? `Muted: ${preset.label}` : `+ ${preset.label}`}
                          </button>
                        );
                      })}
                    </div>

                    {(draft.audio.excluded_apps ?? []).filter(
                      (e) =>
                        ![
                          "chrome.exe",
                          "spotify.exe",
                          "msedge.exe",
                          "firefox.exe",
                          "brave.exe",
                        ].includes(e.toLowerCase())
                    ).length > 0 && (
                      <div className="flex flex-wrap gap-1.5 pt-0.5">
                        {(draft.audio.excluded_apps ?? [])
                          .filter(
                            (e) =>
                              ![
                                "chrome.exe",
                                "spotify.exe",
                                "msedge.exe",
                                "firefox.exe",
                                "brave.exe",
                              ].includes(e.toLowerCase())
                          )
                          .map((exe) => (
                            <span
                              key={exe}
                              className="inline-flex items-center gap-1.5 px-2.5 py-1 rounded-md bg-rose-500/15 border border-rose-500/35 text-xs text-rose-200"
                            >
                              {exe}
                              <button
                                type="button"
                                onClick={() =>
                                  persist({
                                    ...draft,
                                    audio: {
                                      ...draft.audio,
                                      excluded_apps: (
                                        draft.audio.excluded_apps ?? []
                                      ).filter((x) => x !== exe),
                                    },
                                  })
                                }
                                className="text-rose-300/70 hover:text-rose-200"
                              >
                                <Trash2 className="w-3 h-3" />
                              </button>
                            </span>
                          ))}
                      </div>
                    )}

                    <div className="flex gap-2">
                      <input
                        list="running-apps-list"
                        placeholder="Add custom app to mute (e.g. YouTube Music.exe)"
                        value={newExcludedApp}
                        onChange={(e) => setNewExcludedApp(e.target.value)}
                        className="flex-1 bg-surface-0 border border-white/[0.07] rounded-md px-3 py-2 text-xs text-zinc-100 focus:outline-none focus:border-accent"
                      />
                      <button
                        type="button"
                        onClick={() => {
                          const clean = newExcludedApp.trim();
                          const list = draft.audio.excluded_apps ?? [];
                          if (
                            !clean ||
                            list.some(
                              (x) => x.toLowerCase() === clean.toLowerCase()
                            )
                          ) {
                            return;
                          }
                          setNewExcludedApp("");
                          persist({
                            ...draft,
                            audio: {
                              ...draft.audio,
                              excluded_apps: [...list, clean],
                            },
                          });
                        }}
                        className="px-3.5 py-2 rounded-md bg-surface-0 hover:bg-surface-3 border border-white/[0.08] text-xs font-semibold text-white flex items-center gap-1"
                      >
                        <Plus className="w-3.5 h-3.5" /> Mute App
                      </button>
                    </div>
                  </div>
                </div>
                  </>
                )}

                {/* INPUT (MICROPHONE) SUB-CATEGORY */}
                {subTab === "input" && (
                  <>
                <div
                  data-setting-id="audio-input-section"
                  className="text-[10px] font-semibold uppercase tracking-wider text-zinc-500 pt-1 -mb-2.5 scroll-mt-4"
                >
                  Input (Microphone)
                </div>

                <AudioDevicePicker
                  title="Input Devices"
                  subtitle="Select 1 or more microphones to capture on separate tracks"
                  kind="input"
                  devices={inputs}
                  selectedIds={draft.audio.input_device_ids ?? []}
                  deviceGains={draft.audio.device_gains ?? {}}
                  levels={audioLevels}
                  onChangeSelected={(input_device_ids) =>
                    persist({
                      ...draft,
                      audio: {
                        ...draft.audio,
                        input_device_ids,
                        mic_device_id: input_device_ids[0] ?? null,
                      },
                    })
                  }
                  onChangeGain={(id, gain) =>
                    persist({
                      ...draft,
                      audio: {
                        ...draft.audio,
                        device_gains: {
                          ...(draft.audio.device_gains ?? {}),
                          [id]: gain,
                        },
                      },
                    })
                  }
                />

                {/* Microphone Cleanup & Push-to-Talk */}
                <div className="rounded-lg bg-surface-2 divide-y divide-white/[0.06]">
                  <div
                    data-setting-id="audio-noise-gate"
                    className={`px-4 py-3.5 space-y-3 ${highlightRing("audio-noise-gate")}`}
                  >
                    <div className="flex items-center justify-between gap-4">
                      <div>
                        <div className="text-xs font-semibold text-zinc-100">
                          Mic Noise Gate
                        </div>
                        <div className="text-[11px] text-zinc-400 mt-0.5">
                          Smoothly mutes your mic between sentences to cut keyboard clatter and fan hum.
                        </div>
                      </div>
                      <ToggleSwitch
                        checked={draft.audio.mic_noise_gate ?? false}
                        onChange={(mic_noise_gate) =>
                          persist({
                            ...draft,
                            audio: { ...draft.audio, mic_noise_gate },
                          })
                        }
                        ariaLabel="Mic Noise Gate"
                      />
                    </div>

                    {draft.audio.mic_noise_gate && (
                      <div className="pt-2.5 border-t border-white/[0.06] space-y-1.5">
                        <div className="flex items-center justify-between text-[11px]">
                          <span className="text-zinc-400">
                            Gate Sensitivity Threshold
                          </span>
                          <span className="font-mono font-semibold text-zinc-200 tabular-nums">
                            {Math.round(draft.audio.mic_noise_gate_db ?? -42)} dB
                          </span>
                        </div>
                        <input
                          type="range"
                          min={-60}
                          max={-20}
                          step={2}
                          value={draft.audio.mic_noise_gate_db ?? -42}
                          onChange={(e) =>
                            persist({
                              ...draft,
                              audio: {
                                ...draft.audio,
                                mic_noise_gate_db: Number(e.target.value),
                              },
                            })
                          }
                          className="w-full clippy-slider"
                        />
                        <div className="flex justify-between text-[10px] text-zinc-500">
                          <span>Light (-60 dB)</span>
                          <span>Balanced (-42 dB)</span>
                          <span>Strong (-20 dB)</span>
                        </div>
                      </div>
                    )}
                  </div>

                  <div
                    data-setting-id="audio-ptt"
                    className={`p-2 ${highlightRing("audio-ptt")}`}
                  >
                    <KeybindRecorder
                      label="Push-to-Talk Key"
                      description="Optional: only record your mic while holding this key (unset = always active)"
                      value={draft.audio.mic_push_to_talk_key ?? ""}
                      onChange={(mic_push_to_talk_key) =>
                        persist({
                          ...draft,
                          audio: { ...draft.audio, mic_push_to_talk_key },
                        })
                      }
                    />
                  </div>
                </div>
                  </>
                )}
              </section>
            )}

          {/* HOTKEYS */}
          {showSection("hotkeys") &&
            matchesSearch("hotkey keybind shortcut save clip bookmark long recording hold tap screenshot controller gamepad xbox") && (
              <section className="space-y-5">
                {subTab === "recording" && (
                  <>
                <div className="text-[10px] font-semibold uppercase tracking-wider text-zinc-500 -mb-2.5">
                  Clipping &amp; Recording
                </div>

                <div
                  data-setting-id="hotkey-save"
                  className={`rounded-lg bg-surface-2 p-4 space-y-3 ${highlightRing("hotkey-save")}`}
                >
                  <KeybindRecorder
                    label="Save Clip"
                    description={`Saves your last ${formatLengthLabel(draft.capture.replay_duration_secs)} of gameplay`}
                    value={draft.hotkeys.save_clip}
                    onChange={(save_clip) =>
                      persist({
                        ...draft,
                        hotkeys: { ...draft.hotkeys, save_clip },
                      })
                    }
                  />

                  {(draft.hotkeys.save_clip_extra ?? []).map((extraKey, idx) => (
                    <div key={idx} className="flex items-center gap-2">
                      <div className="flex-1 min-w-0">
                        <KeybindRecorder
                          label={
                            idx === 0
                              ? "Secondary Save Clip Keybind"
                              : `Save Clip Keybind #${idx + 2}`
                          }
                          description="Alternative keyboard or mouse shortcut for saving a clip"
                          value={extraKey}
                          onChange={(nextVal) => {
                            const list = [...(draft.hotkeys.save_clip_extra ?? [])];
                            if (!nextVal) {
                              list.splice(idx, 1);
                            } else {
                              list[idx] = nextVal;
                            }
                            persist({
                              ...draft,
                              hotkeys: { ...draft.hotkeys, save_clip_extra: list },
                            });
                          }}
                        />
                      </div>
                      {!extraKey && (
                        <button
                          type="button"
                          onClick={() => {
                            const list = [...(draft.hotkeys.save_clip_extra ?? [])];
                            list.splice(idx, 1);
                            persist({
                              ...draft,
                              hotkeys: { ...draft.hotkeys, save_clip_extra: list },
                            });
                          }}
                          title="Remove extra keybind slot"
                          className="p-2.5 rounded-xl bg-surface-2 hover:bg-rose-500/15 border border-zinc-800 hover:border-rose-500/40 text-zinc-400 hover:text-rose-400 transition-colors shrink-0"
                        >
                          <X className="w-3.5 h-3.5" />
                        </button>
                      )}
                    </div>
                  ))}

                  {(draft.hotkeys.save_clip_extra?.length ?? 0) < 4 && (
                    <div className="pt-0.5 px-1">
                      <button
                        type="button"
                        onClick={() => {
                          const list = [...(draft.hotkeys.save_clip_extra ?? []), ""];
                          persist({
                            ...draft,
                            hotkeys: { ...draft.hotkeys, save_clip_extra: list },
                          });
                        }}
                        className="inline-flex items-center gap-1.5 text-xs font-semibold text-accent hover:text-accent-hover transition-colors"
                      >
                        <Plus className="w-3.5 h-3.5" />
                        {(draft.hotkeys.save_clip_extra?.length ?? 0) === 0
                          ? "Add secondary keybind"
                          : "Add another keybind"}
                      </button>
                    </div>
                  )}
                </div>

                {/* Long Recording row with Tap / Hold trigger mode */}
                <div
                  data-setting-id="hotkey-long-rec"
                  className={`rounded-lg bg-surface-2 p-4 space-y-3 ${highlightRing("hotkey-long-rec")}`}
                >
                  <KeybindRecorder
                    label="Start / Stop Long Recording"
                    description="Record an extended full gameplay session straight to your library (unset by default)"
                    value={draft.hotkeys.long_recording ?? ""}
                    onChange={(long_recording) =>
                      persist({
                        ...draft,
                        hotkeys: { ...draft.hotkeys, long_recording },
                      })
                    }
                  />
                  <div className="flex items-center justify-between px-1 pt-1">
                    <div>
                      <div className="text-xs font-semibold text-zinc-200">
                        Trigger Style
                      </div>
                      <div className="text-[11px] text-zinc-400">
                        Hold (~0.5s) prevents accidental starts; Tap starts or stops immediately.
                      </div>
                    </div>
                    <Select
                      className="w-36"
                      value={draft.hotkeys.long_recording_mode ?? "hold"}
                      onChange={(long_recording_mode) =>
                        persist({
                          ...draft,
                          hotkeys: { ...draft.hotkeys, long_recording_mode },
                        })
                      }
                      options={[
                        { value: "hold", label: "Hold" },
                        { value: "tap", label: "Tap" },
                      ]}
                    />
                  </div>
                </div>
                  </>
                )}

                {subTab === "utilities" && (
                  <>
                <div className="text-[10px] font-semibold uppercase tracking-wider text-zinc-500 pt-1 -mb-2.5">
                  Utilities
                </div>
                <div className="rounded-lg bg-surface-2 divide-y divide-white/[0.06]">
                  <div
                    data-setting-id="hotkey-screenshot"
                    className={`p-2 ${highlightRing("hotkey-screenshot")}`}
                  >
                    <KeybindRecorder
                      label="Take Screenshot"
                      description="Captures a full-resolution lossless PNG into your Screenshots tab (unset by default)"
                      value={draft.hotkeys.take_screenshot ?? ""}
                      onChange={(take_screenshot) =>
                        persist({
                          ...draft,
                          hotkeys: { ...draft.hotkeys, take_screenshot },
                        })
                      }
                    />
                  </div>

                  <div
                    data-setting-id="hotkey-bookmark"
                    className={`p-2 ${highlightRing("hotkey-bookmark")}`}
                  >
                    <KeybindRecorder
                      label="Bookmark Moment"
                      description="Drops a marker on your clip timeline (unset by default)"
                      value={draft.hotkeys.bookmark_moment ?? ""}
                      onChange={(bookmark_moment) =>
                        persist({
                          ...draft,
                          hotkeys: { ...draft.hotkeys, bookmark_moment },
                        })
                      }
                    />
                  </div>
                </div>

                {/* Controller / Gamepad Shortcut (XInput — unset by default) */}
                <div className="text-[10px] font-semibold uppercase tracking-wider text-zinc-500 pt-1 -mb-2.5">
                  Controller
                </div>
                <div
                  data-setting-id="hotkey-controller"
                  className={`rounded-lg bg-surface-2 px-4 py-3.5 flex items-center justify-between gap-4 ${highlightRing("hotkey-controller")}`}
                >
                  <div>
                    <div className="text-xs font-semibold text-zinc-100">
                      Controller Clip Shortcut
                    </div>
                    <div className="text-[11px] text-zinc-400 mt-0.5">
                      Save a clip directly from your Xbox / XInput controller (unset by default).
                    </div>
                  </div>
                  <Select
                    className="w-52"
                    value={draft.hotkeys.controller_save_clip ?? ""}
                    onChange={(controller_save_clip) =>
                      persist({
                        ...draft,
                        hotkeys: { ...draft.hotkeys, controller_save_clip },
                      })
                    }
                    options={[
                      { value: "", label: "Not set (Disabled)" },
                      { value: "LB+RB+Back", label: "LB + RB + Back" },
                      { value: "LB+RB+Start", label: "LB + RB + Start" },
                      { value: "LT+RT+Back", label: "LT + RT + Back" },
                      { value: "Back+Y", label: "Back + Y" },
                      { value: "Back+X", label: "Back + X" },
                      { value: "LB+Back", label: "LB + Back" },
                    ]}
                  />
                </div>
                  </>
                )}
              </section>
            )}

          {/* STORAGE */}
          {showSection("storage") &&
            matchesSearch("storage folder drive disk space limit custom manual cleanup delete older game gb") && (
              <section className="space-y-5">
                {subTab === "location" && (
                  <>
                <div className="text-[10px] font-semibold uppercase tracking-wider text-zinc-500 -mb-2.5">
                  Clip Folder &amp; Limit
                </div>

                <div
                  data-setting-id="storage-location"
                  className={`space-y-2.5 rounded-lg p-1 -m-1 ${highlightRing("storage-location")}`}
                >
                  {storage?.drives.map((drive: DriveInfo) => (
                    <DriveBar
                      key={drive.letter}
                      drive={drive}
                      selected={drive.letter.toUpperCase() === activeDrive}
                      clippyBytesOnDrive={
                        drive.letter.toUpperCase() === activeDrive
                          ? storage.clippy_used_bytes
                          : 0
                      }
                      onSelect={(d) => {
                        const root = d.mount_path.endsWith("\\")
                          ? d.mount_path
                          : `${d.mount_path}\\`;
                        persist({
                          ...draft,
                          storage: {
                            ...draft.storage,
                            clips_dir: `${root}Clips\\Clippy`,
                          },
                        });
                      }}
                    />
                  ))}
                </div>

                <div className="rounded-lg bg-surface-2 p-4 space-y-4">
                  <div className="flex items-center gap-2">
                    <input
                      type="text"
                      value={draft.storage.clips_dir}
                      onChange={(e) =>
                        setDraft({
                          ...draft,
                          storage: {
                            ...draft.storage,
                            clips_dir: e.target.value,
                          },
                        })
                      }
                      onBlur={() => persist(draft)}
                      className="flex-1 bg-surface-0 border border-zinc-800 rounded-xl px-3.5 py-2.5 text-xs text-zinc-100 focus:outline-none focus:border-accent"
                    />
                    <button
                      type="button"
                      onClick={async () => {
                        const picked = await api.pickFolder(
                          draft.storage.clips_dir
                        );
                        if (picked) {
                          persist({
                            ...draft,
                            storage: { ...draft.storage, clips_dir: picked },
                          });
                        }
                      }}
                      className="px-3.5 py-2.5 rounded-xl bg-surface-2 hover:bg-surface-3 border border-zinc-700 text-xs font-semibold text-white flex items-center gap-1.5 transition-colors"
                    >
                      <FolderOpen className="w-3.5 h-3.5" /> Browse
                    </button>
                  </div>

                  <div
                    data-setting-id="storage-limit"
                    className={`space-y-3 pt-1 rounded-xl p-1 -m-1 ${highlightRing("storage-limit")}`}
                  >
                    <div className="flex items-center justify-between gap-4">
                      <div>
                        <div className="text-xs font-semibold text-zinc-200">
                          Storage Limit
                        </div>
                        <div className="text-xs text-zinc-400 mt-0.5">
                          Auto-deletes oldest unstarred clips when full.
                        </div>
                      </div>
                      <Select
                        className="w-44"
                        value={
                          customLimitActive
                            ? "custom"
                            : draft.storage.max_storage_gb === null
                              ? "unlimited"
                              : (
                                    STORAGE_LIMIT_PRESETS as readonly number[]
                                  ).includes(draft.storage.max_storage_gb)
                                ? String(draft.storage.max_storage_gb)
                                : "custom"
                        }
                        onChange={(val) => {
                          if (val === "custom") {
                            setCustomLimitActive(true);
                            setCustomLimitInput(
                              String(draft.storage.max_storage_gb ?? 150)
                            );
                            return;
                          }
                          setCustomLimitActive(false);
                          persist({
                            ...draft,
                            storage: {
                              ...draft.storage,
                              max_storage_gb:
                                val === "unlimited" ? null : Number(val),
                            },
                          });
                        }}
                        options={[
                          { value: "25", label: "25 GB" },
                          { value: "50", label: "50 GB" },
                          { value: "100", label: "100 GB" },
                          { value: "250", label: "250 GB" },
                          { value: "500", label: "500 GB" },
                          { value: "1000", label: "1 TB (1000 GB)" },
                          { value: "custom", label: "Custom limit..." },
                          { value: "unlimited", label: "Unlimited" },
                        ]}
                      />
                    </div>

                    {(customLimitActive ||
                      (draft.storage.max_storage_gb !== null &&
                        !(
                          STORAGE_LIMIT_PRESETS as readonly number[]
                        ).includes(draft.storage.max_storage_gb))) && (
                      <div className="flex items-center justify-between gap-3 rounded-xl bg-surface-0/80 border border-zinc-800 px-3.5 py-2.5">
                        <span className="text-xs text-zinc-400">
                          Enter maximum storage size in gigabytes
                        </span>
                        <div className="flex items-center gap-2">
                          <div className="relative">
                            <input
                              type="number"
                              min={5}
                              max={100000}
                              step={5}
                              value={customLimitInput}
                              onChange={(e) =>
                                setCustomLimitInput(e.target.value)
                              }
                              onKeyDown={(e) => {
                                if (e.key === "Enter") {
                                  const parsed = Math.max(
                                    5,
                                    Math.min(
                                      100000,
                                      Math.round(Number(customLimitInput) || 50)
                                    )
                                  );
                                  setCustomLimitInput(String(parsed));
                                  persist({
                                    ...draft,
                                    storage: {
                                      ...draft.storage,
                                      max_storage_gb: parsed,
                                    },
                                  });
                                }
                              }}
                              className="w-28 bg-surface-1 border border-zinc-700 rounded-lg pl-3 pr-9 py-1.5 text-xs text-zinc-100 tabular-nums focus:outline-none focus:border-accent"
                            />
                            <span className="absolute right-2.5 top-1/2 -translate-y-1/2 text-[11px] font-semibold text-zinc-500 pointer-events-none">
                              GB
                            </span>
                          </div>
                          <button
                            type="button"
                            onClick={() => {
                              const parsed = Math.max(
                                5,
                                Math.min(
                                  100000,
                                  Math.round(Number(customLimitInput) || 50)
                                )
                              );
                              setCustomLimitInput(String(parsed));
                              persist({
                                ...draft,
                                storage: {
                                  ...draft.storage,
                                  max_storage_gb: parsed,
                                },
                              });
                            }}
                            className="px-3 py-1.5 rounded-lg bg-accent hover:bg-accent-hover text-xs font-semibold text-white transition-colors"
                          >
                            Apply
                          </button>
                        </div>
                      </div>
                    )}
                  </div>
                </div>
                  </>
                )}

                {subTab === "cleanup" && (
                  <>
                <div className="text-[10px] font-semibold uppercase tracking-wider text-zinc-500 pt-1 -mb-2.5">
                  Usage &amp; Cleanup
                </div>

                {/* Storage Breakdown by Game */}
                {storageByGame.length > 0 && totalGameBytes > 0 && (
                  <div
                    data-setting-id="storage-breakdown"
                    className={`rounded-lg bg-surface-2 p-4 space-y-3 ${highlightRing("storage-breakdown")}`}
                  >
                    <div className="flex items-center justify-between">
                      <div>
                        <div className="text-sm font-semibold text-zinc-100">
                          Space Used by Game
                        </div>
                        <div className="text-xs text-zinc-400 mt-0.5">
                          Breakdown of your saved clip library across games
                        </div>
                      </div>
                      <span className="text-xs font-semibold text-zinc-200 tabular-nums">
                        {formatBytes(totalGameBytes)}
                      </span>
                    </div>

                    <div className="h-2.5 w-full rounded-full bg-surface-0 border border-zinc-800 overflow-hidden flex">
                      {storageByGame.slice(0, 6).map((g, idx) => {
                        const pct = Math.max(2, (g.bytes / totalGameBytes) * 100);
                        return (
                          <div
                            key={g.name}
                            title={`${g.name}: ${formatBytes(g.bytes)} (${g.count} clips)`}
                            className={`${BREAKDOWN_COLORS[idx % BREAKDOWN_COLORS.length]} h-full transition-all`}
                            style={{ width: `${pct}%` }}
                          />
                        );
                      })}
                    </div>

                    <div className="flex flex-wrap gap-2">
                      {storageByGame.slice(0, 8).map((g, idx) => (
                        <button
                          key={g.name}
                          type="button"
                          onClick={() => setCleanupGame(g.name)}
                          title="Click to select this game in Manual Cleanup below"
                          className="inline-flex items-center gap-2 px-2.5 py-1 rounded-lg bg-surface-0 hover:bg-surface-2 border border-zinc-800 text-[11px] text-zinc-200 transition-colors"
                        >
                          <span
                            className={`w-2 h-2 rounded-full ${BREAKDOWN_COLORS[idx % BREAKDOWN_COLORS.length]}`}
                          />
                          <span className="font-medium">{g.name}</span>
                          <span className="text-zinc-400 tabular-nums">
                            {formatBytes(g.bytes)} · {g.count}
                          </span>
                        </button>
                      ))}
                    </div>
                  </div>
                )}

                {/* Manual Clip Cleanup */}
                <div
                  data-setting-id="storage-cleanup"
                  className={`rounded-lg bg-surface-2 p-4 space-y-4 ${highlightRing("storage-cleanup")}`}
                >
                  <div>
                    <div className="text-sm font-semibold text-zinc-100">
                      Manual Cleanup
                    </div>
                    <div className="text-xs text-zinc-400 mt-0.5">
                      Free up space by removing clips from a specific game or older than a chosen timeframe.
                    </div>
                  </div>

                  <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
                    <div className="space-y-1.5">
                      <label className="text-[11px] font-semibold text-zinc-400 block">
                        Game
                      </label>
                      <Select
                        value={cleanupGame}
                        onChange={setCleanupGame}
                        options={[
                          {
                            value: "__all__",
                            label: "All Games",
                            hint: `${clips.length} total`,
                          },
                          ...cleanupGames.map(([name, count]) => ({
                            value: name,
                            label: name,
                            hint: `${count} ${count === 1 ? "clip" : "clips"}`,
                          })),
                        ]}
                      />
                    </div>

                    <div className="space-y-1.5">
                      <label className="text-[11px] font-semibold text-zinc-400 block">
                        Timeframe
                      </label>
                      <Select
                        value={cleanupTimeframe}
                        onChange={setCleanupTimeframe}
                        options={CLEANUP_TIMEFRAMES.map((t) => ({
                          value: t.value,
                          label: t.label,
                        }))}
                      />
                    </div>
                  </div>

                  <div className="flex items-center justify-between gap-4 pt-1">
                    <div>
                      <div className="text-xs font-semibold text-zinc-200">
                        Keep Favorite Clips
                      </div>
                      <div className="text-[11px] text-zinc-400 mt-0.5">
                        Never delete clips you&apos;ve starred in your library.
                      </div>
                    </div>
                    <ToggleSwitch
                      checked={cleanupKeepFavorites}
                      onChange={setCleanupKeepFavorites}
                    />
                  </div>

                  <div className="flex items-center justify-between gap-4 pt-3 border-t border-zinc-800/80">
                    <div className="text-xs text-zinc-400">
                      {matchingCleanupClips.length > 0 ? (
                        <>
                          Matches{" "}
                          <strong className="text-zinc-100 tabular-nums">
                            {matchingCleanupClips.length}{" "}
                            {matchingCleanupClips.length === 1
                              ? "clip"
                              : "clips"}
                          </strong>{" "}
                          · Frees{" "}
                          <strong className="text-rose-400 tabular-nums">
                            {formatBytes(matchingCleanupBytes)}
                          </strong>
                        </>
                      ) : (
                        <span>No clips match these filters</span>
                      )}
                    </div>
                    <button
                      type="button"
                      disabled={matchingCleanupClips.length === 0 || cleaningUp}
                      onClick={() => setCleanupConfirmOpen(true)}
                      className="px-4 py-2 rounded-xl bg-rose-600/90 hover:bg-rose-500 disabled:opacity-40 disabled:pointer-events-none text-xs font-semibold text-white flex items-center gap-1.5 transition-colors shrink-0"
                    >
                      {cleaningUp ? (
                        <Loader2 className="w-3.5 h-3.5 animate-spin" />
                      ) : (
                        <Trash2 className="w-3.5 h-3.5" />
                      )}
                      {cleaningUp ? "Cleaning..." : "Clean Up Clips"}
                    </button>
                  </div>
                </div>
                  </>
                )}
              </section>
            )}

          {/* GAMES */}
          {showSection("games") &&
            matchesSearch("games apps auto detect custom exe override quality resolution fps duration installed steam epic riot xbox fivem cards") && (
              <section className="space-y-5">
                {/* Installed Games (Auto-Detected Cards) */}
                {subTab === "installed" && (
                <div
                  data-setting-id="games-installed"
                  className={`space-y-3 rounded-lg ${highlightRing("games-installed")}`}
                >
                  <div className="flex items-center justify-between gap-3 flex-wrap">
                    <div className="flex items-center gap-2">
                      <span className="text-[10px] font-semibold uppercase tracking-wider text-zinc-500">
                        Installed Games
                      </span>
                      {installedGames.length > 0 && (
                        <span className="px-1.5 py-0.5 rounded bg-surface-2 text-[10px] font-mono font-semibold text-zinc-400 tabular-nums">
                          {installedGames.length}
                        </span>
                      )}
                    </div>
                    <div className="flex items-center gap-2">
                      {installedGames.length > 6 && (
                        <div className="relative w-44">
                          <Search className="w-3.5 h-3.5 text-zinc-500 absolute left-2.5 top-1/2 -translate-y-1/2" />
                          <input
                            type="text"
                            value={gameCardFilter}
                            onChange={(e) => setGameCardFilter(e.target.value)}
                            placeholder="Filter games..."
                            className="w-full bg-surface-0 border border-white/[0.07] rounded-md pl-8 pr-2.5 py-1.5 text-xs text-zinc-100 placeholder:text-zinc-500 focus:outline-none focus:border-accent"
                          />
                        </div>
                      )}
                      <button
                        type="button"
                        disabled={scanningGames}
                        onClick={scanInstalledGames}
                        className="px-2.5 py-1.5 rounded-md bg-surface-2 hover:bg-surface-3 disabled:opacity-50 text-xs font-semibold text-zinc-200 hover:text-white flex items-center gap-1.5 transition-colors"
                      >
                        <RefreshCw
                          className={`w-3.5 h-3.5 text-zinc-400 ${scanningGames ? "animate-spin" : ""}`}
                        />
                        {scanningGames ? "Scanning..." : "Rescan"}
                      </button>
                    </div>
                  </div>

                  {scanningGames && installedGames.length === 0 ? (
                    <div className="rounded-lg bg-surface-2 p-6 text-center text-xs text-zinc-400 flex items-center justify-center gap-2">
                      <Loader2 className="w-4 h-4 animate-spin text-accent" />
                      Scanning local Steam, Epic, Riot, Xbox, and FiveM manifests...
                    </div>
                  ) : installedGames.length === 0 ? (
                    <div className="rounded-lg bg-surface-2 p-5 text-center space-y-1">
                      <div className="text-xs font-semibold text-zinc-200">
                        No installed games detected automatically
                      </div>
                      <div className="text-[11px] text-zinc-400">
                        Games from Steam, Epic, Riot, Xbox, FiveM, and your clip library appear here automatically, or add any custom executable below.
                      </div>
                    </div>
                  ) : (
                    (() => {
                      const q = gameCardFilter.trim().toLowerCase();
                      const visible = installedGames
                        .filter(
                          (g) =>
                            !q ||
                            g.name.toLowerCase().includes(q) ||
                            g.launcher.toLowerCase().includes(q) ||
                            g.process_name.toLowerCase().includes(q)
                        )
                        .sort((a, b) => {
                          const aOv = findOverrideForGame(a) ? 0 : 1;
                          const bOv = findOverrideForGame(b) ? 0 : 1;
                          if (aOv !== bOv) return aOv - bOv;
                          return a.name.toLowerCase().localeCompare(b.name.toLowerCase());
                        });

                      if (visible.length === 0) {
                        return (
                          <div className="rounded-lg bg-surface-2 p-4 text-center text-xs text-zinc-500">
                            No installed games match &ldquo;{gameCardFilter}&rdquo;
                          </div>
                        );
                      }

                      return (
                        <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-3">
                          {visible.map((g) => {
                            const ov = findOverrideForGame(g);
                            const ignored = isGameIgnored(g);
                            return (
                              <button
                                key={g.id}
                                type="button"
                                onClick={() => openGameCardModal(g)}
                                className={`group text-left rounded-lg bg-surface-2 hover:bg-surface-3/85 overflow-hidden border transition-colors ${
                                  ov
                                    ? "border-accent/60"
                                    : "border-white/[0.06] hover:border-white/[0.14]"
                                }`}
                              >
                                <div className="relative aspect-[16/8] bg-surface-0 overflow-hidden flex items-center justify-center">
                                  {g.cover_path ? (
                                    <img
                                      src={api.mediaUrl(g.cover_path)}
                                      alt={g.name}
                                      loading="lazy"
                                      className="w-full h-full object-cover group-hover:scale-[1.03] transition-transform duration-200"
                                    />
                                  ) : g.icon_path ? (
                                    <img
                                      src={api.mediaUrl(g.icon_path)}
                                      alt=""
                                      className="w-11 h-11 object-contain"
                                    />
                                  ) : (
                                    <Gamepad2 className="w-8 h-8 text-zinc-700" />
                                  )}

                                  <div className="absolute inset-0 bg-gradient-to-t from-black/75 via-transparent to-black/25 pointer-events-none" />

                                  <span className="absolute top-2 left-2 px-1.5 py-0.5 rounded bg-black/75 text-[10px] font-semibold text-zinc-200">
                                    {g.launcher}
                                  </span>

                                  {ov ? (
                                    <span className="absolute top-2 right-2 px-1.5 py-0.5 rounded bg-accent text-[10px] font-semibold text-white">
                                      Custom
                                    </span>
                                  ) : ignored ? (
                                    <span className="absolute top-2 right-2 px-1.5 py-0.5 rounded bg-rose-600/90 text-[10px] font-semibold text-white">
                                      Ignored
                                    </span>
                                  ) : null}
                                </div>

                                <div className="px-3 py-2.5 space-y-0.5">
                                  <div className="text-xs font-semibold text-zinc-100 truncate">
                                    {g.name}
                                  </div>
                                  <div className="text-[11px] text-zinc-400 truncate tabular-nums">
                                    {ov
                                      ? `${ov.resolution === "native" ? "Native" : ov.resolution === "p2160" ? "4K" : `${ov.resolution.replace("p", "")}p`} · ${ov.fps}fps · ${Math.round(ov.bitrate_kbps / 1000)}M · ${formatLengthLabel(ov.replay_duration_secs)}`
                                      : ignored
                                        ? "Ignored from auto-capture"
                                        : "Global defaults"}
                                  </div>
                                </div>
                              </button>
                            );
                          })}
                        </div>
                      );
                    })()
                  )}
                </div>
                )}

                {subTab === "detection" && (
                  <>
                <div className="text-[10px] font-semibold uppercase tracking-wider text-zinc-500 pt-1 -mb-2.5">
                  Manual Game Detection
                </div>
                <div
                  data-setting-id="games-custom"
                  className={`rounded-lg bg-surface-2 p-4 space-y-3 ${highlightRing("games-custom")}`}
                >
                  <div className="text-xs font-semibold text-zinc-100">
                    Custom Games
                  </div>
                  <div className="flex flex-wrap gap-2">
                    {draft.games.custom_game_executables.length === 0 ? (
                      <span className="text-xs text-zinc-400">
                        Steam, Epic, Riot, FiveM, and fullscreen games are
                        detected automatically, even when you alt-tab.
                      </span>
                    ) : (
                      draft.games.custom_game_executables.map((exe) => (
                        <span
                          key={exe}
                          className="inline-flex items-center gap-1.5 px-2.5 py-1 rounded-lg bg-surface-2 border border-zinc-700 text-xs text-zinc-200"
                        >
                          {exe}
                          <button
                            type="button"
                            onClick={() =>
                              persist({
                                ...draft,
                                games: {
                                  ...draft.games,
                                  custom_game_executables:
                                    draft.games.custom_game_executables.filter(
                                      (g) => g !== exe
                                    ),
                                },
                              })
                            }
                            className="text-zinc-500 hover:text-rose-400"
                          >
                            <Trash2 className="w-3 h-3" />
                          </button>
                        </span>
                      ))
                    )}
                  </div>

                  <div className="flex gap-2">
                    <input
                      list="running-apps-list"
                      placeholder="Add game (e.g. RocketLeague.exe)"
                      value={newGameApp}
                      onChange={(e) => setNewGameApp(e.target.value)}
                      className="flex-1 bg-surface-0 border border-zinc-800 rounded-xl px-3 py-2 text-xs text-zinc-100 focus:outline-none focus:border-accent"
                    />
                    <datalist id="running-apps-list">
                      {runningApps.map((a) => (
                        <option key={a.exe_name} value={a.exe_name} />
                      ))}
                    </datalist>
                    <button
                      type="button"
                      onClick={() => {
                        const clean = newGameApp.trim();
                        if (
                          !clean ||
                          draft.games.custom_game_executables.includes(clean)
                        )
                          return;
                        setNewGameApp("");
                        persist({
                          ...draft,
                          games: {
                            ...draft.games,
                            custom_game_executables: [
                              ...draft.games.custom_game_executables,
                              clean,
                            ],
                          },
                        });
                      }}
                      className="px-3.5 py-2 rounded-xl bg-surface-2 hover:bg-surface-3 border border-zinc-700 text-xs font-semibold text-white flex items-center gap-1"
                    >
                      <Plus className="w-3.5 h-3.5" /> Add
                    </button>
                  </div>
                </div>
                  </>
                )}

                {/* Per-Game Quality & Duration Overrides */}
                {subTab === "overrides" && (
                  <>
                <div className="text-[10px] font-semibold uppercase tracking-wider text-zinc-500 pt-1 -mb-2.5">
                  Per-Game Quality Overrides
                </div>
                <div
                  data-setting-id="games-overrides"
                  className={`rounded-lg bg-surface-2 p-4 space-y-4 ${highlightRing("games-overrides")}`}
                >
                  <div>
                    <div className="text-sm font-semibold text-zinc-100">
                      Per-Game Quality Overrides
                    </div>
                    <div className="text-xs text-zinc-400 mt-0.5">
                      Override resolution, framerate, or clip length for specific games while keeping your global default for everything else.
                    </div>
                  </div>

                  {(draft.games.overrides ?? []).length > 0 && (
                    <div className="space-y-2">
                      {(draft.games.overrides ?? []).map((ov: GameOverride) => (
                        <div
                          key={ov.process_name}
                          className="flex items-center justify-between gap-3 rounded-xl bg-surface-0/80 border border-zinc-800 px-3.5 py-2.5"
                        >
                          <div className="min-w-0">
                            <div className="text-xs font-semibold text-zinc-100 truncate">
                              {ov.display_name}
                            </div>
                            <div className="text-[11px] text-zinc-400">
                              {ov.process_name} ·{" "}
                              {ov.resolution === "native"
                                ? "Native"
                                : ov.resolution === "p2160"
                                  ? "4K (2160p)"
                                  : `${ov.resolution.replace("p", "")}p`}{" "}
                              · {ov.fps}fps ·{" "}
                              {Math.round(ov.bitrate_kbps / 1000)} Mbps ·{" "}
                              {formatLengthLabel(ov.replay_duration_secs)}
                            </div>
                          </div>
                          <button
                            type="button"
                            onClick={() =>
                              persist({
                                ...draft,
                                games: {
                                  ...draft.games,
                                  overrides: (
                                    draft.games.overrides ?? []
                                  ).filter(
                                    (x) => x.process_name !== ov.process_name
                                  ),
                                },
                              })
                            }
                            className="p-1.5 rounded-lg text-zinc-500 hover:text-rose-400 hover:bg-rose-500/10"
                          >
                            <Trash2 className="w-3.5 h-3.5" />
                          </button>
                        </div>
                      ))}
                    </div>
                  )}

                  <div className="grid grid-cols-1 md:grid-cols-[1.5fr_0.9fr_0.85fr_1.1fr_0.8fr_auto] gap-2 items-center">
                    <input
                      list="running-apps-list"
                      placeholder="Game exe (e.g. RocketLeague.exe)"
                      value={ovExe}
                      onChange={(e) => setOvExe(e.target.value)}
                      className="bg-surface-0 border border-zinc-800 rounded-xl px-3 py-2 text-xs text-zinc-100 focus:outline-none focus:border-accent"
                    />
                    <Select
                      value={ovRes}
                      onChange={setOvRes}
                      options={[
                        { value: "p720", label: "720p" },
                        { value: "p1080", label: "1080p" },
                        { value: "p1440", label: "1440p" },
                        { value: "p2160", label: "4K (2160p)" },
                        { value: "native", label: "Native" },
                      ]}
                    />
                    <Select
                      value={ovFps}
                      onChange={setOvFps}
                      options={[
                        { value: 30, label: "30 fps" },
                        { value: 60, label: "60 fps" },
                        { value: 120, label: "120 fps" },
                      ]}
                    />
                    <Select<"standard" | "high" | "ultra">
                      value={ovTier}
                      onChange={setOvTier}
                      options={[
                        {
                          value: "standard",
                          label: `Standard (${Math.round(overrideBitrateKbps(ovRes, ovFps, "standard") / 1000)}M)`,
                          hint: "Balanced quality & file size",
                        },
                        {
                          value: "high",
                          label: `High (${Math.round(overrideBitrateKbps(ovRes, ovFps, "high") / 1000)}M)`,
                          hint: "Crisper fast motion",
                        },
                        {
                          value: "ultra",
                          label: `Ultra (${Math.round(overrideBitrateKbps(ovRes, ovFps, "ultra") / 1000)}M)`,
                          hint: "Maximum sharpness",
                        },
                      ]}
                    />
                    <Select
                      value={ovDur}
                      onChange={setOvDur}
                      options={DURATIONS.map((d) => ({
                        value: d.secs,
                        label: d.label,
                      }))}
                    />
                    <button
                      type="button"
                      onClick={() => {
                        const clean = ovExe.trim();
                        if (!clean) return;
                        const nextOv: GameOverride = {
                          process_name: clean,
                          display_name: clean.replace(/\.exe$/i, ""),
                          resolution: ovRes,
                          fps: ovFps,
                          replay_duration_secs: ovDur,
                          bitrate_kbps: overrideBitrateKbps(ovRes, ovFps, ovTier),
                        };
                        const existing = (draft.games.overrides ?? []).filter(
                          (x) =>
                            x.process_name.toLowerCase() !== clean.toLowerCase()
                        );
                        setOvExe("");
                        persist({
                          ...draft,
                          games: {
                            ...draft.games,
                            overrides: [...existing, nextOv],
                          },
                        });
                      }}
                      className="px-3.5 py-2.5 rounded-xl bg-accent hover:bg-accent-hover text-xs font-semibold text-white flex items-center justify-center gap-1"
                    >
                      <Plus className="w-3.5 h-3.5" /> Add
                    </button>
                  </div>
                </div>
                  </>
                )}

                {/* Ignored Apps / Exclusions */}
                {subTab === "detection" && (
                  <>
                <div className="text-[10px] font-semibold uppercase tracking-wider text-zinc-500 pt-1 -mb-2.5">
                  Exclusions
                </div>
                <div
                  data-setting-id="games-ignored"
                  className={`rounded-lg bg-surface-2 p-4 space-y-3 ${highlightRing("games-ignored")}`}
                >
                  <div className="flex items-center justify-between gap-3">
                    <div>
                      <div className="text-sm font-semibold text-zinc-100">
                        Ignored Apps
                      </div>
                      <div className="text-xs text-zinc-400 mt-0.5">
                        Apps listed here are never treated as games (useful for launchers, Wallpaper Engine, or emulators).
                      </div>
                    </div>
                    <span className="px-2.5 py-1 rounded-full bg-surface-2 border border-zinc-800 text-[11px] font-semibold text-zinc-300 shrink-0 tabular-nums">
                      {(draft.games.ignored_executables ?? []).length} ignored
                    </span>
                  </div>

                  <div className="flex flex-wrap gap-1.5">
                    {(showAllIgnored
                      ? draft.games.ignored_executables
                      : draft.games.ignored_executables.slice(0, 10)
                    ).map((exe) => (
                      <span
                        key={exe}
                        className="inline-flex items-center gap-1.5 px-2.5 py-1 rounded-lg bg-surface-0 border border-zinc-800 text-[11px] text-zinc-300"
                      >
                        {exe}
                        <button
                          type="button"
                          onClick={() =>
                            persist({
                              ...draft,
                              games: {
                                ...draft.games,
                                ignored_executables:
                                  draft.games.ignored_executables.filter(
                                    (x) => x !== exe
                                  ),
                              },
                            })
                          }
                          className="text-zinc-500 hover:text-rose-400"
                        >
                          <Trash2 className="w-3 h-3" />
                        </button>
                      </span>
                    ))}
                    {draft.games.ignored_executables.length > 10 && (
                      <button
                        type="button"
                        onClick={() => setShowAllIgnored((v) => !v)}
                        className="px-2.5 py-1 rounded-lg bg-surface-2 hover:bg-surface-3 border border-zinc-700 text-[11px] font-semibold text-zinc-300"
                      >
                        {showAllIgnored
                          ? "Show fewer"
                          : `+${draft.games.ignored_executables.length - 10} more`}
                      </button>
                    )}
                  </div>

                  <div className="flex gap-2">
                    <input
                      list="running-apps-list"
                      placeholder="Ignore app (e.g. wallpaper64.exe)"
                      value={newIgnoredApp}
                      onChange={(e) => setNewIgnoredApp(e.target.value)}
                      className="flex-1 bg-surface-0 border border-zinc-800 rounded-xl px-3 py-2 text-xs text-zinc-100 focus:outline-none focus:border-accent"
                    />
                    <button
                      type="button"
                      onClick={() => {
                        const clean = newIgnoredApp.trim();
                        if (
                          !clean ||
                          draft.games.ignored_executables.some(
                            (x) => x.toLowerCase() === clean.toLowerCase()
                          )
                        )
                          return;
                        setNewIgnoredApp("");
                        persist({
                          ...draft,
                          games: {
                            ...draft.games,
                            ignored_executables: [
                              clean,
                              ...draft.games.ignored_executables,
                            ],
                          },
                        });
                      }}
                      className="px-3.5 py-2 rounded-xl bg-surface-2 hover:bg-surface-3 border border-zinc-700 text-xs font-semibold text-white flex items-center gap-1"
                    >
                      <Plus className="w-3.5 h-3.5" /> Ignore
                    </button>
                  </div>
                </div>
                  </>
                )}

                {subTab === "events" && (
                  <GameEventsSettings
                    draft={draft}
                    daemon={daemon}
                    clips={clips}
                    persist={persist}
                    highlightRing={highlightRing}
                  />
                )}
              </section>
            )}

          {/* SYSTEM */}
          {showSection("system") &&
            matchesSearch(
              "system startup windows boot minimized tray discord rich presence status updates about version logs crash diagnostics"
            ) && (
              <section className="space-y-5">
                {subTab === "general" && (
                  <>
                <div className="text-[10px] font-semibold uppercase tracking-wider text-zinc-500 -mb-2.5">
                  Startup &amp; Integrations
                </div>
                <div className="rounded-lg bg-surface-2 divide-y divide-white/[0.06]">
                  {[
                    {
                      settingId: "system-startup",
                      label: "Run Clippy on Windows Startup",
                      sub: "Starts Clippy Background quietly when you sign in to Windows",
                      val: draft.launch_on_startup,
                      onChange: (v: boolean) =>
                        persist({ ...draft, launch_on_startup: v }),
                    },
                    {
                      settingId: "system-startup-min",
                      label: "Start Minimized to Tray",
                      sub: "Keep Clippy out of your way in the system tray at launch",
                      val: draft.start_minimized ?? true,
                      onChange: (v: boolean) =>
                        persist({ ...draft, start_minimized: v }),
                    },
                    {
                      settingId: "system-startup-tray",
                      label: "Keep Clipping When Window Closes",
                      sub: "Closing the UI frees all window memory while Clippy Background stays ready",
                      val: draft.minimize_to_tray,
                      onChange: (v: boolean) =>
                        persist({ ...draft, minimize_to_tray: v }),
                    },
                    {
                      settingId: "system-discord-rpc",
                      label: "Discord Rich Presence",
                      sub: "Show \"Clipping [Game]\" with official game art and a Download Clippy button on Discord while playing",
                      val: draft.discord_rich_presence ?? true,
                      onChange: (v: boolean) =>
                        persist({ ...draft, discord_rich_presence: v }),
                    },
                  ].map((item) => (
                    <div
                      key={item.label}
                      data-setting-id={item.settingId}
                      className={`flex items-center justify-between gap-4 px-4 py-3.5 ${highlightRing(item.settingId)}`}
                    >
                      <div>
                        <div className="text-xs font-semibold text-zinc-100">
                          {item.label}
                        </div>
                        <div className="text-xs text-zinc-400 mt-0.5">
                          {item.sub}
                        </div>
                      </div>
                      <ToggleSwitch
                        checked={item.val}
                        onChange={item.onChange}
                        ariaLabel={item.label}
                      />
                    </div>
                  ))}
                </div>
                  </>
                )}

                {/* Diagnostics & Crash Logs */}
                {subTab === "updates" && (
                  <>
                <div className="text-[10px] font-semibold uppercase tracking-wider text-zinc-500 pt-1 -mb-2.5">
                  Diagnostics &amp; Updates
                </div>

                <div
                  data-setting-id="system-auto-updates"
                  className={`flex items-center justify-between gap-4 rounded-lg bg-surface-2 px-4 py-3.5 ${highlightRing("system-auto-updates")}`}
                >
                  <div>
                    <div className="text-xs font-semibold text-zinc-100">
                      Automatically Check for Updates
                    </div>
                    <div className="text-[11px] text-zinc-400 mt-0.5">
                      Quietly checks GitHub Releases on startup and in the background. Fails silently when offline so it never interrupts you.
                    </div>
                  </div>
                  <ToggleSwitch
                    checked={draft.auto_check_updates ?? true}
                    onChange={(auto_check_updates) =>
                      persist({ ...draft, auto_check_updates })
                    }
                    ariaLabel="Automatically Check for Updates"
                  />
                </div>

                <div
                  data-setting-id="system-logs"
                  className={`flex items-center justify-between gap-3 rounded-lg bg-surface-2 px-4 py-3.5 ${highlightRing("system-logs")}`}
                >
                  <div>
                    <div className="text-xs font-semibold text-zinc-100">
                      Error &amp; Crash Logs
                    </div>
                    <div className="text-xs text-zinc-400 mt-0.5">
                      Clippy automatically writes rotating logs and crash
                      reports inside AppData for troubleshooting.
                    </div>
                  </div>
                  <button
                    type="button"
                    onClick={() => api.openLogsFolder().catch(() => {})}
                    className="px-3.5 py-2 rounded-xl bg-surface-2 hover:bg-surface-3 border border-zinc-700 text-xs font-semibold text-zinc-100 flex items-center gap-1.5 shrink-0 transition-colors"
                  >
                    <FileText className="w-3.5 h-3.5 text-accent" />
                    Open Logs Folder
                  </button>
                </div>

                {/* About & Version */}
                <div
                  data-setting-id="system-updates"
                  className={`rounded-lg bg-surface-2 px-4 py-4 space-y-3 ${highlightRing("system-updates")}`}
                >
                  <div className="flex items-center justify-between gap-3">
                    <div className="space-y-1">
                      <div className="flex items-center gap-2">
                        <span className="text-sm font-semibold text-white">
                          Clippy
                        </span>
                        {appVersion && (
                          <span className="px-2 py-0.5 rounded-full bg-accent/15 border border-accent/35 text-accent text-[11px] font-semibold tabular-nums">
                            v{appVersion}
                          </span>
                        )}
                        {onOpenChangelog && (
                          <button
                            type="button"
                            onClick={onOpenChangelog}
                            className="text-[11px] font-medium text-zinc-400 hover:text-accent underline decoration-zinc-700 hover:decoration-accent underline-offset-2 transition-colors"
                          >
                            What&apos;s New
                          </button>
                        )}
                        <button
                          type="button"
                          onClick={() =>
                            api
                              .openExternalUrl("https://github.com/Gravxd/clippy")
                              .catch(() => {})
                          }
                          className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full bg-surface-0 hover:bg-amber-400/10 border border-zinc-800 hover:border-amber-400/35 text-[11px] font-medium text-zinc-300 hover:text-amber-300 transition-colors"
                        >
                          <Star className="w-3 h-3 text-amber-400" />
                          Star on GitHub
                        </button>
                        <span className="text-xs text-zinc-500">
                          · Published by Grav
                        </span>
                      </div>
                      <div className="text-xs text-zinc-400">
                        {updateState.state === "error"
                          ? updateState.message
                          : updateState.state === "ready"
                            ? `Version v${updateState.version} is downloaded and ready to install.`
                            : updateState.state === "downloading"
                              ? `Downloading Clippy v${updateState.version} (${updateState.percent}%)...`
                              : manualCheckPhase === "checked" &&
                                  updateState.state === "up_to_date"
                                ? "You're running the latest version of Clippy."
                                : (draft.auto_check_updates ?? true)
                                  ? "Checks for updates automatically on startup from GitHub Releases."
                                  : "Automatic update checks are off. Click Check for Updates anytime."}
                      </div>
                    </div>
                    <div className="flex items-center gap-2 shrink-0">
                      {updateState.state === "ready" ? (
                        <button
                          type="button"
                          onClick={onInstallUpdate}
                          className="px-3.5 py-2 rounded-xl bg-emerald-500 hover:bg-emerald-400 text-zinc-950 text-xs font-semibold flex items-center gap-1.5 shadow-sm shadow-emerald-500/25 transition-all"
                        >
                          <ArrowDownCircle className="w-3.5 h-3.5" />
                          Restart &amp; Update v{updateState.version}
                        </button>
                      ) : updateState.state === "downloading" ? (
                        <button
                          type="button"
                          disabled
                          className="px-3.5 py-2 rounded-xl bg-accent/15 border border-accent/40 text-accent text-xs font-semibold flex items-center gap-1.5 tabular-nums transition-all"
                        >
                          <Loader2 className="w-3.5 h-3.5 animate-spin" />
                          Downloading {updateState.percent}%
                        </button>
                      ) : manualCheckPhase === "checking" ||
                        updateState.state === "checking" ? (
                        <button
                          type="button"
                          disabled
                          className="px-3.5 py-2 rounded-xl bg-surface-2 border border-zinc-700 text-zinc-200 text-xs font-semibold flex items-center gap-1.5 transition-all"
                        >
                          <Loader2 className="w-3.5 h-3.5 animate-spin text-accent" />
                          Checking...
                        </button>
                      ) : manualCheckPhase === "checked" &&
                        updateState.state === "up_to_date" ? (
                        <button
                          type="button"
                          onClick={handleCheckUpdates}
                          className="px-3.5 py-2 rounded-xl bg-emerald-500/15 border border-emerald-500/35 text-emerald-300 text-xs font-semibold flex items-center gap-1.5 transition-all"
                        >
                          <Check className="w-3.5 h-3.5" />
                          Up to Date
                        </button>
                      ) : (
                        <button
                          type="button"
                          onClick={handleCheckUpdates}
                          className="px-3.5 py-2 rounded-xl bg-surface-2 hover:bg-surface-3 border border-zinc-700 text-xs font-semibold text-zinc-100 flex items-center gap-1.5 transition-all"
                        >
                          <RefreshCw className="w-3.5 h-3.5 text-zinc-400" />
                          {updateState.state === "error"
                            ? "Retry Update"
                            : "Check for Updates"}
                        </button>
                      )}
                      <button
                        type="button"
                        onClick={onRerunWizard}
                        className="px-3.5 py-2 rounded-xl bg-surface-0 hover:bg-surface-2 border border-zinc-800 text-xs font-medium text-zinc-300 flex items-center gap-1.5 transition-colors"
                      >
                        <RotateCcw className="w-3.5 h-3.5" />
                        Setup Wizard
                      </button>
                    </div>
                  </div>

                  {updateState.state === "downloading" && (
                    <div className="h-1.5 rounded-full bg-surface-0 overflow-hidden">
                      <div
                        className="h-full bg-accent transition-all duration-200"
                        style={{ width: `${updateState.percent}%` }}
                      />
                    </div>
                  )}
                </div>
                  </>
                )}
              </section>
            )}

          {/* ACCESSIBILITY */}
          {showSection("accessibility") &&
            matchesSearch(
              "accessibility reduced motion high contrast borders text size scale font readability"
            ) && (
              <section className="space-y-5">
                <div className="text-[10px] font-semibold uppercase tracking-wider text-zinc-500 -mb-2.5">
                  Display &amp; Motion
                </div>
                <div className="rounded-lg bg-surface-2 divide-y divide-white/[0.06]">
                  <div
                    data-setting-id="a11y-motion"
                    className={`flex items-center justify-between gap-4 px-4 py-3.5 rounded-t-2xl ${highlightRing("a11y-motion")}`}
                  >
                    <div>
                      <div className="text-xs font-semibold text-zinc-100">
                        Reduce Motion
                      </div>
                      <div className="text-xs text-zinc-400 mt-0.5">
                        Minimizes UI animations and transitions across the app
                      </div>
                    </div>
                    <ToggleSwitch
                      checked={draft.accessibility?.reduced_motion ?? false}
                      onChange={(reduced_motion) =>
                        persist({
                          ...draft,
                          accessibility: {
                            reduced_motion,
                            high_contrast:
                              draft.accessibility?.high_contrast ?? false,
                            text_scale:
                              draft.accessibility?.text_scale ?? "normal",
                          },
                        })
                      }
                      ariaLabel="Reduce Motion"
                    />
                  </div>

                  <div
                    data-setting-id="a11y-contrast"
                    className={`flex items-center justify-between gap-4 px-4 py-3.5 ${highlightRing("a11y-contrast")}`}
                  >
                    <div>
                      <div className="text-xs font-semibold text-zinc-100">
                        High-Contrast Borders
                      </div>
                      <div className="text-xs text-zinc-400 mt-0.5">
                        Strengthens card outlines and control borders for better
                        legibility
                      </div>
                    </div>
                    <ToggleSwitch
                      checked={draft.accessibility?.high_contrast ?? false}
                      onChange={(high_contrast) =>
                        persist({
                          ...draft,
                          accessibility: {
                            reduced_motion:
                              draft.accessibility?.reduced_motion ?? false,
                            high_contrast,
                            text_scale:
                              draft.accessibility?.text_scale ?? "normal",
                          },
                        })
                      }
                      ariaLabel="High-Contrast Borders"
                    />
                  </div>

                  <div
                    data-setting-id="a11y-scale"
                    className={`px-4 py-4 space-y-2.5 rounded-b-2xl ${highlightRing("a11y-scale")}`}
                  >
                    {(() => {
                      const raw = draft.accessibility?.text_scale ?? "100";
                      const num = Number(raw);
                      const scalePct =
                        Number.isFinite(num) && num >= 75 && num <= 135
                          ? num
                          : raw === "large"
                            ? 90
                            : 100;
                      const setScale = (nextPct: number) =>
                        persist({
                          ...draft,
                          accessibility: {
                            reduced_motion:
                              draft.accessibility?.reduced_motion ?? false,
                            high_contrast:
                              draft.accessibility?.high_contrast ?? false,
                            text_scale: String(nextPct),
                          },
                        });
                      return (
                        <>
                          <div className="flex items-center justify-between gap-4">
                            <div>
                              <div className="text-xs font-semibold text-zinc-100">
                                Interface Scale
                              </div>
                              <div className="text-xs text-zinc-400 mt-0.5">
                                Adjust overall UI &amp; text size smoothly for
                                your monitor resolution.
                              </div>
                            </div>
                            <div className="flex items-center gap-2 shrink-0">
                              <span className="text-xs font-semibold text-accent tabular-nums">
                                {scalePct}%
                              </span>
                              {scalePct !== 100 && (
                                <button
                                  type="button"
                                  onClick={() => setScale(100)}
                                  className="px-2 py-0.5 rounded-md bg-surface-0 hover:bg-surface-2 border border-zinc-800 text-[11px] font-medium text-zinc-400 hover:text-white transition-colors"
                                >
                                  Reset
                                </button>
                              )}
                            </div>
                          </div>
                          <input
                            type="range"
                            min={80}
                            max={125}
                            step={5}
                            value={scalePct}
                            onChange={(e) => setScale(Number(e.target.value))}
                            className="w-full clippy-slider"
                          />
                          <div className="flex justify-between text-[10px] text-zinc-500 tabular-nums">
                            <span>Compact (80%)</span>
                            <span>Default (100%)</span>
                            <span>Large (125%)</span>
                          </div>
                        </>
                      );
                    })()}
                  </div>
                </div>
              </section>
            )}
          </div>
          </div>
        </div>
      </div>

      {/* Per-Game Card Override Modal */}
      {editingGame && (
        <div
          onClick={() => setEditingGame(null)}
          className="fixed inset-0 z-50 bg-black/70 backdrop-blur-sm flex items-center justify-center p-4"
        >
          <div
            onClick={(e) => e.stopPropagation()}
            className="w-full max-w-md rounded-xl bg-[#191b20] border border-white/[0.1] shadow-2xl overflow-hidden"
          >
            <div className="px-5 py-4 border-b border-white/[0.06] flex items-center justify-between gap-3">
              <div className="flex items-center gap-3 min-w-0">
                {editingGame.icon_path ? (
                  <img
                    src={api.mediaUrl(editingGame.icon_path)}
                    alt=""
                    className="w-8 h-8 rounded-md object-contain shrink-0 bg-surface-0 p-1"
                  />
                ) : (
                  <div className="w-8 h-8 rounded-md bg-surface-0 flex items-center justify-center shrink-0">
                    <Gamepad2 className="w-4 h-4 text-zinc-400" />
                  </div>
                )}
                <div className="min-w-0">
                  <h3 className="text-sm font-bold text-white truncate">
                    {editingGame.name}
                  </h3>
                  <div className="text-[11px] text-zinc-400 truncate">
                    {editingGame.launcher}
                    {editingGame.process_name ? ` · ${editingGame.process_name}` : ""}
                  </div>
                </div>
              </div>
              <button
                type="button"
                onClick={() => setEditingGame(null)}
                className="p-1.5 rounded-md text-zinc-500 hover:text-zinc-200 hover:bg-white/[0.06]"
              >
                <X className="w-4 h-4" />
              </button>
            </div>

            <div className="p-5 space-y-4">
              <div className="rounded-lg bg-surface-2 px-4 py-3 flex items-center justify-between gap-4">
                <div>
                  <div className="text-xs font-semibold text-zinc-100">
                    Custom Quality Override
                  </div>
                  <div className="text-[11px] text-zinc-400 mt-0.5">
                    Use dedicated resolution, framerate, bitrate, and clip length for this game.
                  </div>
                </div>
                <ToggleSwitch
                  checked={modalOverrideOn}
                  onChange={setModalOverrideOn}
                  ariaLabel="Custom Quality Override"
                />
              </div>

              {modalOverrideOn && (
                <div className="rounded-lg bg-surface-2 divide-y divide-white/[0.06]">
                  <div className="px-4 py-3 flex items-center justify-between gap-3">
                    <span className="text-xs font-semibold text-zinc-200">
                      Resolution
                    </span>
                    <Select
                      className="w-40"
                      value={modalRes}
                      onChange={setModalRes}
                      options={[
                        { value: "p720", label: "720p" },
                        { value: "p1080", label: "1080p" },
                        { value: "p1440", label: "1440p" },
                        { value: "p2160", label: "4K (2160p)" },
                        { value: "native", label: "Native" },
                      ]}
                    />
                  </div>
                  <div className="px-4 py-3 flex items-center justify-between gap-3">
                    <span className="text-xs font-semibold text-zinc-200">
                      Framerate
                    </span>
                    <div className="inline-flex p-0.5 rounded-md bg-surface-0">
                      {([30, 60, 120] as const).map((fps) => (
                        <button
                          key={fps}
                          type="button"
                          onClick={() => setModalFps(fps)}
                          className={`px-3 py-1 rounded text-xs font-semibold tabular-nums transition-colors ${
                            modalFps === fps
                              ? "bg-accent text-white"
                              : "text-zinc-400 hover:text-zinc-100"
                          }`}
                        >
                          {fps} fps
                        </button>
                      ))}
                    </div>
                  </div>
                  <div className="px-4 py-3 flex items-center justify-between gap-3">
                    <span className="text-xs font-semibold text-zinc-200">
                      Bitrate Tier
                    </span>
                    <Select<"standard" | "high" | "ultra">
                      className="w-44"
                      value={modalTier}
                      onChange={setModalTier}
                      options={[
                        {
                          value: "standard",
                          label: `Standard (${Math.round(overrideBitrateKbps(modalRes, modalFps, "standard") / 1000)} Mbps)`,
                        },
                        {
                          value: "high",
                          label: `High (${Math.round(overrideBitrateKbps(modalRes, modalFps, "high") / 1000)} Mbps)`,
                        },
                        {
                          value: "ultra",
                          label: `Ultra (${Math.round(overrideBitrateKbps(modalRes, modalFps, "ultra") / 1000)} Mbps)`,
                        },
                      ]}
                    />
                  </div>
                  <div className="px-4 py-3 flex items-center justify-between gap-3">
                    <span className="text-xs font-semibold text-zinc-200">
                      Clip Length
                    </span>
                    <Select
                      className="w-40"
                      value={modalDur}
                      onChange={setModalDur}
                      options={DURATIONS.map((d) => ({
                        value: d.secs,
                        label: formatLengthLabel(d.secs),
                      }))}
                    />
                  </div>
                </div>
              )}

              {editingGame.process_name && (
                <div className="rounded-lg bg-surface-2 px-4 py-3 flex items-center justify-between gap-4">
                  <div>
                    <div className="text-xs font-semibold text-zinc-100">
                      Ignore This App
                    </div>
                    <div className="text-[11px] text-zinc-400 mt-0.5">
                      Never auto-detect or trigger game capture for {editingGame.process_name}.
                    </div>
                  </div>
                  <ToggleSwitch
                    checked={modalIgnored}
                    onChange={setModalIgnored}
                    ariaLabel="Ignore This App"
                  />
                </div>
              )}
            </div>

            <div className="px-5 py-3.5 border-t border-white/[0.06] flex items-center justify-end gap-2 bg-surface-0/50">
              <button
                type="button"
                onClick={() => setEditingGame(null)}
                className="px-3.5 py-2 rounded-md bg-surface-2 hover:bg-surface-3 text-xs font-semibold text-zinc-300 transition-colors"
              >
                Cancel
              </button>
              <button
                type="button"
                onClick={saveGameCardModal}
                className="px-4 py-2 rounded-md bg-accent hover:bg-accent-hover text-xs font-semibold text-white transition-colors"
              >
                Save Changes
              </button>
            </div>
          </div>
        </div>
      )}

      <ConfirmModal
        open={cleanupConfirmOpen}
        title={`Delete ${matchingCleanupClips.length} ${matchingCleanupClips.length === 1 ? "clip" : "clips"}?`}
        description={`This will permanently remove ${matchingCleanupClips.length} ${matchingCleanupClips.length === 1 ? "clip" : "clips"} (${formatBytes(matchingCleanupBytes)}) for ${cleanupGame === "__all__" ? "all games" : cleanupGame} (${selectedTimeframe.label.toLowerCase()})${cleanupKeepFavorites ? ", keeping your favorited clips safe" : ""}. This cannot be undone.`}
        confirmLabel={`Delete ${matchingCleanupClips.length} ${matchingCleanupClips.length === 1 ? "Clip" : "Clips"}`}
        danger
        onCancel={() => setCleanupConfirmOpen(false)}
        onConfirm={runManualCleanup}
      />
    </div>
  );
}
