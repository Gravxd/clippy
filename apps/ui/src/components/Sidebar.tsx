import {
  ArrowDownCircle,
  Camera,
  Film,
  Gamepad2,
  HardDrive,
  HelpCircle,
  Loader2,
  Puzzle,
  Radio,
  Scissors,
  Settings,
  Star,
} from "lucide-react";
import type { UpdateState } from "../types";
import { formatBytes } from "../api";

export type NavTab =
  | "clips"
  | "recordings"
  | "screenshots"
  | "favorites"
  | "clippycut"
  | "plugins"
  | "settings";

export interface SidebarGameEntry {
  name: string;
  count: number;
  iconUrl?: string;
}

interface SidebarProps {
  activeTab: NavTab;
  selectedGame: string;
  onSelectTab: (tab: NavTab) => void;
  onSelectGame: (game: string) => void;
  onOpenStorageSettings: () => void;
  updateState: UpdateState;
  onInstallUpdate: () => void;
  clipCount: number;
  recordingCount: number;
  screenshotCount: number;
  favoriteCount: number;
  games: SidebarGameEntry[];
  storageUsedBytes: number;
  storageMaxGb: number | null;
  collapsed?: boolean;
  onOpenHelp: () => void;
}

export function Sidebar({
  activeTab,
  selectedGame,
  onSelectTab,
  onSelectGame,
  onOpenStorageSettings,
  updateState,
  onInstallUpdate,
  clipCount,
  recordingCount,
  screenshotCount,
  favoriteCount,
  games,
  storageUsedBytes,
  storageMaxGb,
  collapsed = false,
  onOpenHelp,
}: SidebarProps) {
  const navItems: {
    id: NavTab;
    label: string;
    icon: typeof Film;
    count?: number;
  }[] = [
    { id: "clips", label: "All Clips", icon: Film, count: clipCount },
    {
      id: "recordings",
      label: "Recordings",
      icon: Radio,
      count: recordingCount,
    },
    {
      id: "screenshots",
      label: "Screenshots",
      icon: Camera,
      count: screenshotCount,
    },
    { id: "favorites", label: "Favorites", icon: Star, count: favoriteCount },
  ];

  const pluginsActive = activeTab === "plugins";
  const settingsActive = activeTab === "settings";
  const storagePct =
    storageMaxGb && storageMaxGb > 0
      ? Math.min(100, (storageUsedBytes / (storageMaxGb * 1024 * 1024 * 1024)) * 100)
      : null;

  return (
    <aside
      className={`${
        collapsed ? "w-16 px-2" : "w-56 px-2.5"
      } shrink-0 bg-[#141519] border-r border-white/[0.06] flex flex-col justify-between py-3.5 select-none transition-[width] duration-200 overflow-hidden`}
    >
      {/* Top + Middle: Library, Your Games, and Integrations */}
      <div className="flex-1 min-h-0 flex flex-col gap-4 pt-1 overflow-y-auto pr-0.5">
        <div className="space-y-1">
          {!collapsed && (
            <div className="px-2.5 pb-0.5 text-[10px] font-semibold uppercase tracking-wider text-zinc-500">
              Library
            </div>
          )}

          <nav className="space-y-0.5">
            {navItems.map((item) => {
              const Icon = item.icon;
              const active =
                activeTab === item.id &&
                !(item.id === "clips" && selectedGame !== "All");
              return (
                <button
                  key={item.id}
                  type="button"
                  title={collapsed ? item.label : undefined}
                  onClick={() => onSelectTab(item.id)}
                  className={`w-full flex items-center ${
                    collapsed ? "justify-center px-0" : "justify-between px-2.5"
                  } py-2 rounded-md text-xs font-medium transition-colors ${
                    active
                      ? "bg-white/[0.09] text-white font-semibold"
                      : "text-zinc-400 hover:text-zinc-100 hover:bg-white/[0.04]"
                  }`}
                >
                  <span className="flex items-center gap-2.5">
                    <Icon
                      className={`w-4 h-4 ${
                        active
                          ? item.id === "recordings"
                            ? "text-rose-400"
                            : "text-white"
                          : "text-zinc-500"
                      }`}
                    />
                    {!collapsed && item.label}
                  </span>
                  {!collapsed && item.count !== undefined && (
                    <span
                      className={`text-[11px] font-mono tabular-nums ${
                        active ? "text-zinc-300" : "text-zinc-500"
                      }`}
                    >
                      {item.count}
                    </span>
                  )}
                </button>
              );
            })}
          </nav>
        </div>

        {/* Video Editor */}
        <div className="space-y-1">
          {!collapsed && (
            <div className="px-2.5 pb-0.5 text-[10px] font-semibold uppercase tracking-wider text-zinc-500">
              Create
            </div>
          )}
          <button
            type="button"
            title={collapsed ? "Video Editor" : "Multi-track video & montage editor"}
            onClick={() => onSelectTab("clippycut")}
            className={`w-full flex items-center ${
              collapsed ? "justify-center px-0" : "justify-between px-2.5"
            } py-2 rounded-md text-xs font-medium transition-colors ${
              activeTab === "clippycut"
                ? "bg-white/[0.09] text-white font-semibold"
                : "text-zinc-400 hover:text-zinc-100 hover:bg-white/[0.04]"
            }`}
          >
            <span className="flex items-center gap-2.5">
              <Scissors
                className={`w-4 h-4 ${
                  activeTab === "clippycut" ? "text-white" : "text-zinc-500"
                }`}
              />
              {!collapsed && "Video Editor"}
            </span>
          </button>
        </div>

        {/* Clipped Games quick-jump list */}
        {games.length > 0 && (
          <div className="space-y-1">
            {!collapsed && (
              <div className="px-2.5 pb-0.5 text-[10px] font-semibold uppercase tracking-wider text-zinc-500">
                Games
              </div>
            )}
            <div className="space-y-0.5">
              {games.slice(0, 10).map((g) => {
                const active =
                  activeTab === "clips" && selectedGame === g.name;
                return (
                  <button
                    key={g.name}
                    type="button"
                    title={collapsed ? `${g.name} (${g.count})` : g.name}
                    onClick={() => onSelectGame(active ? "All" : g.name)}
                    className={`w-full flex items-center ${
                      collapsed
                        ? "justify-center px-0"
                        : "justify-between px-2.5 gap-2"
                    } py-1.5 rounded-md text-xs font-medium transition-colors ${
                      active
                        ? "bg-white/[0.09] text-white font-semibold"
                        : "text-zinc-400 hover:text-zinc-100 hover:bg-white/[0.04]"
                    }`}
                  >
                    <span className="flex items-center gap-2.5 min-w-0">
                      {g.iconUrl ? (
                        <img
                          src={g.iconUrl}
                          alt=""
                          className="w-4 h-4 rounded-[3px] object-contain shrink-0"
                        />
                      ) : (
                        <Gamepad2
                          className={`w-4 h-4 shrink-0 ${
                            active ? "text-white" : "text-zinc-500"
                          }`}
                        />
                      )}
                      {!collapsed && (
                        <span className="truncate">{g.name}</span>
                      )}
                    </span>
                    {!collapsed && (
                      <span
                        className={`text-[11px] font-mono tabular-nums shrink-0 ${
                          active ? "text-zinc-300" : "text-zinc-500"
                        }`}
                      >
                        {g.count}
                      </span>
                    )}
                  </button>
                );
              })}
            </div>
          </div>
        )}

        <div className="space-y-1">
          {!collapsed && (
            <div className="px-2.5 pb-0.5 text-[10px] font-semibold uppercase tracking-wider text-zinc-500">
              Integrations
            </div>
          )}
          <button
            type="button"
            title={collapsed ? "Plugins" : undefined}
            onClick={() => onSelectTab("plugins")}
            className={`w-full flex items-center ${
              collapsed ? "justify-center px-0" : "justify-between px-2.5"
            } py-2 rounded-md text-xs font-medium transition-colors ${
              pluginsActive
                ? "bg-white/[0.09] text-white font-semibold"
                : "text-zinc-400 hover:text-zinc-100 hover:bg-white/[0.04]"
            }`}
          >
            <span className="flex items-center gap-2.5">
              <Puzzle
                className={`w-4 h-4 ${pluginsActive ? "text-white" : "text-zinc-500"}`}
              />
              {!collapsed && "Plugins"}
            </span>
          </button>
        </div>
      </div>

      {/* Bottom: Storage summary + Update status + Settings pinned cleanly */}
      <div className="space-y-2 pt-3 border-t border-white/[0.06] shrink-0">
        {!collapsed && (
          <button
            type="button"
            onClick={onOpenStorageSettings}
            title="Manage clip storage & cleanup"
            className="w-full rounded-md bg-white/[0.03] hover:bg-white/[0.06] px-2.5 py-2 text-left space-y-1.5 transition-colors"
          >
            <div className="flex items-center justify-between text-[11px]">
              <span className="flex items-center gap-1.5 text-zinc-400 font-medium">
                <HardDrive className="w-3 h-3 text-zinc-500" />
                Storage
              </span>
              <span className="font-mono text-zinc-300 tabular-nums">
                {formatBytes(storageUsedBytes)}
                {storageMaxGb ? ` / ${storageMaxGb} GB` : ""}
              </span>
            </div>
            {storagePct !== null && (
              <div className="h-1 rounded-full bg-surface-0 overflow-hidden">
                <div
                  className={`h-full rounded-full transition-all ${
                    storagePct > 85
                      ? "bg-rose-500"
                      : storagePct > 65
                        ? "bg-amber-400"
                        : "bg-accent"
                  }`}
                  style={{ width: `${Math.max(2, storagePct)}%` }}
                />
              </div>
            )}
          </button>
        )}

        {!collapsed && updateState.state === "downloading" && (
          <div className="rounded-md bg-surface-2 px-3 py-2 space-y-1.5">
            <div className="flex items-center justify-between text-[11px] font-semibold text-zinc-100">
              <span className="flex items-center gap-1.5">
                <Loader2 className="w-3 h-3 text-accent animate-spin" />
                Updating to v{updateState.version}
              </span>
              <span className="tabular-nums text-zinc-300">
                {updateState.percent}%
              </span>
            </div>
            <div className="h-1 rounded-full bg-surface-0 overflow-hidden">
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
            title={
              collapsed
                ? `Restart & Update to v${updateState.version}`
                : undefined
            }
            onClick={onInstallUpdate}
            className={`w-full rounded-md bg-emerald-500/15 hover:bg-emerald-500/22 border border-emerald-500/35 ${
              collapsed ? "py-2 flex justify-center" : "px-2.5 py-2 text-left"
            } transition-colors`}
          >
            <div className="flex items-center gap-2 text-xs font-semibold text-emerald-300">
              <ArrowDownCircle className="w-4 h-4 shrink-0" />
              {!collapsed && <span>Update to v{updateState.version}</span>}
            </div>
            {!collapsed && (
              <div className="text-[11px] text-emerald-400/75 mt-0.5 pl-6">
                Restart to install cleanly
              </div>
            )}
          </button>
        )}

        <div
          className={`flex ${
            collapsed ? "flex-col items-center gap-1.5" : "items-center gap-1.5"
          }`}
        >
          <button
            type="button"
            title={collapsed ? "Settings" : undefined}
            onClick={() => onSelectTab("settings")}
            className={`${
              collapsed ? "w-full justify-center px-0" : "flex-1 gap-2.5 px-2.5"
            } flex items-center py-2 rounded-md text-xs font-medium transition-colors ${
              settingsActive
                ? "bg-white/[0.09] text-white font-semibold"
                : "text-zinc-400 hover:text-zinc-100 hover:bg-white/[0.04]"
            }`}
          >
            <Settings
              className={`w-4 h-4 ${settingsActive ? "text-white" : "text-zinc-500"}`}
            />
            {!collapsed && "Settings"}
          </button>

          <button
            type="button"
            title="Help, Feature Requests & Bug Reports"
            aria-label="Help and Feedback"
            onClick={onOpenHelp}
            className={`${
              collapsed ? "w-full justify-center py-2" : "p-2"
            } flex items-center rounded-md text-zinc-400 hover:text-white hover:bg-white/[0.06] transition-colors shrink-0`}
          >
            <HelpCircle className="w-4 h-4" />
          </button>
        </div>
      </div>
    </aside>
  );
}
