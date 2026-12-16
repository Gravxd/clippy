import { useEffect, useRef, useState } from "react";
import {
  Accessibility,
  ArrowDownCircle,
  Check,
  FileText,
  FolderOpen,
  Gamepad2,
  HardDrive,
  Headphones,
  Keyboard,
  Loader2,
  Monitor,
  Plus,
  RefreshCw,
  RotateCcw,
  Search,
  Sparkles,
  Star,
  Trash2,
  Video,
} from "lucide-react";
import type {
  AppConfig,
  AudioDevice,
  ClipRecord,
  DisplayInfo,
  DriveInfo,
  GameOverride,
  HardwareCapabilities,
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
import { formatLengthLabel } from "./OnboardingWizard";

interface SettingsViewProps {
  config: AppConfig;
  clips: ClipRecord[];
  updateState: UpdateState;
  onInstallUpdate: () => void;
  onConfigSaved: (next: AppConfig) => void;
  onClipsChanged: () => void;
  onNotify: (msg: string) => void;
  onRerunWizard: () => void;
  onOpenChangelog?: () => void;
}

type SettingsSection =
  | "capture"
  | "audio"
  | "hotkeys"
  | "storage"
  | "games"
  | "system"
  | "accessibility";

const SECTIONS: { id: SettingsSection; label: string; icon: typeof Video }[] = [
  { id: "capture", label: "Capture", icon: Video },
  { id: "audio", label: "Audio", icon: Headphones },
  { id: "hotkeys", label: "Keybinds", icon: Keyboard },
  { id: "storage", label: "Storage", icon: HardDrive },
  { id: "games", label: "Games", icon: Gamepad2 },
  { id: "system", label: "System", icon: Monitor },
  { id: "accessibility", label: "Accessibility", icon: Accessibility },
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

export function SettingsView({
  config: initial,
  clips,
  updateState,
  onInstallUpdate,
  onConfigSaved,
  onClipsChanged,
  onNotify,
  onRerunWizard,
  onOpenChangelog,
}: SettingsViewProps) {
  const [section, setSection] = useState<SettingsSection>("capture");
  const [search, setSearch] = useState("");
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
  const [newGameApp, setNewGameApp] = useState("");
  const [newIgnoredApp, setNewIgnoredApp] = useState("");
  const [showAllIgnored, setShowAllIgnored] = useState(false);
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

  useEffect(() => {
    setDraft(initial);
  }, [initial]);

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
    setDraft(next);
    const saved = await api.saveConfig(next);
    onConfigSaved(saved);
    setSavedVisible(true);
    if (saveTimerRef.current) clearTimeout(saveTimerRef.current);
    saveTimerRef.current = setTimeout(() => setSavedVisible(false), 1600);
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

  const matchesSearch = (keywords: string) => {
    if (!search.trim()) return true;
    return keywords.toLowerCase().includes(search.toLowerCase());
  };

  const showSection = (id: SettingsSection) =>
    search.trim().length > 0 || section === id;

  return (
    <div className="h-full flex flex-col overflow-hidden">
      {/* Header */}
      <header className="px-7 py-5 border-b border-zinc-900 flex items-center justify-between gap-4 shrink-0">
        <div className="flex items-center gap-3">
          <div>
            <h1 className="font-brand-black text-2xl text-white">Settings</h1>
            <p className="text-xs text-zinc-400 mt-0.5">
              Changes apply immediately without restarting.
            </p>
          </div>
          {/* Always mounted, smooth opacity fade in/out with zero layout shift */}
          <span
            className={`px-2.5 py-1 rounded-full bg-emerald-500/15 border border-emerald-500/30 text-emerald-400 text-xs font-semibold flex items-center gap-1 transition-opacity duration-300 ${
              savedVisible ? "opacity-100" : "opacity-0 pointer-events-none"
            }`}
          >
            <Check className="w-3 h-3" /> Saved
          </span>
        </div>

        <div className="flex items-center gap-2.5">
          <div className="relative w-64">
            <Search className="w-4 h-4 text-zinc-500 absolute left-3.5 top-1/2 -translate-y-1/2" />
            <input
              type="text"
              placeholder="Find a setting..."
              value={search}
              onChange={(e) => setSearch(e.target.value)}
              className="w-full bg-surface-1 border border-zinc-800 rounded-xl pl-10 pr-3.5 py-2 text-xs text-zinc-100 placeholder:text-zinc-500 focus:outline-none focus:border-accent transition-colors"
            />
          </div>
          <button
            type="button"
            onClick={onRerunWizard}
            className="px-3.5 py-2 rounded-xl bg-surface-1 hover:bg-surface-2 border border-zinc-800 text-xs font-medium text-zinc-300 flex items-center gap-1.5 transition-colors"
          >
            <Sparkles className="w-3.5 h-3.5 text-accent" />
            Setup Wizard
          </button>
        </div>
      </header>

      <div className="flex-1 overflow-hidden flex">
        {/* Sub-nav */}
        <nav className="w-52 border-r border-zinc-900 p-4 space-y-1 shrink-0">
          {SECTIONS.map((s) => {
            const Icon = s.icon;
            const active = !search.trim() && section === s.id;
            return (
              <button
                key={s.id}
                type="button"
                onClick={() => {
                  setSearch("");
                  setSection(s.id);
                }}
                className={`w-full flex items-center gap-2.5 px-3 py-2.5 rounded-xl text-xs font-semibold transition-all ${
                  active
                    ? "bg-accent-soft text-white border border-accent/30"
                    : "text-zinc-400 hover:text-zinc-100 hover:bg-surface-1 border border-transparent"
                }`}
              >
                <Icon
                  className={`w-4 h-4 ${active ? "text-accent" : "text-zinc-500"}`}
                />
                {s.label}
              </button>
            );
          })}
        </nav>

        {/* Body — centered spacious canvas sized for 1440p+ monitors */}
        <div className="flex-1 overflow-y-auto px-10 py-8">
          <div className="max-w-4xl mx-auto space-y-8">
          {/* CAPTURE */}
          {showSection("capture") &&
            matchesSearch(
              "capture quality resolution fps bitrate format 720p 1080p 1440p 2160p 4k duration length cursor sound notification alert display monitor desktop screen av1 hevc hdr tone mapping"
            ) && (
              <section className="space-y-5">
                <div className="text-center pb-2">
                  <div className="w-11 h-11 rounded-2xl bg-accent-soft border border-accent/25 text-accent flex items-center justify-center mx-auto mb-3">
                    <Video className="w-5 h-5" />
                  </div>
                  <h2 className="font-brand-black text-2xl text-white">
                    Capture &amp; Quality
                  </h2>
                  <p className="text-xs text-zinc-400 mt-1">
                    Tune your resolution, framerate, clip length, and visual quality.
                  </p>
                </div>

                <div className="grid grid-cols-3 gap-3.5">
                  <div className="rounded-2xl bg-surface-1 border border-zinc-800/90 p-3.5 space-y-2">
                    <label className="text-xs font-semibold text-zinc-200 block">
                      Resolution
                    </label>
                    <Select
                      value={draft.capture.resolution}
                      onChange={(resolution) =>
                        persist({
                          ...draft,
                          capture: {
                            ...draft.capture,
                            preset: "custom",
                            resolution,
                            bitrate_kbps: recommendedBitrateKbps(
                              resolution,
                              draft.capture.fps
                            ),
                          },
                        })
                      }
                      options={[
                        { value: "p720", label: "720p (Default)" },
                        { value: "p1080", label: "1080p Full HD" },
                        { value: "p1440", label: "1440p QHD" },
                        {
                          value: "p2160",
                          label: "4K Ultra HD (2160p)",
                          hint: has4kDisplay
                            ? "Matches your 4K display"
                            : "Best on 4K monitors",
                        },
                        {
                          value: "native",
                          label: primaryDisplay
                            ? `Native (${primaryDisplay.width}×${primaryDisplay.height})`
                            : "Native Monitor",
                        },
                      ]}
                    />
                    <p className="text-[11px] text-zinc-500 leading-snug">
                      Higher looks sharper; 720p keeps clips small and fast to
                      share.
                    </p>
                  </div>

                  <div className="rounded-2xl bg-surface-1 border border-zinc-800/90 p-3.5 space-y-2">
                    <label className="text-xs font-semibold text-zinc-200 block">
                      Framerate
                    </label>
                    <Select
                      value={draft.capture.fps}
                      onChange={(fps) =>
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
                      options={[
                        { value: 30, label: "30 fps" },
                        { value: 60, label: "60 fps (Default)" },
                        { value: 120, label: "120 fps" },
                      ]}
                    />
                    <p className="text-[11px] text-zinc-500 leading-snug">
                      60 fps is smooth for most games; 120 fps is ultra-fluid
                      with larger files.
                    </p>
                  </div>

                  <div className="rounded-2xl bg-surface-1 border border-zinc-800/90 p-3.5 space-y-2">
                    <label className="text-xs font-semibold text-zinc-200 block">
                      Video Format
                    </label>
                    <Select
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
                          hint: hwCaps && !hwCaps.hevc ? "Not supported on this GPU" : "Smaller files, sharp quality",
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
                    <p className="text-[11px] text-zinc-500 leading-snug">
                      H.264 plays everywhere; H.265 &amp; AV1 keep clips crisp at
                      much smaller file sizes.
                    </p>
                  </div>
                </div>

                <div className="rounded-2xl bg-surface-1 border border-zinc-800/90 p-4 space-y-4">
                  <div className="space-y-2.5">
                    <div className="flex justify-between text-xs">
                      <span className="font-semibold text-zinc-200">
                        Clip Length
                      </span>
                      <span className="font-semibold text-accent">
                        {formatLengthLabel(draft.capture.replay_duration_secs)}
                      </span>
                    </div>
                    <div className="grid grid-cols-7 gap-2">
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
                            className={`py-2 rounded-xl text-xs font-semibold border transition-all ${
                              active
                                ? "bg-accent text-white border-accent shadow-sm"
                                : "bg-surface-2 text-zinc-300 border-zinc-800 hover:border-zinc-700"
                            }`}
                          >
                            {d.label}
                          </button>
                        );
                      })}
                    </div>
                  </div>

                  <div className="space-y-2">
                    <div className="flex items-center justify-between text-xs">
                      <span className="font-semibold text-zinc-200">
                        Video Quality (Bitrate)
                      </span>
                      <div className="flex items-center gap-2">
                        {(() => {
                          const info = describeBitrate(
                            draft.capture.bitrate_kbps,
                            draft.capture.resolution,
                            draft.capture.fps
                          );
                          return (
                            <span className={`text-[11px] font-medium ${info.color}`}>
                              {info.tag}
                            </span>
                          );
                        })()}
                        <span className="font-semibold text-accent tabular-nums">
                          {(draft.capture.bitrate_kbps / 1000).toFixed(0)} Mbps
                        </span>
                      </div>
                    </div>
                    <input
                      type="range"
                      min={4000}
                      max={80000}
                      step={2000}
                      value={draft.capture.bitrate_kbps}
                      onChange={(e) =>
                        persist({
                          ...draft,
                          capture: {
                            ...draft.capture,
                            preset: "custom",
                            bitrate_kbps: Number(e.target.value),
                          },
                        })
                      }
                      className="w-full clippy-slider"
                    />
                    <p className="text-[11px] text-zinc-500 leading-relaxed">
                      Controls how much detail is kept each second. Raising
                      bitrate makes fast gameplay look sharper and less blocky,
                      but increases clip file size. Auto-adjusts when you change
                      resolution or framerate.
                    </p>
                  </div>

                  {estimate && (
                    <div className="flex items-center gap-6 pt-2.5 border-t border-zinc-800/80 text-xs text-zinc-400">
                      <span>
                        Estimated clip size:{" "}
                        <strong className="text-zinc-100">
                          ~{estimate.clip_file_mb.toFixed(0)} MB
                        </strong>
                      </span>
                      <span>
                        Background memory:{" "}
                        <strong className="text-emerald-400">
                          ~{estimate.ram_buffer_mb.toFixed(0)} MB
                        </strong>
                      </span>
                    </div>
                  )}
                </div>

                <div className="rounded-2xl bg-surface-1 border border-zinc-800/90 p-4 flex items-center justify-between gap-4">
                  <div>
                    <div className="text-xs font-semibold text-zinc-100">
                      Desktop Capture Display
                    </div>
                    <div className="text-xs text-zinc-400 mt-0.5">
                      Used when no game is running (falls back to Desktop automatically).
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

                <div className="rounded-2xl bg-surface-1 border border-zinc-800/90 divide-y divide-zinc-800/70">
                  {[
                    {
                      label: "Auto HDR Tone-Mapping",
                      sub: hwCaps?.hdr_display_active
                        ? "HDR display active — automatically converts HDR gameplay into accurate, vibrant colors"
                        : "Automatically converts HDR gameplay into vibrant colors instead of washed-out footage",
                      val: draft.capture.hdr_tone_mapping ?? true,
                      onChange: (v: boolean) =>
                        persist({
                          ...draft,
                          capture: { ...draft.capture, hdr_tone_mapping: v },
                        }),
                    },
                    {
                      label: "In-Game Clip Notification",
                      sub: "Show a subtle banner over your game when a clip saves",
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
                      label: "Long Recording Corner Indicator",
                      sub: "Show a tiny pulsing REC timer pill in the corner while Long Recording is active",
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
                      label: "Clip Saved Sound",
                      sub: "Play a soft chime when a clip is saved",
                      val: draft.capture.save_sound,
                      onChange: (v: boolean) =>
                        persist({
                          ...draft,
                          capture: { ...draft.capture, save_sound: v },
                        }),
                    },
                    {
                      label: "Show Mouse Cursor",
                      sub: "Include your mouse pointer inside saved clips",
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
                      className="flex items-center justify-between gap-4 px-4 py-3.5"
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

                  {(draft.capture.show_clip_notification ||
                    draft.capture.show_recording_indicator) && (
                    <div className="flex items-center justify-between gap-4 px-4 py-3.5">
                      <div>
                        <div className="text-xs font-semibold text-zinc-100">
                          Overlay Corner Position
                        </div>
                        <div className="text-xs text-zinc-400 mt-0.5">
                          Choose which screen corner in-game popups and the REC pill appear in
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
                    <div className="px-4 py-3.5 space-y-2">
                      <div className="flex items-center justify-between text-xs">
                        <div>
                          <div className="font-semibold text-zinc-100">
                            Save Sound Volume
                          </div>
                          <div className="text-zinc-400 mt-0.5">
                            Adjust how loud the clip-saved chime plays
                          </div>
                        </div>
                        <span className="font-semibold text-accent tabular-nums">
                          {Math.round((draft.capture.save_sound_volume ?? 0.8) * 100)}%
                        </span>
                      </div>
                      <input
                        type="range"
                        min={0.1}
                        max={1}
                        step={0.05}
                        value={draft.capture.save_sound_volume ?? 0.8}
                        onChange={(e) =>
                          persist({
                            ...draft,
                            capture: {
                              ...draft.capture,
                              save_sound_volume: parseFloat(e.target.value),
                            },
                          })
                        }
                        className="w-full clippy-slider"
                      />
                    </div>
                  )}
                </div>
              </section>
            )}

          {/* AUDIO — Clean Input & Output Device Sections */}
          {showSection("audio") &&
            matchesSearch(
              "audio input output mic microphone speaker headset volume device track mute youtube music spotify chrome browser exclude app game only discord noise gate push to talk meter"
            ) && (
              <section className="space-y-4">
                <div>
                  <h2 className="font-brand-black text-lg text-white">
                    Audio Devices
                  </h2>
                  <p className="text-xs text-zinc-400 mt-1 leading-relaxed">
                    Toggle any output or input devices you want Clippy to record
                    and adjust their volume. Every enabled device is saved on
                    its own track so you can mute or mix them in the editor.
                  </p>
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

                <AudioDevicePicker
                  title="Input Devices (Microphones)"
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

                {/* Microphone Noise Gate & Push-to-Talk */}
                <div className="rounded-2xl bg-surface-1 border border-zinc-800/90 p-4 space-y-4">
                  <div>
                    <div className="text-sm font-semibold text-zinc-100">
                      Microphone Cleanup
                    </div>
                    <div className="text-xs text-zinc-400 mt-0.5">
                      Keep mechanical keyboard clatter, PC fans, and background
                      hum out of your mic track.
                    </div>
                  </div>

                  <div className="rounded-xl bg-surface-0/70 border border-zinc-800/80 divide-y divide-zinc-800/70">
                    <div className="px-3.5 py-3 space-y-3">
                      <div className="flex items-center justify-between gap-4">
                        <div>
                          <div className="text-xs font-semibold text-zinc-100">
                            Mic Noise Gate
                          </div>
                          <div className="text-[11px] text-zinc-400 mt-0.5">
                            Smoothly mutes your mic between sentences when volume
                            drops below the threshold.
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
                        <div className="pt-2 border-t border-zinc-800/70 space-y-1.5">
                          <div className="flex items-center justify-between text-[11px]">
                            <span className="text-zinc-400">
                              Gate Sensitivity Threshold
                            </span>
                            <span className="font-semibold text-accent tabular-nums">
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

                    <div className="p-2">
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
                </div>

                {/* App Audio Filtering — Mute YouTube Music / Spotify / Chrome or record Game Only */}
                <div className="rounded-2xl bg-surface-1 border border-zinc-800/90 p-4 space-y-4">
                  <div>
                    <div className="text-sm font-semibold text-zinc-100">
                      App Audio Filtering
                    </div>
                    <div className="text-xs text-zinc-400 mt-0.5 leading-relaxed">
                      Keep background music or browsers (like YouTube Music or
                      Spotify) out of your clips without needing virtual audio
                      cables.
                    </div>
                  </div>

                  <div className="rounded-xl bg-surface-0/70 border border-zinc-800/80 divide-y divide-zinc-800/70">
                    <div className="flex items-center justify-between gap-4 px-3.5 py-3">
                      <div>
                        <div className="text-xs font-semibold text-zinc-100">
                          Record Game Audio Only
                        </div>
                        <div className="text-[11px] text-zinc-400 mt-0.5">
                          Automatically records only the active game — silences
                          YouTube Music, Spotify, browsers, and Windows alerts.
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

                    <div className="flex items-center justify-between gap-4 px-3.5 py-3">
                      <div>
                        <div className="text-xs font-semibold text-zinc-100">
                          Isolate Discord on Separate Track
                        </div>
                        <div className="text-[11px] text-zinc-400 mt-0.5">
                          Records Discord voice chat on its own track so you can
                          mute or rebalance friends in the editor.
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
                  </div>

                  {/* Quick-Mute Apps (Excluded from clip audio via Windows 11 Process Loopback) */}
                  <div className="space-y-2.5">
                    <div className="text-xs font-semibold text-zinc-200">
                      Mute Specific Apps in Clips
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
                            className={`px-2.5 py-1.5 rounded-lg text-xs font-semibold border transition-all ${
                              active
                                ? "bg-rose-500/18 border-rose-500/45 text-rose-300"
                                : "bg-surface-0 border-zinc-800 text-zinc-400 hover:text-zinc-100 hover:border-zinc-700"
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
                              className="inline-flex items-center gap-1.5 px-2.5 py-1 rounded-lg bg-rose-500/15 border border-rose-500/35 text-xs text-rose-200"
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
                        className="flex-1 bg-surface-0 border border-zinc-800 rounded-xl px-3 py-2 text-xs text-zinc-100 focus:outline-none focus:border-accent"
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
                        className="px-3.5 py-2 rounded-xl bg-surface-2 hover:bg-surface-3 border border-zinc-700 text-xs font-semibold text-white flex items-center gap-1"
                      >
                        <Plus className="w-3.5 h-3.5" /> Mute App
                      </button>
                    </div>
                  </div>
                </div>
              </section>
            )}

          {/* HOTKEYS */}
          {showSection("hotkeys") &&
            matchesSearch("hotkey keybind shortcut save clip bookmark long recording hold tap screenshot controller gamepad xbox") && (
              <section className="space-y-4">
                <div className="text-center pb-2">
                  <div className="w-11 h-11 rounded-2xl bg-accent-soft border border-accent/25 text-accent flex items-center justify-center mx-auto mb-3">
                    <Keyboard className="w-5 h-5" />
                  </div>
                  <h2 className="font-brand-black text-2xl text-white">
                    Capture Keybinds
                  </h2>
                  <p className="text-xs text-zinc-400 mt-1">
                    Customize shortcuts for instant clips, long recordings, and timeline bookmarks.
                  </p>
                </div>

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

                {/* Long Recording row with Tap / Hold trigger mode */}
                <div className="rounded-2xl bg-surface-1 border border-zinc-800/90 p-4 space-y-3">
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

                {/* Controller / Gamepad Shortcut (XInput — unset by default) */}
                <div className="rounded-2xl bg-surface-1 border border-zinc-800/90 p-4 flex items-center justify-between gap-4">
                  <div>
                    <div className="text-sm font-semibold text-zinc-100">
                      Controller Clip Shortcut
                    </div>
                    <div className="text-xs text-zinc-400 mt-0.5">
                      Save a clip directly from your Xbox / XInput controller (unset by default)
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
              </section>
            )}

          {/* STORAGE */}
          {showSection("storage") &&
            matchesSearch("storage folder drive disk space limit custom manual cleanup delete older game gb") && (
              <section className="space-y-4">
                <div className="flex items-center justify-between">
                  <h2 className="font-brand-black text-lg text-white">
                    Storage Location
                  </h2>
                  {storage && (
                    <span className="text-xs text-zinc-400">
                      Clippy uses{" "}
                      <strong className="text-accent">
                        {formatBytes(storage.clippy_used_bytes)}
                      </strong>{" "}
                      ({storage.clip_count} clips)
                    </span>
                  )}
                </div>

                <div className="space-y-2.5">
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

                <div className="rounded-2xl bg-surface-1 border border-zinc-800/90 p-4 space-y-4">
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

                  <div className="space-y-3 pt-1">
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

                {/* Storage Breakdown by Game */}
                {storageByGame.length > 0 && totalGameBytes > 0 && (
                  <div className="rounded-2xl bg-surface-1 border border-zinc-800/90 p-4 space-y-3">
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
                <div className="rounded-2xl bg-surface-1 border border-zinc-800/90 p-4 space-y-4">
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
              </section>
            )}

          {/* GAMES */}
          {showSection("games") &&
            matchesSearch("games apps auto detect custom exe override quality resolution fps duration") && (
              <section className="space-y-4">
                <h2 className="font-brand-black text-lg text-white">
                  Game Detection
                </h2>

                <div className="rounded-2xl bg-surface-1 border border-zinc-800/90 p-4 space-y-3">
                  <div className="text-xs font-semibold text-zinc-100">
                    Custom Games
                  </div>
                  <div className="flex flex-wrap gap-2">
                    {draft.games.custom_game_executables.length === 0 ? (
                      <span className="text-xs text-zinc-400">
                        Steam, Epic, Riot, FiveM, and fullscreen games are
                        detected automatically—even when you alt-tab.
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

                {/* Per-Game Quality & Duration Overrides */}
                <div className="rounded-2xl bg-surface-1 border border-zinc-800/90 p-4 space-y-4">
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

                {/* Ignored Apps / Exclusions */}
                <div className="rounded-2xl bg-surface-1 border border-zinc-800/90 p-4 space-y-3">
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
              </section>
            )}

          {/* SYSTEM */}
          {showSection("system") &&
            matchesSearch(
              "system startup windows boot minimized tray updates about version logs crash diagnostics"
            ) && (
              <section className="space-y-5">
                <div className="text-center pb-2">
                  <div className="w-11 h-11 rounded-2xl bg-accent-soft border border-accent/25 text-accent flex items-center justify-center mx-auto mb-3">
                    <Monitor className="w-5 h-5" />
                  </div>
                  <h2 className="font-brand-black text-2xl text-white">
                    System
                  </h2>
                  <p className="text-xs text-zinc-400 mt-1">
                    Control Windows startup behavior, diagnostic logs, and app
                    updates.
                  </p>
                </div>

                <div className="rounded-2xl bg-surface-1 border border-zinc-800/90 divide-y divide-zinc-800/70">
                  {[
                    {
                      label: "Run Clippy on Windows Startup",
                      sub: "Starts Clippy Background quietly when you sign in to Windows",
                      val: draft.launch_on_startup,
                      onChange: (v: boolean) =>
                        persist({ ...draft, launch_on_startup: v }),
                    },
                    {
                      label: "Start Minimized to Tray",
                      sub: "Keep Clippy out of your way in the system tray at launch",
                      val: draft.start_minimized ?? true,
                      onChange: (v: boolean) =>
                        persist({ ...draft, start_minimized: v }),
                    },
                    {
                      label: "Keep Clipping When Window Closes",
                      sub: "Closing the UI frees all window memory while Clippy Background stays ready",
                      val: draft.minimize_to_tray,
                      onChange: (v: boolean) =>
                        persist({ ...draft, minimize_to_tray: v }),
                    },
                  ].map((item) => (
                    <div
                      key={item.label}
                      className="flex items-center justify-between gap-4 px-4 py-3.5"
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

                {/* Diagnostics & Crash Logs */}
                <div className="flex items-center justify-between gap-3 rounded-2xl bg-surface-1 border border-zinc-800/90 px-4 py-3.5">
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
                <div className="rounded-2xl bg-surface-1 border border-zinc-800/90 px-4 py-4 space-y-3">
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
                                : "Checks for updates automatically on startup from GitHub Releases."}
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
              </section>
            )}

          {/* ACCESSIBILITY */}
          {showSection("accessibility") &&
            matchesSearch(
              "accessibility reduced motion high contrast borders text size scale font readability"
            ) && (
              <section className="space-y-5">
                <div className="text-center pb-2">
                  <div className="w-11 h-11 rounded-2xl bg-accent-soft border border-accent/25 text-accent flex items-center justify-center mx-auto mb-3">
                    <Accessibility className="w-5 h-5" />
                  </div>
                  <h2 className="font-brand-black text-2xl text-white">
                    Accessibility
                  </h2>
                  <p className="text-xs text-zinc-400 mt-1">
                    Adjust motion, contrast, and text scaling to suit your
                    display.
                  </p>
                </div>

                <div className="rounded-2xl bg-surface-1 border border-zinc-800/90 divide-y divide-zinc-800/70">
                  <div className="flex items-center justify-between gap-4 px-4 py-3.5">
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

                  <div className="flex items-center justify-between gap-4 px-4 py-3.5">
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

                  <div className="px-4 py-4 space-y-2.5">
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
