import { useEffect, useMemo, useRef, useState } from "react";
import {
  Camera,
  Copy,
  FolderOpen,
  Gamepad2,
  Pencil,
  Search,
  Star,
  Trash2,
  X,
} from "lucide-react";
import type { ScreenshotRecord } from "../types";
import { api, formatBytes } from "../api";
import { ContextMenu, type ContextMenuEntry } from "./ContextMenu";
import { formatKeybindLabel } from "./KeybindRecorder";

interface ScreenshotGalleryProps {
  screenshots: ScreenshotRecord[];
  gameIcons?: Record<string, string>;
  screenshotHotkey: string;
  onTakeNow: () => void;
  onRename: (shot: ScreenshotRecord, nextTitle: string) => void;
  onToggleFavorite: (shot: ScreenshotRecord) => void;
  onDelete: (shot: ScreenshotRecord) => void;
  onCopy: (shot: ScreenshotRecord) => void;
}

export function ScreenshotGallery({
  screenshots,
  gameIcons = {},
  screenshotHotkey,
  onTakeNow,
  onRename,
  onToggleFavorite,
  onDelete,
  onCopy,
}: ScreenshotGalleryProps) {
  const [query, setQuery] = useState("");
  const [selectedGame, setSelectedGame] = useState("All");
  const [lightbox, setLightbox] = useState<ScreenshotRecord | null>(null);
  const [menu, setMenu] = useState<{
    x: number;
    y: number;
    shot: ScreenshotRecord;
  } | null>(null);
  const [renamingId, setRenamingId] = useState<string | null>(null);
  const [renameDraft, setRenameDraft] = useState("");
  const renameRef = useRef<HTMLInputElement | null>(null);

  useEffect(() => {
    if (!lightbox) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        setLightbox(null);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [lightbox]);

  const gameCounts = useMemo(() => {
    const counts = new Map<string, number>();
    for (const s of screenshots) {
      const name = s.game_name || "Desktop";
      counts.set(name, (counts.get(name) ?? 0) + 1);
    }
    return Array.from(counts.entries()).sort((a, b) => b[1] - a[1]);
  }, [screenshots]);

  const filtered = useMemo(() => {
    return screenshots.filter((s) => {
      const game = s.game_name || "Desktop";
      if (selectedGame !== "All" && game !== selectedGame) return false;
      if (query.trim()) {
        const q = query.toLowerCase();
        return s.title.toLowerCase().includes(q) || game.toLowerCase().includes(q);
      }
      return true;
    });
  }, [screenshots, selectedGame, query]);

  const startRename = (shot: ScreenshotRecord) => {
    setRenamingId(shot.id);
    setRenameDraft(shot.title);
    setTimeout(() => {
      renameRef.current?.focus();
      renameRef.current?.select();
    }, 10);
  };

  const commitRename = (shot: ScreenshotRecord) => {
    const clean = renameDraft.trim();
    setRenamingId(null);
    if (clean && clean !== shot.title) {
      onRename(shot, clean);
    }
  };

  const buildMenu = (shot: ScreenshotRecord): ContextMenuEntry[] => [
    {
      kind: "command",
      label: "View Full Size",
      icon: Camera,
      tone: "edit",
      bold: true,
      run: () => setLightbox(shot),
    },
    { kind: "separator" },
    {
      kind: "command",
      label: "Rename",
      icon: Pencil,
      tone: "edit",
      shortcut: "F2",
      run: () => startRename(shot),
    },
    {
      kind: "command",
      label: shot.favorite ? "Remove from Favorites" : "Add to Favorites",
      icon: Star,
      tone: "star",
      run: () => onToggleFavorite(shot),
    },
    { kind: "separator" },
    {
      kind: "command",
      label: "Copy File",
      icon: Copy,
      tone: "export",
      shortcut: "Ctrl+C",
      run: () => onCopy(shot),
    },
    {
      kind: "command",
      label: "Show in File Explorer",
      icon: FolderOpen,
      tone: "default",
      run: () => api.revealInExplorer(shot.file_path),
    },
    { kind: "separator" },
    {
      kind: "command",
      label: "Delete Screenshot",
      icon: Trash2,
      danger: true,
      shortcut: "Del",
      run: () => onDelete(shot),
    },
  ];

  return (
    <div className="h-full flex flex-col overflow-hidden">
      <header className="px-7 py-5 border-b border-zinc-900 flex items-center justify-between gap-4 shrink-0">
        <div>
          <h1 className="font-brand-black text-2xl text-white">Screenshots</h1>
          <p className="text-xs text-zinc-400 mt-0.5">
            Full-resolution lossless PNG captures from your games.
          </p>
        </div>

        <div className="flex items-center gap-2.5">
          <div className="relative w-64">
            <Search className="w-4 h-4 text-zinc-500 absolute left-3.5 top-1/2 -translate-y-1/2" />
            <input
              type="text"
              placeholder="Search screenshots..."
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              className="w-full bg-surface-1 border border-zinc-800 rounded-xl pl-10 pr-3.5 py-2 text-xs text-zinc-100 placeholder:text-zinc-500 focus:outline-none focus:border-accent"
            />
          </div>

          <button
            type="button"
            onClick={onTakeNow}
            className="px-3.5 py-2 rounded-xl bg-accent hover:bg-accent-hover text-white text-xs font-semibold flex items-center gap-1.5 shadow-sm shadow-accent/25 transition-colors"
          >
            <Camera className="w-3.5 h-3.5" />
            Capture Now
          </button>
        </div>
      </header>

      {gameCounts.length > 0 && (
        <div className="px-7 py-3 border-b border-zinc-900/70 flex items-center gap-2 overflow-x-auto shrink-0">
          <button
            type="button"
            onClick={() => setSelectedGame("All")}
            className={`px-3 py-1.5 rounded-full text-xs font-medium whitespace-nowrap flex items-center gap-1.5 transition-all ${
              selectedGame === "All"
                ? "bg-accent text-white font-semibold"
                : "bg-surface-1 text-zinc-400 hover:text-zinc-100 border border-zinc-800"
            }`}
          >
            All Games
            <span className="text-[11px] opacity-80">{screenshots.length}</span>
          </button>
          {gameCounts.map(([game, count]) => (
            <button
              key={game}
              type="button"
              onClick={() => setSelectedGame(game)}
              className={`px-3 py-1.5 rounded-full text-xs font-medium whitespace-nowrap flex items-center gap-1.5 transition-all ${
                selectedGame === game
                  ? "bg-accent text-white font-semibold"
                  : "bg-surface-1 text-zinc-300 hover:text-white border border-zinc-800"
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
          ))}
        </div>
      )}

      <div className="flex-1 overflow-y-auto p-7">
        {filtered.length === 0 ? (
          <div className="h-full flex flex-col items-center justify-center text-center max-w-md mx-auto">
            <div className="w-16 h-16 rounded-2xl bg-surface-1 border border-zinc-800 flex items-center justify-center mb-4">
              <Camera className="w-7 h-7 text-zinc-600" />
            </div>
            <h2 className="font-brand-black text-xl text-white">
              No screenshots yet
            </h2>
            <p className="text-sm text-zinc-400 mt-1.5 leading-relaxed">
              {screenshotHotkey
                ? `Press ${formatKeybindLabel(screenshotHotkey)} in-game or click Capture Now to snap a lossless screenshot.`
                : "Bind a screenshot key in Settings → Keybinds, or click Capture Now above."}
            </p>
          </div>
        ) : (
          <div className="grid grid-cols-1 md:grid-cols-2 xl:grid-cols-3 2xl:grid-cols-4 gap-5">
            {filtered.map((shot) => {
              const isRenaming = renamingId === shot.id;
              return (
                <div
                  key={shot.id}
                  role="button"
                  tabIndex={0}
                  aria-label={`View screenshot ${shot.title}`}
                  onClick={() => !isRenaming && setLightbox(shot)}
                  onKeyDown={(e) => {
                    if (isRenaming || e.target !== e.currentTarget) return;
                    if (e.key === "Enter" || e.key === " ") {
                      e.preventDefault();
                      setLightbox(shot);
                    }
                  }}
                  onContextMenu={(e) => {
                    e.preventDefault();
                    setMenu({ x: e.clientX, y: e.clientY, shot });
                  }}
                  className="group rounded-lg bg-surface-2 hover:bg-surface-3/90 border border-white/[0.06] overflow-hidden cursor-pointer transition-colors"
                >
                  <div className="relative aspect-video bg-surface-0 overflow-hidden">
                    <img
                      src={api.mediaUrl(shot.file_path)}
                      alt={shot.title}
                      className="w-full h-full object-cover group-hover:scale-[1.03] transition-transform duration-300"
                    />
                    <div className="absolute top-2.5 left-2.5">
                      <span className="px-2 py-0.5 rounded-md bg-black/70 backdrop-blur text-xs font-semibold text-zinc-100">
                        {shot.game_name}
                      </span>
                    </div>
                    <button
                      type="button"
                      aria-label={shot.favorite ? "Remove from Favorites" : "Add to Favorites"}
                      onClick={(e) => {
                        e.stopPropagation();
                        onToggleFavorite(shot);
                      }}
                      className={`absolute top-2.5 right-2.5 p-1.5 rounded-lg backdrop-blur transition-colors ${
                        shot.favorite
                          ? "bg-amber-400/20 text-amber-400"
                          : "bg-black/50 text-zinc-300 opacity-0 group-hover:opacity-100 group-focus-within:opacity-100 focus-visible:opacity-100 hover:text-amber-400"
                      }`}
                    >
                      <Star
                        className={`w-3.5 h-3.5 ${shot.favorite ? "fill-amber-400" : ""}`}
                      />
                    </button>
                    <div className="absolute bottom-2.5 left-2.5">
                      <span className="px-2 py-0.5 rounded bg-black/70 text-xs font-medium text-zinc-200 tabular-nums">
                        {shot.width}×{shot.height} ·{" "}
                        {formatBytes(shot.file_size_bytes)}
                      </span>
                    </div>
                  </div>

                  <div className="px-3.5 py-2.5 space-y-1">
                    {isRenaming ? (
                      <input
                        ref={renameRef}
                        type="text"
                        value={renameDraft}
                        onClick={(e) => e.stopPropagation()}
                        onChange={(e) => setRenameDraft(e.target.value)}
                        onBlur={() => commitRename(shot)}
                        onKeyDown={(e) => {
                          if (e.key === "Enter") {
                            e.preventDefault();
                            commitRename(shot);
                          } else if (e.key === "Escape") {
                            setRenamingId(null);
                          }
                        }}
                        className="w-full bg-surface-0 border border-accent rounded-lg px-2 py-1 text-sm font-semibold text-white focus:outline-none"
                      />
                    ) : (
                      <div
                        title={shot.title}
                        className="text-sm font-semibold text-zinc-100 truncate"
                      >
                        {shot.title}
                      </div>
                    )}

                    <div className="flex items-center justify-between gap-2">
                      <div className="text-xs text-zinc-500 truncate">
                        {new Date(shot.created_at).toLocaleString()}
                      </div>

                      <div
                        className="flex items-center gap-1 shrink-0 -mr-1"
                        onClick={(e) => e.stopPropagation()}
                      >
                        <button
                          type="button"
                          title="Copy screenshot file"
                          onClick={() => onCopy(shot)}
                          className="p-1.5 rounded-lg text-zinc-400 hover:text-white hover:bg-surface-2"
                        >
                          <Copy className="w-3.5 h-3.5" />
                        </button>
                        <button
                          type="button"
                          title="Delete screenshot"
                          onClick={() => onDelete(shot)}
                          className="p-1.5 rounded-lg text-zinc-400 hover:text-rose-400 hover:bg-rose-500/10"
                        >
                          <Trash2 className="w-3.5 h-3.5" />
                        </button>
                      </div>
                    </div>
                  </div>
                </div>
              );
            })}
          </div>
        )}
      </div>

      {/* Full-size Lightbox */}
      {lightbox && (
        <div
          role="dialog"
          aria-modal="true"
          aria-label={lightbox.title}
          onClick={() => setLightbox(null)}
          className="fixed inset-0 z-50 bg-black/85 backdrop-blur-md flex flex-col items-center justify-center p-8"
        >
          <div
            onClick={(e) => e.stopPropagation()}
            className="max-w-5xl w-full flex flex-col gap-3"
          >
            <div className="flex items-center justify-between">
              <div>
                <div className="font-brand-black text-lg text-white">
                  {lightbox.title}
                </div>
                <div className="text-xs text-zinc-400">
                  {lightbox.game_name} · {lightbox.width}×{lightbox.height} ·{" "}
                  {formatBytes(lightbox.file_size_bytes)}
                </div>
              </div>
              <div className="flex items-center gap-2">
                <button
                  type="button"
                  onClick={() => onCopy(lightbox)}
                  className="px-3.5 py-2 rounded-xl bg-accent hover:bg-accent-hover text-white text-xs font-semibold flex items-center gap-1.5"
                >
                  <Copy className="w-3.5 h-3.5" /> Copy File
                </button>
                <button
                  type="button"
                  onClick={() => api.revealInExplorer(lightbox.file_path)}
                  className="px-3.5 py-2 rounded-xl bg-surface-2 hover:bg-surface-3 border border-zinc-700 text-zinc-100 text-xs font-semibold flex items-center gap-1.5"
                >
                  <FolderOpen className="w-3.5 h-3.5" /> Explorer
                </button>
                <button
                  type="button"
                  onClick={() => setLightbox(null)}
                  className="p-2 rounded-xl bg-surface-2 hover:bg-surface-3 border border-zinc-800 text-zinc-300"
                >
                  <X className="w-4 h-4" />
                </button>
              </div>
            </div>
            <img
              src={api.mediaUrl(lightbox.file_path)}
              alt={lightbox.title}
              className="w-full max-h-[76vh] object-contain rounded-2xl border border-zinc-800 bg-black"
            />
          </div>
        </div>
      )}

      {menu && (
        <ContextMenu
          x={menu.x}
          y={menu.y}
          items={buildMenu(menu.shot)}
          onClose={() => setMenu(null)}
        />
      )}
    </div>
  );
}
