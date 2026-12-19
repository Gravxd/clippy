import { memo, useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  Bookmark,
  ChevronDown,
  ChevronRight,
  Copy,
  Film,
  GripHorizontal,
  Magnet,
  Maximize2,
  MousePointer2,
  Music,
  Plus,
  Scissors,
  Trash2,
  Type,
  Upload,
  Volume2,
  VolumeX,
  Wand2,
  ZoomIn,
  ZoomOut,
} from "lucide-react";
import type {
  TimelineAudioClip,
  TimelineClip,
  TimelineOverlay,
} from "../../types";
import { api } from "../../api";
import { ContextMenu, type ContextMenuEntry } from "../ContextMenu";
import { fmtRulerTime, TRANSITION_OPTIONS, type PlacedClip } from "./timelineMath";

export type EditorSelection =
  | { kind: "clip"; id: string }
  | { kind: "overlay"; id: string }
  | { kind: "audio"; id: string }
  | null;

interface EditorTimelineProps {
  placed: PlacedClip[];
  totalDuration: number;
  overlays: TimelineOverlay[];
  audioClips: TimelineAudioClip[];
  beatMarkers: number[];
  playhead: number;
  selection: EditorSelection;
  tool: "select" | "razor";
  snapEnabled: boolean;
  onToolChange: (tool: "select" | "razor") => void;
  onSnapChange: (snap: boolean) => void;
  onPlayheadChange: (t: number) => void;
  onPlayingChange: (playing: boolean) => void;
  onSelect: (sel: EditorSelection) => void;
  onBeginUndoTransaction: () => void;
  onTrimClip: (id: string, trimStart: number, trimEnd: number) => void;
  onReorderClip: (fromIndex: number, toIndex: number) => void;
  onSplitAtPlayhead: (clipId?: string, atTimelineTime?: number) => void;
  onDuplicateClip: (id: string) => void;
  onDeleteClip: (id: string) => void;
  onToggleClipMute: (id: string) => void;
  onToggleClipTrackMute: (clipId: string, trackId: string) => void;
  onRemoveKeyframe: (clipId: string, kfIndex: number) => void;
  onMoveResizeOverlay: (id: string, start: number, duration: number, lane?: number) => void;
  onDuplicateOverlay: (id: string) => void;
  onDeleteOverlay: (id: string) => void;
  onMoveResizeAudio: (
    id: string,
    start: number,
    trimStart: number,
    duration: number,
    lane?: number
  ) => void;
  onToggleAudioMute: (id: string) => void;
  onDeleteAudio: (id: string) => void;
  onAddText: () => void;
  onImportAssets: () => void;
  onAddBeatMarker: () => void;
  onRemoveBeatMarker: (index: number) => void;
}

const TIMELINE_HEIGHT_KEY = "clippy.editor.timelineHeight";
const TRACK_HEADER_W = 148;

const WaveformBars = memo(function WaveformBars({
  peaks,
  color,
  muted,
}: {
  peaks: number[];
  color: string;
  muted?: boolean;
}) {
  if (!peaks || peaks.length === 0) return null;
  // Downsample to at most 96 crisp SVG bars so DOM stays ultra-light
  const step = Math.max(1, Math.floor(peaks.length / 96));
  const bars: number[] = [];
  for (let i = 0; i < peaks.length; i += step) {
    bars.push(peaks[i]);
  }
  return (
    <svg
      viewBox={`0 0 ${bars.length * 3} 32`}
      preserveAspectRatio="none"
      className={`absolute inset-0 w-full h-full pointer-events-none ${
        muted ? "opacity-20" : "opacity-65"
      }`}
    >
      {bars.map((v, idx) => {
        const h = Math.max(2, Math.min(30, v * 28));
        const y = (32 - h) / 2;
        return (
          <rect
            key={idx}
            x={idx * 3 + 0.5}
            y={y}
            width={2}
            height={h}
            rx={0.75}
            fill={color}
          />
        );
      })}
    </svg>
  );
});

export const EditorTimeline = memo(function EditorTimeline({
  placed,
  totalDuration,
  overlays,
  audioClips,
  beatMarkers,
  playhead,
  selection,
  tool,
  snapEnabled,
  onToolChange,
  onSnapChange,
  onPlayheadChange,
  onPlayingChange,
  onSelect,
  onBeginUndoTransaction,
  onTrimClip,
  onReorderClip,
  onSplitAtPlayhead,
  onDuplicateClip,
  onDeleteClip,
  onToggleClipMute,
  onToggleClipTrackMute,
  onRemoveKeyframe,
  onMoveResizeOverlay,
  onDuplicateOverlay,
  onDeleteOverlay,
  onMoveResizeAudio,
  onToggleAudioMute,
  onDeleteAudio,
  onAddText,
  onImportAssets,
  onAddBeatMarker,
  onRemoveBeatMarker,
}: EditorTimelineProps) {
  const [timelineHeight, setTimelineHeight] = useState<number>(() => {
    try {
      const saved = Number(localStorage.getItem(TIMELINE_HEIGHT_KEY));
      if (Number.isFinite(saved) && saved >= 210 && saved <= 560) return saved;
    } catch {
      // ignore
    }
    return 292;
  });

  const [pxPerSec, setPxPerSec] = useState(44);
  const [extraOverlayLanes, setExtraOverlayLanes] = useState(0);
  const [extraAudioLanes, setExtraAudioLanes] = useState(0);
  const [audioExpanded, setAudioExpanded] = useState(true);
  const [dragInsertIdx, setDragInsertIdx] = useState<number | null>(null);
  const [contextMenu, setContextMenu] = useState<{
    x: number;
    y: number;
    items: ContextMenuEntry[];
  } | null>(null);

  // Lazy caches for filmstrips & waveforms
  const [filmstrips, setFilmstrips] = useState<Record<string, string>>({});
  const [clipWaveforms, setClipWaveforms] = useState<Record<string, number[]>>({});
  const [trackWaveforms, setTrackWaveforms] = useState<Record<string, Record<string, number[]>>>({});
  const [musicWaveforms, setMusicWaveforms] = useState<Record<string, number[]>>({});
  const inFlightRef = useRef<Set<string>>(new Set());

  const scrollRef = useRef<HTMLDivElement>(null);

  // Compute dynamic lane counts
  const overlayLaneCount = useMemo(() => {
    const maxUsed = overlays.reduce((m, o) => Math.max(m, o.lane ?? 0), 0);
    return Math.max(1, maxUsed + 1 + extraOverlayLanes);
  }, [overlays, extraOverlayLanes]);

  const audioLaneCount = useMemo(() => {
    const maxUsed = audioClips.reduce((m, a) => Math.max(m, a.lane ?? 0), 0);
    return Math.max(1, maxUsed + 1 + extraAudioLanes);
  }, [audioClips, extraAudioLanes]);

  // Distinct isolated audio track kinds across timeline clips (Game / Discord / Mic)
  const isolatedKinds = useMemo(() => {
    const seen = new Map<string, { kind: string; label: string; color: string }>();
    for (const pl of placed) {
      for (const t of pl.clip.audio_tracks ?? []) {
        if (!seen.has(t.kind)) {
          const color =
            t.kind === "game"
              ? "#38BDF8"
              : t.kind === "mic"
              ? "#34D399"
              : "#A78BFA";
          seen.set(t.kind, {
            kind: t.kind,
            label: t.kind === "comms" ? "Discord / Comms" : t.label || t.kind,
            color,
          });
        }
      }
    }
    return Array.from(seen.values());
  }, [placed]);

  // Lazily fetch filmstrips & waveforms for clips on the timeline
  useEffect(() => {
    for (const pl of placed) {
      const c = pl.clip;
      const key = c.source_clip_id ? `cid:${c.source_clip_id}` : `path:${c.file_path}`;

      if (!filmstrips[key] && !inFlightRef.current.has(`fs:${key}`)) {
        inFlightRef.current.add(`fs:${key}`);
        const req = c.source_clip_id
          ? api.prepareClipFilmstrip(c.source_clip_id)
          : api.prepareMediaFilmstrip(c.file_path, c.source_duration);
        req
          .then((data) => setFilmstrips((prev) => ({ ...prev, [key]: data })))
          .catch(() => {})
          .finally(() => inFlightRef.current.delete(`fs:${key}`));
      }

      if (!clipWaveforms[key] && !inFlightRef.current.has(`wf:${key}`)) {
        inFlightRef.current.add(`wf:${key}`);
        const req = c.source_clip_id
          ? api.prepareClipWaveform(c.source_clip_id)
          : api.prepareMediaWaveform(c.file_path, 100);
        req
          .then((peaks) => setClipWaveforms((prev) => ({ ...prev, [key]: peaks })))
          .catch(() => {})
          .finally(() => inFlightRef.current.delete(`wf:${key}`));
      }

      if (
        c.source_clip_id &&
        c.audio_tracks &&
        c.audio_tracks.length > 0 &&
        !trackWaveforms[c.source_clip_id] &&
        !inFlightRef.current.has(`twf:${c.source_clip_id}`)
      ) {
        const cid = c.source_clip_id;
        inFlightRef.current.add(`twf:${cid}`);
        api
          .prepareClipTrackWaveforms(cid)
          .then((map) => setTrackWaveforms((prev) => ({ ...prev, [cid]: map })))
          .catch(() => {})
          .finally(() => inFlightRef.current.delete(`twf:${cid}`));
      }
    }
  }, [placed, filmstrips, clipWaveforms, trackWaveforms]);

  // Lazily fetch waveforms for Music & SFX clips
  useEffect(() => {
    for (const ac of audioClips) {
      const key = ac.file_path;
      if (!musicWaveforms[key] && !inFlightRef.current.has(`mwf:${key}`)) {
        inFlightRef.current.add(`mwf:${key}`);
        api
          .prepareMediaWaveform(ac.file_path, 100)
          .then((peaks) => setMusicWaveforms((prev) => ({ ...prev, [key]: peaks })))
          .catch(() => {})
          .finally(() => inFlightRef.current.delete(`mwf:${key}`));
      }
    }
  }, [audioClips, musicWaveforms]);

  // Fit timeline cleanly into viewport
  const fitTimelineToView = useCallback(() => {
    const el = scrollRef.current;
    if (!el) return;
    const avail = Math.max(240, el.clientWidth - TRACK_HEADER_W - 60);
    const dur = Math.max(8, totalDuration);
    setPxPerSec(Math.min(140, Math.max(12, Math.floor(avail / dur))));
  }, [totalDuration]);

  // Auto-fit once when first clip arrives
  const didInitialFitRef = useRef(false);
  useEffect(() => {
    if (!didInitialFitRef.current && totalDuration > 0.5) {
      didInitialFitRef.current = true;
      fitTimelineToView();
    }
  }, [totalDuration, fitTimelineToView]);

  // Snap target time to playhead, clip cuts, and beat markers
  const snapTime = useCallback(
    (t: number, ignoreClipId?: string): number => {
      if (!snapEnabled) return Math.max(0, t);
      const threshold = 10 / pxPerSec;
      const targets: number[] = [0, playhead, ...beatMarkers];
      for (const pl of placed) {
        if (pl.clip.id !== ignoreClipId) {
          targets.push(pl.start, pl.end);
        }
      }
      let best = Math.max(0, t);
      let bestDist = threshold;
      for (const cand of targets) {
        const d = Math.abs(cand - t);
        if (d < bestDist) {
          bestDist = d;
          best = Math.max(0, cand);
        }
      }
      return best;
    },
    [snapEnabled, pxPerSec, playhead, beatMarkers, placed]
  );

  // Drag top resize bar to pull timeline taller/shorter
  const startTimelineResize = (e: React.MouseEvent) => {
    e.preventDefault();
    const startY = e.clientY;
    const origH = timelineHeight;
    const maxH = Math.min(560, Math.round(window.innerHeight * 0.62));
    const onMove = (ev: MouseEvent) => {
      const next = Math.min(maxH, Math.max(210, origH + (startY - ev.clientY)));
      setTimelineHeight(next);
    };
    const onUp = () => {
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
      try {
        localStorage.setItem(TIMELINE_HEIGHT_KEY, String(timelineHeight));
      } catch {
        // ignore
      }
    };
    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
  };

  useEffect(() => {
    try {
      localStorage.setItem(TIMELINE_HEIGHT_KEY, String(timelineHeight));
    } catch {
      // ignore
    }
  }, [timelineHeight]);

  // Scrub ruler
  const scrubFromClientX = useCallback(
    (clientX: number) => {
      const el = scrollRef.current;
      if (!el) return;
      const rect = el.getBoundingClientRect();
      const x = clientX - rect.left + el.scrollLeft - TRACK_HEADER_W;
      const t = Math.max(0, Math.min(Math.max(totalDuration, 1), x / pxPerSec));
      onPlayheadChange(t);
    },
    [totalDuration, pxPerSec, onPlayheadChange]
  );

  const onRulerMouseDown = (e: React.MouseEvent) => {
    if (e.button !== 0) return;
    onPlayingChange(false);
    scrubFromClientX(e.clientX);
    const onMove = (ev: MouseEvent) => scrubFromClientX(ev.clientX);
    const onUp = () => {
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
    };
    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
  };

  // Video clip left/right trim drag (snapshots undo ONCE on mousedown)
  const startTrimClip = (
    e: React.MouseEvent,
    clip: TimelineClip,
    edge: "left" | "right"
  ) => {
    e.stopPropagation();
    e.preventDefault();
    onBeginUndoTransaction();
    const startX = e.clientX;
    const origStart = clip.trim_start;
    const origEnd = clip.trim_end;
    const speed = Math.min(4, Math.max(0.25, clip.speed || 1));

    const onMove = (ev: MouseEvent) => {
      const dxSecs = ((ev.clientX - startX) / pxPerSec) * speed;
      if (edge === "left") {
        const nextStart = Math.max(0, Math.min(origEnd - 0.25, origStart + dxSecs));
        onTrimClip(clip.id, nextStart, origEnd);
      } else {
        const nextEnd = Math.min(clip.source_duration, Math.max(origStart + 0.25, origEnd + dxSecs));
        onTrimClip(clip.id, origStart, nextEnd);
      }
    };
    const onUp = () => {
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
    };
    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
  };

  // Drag video clip horizontally to reorder
  const startReorderClip = (e: React.MouseEvent, pl: PlacedClip) => {
    if (e.button !== 0) return;
    if (tool === "razor") {
      e.stopPropagation();
      const el = scrollRef.current;
      if (!el) return;
      const rect = el.getBoundingClientRect();
      const x = e.clientX - rect.left + el.scrollLeft - TRACK_HEADER_W;
      const atTime = Math.max(pl.start + 0.1, Math.min(pl.end - 0.1, x / pxPerSec));
      onSplitAtPlayhead(pl.clip.id, atTime);
      return;
    }

    onSelect({ kind: "clip", id: pl.clip.id });
    if (placed.length < 2) return;

    const startX = e.clientX;
    let dragging = false;
    let targetIdx = pl.index;

    const onMove = (ev: MouseEvent) => {
      if (!dragging && Math.abs(ev.clientX - startX) < 7) return;
      dragging = true;
      const el = scrollRef.current;
      if (!el) return;
      const rect = el.getBoundingClientRect();
      const x = ev.clientX - rect.left + el.scrollLeft - TRACK_HEADER_W;
      const t = Math.max(0, x / pxPerSec);
      let insert = placed.length;
      for (let i = 0; i < placed.length; i++) {
        const mid = (placed[i].start + placed[i].end) / 2;
        if (t < mid) {
          insert = i;
          break;
        }
      }
      targetIdx = insert;
      setDragInsertIdx(insert);
    };

    const onUp = () => {
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
      setDragInsertIdx(null);
      if (dragging) {
        const finalIdx = targetIdx > pl.index ? targetIdx - 1 : targetIdx;
        if (finalIdx !== pl.index) {
          onReorderClip(pl.index, finalIdx);
        }
      }
    };
    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
  };

  // Overlay move / resize
  const startDragOverlay = (
    e: React.MouseEvent,
    ov: TimelineOverlay,
    mode: "move" | "left" | "right"
  ) => {
    if (e.button !== 0) return;
    e.stopPropagation();
    e.preventDefault();
    onSelect({ kind: "overlay", id: ov.id });
    onBeginUndoTransaction();
    const startX = e.clientX;
    const origStart = ov.start_secs;
    const origDur = ov.duration_secs;

    const onMove = (ev: MouseEvent) => {
      const dx = (ev.clientX - startX) / pxPerSec;
      if (mode === "move") {
        const nextStart = snapTime(Math.max(0, origStart + dx));
        onMoveResizeOverlay(ov.id, nextStart, origDur);
      } else if (mode === "left") {
        const rawStart = Math.max(0, Math.min(origStart + origDur - 0.3, origStart + dx));
        const nextStart = snapTime(rawStart);
        onMoveResizeOverlay(ov.id, nextStart, Math.max(0.3, origStart + origDur - nextStart));
      } else {
        const rawEnd = Math.max(origStart + 0.3, origStart + origDur + dx);
        const nextEnd = snapTime(rawEnd);
        onMoveResizeOverlay(ov.id, origStart, Math.max(0.3, nextEnd - origStart));
      }
    };
    const onUp = () => {
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
    };
    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
  };

  // Music/SFX move + BOTH left-trim (trim_start) and right-trim
  const startDragAudio = (
    e: React.MouseEvent,
    ac: TimelineAudioClip,
    mode: "move" | "left" | "right"
  ) => {
    if (e.button !== 0) return;
    e.stopPropagation();
    e.preventDefault();
    onSelect({ kind: "audio", id: ac.id });
    onBeginUndoTransaction();
    const startX = e.clientX;
    const origStart = ac.start_secs;
    const origTrim = ac.trim_start;
    const origDur = ac.duration_secs;
    const maxSrc = Math.max(origTrim + origDur, ac.source_duration || 60);

    const onMove = (ev: MouseEvent) => {
      const dx = (ev.clientX - startX) / pxPerSec;
      if (mode === "move") {
        const nextStart = snapTime(Math.max(0, origStart + dx));
        onMoveResizeAudio(ac.id, nextStart, origTrim, origDur);
      } else if (mode === "left") {
        // Clamp left trim so trim_start stays >= 0 and duration >= 0.3
        const minDx = Math.max(-origTrim, -origStart);
        const maxDx = origDur - 0.3;
        const clampedDx = Math.max(minDx, Math.min(maxDx, dx));
        const nextStart = Math.max(0, origStart + clampedDx);
        const nextTrim = Math.max(0, origTrim + clampedDx);
        const nextDur = Math.max(0.3, origDur - clampedDx);
        onMoveResizeAudio(ac.id, nextStart, nextTrim, nextDur);
      } else {
        const maxDur = Math.max(0.3, maxSrc - origTrim);
        const nextDur = Math.min(maxDur, Math.max(0.3, origDur + dx));
        onMoveResizeAudio(ac.id, origStart, origTrim, nextDur);
      }
    };
    const onUp = () => {
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
    };
    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
  };

  // Ctrl + Scroll to zoom smoothly around cursor
  const onTimelineWheel = (e: React.WheelEvent) => {
    if (!e.ctrlKey) return;
    e.preventDefault();
    const factor = e.deltaY < 0 ? 1.18 : 1 / 1.18;
    setPxPerSec((prev) => Math.min(160, Math.max(10, Math.round(prev * factor))));
  };

  const timelineSeconds = Math.max(15, totalDuration + 8);
  const trackWidth = Math.max(760, Math.round(timelineSeconds * pxPerSec));
  const rulerStep =
    pxPerSec >= 80 ? 1 : pxPerSec >= 40 ? 2 : pxPerSec >= 22 ? 5 : 10;
  const rulerTicks = useMemo(() => {
    const arr: number[] = [];
    for (let s = 0; s <= timelineSeconds; s += rulerStep) arr.push(s);
    return arr;
  }, [timelineSeconds, rulerStep]);

  const insertionBarX = useMemo(() => {
    if (dragInsertIdx === null) return null;
    if (dragInsertIdx <= 0) return 0;
    if (dragInsertIdx >= placed.length) return (placed[placed.length - 1]?.end ?? 0) * pxPerSec;
    return placed[dragInsertIdx].start * pxPerSec;
  }, [dragInsertIdx, placed, pxPerSec]);

  return (
    <section
      style={{ height: timelineHeight }}
      className="shrink-0 bg-[#121318] flex flex-col select-none relative"
    >
      {/* Draggable top resize handle */}
      <div
        onMouseDown={startTimelineResize}
        title="Drag up or down to resize timeline"
        className="h-1.5 w-full bg-[#181922] hover:bg-accent/50 border-t border-white/[0.08] cursor-ns-resize flex items-center justify-center transition-colors shrink-0 group"
      >
        <GripHorizontal className="w-4 h-2.5 text-zinc-600 group-hover:text-white" />
      </div>

      {/* Timeline toolbar */}
      <div className="h-9 px-3 border-b border-white/[0.06] bg-[#14151c] flex items-center justify-between gap-2 shrink-0">
        <div className="flex items-center gap-1">
          <button
            type="button"
            onClick={() => onToolChange("select")}
            title="Select & Move (V)"
            className={`h-7 px-2.5 rounded-md text-[11px] font-medium flex items-center gap-1.5 transition-colors ${
              tool === "select"
                ? "bg-accent text-white"
                : "text-zinc-400 hover:text-zinc-200 hover:bg-white/[0.05]"
            }`}
          >
            <MousePointer2 className="w-3.5 h-3.5" />
            Select
          </button>
          <button
            type="button"
            onClick={() => onToolChange("razor")}
            title="Razor tool — click any clip to cut (C)"
            className={`h-7 px-2.5 rounded-md text-[11px] font-medium flex items-center gap-1.5 transition-colors ${
              tool === "razor"
                ? "bg-accent text-white"
                : "text-zinc-400 hover:text-zinc-200 hover:bg-white/[0.05]"
            }`}
          >
            <Scissors className="w-3.5 h-3.5" />
            Razor
          </button>

          <button
            type="button"
            onClick={() => onSplitAtPlayhead()}
            disabled={placed.length === 0}
            title="Split clip at playhead (S)"
            className="h-7 px-2.5 rounded-md text-[11px] font-medium text-zinc-200 bg-white/[0.06] hover:bg-white/[0.11] disabled:opacity-35 flex items-center gap-1.5 transition-colors"
          >
            <Scissors className="w-3.5 h-3.5 text-accent" />
            Split
            <kbd className="text-[9px] font-mono text-zinc-400">S</kbd>
          </button>

          <div className="w-px h-4 bg-white/[0.08] mx-1" />

          <button
            type="button"
            onClick={onAddText}
            className="h-7 px-2.5 rounded-md text-[11px] font-medium text-zinc-300 hover:text-white hover:bg-white/[0.05] flex items-center gap-1.5 transition-colors"
          >
            <Type className="w-3.5 h-3.5 text-amber-400" />
            + Text
          </button>
          <button
            type="button"
            onClick={onImportAssets}
            className="h-7 px-2.5 rounded-md text-[11px] font-medium text-zinc-300 hover:text-white hover:bg-white/[0.05] flex items-center gap-1.5 transition-colors"
          >
            <Upload className="w-3.5 h-3.5 text-emerald-400" />
            + Media
          </button>
          <button
            type="button"
            onClick={onAddBeatMarker}
            title="Drop Beat Marker at playhead (M)"
            className="h-7 px-2 rounded-md text-[11px] font-medium text-zinc-300 hover:text-amber-300 hover:bg-white/[0.05] flex items-center gap-1 transition-colors"
          >
            <Bookmark className="w-3.5 h-3.5 text-amber-400" />
            Marker
          </button>
        </div>

        <div className="flex items-center gap-1.5">
          <button
            type="button"
            onClick={() => onSnapChange(!snapEnabled)}
            title="Snap clips & overlays to cuts and beat markers"
            className={`h-7 px-2 rounded-md text-[11px] font-medium flex items-center gap-1 transition-colors ${
              snapEnabled
                ? "bg-accent/15 text-accent border border-accent/30"
                : "text-zinc-400 hover:text-zinc-200 hover:bg-white/[0.05]"
            }`}
          >
            <Magnet className="w-3.5 h-3.5" />
            Snap
          </button>

          <div className="w-px h-4 bg-white/[0.08] mx-0.5" />

          <button
            type="button"
            onClick={fitTimelineToView}
            title="Fit entire timeline in view"
            className="h-7 px-2 rounded-md text-[11px] text-zinc-400 hover:text-white hover:bg-white/[0.05] flex items-center gap-1"
          >
            <Maximize2 className="w-3 h-3" />
            Fit
          </button>

          <button
            type="button"
            onClick={() => setPxPerSec((z) => Math.max(10, Math.round(z / 1.3)))}
            title="Zoom out"
            className="p-1 text-zinc-400 hover:text-white"
          >
            <ZoomOut className="w-3.5 h-3.5" />
          </button>
          <input
            type="range"
            min={10}
            max={140}
            value={pxPerSec}
            onChange={(e) => setPxPerSec(Number(e.target.value))}
            aria-label="Timeline zoom"
            className="clippy-slider w-20"
          />
          <button
            type="button"
            onClick={() => setPxPerSec((z) => Math.min(160, Math.round(z * 1.3)))}
            title="Zoom in"
            className="p-1 text-zinc-400 hover:text-white"
          >
            <ZoomIn className="w-3.5 h-3.5" />
          </button>
        </div>
      </div>

      {/* Scrollable multi-track viewport */}
      <div
        ref={scrollRef}
        onWheel={onTimelineWheel}
        className="flex-1 overflow-auto relative"
      >
        <div
          style={{ width: trackWidth + TRACK_HEADER_W }}
          className="min-h-full relative"
        >
          {/* Time Ruler + Beat Markers */}
          <div className="h-7 flex sticky top-0 z-30 bg-[#15161e] border-b border-white/[0.07]">
            <div
              style={{ width: TRACK_HEADER_W }}
              className="shrink-0 sticky left-0 z-40 bg-[#15161e] border-r border-white/[0.07] px-3 flex items-center text-[10px] font-semibold uppercase tracking-wider text-zinc-500"
            >
              Tracks
            </div>
            <div
              onMouseDown={onRulerMouseDown}
              className="relative flex-1 cursor-ew-resize"
            >
              {rulerTicks.map((s) => (
                <div
                  key={s}
                  style={{ left: s * pxPerSec }}
                  className="absolute top-0 bottom-0 border-l border-white/[0.1] pl-1 pt-1 text-[10px] font-mono text-zinc-500 pointer-events-none"
                >
                  {fmtRulerTime(s)}
                </div>
              ))}

              {/* Beat Marker flags */}
              {beatMarkers.map((m, idx) => (
                <button
                  key={`${m}-${idx}`}
                  type="button"
                  style={{ left: m * pxPerSec }}
                  onMouseDown={(e) => e.stopPropagation()}
                  onClick={(e) => {
                    e.stopPropagation();
                    onPlayheadChange(m);
                  }}
                  onContextMenu={(e) => {
                    e.preventDefault();
                    e.stopPropagation();
                    onRemoveBeatMarker(idx);
                  }}
                  title={`Beat Marker ${fmtRulerTime(m)} — click to seek, right-click to remove`}
                  className="absolute bottom-0 -translate-x-1/2 w-3.5 h-4 flex items-end justify-center text-amber-400 hover:text-amber-300 z-20"
                >
                  <Bookmark className="w-3 h-3 fill-amber-400" />
                </button>
              ))}
            </div>
          </div>

          {/* OVERLAY LANES */}
          {Array.from({ length: overlayLaneCount }, (_, lane) => {
            const laneOverlays = overlays.filter((o) => (o.lane ?? 0) === lane);
            return (
              <div
                key={`ov-lane-${lane}`}
                className="h-9 flex border-b border-white/[0.05] relative"
              >
                <div
                  style={{ width: TRACK_HEADER_W }}
                  className="shrink-0 sticky left-0 z-20 bg-[#13141b] border-r border-white/[0.07] px-2.5 flex items-center justify-between gap-1 text-[11px] font-medium text-amber-300/90"
                >
                  <div className="flex items-center gap-1.5 truncate">
                    <Type className="w-3.5 h-3.5 shrink-0" />
                    <span className="truncate">
                      {overlayLaneCount > 1 ? `Overlays ${lane + 1}` : "Overlays"}
                    </span>
                  </div>
                  {lane === 0 && (
                    <button
                      type="button"
                      onClick={() => setExtraOverlayLanes((n) => Math.min(4, n + 1))}
                      title="Add another Overlay lane"
                      className="p-0.5 rounded text-zinc-500 hover:text-amber-300 hover:bg-white/[0.06]"
                    >
                      <Plus className="w-3 h-3" />
                    </button>
                  )}
                </div>
                <div className="relative flex-1 bg-[#0f1015]">
                  {laneOverlays.map((ov) => {
                    const isSel = selection?.kind === "overlay" && selection.id === ov.id;
                    return (
                      <div
                        key={ov.id}
                        onMouseDown={(e) => startDragOverlay(e, ov, "move")}
                        onContextMenu={(e) => {
                          e.preventDefault();
                          onSelect({ kind: "overlay", id: ov.id });
                          setContextMenu({
                            x: e.clientX,
                            y: e.clientY,
                            items: [
                              {
                                kind: "command",
                                label: "Duplicate Overlay",
                                icon: Copy,
                                run: () => onDuplicateOverlay(ov.id),
                              },
                              { kind: "separator" },
                              {
                                kind: "command",
                                label: "Delete Overlay",
                                icon: Trash2,
                                danger: true,
                                shortcut: "Del",
                                run: () => onDeleteOverlay(ov.id),
                              },
                            ],
                          });
                        }}
                        style={{
                          left: ov.start_secs * pxPerSec,
                          width: Math.max(28, ov.duration_secs * pxPerSec),
                        }}
                        className={`absolute top-1 bottom-1 rounded-md px-2.5 flex items-center text-[11px] font-medium cursor-grab active:cursor-grabbing border transition-colors ${
                          isSel
                            ? "bg-amber-500/30 border-amber-400 text-amber-100 z-10"
                            : "bg-amber-500/15 border-amber-500/35 text-amber-200 hover:border-amber-400/70"
                        }`}
                      >
                        <div
                          onMouseDown={(e) => startDragOverlay(e, ov, "left")}
                          className="absolute left-0 top-0 bottom-0 w-2 cursor-ew-resize hover:bg-amber-300/60 rounded-l"
                        />
                        <span className="truncate pointer-events-none">
                          {ov.kind === "text" ? ov.text || "Text" : "Image"}
                        </span>
                        <div
                          onMouseDown={(e) => startDragOverlay(e, ov, "right")}
                          className="absolute right-0 top-0 bottom-0 w-2 cursor-ew-resize hover:bg-amber-300/60 rounded-r"
                        />
                      </div>
                    );
                  })}
                </div>
              </div>
            );
          })}

          {/* MAIN VIDEO LANE (with real filmstrip thumbnails, drag-reorder, keyframe diamonds & transitions) */}
          <div className="h-[62px] flex border-b border-white/[0.06] relative">
            <div
              style={{ width: TRACK_HEADER_W }}
              className="shrink-0 sticky left-0 z-20 bg-[#13141b] border-r border-white/[0.07] px-2.5 flex items-center gap-1.5 text-[11px] font-semibold text-zinc-200"
            >
              <Film className="w-3.5 h-3.5 text-accent shrink-0" />
              <span>Video</span>
            </div>
            <div className="relative flex-1 bg-[#101118]">
              {placed.map((pl) => {
                const isSel = selection?.kind === "clip" && selection.id === pl.clip.id;
                const w = Math.max(28, pl.duration * pxPerSec);
                const fsKey = pl.clip.source_clip_id
                  ? `cid:${pl.clip.source_clip_id}`
                  : `path:${pl.clip.file_path}`;
                const fs = filmstrips[fsKey];
                const speed = Math.min(4, Math.max(0.25, pl.clip.speed || 1));

                return (
                  <div
                    key={pl.clip.id}
                    onMouseDown={(e) => startReorderClip(e, pl)}
                    onContextMenu={(e) => {
                      e.preventDefault();
                      onSelect({ kind: "clip", id: pl.clip.id });
                      setContextMenu({
                        x: e.clientX,
                        y: e.clientY,
                        items: [
                          {
                            kind: "command",
                            label: "Split at Playhead",
                            icon: Scissors,
                            tone: "edit",
                            shortcut: "S",
                            run: () => onSplitAtPlayhead(pl.clip.id),
                          },
                          {
                            kind: "command",
                            label: "Duplicate Clip",
                            icon: Copy,
                            run: () => onDuplicateClip(pl.clip.id),
                          },
                          {
                            kind: "command",
                            label: pl.clip.muted ? "Unmute Clip Audio" : "Mute Clip Audio",
                            icon: pl.clip.muted ? Volume2 : VolumeX,
                            run: () => onToggleClipMute(pl.clip.id),
                          },
                          { kind: "separator" },
                          {
                            kind: "command",
                            label: "Delete Clip",
                            icon: Trash2,
                            danger: true,
                            shortcut: "Del",
                            run: () => onDeleteClip(pl.clip.id),
                          },
                        ],
                      });
                    }}
                    style={{ left: pl.start * pxPerSec, width: w }}
                    className={`group absolute top-1 bottom-1 rounded-lg overflow-hidden border transition-colors ${
                      tool === "razor" ? "cursor-crosshair" : "cursor-grab active:cursor-grabbing"
                    } ${
                      isSel
                        ? "border-accent ring-1 ring-accent/60 z-10"
                        : "border-white/[0.15] hover:border-accent/70"
                    }`}
                  >
                    {/* Real filmstrip thumbnail strip */}
                    {fs ? (
                      <div
                        className="absolute inset-0 bg-repeat-x opacity-80 pointer-events-none"
                        style={{
                          backgroundImage: `url("${api.mediaUrl(fs)}")`,
                          backgroundSize: `${Math.max(w, (pl.clip.source_duration / speed) * pxPerSec)}px 100%`,
                          backgroundPositionX: `${-((pl.clip.trim_start / speed) * pxPerSec)}px`,
                        }}
                      />
                    ) : (
                      <div className="absolute inset-0 bg-gradient-to-b from-accent/25 to-accent/10 pointer-events-none" />
                    )}

                    {/* Subtle dark legibility scrim */}
                    <div className="absolute inset-0 bg-gradient-to-t from-black/80 via-black/25 to-black/45 pointer-events-none" />

                    {/* Chunky left trim grip */}
                    <div
                      onMouseDown={(e) => startTrimClip(e, pl.clip, "left")}
                      title="Drag to trim start"
                      className="absolute left-0 top-0 bottom-0 w-2.5 cursor-ew-resize bg-accent/0 group-hover:bg-accent/55 hover:!bg-accent flex items-center justify-center z-20 transition-colors"
                    >
                      <span className="w-0.5 h-5 rounded-full bg-white/80 opacity-0 group-hover:opacity-100" />
                    </div>

                    {/* Clip title + speed/duration pill */}
                    <div className="relative z-10 h-full px-3 py-1 flex flex-col justify-between pointer-events-none">
                      <div className="flex items-center justify-between gap-1.5">
                        <span className="text-[11px] font-semibold text-white truncate drop-shadow">
                          {pl.clip.label}
                        </span>
                        {pl.clip.speed !== 1 && (
                          <span className="px-1 py-0.2 rounded bg-black/70 text-[9px] font-mono text-accent">
                            {pl.clip.speed}x
                          </span>
                        )}
                      </div>
                      <div className="flex items-center gap-1.5 text-[10px] font-mono text-zinc-200/90">
                        <span>{pl.duration.toFixed(1)}s</span>
                        {pl.clip.subtitles?.style?.enabled && pl.clip.subtitles.words.length > 0 && (
                          <span className="px-1 rounded bg-emerald-500/25 text-emerald-200 text-[9px] font-sans">
                            CC
                          </span>
                        )}
                      </div>
                    </div>

                    {/* Clickable ◆ Keyframe Diamonds */}
                    {pl.clip.keyframes.map((kf, kfIdx) => {
                      const outElapsed = kf.source_time_based
                        ? (kf.time_secs - pl.clip.trim_start) / speed
                        : kf.time_secs / speed;
                      if (outElapsed < -0.02 || outElapsed > pl.duration + 0.02) return null;
                      const x = Math.max(8, Math.min(w - 8, outElapsed * pxPerSec));
                      return (
                        <button
                          key={kfIdx}
                          type="button"
                          onMouseDown={(e) => e.stopPropagation()}
                          onClick={(e) => {
                            e.stopPropagation();
                            onSelect({ kind: "clip", id: pl.clip.id });
                            onPlayheadChange(pl.start + Math.max(0, Math.min(pl.duration, outElapsed)));
                          }}
                          onContextMenu={(e) => {
                            e.preventDefault();
                            e.stopPropagation();
                            onRemoveKeyframe(pl.clip.id, kfIdx);
                          }}
                          style={{ left: x }}
                          title={`Pan/Zoom Keyframe (${kf.zoom.toFixed(2)}x) — click to jump, right-click to delete`}
                          className="absolute bottom-1 -translate-x-1/2 w-2.5 h-2.5 rotate-45 bg-amber-400 hover:bg-amber-300 border border-black/80 z-20"
                        />
                      );
                    })}

                    {/* Transition badge on incoming cut */}
                    {pl.index > 0 && pl.clip.transition_in !== "none" && (
                      <span
                        title={`Transition: ${TRANSITION_OPTIONS.find((t) => t.id === pl.clip.transition_in)?.label ?? pl.clip.transition_in}`}
                        className="absolute left-2.5 top-1/2 -translate-y-1/2 px-1.5 py-0.5 rounded bg-accent text-[9px] font-bold text-white flex items-center gap-0.5 shadow z-20 pointer-events-none"
                      >
                        <Wand2 className="w-2.5 h-2.5" />
                        FX
                      </span>
                    )}

                    {/* Chunky right trim grip */}
                    <div
                      onMouseDown={(e) => startTrimClip(e, pl.clip, "right")}
                      title="Drag to trim end"
                      className="absolute right-0 top-0 bottom-0 w-2.5 cursor-ew-resize bg-accent/0 group-hover:bg-accent/55 hover:!bg-accent flex items-center justify-center z-20 transition-colors"
                    >
                      <span className="w-0.5 h-5 rounded-full bg-white/80 opacity-0 group-hover:opacity-100" />
                    </div>
                  </div>
                );
              })}

              {/* Drag-reorder violet insertion bar */}
              {insertionBarX !== null && (
                <div
                  style={{ left: insertionBarX }}
                  className="pointer-events-none absolute top-0 bottom-0 w-1 bg-accent shadow-[0_0_8px_rgba(139,108,255,0.9)] z-30"
                />
              )}
            </div>
          </div>

          {/* CLIP AUDIO SUMMARY + EXPANDABLE ISOLATED TRACK SUB-LANES (Game / Discord / Mic) */}
          <div className="h-9 flex border-b border-white/[0.05] relative">
            <div
              style={{ width: TRACK_HEADER_W }}
              className="shrink-0 sticky left-0 z-20 bg-[#13141b] border-r border-white/[0.07] px-2.5 flex items-center justify-between gap-1 text-[11px] font-medium text-sky-300/90"
            >
              <button
                type="button"
                onClick={() => isolatedKinds.length > 0 && setAudioExpanded((v) => !v)}
                className="flex items-center gap-1 truncate text-left"
                title={
                  isolatedKinds.length > 0
                    ? "Expand or collapse isolated Game / Discord / Mic tracks"
                    : "Clip audio"
                }
              >
                {isolatedKinds.length > 0 ? (
                  audioExpanded ? (
                    <ChevronDown className="w-3 h-3 shrink-0" />
                  ) : (
                    <ChevronRight className="w-3 h-3 shrink-0" />
                  )
                ) : (
                  <Volume2 className="w-3.5 h-3.5 shrink-0" />
                )}
                <span className="truncate">Clip Audio</span>
              </button>
            </div>
            <div className="relative flex-1 bg-[#0e1015]">
              {placed.map((pl) => {
                const key = pl.clip.source_clip_id
                  ? `cid:${pl.clip.source_clip_id}`
                  : `path:${pl.clip.file_path}`;
                const peaks = clipWaveforms[key] ?? [];
                return (
                  <div
                    key={`aud-${pl.clip.id}`}
                    onClick={() => onSelect({ kind: "clip", id: pl.clip.id })}
                    style={{
                      left: pl.start * pxPerSec,
                      width: Math.max(24, pl.duration * pxPerSec),
                    }}
                    className={`absolute top-1 bottom-1 rounded-md px-2 overflow-hidden flex items-center gap-1.5 text-[10px] border cursor-pointer ${
                      pl.clip.muted
                        ? "bg-zinc-900/70 border-zinc-800 text-zinc-500 line-through"
                        : "bg-sky-500/12 border-sky-400/30 text-sky-200"
                    }`}
                  >
                    <WaveformBars peaks={peaks} color="#38BDF8" muted={pl.clip.muted} />
                    <span className="relative z-10 flex items-center gap-1 truncate drop-shadow">
                      {pl.clip.muted ? (
                        <VolumeX className="w-3 h-3 shrink-0" />
                      ) : (
                        <Volume2 className="w-3 h-3 shrink-0" />
                      )}
                      <span className="truncate">{pl.clip.label}</span>
                    </span>
                  </div>
                );
              })}
            </div>
          </div>

          {/* Isolated Game / Discord / Mic sub-lanes when expanded */}
          {audioExpanded &&
            isolatedKinds.map((laneMeta) => (
              <div
                key={`iso-${laneMeta.kind}`}
                className="h-8 flex border-b border-white/[0.04] relative"
              >
                <div
                  style={{ width: TRACK_HEADER_W }}
                  className="shrink-0 sticky left-0 z-20 bg-[#111218] border-r border-white/[0.07] pl-6 pr-2.5 flex items-center gap-1.5 text-[10.5px] font-medium text-zinc-300"
                >
                  <span
                    className="w-2 h-2 rounded-full shrink-0"
                    style={{ backgroundColor: laneMeta.color }}
                  />
                  <span className="truncate">{laneMeta.label}</span>
                </div>
                <div className="relative flex-1 bg-[#0c0e13]">
                  {placed.map((pl) => {
                    const mix = pl.clip.audio_tracks?.find((t) => t.kind === laneMeta.kind);
                    if (!mix) return null;
                    const cid = pl.clip.source_clip_id;
                    const peaks = cid ? trackWaveforms[cid]?.[mix.track_id] ?? [] : [];
                    const isMuted = pl.clip.muted || mix.muted;
                    return (
                      <div
                        key={`iso-${pl.clip.id}-${mix.track_id}`}
                        onClick={() => onSelect({ kind: "clip", id: pl.clip.id })}
                        style={{
                          left: pl.start * pxPerSec,
                          width: Math.max(24, pl.duration * pxPerSec),
                          borderColor: isMuted ? "rgba(63,63,70,0.5)" : `${laneMeta.color}48`,
                          backgroundColor: isMuted ? "rgba(24,24,27,0.6)" : `${laneMeta.color}14`,
                        }}
                        className="absolute top-0.5 bottom-0.5 rounded px-1.5 overflow-hidden flex items-center justify-between gap-1 text-[9.5px] border cursor-pointer"
                      >
                        <WaveformBars peaks={peaks} color={laneMeta.color} muted={isMuted} />
                        <span className="relative z-10 truncate text-zinc-200 drop-shadow">
                          {Math.round(mix.volume * 100)}%
                        </span>
                        <button
                          type="button"
                          onClick={(e) => {
                            e.stopPropagation();
                            onToggleClipTrackMute(pl.clip.id, mix.track_id);
                          }}
                          title={mix.muted ? `Unmute ${laneMeta.label}` : `Mute ${laneMeta.label}`}
                          className="relative z-10 p-0.5 rounded bg-black/50 hover:bg-black/80 text-zinc-200"
                        >
                          {isMuted ? (
                            <VolumeX className="w-2.5 h-2.5 text-rose-400" />
                          ) : (
                            <Volume2 className="w-2.5 h-2.5" />
                          )}
                        </button>
                      </div>
                    );
                  })}
                </div>
              </div>
            ))}

          {/* MUSIC & SFX LANES (dynamic + real waveforms + left/right trim) */}
          {Array.from({ length: audioLaneCount }, (_, lane) => {
            const laneAudio = audioClips.filter((a) => (a.lane ?? 0) === lane);
            return (
              <div
                key={`mus-lane-${lane}`}
                className="h-10 flex border-b border-white/[0.05] relative"
              >
                <div
                  style={{ width: TRACK_HEADER_W }}
                  className="shrink-0 sticky left-0 z-20 bg-[#13141b] border-r border-white/[0.07] px-2.5 flex items-center justify-between gap-1 text-[11px] font-medium text-emerald-300/90"
                >
                  <div className="flex items-center gap-1.5 truncate">
                    <Music className="w-3.5 h-3.5 shrink-0" />
                    <span className="truncate">
                      {audioLaneCount > 1 ? `Music & SFX ${lane + 1}` : "Music & SFX"}
                    </span>
                  </div>
                  {lane === 0 && (
                    <button
                      type="button"
                      onClick={() => setExtraAudioLanes((n) => Math.min(4, n + 1))}
                      title="Add another Music & SFX lane"
                      className="p-0.5 rounded text-zinc-500 hover:text-emerald-300 hover:bg-white/[0.06]"
                    >
                      <Plus className="w-3 h-3" />
                    </button>
                  )}
                </div>
                <div className="relative flex-1 bg-[#0e1014]">
                  {laneAudio.map((ac) => {
                    const isSel = selection?.kind === "audio" && selection.id === ac.id;
                    const peaks = musicWaveforms[ac.file_path] ?? [];
                    return (
                      <div
                        key={ac.id}
                        onMouseDown={(e) => startDragAudio(e, ac, "move")}
                        onContextMenu={(e) => {
                          e.preventDefault();
                          onSelect({ kind: "audio", id: ac.id });
                          setContextMenu({
                            x: e.clientX,
                            y: e.clientY,
                            items: [
                              {
                                kind: "command",
                                label: ac.muted ? "Unmute Track" : "Mute Track",
                                icon: ac.muted ? Volume2 : VolumeX,
                                run: () => onToggleAudioMute(ac.id),
                              },
                              { kind: "separator" },
                              {
                                kind: "command",
                                label: "Delete Audio Track",
                                icon: Trash2,
                                danger: true,
                                shortcut: "Del",
                                run: () => onDeleteAudio(ac.id),
                              },
                            ],
                          });
                        }}
                        style={{
                          left: ac.start_secs * pxPerSec,
                          width: Math.max(32, ac.duration_secs * pxPerSec),
                        }}
                        className={`group absolute top-1 bottom-1 rounded-md px-2.5 overflow-hidden flex items-center justify-between gap-1 text-[11px] font-medium cursor-grab active:cursor-grabbing border ${
                          ac.muted
                            ? "bg-zinc-900/70 border-zinc-800 text-zinc-500 line-through"
                            : isSel
                            ? "bg-emerald-500/25 border-emerald-400 text-emerald-100 z-10"
                            : "bg-emerald-500/14 border-emerald-500/35 text-emerald-200 hover:border-emerald-400/70"
                        }`}
                      >
                        <WaveformBars peaks={peaks} color="#34D399" muted={ac.muted} />
                        {/* Left trim handle (adjusts trim_start + start_secs) */}
                        <div
                          onMouseDown={(e) => startDragAudio(e, ac, "left")}
                          title="Drag to trim audio start"
                          className="absolute left-0 top-0 bottom-0 w-2 cursor-ew-resize hover:bg-emerald-300/70 z-20"
                        />
                        <span className="relative z-10 truncate pointer-events-none drop-shadow">
                          {ac.label}
                        </span>
                        {ac.auto_duck && (
                          <span className="relative z-10 text-[9px] px-1 rounded bg-black/55 text-emerald-300 shrink-0 pointer-events-none">
                            Auto-lower
                          </span>
                        )}
                        {/* Right trim handle */}
                        <div
                          onMouseDown={(e) => startDragAudio(e, ac, "right")}
                          title="Drag to trim audio end"
                          className="absolute right-0 top-0 bottom-0 w-2 cursor-ew-resize hover:bg-emerald-300/70 z-20"
                        />
                      </div>
                    );
                  })}
                </div>
              </div>
            );
          })}

          {/* Beat Marker vertical subtle guide lines */}
          {beatMarkers.map((m, idx) => (
            <div
              key={`bline-${m}-${idx}`}
              style={{ left: TRACK_HEADER_W + m * pxPerSec }}
              className="pointer-events-none absolute top-7 bottom-0 w-px border-l border-dashed border-amber-400/35 z-10"
            />
          ))}

          {/* Playhead vertical line */}
          <div
            style={{ left: TRACK_HEADER_W + playhead * pxPerSec }}
            className="pointer-events-none absolute top-0 bottom-0 w-[2px] bg-rose-500 z-30"
          >
            <div className="w-3 h-3 -ml-[5px] bg-rose-500 rounded-b-sm" />
          </div>
        </div>
      </div>

      {/* Right-click context menu */}
      {contextMenu && (
        <ContextMenu
          x={contextMenu.x}
          y={contextMenu.y}
          items={contextMenu.items}
          onClose={() => setContextMenu(null)}
        />
      )}
    </section>
  );
});
