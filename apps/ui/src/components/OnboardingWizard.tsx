import { useEffect, useState } from "react";
import {
  ArrowLeft,
  ArrowRight,
  Check,
  FolderOpen,
  Gauge,
  HardDrive,
  Headphones,
  Keyboard,
  Sparkles,
  Zap,
} from "lucide-react";
import type {
  AppConfig,
  AudioDevice,
  DaemonStatus,
  DisplayInfo,
  DriveInfo,
  QualityPreset,
  ResourceEstimate,
  StorageOverview,
} from "../types";
import { api, formatBytes } from "../api";
import { DriveBar } from "./DriveBar";
import { formatKeybindLabel, KeybindRecorder } from "./KeybindRecorder";
import { AudioDevicePicker } from "./AudioDevicePicker";
import { ToggleSwitch } from "./ToggleSwitch";
import { ClippyLogo } from "./ClippyLogo";

interface OnboardingWizardProps {
  initialConfig: AppConfig;
  onComplete: (saved: AppConfig, initialDaemon?: DaemonStatus) => void;
}

interface WizardPreset {
  key: string;
  id: QualityPreset;
  name: string;
  badge?: string;
  spec: string;
  desc: string;
  resolution: AppConfig["capture"]["resolution"];
  fps: number;
  bitrate_kbps: number;
}

const BASE_PRESETS: WizardPreset[] = [
  {
    key: "compact",
    id: "compact",
    name: "Compact",
    spec: "720p · 60fps",
    desc: "Smallest files and fastest sharing on lower-end PCs.",
    resolution: "p720",
    fps: 60,
    bitrate_kbps: 10_000,
  },
  {
    key: "balanced",
    id: "balanced",
    name: "Full HD",
    badge: "Recommended",
    spec: "1080p · 60fps",
    desc: "Crisp 1080p clips using hardware GPU encoding (<2% FPS impact).",
    resolution: "p1080",
    fps: 60,
    bitrate_kbps: 16_000,
  },
  {
    key: "high-1440",
    id: "high",
    name: "Ultra",
    spec: "1440p · 60fps",
    desc: "High-detail capture for 1440p and ultrawide monitors.",
    resolution: "p1440",
    fps: 60,
    bitrate_kbps: 30_000,
  },
];

const ULTRA_4K_PRESET: WizardPreset = {
  key: "high-4k",
  id: "custom",
  name: "4K Ultra",
  badge: "4K Monitor",
  spec: "4K (2160p) · 60fps",
  desc: "Razor-sharp native 4K capture tuned for your 4K display.",
  resolution: "p2160",
  fps: 60,
  bitrate_kbps: 44_000,
};

const DURATIONS: { secs: number; label: string; isDefault?: boolean }[] = [
  { secs: 15, label: "15s" },
  { secs: 30, label: "30s", isDefault: true },
  { secs: 60, label: "1m" },
  { secs: 120, label: "2m" },
  { secs: 180, label: "3m" },
  { secs: 300, label: "5m" },
  { secs: 600, label: "10m" },
];

const STORAGE_CAPS: (number | null)[] = [25, 50, 100, 250, null];

export function formatLengthLabel(secs: number): string {
  if (secs >= 60 && secs % 60 === 0) {
    const mins = secs / 60;
    return `${mins} ${mins === 1 ? "minute" : "minutes"}`;
  }
  return `${secs} seconds`;
}

export function OnboardingWizard({
  initialConfig,
  onComplete,
}: OnboardingWizardProps) {
  const [step, setStep] = useState(0);
  const [config, setConfig] = useState<AppConfig>(initialConfig);
  const [estimate, setEstimate] = useState<ResourceEstimate | null>(null);
  const [storage, setStorage] = useState<StorageOverview | null>(null);
  const [displays, setDisplays] = useState<DisplayInfo[]>([]);
  const [devices, setDevices] = useState<AudioDevice[]>([]);
  const [audioLevels, setAudioLevels] = useState<Record<string, number>>({});
  const [saving, setSaving] = useState(false);
  const [saveError, setSaveError] = useState<string | null>(null);

  // Live WASAPI mic & output meters during Step 3 so users can verify their mic before finishing
  useEffect(() => {
    if (step !== 3 || devices.length === 0) return;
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
    const timer = setInterval(tick, 120);
    return () => {
      cancelled = true;
      clearInterval(timer);
    };
  }, [step, devices]);

  useEffect(() => {
    api.estimateResources(config).then(setEstimate).catch(() => {});
  }, [config]);

  useEffect(() => {
    api
      .getStorageOverview(config.storage.clips_dir)
      .then(setStorage)
      .catch(() => {});
  }, [config.storage.clips_dir]);

  useEffect(() => {
    api.getDisplays().then(setDisplays).catch(() => {});
    api
      .getAudioDevices()
      .then((devs) => {
        setDevices(devs);
        const defaultOut =
          devs.find((d) => d.kind === "output" && d.is_default) ??
          devs.find((d) => d.kind === "output");
        const defaultIn =
          devs.find((d) => d.kind === "input" && d.is_default) ??
          devs.find((d) => d.kind === "input");

        setConfig((prev) => {
          const existingOuts = prev.audio.output_device_ids ?? [];
          const existingIns = prev.audio.input_device_ids ?? [];
          const nextOuts =
            existingOuts.length > 0
              ? existingOuts
              : defaultOut
                ? [defaultOut.id]
                : [];
          const nextIns =
            existingIns.length > 0
              ? existingIns
              : defaultIn
                ? [defaultIn.id]
                : [];

          if (nextOuts === existingOuts && nextIns === existingIns) {
            return prev;
          }

          return {
            ...prev,
            audio: {
              ...prev.audio,
              output_device_ids: nextOuts,
              output_device_id: nextOuts[0] ?? prev.audio.output_device_id,
              input_device_ids: nextIns,
              mic_device_id: nextIns[0] ?? prev.audio.mic_device_id,
            },
          };
        });
      })
      .catch(() => {});
  }, []);

  const primaryDisplay =
    displays.find((d) => d.is_primary) ?? displays[0] ?? null;
  const has4kDisplay = displays.some((d) => d.height >= 2160 || d.width >= 3840);
  const presets = has4kDisplay
    ? [...BASE_PRESETS, ULTRA_4K_PRESET]
    : BASE_PRESETS;

  const steps = [
    { label: "Welcome", icon: Sparkles },
    { label: "Quality", icon: Zap },
    { label: "Storage", icon: HardDrive },
    { label: "Controls & Audio", icon: Keyboard },
    { label: "Ready", icon: Check },
  ];

  const selectPreset = (p: WizardPreset) => {
    setConfig((prev) => ({
      ...prev,
      capture: {
        ...prev.capture,
        preset: p.id,
        resolution: p.resolution,
        fps: p.fps,
        bitrate_kbps: p.bitrate_kbps,
      },
    }));
  };

  const selectDrive = (drive: DriveInfo) => {
    const cleanRoot = drive.mount_path.endsWith("\\")
      ? drive.mount_path
      : `${drive.mount_path}\\`;
    setConfig((prev) => ({
      ...prev,
      storage: {
        ...prev.storage,
        clips_dir: `${cleanRoot}Clips\\Clippy`,
      },
    }));
  };

  const browseFolder = async () => {
    const picked = await api.pickFolder(config.storage.clips_dir);
    if (picked) {
      setConfig((prev) => ({
        ...prev,
        storage: { ...prev.storage, clips_dir: picked },
      }));
    }
  };

  const finishWizard = async () => {
    setSaving(true);
    setSaveError(null);
    try {
      const next: AppConfig = { ...config, wizard_completed: true };
      const saved = await api.saveConfig(next);
      await api.startDaemon().catch(() => false);

      // Brief fast handshake so the main app opens already connected & "Ready to Clip"
      let readyStatus: DaemonStatus | undefined;
      for (let i = 0; i < 10; i++) {
        const st = await api.getDaemonStatus().catch(() => null);
        if (st?.running) {
          readyStatus = st;
          break;
        }
        await new Promise((r) => setTimeout(r, 90));
      }
      onComplete(saved, readyStatus);
    } catch (e) {
      setSaveError(`Could not save setup settings: ${String(e)}`);
    } finally {
      setSaving(false);
    }
  };

  const activeDriveLetter = config.storage.clips_dir
    .slice(0, 2)
    .toUpperCase();
  const outputs = devices.filter((d) => d.kind === "output");
  const inputs = devices.filter((d) => d.kind === "input");

  const clipsPer50Gb =
    estimate && estimate.clip_file_mb > 0
      ? Math.max(1, Math.floor((50 * 1024) / estimate.clip_file_mb))
      : null;

  return (
    <div className="flex-1 w-full bg-surface-0 flex flex-col justify-between overflow-hidden relative">
      {/* Top header + step pills */}
      <header className="relative z-10 px-8 pt-6 pb-4 flex items-center justify-between border-b border-zinc-900">
        <div className="flex items-center gap-3">
          <ClippyLogo
            size={36}
            className="shrink-0 drop-shadow-[0_4px_12px_rgba(124,92,255,0.3)]"
          />
          <div>
            <div className="font-brand-black text-xl text-white leading-none">
              CLIPPY
            </div>
            <div className="text-xs text-zinc-400 mt-0.5">
              Clipping done simply.
            </div>
          </div>
        </div>

        <div className="flex items-center gap-2">
          {steps.map((s, idx) => {
            const done = idx < step;
            const active = idx === step;
            return (
              <button
                key={s.label}
                type="button"
                onClick={() => idx <= step && setStep(idx)}
                className={`px-3 py-1.5 rounded-full text-xs font-medium flex items-center gap-1.5 transition-all ${
                  active
                    ? "bg-accent text-white font-semibold"
                    : done
                      ? "bg-surface-2 text-zinc-200 hover:bg-surface-3"
                      : "bg-surface-1 text-zinc-500 cursor-default"
                }`}
              >
                <span className="w-4 h-4 rounded-full bg-black/25 flex items-center justify-center text-[10px]">
                  {done ? <Check className="w-2.5 h-2.5" /> : idx + 1}
                </span>
                {s.label}
              </button>
            );
          })}
        </div>
      </header>

      {/* Main wizard content */}
      <main className="relative z-10 flex-1 overflow-y-auto px-8 py-6 flex items-center justify-center">
        <div className="w-full max-w-3xl">
          {step === 0 && (
            <div className="text-center space-y-6 py-4">
              <div className="inline-flex items-center gap-2 px-3.5 py-1.5 rounded-full bg-accent-soft border border-accent/30 text-accent text-xs font-semibold">
                Fast · Lightweight · Built for Gaming
              </div>
              <h1 className="font-brand-black text-5xl text-white">
                Welcome to CLIPPY
              </h1>
              <p className="text-zinc-400 text-[15px] max-w-xl mx-auto leading-relaxed">
                Capture your best gaming moments effortlessly with minimal FPS
                impact, instant trimming, and separate audio tracks for your
                game, Discord, and mic.
              </p>

              <div className="grid grid-cols-3 gap-4 pt-4 text-left">
                <div className="rounded-2xl bg-surface-1 border border-zinc-800/80 p-4">
                  <Gauge className="w-5 h-5 text-emerald-400 mb-2.5" />
                  <div className="font-semibold text-sm text-zinc-100">
                    Built for Performance
                  </div>
                  <p className="text-[13px] text-zinc-400 mt-1 leading-relaxed">
                    Optimized to run quietly in the background without slowing
                    down your games.
                  </p>
                </div>
                <div className="rounded-2xl bg-surface-1 border border-zinc-800/80 p-4">
                  <Zap className="w-5 h-5 text-accent mb-2.5" />
                  <div className="font-semibold text-sm text-zinc-100">
                    Instant Clipping
                  </div>
                  <p className="text-[13px] text-zinc-400 mt-1 leading-relaxed">
                    Hit one keybind anytime to save your latest gameplay with
                    instant feedback.
                  </p>
                </div>
                <div className="rounded-xl bg-surface-1 border border-white/[0.07] p-4">
                  <Headphones className="w-5 h-5 text-sky-400 mb-2.5" />
                  <div className="font-semibold text-sm text-zinc-100">
                    Separate Audio Tracks
                  </div>
                  <p className="text-[13px] text-zinc-400 mt-1 leading-relaxed">
                    Mute your mic or lower Discord after saving a clip right in
                    the built-in editor.
                  </p>
                </div>
              </div>

              <div className="pt-2 flex flex-col items-center gap-2">
                <button
                  type="button"
                  disabled={saving}
                  onClick={finishWizard}
                  className="clippy-btn-primary px-6 py-2.5 rounded-lg text-xs font-semibold flex items-center gap-2 disabled:opacity-50"
                >
                  <Zap className="w-3.5 h-3.5" />
                  {saving
                    ? "Starting Clippy..."
                    : "Quick Start (1080p · 60fps · F12)"}
                </button>
                <span className="text-[11px] text-zinc-400">
                  Uses Windows default audio and recommended settings — or click Continue below to customize.
                </span>
                {saveError && (
                  <p className="text-xs text-rose-400 mt-1">{saveError}</p>
                )}
              </div>
            </div>
          )}

          {step === 1 && (
            <div className="space-y-6">
              <div className="flex items-end justify-between gap-4">
                <div>
                  <h2 className="font-brand-black text-3xl text-white">
                    Quality & Clip Length
                  </h2>
                  <p className="text-sm text-zinc-400 mt-1">
                    Choose your default clip quality and how far back each clip
                    saves.
                  </p>
                </div>
                {primaryDisplay && (
                  <span className="px-3 py-1 rounded-full bg-surface-1 border border-zinc-800 text-[11px] font-medium text-zinc-300 shrink-0 tabular-nums">
                    Display: {primaryDisplay.width}×{primaryDisplay.height}
                  </span>
                )}
              </div>

              <div
                className={`grid gap-3.5 ${
                  presets.length === 4 ? "grid-cols-2 md:grid-cols-4" : "grid-cols-3"
                }`}
              >
                {presets.map((p) => {
                  const active =
                    config.capture.resolution === p.resolution &&
                    config.capture.fps === p.fps;
                  return (
                    <button
                      key={p.key}
                      type="button"
                      onClick={() => selectPreset(p)}
                      className={`text-left rounded-2xl p-4 border transition-all ${
                        active
                          ? "bg-accent-soft border-accent shadow-[0_0_0_1px_rgba(124,92,255,0.4)]"
                          : "bg-surface-1 border-zinc-800 hover:border-zinc-700"
                      }`}
                    >
                      <div className="flex items-center justify-between gap-1.5">
                        <span className="font-semibold text-base text-white">
                          {p.name}
                        </span>
                        {p.badge && (
                          <span className="text-[10px] font-semibold px-2 py-0.5 rounded-full bg-accent text-white shrink-0">
                            {p.badge}
                          </span>
                        )}
                      </div>
                      <div className="text-xs font-semibold text-accent mt-1.5">
                        {p.spec}
                      </div>
                      <p className="text-[13px] text-zinc-400 mt-2 leading-relaxed">
                        {p.desc}
                      </p>
                    </button>
                  );
                })}
              </div>

              <div className="rounded-2xl bg-surface-1 border border-zinc-800 p-4 space-y-3">
                <div className="flex items-center justify-between">
                  <div>
                    <div className="text-sm font-semibold text-zinc-100">
                      Clip Length
                    </div>
                    <div className="text-xs text-zinc-400 mt-0.5">
                      How much gameplay is saved when you press your clip key
                    </div>
                  </div>
                  <span className="text-sm font-bold text-accent">
                    {formatLengthLabel(config.capture.replay_duration_secs)}
                  </span>
                </div>

                <div className="grid grid-cols-7 gap-2">
                  {DURATIONS.map((d) => {
                    const active =
                      config.capture.replay_duration_secs === d.secs;
                    return (
                      <button
                        key={d.secs}
                        type="button"
                        onClick={() =>
                          setConfig((prev) => ({
                            ...prev,
                            capture: {
                              ...prev.capture,
                              replay_duration_secs: d.secs,
                            },
                          }))
                        }
                        className={`py-2.5 rounded-xl text-xs font-semibold border transition-all ${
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

              {estimate && (
                <div className="grid grid-cols-3 gap-4 rounded-2xl bg-surface-1 border border-zinc-800/80 px-5 py-4">
                  <div>
                    <div className="text-xs font-medium text-zinc-400">
                      Estimated Clip Size
                    </div>
                    <div className="text-xl font-bold text-white mt-1 tabular-nums">
                      ~{estimate.clip_file_mb.toFixed(0)} MB
                    </div>
                  </div>
                  <div>
                    <div className="text-xs font-medium text-zinc-400">
                      Background Memory
                    </div>
                    <div className="text-xl font-bold text-emerald-400 mt-1 tabular-nums">
                      ~{estimate.ram_buffer_mb.toFixed(0)} MB
                    </div>
                  </div>
                  <div>
                    <div className="text-xs font-medium text-zinc-400">
                      Fits in 50 GB
                    </div>
                    <div className="text-xl font-bold text-sky-400 mt-1 tabular-nums">
                      ~{clipsPer50Gb?.toLocaleString() ?? "—"} clips
                    </div>
                  </div>
                </div>
              )}
            </div>
          )}

          {step === 2 && (
            <div className="space-y-5">
              <div>
                <h2 className="font-brand-black text-3xl text-white">
                  Storage Location
                </h2>
                <p className="text-sm text-zinc-400 mt-1">
                  Pick a drive with plenty of free space or choose a custom
                  folder.
                </p>
              </div>

              <div className="space-y-2.5 max-h-[260px] overflow-y-auto pr-1">
                {storage?.drives.map((drive) => (
                  <DriveBar
                    key={drive.letter}
                    drive={drive}
                    selected={drive.letter.toUpperCase() === activeDriveLetter}
                    clippyBytesOnDrive={
                      drive.letter.toUpperCase() === activeDriveLetter
                        ? storage.clippy_used_bytes
                        : 0
                    }
                    onSelect={selectDrive}
                  />
                ))}
              </div>

              <div className="rounded-2xl bg-surface-1 border border-zinc-800 p-4 space-y-3">
                <div className="text-xs font-medium text-zinc-400">
                  Clip Folder
                </div>
                <div className="flex items-center gap-2.5">
                  <input
                    type="text"
                    value={config.storage.clips_dir}
                    onChange={(e) =>
                      setConfig((prev) => ({
                        ...prev,
                        storage: { ...prev.storage, clips_dir: e.target.value },
                      }))
                    }
                    className="flex-1 bg-surface-0 border border-zinc-800 rounded-xl px-3.5 py-2.5 text-sm text-zinc-100 focus:outline-none focus:border-accent"
                  />
                  <button
                    type="button"
                    onClick={browseFolder}
                    className="px-4 py-2.5 rounded-xl bg-surface-2 hover:bg-surface-3 border border-zinc-700 text-xs font-semibold text-zinc-100 flex items-center gap-2"
                  >
                    <FolderOpen className="w-4 h-4" />
                    Browse
                  </button>
                </div>

                <div className="pt-1 flex items-center justify-between gap-4">
                  <div>
                    <div className="text-xs font-semibold text-zinc-200">
                      Storage Limit
                    </div>
                    <div className="text-xs text-zinc-400 mt-0.5">
                      Automatically removes oldest unstarred clips when full.
                    </div>
                  </div>
                  <div className="flex items-center gap-1.5">
                    {STORAGE_CAPS.map((cap) => {
                      const active = config.storage.max_storage_gb === cap;
                      return (
                        <button
                          key={String(cap)}
                          type="button"
                          onClick={() =>
                            setConfig((prev) => ({
                              ...prev,
                              storage: { ...prev.storage, max_storage_gb: cap },
                            }))
                          }
                          className={`px-2.5 py-1.5 rounded-lg text-xs font-semibold border ${
                            active
                              ? "bg-accent text-white border-accent"
                              : "bg-surface-2 text-zinc-300 border-zinc-800 hover:border-zinc-700"
                          }`}
                        >
                          {cap === null ? "No Limit" : `${cap} GB`}
                        </button>
                      );
                    })}
                  </div>
                </div>
              </div>
            </div>
          )}

          {step === 3 && (
            <div className="space-y-5">
              <div>
                <h2 className="font-brand-black text-3xl text-white">
                  Keybind & Audio
                </h2>
                <p className="text-sm text-zinc-400 mt-1">
                  Pick your clip keybind and choose which audio tracks stay
                  separate in the editor.
                </p>
              </div>

              <KeybindRecorder
                label="Save Clip Keybind"
                description={`Saves your last ${formatLengthLabel(config.capture.replay_duration_secs)} of gameplay`}
                value={config.hotkeys.save_clip}
                onChange={(save_clip) =>
                  setConfig((prev) => ({
                    ...prev,
                    hotkeys: { ...prev.hotkeys, save_clip },
                  }))
                }
              />

              <div className="grid grid-cols-1 md:grid-cols-2 gap-3.5">
                <AudioDevicePicker
                  title="Output Devices"
                  subtitle="Windows Default works automatically — each picked device gets its own mixer track"
                  kind="output"
                  devices={outputs}
                  selectedIds={config.audio.output_device_ids ?? []}
                  deviceGains={config.audio.device_gains ?? {}}
                  levels={audioLevels}
                  onChangeSelected={(output_device_ids) =>
                    setConfig((prev) => ({
                      ...prev,
                      audio: {
                        ...prev.audio,
                        output_device_ids,
                        output_device_id: output_device_ids[0] ?? null,
                      },
                    }))
                  }
                  onChangeGain={(id, gain) =>
                    setConfig((prev) => ({
                      ...prev,
                      audio: {
                        ...prev.audio,
                        device_gains: {
                          ...(prev.audio.device_gains ?? {}),
                          [id]: gain,
                        },
                      },
                    }))
                  }
                />

                <AudioDevicePicker
                  title="Input Devices (Mic)"
                  subtitle="Speak to see the live green level bar — recorded as a separate track"
                  kind="input"
                  devices={inputs}
                  selectedIds={config.audio.input_device_ids ?? []}
                  deviceGains={config.audio.device_gains ?? {}}
                  levels={audioLevels}
                  onChangeSelected={(input_device_ids) =>
                    setConfig((prev) => ({
                      ...prev,
                      audio: {
                        ...prev.audio,
                        input_device_ids,
                        mic_device_id: input_device_ids[0] ?? null,
                      },
                    }))
                  }
                  onChangeGain={(id, gain) =>
                    setConfig((prev) => ({
                      ...prev,
                      audio: {
                        ...prev.audio,
                        device_gains: {
                          ...(prev.audio.device_gains ?? {}),
                          [id]: gain,
                        },
                      },
                    }))
                  }
                />
              </div>

              <div className="rounded-xl bg-surface-1 border border-zinc-800 px-4 py-3.5 flex items-center justify-between gap-4">
                <div>
                  <div className="flex items-center gap-2">
                    <span className="text-xs font-semibold text-white">
                      Allow FiveM Game Events (Optional)
                    </span>
                    <span className="px-1.5 py-0.2 rounded bg-amber-500/15 text-[9px] font-bold uppercase tracking-wide text-amber-300">
                      Beta
                    </span>
                  </div>
                  <div className="text-[11px] text-zinc-400 mt-0.5">
                    Currently FiveM only — lets servers running Clippy&apos;s resource auto-clip or bookmark kills &amp; deaths. Customize per-lobby preferences in-game with <span className="font-mono text-zinc-200">/clippy</span>.
                  </div>
                </div>
                <ToggleSwitch
                  checked={config.game_events?.enabled ?? false}
                  onChange={(enabled) =>
                    setConfig((prev) => ({
                      ...prev,
                      game_events: {
                        ...prev.game_events,
                        enabled,
                      },
                    }))
                  }
                  ariaLabel="Allow FiveM Game Events"
                />
              </div>
            </div>
          )}

          {step === 4 && (
            <div className="text-center space-y-6 py-2">
              <div className="w-16 h-16 rounded-2xl bg-emerald-500/15 border border-emerald-500/40 text-emerald-400 flex items-center justify-center mx-auto">
                <Check className="w-8 h-8" />
              </div>
              <div>
                <h2 className="font-brand-black text-4xl text-white">
                  You&apos;re Ready to Clip
                </h2>
                <p className="text-sm text-zinc-400 mt-1.5">
                  Press{" "}
                  <strong className="text-white">
                    {formatKeybindLabel(config.hotkeys.save_clip)}
                  </strong>{" "}
                  anytime in-game to save your clip. You can close this window
                  and Clippy will keep running lightly in your tray.
                </p>
              </div>

              <div className="grid grid-cols-2 gap-3 text-left max-w-xl mx-auto">
                <div className="rounded-xl bg-surface-1 border border-zinc-800 p-3.5">
                  <div className="text-xs text-zinc-400">Quality & Length</div>
                  <div className="text-sm font-semibold text-white mt-0.5">
                    {config.capture.resolution === "native"
                      ? "Native"
                      : config.capture.resolution === "p2160"
                        ? "4K (2160p)"
                        : `${config.capture.resolution.replace("p", "")}p`}{" "}
                    · {config.capture.fps}fps ·{" "}
                    {formatLengthLabel(config.capture.replay_duration_secs)}
                  </div>
                </div>
                <div className="rounded-xl bg-surface-1 border border-zinc-800 p-3.5">
                  <div className="text-xs text-zinc-400">Save Clip Keybind</div>
                  <div className="text-sm font-semibold text-accent mt-0.5">
                    {formatKeybindLabel(config.hotkeys.save_clip)}
                  </div>
                </div>
                <div className="rounded-xl bg-surface-1 border border-zinc-800 p-3.5 col-span-2">
                  <div className="text-xs text-zinc-400">Storage Folder</div>
                  <div className="text-sm font-medium text-zinc-200 mt-0.5 truncate">
                    {config.storage.clips_dir}
                  </div>
                  {storage && (
                    <div className="text-xs text-emerald-400 mt-1">
                      {(() => {
                        const d = storage.drives.find(
                          (x) => x.letter.toUpperCase() === activeDriveLetter
                        );
                        return d
                          ? `${formatBytes(d.free_bytes)} free on ${d.letter}`
                          : "Ready to store clips";
                      })()}
                    </div>
                  )}
                </div>

                <div
                  onClick={() =>
                    setConfig((prev) => ({
                      ...prev,
                      discord_rich_presence: !(prev.discord_rich_presence ?? true),
                    }))
                  }
                  className="rounded-xl bg-surface-1 border border-zinc-800 hover:border-zinc-700 p-3.5 col-span-2 flex items-center justify-between gap-4 cursor-pointer transition-colors"
                >
                  <div className="min-w-0">
                    <div className="text-xs font-semibold text-zinc-100">
                      Discord Rich Presence
                    </div>
                    <div className="text-[11px] text-zinc-400 mt-0.5">
                      Show &ldquo;Clipping [Game]&rdquo; with game art and a Clippy badge on your Discord profile while gaming.
                    </div>
                  </div>
                  <ToggleSwitch
                    checked={config.discord_rich_presence ?? true}
                    onChange={(v) =>
                      setConfig((prev) => ({
                        ...prev,
                        discord_rich_presence: v,
                      }))
                    }
                    ariaLabel="Discord Rich Presence"
                  />
                </div>
              </div>
            </div>
          )}
        </div>
      </main>

      {/* Bottom navigation bar */}
      <footer className="relative z-10 px-8 py-4 border-t border-zinc-900 bg-surface-1/60 flex items-center justify-between">
        <button
          type="button"
          disabled={step === 0}
          onClick={() => setStep((s) => Math.max(0, s - 1))}
          className="px-4 py-2.5 rounded-xl text-xs font-semibold text-zinc-300 hover:text-white hover:bg-surface-2 disabled:opacity-30 disabled:pointer-events-none flex items-center gap-2 transition-colors"
        >
          <ArrowLeft className="w-4 h-4" />
          Back
        </button>

        {step < steps.length - 1 ? (
          <button
            type="button"
            onClick={() => setStep((s) => s + 1)}
            className="px-6 py-2.5 rounded-xl bg-accent hover:bg-accent-hover text-white text-xs font-semibold flex items-center gap-2 shadow-lg shadow-accent/25 transition-all"
          >
            Continue
            <ArrowRight className="w-4 h-4" />
          </button>
        ) : (
          <button
            type="button"
            disabled={saving}
            onClick={finishWizard}
            className="px-7 py-2.5 rounded-xl bg-accent hover:bg-accent-hover text-white text-sm font-bold flex items-center gap-2 shadow-lg shadow-accent/30 transition-all disabled:opacity-50"
          >
            {saving ? "Launching..." : "Start Clippy"}
            <ArrowRight className="w-4 h-4" />
          </button>
        )}
      </footer>
    </div>
  );
}
