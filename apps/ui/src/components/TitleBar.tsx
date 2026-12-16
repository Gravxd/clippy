import { useEffect, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Copy, Minus, Square, X } from "lucide-react";
import { ClippyLogo } from "./ClippyLogo";
import type { AppConfig, DaemonStatus } from "../types";
import { formatDuration } from "../api";

interface TitleBarProps {
  daemon?: DaemonStatus;
  config?: AppConfig | null;
}

function shortLen(secs: number): string {
  if (secs >= 60 && secs % 60 === 0) return `${secs / 60}m`;
  return `${secs}s`;
}

export function TitleBar({ daemon, config }: TitleBarProps) {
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
      className="h-10 shrink-0 bg-[#0b0b0e] border-b border-zinc-900/90 flex items-center justify-between pl-3.5 select-none"
    >
      <div
        data-tauri-drag-region
        className="flex items-center gap-4 min-w-0 pointer-events-none"
      >
        <div className="flex items-center gap-2 shrink-0">
          <ClippyLogo size={20} />
          <span className="font-brand-black text-xs tracking-wide text-zinc-200">
            CLIPPY
          </span>
        </div>

        {/* Live status & active keybind strip (Medal-style top HUD) */}
        {daemon?.running && config?.wizard_completed && (
          <div className="hidden md:flex items-center gap-3 text-xs pl-2 border-l border-zinc-800/90">
            {daemon.long_recording ? (
              <span className="flex items-center gap-2 px-2.5 py-1 rounded-lg bg-rose-500/15 border border-rose-500/35 text-rose-300 font-semibold">
                <span className="w-2 h-2 rounded-full bg-rose-500 animate-pulse" />
                Recording · {formatDuration(daemon.long_recording_secs)}
              </span>
            ) : (
              <span className="flex items-center gap-2 text-zinc-300">
                <span
                  className={`w-2 h-2 rounded-full ${
                    daemon.paused
                      ? "bg-amber-400"
                      : "bg-emerald-400 shadow-[0_0_6px_rgba(52,211,153,0.8)]"
                  }`}
                />
                <span className="text-zinc-500">
                  {daemon.paused ? "Paused:" : "Now Clipping:"}
                </span>
                <span className="font-semibold text-zinc-100 truncate max-w-[180px]">
                  {daemon.active_game ?? "Desktop"}
                </span>
              </span>
            )}

            {config.hotkeys.save_clip && (
              <span className="flex items-center gap-1.5 text-zinc-400">
                <kbd className="px-1.5 py-0.5 rounded bg-surface-2 border border-zinc-800 text-[10px] font-semibold text-zinc-200">
                  {config.hotkeys.save_clip}
                </kbd>
                <span>Clip {shortLen(config.capture.replay_duration_secs)}</span>
              </span>
            )}

            {config.hotkeys.long_recording && (
              <span className="flex items-center gap-1.5 text-zinc-400">
                <kbd className="px-1.5 py-0.5 rounded bg-surface-2 border border-zinc-800 text-[10px] font-semibold text-zinc-200">
                  {config.hotkeys.long_recording_mode === "hold" ? "Hold " : ""}
                  {config.hotkeys.long_recording}
                </kbd>
                <span>Long Recording</span>
              </span>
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
