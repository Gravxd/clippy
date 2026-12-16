import {
  ArrowDownCircle,
  Camera,
  Film,
  Gamepad2,
  Loader2,
  Pause,
  Play,
  Power,
  Scissors,
  Settings,
  Star,
} from "lucide-react";
import type { DaemonStatus, UpdateState } from "../types";
import { ClippyLogo } from "./ClippyLogo";

export type NavTab = "clips" | "screenshots" | "favorites" | "settings";

interface SidebarProps {
  activeTab: NavTab;
  onSelectTab: (tab: NavTab) => void;
  daemon: DaemonStatus;
  updateState: UpdateState;
  saveHotkey: string;
  onSaveClipNow: () => void;
  onTogglePause: () => void;
  onStartDaemon: () => void;
  onInstallUpdate: () => void;
  clipCount: number;
  screenshotCount: number;
  favoriteCount: number;
}

export function Sidebar({
  activeTab,
  onSelectTab,
  daemon,
  updateState,
  saveHotkey,
  onSaveClipNow,
  onTogglePause,
  onStartDaemon,
  onInstallUpdate,
  clipCount,
  screenshotCount,
  favoriteCount,
}: SidebarProps) {
  const navItems: {
    id: NavTab;
    label: string;
    icon: typeof Film;
    count?: number;
  }[] = [
    { id: "clips", label: "All Clips", icon: Film, count: clipCount },
    {
      id: "screenshots",
      label: "Screenshots",
      icon: Camera,
      count: screenshotCount,
    },
    { id: "favorites", label: "Favorites", icon: Star, count: favoriteCount },
    { id: "settings", label: "Settings", icon: Settings },
  ];

  const activeGame = daemon.active_game ?? "Desktop";

  return (
    <aside className="w-60 shrink-0 bg-surface-1 border-r border-zinc-900 flex flex-col justify-between p-4 select-none">
      <div className="space-y-6">
        {/* Satoshi Black Branding */}
        <div className="flex items-center gap-3 px-2 pt-1">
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

        {/* Navigation */}
        <nav className="space-y-1">
          {navItems.map((item) => {
            const Icon = item.icon;
            const active = activeTab === item.id;
            return (
              <button
                key={item.id}
                type="button"
                onClick={() => onSelectTab(item.id)}
                className={`w-full flex items-center justify-between px-3 py-2.5 rounded-xl text-sm font-medium transition-all ${
                  active
                    ? "bg-accent-soft text-white font-semibold border border-accent/30"
                    : "text-zinc-400 hover:text-zinc-100 hover:bg-surface-2 border border-transparent"
                }`}
              >
                <span className="flex items-center gap-2.5">
                  <Icon
                    className={`w-4 h-4 ${active ? "text-accent" : "text-zinc-500"}`}
                  />
                  {item.label}
                </span>
                {item.count !== undefined && (
                  <span className="text-xs font-semibold px-2 py-0.5 rounded-full bg-surface-0 text-zinc-400 tabular-nums">
                    {item.count}
                  </span>
                )}
              </button>
            );
          })}
        </nav>
      </div>

      {/* Bottom stack: graceful update pill + Clean Recorder Card */}
      <div className="space-y-2.5">
        {updateState.state === "downloading" && (
          <div className="rounded-xl bg-accent-soft border border-accent/35 px-3 py-2.5 space-y-1.5">
            <div className="flex items-center justify-between text-[11px] font-semibold text-zinc-100">
              <span className="flex items-center gap-1.5">
                <Loader2 className="w-3 h-3 text-accent animate-spin" />
                Updating to v{updateState.version}
              </span>
              <span className="tabular-nums text-accent">
                {updateState.percent}%
              </span>
            </div>
            <div className="h-1.5 rounded-full bg-surface-0 overflow-hidden">
              <div
                className="h-full bg-accent transition-all duration-200"
                style={{ width: `${updateState.percent}%` }}
              />
            </div>
          </div>
        )}

        {updateState.state === "ready" && (
          <button
            type="button"
            onClick={onInstallUpdate}
            className="w-full rounded-xl bg-emerald-500/15 hover:bg-emerald-500/22 border border-emerald-500/40 px-3 py-2.5 text-left transition-colors group"
          >
            <div className="flex items-center gap-2 text-xs font-semibold text-emerald-300">
              <ArrowDownCircle className="w-4 h-4 shrink-0" />
              <span>Restart &amp; Update v{updateState.version}</span>
            </div>
            <div className="text-[11px] text-emerald-400/75 mt-0.5 pl-6">
              Ready — installs cleanly in seconds
            </div>
          </button>
        )}

      <div className="rounded-2xl bg-surface-2/90 border border-zinc-800/90 p-3.5 space-y-3">
        <div className="flex items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            <span
              className={`w-2.5 h-2.5 rounded-full shrink-0 ${
                !daemon.running
                  ? "bg-zinc-600"
                  : daemon.paused
                    ? "bg-amber-400"
                    : "bg-emerald-400 shadow-[0_0_8px_rgba(52,211,153,0.8)]"
              }`}
            />
            <span className="text-xs font-semibold text-zinc-100">
              {!daemon.running
                ? "Not Running"
                : daemon.paused
                  ? "Paused"
                  : "Ready to Clip"}
            </span>
          </div>

          {daemon.running && (
            <button
              type="button"
              onClick={onTogglePause}
              title={daemon.paused ? "Resume clipping" : "Pause clipping"}
              className="p-1.5 rounded-lg bg-surface-0 hover:bg-surface-3 border border-zinc-800 text-zinc-300 hover:text-white transition-colors"
            >
              {daemon.paused ? (
                <Play className="w-3 h-3 text-emerald-400 fill-emerald-400" />
              ) : (
                <Pause className="w-3 h-3 text-zinc-300" />
              )}
            </button>
          )}
        </div>

        {daemon.running ? (
          <>
            <div className="flex items-center gap-2 px-2.5 py-2 rounded-xl bg-surface-0/80 border border-zinc-800/80">
              <Gamepad2 className="w-3.5 h-3.5 text-accent shrink-0" />
              <span className="text-xs font-medium text-zinc-200 truncate">
                {activeGame}
              </span>
            </div>

            <button
              type="button"
              onClick={onSaveClipNow}
              className="w-full py-2.5 rounded-xl bg-accent hover:bg-accent-hover text-white text-xs font-semibold flex items-center justify-center gap-1.5 transition-colors shadow-md shadow-accent/20"
            >
              <Scissors className="w-3.5 h-3.5" />
              Save Clip ({saveHotkey})
            </button>
          </>
        ) : (
          <button
            type="button"
            onClick={onStartDaemon}
            className="w-full py-2.5 rounded-xl bg-accent hover:bg-accent-hover text-white text-xs font-semibold flex items-center justify-center gap-1.5"
          >
            <Power className="w-3.5 h-3.5" />
            Start Clippy
          </button>
        )}
      </div>
      </div>
    </aside>
  );
}
