import {
  ArrowDownCircle,
  Camera,
  Film,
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
}

export function Sidebar({
  activeTab,
  onSelectTab,
  updateState,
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
  ];

  const pluginsActive = activeTab === "plugins";
  const settingsActive = activeTab === "settings";

  return (
    <aside className="w-56 shrink-0 bg-surface-1 border-r border-zinc-900 flex flex-col justify-between p-3.5 select-none">
      {/* Top: Library Navigation */}
      <div className="space-y-2 pt-1">
        <div className="px-3 text-[10px] font-semibold uppercase tracking-wider text-zinc-500">
          Library
        </div>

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

        <div className="pt-3 space-y-1">
          <div className="px-3 text-[10px] font-semibold uppercase tracking-wider text-zinc-500">
            Integrations
          </div>
          <button
            type="button"
            onClick={() => onSelectTab("plugins")}
            className={`w-full flex items-center justify-between px-3 py-2.5 rounded-xl text-sm font-medium transition-all ${
              pluginsActive
                ? "bg-accent-soft text-white font-semibold border border-accent/30"
                : "text-zinc-400 hover:text-zinc-100 hover:bg-surface-2 border border-transparent"
            }`}
          >
            <span className="flex items-center gap-2.5">
              <Puzzle
                className={`w-4 h-4 ${pluginsActive ? "text-accent" : "text-zinc-500"}`}
              />
              Plugins
            </span>
          </button>
        </div>
      </div>

      {/* Bottom: Update status + Settings pinned cleanly */}
      <div className="space-y-2 pt-3 border-t border-zinc-900">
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
            className="w-full rounded-xl bg-emerald-500/15 hover:bg-emerald-500/22 border border-emerald-500/40 px-3 py-2.5 text-left transition-colors"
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

        <button
          type="button"
          onClick={() => onSelectTab("settings")}
          className={`w-full flex items-center gap-2.5 px-3 py-2.5 rounded-xl text-sm font-medium transition-all ${
            settingsActive
              ? "bg-accent-soft text-white font-semibold border border-accent/30"
              : "text-zinc-400 hover:text-zinc-100 hover:bg-surface-2 border border-transparent"
          }`}
        >
          <Settings
            className={`w-4 h-4 ${settingsActive ? "text-accent" : "text-zinc-500"}`}
          />
          Settings
        </button>
      </div>
    </aside>
  );
}
