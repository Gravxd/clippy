import { useEffect, useRef, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  AlertTriangle,
  AppWindow,
  Check,
  ChevronDown,
  Copy,
  Minus,
  Monitor,
  Pause,
  Play,
  Power,
  Scissors,
  Sparkles,
  Square,
  X,
} from "lucide-react";
import { ClippyLogo } from "./ClippyLogo";
import { formatKeybindLabel } from "./KeybindRecorder";
import type {
  AppConfig,
  CaptureTargetOverride,
  CaptureWindowInfo,
  DaemonStatus,
  DisplayInfo,
} from "../types";
import { api, formatDuration } from "../api";

interface TitleBarProps {
  daemon?: DaemonStatus;
  config?: AppConfig | null;
  gameIcons?: Record<string, string>;
  onSaveClipNow?: () => void;
  onTogglePause?: () => void;
  onStartDaemon?: () => void;
  onSelectCaptureOverride?: (target: CaptureTargetOverride) => void;
  onOpenSettings?: () => void;
}

function shortLen(secs: number): string {
  if (secs >= 60 && secs % 60 === 0) return `${secs / 60}m`;
  return `${secs}s`;
}

function cleanProcessLabel(exe: string): string {
  return exe.replace(/\.exe$/i, "");
}

export function TitleBar({
  daemon,
  config,
  gameIcons = {},
  onSaveClipNow,
  onTogglePause,
  onStartDaemon,
  onSelectCaptureOverride,
  onOpenSettings,
}: TitleBarProps) {
  const [maximized, setMaximized] = useState(false);
  const [switcherOpen, setSwitcherOpen] = useState(false);
  const [windows, setWindows] = useState<CaptureWindowInfo[]>([]);
  const [displays, setDisplays] = useState<DisplayInfo[]>([]);
  const [loadingTargets, setLoadingTargets] = useState(false);
  const switcherRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    const win = getCurrentWindow();
    let unlisten: (() => void) | undefined;

    win
      .isMaximized()
      .then(setMaximized)
      .catch(() => {});

    win
      .onResized(async () => {
        const m = await win.isMaximized().catch(() => false);
        setMaximized(m);
      })
      .then((fn) => {
        unlisten = fn;
      })
      .catch(() => {});

    return () => {
      unlisten?.();
    };
  }, []);

  useEffect(() => {
    if (!switcherOpen) return;
    let cancelled = false;
    setLoadingTargets(true);
    Promise.all([
      api.getDisplays().catch(() => [] as DisplayInfo[]),
      api.listCaptureWindows().catch(() => [] as CaptureWindowInfo[]),
    ]).then(([disp, wins]) => {
      if (cancelled) return;
      setDisplays(disp);
      setWindows(wins);
      setLoadingTargets(false);
    });

    const onDown = (e: MouseEvent) => {
      if (
        switcherRef.current &&
        !switcherRef.current.contains(e.target as Node)
      ) {
        setSwitcherOpen(false);
      }
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setSwitcherOpen(false);
    };
    window.addEventListener("mousedown", onDown);
    window.addEventListener("keydown", onKey);
    return () => {
      cancelled = true;
      window.removeEventListener("mousedown", onDown);
      window.removeEventListener("keydown", onKey);
    };
  }, [switcherOpen]);

  const appWin = getCurrentWindow();
  const override: CaptureTargetOverride = daemon?.capture_override ?? {
    mode: "auto",
  };
  const isPinned = override.mode !== "auto";

  const chooseTarget = (target: CaptureTargetOverride) => {
    setSwitcherOpen(false);
    onSelectCaptureOverride?.(target);
  };

  const displayLabel = !daemon?.capturing && !daemon?.last_error
    ? "Waiting for a game"
    : override.mode === "window"
      ? daemon?.active_game ?? override.title
      : override.mode === "full_screen"
        ? override.label ?? "Whole Screen"
        : daemon?.active_game ?? "Whole Screen";

  const captureIssue = daemon?.last_error ?? daemon?.capture_warning ?? null;
  const telemetryHint = daemon?.capturing
    ? `${daemon.encoder_name}${daemon.encoder_avg_ms ? ` · ${daemon.encoder_avg_ms.toFixed(1)} ms encode` : ""}${
        (daemon.dropped_frames ?? 0) > 0
          ? ` · ${daemon.dropped_frames} dropped`
          : " · 0 dropped"
      }`
    : null;

  return (
    <div
      data-tauri-drag-region
      onDoubleClick={() => appWin.toggleMaximize().catch(() => {})}
      className="h-11 shrink-0 bg-[#111216] border-b border-white/[0.06] flex items-center justify-between pl-3.5 select-none"
    >
      <div
        data-tauri-drag-region
        className="flex items-center gap-3.5 min-w-0"
      >
        <div
          data-tauri-drag-region
          className="flex items-center gap-2 shrink-0 pointer-events-none"
        >
          <ClippyLogo size={22} />
          <span className="font-brand-black text-sm tracking-wide text-white">
            CLIPPY
          </span>
        </div>

        {/* Live status & quick capture controls */}
        {config?.wizard_completed && (
          <div className="hidden md:flex items-center gap-2.5 text-xs pl-3 border-l border-white/[0.08]">
            {daemon?.running ? (
              <>
                <div className="flex items-center gap-2">
                  {daemon.long_recording ? (
                    <span
                      data-tauri-drag-region
                      className="flex items-center gap-2 px-2 py-0.5 rounded-md bg-rose-500/15 text-rose-300 font-semibold pointer-events-none tabular-nums"
                    >
                      <span className="w-2 h-2 rounded-full bg-rose-500 animate-pulse" />
                      Recording · {formatDuration(daemon.long_recording_secs)}
                    </span>
                  ) : (
                    <div ref={switcherRef} className="relative">
                      <button
                        type="button"
                        onClick={(e) => {
                          e.stopPropagation();
                          if (onSelectCaptureOverride) {
                            setSwitcherOpen((v) => !v);
                          }
                        }}
                        onDoubleClick={(e) => e.stopPropagation()}
                        title={
                          captureIssue ??
                          (telemetryHint
                            ? `${telemetryHint} — Click to switch capture target`
                            : "Click to choose what Clippy records (Auto, Whole Screen, or any open window)")
                        }
                        className={`flex items-center gap-2 px-2 py-1 rounded-md border transition-colors ${
                          switcherOpen
                            ? "bg-white/[0.08] border-white/[0.14] text-white"
                            : isPinned
                              ? "bg-white/[0.05] hover:bg-white/[0.09] border-accent/40 text-zinc-200"
                              : "bg-transparent hover:bg-white/[0.06] border-transparent hover:border-white/[0.08] text-zinc-300"
                        }`}
                      >
                        <span
                          className={`w-2 h-2 rounded-full shrink-0 ${
                            !daemon.capturing
                              ? daemon.last_error
                                ? "bg-rose-500"
                                : "bg-zinc-500"
                              : daemon.capture_warning
                                ? "bg-amber-400"
                                : daemon.paused
                                  ? "bg-amber-400"
                                  : "bg-[#23a55a]"
                          }`}
                        />
                        <span className="text-zinc-400">
                          {!daemon.capturing
                            ? daemon.last_error
                              ? "Capture Issue"
                              : "Ready ·"
                            : daemon.paused
                              ? "Paused ·"
                              : "Clipping"}
                        </span>
                        {daemon.active_game &&
                          gameIcons[daemon.active_game] && (
                            <img
                              src={gameIcons[daemon.active_game]}
                              alt=""
                              className="w-4 h-4 rounded-[3px] object-contain shrink-0"
                            />
                          )}
                        <span className="font-semibold text-zinc-100 truncate max-w-[170px]">
                          {displayLabel}
                        </span>
                        {isPinned && (
                          <span className="px-1.5 py-0.2 rounded bg-accent/20 text-[10px] font-semibold text-accent">
                            Pinned
                          </span>
                        )}
                        {onSelectCaptureOverride && (
                          <ChevronDown
                            className={`w-3 h-3 text-zinc-500 transition-transform ${
                              switcherOpen ? "rotate-180 text-zinc-200" : ""
                            }`}
                          />
                        )}
                      </button>

                      {switcherOpen && (
                        <div
                          onClick={(e) => e.stopPropagation()}
                          onDoubleClick={(e) => e.stopPropagation()}
                          className="absolute left-0 top-full mt-1.5 w-72 rounded-lg bg-[#191b20] border border-white/[0.1] shadow-2xl py-1.5 z-50 text-left"
                        >
                          <div className="px-3 pt-1 pb-1.5 text-[10px] font-semibold uppercase tracking-wider text-zinc-500">
                            Capture Target
                          </div>

                          <button
                            type="button"
                            onClick={() => chooseTarget({ mode: "auto" })}
                            className={`w-full px-3 py-2 flex items-center justify-between gap-2 text-left transition-colors ${
                              override.mode === "auto"
                                ? "bg-white/[0.08] text-white"
                                : "text-zinc-300 hover:bg-white/[0.04]"
                            }`}
                          >
                            <div className="flex items-center gap-2.5 min-w-0">
                              <Sparkles className="w-3.5 h-3.5 text-zinc-400 shrink-0" />
                              <div className="min-w-0">
                                <div className="text-xs font-semibold truncate">
                                  Auto
                                </div>
                                <div className="text-[10px] text-zinc-500 truncate">
                                  {config.capture.capture_mode === "active_game"
                                    ? "Game window when playing"
                                    : "Full screen · follows active game"}
                                </div>
                              </div>
                            </div>
                            {override.mode === "auto" && (
                              <Check className="w-3.5 h-3.5 text-accent shrink-0" />
                            )}
                          </button>

                          <div className="my-1.5 border-t border-white/[0.06]" />
                          <div className="px-3 pt-0.5 pb-1 text-[10px] font-semibold uppercase tracking-wider text-zinc-500">
                            Whole Screen
                          </div>

                          {displays.length > 1 ? (
                            displays.map((d) => {
                              const active =
                                override.mode === "full_screen" &&
                                (override.display_id ?? null) === d.id;
                              const label = d.is_primary
                                ? `${d.name} (Primary)`
                                : d.name;
                              return (
                                <button
                                  key={d.id}
                                  type="button"
                                  onClick={() =>
                                    chooseTarget({
                                      mode: "full_screen",
                                      display_id: d.id,
                                      label: d.name,
                                    })
                                  }
                                  className={`w-full px-3 py-1.5 flex items-center justify-between gap-2 text-left transition-colors ${
                                    active
                                      ? "bg-white/[0.08] text-white"
                                      : "text-zinc-300 hover:bg-white/[0.04]"
                                  }`}
                                >
                                  <div className="flex items-center gap-2.5 min-w-0">
                                    <Monitor className="w-3.5 h-3.5 text-zinc-400 shrink-0" />
                                    <div className="min-w-0">
                                      <div className="text-xs font-medium truncate">
                                        {label}
                                      </div>
                                      <div className="text-[10px] text-zinc-500 tabular-nums">
                                        {d.width} × {d.height}
                                      </div>
                                    </div>
                                  </div>
                                  {active && (
                                    <Check className="w-3.5 h-3.5 text-accent shrink-0" />
                                  )}
                                </button>
                              );
                            })
                          ) : (
                            <button
                              type="button"
                              onClick={() =>
                                chooseTarget({
                                  mode: "full_screen",
                                  display_id: displays[0]?.id ?? null,
                                  label: "Whole Screen",
                                })
                              }
                              className={`w-full px-3 py-1.5 flex items-center justify-between gap-2 text-left transition-colors ${
                                override.mode === "full_screen"
                                  ? "bg-white/[0.08] text-white"
                                  : "text-zinc-300 hover:bg-white/[0.04]"
                              }`}
                            >
                              <div className="flex items-center gap-2.5 min-w-0">
                                <Monitor className="w-3.5 h-3.5 text-zinc-400 shrink-0" />
                                <div className="min-w-0">
                                  <div className="text-xs font-medium truncate">
                                    Whole Screen
                                  </div>
                                  <div className="text-[10px] text-zinc-500">
                                    {displays[0]
                                      ? `${displays[0].width} × ${displays[0].height}`
                                      : "Primary display"}
                                  </div>
                                </div>
                              </div>
                              {override.mode === "full_screen" && (
                                <Check className="w-3.5 h-3.5 text-accent shrink-0" />
                              )}
                            </button>
                          )}

                          <div className="my-1.5 border-t border-white/[0.06]" />
                          <div className="px-3 pt-0.5 pb-1 text-[10px] font-semibold uppercase tracking-wider text-zinc-500">
                            Open Windows
                          </div>

                          <div className="max-h-56 overflow-y-auto">
                            {loadingTargets && windows.length === 0 ? (
                              <div className="px-3 py-2 text-[11px] text-zinc-500">
                                Scanning windows...
                              </div>
                            ) : windows.length === 0 ? (
                              <div className="px-3 py-2 text-[11px] text-zinc-500">
                                No other open windows found
                              </div>
                            ) : (
                              windows.map((w) => {
                                const active =
                                  override.mode === "window" &&
                                  override.hwnd === w.hwnd;
                                return (
                                  <button
                                    key={w.hwnd}
                                    type="button"
                                    onClick={() =>
                                      chooseTarget({
                                        mode: "window",
                                        hwnd: w.hwnd,
                                        title: w.title,
                                        process_name: w.process_name,
                                      })
                                    }
                                    className={`w-full px-3 py-1.5 flex items-center justify-between gap-2 text-left transition-colors ${
                                      active
                                        ? "bg-white/[0.08] text-white"
                                        : "text-zinc-300 hover:bg-white/[0.04]"
                                    }`}
                                  >
                                    <div className="flex items-center gap-2.5 min-w-0">
                                      <AppWindow className="w-3.5 h-3.5 text-zinc-400 shrink-0" />
                                      <div className="min-w-0">
                                        <div className="text-xs font-medium truncate">
                                          {w.title}
                                        </div>
                                        <div className="text-[10px] text-zinc-500 truncate">
                                          {cleanProcessLabel(w.process_name)}
                                        </div>
                                      </div>
                                    </div>
                                    {active && (
                                      <Check className="w-3.5 h-3.5 text-accent shrink-0" />
                                    )}
                                  </button>
                                );
                              })
                            )}
                          </div>
                        </div>
                      )}
                    </div>
                  )}

                  {captureIssue && (
                    <button
                      type="button"
                      onClick={(e) => {
                        e.stopPropagation();
                        if (daemon.capture_warning && onSelectCaptureOverride) {
                          onSelectCaptureOverride({
                            mode: "full_screen",
                            display_id: null,
                            label: "Whole Screen",
                          });
                        } else {
                          onOpenSettings?.();
                        }
                      }}
                      title={captureIssue}
                      className="flex items-center gap-1 px-2 py-1 rounded-md bg-amber-500/15 hover:bg-amber-500/25 border border-amber-500/35 text-[11px] font-semibold text-amber-300 transition-colors shrink-0"
                    >
                      <AlertTriangle className="w-3 h-3 shrink-0" />
                      <span>
                        {daemon.capture_warning ? "Switch to Full Screen" : "Fix"}
                      </span>
                    </button>
                  )}

                  {onTogglePause && (
                    <button
                      type="button"
                      onClick={(e) => {
                        e.stopPropagation();
                        onTogglePause();
                      }}
                      title={daemon.paused ? "Resume clipping" : "Pause clipping"}
                      className={`p-1 rounded-md border active:scale-90 transition-all duration-150 ${
                        daemon.paused
                          ? "bg-amber-500/15 hover:bg-amber-500/25 border-amber-500/40 text-amber-300"
                          : "bg-white/[0.04] hover:bg-white/[0.09] border-white/[0.08] text-zinc-300 hover:text-white"
                      }`}
                    >
                      {daemon.paused ? (
                        <Play className="w-3 h-3 text-emerald-400 fill-emerald-400 transition-transform duration-150" />
                      ) : (
                        <Pause className="w-3 h-3 transition-transform duration-150" />
                      )}
                    </button>
                  )}

                  {onSaveClipNow && (
                    <button
                      type="button"
                      onClick={(e) => {
                        e.stopPropagation();
                        onSaveClipNow();
                      }}
                      title="Save clip now"
                      className="flex items-center gap-1.5 px-2.5 py-1 rounded-md bg-surface-2 hover:bg-surface-3 border border-white/[0.08] text-zinc-100 hover:text-white font-semibold transition-colors"
                    >
                      <Scissors className="w-3 h-3 text-accent" />
                      <span>Clip {shortLen(config.capture.replay_duration_secs)}</span>
                      {config.hotkeys.save_clip && (
                        <kbd className="px-1.5 py-0.2 rounded bg-surface-0 text-[10px] font-semibold text-zinc-400 font-mono">
                          {formatKeybindLabel(config.hotkeys.save_clip)}
                        </kbd>
                      )}
                    </button>
                  )}
                </div>

                {config.hotkeys.long_recording && (
                  <span
                    data-tauri-drag-region
                    className="hidden xl:flex items-center gap-1.5 text-zinc-400 pointer-events-none pl-1"
                  >
                    <kbd className="px-1.5 py-0.5 rounded bg-surface-2 border border-white/[0.08] text-[10px] font-semibold text-zinc-200 font-mono">
                      {config.hotkeys.long_recording_mode === "hold"
                        ? "Hold "
                        : ""}
                      {formatKeybindLabel(config.hotkeys.long_recording)}
                    </kbd>
                    <span>Long Recording</span>
                  </span>
                )}
              </>
            ) : (
              onStartDaemon && (
                <button
                  type="button"
                  onClick={(e) => {
                    e.stopPropagation();
                    onStartDaemon();
                  }}
                  className="clippy-btn-primary flex items-center gap-1.5 px-2.5 py-1 rounded-lg text-white font-semibold"
                >
                  <Power className="w-3 h-3" />
                  Start Clippy
                </button>
              )
            )}
          </div>
        )}
      </div>

      <div className="flex items-center h-full shrink-0">
        <button
          type="button"
          onClick={() => appWin.minimize().catch(() => {})}
          aria-label="Minimize"
          className="h-full w-11 flex items-center justify-center text-zinc-400 hover:text-zinc-100 hover:bg-white/[0.06] transition-colors"
        >
          <Minus className="w-3.5 h-3.5" />
        </button>
        <button
          type="button"
          onClick={() => appWin.toggleMaximize().catch(() => {})}
          aria-label={maximized ? "Restore" : "Maximize"}
          className="h-full w-11 flex items-center justify-center text-zinc-400 hover:text-zinc-100 hover:bg-white/[0.06] transition-colors"
        >
          {maximized ? (
            <Copy className="w-3 h-3 rotate-180" />
          ) : (
            <Square className="w-3 h-3" />
          )}
        </button>
        <button
          type="button"
          onClick={() => appWin.close().catch(() => {})}
          aria-label="Close"
          className="h-full w-11 flex items-center justify-center text-zinc-400 hover:text-white hover:bg-rose-600 transition-colors"
        >
          <X className="w-3.5 h-3.5" />
        </button>
      </div>
    </div>
  );
}
