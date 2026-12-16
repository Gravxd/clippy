import { useMemo, useRef, useState } from "react";
import {
  Bell,
  BellOff,
  Check,
  Copy,
  Film,
  FolderOpen,
  Gamepad2,
  Layers,
  Loader2,
  Pencil,
  Play,
  Search,
  Star,
  Trash2,
  Volume2,
  X,
} from "lucide-react";
import type { ClipRecord } from "../types";
import { api, formatBytes, formatDuration } from "../api";
import { ContextMenu, type ContextMenuEntry } from "./ContextMenu";

interface ClipLibraryProps {
  clips: ClipRecord[];
  gameIcons?: Record<string, string>;
  onlyFavorites: boolean;
  saveHotkey: string;
  showNotifications: boolean;
  onToggleNotifications: () => void;
  onOpenClip: (clip: ClipRecord) => void;
  onRenameClip: (clip: ClipRecord, nextTitle: string) => void;
  onToggleFavorite: (clip: ClipRecord) => void;
  onDeleteClip: (clip: ClipRecord) => void;
  onCopyClip: (clip: ClipRecord) => void;
  onStitchClips: (clipIds: string[]) => Promise<void>;
}

export function ClipLibrary({
  clips,
  gameIcons = {},
  onlyFavorites,
  saveHotkey,
  showNotifications,
  onToggleNotifications,
  onOpenClip,
  onRenameClip,
  onToggleFavorite,
  onDeleteClip,
  onCopyClip,
  onStitchClips,
}: ClipLibraryProps) {
  const [query, setQuery] = useState("");
  const [selectedGame, setSelectedGame] = useState<string>("All");
  const [stitchMode, setStitchMode] = useState(false);
  const [stitchIds, setStitchIds] = useState<string[]>([]);
  const [stitching, setStitching] = useState(false);
  const [menu, setMenu] = useState<{
    x: number;
    y: number;
    clip: ClipRecord;
  } | null>(null);
  const [renamingId, setRenamingId] = useState<string | null>(null);
  const [renameDraft, setRenameDraft] = useState("");
  const renameInputRef = useRef<HTMLInputElement | null>(null);

  const baseClips = useMemo(
    () => (onlyFavorites ? clips.filter((c) => c.favorite) : clips),
    [clips, onlyFavorites]
  );

  const gameCounts = useMemo(() => {
    const counts = new Map<string, number>();
    for (const c of baseClips) {
      const name = c.game_name || "Desktop";
      counts.set(name, (counts.get(name) ?? 0) + 1);
    }
    return Array.from(counts.entries()).sort((a, b) => b[1] - a[1]);
  }, [baseClips]);

  const filtered = useMemo(() => {
    return baseClips.filter((c) => {
      const game = c.game_name || "Desktop";
      if (selectedGame !== "All" && game !== selectedGame) return false;
      if (query.trim()) {
        const q = query.toLowerCase();
        return (
          c.title.toLowerCase().includes(q) || game.toLowerCase().includes(q)
        );
      }
      return true;
    });
  }, [baseClips, selectedGame, query]);

  const startRename = (clip: ClipRecord) => {
    setRenamingId(clip.id);
    setRenameDraft(clip.title);
    setTimeout(() => {
      renameInputRef.current?.focus();
      renameInputRef.current?.select();
    }, 10);
  };

  const commitRename = (clip: ClipRecord) => {
    const clean = renameDraft.trim();
    setRenamingId(null);
    if (clean && clean !== clip.title) {
      onRenameClip(clip, clean);
    }
  };

  const buildMenuItems = (clip: ClipRecord): ContextMenuEntry[] => [
    {
      kind: "command",
      label: "Open Clip",
      icon: Play,
      tone: "edit",
      bold: true,
      run: () => onOpenClip(clip),
    },
    { kind: "separator" },
    {
      kind: "command",
      label: "Rename",
      icon: Pencil,
      tone: "edit",
      shortcut: "F2",
      run: () => startRename(clip),
    },
    {
      kind: "command",
      label: clip.favorite ? "Remove from Favorites" : "Add to Favorites",
      icon: Star,
      tone: "star",
      run: () => onToggleFavorite(clip),
    },
    { kind: "separator" },
    {
      kind: "command",
      label: "Copy File",
      icon: Copy,
      tone: "export",
      shortcut: "Ctrl+C",
      run: () => onCopyClip(clip),
    },
    {
      kind: "command",
      label: "Show in File Explorer",
      icon: FolderOpen,
      tone: "default",
      run: () => api.revealInExplorer(clip.file_path),
    },
    { kind: "separator" },
    {
      kind: "command",
      label: "Delete Clip",
      icon: Trash2,
      danger: true,
      shortcut: "Del",
      run: () => onDeleteClip(clip),
    },
  ];

  return (
    <div className="h-full flex flex-col overflow-hidden">
      {/* Top bar */}
      <header className="px-7 py-5 border-b border-zinc-900 flex items-center justify-between gap-4 shrink-0">
        <div>
          <h1 className="font-brand-black text-2xl text-white">
            {onlyFavorites ? "Favorite Clips" : "Your Clips"}
          </h1>
          <p className="text-xs text-zinc-400 mt-0.5">
            Click a clip to edit, or right-click for quick actions.
          </p>
        </div>

        <div className="flex items-center gap-2.5">
          <div className="relative w-64">
            <Search className="w-4 h-4 text-zinc-500 absolute left-3.5 top-1/2 -translate-y-1/2" />
            <input
              type="text"
              placeholder="Search clips or games..."
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              className="w-full bg-surface-1 border border-zinc-800 rounded-xl pl-10 pr-3.5 py-2 text-xs text-zinc-100 placeholder:text-zinc-500 focus:outline-none focus:border-accent transition-colors"
            />
          </div>

          {clips.length >= 2 && (
            <button
              type="button"
              onClick={() => {
                setStitchMode((m) => !m);
                setStitchIds([]);
              }}
              className={`px-3 py-2 rounded-xl border text-xs font-semibold flex items-center gap-1.5 transition-all ${
                stitchMode
                  ? "bg-accent text-white border-accent"
                  : "bg-surface-1 border-zinc-800 text-zinc-300 hover:text-white hover:border-zinc-700"
              }`}
            >
              {stitchMode ? (
                <>
                  <X className="w-3.5 h-3.5" /> Cancel Stitch
                </>
              ) : (
                <>
                  <Layers className="w-3.5 h-3.5 text-accent" /> Stitch Clips
                </>
              )}
            </button>
          )}

          <button
            type="button"
            onClick={onToggleNotifications}
            title={
              showNotifications
                ? "In-game clip popup is On — click to turn off"
                : "In-game clip popup is Off — click to turn on"
            }
            className={`px-3.5 py-2 rounded-xl border text-xs font-semibold flex items-center gap-2 transition-all ${
              showNotifications
                ? "bg-emerald-500/12 border-emerald-500/35 text-emerald-300 hover:bg-emerald-500/18"
                : "bg-surface-1 border-zinc-800 text-zinc-500 hover:text-zinc-300 hover:border-zinc-700"
            }`}
          >
            {showNotifications ? (
              <>
                <span className="w-2 h-2 rounded-full bg-emerald-400 shadow-[0_0_8px_rgba(52,211,153,0.9)]" />
                <Bell className="w-3.5 h-3.5 text-emerald-400" />
                <span>In-Game Toast: On</span>
              </>
            ) : (
              <>
                <BellOff className="w-3.5 h-3.5 text-zinc-500" />
                <span>In-Game Toast: Off</span>
              </>
            )}
          </button>
        </div>
      </header>

      {/* Auto-generated Game / App Filter Bar */}
      {gameCounts.length > 0 && (
        <div className="px-7 py-3 border-b border-zinc-900/70 flex items-center gap-2 overflow-x-auto shrink-0">
          <button
            type="button"
            onClick={() => setSelectedGame("All")}
            className={`px-3 py-1.5 rounded-full text-xs font-medium whitespace-nowrap flex items-center gap-1.5 transition-all ${
              selectedGame === "All"
                ? "bg-accent text-white font-semibold shadow-sm shadow-accent/30"
                : "bg-surface-1 text-zinc-400 hover:text-zinc-100 border border-zinc-800"
            }`}
          >
            All Games
            <span className="text-[11px] opacity-80">{baseClips.length}</span>
          </button>

          {gameCounts.map(([game, count]) => {
            const active = selectedGame === game;
            return (
              <button
                key={game}
                type="button"
                onClick={() => setSelectedGame(game)}
                className={`px-3 py-1.5 rounded-full text-xs font-medium whitespace-nowrap flex items-center gap-1.5 transition-all ${
                  active
                    ? "bg-accent text-white font-semibold shadow-sm shadow-accent/30"
                    : "bg-surface-1 text-zinc-300 hover:text-white border border-zinc-800 hover:border-zinc-700"
                }`}
              >
                {gameIcons[game] ? (
                  <img
                    src={gameIcons[game]}
                    alt=""
                    className="w-3.5 h-3.5 rounded-[3px] object-contain shrink-0"
                  />
                ) : (
                  <Gamepad2 className="w-3 h-3 opacity-75" />
                )}
                {game}
                <span className="text-[11px] opacity-75">{count}</span>
              </button>
            );
          })}
        </div>
      )}

      {/* Stitch Selection Banner */}
      {stitchMode && (
        <div className="px-7 py-3 bg-accent-soft border-b border-accent/30 flex items-center justify-between gap-4 shrink-0">
          <div className="text-xs text-zinc-200">
            <strong>Stitch Montage Mode:</strong> Click 2 or more clips in the
            order you want to combine them ({stitchIds.length} selected).
          </div>
          <button
            type="button"
            disabled={stitchIds.length < 2 || stitching}
            onClick={async () => {
              setStitching(true);
              try {
                await onStitchClips(stitchIds);
                setStitchMode(false);
                setStitchIds([]);
              } finally {
                setStitching(false);
              }
            }}
            className="px-4 py-1.5 rounded-xl bg-accent hover:bg-accent-hover disabled:opacity-40 text-white text-xs font-semibold flex items-center gap-1.5"
          >
            {stitching ? (
              <Loader2 className="w-3.5 h-3.5 animate-spin" />
            ) : (
              <Check className="w-3.5 h-3.5" />
            )}
            {stitching ? "Creating Montage..." : `Stitch ${stitchIds.length} Clips`}
          </button>
        </div>
      )}

      {/* Grid */}
      <div className="flex-1 overflow-y-auto p-7">
        {filtered.length === 0 ? (
          <div className="h-full flex flex-col items-center justify-center text-center max-w-md mx-auto">
            <div className="w-16 h-16 rounded-2xl bg-surface-1 border border-zinc-800 flex items-center justify-center mb-4">
              <Film className="w-7 h-7 text-zinc-600" />
            </div>
            <h2 className="font-brand-black text-xl text-white">
              {onlyFavorites ? "No favorite clips yet" : "No clips yet"}
            </h2>
            <p className="text-sm text-zinc-400 mt-1.5 leading-relaxed">
              {onlyFavorites
                ? "Star your best moments to keep them safe from automatic cleanup."
                : `Jump into a game and press ${saveHotkey} anytime to save a clip—Clippy detects your game automatically.`}
            </p>
          </div>
        ) : (
          <div className="grid grid-cols-1 md:grid-cols-2 xl:grid-cols-3 2xl:grid-cols-4 gap-5">
            {filtered.map((clip) => {
              const isolatedCount = clip.tracks.filter(
                (t) => t.kind !== "mix"
              ).length;
              const isRenaming = renamingId === clip.id;
              const stitchOrder = stitchIds.indexOf(clip.id);
              const isSelectedForStitch = stitchOrder >= 0;

              return (
                <div
                  key={clip.id}
                  onClick={() => {
                    if (isRenaming) return;
                    if (stitchMode) {
                      setStitchIds((prev) =>
                        prev.includes(clip.id)
                          ? prev.filter((id) => id !== clip.id)
                          : [...prev, clip.id]
                      );
                    } else {
                      onOpenClip(clip);
                    }
                  }}
                  onContextMenu={(e) => {
                    e.preventDefault();
                    setMenu({ x: e.clientX, y: e.clientY, clip });
                  }}
                  className={`group rounded-2xl bg-surface-1 border overflow-hidden cursor-pointer transition-all hover:-translate-y-0.5 hover:shadow-xl hover:shadow-black/40 ${
                    isSelectedForStitch
                      ? "border-accent ring-2 ring-accent/40"
                      : "border-zinc-800/90 hover:border-accent/60"
                  }`}
                >
                  {/* Thumbnail */}
                  <div className="relative aspect-video bg-surface-0 overflow-hidden">
                    {clip.thumbnail_path ? (
                      <img
                        src={api.mediaUrl(clip.thumbnail_path)}
                        alt={clip.title}
                        className="w-full h-full object-cover group-hover:scale-[1.03] transition-transform duration-300"
                      />
                    ) : (
                      <div className="w-full h-full flex items-center justify-center text-zinc-700">
                        <Film className="w-8 h-8" />
                      </div>
                    )}

                    <div className="absolute inset-0 bg-gradient-to-t from-black/75 via-transparent to-black/20 opacity-80 group-hover:opacity-100 transition-opacity" />

                    <div className="absolute inset-0 flex items-center justify-center opacity-0 group-hover:opacity-100 transition-opacity">
                      <div className="w-12 h-12 rounded-full bg-accent/95 text-white flex items-center justify-center shadow-lg shadow-accent/40">
                        <Play className="w-5 h-5 fill-white ml-0.5" />
                      </div>
                    </div>

                    <div className="absolute top-2.5 left-2.5 flex items-center gap-1.5">
                      {stitchMode && isSelectedForStitch && (
                        <span className="w-6 h-6 rounded-full bg-accent text-white text-xs font-bold flex items-center justify-center shadow-lg">
                          {stitchOrder + 1}
                        </span>
                      )}
                      <span className="px-2 py-0.5 rounded-md bg-black/70 backdrop-blur text-xs font-semibold text-zinc-100 flex items-center gap-1.5">
                        {gameIcons[clip.game_name] && (
                          <img
                            src={gameIcons[clip.game_name]}
                            alt=""
                            className="w-3.5 h-3.5 rounded-[3px] object-contain shrink-0"
                          />
                        )}
                        {clip.game_name}
                      </span>
                      {isolatedCount > 1 && (
                        <span className="px-1.5 py-0.5 rounded-md bg-accent/85 text-[11px] font-semibold text-white flex items-center gap-1">
                          <Volume2 className="w-2.5 h-2.5" />
                          {isolatedCount} tracks
                        </span>
                      )}
                    </div>

                    <button
                      type="button"
                      onClick={(e) => {
                        e.stopPropagation();
                        onToggleFavorite(clip);
                      }}
                      className={`absolute top-2.5 right-2.5 p-1.5 rounded-lg backdrop-blur transition-colors ${
                        clip.favorite
                          ? "bg-amber-400/20 text-amber-400"
                          : "bg-black/50 text-zinc-300 opacity-0 group-hover:opacity-100 hover:text-amber-400"
                      }`}
                    >
                      <Star
                        className={`w-3.5 h-3.5 ${clip.favorite ? "fill-amber-400" : ""}`}
                      />
                    </button>

                    <div className="absolute bottom-2.5 left-2.5 right-2.5 flex items-center justify-between text-xs text-zinc-200 tabular-nums">
                      <span className="px-2 py-0.5 rounded bg-black/70 font-medium">
                        {clip.height}p{clip.fps} ·{" "}
                        {formatBytes(clip.file_size_bytes)}
                      </span>
                      <span className="px-2 py-0.5 rounded bg-black/75 font-semibold">
                        {formatDuration(clip.duration_secs)}
                      </span>
                    </div>
                  </div>

                  {/* Card footer */}
                  <div className="px-3.5 py-3 flex items-center justify-between gap-2">
                    <div className="min-w-0 flex-1">
                      {isRenaming ? (
                        <input
                          ref={renameInputRef}
                          type="text"
                          value={renameDraft}
                          onClick={(e) => e.stopPropagation()}
                          onChange={(e) => setRenameDraft(e.target.value)}
                          onBlur={() => commitRename(clip)}
                          onKeyDown={(e) => {
                            if (e.key === "Enter") {
                              e.preventDefault();
                              commitRename(clip);
                            } else if (e.key === "Escape") {
                              setRenamingId(null);
                            }
                          }}
                          className="w-full bg-surface-0 border border-accent rounded-lg px-2 py-1 text-sm font-semibold text-white focus:outline-none"
                        />
                      ) : (
                        <div className="text-sm font-semibold text-zinc-100 truncate">
                          {clip.title}
                        </div>
                      )}
                      <div className="text-xs text-zinc-500 mt-0.5">
                        {new Date(clip.created_at).toLocaleString()}
                      </div>
                    </div>

                    <div
                      className="flex items-center gap-1 shrink-0"
                      onClick={(e) => e.stopPropagation()}
                    >
                      <button
                        type="button"
                        title="Copy clip file"
                        onClick={() => onCopyClip(clip)}
                        className="p-1.5 rounded-lg text-zinc-400 hover:text-white hover:bg-surface-2 transition-colors"
                      >
                        <Copy className="w-3.5 h-3.5" />
                      </button>
                      <button
                        type="button"
                        title="Delete clip"
                        onClick={() => onDeleteClip(clip)}
                        className="p-1.5 rounded-lg text-zinc-400 hover:text-rose-400 hover:bg-rose-500/10 transition-colors"
                      >
                        <Trash2 className="w-3.5 h-3.5" />
                      </button>
                    </div>
                  </div>
                </div>
              );
            })}
          </div>
        )}
      </div>

      {menu && (
        <ContextMenu
          x={menu.x}
          y={menu.y}
          items={buildMenuItems(menu.clip)}
          onClose={() => setMenu(null)}
        />
      )}
    </div>
  );
}
