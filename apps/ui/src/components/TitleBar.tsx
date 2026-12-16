import { useEffect, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Copy, Minus, Pause, Play, Power, Scissors, Square, X } from "lucide-react";
import { ClippyLogo } from "./ClippyLogo";
import type { AppConfig, DaemonStatus } from "../types";
import { formatDuration } from "../api";

interface TitleBarProps {
  daemon?: DaemonStatus;
  config?: AppConfig | null;
  gameIcons?: Record<string, string>;
  onSaveClipNow?: () => void;
  onTogglePause?: () => void;
  onStartDaemon?: () => void;
}

function shortLen(secs: number): string {
  if (secs >= 60 && secs % 60 === 0) return `${secs / 60}m`;
  return `${secs}s`;
}

export function TitleBar({
  daemon,
  config,
  gameIcons = {},
  onSaveClipNow,
  onTogglePause,
  onStartDaemon,
}: TitleBarProps) {
  const [maximized, setMaximized] = useState(false);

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

  const appWin = getCurrentWindow();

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

        {/* Single unified live status & quick capture capsule */}
        {config?.wizard_completed && (
          <div className="hidden md:flex items-center gap-2.5 text-xs pl-3 border-l border-white/[0.08]">
            {daemon?.running ? (
              <>
                <div className="flex items-center gap-2.5">
                {daemon.long_recording ? (
                  <span
                    data-tauri-drag-region
                    className="flex items-center gap-2 px-2 py-0.5 rounded-md bg-rose-500/15 text-rose-300 font-semibold pointer-events-none tabular-nums"
                  >
                    <span className="w-2 h-2 rounded-full bg-rose-500 animate-pulse" />
                    Recording · {formatDuration(daemon.long_recording_secs)}
                  </span>
                ) : (
                  <span
                    data-tauri-drag-region
                    title={daemon.last_error ?? undefined}
                    className="flex items-center gap-2 text-zinc-300 pointer-events-none"
                  >
                    <span
                      className={`w-2 h-2 rounded-full ${
                        !daemon.capturing
                          ? daemon.last_error
                            ? "bg-rose-500"
                            : "bg-zinc-500"
                          : daemon.paused
                            ? "bg-amber-400"
                            : "bg-[#23a55a]"
                      }`}
                    />
                    <span className="text-zinc-500">
                      {!daemon.capturing
                        ? daemon.last_error
                          ? "Recorder Error:"
                          : "Idle:"
                        : daemon.paused
                          ? "Paused:"
                          : "Clipping"}
                    </span>
                    {daemon.active_game && gameIcons[daemon.active_game] && (
                      <img
                        src={gameIcons[daemon.active_game]}
                        alt=""
                        className="w-4 h-4 rounded-[3px] object-contain shrink-0"
                      />
                    )}
                    <span className="font-semibold text-zinc-100 truncate max-w-[180px]">
                      {!daemon.capturing && !daemon.last_error
                        ? "Waiting for a game"
                        : (daemon.active_game ?? "Desktop")}
                    </span>
                  </span>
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
                        {config.hotkeys.save_clip}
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
                      {config.hotkeys.long_recording}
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
