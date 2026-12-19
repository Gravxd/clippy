import { useEffect, useMemo, useRef, useState } from "react";
import {
  BookmarkPlus,
  Eye,
  EyeOff,
  Film,
  Pause,
  Play,
  Scissors,
  Trash2,
  Undo2,
  Volume2,
  VolumeX,
  ZoomIn,
  ZoomOut,
} from "lucide-react";
import type { AudioTrackKind, CutRange } from "../types";
import { formatDuration } from "../api";
import { splitDeviceLabel } from "./AudioDevicePicker";
import { Select } from "./Select";

export interface StudioTrackItem {
  track_id: string;
  label: string;
  kind: AudioTrackKind;
}

interface StudioTimelineProps {
  duration: number;
  currentTime: number;
  playing: boolean;
  speed: number;
  trimmedLen: number;
  trimStart: number;
  trimEnd: number;
  cutRanges: CutRange[];
  splitPoints: number[];
  filmstripUrl: string | null;
  tracks: StudioTrackItem[];
  trackWaveforms: Record<string, number[]>;
  liveTrackLevels: Record<string, number>;
  trackVolumes: Record<string, number>;
  trackMutes: Record<string, boolean>;
  bookmarks: number[];
  bookmarkNotes?: string[];
  videoSpec: string;
  onTogglePlay: () => void;
  onPreviewTrim: () => void;
  onChangeSpeed: (speed: number) => void;
  onSeek: (time: number) => void;
  onTrimDragStart: () => void;
  onChangeTrim: (start: number, end: number) => void;
  onSplitAtPlayhead: () => void;
  onToggleSegmentCut: (segStart: number, segEnd: number) => void;
  onClearCuts: () => void;
  onAddBookmark: () => void;
  onRemoveBookmark: (index: number) => void;
  onToggleMute: (trackId: string) => void;
  onSoloTrack: (trackId: string) => void;
  onChangeVolume: (trackId: string, val: number) => void;
  onVolumeDragStart: () => void;
}

type DragMode = "start" | "end" | "playhead" | null;

function fmtPrecise(secs: number): string {
  const clamped = Math.max(0, secs);
  const mins = Math.floor(clamped / 60);
  const rem = clamped % 60;
  const whole = Math.floor(rem);
  const tenths = Math.floor((rem - whole) * 10);
  return `${mins}:${whole.toString().padStart(2, "0")}.${tenths}`;
}

function fmtRuler(secs: number): string {
  const s = Math.max(0, Math.round(secs));
  const mins = Math.floor(s / 60);
  const rem = s % 60;
  return `${mins}:${rem.toString().padStart(2, "0")}`;
}

function trackColors(kind: AudioTrackKind) {
  switch (kind) {
    case "mic":
      return {
        badge: "bg-emerald-500/18 text-emerald-300 border-emerald-500/35",
        barActive: "bg-emerald-400/80",
        barPassed: "bg-emerald-300",
      };
    case "comms":
      return {
        badge: "bg-sky-500/18 text-sky-300 border-sky-500/35",
        barActive: "bg-sky-400/80",
        barPassed: "bg-sky-300",
      };
    case "game":
      return {
        badge: "bg-accent/20 text-violet-300 border-accent/40",
        barActive: "bg-accent/80",
        barPassed: "bg-violet-300",
      };
    default:
      return {
        badge: "bg-zinc-700/40 text-zinc-300 border-zinc-700",
        barActive: "bg-zinc-400/75",
        barPassed: "bg-zinc-200",
      };
  }
}

export function StudioTimeline({
  duration,
  currentTime,
  playing,
  speed,
  trimmedLen,
  trimStart,
  trimEnd,
  cutRanges,
  splitPoints,
  filmstripUrl,
  tracks,
  trackWaveforms,
  liveTrackLevels,
  trackVolumes,
  trackMutes,
  bookmarks,
  bookmarkNotes,
  videoSpec,
  onTogglePlay,
  onPreviewTrim,
  onChangeSpeed,
  onSeek,
  onTrimDragStart,
  onChangeTrim,
  onSplitAtPlayhead,
  onToggleSegmentCut,
  onClearCuts,
  onAddBookmark,
  onRemoveBookmark,
  onToggleMute,
  onSoloTrack,
  onChangeVolume,
  onVolumeDragStart,
}: StudioTimelineProps) {
  const scrollRef = useRef<HTMLDivElement | null>(null);
  const laneRef = useRef<HTMLDivElement | null>(null);
  const [drag, setDrag] = useState<DragMode>(null);
  const [zoom, setZoom] = useState(1);
  const [hideSilent, setHideSilent] = useState(false);

  const safeDur = Math.max(duration, 0.5);
  const minClipLen = Math.min(0.5, safeDur * 0.1);

  const applyZoom = (nextZoom: number, anchorRatio?: number) => {
    const clamped = Math.max(1, Math.min(8, Math.round(nextZoom * 2) / 2));
    const scroller = scrollRef.current;
    if (scroller && clamped !== zoom) {
      const ratio =
        anchorRatio ??
        (scroller.scrollWidth > 0
          ? (scroller.scrollLeft + scroller.clientWidth / 2) /
            scroller.scrollWidth
          : 0.5);
      setZoom(clamped);
      requestAnimationFrame(() => {
        if (!scrollRef.current) return;
        const targetLeft =
          ratio * scrollRef.current.scrollWidth -
          scrollRef.current.clientWidth / 2;
        scrollRef.current.scrollLeft = Math.max(0, targetLeft);
      });
    } else {
      setZoom(clamped);
    }
  };

  const clientXToTime = (clientX: number): number => {
    const rect = laneRef.current?.getBoundingClientRect();
    if (!rect || rect.width <= 0) return 0;
    const ratio = Math.max(0, Math.min(1, (clientX - rect.left) / rect.width));
    return ratio * safeDur;
  };

  useEffect(() => {
    if (!drag) return;
    const onMove = (e: MouseEvent) => {
      const t = clientXToTime(e.clientX);
      if (drag === "start") {
        const nextStart = Math.max(0, Math.min(t, trimEnd - minClipLen));
        onChangeTrim(nextStart, trimEnd);
        onSeek(nextStart);
      } else if (drag === "end") {
        const nextEnd = Math.min(safeDur, Math.max(t, trimStart + minClipLen));
        onChangeTrim(trimStart, nextEnd);
        onSeek(nextEnd);
      } else if (drag === "playhead") {
        onSeek(t);
      }
    };
    const onUp = () => setDrag(null);
    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
    return () => {
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
    };
  }, [drag, trimStart, trimEnd, safeDur, minClipLen, onChangeTrim, onSeek]);

  const ticks = useMemo(() => {
    const visibleDur = safeDur / zoom;
    const step =
      visibleDur <= 8
        ? 1
        : visibleDur <= 20
          ? 2
          : visibleDur <= 45
            ? 5
            : visibleDur <= 100
              ? 10
              : visibleDur <= 240
                ? 30
                : 60;
    const out: number[] = [];
    for (let t = 0; t <= safeDur; t += step) out.push(t);
    if (out.length === 0 || safeDur - out[out.length - 1] > step * 0.45) {
      out.push(safeDur);
    }
    return out;
  }, [safeDur, zoom]);

  const segments = useMemo(() => {
    const boundaries = new Set<number>([trimStart, trimEnd]);
    for (const p of splitPoints) {
      if (p > trimStart + 0.15 && p < trimEnd - 0.15) boundaries.add(p);
    }
    for (const c of cutRanges) {
      if (c.start > trimStart + 0.05 && c.start < trimEnd - 0.05) {
        boundaries.add(c.start);
      }
      if (c.end > trimStart + 0.05 && c.end < trimEnd - 0.05) {
        boundaries.add(c.end);
      }
    }
    const sorted = Array.from(boundaries).sort((a, b) => a - b);
    const out: { start: number; end: number; isCut: boolean }[] = [];
    for (let i = 0; i < sorted.length - 1; i++) {
      const s = sorted[i];
      const e = sorted[i + 1];
      if (e - s < 0.08) continue;
      const mid = (s + e) / 2;
      const isCut = cutRanges.some((c) => mid >= c.start && mid <= c.end);
      out.push({ start: s, end: e, isCut });
    }
    return out;
  }, [trimStart, trimEnd, splitPoints, cutRanges]);

  const silentTrackIds = useMemo(() => {
    const set = new Set<string>();
    for (const t of tracks) {
      const wf = trackWaveforms[t.track_id];
      if (wf && wf.length > 0 && wf.every((v) => v < 0.01)) {
        set.add(t.track_id);
      }
    }
    return set;
  }, [tracks, trackWaveforms]);

  const visibleTracks = useMemo(() => {
    if (!hideSilent || silentTrackIds.size === tracks.length) return tracks;
    return tracks.filter((t) => !silentTrackIds.has(t.track_id));
  }, [tracks, hideSilent, silentTrackIds]);

  const startPct = (trimStart / safeDur) * 100;
  const endPct = (trimEnd / safeDur) * 100;
  const playheadPct = Math.max(0, Math.min(100, (currentTime / safeDur) * 100));

  return (
    <div className="select-none flex flex-col gap-2 h-full min-h-0">
      {/* Unified Single-Row Studio Transport + Tools + Zoom Bar */}
      <div className="flex items-center justify-between gap-2 flex-wrap shrink-0">
        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={onTogglePlay}
            className="w-8 h-8 rounded-lg bg-accent hover:bg-accent-hover text-white flex items-center justify-center shadow-sm shadow-accent/30 transition-colors"
          >
            {playing ? (
              <Pause className="w-3.5 h-3.5" />
            ) : (
              <Play className="w-3.5 h-3.5 fill-white ml-0.5" />
            )}
          </button>

          <button
            type="button"
            onClick={onPreviewTrim}
            className="px-2.5 py-1.5 rounded-lg bg-surface-2 hover:bg-surface-3 border border-zinc-800 text-xs font-semibold text-zinc-200 flex items-center gap-1.5 transition-colors"
          >
            <Play className="w-3 h-3 text-accent fill-accent" />
            Preview
          </button>

          <span className="text-xs font-medium text-zinc-200 tabular-nums px-1">
            {formatDuration(currentTime)}{" "}
            <span className="text-zinc-500">/ {formatDuration(duration)}</span>
          </span>

          <div className="w-px h-4 bg-zinc-800 mx-0.5" />

          <button
            type="button"
            onClick={onSplitAtPlayhead}
            title="Split clip at playhead (S) to cut out middle sections"
            className="px-2.5 py-1.5 rounded-lg bg-surface-2 hover:bg-surface-3 border border-zinc-800 text-xs font-semibold text-zinc-100 flex items-center gap-1.5 transition-colors"
          >
            <Scissors className="w-3.5 h-3.5 text-accent" />
            Split (S)
          </button>

          <button
            type="button"
            onClick={onAddBookmark}
            title="Add bookmark marker at playhead (B)"
            className="px-2.5 py-1.5 rounded-lg bg-surface-2 hover:bg-surface-3 border border-zinc-800 text-xs font-semibold text-zinc-100 flex items-center gap-1.5 transition-colors"
          >
            <BookmarkPlus className="w-3.5 h-3.5 text-amber-400" />
            Bookmark
          </button>

          {cutRanges.length > 0 && (
            <button
              type="button"
              onClick={onClearCuts}
              className="px-2.5 py-1.5 rounded-lg bg-rose-500/12 hover:bg-rose-500/20 border border-rose-500/35 text-xs font-semibold text-rose-300 flex items-center gap-1.5 transition-colors"
            >
              <Undo2 className="w-3.5 h-3.5" />
              Restore {cutRanges.length} {cutRanges.length === 1 ? "cut" : "cuts"}
            </button>
          )}

          {silentTrackIds.size > 0 && silentTrackIds.size < tracks.length && (
            <button
              type="button"
              onClick={() => setHideSilent((v) => !v)}
              className={`px-2.5 py-1.5 rounded-lg border text-xs font-semibold flex items-center gap-1.5 transition-colors ${
                hideSilent
                  ? "bg-accent/15 border-accent/40 text-accent"
                  : "bg-surface-2 border-zinc-800 text-zinc-400 hover:text-zinc-200"
              }`}
            >
              {hideSilent ? (
                <Eye className="w-3.5 h-3.5" />
              ) : (
                <EyeOff className="w-3.5 h-3.5" />
              )}
              {hideSilent
                ? `Show ${silentTrackIds.size} silent`
                : `Hide ${silentTrackIds.size} silent`}
            </button>
          )}
        </div>

        <div className="flex items-center gap-2 text-[11px] text-zinc-500">
          <Select<number>
            className="w-20"
            value={speed}
            onChange={onChangeSpeed}
            options={[
              { value: 0.25, label: "0.25x" },
              { value: 0.5, label: "0.5x" },
              { value: 1, label: "1x" },
              { value: 1.5, label: "1.5x" },
              { value: 2, label: "2x" },
            ]}
          />
          <div className="flex items-center gap-1.5 text-xs px-2.5 py-1 rounded-lg bg-surface-2/90 border border-zinc-800">
            <Scissors className="w-3 h-3 text-accent" />
            <span className="font-semibold text-white tabular-nums">
              {(trimmedLen / speed).toFixed(1)}s
            </span>
          </div>
          <div className="w-px h-4 bg-zinc-800" />
          <button
            type="button"
            onClick={() => applyZoom(zoom - 0.5)}
            disabled={zoom <= 1}
            className="p-1 rounded-md bg-surface-2 hover:bg-surface-3 border border-zinc-800 text-zinc-300 disabled:opacity-40"
          >
            <ZoomOut className="w-3.5 h-3.5" />
          </button>
          <input
            type="range"
            min={1}
            max={8}
            step={0.5}
            value={zoom}
            onChange={(e) => applyZoom(parseFloat(e.target.value))}
            className="w-20 clippy-slider"
          />
          <button
            type="button"
            onClick={() => applyZoom(zoom + 0.5)}
            disabled={zoom >= 8}
            className="p-1 rounded-md bg-surface-2 hover:bg-surface-3 border border-zinc-800 text-zinc-300 disabled:opacity-40"
          >
            <ZoomIn className="w-3.5 h-3.5" />
          </button>
          <button
            type="button"
            onClick={() => applyZoom(1)}
            disabled={zoom === 1}
            className="w-7 text-center tabular-nums font-semibold text-zinc-300 hover:text-white disabled:text-zinc-500"
          >
            {zoom.toFixed(zoom % 1 === 0 ? 0 : 1)}x
          </button>
        </div>
      </div>

      {/* Multi-Track Stacked Container */}
      <div className="flex-1 min-h-0 rounded-xl bg-surface-0 border border-zinc-800/90 overflow-y-auto overflow-x-hidden flex">
        {/* Left Sticky Track Headers (V1 + A1..An) */}
        <div className="w-[216px] shrink-0 border-r border-zinc-800/90 bg-surface-1/80 flex flex-col">
          {/* Ruler corner cell */}
          <div className="h-6 px-3 border-b border-zinc-800/80 flex items-center justify-between text-[10px] font-semibold uppercase tracking-wider text-zinc-500 shrink-0">
            <span>Tracks</span>
            <span className="tabular-nums text-zinc-400">
              {fmtPrecise(currentTime)}
            </span>
          </div>

          {/* V1 Video Track Header */}
          <div className="h-[52px] px-3 border-b border-zinc-800/80 flex items-center justify-between gap-2 shrink-0">
            <div className="flex items-center gap-2 min-w-0">
              <span className="px-1.5 py-0.5 rounded bg-accent/20 border border-accent/40 text-[10px] font-bold text-violet-300 shrink-0">
                V1
              </span>
              <div className="min-w-0">
                <div className="text-xs font-semibold text-zinc-100 flex items-center gap-1.5">
                  <Film className="w-3 h-3 text-accent shrink-0" />
                  <span className="truncate">Video</span>
                </div>
                <div className="text-[10px] text-zinc-500 truncate">
                  {videoSpec}
                </div>
              </div>
            </div>
          </div>

          {/* A1..An Audio Track Headers */}
          {visibleTracks.map((track, idx) => {
            const muted = trackMutes[track.track_id] ?? false;
            const vol = trackVolumes[track.track_id] ?? 1.0;
            const { primary, secondary } = splitDeviceLabel(track.label);
            const colors = trackColors(track.kind);
            const liveLevel = muted
              ? 0
              : Math.min(
                  100,
                  Math.round(
                    Math.pow(Math.min(1, liveTrackLevels[track.track_id] ?? 0), 0.65) *
                      100
                  )
                );

            return (
              <div
                key={track.track_id}
                className={`h-[46px] px-2.5 border-b border-zinc-800/70 flex flex-col justify-center gap-0.5 shrink-0 transition-opacity ${
                  muted ? "opacity-55" : ""
                }`}
              >
                <div className="flex items-center justify-between gap-1.5">
                  <div className="flex items-center gap-1.5 min-w-0">
                    <span
                      className={`px-1 py-0.2 rounded border text-[9px] font-bold shrink-0 ${colors.badge}`}
                    >
                      A{idx + 1}
                    </span>
                    <span
                      title={track.label}
                      className="text-[11px] font-semibold text-zinc-100 truncate"
                    >
                      {primary}
                    </span>
                  </div>

                  <div className="flex items-center gap-1 shrink-0">
                    <button
                      type="button"
                      onClick={() => onSoloTrack(track.track_id)}
                      title="Solo track"
                      className="w-4 h-4 rounded bg-surface-0 hover:bg-surface-3 border border-zinc-800 text-[9px] font-bold text-zinc-400 hover:text-amber-300 flex items-center justify-center"
                    >
                      S
                    </button>
                    <button
                      type="button"
                      onClick={() => onToggleMute(track.track_id)}
                      title={muted ? "Unmute track" : "Mute track"}
                      className={`w-4 h-4 rounded border flex items-center justify-center ${
                        muted
                          ? "bg-rose-500/20 border-rose-500/40 text-rose-400"
                          : "bg-surface-0 hover:bg-surface-3 border-zinc-800 text-zinc-400 hover:text-white"
                      }`}
                    >
                      {muted ? (
                        <VolumeX className="w-2.5 h-2.5" />
                      ) : (
                        <Volume2 className="w-2.5 h-2.5" />
                      )}
                    </button>
                  </div>
                </div>

                {/* Inline volume slider + live VU meter bar */}
                <div className="flex items-center gap-1.5">
                  <input
                    type="range"
                    min={0}
                    max={2}
                    step={0.05}
                    value={muted ? 0 : vol}
                    onMouseDown={onVolumeDragStart}
                    onChange={(e) =>
                      onChangeVolume(track.track_id, parseFloat(e.target.value))
                    }
                    title={secondary ? `${primary} (${secondary})` : primary}
                    className="flex-1 clippy-slider"
                  />
                  <div
                    className="w-9 h-1.5 rounded-full bg-zinc-900 border border-zinc-800 overflow-hidden shrink-0"
                    title="Live playback level"
                  >
                    <div
                      className={`h-full transition-[width] duration-75 ${
                        liveLevel > 85
                          ? "bg-rose-400"
                          : liveLevel > 65
                            ? "bg-amber-400"
                            : "bg-emerald-400"
                      }`}
                      style={{ width: `${liveLevel}%` }}
                    />
                  </div>
                </div>
              </div>
            );
          })}
        </div>

        {/* Right Scrollable Zoomable Lanes */}
        <div
          ref={scrollRef}
          onWheel={(e) => {
            if (e.ctrlKey) {
              e.preventDefault();
              const scroller = scrollRef.current;
              let anchor = 0.5;
              if (scroller && scroller.scrollWidth > 0) {
                const rect = scroller.getBoundingClientRect();
                anchor =
                  (scroller.scrollLeft + (e.clientX - rect.left)) /
                  scroller.scrollWidth;
              }
              applyZoom(zoom + (e.deltaY < 0 ? 0.5 : -0.5), anchor);
            }
          }}
          className={`flex-1 min-w-0 ${
            zoom > 1 ? "overflow-x-auto" : "overflow-x-hidden"
          }`}
        >
          <div
            ref={laneRef}
            style={{ width: `${zoom * 100}%` }}
            className="relative flex flex-col min-h-full"
          >
            {/* Time Ruler + Interactive Bookmark Pins */}
            <div
              onMouseDown={(e) => {
                setDrag("playhead");
                onSeek(clientXToTime(e.clientX));
              }}
              className="relative h-6 border-b border-zinc-800/80 bg-surface-1/40 cursor-pointer shrink-0"
            >
              {ticks.map((t) => {
                const pct = (t / safeDur) * 100;
                const isLast = t === safeDur;
                return (
                  <div
                    key={t}
                    style={{ left: `${pct}%` }}
                    className={`absolute top-0.5 flex flex-col items-center pointer-events-none ${
                      pct === 0
                        ? "translate-x-1 items-start"
                        : isLast
                          ? "-translate-x-full pr-1 items-end"
                          : "-translate-x-1/2"
                    }`}
                  >
                    <span className="text-[10px] font-medium text-zinc-500 tabular-nums leading-none">
                      {fmtRuler(t)}
                    </span>
                    <span className="w-px h-1.5 bg-zinc-700 mt-0.5" />
                  </div>
                );
              })}

              {bookmarks.map((bm, i) => {
                const pct = Math.max(0, Math.min(100, (bm / safeDur) * 100));
                return (
                  <button
                    key={`${bm}-${i}`}
                    type="button"
                    style={{ left: `${pct}%` }}
                    onMouseDown={(e) => e.stopPropagation()}
                    onClick={(e) => {
                      e.stopPropagation();
                      onSeek(bm);
                    }}
                    onContextMenu={(e) => {
                      e.preventDefault();
                      e.stopPropagation();
                      onRemoveBookmark(i);
                    }}
                    title={`${bookmarkNotes?.[i] ? `${bookmarkNotes[i]} · ` : ""}Bookmark at ${fmtPrecise(bm)} (click to jump, right-click to remove)`}
                    className="absolute bottom-0.5 -translate-x-1/2 z-20 w-2.5 h-2.5 rounded-full bg-amber-400 hover:scale-125 ring-2 ring-black/80 transition-transform"
                  />
                );
              })}
            </div>

            {/* V1 Video Filmstrip Lane */}
            <div
              onMouseDown={(e) => {
                setDrag("playhead");
                onSeek(clientXToTime(e.clientX));
              }}
              className="relative h-[52px] border-b border-zinc-800/80 cursor-pointer shrink-0"
            >
              {filmstripUrl ? (
                <div
                  className="w-full h-full bg-cover bg-center"
                  style={{
                    backgroundImage: `url("${filmstripUrl}")`,
                    backgroundSize: "100% 100%",
                  }}
                />
              ) : (
                <div className="w-full h-full bg-surface-2 animate-pulse" />
              )}
              <div className="absolute inset-0 bg-black/15 pointer-events-none" />

              {segments.length > 1 &&
                segments.map((seg, idx) => {
                  const leftPct = (seg.start / safeDur) * 100;
                  const widthPct = ((seg.end - seg.start) / safeDur) * 100;
                  return (
                    <div
                      key={`${seg.start}-${seg.end}-${idx}`}
                      style={{ left: `${leftPct}%`, width: `${widthPct}%` }}
                      className={`group absolute inset-y-0 border-r border-white/40 transition-colors ${
                        seg.isCut
                          ? "bg-rose-950/80 backdrop-blur-[1px]"
                          : "hover:bg-accent/10"
                      }`}
                    >
                      {seg.isCut && (
                        <div
                          className="absolute inset-0 opacity-45 pointer-events-none"
                          style={{
                            backgroundImage:
                              "repeating-linear-gradient(135deg, transparent, transparent 6px, rgba(244,63,94,0.45) 6px, rgba(244,63,94,0.45) 12px)",
                          }}
                        />
                      )}
                      <button
                        type="button"
                        onMouseDown={(e) => e.stopPropagation()}
                        onClick={(e) => {
                          e.stopPropagation();
                          onToggleSegmentCut(seg.start, seg.end);
                        }}
                        title={
                          seg.isCut
                            ? "Click to restore this segment"
                            : "Cut out this segment from export"
                        }
                        className={`absolute top-1 right-1 z-20 px-1.5 py-0.5 rounded text-[10px] font-bold flex items-center gap-1 shadow transition-opacity ${
                          seg.isCut
                            ? "bg-rose-500 text-white opacity-100"
                            : "bg-black/75 text-zinc-200 hover:bg-rose-600 hover:text-white opacity-0 group-hover:opacity-100"
                        }`}
                      >
                        {seg.isCut ? (
                          <>
                            <Undo2 className="w-2.5 h-2.5" /> Restore
                          </>
                        ) : (
                          <>
                            <Trash2 className="w-2.5 h-2.5" /> Cut
                          </>
                        )}
                      </button>
                    </div>
                  );
                })}

              {/* Left & Right Trim Handles on V1 */}
              <div
                style={{ left: `${startPct}%` }}
                onMouseDown={(e) => {
                  e.stopPropagation();
                  onTrimDragStart();
                  setDrag("start");
                }}
                title="Drag to adjust clip start"
                className="absolute inset-y-0 -translate-x-1/2 z-20 w-3.5 flex items-center justify-center cursor-ew-resize"
              >
                <div className="w-3 h-full rounded-l bg-accent hover:bg-violet-400 flex items-center justify-center shadow">
                  <div className="w-[2px] h-5 rounded-full bg-white/90" />
                </div>
              </div>
              <div
                style={{ left: `${endPct}%` }}
                onMouseDown={(e) => {
                  e.stopPropagation();
                  onTrimDragStart();
                  setDrag("end");
                }}
                title="Drag to adjust clip end"
                className="absolute inset-y-0 -translate-x-1/2 z-20 w-3.5 flex items-center justify-center cursor-ew-resize"
              >
                <div className="w-3 h-full rounded-r bg-accent hover:bg-violet-400 flex items-center justify-center shadow">
                  <div className="w-[2px] h-5 rounded-full bg-white/90" />
                </div>
              </div>
            </div>

            {/* A1..An Individual Audio Track Waveform Lanes */}
            {visibleTracks.map((track) => {
              const wf = trackWaveforms[track.track_id] ?? [];
              const muted = trackMutes[track.track_id] ?? false;
              const colors = trackColors(track.kind);
              const isSilent = silentTrackIds.has(track.track_id);

              return (
                <div
                  key={track.track_id}
                  onMouseDown={(e) => {
                    setDrag("playhead");
                    onSeek(clientXToTime(e.clientX));
                  }}
                  className={`relative h-[46px] border-b border-zinc-800/70 bg-[#0b0b11] px-0.5 flex items-center cursor-pointer shrink-0 ${
                    muted ? "opacity-35" : ""
                  }`}
                >
                  {wf.length > 0 && !isSilent ? (
                    <div className="w-full h-full flex items-center gap-[1.5px] py-1.5">
                      {wf.map((amp, idx) => {
                        const barPct = ((idx + 0.5) / wf.length) * 100;
                        const inSel = barPct >= startPct && barPct <= endPct;
                        const passed = barPct <= playheadPct;
                        const hPct = Math.max(6, Math.round(amp * 100));
                        return (
                          <div
                            key={idx}
                            style={{ height: `${hPct}%` }}
                            className={`flex-1 rounded-full ${
                              !inSel
                                ? "bg-zinc-800/60"
                                : passed
                                  ? colors.barPassed
                                  : colors.barActive
                            }`}
                          />
                        );
                      })}
                    </div>
                  ) : (
                    <div className="w-full flex items-center justify-center">
                      <div className="w-full h-[1.5px] bg-zinc-800/70 mx-2" />
                      {isSilent && (
                        <span className="absolute text-[10px] text-zinc-600 font-medium bg-[#0b0b11] px-2">
                          Silent channel
                        </span>
                      )}
                    </div>
                  )}

                  {cutRanges.map((c, idx) => {
                    const l = (c.start / safeDur) * 100;
                    const w = ((c.end - c.start) / safeDur) * 100;
                    return (
                      <div
                        key={`acut-${idx}`}
                        style={{ left: `${l}%`, width: `${w}%` }}
                        className="absolute inset-y-0 bg-rose-950/65 pointer-events-none"
                      />
                    );
                  })}
                </div>
              );
            })}

            {/* Full-Height Trimmed Curtains spanning V1 + all A tracks */}
            {startPct > 0 && (
              <div
                style={{ width: `${startPct}%` }}
                className="absolute top-6 bottom-0 left-0 bg-black/65 pointer-events-none z-10"
              />
            )}
            {endPct < 100 && (
              <div
                style={{ width: `${100 - endPct}%` }}
                className="absolute top-6 bottom-0 right-0 bg-black/65 pointer-events-none z-10"
              />
            )}

            {/* Continuous Vertical Playhead Needle */}
            <div
              style={{ left: `${playheadPct}%` }}
              onMouseDown={(e) => {
                e.stopPropagation();
                setDrag("playhead");
              }}
              className="absolute top-0 bottom-0 -translate-x-1/2 z-30 w-3 flex flex-col items-center cursor-ew-resize"
            >
              <div className="w-2.5 h-2.5 rounded-full bg-white shadow-md shadow-black/80 ring-2 ring-accent shrink-0 mt-0.5" />
              <div className="w-[2px] flex-1 bg-white/95 shadow-[0_0_8px_rgba(0,0,0,0.85)]" />
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}
