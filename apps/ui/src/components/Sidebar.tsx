import {
  ArrowDownCircle,
  Camera,
  Film,
  HelpCircle,
  Loader2,
  Puzzle,
  Settings,
  Star,
} from "lucide-react";
import type { UpdateState } from "../types";

export type NavTab =
  | "clips"
  | "screenshots"
  | "favorites"
  | "plugins"
  | "settings";

interface SidebarProps {
  activeTab: NavTab;
  onSelectTab: (tab: NavTab) => void;
  updateState: UpdateState;
  onInstallUpdate: () => void;
  clipCount: number;
  screenshotCount: number;
  favoriteCount: number;
  collapsed?: boolean;
  onOpenHelp: () => void;
}

export function Sidebar({
  activeTab,
  onSelectTab,
  updateState,
  onInstallUpdate,
  clipCount,
  screenshotCount,
  favoriteCount,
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
      id: "screenshots",
      label: "Screenshots",
      icon: Camera,
      count: screenshotCount,
    },
    { id: "favorites", label: "Favorites", icon: Star, count: favoriteCount },
  ];

  const pluginsActive = activeTab === "plugins";
  const settingsActive = activeTab === "settings";

  return (
    <aside
      className={`${
        collapsed ? "w-16 px-2" : "w-56 px-3.5"
      } shrink-0 bg-surface-1 border-r border-zinc-900 flex flex-col justify-between py-3.5 select-none transition-[width] duration-200`}
    >
      {/* Top: Library Navigation */}
      <div className="space-y-2 pt-1">
        {!collapsed && (
          <div className="px-3 text-[10px] font-semibold uppercase tracking-wider text-zinc-500">
            Library
          </div>
        )}

        <nav className="space-y-1">
          {navItems.map((item) => {
            const Icon = item.icon;
            const active = activeTab === item.id;
            return (
              <button
                key={item.id}
                type="button"
                title={collapsed ? item.label : undefined}
                onClick={() => onSelectTab(item.id)}
                className={`w-full flex items-center ${
                  collapsed ? "justify-center px-0" : "justify-between px-3"
                } py-2.5 rounded-xl text-sm font-medium transition-all ${
                  active
                    ? "bg-accent-soft text-white font-semibold border border-accent/30"
                    : "text-zinc-400 hover:text-zinc-100 hover:bg-surface-2 border border-transparent"
                }`}
              >
                <span className="flex items-center gap-2.5">
                  <Icon
                    className={`w-4 h-4 ${active ? "text-accent" : "text-zinc-500"}`}
                  />
                  {!collapsed && item.label}
                </span>
                {!collapsed && item.count !== undefined && (
                  <span className="text-xs font-semibold px-2 py-0.5 rounded-full bg-surface-0 text-zinc-400 tabular-nums">
                    {item.count}
                  </span>
                )}
              </button>
            );
          })}
        </nav>

        <div className="pt-3 space-y-1">
          {!collapsed && (
            <div className="px-3 text-[10px] font-semibold uppercase tracking-wider text-zinc-500">
              Integrations
            </div>
          )}
          <button
            type="button"
            title={collapsed ? "Plugins" : undefined}
            onClick={() => onSelectTab("plugins")}
            className={`w-full flex items-center ${
              collapsed ? "justify-center px-0" : "justify-between px-3"
            } py-2.5 rounded-xl text-sm font-medium transition-all ${
              pluginsActive
                ? "bg-accent-soft text-white font-semibold border border-accent/30"
                : "text-zinc-400 hover:text-zinc-100 hover:bg-surface-2 border border-transparent"
            }`}
          >
            <span className="flex items-center gap-2.5">
              <Puzzle
                className={`w-4 h-4 ${pluginsActive ? "text-accent" : "text-zinc-500"}`}
              />
              {!collapsed && "Plugins"}
            </span>
          </button>
        </div>
      </div>

      {/* Bottom: Update status + Settings pinned cleanly */}
      <div className="space-y-2 pt-3 border-t border-zinc-900">
        {!collapsed && updateState.state === "downloading" && (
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
            title={
              collapsed
                ? `Restart & Update to v${updateState.version}`
                : undefined
            }
            onClick={onInstallUpdate}
            className={`w-full rounded-xl bg-emerald-500/15 hover:bg-emerald-500/22 border border-emerald-500/40 ${
              collapsed ? "py-2.5 flex justify-center" : "px-3 py-2.5 text-left"
            } transition-colors`}
          >
            <div className="flex items-center gap-2 text-xs font-semibold text-emerald-300">
              <ArrowDownCircle className="w-4 h-4 shrink-0" />
              {!collapsed && <span>Restart &amp; Update v{updateState.version}</span>}
            </div>
            {!collapsed && (
              <div className="text-[11px] text-emerald-400/75 mt-0.5 pl-6">
                Ready to install cleanly in seconds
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
              collapsed ? "w-full justify-center px-0" : "flex-1 gap-2.5 px-3"
            } flex items-center py-2.5 rounded-xl text-sm font-medium transition-all ${
              settingsActive
                ? "bg-accent-soft text-white font-semibold border border-accent/30"
                : "text-zinc-400 hover:text-zinc-100 hover:bg-surface-2 border border-transparent"
            }`}
          >
            <Settings
              className={`w-4 h-4 ${settingsActive ? "text-accent" : "text-zinc-500"}`}
            />
            {!collapsed && "Settings"}
          </button>

          <button
            type="button"
            title="Help, Feature Requests & Bug Reports"
            aria-label="Help and Feedback"
            onClick={onOpenHelp}
            className={`${
              collapsed ? "w-full justify-center py-2.5" : "p-2.5"
            } flex items-center rounded-xl text-zinc-400 hover:text-white hover:bg-surface-2 border border-transparent hover:border-zinc-800 transition-all shrink-0`}
          >
            <HelpCircle className="w-4 h-4" />
          </button>
        </div>
      </div>
    </aside>
  );
}
