import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import {
  ArrowUpDown,
  Bell,
  BellOff,
  Bookmark,
  Check,
  CheckSquare,
  Clock,
  Copy,
  Film,
  FolderOpen,
  Gamepad2,
  Import,
  Layers,
  Loader2,
  Pencil,
  Play,
  Plus,
  Search,
  Star,
  Tag,
  Trash2,
  X,
  Zap,
} from "lucide-react";
import type { ClipRecord } from "../types";
import { api, clipHasSavedEdits, formatBytes, formatDuration, formatEventSummary } from "../api";
import { ContextMenu, type ContextMenuEntry } from "./ContextMenu";
import { Select } from "./Select";
import { ConfirmModal } from "./ConfirmModal";
import { formatKeybindLabel } from "./KeybindRecorder";

type SortOption = "newest" | "oldest" | "largest" | "longest";

const SESSION_GAP_MS = 45 * 60 * 1000; // 45 min gap starts a new visual gaming session

function formatRelativeTime(iso: string, nowMs: number): string {
  const ts = Date.parse(iso);
  if (!Number.isFinite(ts)) return "";
  const diffSec = Math.max(0, Math.floor((nowMs - ts) / 1000));
  if (diffSec < 45) return "Just now";
  const mins = Math.floor(diffSec / 60);
  if (mins < 60) return `${mins}m ago`;
  const hrs = Math.floor(mins / 60);
  if (hrs < 24) return `${hrs}h ago`;
  const days = Math.floor(hrs / 24);
  if (days === 1) return "Yesterday";
  if (days < 7) return `${days}d ago`;
  const d = new Date(ts);
  const sameYear = d.getFullYear() === new Date(nowMs).getFullYear();
  return d.toLocaleDateString(undefined, {
    month: "short",
    day: "numeric",
    ...(sameYear ? {} : { year: "numeric" }),
  });
}

function formatSessionWhen(iso: string, nowMs: number): string {
  const ts = Date.parse(iso);
  if (!Number.isFinite(ts)) return "";
  const d = new Date(ts);
  const now = new Date(nowMs);
  const startOfToday = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime();
  const startOfDay = new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
  const dayDiff = Math.round((startOfToday - startOfDay) / 86_400_000);
  const timeStr = d.toLocaleTimeString(undefined, {
    hour: "2-digit",
    minute: "2-digit",
  });
  if (dayDiff === 0) return `Today, ${timeStr}`;
  if (dayDiff === 1) return `Yesterday, ${timeStr}`;
  const dateStr = d.toLocaleDateString(undefined, {
    month: "short",
    day: "numeric",
  });
  return `${dateStr}, ${timeStr}`;
}

interface ClipSessionGroup {
  id: string;
  gameName: string;
  startedAt: string;
  clips: ClipRecord[];
}

interface ClipLibraryProps {
  active?: boolean;
  clips: ClipRecord[];
  gameIcons?: Record<string, string>;
  onlyFavorites: boolean;
  onlyRecordings?: boolean;
  selectedGame?: string;
  onSelectedGameChange?: (game: string) => void;
  saveHotkey: string;
  showNotifications: boolean;
  onToggleNotifications: () => void;
  onOpenClip: (clip: ClipRecord, orderedClips: ClipRecord[]) => void;
  onRenameClip: (clip: ClipRecord, nextTitle: string) => void;
  onToggleFavorite: (clip: ClipRecord) => void;
  onUpdateTags: (clip: ClipRecord, tags: string[]) => Promise<void>;
  onDeleteClip: (clip: ClipRecord) => void;
  onBulkDeleteClips: (clipIds: string[]) => Promise<void>;
  onBulkFavoriteClips: (clipIds: string[], favorite: boolean) => Promise<void>;
  onCopyClip: (clip: ClipRecord) => Promise<void> | void;
  onCopyOriginalClip: (clip: ClipRecord) => Promise<void> | void;
  onCopyForDiscord: (
    clip: ClipRecord,
    targetSize: "discord20_mb" | "discord50_mb"
  ) => Promise<void> | void;
  onStitchClips: (clipIds: string[]) => Promise<void>;
  onOpenInClippyCut?: (clips: ClipRecord[]) => void;
  onImportClips: (paths: string[], gameName?: string | null) => Promise<void>;
}

export function ClipLibrary({
  active = true,
  clips,
  gameIcons = {},
  onlyFavorites,
  onlyRecordings = false,
  selectedGame: controlledGame,
  onSelectedGameChange,
  saveHotkey,
  showNotifications,
  onToggleNotifications,
  onOpenClip,
  onRenameClip,
  onToggleFavorite,
  onUpdateTags,
  onDeleteClip,
  onBulkDeleteClips,
  onBulkFavoriteClips,
  onCopyClip,
  onCopyOriginalClip,
  onCopyForDiscord,
  onStitchClips,
  onOpenInClippyCut,
  onImportClips,
}: ClipLibraryProps) {
  const [query, setQuery] = useState("");
  const [internalGame, setInternalGame] = useState<string>("All");
  const selectedGame = controlledGame ?? internalGame;
  const setSelectedGame = (next: string) => {
    setInternalGame(next);
    onSelectedGameChange?.(next);
  };
  const [selectedType, setSelectedType] = useState<"all" | "clip" | "event" | "recording">(
    onlyRecordings ? "recording" : "all"
  );
  useEffect(() => {
    setSelectedType(onlyRecordings ? "recording" : "all");
  }, [onlyRecordings]);
  const [selectedTag, setSelectedTag] = useState<string | null>(null);
  const [sortBy, setSortBy] = useState<SortOption>("newest");
  const [selectMode, setSelectMode] = useState(false);
  const [selectedIds, setSelectedIds] = useState<string[]>([]);
  const [bulkBusy, setBulkBusy] = useState<string | null>(null);
  const [copyingClipId, setCopyingClipId] = useState<string | null>(null);
  const [confirmBulkDelete, setConfirmBulkDelete] = useState(false);

  const [menu, setMenu] = useState<{
    x: number;
    y: number;
    clip: ClipRecord;
  } | null>(null);
  const [gameMenu, setGameMenu] = useState<{
    x: number;
    y: number;
    game: string;
  } | null>(null);
  const [pendingGameDelete, setPendingGameDelete] = useState<{
    game: string;
    ids: string[];
    title: string;
    description: string;
  } | null>(null);
  const [importing, setImporting] = useState(false);
  const [dragOver, setDragOver] = useState(false);
  const [renamingId, setRenamingId] = useState<string | null>(null);
  const [renameDraft, setRenameDraft] = useState("");
  const renameInputRef = useRef<HTMLInputElement | null>(null);

  const [tagModalClip, setTagModalClip] = useState<ClipRecord | null>(null);
  const [tagDraftInput, setTagDraftInput] = useState("");
  const [tagDraftList, setTagDraftList] = useState<string[]>([]);
  const [nowMs, setNowMs] = useState(() => Date.now());

  useEffect(() => {
    const t = setInterval(() => setNowMs(Date.now()), 30_000);
    return () => clearInterval(t);
  }, []);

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

  const allTags = useMemo(() => {
    const counts = new Map<string, number>();
    for (const c of baseClips) {
      for (const t of c.tags ?? []) {
        counts.set(t, (counts.get(t) ?? 0) + 1);
      }
    }
    return Array.from(counts.entries()).sort((a, b) => b[1] - a[1]);
  }, [baseClips]);

  const recordingCount = useMemo(
    () => baseClips.filter((c) => c.clip_type === "recording").length,
    [baseClips]
  );

  const eventCount = useMemo(
    () => baseClips.filter((c) => c.clip_type === "event").length,
    [baseClips]
  );

  useEffect(() => {
    if (selectedType === "event" && eventCount === 0) {
      setSelectedType("all");
    }
  }, [selectedType, eventCount]);

  const filtered = useMemo(() => {
    const list = baseClips.filter((c) => {
      const game = c.game_name || "Desktop";
      if (selectedGame !== "All" && game !== selectedGame) return false;
      if (selectedType === "recording" && c.clip_type !== "recording") return false;
      if (selectedType === "event" && c.clip_type !== "event") return false;
      if (
        selectedType === "clip" &&
        (c.clip_type === "recording" || c.clip_type === "event")
      ) {
        return false;
      }
      if (selectedTag && !(c.tags ?? []).includes(selectedTag)) return false;
      if (query.trim()) {
        const q = query.toLowerCase();
        const tagMatch = (c.tags ?? []).some((t) =>
          t.toLowerCase().includes(q)
        );
        const noteMatch = (c.edits?.bookmark_entries ?? []).some((b) =>
          (b.note ?? "").toLowerCase().includes(q)
        );
        return (
          c.title.toLowerCase().includes(q) ||
          game.toLowerCase().includes(q) ||
          tagMatch ||
          noteMatch
        );
      }
      return true;
    });

    return [...list].sort((a, b) => {
      switch (sortBy) {
        case "oldest":
          return Date.parse(a.created_at) - Date.parse(b.created_at);
        case "largest":
          return b.file_size_bytes - a.file_size_bytes;
        case "longest":
          return b.duration_secs - a.duration_secs;
        default:
          return Date.parse(b.created_at) - Date.parse(a.created_at);
      }
    });
  }, [baseClips, selectedGame, selectedType, selectedTag, query, sortBy]);

  const showSessions = sortBy === "newest" || sortBy === "oldest";

  const sessions = useMemo<ClipSessionGroup[]>(() => {
    if (!showSessions || filtered.length === 0) return [];
    const groups: ClipSessionGroup[] = [];
    for (const clip of filtered) {
      const gameName = clip.game_name || "Desktop";
      const ts = Date.parse(clip.created_at);
      const prevGroup = groups[groups.length - 1];
      if (prevGroup && prevGroup.gameName === gameName) {
        const lastClip = prevGroup.clips[prevGroup.clips.length - 1];
        const prevTs = Date.parse(lastClip.created_at);
        if (
          Number.isFinite(ts) &&
          Number.isFinite(prevTs) &&
          Math.abs(ts - prevTs) <= SESSION_GAP_MS
        ) {
          prevGroup.clips.push(clip);
          if (ts < Date.parse(prevGroup.startedAt)) {
            prevGroup.startedAt = clip.created_at;
          }
          continue;
        }
      }
      groups.push({
        id: `${gameName}-${clip.id}`,
        gameName,
        startedAt: clip.created_at,
        clips: [clip],
      });
    }
    return groups;
  }, [filtered, showSessions]);

  const selectedBytes = useMemo(() => {
    const idSet = new Set(selectedIds);
    return clips
      .filter((c) => idSet.has(c.id))
      .reduce((sum, c) => sum + c.file_size_bytes, 0);
  }, [clips, selectedIds]);

  const scrollContainerRef = useRef<HTMLDivElement | null>(null);
  const savedScrollTopRef = useRef(0);
  const activeRef = useRef(active);
  activeRef.current = active;
  const selectedGameRef = useRef(selectedGame);
  selectedGameRef.current = selectedGame;
  const onImportClipsRef = useRef(onImportClips);
  onImportClipsRef.current = onImportClips;

  // Reset scroll to top only when switching to a different library tab or game filter
  useEffect(() => {
    savedScrollTopRef.current = 0;
    if (scrollContainerRef.current) {
      scrollContainerRef.current.scrollTop = 0;
    }
  }, [onlyFavorites, onlyRecordings, selectedGame]);

  // Restore exact scroll offset when returning from ClipEditor
  useLayoutEffect(() => {
    if (!active) return;
    const el = scrollContainerRef.current;
    if (!el) return;
    el.scrollTop = savedScrollTopRef.current;
    const raf = requestAnimationFrame(() => {
      if (scrollContainerRef.current) {
        scrollContainerRef.current.scrollTop = savedScrollTopRef.current;
      }
    });
    return () => cancelAnimationFrame(raf);
  }, [active]);

  // Ctrl+A selects all currently filtered clips; Escape exits select mode
  useEffect(() => {
    if (!active) return;
    const onKeyDown = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement | null;
      const tag = target?.tagName;
      if (
        tag === "INPUT" ||
        tag === "TEXTAREA" ||
        tag === "SELECT" ||
        target?.isContentEditable ||
        renamingId !== null ||
        tagModalClip !== null
      ) {
        return;
      }

      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "a") {
        if (filtered.length === 0) return;
        e.preventDefault();
        setSelectMode(true);
        setSelectedIds(filtered.map((c) => c.id));
      } else if (e.key === "Escape" && selectMode) {
        setSelectMode(false);
        setSelectedIds([]);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [active, filtered, selectMode, renamingId, tagModalClip]);

  // Native Tauri drag-and-drop video import (MP4, MKV, WebM, MOV, M4V, AVI)
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    const videoExts = new Set(["mp4", "mkv", "webm", "mov", "m4v", "avi"]);
    getCurrentWebview()
      .onDragDropEvent(async (event) => {
        if (!activeRef.current) return;
        const p = event.payload;
        if (p.type === "enter" || p.type === "over") {
          setDragOver(true);
        } else if (p.type === "leave") {
          setDragOver(false);
        } else if (p.type === "drop") {
          setDragOver(false);
          const videoPaths = p.paths.filter((fp) => {
            const ext = fp.split(".").pop()?.toLowerCase() ?? "";
            return videoExts.has(ext);
          });
          if (videoPaths.length > 0) {
            setImporting(true);
            try {
              const targetGame =
                selectedGameRef.current !== "All"
                  ? selectedGameRef.current
                  : null;
              await onImportClipsRef.current(videoPaths, targetGame);
            } finally {
              setImporting(false);
            }
          }
        }
      })
      .then((fn) => {
        unlisten = fn;
      })
      .catch(() => {});

    return () => {
      unlisten?.();
    };
  }, []);

  const handlePickImport = async () => {
    if (importing) return;
    const paths = await api.pickImportVideos().catch(() => [] as string[]);
    if (paths.length === 0) return;
    setImporting(true);
    try {
      await onImportClips(paths, selectedGame !== "All" ? selectedGame : null);
    } finally {
      setImporting(false);
    }
  };

  const buildGameMenuItems = (game: string): ContextMenuEntry[] => {
    const gameClips = baseClips.filter(
      (c) => (c.game_name || "Desktop") === game
    );
    const ids = gameClips.map((c) => c.id);
    const nonFavs = gameClips.filter((c) => !c.favorite);
    const totalBytes = gameClips.reduce((s, c) => s + c.file_size_bytes, 0);
    const nonFavBytes = nonFavs.reduce((s, c) => s + c.file_size_bytes, 0);

    const items: ContextMenuEntry[] = [
      {
        kind: "command",
        label: `Select All (${ids.length})`,
        icon: CheckSquare,
        tone: "edit",
        bold: true,
        run: () => {
          setSelectedGame(game);
          setSelectMode(true);
          setSelectedIds(ids);
        },
      },
    ];

    if (nonFavs.length > 0) {
      items.push({
        kind: "command",
        label: "Favorite All",
        icon: Star,
        tone: "star",
        run: () => {
          void onBulkFavoriteClips(ids, true);
        },
      });
    }

    items.push({ kind: "separator" });

    if (nonFavs.length > 0 && nonFavs.length < ids.length) {
      items.push({
        kind: "command",
        label: `Delete Non-Favorites (${nonFavs.length})`,
        icon: Trash2,
        danger: true,
        run: () =>
          setPendingGameDelete({
            game,
            ids: nonFavs.map((c) => c.id),
            title: `Delete ${nonFavs.length} non-favorite ${game} ${nonFavs.length === 1 ? "clip" : "clips"}?`,
            description: `This will permanently remove ${nonFavs.length} non-favorite ${nonFavs.length === 1 ? "clip" : "clips"} (${formatBytes(nonFavBytes)}) while keeping your favorites safe.`,
          }),
      });
    }

    items.push({
      kind: "command",
      label: `Delete All ${game} Clips`,
      icon: Trash2,
      danger: true,
      run: () =>
        setPendingGameDelete({
          game,
          ids,
          title: `Delete all ${ids.length} ${game} ${ids.length === 1 ? "clip" : "clips"}?`,
          description: `This will permanently remove all ${ids.length} ${game} ${ids.length === 1 ? "clip" : "clips"} (${formatBytes(totalBytes)}) from your computer.`,
        }),
    });

    return items;
  };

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

  const openTagEditor = (clip: ClipRecord) => {
    setTagModalClip(clip);
    setTagDraftList([...(clip.tags ?? [])]);
    setTagDraftInput("");
  };

  const addDraftTag = () => {
    const clean = tagDraftInput.trim();
    if (!clean) return;
    if (!tagDraftList.some((t) => t.toLowerCase() === clean.toLowerCase())) {
      setTagDraftList((prev) => [...prev, clean]);
    }
    setTagDraftInput("");
  };

  const handleCopyClip = async (clip: ClipRecord) => {
    if (copyingClipId) return;
    setCopyingClipId(clip.id);
    try {
      await onCopyClip(clip);
    } finally {
      setCopyingClipId(null);
    }
  };

  const buildMenuItems = (clip: ClipRecord): ContextMenuEntry[] => {
    const hasEdits = clipHasSavedEdits(clip);
    return [
      {
        kind: "command",
        label: "Open Clip",
        icon: Play,
        tone: "edit",
        bold: true,
        run: () => onOpenClip(clip, filtered),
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
        label: "Open in Video Editor",
        icon: Layers,
        tone: "edit",
        run: () => onOpenInClippyCut?.([clip]),
      },
      {
        kind: "command",
        label: "Edit Tags",
        icon: Tag,
        tone: "edit",
        run: () => openTagEditor(clip),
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
        label: hasEdits ? "Copy Trimmed / Edited Clip" : "Copy File",
        icon: Copy,
        tone: "export",
        shortcut: "Ctrl+C",
        run: () => {
          void handleCopyClip(clip);
        },
      },
      {
        kind: "command",
        label: "Copy for Discord Free (under 20 MB)",
        icon: Copy,
        tone: "export",
        run: async () => {
          if (copyingClipId) return;
          setCopyingClipId(clip.id);
          try {
            await onCopyForDiscord(clip, "discord20_mb");
          } finally {
            setCopyingClipId(null);
          }
        },
      },
      {
        kind: "command",
        label: "Copy for Discord Nitro Basic (under 50 MB)",
        icon: Copy,
        tone: "export",
        run: async () => {
          if (copyingClipId) return;
          setCopyingClipId(clip.id);
          try {
            await onCopyForDiscord(clip, "discord50_mb");
          } finally {
            setCopyingClipId(null);
          }
        },
      },
      ...(hasEdits
        ? [
            {
              kind: "command" as const,
              label: "Copy Original Raw File",
              icon: Film,
              tone: "default" as const,
              run: () => {
                void onCopyOriginalClip(clip);
              },
            },
          ]
        : []),
      {
        kind: "command",
        label: hasEdits ? "Show Original in File Explorer" : "Show in File Explorer",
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
  };

  return (
    <div className="h-full flex flex-col overflow-hidden bg-surface-1 relative">
      {dragOver && (
        <div className="pointer-events-none absolute inset-3 z-40 rounded-xl bg-[#141519]/92 border-2 border-dashed border-accent flex flex-col items-center justify-center gap-2 text-center">
          <div className="w-12 h-12 rounded-xl bg-accent/15 text-accent flex items-center justify-center">
            <Import className="w-6 h-6" />
          </div>
          <div className="text-base font-bold text-white">
            Drop videos to import into Clippy
          </div>
          <div className="text-xs text-zinc-400">
            Supports MP4, MKV, WebM, MOV, and AVI
            {selectedGame !== "All" ? ` · Adding to ${selectedGame}` : ""}
          </div>
        </div>
      )}
      {/* Top bar */}
      <header className="px-7 py-4 flex items-center justify-between gap-4 shrink-0">
        <div>
          <h1 className="text-xl font-bold text-white tracking-tight">
            {onlyFavorites
              ? "Favorite Clips"
              : onlyRecordings
                ? "Recordings"
                : selectedGame !== "All"
                  ? selectedGame
                  : "Your Clips"}
          </h1>
          <p className="text-xs text-zinc-400 mt-0.5">
            Click a clip to edit, or right-click for quick actions.
          </p>
        </div>

        <div className="flex items-center gap-2">
          <div className="relative w-56">
            <Search className="w-4 h-4 text-zinc-500 absolute left-3 top-1/2 -translate-y-1/2" />
            <input
              type="text"
              placeholder="Search clips, games, tags..."
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              className="w-full bg-surface-0 border border-white/[0.07] rounded-md pl-9 pr-3 py-2 text-xs text-zinc-100 placeholder:text-zinc-500 focus:outline-none focus:border-accent transition-colors"
            />
          </div>

          {!onlyRecordings && (
            <div className="inline-flex items-center p-0.5 rounded-md bg-surface-0 shrink-0">
              {(
                [
                  { id: "all", label: "All" },
                  { id: "clip", label: "Clips" },
                  ...(eventCount > 0 ? [{ id: "event" as const, label: "Events" }] : []),
                  { id: "recording", label: "Recordings" },
                ] as const
              ).map((opt) => {
                const active = selectedType === opt.id;
                return (
                  <button
                    key={opt.id}
                    type="button"
                    onClick={() => setSelectedType(opt.id)}
                    className={`px-2.5 py-1.5 rounded text-xs font-semibold transition-colors flex items-center gap-1.5 ${
                      active
                        ? opt.id === "recording"
                          ? "bg-rose-500/20 text-rose-300"
                          : opt.id === "event"
                            ? "bg-violet-500/20 text-violet-300"
                            : "bg-surface-2 text-white"
                        : "text-zinc-400 hover:text-zinc-100"
                    }`}
                  >
                    {opt.id === "recording" && (
                      <span className="w-1.5 h-1.5 rounded-full bg-rose-400 shrink-0" />
                    )}
                    {opt.id === "event" && (
                      <Zap className="w-3 h-3 text-violet-400 fill-violet-400 shrink-0" />
                    )}
                    {opt.label}
                    {opt.id === "event" && eventCount > 0 && (
                      <span className="text-[10px] opacity-80 tabular-nums">
                        {eventCount}
                      </span>
                    )}
                    {opt.id === "recording" && recordingCount > 0 && (
                      <span className="text-[10px] opacity-80 tabular-nums">
                        {recordingCount}
                      </span>
                    )}
                  </button>
                );
              })}
            </div>
          )}

          <div className="w-36">
            <Select<SortOption>
              value={sortBy}
              onChange={setSortBy}
              options={[
                { value: "newest", label: "Newest first" },
                { value: "oldest", label: "Oldest first" },
                { value: "largest", label: "Largest file" },
                { value: "longest", label: "Longest clip" },
              ]}
            />
          </div>

          <button
            type="button"
            disabled={importing}
            onClick={handlePickImport}
            title="Import MP4, MKV, WebM, or MOV clips from Medal, Discord, NVIDIA, or disk"
            className="px-3 py-2 rounded-md bg-surface-2 hover:bg-surface-3 disabled:opacity-50 text-xs font-semibold text-zinc-200 hover:text-white flex items-center gap-1.5 transition-colors shrink-0"
          >
            {importing ? (
              <Loader2 className="w-3.5 h-3.5 animate-spin text-accent" />
            ) : (
              <Import className="w-3.5 h-3.5 text-zinc-400" />
            )}
            Import
          </button>

          {clips.length >= 1 && (
            <button
              type="button"
              onClick={() => {
                setSelectMode((m) => !m);
                setSelectedIds([]);
              }}
              className={`px-3 py-2 rounded-md text-xs font-semibold flex items-center gap-1.5 transition-colors ${
                selectMode
                  ? "bg-accent hover:bg-accent-hover text-white"
                  : "bg-surface-2 hover:bg-surface-3 text-zinc-200 hover:text-white"
              }`}
            >
              {selectMode ? (
                <>
                  <X className="w-3.5 h-3.5" /> Done
                </>
              ) : (
                <>
                  <CheckSquare className="w-3.5 h-3.5 text-zinc-400" /> Select
                </>
              )}
            </button>
          )}

          <button
            type="button"
            onClick={onToggleNotifications}
            title={
              showNotifications
                ? "In-game clip popup is On (click to turn off)"
                : "In-game clip popup is Off (click to turn on)"
            }
            aria-label={showNotifications ? "In-game notifications on" : "In-game notifications off"}
            className="relative p-2 rounded-md bg-surface-2 hover:bg-surface-3 text-zinc-300 hover:text-white transition-colors"
          >
            {showNotifications ? (
              <>
                <Bell className="w-4 h-4 text-zinc-200" />
                <span className="absolute top-1.5 right-1.5 w-1.5 h-1.5 rounded-full bg-[#23a55a]" />
              </>
            ) : (
              <BellOff className="w-4 h-4 text-zinc-500" />
            )}
          </button>
        </div>
      </header>

      {/* Auto-generated Game / App + Tag Filter Bar (clean underline tabs, zero pill spam) */}
      {(gameCounts.length > 0 || allTags.length > 0) && (
        <div className="px-7 border-b border-white/[0.06] flex items-center gap-5 overflow-x-auto shrink-0">
          <button
            type="button"
            onClick={() => {
              setSelectedGame("All");
              setSelectedType("all");
              setSelectedTag(null);
            }}
            className={`py-2.5 text-xs font-medium whitespace-nowrap flex items-center gap-1.5 border-b-2 transition-colors ${
              selectedGame === "All" &&
              selectedType === "all" &&
              selectedTag === null
                ? "border-accent text-white font-semibold"
                : "border-transparent text-zinc-400 hover:text-zinc-100"
            }`}
          >
            All Games
            <span className="text-[11px] text-zinc-500 font-mono tabular-nums">{baseClips.length}</span>
          </button>

          {gameCounts.map(([game, count]) => {
            const active = selectedGame === game;
            return (
              <button
                key={game}
                type="button"
                onClick={() => setSelectedGame(active ? "All" : game)}
                onContextMenu={(e) => {
                  e.preventDefault();
                  setGameMenu({ x: e.clientX, y: e.clientY, game });
                }}
                title={`Right-click for bulk ${game} actions`}
                className={`py-2.5 text-xs font-medium whitespace-nowrap flex items-center gap-1.5 border-b-2 transition-colors ${
                  active
                    ? "border-accent text-white font-semibold"
                    : "border-transparent text-zinc-400 hover:text-zinc-100"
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
                <span className="text-[11px] text-zinc-500 font-mono tabular-nums">{count}</span>
              </button>
            );
          })}

          {allTags.length > 0 && (
            <>
              <div className="w-px h-4 bg-zinc-800 mx-1 shrink-0" />
              {allTags.map(([tag, count]) => {
                const active = selectedTag === tag;
                return (
                  <button
                    key={`tag-${tag}`}
                    type="button"
                    onClick={() => setSelectedTag(active ? null : tag)}
                    className={`px-2.5 py-1.5 rounded-full text-xs font-medium whitespace-nowrap flex items-center gap-1 transition-all ${
                      active
                        ? "bg-sky-500/20 text-sky-300 border border-sky-500/45 font-semibold"
                        : "bg-surface-1 text-zinc-400 hover:text-zinc-100 border border-zinc-800 hover:border-zinc-700"
                    }`}
                  >
                    <Tag className="w-3 h-3 opacity-75" />
                    {tag}
                    <span className="text-[10px] opacity-70">{count}</span>
                  </button>
                );
              })}
            </>
          )}
        </div>
      )}

      {/* Multi-Select Action Banner */}
      {selectMode && (
        <div className="px-7 py-3 bg-accent/[0.08] border-b border-accent/25 flex items-center justify-between gap-4 shrink-0 flex-wrap">
          <div className="flex items-center gap-3 text-xs text-zinc-200">
            <span>
              <strong className="text-white">{selectedIds.length}</strong>{" "}
              selected
              {selectedIds.length > 0 && (
                <span className="text-zinc-400">
                  {" "}
                  ({formatBytes(selectedBytes)})
                </span>
              )}
            </span>
            <button
              type="button"
              onClick={() =>
                setSelectedIds(
                  selectedIds.length === filtered.length
                    ? []
                    : filtered.map((c) => c.id)
                )
              }
              className="text-accent hover:underline font-semibold"
            >
              {selectedIds.length === filtered.length && filtered.length > 0
                ? "Clear Selection"
                : "Select All"}
            </button>
          </div>

          <div className="flex items-center gap-2">
            <button
              type="button"
              disabled={selectedIds.length === 0 || bulkBusy !== null}
              onClick={async () => {
                setBulkBusy("fav");
                try {
                  await onBulkFavoriteClips(selectedIds, true);
                  setSelectMode(false);
                  setSelectedIds([]);
                } finally {
                  setBulkBusy(null);
                }
              }}
              className="px-3 py-1.5 rounded-xl bg-surface-1 hover:bg-surface-2 border border-zinc-700 disabled:opacity-40 text-xs font-semibold text-amber-300 flex items-center gap-1.5 transition-colors"
            >
              <Star className="w-3.5 h-3.5" />
              Favorite
            </button>

            {onOpenInClippyCut && (
              <button
                type="button"
                disabled={selectedIds.length === 0 || bulkBusy !== null}
                onClick={() => {
                  const chosen = selectedIds
                    .map((id) => clips.find((c) => c.id === id))
                    .filter((c): c is ClipRecord => Boolean(c));
                  if (chosen.length > 0) {
                    setSelectMode(false);
                    setSelectedIds([]);
                    onOpenInClippyCut(chosen);
                  }
                }}
                className="px-3 py-1.5 rounded-xl bg-surface-1 hover:bg-surface-2 border border-accent/40 disabled:opacity-40 text-xs font-semibold text-violet-200 flex items-center gap-1.5 transition-colors"
              >
                <Layers className="w-3.5 h-3.5 text-accent" />
                Video Editor
              </button>
            )}

            <button
              type="button"
              disabled={selectedIds.length < 2 || bulkBusy !== null}
              onClick={async () => {
                setBulkBusy("stitch");
                try {
                  await onStitchClips(selectedIds);
                  setSelectMode(false);
                  setSelectedIds([]);
                } finally {
                  setBulkBusy(null);
                }
              }}
              className="px-3.5 py-1.5 rounded-xl bg-accent hover:bg-accent-hover disabled:opacity-40 text-white text-xs font-semibold flex items-center gap-1.5 transition-colors"
            >
              {bulkBusy === "stitch" ? (
                <Loader2 className="w-3.5 h-3.5 animate-spin" />
              ) : (
                <Layers className="w-3.5 h-3.5" />
              )}
              {bulkBusy === "stitch"
                ? "Stitching..."
                : `Stitch (${selectedIds.length})`}
            </button>

            <button
              type="button"
              disabled={selectedIds.length === 0 || bulkBusy !== null}
              onClick={() => setConfirmBulkDelete(true)}
              className="px-3 py-1.5 rounded-xl bg-rose-600/90 hover:bg-rose-500 disabled:opacity-40 text-white text-xs font-semibold flex items-center gap-1.5 transition-colors"
            >
              {bulkBusy === "delete" ? (
                <Loader2 className="w-3.5 h-3.5 animate-spin" />
              ) : (
                <Trash2 className="w-3.5 h-3.5" />
              )}
              Delete
            </button>
          </div>
        </div>
      )}

      {/* Grid / Session-Grouped Grid */}
      <div
        ref={scrollContainerRef}
        onScroll={(e) => {
          if (activeRef.current) {
            savedScrollTopRef.current = e.currentTarget.scrollTop;
          }
        }}
        className="flex-1 overflow-y-auto p-7"
      >
        {filtered.length === 0 ? (
          <div className="h-full flex flex-col items-center justify-center text-center max-w-md mx-auto">
            <div className="w-16 h-16 rounded-2xl bg-surface-1 border border-zinc-800 flex items-center justify-center mb-4">
              <Film className="w-7 h-7 text-zinc-600" />
            </div>
            <h2 className="font-brand-black text-xl text-white">
              {onlyFavorites ? "No favorite clips yet" : "No clips found"}
            </h2>
            <p className="text-sm text-zinc-400 mt-1.5 leading-relaxed">
              {onlyFavorites ? (
                "Star your best moments to keep them safe from automatic cleanup."
              ) : query.trim() || selectedTag || selectedGame !== "All" ? (
                "Try clearing your search or game/tag filters."
              ) : (
                <>
                  Jump into a game and press {formatKeybindLabel(saveHotkey)} anytime to save a clip.
                  <br />
                  Clippy detects your game automatically.
                </>
              )}
            </p>
          </div>
        ) : (
          (() => {
            const renderCard = (clip: ClipRecord) => {
              const isRenaming = renamingId === clip.id;
              const selectOrder = selectedIds.indexOf(clip.id);
              const isSelected = selectOrder >= 0;
              const fullTimestamp = new Date(clip.created_at).toLocaleString();
              const relativeTime = formatRelativeTime(clip.created_at, nowMs);

              return (
                <div
                  key={clip.id}
                  onClick={() => {
                    if (isRenaming) return;
                    if (selectMode) {
                      setSelectedIds((prev) =>
                        prev.includes(clip.id)
                          ? prev.filter((id) => id !== clip.id)
                          : [...prev, clip.id]
                      );
                    } else {
                      onOpenClip(clip, filtered);
                    }
                  }}
                  onContextMenu={(e) => {
                    e.preventDefault();
                    setMenu({ x: e.clientX, y: e.clientY, clip });
                  }}
                  role="button"
                  tabIndex={0}
                  aria-label={`Open clip ${clip.title}`}
                  onKeyDown={(e) => {
                    if (isRenaming) return;
                    if (e.target !== e.currentTarget) return;
                    if (e.key === "Enter" || e.key === " ") {
                      e.preventDefault();
                      if (selectMode) {
                        setSelectedIds((prev) =>
                          prev.includes(clip.id)
                            ? prev.filter((id) => id !== clip.id)
                            : [...prev, clip.id]
                        );
                      } else {
                        onOpenClip(clip, filtered);
                      }
                    }
                  }}
                  className={`group rounded-lg bg-surface-2 hover:bg-surface-3/90 border border-white/[0.06] overflow-hidden cursor-pointer transition-colors ${
                    isSelected ? "ring-2 ring-accent" : ""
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

                    {!selectMode && (
                      <div className="absolute inset-0 flex items-center justify-center opacity-0 group-hover:opacity-100 transition-opacity duration-150">
                        <div className="w-11 h-11 rounded-full bg-black/75 text-white flex items-center justify-center">
                          <Play className="w-4 h-4 fill-white ml-0.5" />
                        </div>
                      </div>
                    )}

                    <div className="absolute top-2.5 left-2.5 flex items-center gap-1.5">
                      {selectMode && (
                        <span
                          className={`w-6 h-6 rounded-full text-xs font-bold flex items-center justify-center shadow-lg border transition-colors ${
                            isSelected
                              ? "bg-accent border-accent text-white"
                              : "bg-black/60 border-white/30 text-transparent"
                          }`}
                        >
                          {isSelected ? selectOrder + 1 : <Check className="w-3 h-3" />}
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
                      {clip.clip_type === "recording" && (
                        <span className="px-2 py-0.5 rounded-md bg-rose-600/90 backdrop-blur text-[11px] font-bold text-white flex items-center gap-1.5 shadow-sm">
                          <span className="w-1.5 h-1.5 rounded-full bg-white" />
                          Recording
                        </span>
                      )}
                      {clip.clip_type === "event" && (
                        <span className="px-2 py-0.5 rounded-md bg-violet-600/90 backdrop-blur text-[11px] font-bold text-white flex items-center gap-1 shadow-sm">
                          <Zap className="w-3 h-3 fill-white shrink-0" />
                          Game Event
                        </span>
                      )}
                      {clip.clip_type === "montage" && (
                        <span className="px-2 py-0.5 rounded-md bg-sky-500/85 backdrop-blur text-[11px] font-bold text-white shadow-sm">
                          Montage
                        </span>
                      )}
                      {(clip.bookmarks ?? []).length > 0 && (
                        <span
                          title={`${clip.bookmarks.length} ${clip.bookmarks.length === 1 ? "bookmark" : "bookmarks"}`}
                          className="px-1.5 py-0.5 rounded-md bg-black/75 backdrop-blur text-[11px] font-semibold text-amber-300 flex items-center gap-1"
                        >
                          <Bookmark className="w-3 h-3 fill-amber-300" />
                          {clip.bookmarks.length}
                        </span>
                      )}
                    </div>

                    <button
                      type="button"
                      aria-label={clip.favorite ? "Remove from Favorites" : "Add to Favorites"}
                      onClick={(e) => {
                        e.stopPropagation();
                        onToggleFavorite(clip);
                      }}
                      className={`absolute top-2.5 right-2.5 p-1.5 rounded-lg backdrop-blur transition-colors ${
                        clip.favorite
                          ? "bg-amber-400/20 text-amber-400"
                          : "bg-black/50 text-zinc-300 opacity-0 group-hover:opacity-100 group-focus-within:opacity-100 focus-visible:opacity-100 hover:text-amber-400"
                      }`}
                    >
                      <Star
                        className={`w-3.5 h-3.5 ${clip.favorite ? "fill-amber-400" : ""}`}
                      />
                    </button>

                    <div className="absolute bottom-2.5 left-2.5 right-2.5 flex items-center justify-between text-xs text-zinc-200 tabular-nums">
                      <span className="px-2 py-0.5 rounded-md bg-black/70 backdrop-blur-sm font-medium">
                        {clip.height}p{clip.fps} ·{" "}
                        {formatBytes(clip.file_size_bytes)}
                      </span>
                      <span className="px-2 py-0.5 rounded-md bg-black/80 backdrop-blur-sm border border-white/10 font-semibold text-white flex items-center gap-1 shadow-sm">
                        <Clock className="w-3 h-3 text-accent shrink-0" />
                        {formatDuration(
                          (() => {
                            const start = Math.max(0, clip.edits?.trim_start ?? 0);
                            const end = Math.min(
                              clip.duration_secs,
                              clip.edits?.trim_end ?? clip.duration_secs
                            );
                            const cuts = (clip.edits?.cut_ranges ?? []).reduce(
                              (sum, c) =>
                                sum +
                                Math.max(
                                  0,
                                  Math.min(end, c.end) - Math.max(start, c.start)
                                ),
                              0
                            );
                            return Math.max(0.5, end - start - cuts);
                          })()
                        )}
                      </span>
                    </div>
                  </div>

                  {/* Card footer */}
                  <div className="px-3.5 py-2.5 space-y-1">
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
                      <div
                        title={clip.title}
                        className="text-sm font-semibold text-zinc-100 truncate"
                      >
                        {clip.title}
                      </div>
                    )}

                    {clip.clip_type === "event" &&
                      (() => {
                        const summary = formatEventSummary(clip);
                        if (!summary) return null;
                        const allNotes = (clip.edits?.bookmark_entries ?? [])
                          .map((b) => b.note?.trim())
                          .filter((n): n is string => Boolean(n));
                        return (
                          <div
                            title={allNotes.length > 1 ? allNotes.join("\n") : summary}
                            className="text-[11px] text-violet-300/85 truncate"
                          >
                            {summary}
                          </div>
                        );
                      })()}

                    <div className="flex items-center justify-between gap-2">
                      <div
                        title={fullTimestamp}
                        className="text-xs text-zinc-500 cursor-default truncate"
                      >
                        {relativeTime}
                      </div>

                      <div
                        className="flex items-center gap-1 shrink-0 -mr-1"
                        onClick={(e) => e.stopPropagation()}
                      >
                        <button
                          type="button"
                          disabled={copyingClipId !== null}
                          aria-label={
                            clipHasSavedEdits(clip)
                              ? `Copy edited clip ${clip.title}`
                              : `Copy clip ${clip.title}`
                          }
                          title={
                            clipHasSavedEdits(clip)
                              ? "Copy trimmed / edited clip (right-click for Discord 10 MB or raw file)"
                              : "Copy clip file (right-click for Discord 10 MB / 25 MB)"
                          }
                          onClick={() => void handleCopyClip(clip)}
                          className="p-1.5 rounded-lg text-zinc-400 hover:text-white hover:bg-surface-2 disabled:opacity-50 transition-colors"
                        >
                          {copyingClipId === clip.id ? (
                            <Loader2 className="w-3.5 h-3.5 animate-spin text-accent" />
                          ) : (
                            <Copy className="w-3.5 h-3.5" />
                          )}
                        </button>
                        <button
                          type="button"
                          aria-label={`Delete clip ${clip.title}`}
                          title="Delete clip"
                          onClick={() => onDeleteClip(clip)}
                          className="p-1.5 rounded-lg text-zinc-400 hover:text-rose-400 hover:bg-rose-500/10 transition-colors"
                        >
                          <Trash2 className="w-3.5 h-3.5" />
                        </button>
                      </div>
                    </div>

                    {(clip.tags ?? []).length > 0 && (
                      <div
                        className="flex flex-wrap gap-1 pt-0.5"
                        onClick={(e) => e.stopPropagation()}
                      >
                        {clip.tags.slice(0, 4).map((t) => (
                          <button
                            key={t}
                            type="button"
                            onClick={() =>
                              setSelectedTag((cur) => (cur === t ? null : t))
                            }
                            className="px-1.5 py-0.5 rounded-md bg-surface-2 hover:bg-accent/20 text-[10px] font-medium text-zinc-300 hover:text-accent transition-colors"
                          >
                            #{t}
                          </button>
                        ))}
                      </div>
                    )}
                  </div>
                </div>
              );
            };

            if (showSessions && sessions.length > 0) {
              return (
                <div className="space-y-7">
                  {sessions.map((session) => (
                    <section key={session.id} className="space-y-3.5">
                      <div className="flex items-center gap-3">
                        <div className="flex items-center gap-2 shrink-0">
                          {gameIcons[session.gameName] ? (
                            <img
                              src={gameIcons[session.gameName]}
                              alt=""
                              className="w-4 h-4 rounded-[4px] object-contain shrink-0"
                            />
                          ) : (
                            <Gamepad2 className="w-3.5 h-3.5 text-zinc-500 shrink-0" />
                          )}
                          <span className="text-xs font-semibold text-zinc-200">
                            {session.gameName}
                          </span>
                          <span className="text-xs text-zinc-600">·</span>
                          <span
                            title={new Date(session.startedAt).toLocaleString()}
                            className="text-xs text-zinc-400"
                          >
                            {formatSessionWhen(session.startedAt, nowMs)}
                          </span>
                          <span className="px-2 py-0.5 rounded-full bg-surface-1 border border-zinc-800 text-[10px] font-semibold text-zinc-400 tabular-nums">
                            {session.clips.length}{" "}
                            {session.clips.length === 1 ? "clip" : "clips"}
                          </span>
                        </div>
                        <div className="h-px flex-1 bg-gradient-to-r from-zinc-800/90 via-zinc-800/40 to-transparent" />
                      </div>

                      <div className="grid grid-cols-1 md:grid-cols-2 xl:grid-cols-3 2xl:grid-cols-4 gap-5">
                        {session.clips.map(renderCard)}
                      </div>
                    </section>
                  ))}
                </div>
              );
            }

            return (
              <div className="grid grid-cols-1 md:grid-cols-2 xl:grid-cols-3 2xl:grid-cols-4 gap-5">
                {filtered.map(renderCard)}
              </div>
            );
          })()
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

      {gameMenu && (
        <ContextMenu
          x={gameMenu.x}
          y={gameMenu.y}
          items={buildGameMenuItems(gameMenu.game)}
          onClose={() => setGameMenu(null)}
        />
      )}

      <ConfirmModal
        open={pendingGameDelete !== null}
        title={pendingGameDelete?.title ?? ""}
        description={pendingGameDelete?.description ?? ""}
        confirmLabel="Delete Clips"
        danger
        onCancel={() => setPendingGameDelete(null)}
        onConfirm={async () => {
          if (!pendingGameDelete) return;
          const target = pendingGameDelete;
          setPendingGameDelete(null);
          await onBulkDeleteClips(target.ids);
          if (selectedGame === target.game) {
            setSelectedGame("All");
          }
        }}
      />

      {/* Quick Edit Tags Modal */}
      {tagModalClip && (
        <div
          onClick={() => setTagModalClip(null)}
          className="fixed inset-0 z-50 bg-black/70 backdrop-blur-sm flex items-center justify-center p-4"
        >
          <div
            onClick={(e) => e.stopPropagation()}
            className="w-full max-w-md rounded-2xl bg-surface-1 border border-zinc-800 shadow-2xl p-5 space-y-4"
          >
            <div className="flex items-center justify-between gap-2">
              <div className="min-w-0">
                <h3 className="font-brand-black text-base text-white">
                  Edit Clip Tags
                </h3>
                <p className="text-xs text-zinc-400 truncate mt-0.5">
                  {tagModalClip.title}
                </p>
              </div>
              <button
                type="button"
                onClick={() => setTagModalClip(null)}
                className="p-1.5 rounded-lg text-zinc-500 hover:text-zinc-200 hover:bg-surface-2"
              >
                <X className="w-4 h-4" />
              </button>
            </div>

            <div className="flex flex-wrap gap-1.5 min-h-[28px]">
              {tagDraftList.length === 0 ? (
                <span className="text-xs text-zinc-500">
                  No tags yet. Add tags like clutch, funny, ace, or montage.
                </span>
              ) : (
                tagDraftList.map((tag) => (
                  <span
                    key={tag}
                    className="inline-flex items-center gap-1.5 px-2.5 py-1 rounded-lg bg-accent/15 border border-accent/35 text-xs font-medium text-accent"
                  >
                    #{tag}
                    <button
                      type="button"
                      onClick={() =>
                        setTagDraftList((prev) => prev.filter((x) => x !== tag))
                      }
                      className="hover:text-white"
                    >
                      <X className="w-3 h-3" />
                    </button>
                  </span>
                ))
              )}
            </div>

            <div className="flex gap-2">
              <input
                type="text"
                autoFocus
                value={tagDraftInput}
                onChange={(e) => setTagDraftInput(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter") {
                    e.preventDefault();
                    addDraftTag();
                  }
                }}
                placeholder="Type a tag and press Enter..."
                className="flex-1 bg-surface-0 border border-zinc-800 rounded-xl px-3 py-2 text-xs text-zinc-100 focus:outline-none focus:border-accent"
              />
              <button
                type="button"
                onClick={addDraftTag}
                className="px-3 py-2 rounded-xl bg-surface-2 hover:bg-surface-3 border border-zinc-700 text-xs font-semibold text-white flex items-center gap-1"
              >
                <Plus className="w-3.5 h-3.5" /> Add
              </button>
            </div>

            <div className="flex justify-end gap-2 pt-1">
              <button
                type="button"
                onClick={() => setTagModalClip(null)}
                className="px-4 py-2 rounded-xl bg-surface-2 hover:bg-surface-3 text-xs font-semibold text-zinc-200"
              >
                Cancel
              </button>
              <button
                type="button"
                onClick={async () => {
                  const target = tagModalClip;
                  const finalTags = tagDraftInput.trim()
                    ? [...tagDraftList, tagDraftInput.trim()]
                    : tagDraftList;
                  setTagModalClip(null);
                  await onUpdateTags(target, finalTags);
                }}
                className="px-4 py-2 rounded-xl bg-accent hover:bg-accent-hover text-xs font-semibold text-white"
              >
                Save Tags
              </button>
            </div>
          </div>
        </div>
      )}

      <ConfirmModal
        open={confirmBulkDelete}
        title={`Delete ${selectedIds.length} ${selectedIds.length === 1 ? "clip" : "clips"}?`}
        description={`This will permanently remove ${selectedIds.length} selected ${selectedIds.length === 1 ? "clip" : "clips"} (${formatBytes(selectedBytes)}) from your computer.`}
        confirmLabel={`Delete ${selectedIds.length} ${selectedIds.length === 1 ? "Clip" : "Clips"}`}
        danger
        onCancel={() => setConfirmBulkDelete(false)}
        onConfirm={async () => {
          const ids = [...selectedIds];
          setConfirmBulkDelete(false);
          setBulkBusy("delete");
          try {
            await onBulkDeleteClips(ids);
            setSelectMode(false);
            setSelectedIds([]);
          } finally {
            setBulkBusy(null);
          }
        }}
      />

      {/* Keep unused icon ref clean */}
      <span className="hidden">
        <ArrowUpDown />
      </span>
    </div>
  );
}
