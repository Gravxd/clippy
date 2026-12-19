import { memo, useCallback, useMemo, useRef, useState } from "react";
import {
  Captions,
  Check,
  CheckSquare,
  Film,
  Image as ImageIcon,
  Layers,
  Loader2,
  Music,
  Plus,
  Search,
  Sparkles,
  Square,
  Star,
  Type,
  Upload,
  Wand2,
} from "lucide-react";
import type {
  ClipRecord,
  LocalMediaProbe,
  ProjectAspect,
  SubtitleStyle,
  TimelineClip,
  TransitionKind,
  WhisperStatus,
} from "../../types";
import { api, formatDuration } from "../../api";
import { Select } from "../Select";
import { ToggleSwitch } from "../ToggleSwitch";
import { DEFAULT_SUBTITLE_STYLE } from "../SubtitlePanel";
import type { SafeZonePlatform } from "./SafeZoneOverlay";
import { ASPECT_PRESETS, TRANSITION_OPTIONS } from "./timelineMath";

export type BinTab = "media" | "transitions" | "text" | "captions" | "format";

export interface TextPresetItem {
  label: string;
  text: string;
  size: number;
  color: string;
  bg: boolean;
  y: number;
}

export const TEXT_PRESETS: TextPresetItem[] = [
  { label: "Impact Title", text: "CLUTCH MOMENT", size: 68, color: "#FFFFFF", bg: false, y: 0.22 },
  { label: "Kill Badge", text: "3K HEADSHOT", size: 46, color: "#FACC15", bg: true, y: 0.14 },
  { label: "Lower Third", text: "@yourhandle", size: 40, color: "#FFFFFF", bg: true, y: 0.72 },
  { label: "Reaction Callout", text: "WAIT FOR IT...", size: 54, color: "#A78BFA", bg: true, y: 0.5 },
  { label: "Clean Caption", text: "Watch this play", size: 44, color: "#FFFFFF", bg: true, y: 0.68 },
];

const CAPTION_HIGHLIGHT_SWATCHES = [
  { label: "Yellow", hex: "#FACC15" },
  { label: "Purple", hex: "#8B6CFF" },
  { label: "Cyan", hex: "#22D3EE" },
  { label: "Emerald", hex: "#34D399" },
  { label: "Coral", hex: "#FB7185" },
  { label: "White", hex: "#FFFFFF" },
];

interface MediaBinProps {
  clips: ClipRecord[];
  gameIcons: Record<string, string>;
  importedAssets: LocalMediaProbe[];
  timelineClips: TimelineClip[];
  selectedClipId: string | null;
  aspect: ProjectAspect;
  fps: number;
  safeZone: SafeZonePlatform;
  whisperStatus: WhisperStatus | null;
  captionBusy: boolean;
  onAddClip: (clip: ClipRecord) => void;
  onAddClipsBulk: (clips: ClipRecord[]) => void;
  onImportAssets: () => void;
  onAddImportedAsset: (asset: LocalMediaProbe) => void;
  onApplyTransition: (targetClipId: string, kind: TransitionKind) => void;
  onAddTextPreset: (preset: TextPresetItem) => void;
  onChangeAspect: (aspect: ProjectAspect) => void;
  onChangeFps: (fps: number) => void;
  onChangeSafeZone: (zone: SafeZonePlatform) => void;
  onGenerateCaptionsForSelected: () => void;
  onUpdateProjectSubtitleStyle: (patch: Partial<SubtitleStyle>) => void;
  onClearSelectedCaptions: () => void;
}

const CARD_ROW_HEIGHT = 128; // 2-column card row height in px for virtualization
const OVERSCAN_ROWS = 4;

export const MediaBin = memo(function MediaBin({
  clips,
  gameIcons,
  importedAssets,
  timelineClips,
  selectedClipId,
  aspect,
  fps,
  safeZone,
  whisperStatus,
  captionBusy,
  onAddClip,
  onAddClipsBulk,
  onImportAssets,
  onAddImportedAsset,
  onApplyTransition,
  onAddTextPreset,
  onChangeAspect,
  onChangeFps,
  onChangeSafeZone,
  onGenerateCaptionsForSelected,
  onUpdateProjectSubtitleStyle,
  onClearSelectedCaptions,
}: MediaBinProps) {
  const [binTab, setBinTab] = useState<BinTab>("media");
  const [mediaSubTab, setMediaSubTab] = useState<"clips" | "imported">("clips");
  const [search, setSearch] = useState("");
  const [gameFilter, setGameFilter] = useState("all");
  const [favOnly, setFavOnly] = useState(false);
  const [sortBy, setSortBy] = useState<"newest" | "longest" | "game">("newest");
  const [checkedIds, setCheckedIds] = useState<Set<string>>(() => new Set());

  // Virtual scroll state for large clip libraries
  const listRef = useRef<HTMLDivElement>(null);
  const [scrollTop, setScrollTop] = useState(0);
  const [viewportHeight, setViewportHeight] = useState(520);

  const onListScroll = useCallback(() => {
    const el = listRef.current;
    if (!el) return;
    setScrollTop(el.scrollTop);
    if (el.clientHeight > 0 && el.clientHeight !== viewportHeight) {
      setViewportHeight(el.clientHeight);
    }
  }, [viewportHeight]);

  const usedSourceIds = useMemo(() => {
    const s = new Set<string>();
    for (const c of timelineClips) {
      if (c.source_clip_id) s.add(c.source_clip_id);
    }
    return s;
  }, [timelineClips]);

  const gameOptions = useMemo(() => {
    const counts = new Map<string, number>();
    for (const c of clips) {
      const g = c.game_name || "Unknown";
      counts.set(g, (counts.get(g) ?? 0) + 1);
    }
    const sorted = Array.from(counts.entries()).sort((a, b) => b[1] - a[1]);
    return [
      { value: "all", label: `All Games (${clips.length})` },
      ...sorted.map(([g, n]) => ({ value: g, label: `${g} (${n})` })),
    ];
  }, [clips]);

  const filteredClips = useMemo(() => {
    const q = search.trim().toLowerCase();
    let list = clips.filter((c) => {
      if (favOnly && !c.favorite) return false;
      if (gameFilter !== "all" && (c.game_name || "Unknown") !== gameFilter) return false;
      if (!q) return true;
      return (
        c.title.toLowerCase().includes(q) ||
        c.game_name.toLowerCase().includes(q) ||
        c.tags.some((t) => t.toLowerCase().includes(q))
      );
    });
    if (sortBy === "longest") {
      list = [...list].sort((a, b) => b.duration_secs - a.duration_secs);
    } else if (sortBy === "game") {
      list = [...list].sort((a, b) => a.game_name.localeCompare(b.game_name));
    }
    return list;
  }, [clips, favOnly, gameFilter, search, sortBy]);

  // Virtualized rows (2 cards per row)
  const totalRows = Math.ceil(filteredClips.length / 2);
  const startRow = Math.max(0, Math.floor(scrollTop / CARD_ROW_HEIGHT) - OVERSCAN_ROWS);
  const visibleRowCount = Math.ceil(viewportHeight / CARD_ROW_HEIGHT) + OVERSCAN_ROWS * 2;
  const endRow = Math.min(totalRows, startRow + visibleRowCount);

  const toggleCheck = (id: string) => {
    setCheckedIds((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  };

  const handleBulkAdd = () => {
    const picked = clips.filter((c) => checkedIds.has(c.id));
    if (picked.length > 0) {
      onAddClipsBulk(picked);
      setCheckedIds(new Set());
    }
  };

  // Determine which cut a transition click applies to
  const transitionTarget = useMemo(() => {
    if (timelineClips.length < 2) return null;
    const selIdx = timelineClips.findIndex((c) => c.id === selectedClipId);
    if (selIdx >= 1) {
      return {
        clip: timelineClips[selIdx],
        label: `Cut ${selIdx} → ${selIdx + 1} (${timelineClips[selIdx].label})`,
      };
    }
    if (selIdx === 0) {
      return {
        clip: timelineClips[1],
        label: `Cut 1 → 2 (${timelineClips[1].label})`,
      };
    }
    const lastIdx = timelineClips.length - 1;
    return {
      clip: timelineClips[lastIdx],
      label: `Cut ${lastIdx} → ${lastIdx + 1} (${timelineClips[lastIdx].label})`,
    };
  }, [timelineClips, selectedClipId]);

  const selectedClip = useMemo(
    () => timelineClips.find((c) => c.id === selectedClipId) ?? timelineClips[0] ?? null,
    [timelineClips, selectedClipId]
  );

  const activeCaptionStyle: SubtitleStyle = useMemo(() => {
    for (const c of timelineClips) {
      if (c.subtitles?.style) return c.subtitles.style;
    }
    return DEFAULT_SUBTITLE_STYLE;
  }, [timelineClips]);

  const totalCaptionWords = useMemo(
    () => timelineClips.reduce((acc, c) => acc + (c.subtitles?.words?.length ?? 0), 0),
    [timelineClips]
  );

  const navTabs: { id: BinTab; label: string; icon: typeof Film }[] = [
    { id: "media", label: "Media", icon: Film },
    { id: "transitions", label: "FX", icon: Wand2 },
    { id: "text", label: "Text", icon: Type },
    { id: "captions", label: "Captions", icon: Captions },
    { id: "format", label: "Format", icon: Layers },
  ];

  return (
    <aside className="w-[300px] shrink-0 border-r border-white/[0.06] bg-[#131419] flex flex-col overflow-hidden">
      {/* Category strip */}
      <div className="grid grid-cols-5 border-b border-white/[0.06] bg-[#101116] p-1 gap-0.5 shrink-0">
        {navTabs.map((t) => {
          const Icon = t.icon;
          const active = binTab === t.id;
          return (
            <button
              key={t.id}
              type="button"
              onClick={() => setBinTab(t.id)}
              className={`flex flex-col items-center justify-center gap-0.5 py-1.5 rounded-md text-[10px] font-medium transition-colors ${
                active
                  ? "bg-accent/20 text-accent"
                  : "text-zinc-500 hover:text-zinc-200 hover:bg-white/[0.04]"
              }`}
            >
              <Icon className="w-3.5 h-3.5" />
              <span>{t.label}</span>
            </button>
          );
        })}
      </div>

      {/* MEDIA TAB */}
      {binTab === "media" && (
        <div className="flex-1 flex flex-col min-h-0">
          <div className="px-2.5 pt-2.5 pb-2 space-y-2 border-b border-white/[0.05] shrink-0">
            <div className="flex items-center gap-1 p-0.5 rounded-lg bg-[#0d0e12] border border-white/[0.06]">
              <button
                type="button"
                onClick={() => setMediaSubTab("clips")}
                className={`flex-1 py-1 rounded-md text-[11px] font-medium transition-colors ${
                  mediaSubTab === "clips"
                    ? "bg-white/[0.09] text-white"
                    : "text-zinc-400 hover:text-zinc-200"
                }`}
              >
                Your Clips ({clips.length})
              </button>
              <button
                type="button"
                onClick={() => setMediaSubTab("imported")}
                className={`flex-1 py-1 rounded-md text-[11px] font-medium transition-colors ${
                  mediaSubTab === "imported"
                    ? "bg-white/[0.09] text-white"
                    : "text-zinc-400 hover:text-zinc-200"
                }`}
              >
                Imported ({importedAssets.length})
              </button>
            </div>

            {mediaSubTab === "clips" && (
              <>
                <div className="relative">
                  <Search className="w-3.5 h-3.5 text-zinc-500 absolute left-2.5 top-1/2 -translate-y-1/2 pointer-events-none" />
                  <input
                    value={search}
                    onChange={(e) => setSearch(e.target.value)}
                    placeholder="Search clips or games..."
                    className="w-full h-7 pl-8 pr-2.5 rounded-lg bg-[#0d0e12] border border-white/[0.07] text-xs text-zinc-200 placeholder:text-zinc-500 focus:outline-none focus:border-accent/50"
                  />
                </div>
                <div className="flex items-center gap-1.5">
                  <div className="flex-1 min-w-0">
                    <Select
                      compact
                      value={gameFilter}
                      onChange={setGameFilter}
                      options={gameOptions}
                      ariaLabel="Filter clips by game"
                    />
                  </div>
                  <div className="w-[86px] shrink-0">
                    <Select
                      compact
                      value={sortBy}
                      onChange={(v) => setSortBy(v as "newest" | "longest" | "game")}
                      options={[
                        { value: "newest", label: "Newest" },
                        { value: "longest", label: "Longest" },
                        { value: "game", label: "Game" },
                      ]}
                      ariaLabel="Sort clips"
                    />
                  </div>
                  <button
                    type="button"
                    onClick={() => setFavOnly((v) => !v)}
                    title="Show favorites only"
                    className={`h-7 w-7 shrink-0 rounded-lg border flex items-center justify-center transition-colors ${
                      favOnly
                        ? "bg-amber-500/15 border-amber-400/40 text-amber-300"
                        : "bg-[#0d0e12] border-white/[0.07] text-zinc-400 hover:text-zinc-200"
                    }`}
                  >
                    <Star className={`w-3.5 h-3.5 ${favOnly ? "fill-amber-300" : ""}`} />
                  </button>
                </div>
              </>
            )}
          </div>

          {/* Bulk-add bar when checkboxes selected */}
          {mediaSubTab === "clips" && checkedIds.size > 0 && (
            <div className="px-2.5 py-1.5 bg-accent/15 border-b border-accent/25 flex items-center justify-between gap-2 shrink-0">
              <span className="text-[11px] font-medium text-accent">
                {checkedIds.size} selected
              </span>
              <div className="flex items-center gap-1.5">
                <button
                  type="button"
                  onClick={() => setCheckedIds(new Set())}
                  className="text-[10px] text-zinc-400 hover:text-white px-1.5 py-0.5"
                >
                  Clear
                </button>
                <button
                  type="button"
                  onClick={handleBulkAdd}
                  className="h-6 px-2.5 rounded-md bg-accent hover:bg-accent-hover text-white text-[11px] font-semibold flex items-center gap-1"
                >
                  <Plus className="w-3 h-3" />
                  Add {checkedIds.size}
                </button>
              </div>
            </div>
          )}

          {mediaSubTab === "clips" ? (
            <div
              ref={listRef}
              onScroll={onListScroll}
              className="flex-1 overflow-y-auto px-2.5 py-2"
            >
              {filteredClips.length === 0 ? (
                <div className="py-10 text-center text-xs text-zinc-500">
                  No clips match your filter.
                </div>
              ) : (
                <div
                  className="relative"
                  style={{ height: totalRows * CARD_ROW_HEIGHT }}
                >
                  {Array.from({ length: endRow - startRow }, (_, offset) => {
                    const rowIdx = startRow + offset;
                    const pair = filteredClips.slice(rowIdx * 2, rowIdx * 2 + 2);
                    return (
                      <div
                        key={rowIdx}
                        className="absolute left-0 right-0 grid grid-cols-2 gap-2"
                        style={{
                          top: rowIdx * CARD_ROW_HEIGHT,
                          height: CARD_ROW_HEIGHT - 8,
                        }}
                      >
                        {pair.map((c) => {
                          const isChecked = checkedIds.has(c.id);
                          const inTimeline = usedSourceIds.has(c.id);
                          const iconUrl = gameIcons[c.game_name];
                          return (
                            <div
                              key={c.id}
                              className={`group relative text-left rounded-lg overflow-hidden bg-[#191b22] border transition-colors flex flex-col ${
                                isChecked
                                  ? "border-accent/80 bg-accent/10"
                                  : "border-white/[0.06] hover:border-accent/50"
                              }`}
                            >
                              <button
                                type="button"
                                onClick={() => onAddClip(c)}
                                title="Click to add to timeline"
                                className="relative aspect-video w-full bg-black overflow-hidden shrink-0"
                              >
                                {c.thumbnail_path ? (
                                  <img
                                    src={api.mediaUrl(c.thumbnail_path)}
                                    alt={c.title}
                                    loading="lazy"
                                    decoding="async"
                                    className="w-full h-full object-cover group-hover:scale-105 transition-transform duration-200"
                                  />
                                ) : (
                                  <div className="w-full h-full flex items-center justify-center text-zinc-600">
                                    <Film className="w-4 h-4" />
                                  </div>
                                )}
                                <span className="absolute bottom-1 right-1 px-1 py-0.5 rounded bg-black/80 text-[9px] font-mono text-zinc-100">
                                  {formatDuration(c.duration_secs)}
                                </span>
                                {inTimeline && (
                                  <span
                                    title="Already in timeline"
                                    className="absolute bottom-1 left-1 px-1 py-0.5 rounded bg-emerald-500/90 text-[8px] font-bold text-black flex items-center gap-0.5"
                                  >
                                    <Check className="w-2.5 h-2.5" />
                                    IN
                                  </span>
                                )}
                                <span className="absolute inset-0 bg-accent/20 opacity-0 group-hover:opacity-100 transition-opacity flex items-center justify-center">
                                  <span className="w-6 h-6 rounded-full bg-accent text-white flex items-center justify-center shadow">
                                    <Plus className="w-3.5 h-3.5" />
                                  </span>
                                </span>
                              </button>

                              {/* Multi-select checkbox */}
                              <button
                                type="button"
                                onClick={(e) => {
                                  e.stopPropagation();
                                  toggleCheck(c.id);
                                }}
                                title="Select multiple clips"
                                className={`absolute top-1 left-1 p-0.5 rounded bg-black/65 transition-opacity ${
                                  isChecked
                                    ? "opacity-100 text-accent"
                                    : "opacity-0 group-hover:opacity-100 text-zinc-300 hover:text-white"
                                }`}
                              >
                                {isChecked ? (
                                  <CheckSquare className="w-3.5 h-3.5" />
                                ) : (
                                  <Square className="w-3.5 h-3.5" />
                                )}
                              </button>

                              <div className="px-1.5 py-1 flex-1 min-w-0 flex flex-col justify-center">
                                <p className="text-[10.5px] font-medium text-zinc-200 truncate leading-tight">
                                  {c.title}
                                </p>
                                <div className="flex items-center gap-1 mt-0.5 min-w-0">
                                  {iconUrl && (
                                    <img
                                      src={iconUrl}
                                      alt=""
                                      className="w-3 h-3 rounded-sm shrink-0 object-contain"
                                    />
                                  )}
                                  <p className="text-[9.5px] text-zinc-500 truncate">
                                    {c.game_name}
                                  </p>
                                </div>
                              </div>
                            </div>
                          );
                        })}
                      </div>
                    );
                  })}
                </div>
              )}
            </div>
          ) : (
            <div className="flex-1 overflow-y-auto p-2.5 space-y-2">
              <button
                type="button"
                onClick={onImportAssets}
                className="w-full py-3.5 px-3 rounded-xl border border-dashed border-white/[0.14] hover:border-accent/60 hover:bg-accent/[0.06] text-xs text-zinc-300 flex flex-col items-center gap-1.5 transition-colors"
              >
                <Upload className="w-4 h-4 text-accent" />
                <span className="font-medium">Import Videos, Music, SFX or PNGs</span>
                <span className="text-[10px] text-zinc-500">
                  MP4, MKV, MP3, WAV, OGG, PNG, WebP
                </span>
              </button>

              {importedAssets.length === 0 ? (
                <p className="text-[11px] text-zinc-500 text-center py-6">
                  Add music tracks, sound effects, memes, or extra videos to drop onto your timeline.
                </p>
              ) : (
                importedAssets.map((a) => (
                  <button
                    key={a.file_path}
                    type="button"
                    onClick={() => onAddImportedAsset(a)}
                    className="w-full p-2 rounded-lg bg-[#191b22] border border-white/[0.06] hover:border-accent/50 flex items-center gap-2.5 text-left transition-colors"
                  >
                    <div className="w-8 h-8 rounded-md bg-white/[0.05] flex items-center justify-center shrink-0">
                      {a.media_kind === "audio" ? (
                        <Music className="w-4 h-4 text-emerald-400" />
                      ) : a.media_kind === "image" ? (
                        <ImageIcon className="w-4 h-4 text-amber-400" />
                      ) : (
                        <Film className="w-4 h-4 text-accent" />
                      )}
                    </div>
                    <div className="min-w-0 flex-1">
                      <p className="text-xs font-medium text-zinc-200 truncate">{a.label}</p>
                      <p className="text-[10px] text-zinc-500 capitalize">
                        {a.media_kind} · {formatDuration(a.duration_secs)}
                      </p>
                    </div>
                    <Plus className="w-3.5 h-3.5 text-zinc-400 shrink-0" />
                  </button>
                ))
              )}
            </div>
          )}
        </div>
      )}

      {/* TRANSITIONS TAB */}
      {binTab === "transitions" && (
        <div className="flex-1 overflow-y-auto p-3 space-y-3">
          {transitionTarget ? (
            <div className="px-2.5 py-2 rounded-lg bg-accent/10 border border-accent/25 text-[11px] text-zinc-200">
              <span className="text-[10px] uppercase tracking-wider text-accent font-semibold block">
                Applying to
              </span>
              <span className="truncate block font-medium">{transitionTarget.label}</span>
            </div>
          ) : (
            <div className="px-2.5 py-2.5 rounded-lg bg-[#191b22] border border-white/[0.06] text-[11px] text-zinc-400">
              Add at least 2 clips to the timeline (or press <strong className="text-zinc-200">S</strong> to split a clip) to add transitions between cuts.
            </div>
          )}

          {(["Basic", "Motion", "Stylized"] as const).map((group) => (
            <div key={group}>
              <p className="text-[10px] font-semibold uppercase tracking-wider text-zinc-500 mb-1.5">
                {group}
              </p>
              <div className="grid grid-cols-2 gap-1.5">
                {TRANSITION_OPTIONS.filter((tr) => tr.group === group).map((tr) => {
                  const isActive = transitionTarget?.clip.transition_in === tr.id;
                  return (
                    <button
                      key={tr.id}
                      type="button"
                      disabled={!transitionTarget}
                      onClick={() =>
                        transitionTarget && onApplyTransition(transitionTarget.clip.id, tr.id)
                      }
                      className={`px-2.5 py-2 rounded-lg border text-left transition-colors disabled:opacity-40 disabled:cursor-not-allowed ${
                        isActive
                          ? "bg-accent/20 border-accent text-white"
                          : "bg-[#191b22] border-white/[0.06] hover:border-accent/50 text-zinc-200"
                      }`}
                    >
                      <span className="text-[11px] font-medium block truncate">
                        {tr.label}
                      </span>
                    </button>
                  );
                })}
              </div>
            </div>
          ))}
        </div>
      )}

      {/* TEXT TAB */}
      {binTab === "text" && (
        <div className="flex-1 overflow-y-auto p-3 space-y-2">
          <p className="text-[11px] text-zinc-400">
            Adds a title at the playhead. Drag it directly on the video preview to reposition.
          </p>
          {TEXT_PRESETS.map((p) => (
            <button
              key={p.label}
              type="button"
              onClick={() => onAddTextPreset(p)}
              className="w-full p-2.5 rounded-lg bg-[#191b22] border border-white/[0.06] hover:border-accent/50 text-left transition-colors"
            >
              <div className="flex items-center justify-between mb-1">
                <span className="text-[11px] font-semibold text-zinc-300">{p.label}</span>
                <Plus className="w-3.5 h-3.5 text-accent" />
              </div>
              <div
                className="text-sm font-black truncate px-2 py-1 rounded"
                style={{
                  color: p.color,
                  backgroundColor: p.bg ? "rgba(0,0,0,0.65)" : "transparent",
                }}
              >
                {p.text}
              </div>
            </button>
          ))}
        </div>
      )}

      {/* CAPTIONS TAB */}
      {binTab === "captions" && (
        <div className="flex-1 overflow-y-auto p-3 space-y-3">
          <div className="p-2.5 rounded-xl bg-[#191b22] border border-white/[0.06] space-y-2.5">
            <div className="flex items-center justify-between">
              <div className="flex items-center gap-1.5">
                <Sparkles className="w-3.5 h-3.5 text-accent" />
                <span className="text-xs font-semibold text-zinc-100">Auto-Captions</span>
              </div>
              {totalCaptionWords > 0 && (
                <span className="text-[10px] text-emerald-400 font-medium">
                  {totalCaptionWords} words
                </span>
              )}
            </div>
            <p className="text-[11px] text-zinc-400 leading-relaxed">
              Generate word-by-word captions locally on your PC using Whisper. Captions automatically stay synced when you trim or speed up clips.
            </p>
            <button
              type="button"
              disabled={!selectedClip?.source_clip_id || captionBusy}
              onClick={onGenerateCaptionsForSelected}
              className="w-full h-8 rounded-lg bg-accent hover:bg-accent-hover disabled:opacity-50 text-white text-xs font-semibold flex items-center justify-center gap-1.5 transition-colors"
            >
              {captionBusy ? (
                <>
                  <Loader2 className="w-3.5 h-3.5 animate-spin" />
                  Transcribing...
                </>
              ) : (
                <>
                  <Captions className="w-3.5 h-3.5" />
                  {selectedClip?.subtitles?.words?.length
                    ? "Re-generate for Selected Clip"
                    : "Generate for Selected Clip"}
                </>
              )}
            </button>
            {!selectedClip?.source_clip_id && (
              <p className="text-[10px] text-zinc-500">
                Select a Clippy recording on the timeline to transcribe its mic/voice audio.
              </p>
            )}
            {whisperStatus && !whisperStatus.installed && (
              <p className="text-[10px] text-amber-300/90">
                Local Whisper model will be downloaded automatically on first run (~75 MB).
              </p>
            )}
          </div>

          {totalCaptionWords > 0 && (
            <div className="p-2.5 rounded-xl bg-[#191b22] border border-white/[0.06] space-y-3">
              <div className="flex items-center justify-between">
                <span className="text-xs font-medium text-zinc-200">Show Captions</span>
                <ToggleSwitch
                  checked={activeCaptionStyle.enabled}
                  onChange={(enabled) => onUpdateProjectSubtitleStyle({ enabled })}
                  ariaLabel="Toggle captions"
                />
              </div>

              <div className="space-y-1">
                <span className="text-[10px] font-semibold uppercase tracking-wider text-zinc-500">
                  Style Preset
                </span>
                <div className="grid grid-cols-3 gap-1">
                  {(
                    [
                      { id: "capcut_pop", label: "Pop" },
                      { id: "clean_bar", label: "Clean Bar" },
                      { id: "neon_glow", label: "Glow" },
                    ] as const
                  ).map((p) => (
                    <button
                      key={p.id}
                      type="button"
                      onClick={() => onUpdateProjectSubtitleStyle({ preset: p.id })}
                      className={`py-1.5 rounded-md text-[11px] font-medium border transition-colors ${
                        activeCaptionStyle.preset === p.id
                          ? "bg-accent/20 border-accent text-white"
                          : "bg-[#121318] border-white/[0.06] text-zinc-400 hover:text-zinc-200"
                      }`}
                    >
                      {p.label}
                    </button>
                  ))}
                </div>
              </div>

              <div className="space-y-1">
                <span className="text-[10px] font-semibold uppercase tracking-wider text-zinc-500">
                  Highlight Color
                </span>
                <div className="flex items-center gap-1.5">
                  {CAPTION_HIGHLIGHT_SWATCHES.map((sw) => (
                    <button
                      key={sw.hex}
                      type="button"
                      title={sw.label}
                      onClick={() => onUpdateProjectSubtitleStyle({ highlight_color: sw.hex })}
                      className={`w-6 h-6 rounded-full border-2 transition-transform ${
                        activeCaptionStyle.highlight_color.toLowerCase() === sw.hex.toLowerCase()
                          ? "border-white scale-110"
                          : "border-transparent hover:scale-105"
                      }`}
                      style={{ backgroundColor: sw.hex }}
                    />
                  ))}
                </div>
              </div>

              <div className="space-y-1">
                <div className="flex justify-between text-[11px]">
                  <span className="text-zinc-400">Size</span>
                  <span className="text-zinc-200 font-mono">{activeCaptionStyle.font_size}px</span>
                </div>
                <input
                  type="range"
                  min={28}
                  max={72}
                  value={activeCaptionStyle.font_size}
                  onChange={(e) =>
                    onUpdateProjectSubtitleStyle({ font_size: Number(e.target.value) })
                  }
                  className="clippy-slider w-full"
                />
              </div>

              <div className="space-y-1">
                <div className="flex justify-between text-[11px]">
                  <span className="text-zinc-400">Vertical Position</span>
                  <span className="text-zinc-200 font-mono">{activeCaptionStyle.position_y}%</span>
                </div>
                <input
                  type="range"
                  min={15}
                  max={88}
                  value={activeCaptionStyle.position_y}
                  onChange={(e) =>
                    onUpdateProjectSubtitleStyle({ position_y: Number(e.target.value) })
                  }
                  className="clippy-slider w-full"
                />
              </div>

              <div className="flex items-center justify-between">
                <span className="text-xs text-zinc-300">ALL CAPS</span>
                <ToggleSwitch
                  checked={activeCaptionStyle.uppercase}
                  onChange={(uppercase) => onUpdateProjectSubtitleStyle({ uppercase })}
                  ariaLabel="Toggle uppercase captions"
                />
              </div>

              {selectedClip?.subtitles && (
                <button
                  type="button"
                  onClick={onClearSelectedCaptions}
                  className="w-full py-1.5 rounded-lg bg-rose-500/10 hover:bg-rose-500/20 text-rose-300 text-[11px] font-medium transition-colors"
                >
                  Remove Captions from Selected Clip
                </button>
              )}
            </div>
          )}
        </div>
      )}

      {/* FORMAT TAB */}
      {binTab === "format" && (
        <div className="flex-1 overflow-y-auto p-3 space-y-4">
          <div className="space-y-2">
            <p className="text-[10px] font-semibold uppercase tracking-wider text-zinc-500">
              Video Aspect Ratio
            </p>
            <div className="grid grid-cols-2 gap-1.5">
              {ASPECT_PRESETS.map((a) => (
                <button
                  key={a.id}
                  type="button"
                  onClick={() => onChangeAspect(a.id)}
                  className={`p-2.5 rounded-lg border text-left transition-colors ${
                    aspect === a.id
                      ? "bg-accent/15 border-accent text-white"
                      : "bg-[#191b22] border-white/[0.06] text-zinc-300 hover:border-white/20"
                  }`}
                >
                  <div className="text-xs font-bold">{a.label}</div>
                  <div className="text-[10px] text-zinc-400">{a.desc}</div>
                  <div className="text-[9px] font-mono text-zinc-500 mt-0.5">{a.dims}</div>
                </button>
              ))}
            </div>
          </div>

          <div className="space-y-2">
            <p className="text-[10px] font-semibold uppercase tracking-wider text-zinc-500">
              Frame Rate
            </p>
            <div className="grid grid-cols-2 gap-1.5">
              {[60, 30].map((v) => (
                <button
                  key={v}
                  type="button"
                  onClick={() => onChangeFps(v)}
                  className={`py-2 rounded-lg border text-xs font-semibold transition-colors ${
                    fps === v
                      ? "bg-accent/15 border-accent text-white"
                      : "bg-[#191b22] border-white/[0.06] text-zinc-400 hover:text-zinc-200"
                  }`}
                >
                  {v} FPS
                </button>
              ))}
            </div>
          </div>

          <div className="space-y-2">
            <p className="text-[10px] font-semibold uppercase tracking-wider text-zinc-500">
              Platform Safe-Zone Guides
            </p>
            <p className="text-[10px] text-zinc-500 leading-relaxed">
              Shows where TikTok, Shorts, or Reels buttons sit so your HUD and captions stay clear.
            </p>
            <div className="grid grid-cols-2 gap-1.5">
              {(
                [
                  { id: "none", label: "Off" },
                  { id: "tiktok", label: "TikTok" },
                  { id: "shorts", label: "YT Shorts" },
                  { id: "reels", label: "Reels" },
                  { id: "threads", label: "Feed" },
                ] as { id: SafeZonePlatform; label: string }[]
              ).map((z) => (
                <button
                  key={z.id}
                  type="button"
                  onClick={() => onChangeSafeZone(z.id)}
                  className={`py-1.5 px-2 rounded-lg border text-[11px] font-medium transition-colors ${
                    safeZone === z.id
                      ? "bg-rose-500/15 border-rose-400/50 text-rose-200"
                      : "bg-[#191b22] border-white/[0.06] text-zinc-400 hover:text-zinc-200"
                  }`}
                >
                  {z.label}
                </button>
              ))}
            </div>
          </div>
        </div>
      )}
    </aside>
  );
});
