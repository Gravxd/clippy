import { useEffect, useRef, useState, type MutableRefObject } from "react";
import { listen } from "@tauri-apps/api/event";
import {
  AlertTriangle,
  ArrowLeft,
  Bookmark,
  Camera,
  Captions,
  ChevronLeft,
  ChevronRight,
  Copy,
  Download,
  Eye,
  EyeOff,
  Film,
  FolderOpen,
  Gamepad2,
  Headphones,
  LayoutList,
  Loader2,
  Maximize2,
  Mic,
  Minimize2,
  Music,
  Pause,
  Pencil,
  Play,
  Redo2,
  RotateCcw,
  Save,
  Scissors,
  Sliders,
  Trash2,
  Undo2,
  Volume2,
  VolumeX,
  X,
  Zap,
} from "lucide-react";
import type {
  AspectRatio,
  AudioTrackKind,
  BookmarkEntry,
  BookmarkKind,
  ClipEdits,
  ClipRecord,
  CutRange,
  ExportTargetSize,
  ExtractedTrackFile,
  PrivacyBox,
  PrivacyBoxStyle,
  SubtitleStyle,
  SubtitleWord,
} from "../types";
import { api, formatBytes, formatDuration, formatEventSummary } from "../api";
import { Select } from "./Select";
import { ConfirmModal } from "./ConfirmModal";
import { TimelineTrimmer } from "./TimelineTrimmer";
import { StudioTimeline } from "./StudioTimeline";
import { splitDeviceLabel } from "./AudioDevicePicker";
import { ToggleSwitch } from "./ToggleSwitch";
import {
  DEFAULT_SUBTITLE_STYLE,
  SubtitleLiveOverlay,
  SubtitlePanel,
} from "./SubtitlePanel";
import { PrivacyBoxOverlay, PrivacyPanel } from "./PrivacyRedaction";
import { GifMakerModal } from "./GifMakerModal";
import { AudioExportModal } from "./AudioExportModal";

interface ClipEditorProps {
  clip: ClipRecord;
  gameIconUrl?: string | null;
  defaultExportDir: string;
  exportWatermark?: boolean;
  onToggleExportWatermark?: (enabled: boolean) => void;
  onBack: () => void;
  hasPrev?: boolean;
  hasNext?: boolean;
  clipPositionLabel?: string | null;
  onPrevClip?: () => void;
  onNextClip?: () => void;
  onUpdated: () => void;
  onNotify: (msg: string) => void;
  onRequestDelete: (clip: ClipRecord) => void;
  onOpenInClippyCut?: (clip: ClipRecord) => void;
  onEditorModeChange?: (active: boolean) => void;
  onDirtyChange?: (dirty: boolean) => void;
  saveActionRef?: MutableRefObject<(() => Promise<boolean>) | null>;
}

function serializeEditsState(
  e: ClipEdits,
  clipTitle: string,
  subWords: SubtitleWord[],
  subStyle: SubtitleStyle,
  extra?: {
    aspectRatio: AspectRatio;
    cropX: number;
    splitCamX: number;
    splitCamY: number;
    speed: number;
    audioFade: boolean;
    splitPoints: number[];
    bookmarkEntries: BookmarkEntry[];
  }
): string {
  const vols = Object.entries(e.track_volumes)
    .filter(([, v]) => Math.abs(v - 1) > 0.001)
    .sort(([a], [b]) => a.localeCompare(b))
    .map(([k, v]) => [k, Number(v.toFixed(2))]);
  const mutes = Object.entries(e.track_mutes)
    .filter(([, v]) => Boolean(v))
    .map(([k]) => k)
    .sort();
  const cuts = (e.cut_ranges ?? []).map((c) => [
    Number(c.start.toFixed(2)),
    Number(c.end.toFixed(2)),
  ]);
  const pboxes = (e.privacy_boxes ?? []).map((b) => [
    b.id,
    Number(b.x.toFixed(3)),
    Number(b.y.toFixed(3)),
    Number(b.w.toFixed(3)),
    Number(b.h.toFixed(3)),
    b.style,
  ]);
  const subs =
    subWords.length > 0
      ? {
          w: subWords.map((w) => [
            w.text,
            Number(w.start_secs.toFixed(2)),
            Number(w.end_secs.toFixed(2)),
          ]),
          st: subStyle,
        }
      : null;
  const ar = extra?.aspectRatio ?? e.aspect_ratio ?? "original";
  const cx = Number((extra?.cropX ?? e.crop_x ?? 0.5).toFixed(3));
  const scx = Number((extra?.splitCamX ?? e.split_cam_x ?? 0.85).toFixed(3));
  const scy = Number((extra?.splitCamY ?? e.split_cam_y ?? 0.82).toFixed(3));
  const sp = Number((extra?.speed ?? e.speed ?? 1).toFixed(2));
  const fade = extra ? extra.audioFade : (e.fade_in_secs ?? 0) > 0.05;
  const spPts = (extra?.splitPoints ?? e.split_points ?? []).map((p) =>
    Number(p.toFixed(2))
  );
  const bms = (extra?.bookmarkEntries ?? e.bookmark_entries ?? []).map((b) => [
    Number(b.time_secs.toFixed(2)),
    b.kind,
    b.note,
  ]);
  return JSON.stringify({
    t: clipTitle.trim(),
    s: Number((e.trim_start ?? 0).toFixed(2)),
    e: e.trim_end === null ? null : Number(e.trim_end.toFixed(2)),
    v: vols,
    m: mutes,
    c: cuts,
    pb: pboxes,
    sub: subs,
    ar,
    cx,
    scx,
    scy,
    sp,
    fade,
    spPts,
    bms,
  });
}

interface TrackAudioNode {
  audio: HTMLAudioElement;
  gain: GainNode;
  analyser: AnalyserNode;
}

const BOOKMARK_KINDS: { id: BookmarkKind; label: string; dot: string }[] = [
  { id: "highlight", label: "Highlight", dot: "bg-amber-400" },
  { id: "kill", label: "Kill", dot: "bg-emerald-400" },
  { id: "death", label: "Death", dot: "bg-rose-400" },
  { id: "mistake", label: "Mistake", dot: "bg-sky-400" },
  { id: "event", label: "Event", dot: "bg-violet-400" },
];

// Kinds written by newer integrations fall back to a plain highlight.
function bookmarkKindMeta(kind: string | undefined) {
  return BOOKMARK_KINDS.find((k) => k.id === kind) ?? BOOKMARK_KINDS[0];
}

function cleanTrackLabel(raw: string): string {
  const trimmed = raw.trim();
  const open = trimmed.indexOf("(");
  if (open > 0) {
    const prefix = trimmed.slice(0, open).trim().toLowerCase();
    if (
      [
        "headphones",
        "headset earphone",
        "headset microphone",
        "speakers",
        "microphone",
        "line",
        "line in",
      ].includes(prefix)
    ) {
      const close = trimmed.lastIndexOf(")");
      const rawInner =
        close > open + 1
          ? trimmed.slice(open + 1, close)
          : trimmed.slice(open + 1).replace(/\.{3}$/, "");
      const inner = rawInner.trim().replace(/^\d+-\s*/, "");
      if (inner) return inner;
    }
  }
  return trimmed;
}

function trackAccent(kind: AudioTrackKind) {
  switch (kind) {
    case "game":
      return { icon: Gamepad2, color: "text-accent", bg: "bg-accent/15" };
    case "comms":
      return { icon: Headphones, color: "text-sky-400", bg: "bg-sky-500/15" };
    case "mic":
      return { icon: Mic, color: "text-emerald-400", bg: "bg-emerald-500/15" };
    default:
      return { icon: Volume2, color: "text-zinc-300", bg: "bg-zinc-700/30" };
  }
}

export function ClipEditor({
  clip,
  gameIconUrl = null,
  defaultExportDir,
  exportWatermark = true,
  onToggleExportWatermark,
  onBack,
  hasPrev = false,
  hasNext = false,
  clipPositionLabel = null,
  onPrevClip,
  onNextClip,
  onUpdated,
  onNotify,
  onRequestDelete,
  onOpenInClippyCut,
  onEditorModeChange,
  onDirtyChange,
  saveActionRef,
}: ClipEditorProps) {
  const videoRef = useRef<HTMLVideoElement | null>(null);
  const videoContainerRef = useRef<HTMLDivElement | null>(null);
  const titleInputRef = useRef<HTMLInputElement | null>(null);
  const audioCtxRef = useRef<AudioContext | null>(null);
  const trackNodesRef = useRef<Record<string, TrackAudioNode>>({});

  const [title, setTitle] = useState(clip.title);
  const [filmstripUrl, setFilmstripUrl] = useState<string | null>(null);
  const [waveform, setWaveform] = useState<number[]>([]);
  const [trackWaveforms, setTrackWaveforms] = useState<Record<string, number[]>>({});
  const [liveTrackLevels, setLiveTrackLevels] = useState<Record<string, number>>({});
  const [tracks, setTracks] = useState<ExtractedTrackFile[]>([]);
  const [loadingTracks, setLoadingTracks] = useState(true);
  const [multiTrackReady, setMultiTrackReady] = useState(false);
  const [editorMode, setEditorMode] = useState(false);
  const [dockHeight, setDockHeight] = useState<number | null>(null);
  const [isFullscreen, setIsFullscreen] = useState(false);
  const [hideSilentMixer, setHideSilentMixer] = useState(false);
  const [bookmarks, setBookmarks] = useState<number[]>(() => [...(clip.bookmarks ?? [])]);
  const [bookmarkEntries, setBookmarkEntries] = useState<BookmarkEntry[]>(() => {
    const saved = clip.edits.bookmark_entries ?? [];
    return (clip.bookmarks ?? []).map((t) => {
      const match = saved.find((b) => Math.abs(b.time_secs - t) < 0.25);
      return match ?? { time_secs: t, kind: "highlight", note: "" };
    });
  });
  const [newBmKind, setNewBmKind] = useState<BookmarkKind>("highlight");
  const [bookmarksOpen, setBookmarksOpen] = useState(false);
  const [extractingBmIdx, setExtractingBmIdx] = useState<number | null>(null);
  const bookmarksMenuRef = useRef<HTMLDivElement | null>(null);
  const bookmarkNotes = bookmarks.map(
    (bm) => bookmarkEntries.find((b) => Math.abs(b.time_secs - bm) < 0.25)?.note ?? ""
  );
  const [splitPoints, setSplitPoints] = useState<number[]>(() => [
    ...(clip.edits.split_points ?? []),
  ]);

  const [playing, setPlaying] = useState(false);
  const [currentTime, setCurrentTime] = useState(clip.edits.trim_start || 0);
  const [duration, setDuration] = useState(clip.duration_secs || 30);

  const [edits, setEdits] = useState<ClipEdits>(() => ({
    trim_start: clip.edits.trim_start ?? 0,
    trim_end: clip.edits.trim_end ?? clip.duration_secs,
    track_volumes: { ...clip.edits.track_volumes },
    track_mutes: { ...clip.edits.track_mutes },
    cut_ranges: [...(clip.edits.cut_ranges ?? [])],
    subtitles: clip.edits.subtitles ?? null,
    privacy_boxes: (clip.edits.privacy_boxes ?? []).map((b) => ({ ...b })),
  }));

  const [subtitleWords, setSubtitleWords] = useState<SubtitleWord[]>(
    () => clip.edits.subtitles?.words ?? []
  );
  const [subtitleStyle, setSubtitleStyle] = useState<SubtitleStyle>(
    () => clip.edits.subtitles?.style ?? DEFAULT_SUBTITLE_STYLE
  );

  const [savedSnapshot, setSavedSnapshot] = useState<string>(() =>
    serializeEditsState(
      {
        trim_start: clip.edits.trim_start ?? 0,
        trim_end: clip.edits.trim_end ?? clip.duration_secs,
        track_volumes: { ...clip.edits.track_volumes },
        track_mutes: { ...clip.edits.track_mutes },
        cut_ranges: [...(clip.edits.cut_ranges ?? [])],
        privacy_boxes: (clip.edits.privacy_boxes ?? []).map((b) => ({ ...b })),
      },
      clip.title,
      clip.edits.subtitles?.words ?? [],
      clip.edits.subtitles?.style ?? DEFAULT_SUBTITLE_STYLE,
      {
        aspectRatio: (clip.edits.aspect_ratio as AspectRatio | undefined) ?? "original",
        cropX: clip.edits.crop_x ?? 0.5,
        splitCamX: clip.edits.split_cam_x ?? 0.85,
        splitCamY: clip.edits.split_cam_y ?? 0.82,
        speed: clip.edits.speed ?? 1,
        audioFade: (clip.edits.fade_in_secs ?? 0) > 0.05,
        splitPoints: [...(clip.edits.split_points ?? [])],
        bookmarkEntries:
          clip.edits.bookmark_entries && clip.edits.bookmark_entries.length > 0
            ? clip.edits.bookmark_entries.map((b) => ({ ...b }))
            : (clip.bookmarks ?? []).map((t) => ({
                time_secs: t,
                kind: "highlight",
                note: "",
              })),
      }
    )
  );
  const [pendingLeaveAction, setPendingLeaveAction] = useState<
    "back" | "prev" | "next" | null
  >(null);

  const [exportPreset, setExportPreset] =
    useState<ExportTargetSize>("original");
  const [aspectRatio, setAspectRatio] = useState<AspectRatio>(
    () => (clip.edits.aspect_ratio as AspectRatio | undefined) ?? "original"
  );
  const [cropX, setCropX] = useState<number>(() => clip.edits.crop_x ?? 0.5);
  const [splitCamX, setSplitCamX] = useState<number>(
    () => clip.edits.split_cam_x ?? 0.85
  );
  const [splitCamY, setSplitCamY] = useState<number>(
    () => clip.edits.split_cam_y ?? 0.82
  );
  const [speed, setSpeed] = useState<number>(() => clip.edits.speed ?? 1);
  const [audioFade, setAudioFade] = useState<boolean>(
    () => (clip.edits.fade_in_secs ?? 0) > 0.05
  );
  const [rightTab, setRightTab] = useState<"audio" | "subtitles">("audio");
  const [editorInspectorTab, setEditorInspectorTab] = useState<"subtitles" | "privacy">("subtitles");
  const [undoStack, setUndoStack] = useState<ClipEdits[]>([]);
  const [redoStack, setRedoStack] = useState<ClipEdits[]>([]);
  const [saving, setSaving] = useState(false);
  const [exportingMode, setExportingMode] = useState<"export" | "copy" | null>(
    null
  );
  const [exportProgress, setExportProgress] = useState<number>(0);
  const activeExportJobRef = useRef<string | null>(null);
  const cropDragMovedRef = useRef(false);
  const [gifModalOpen, setGifModalOpen] = useState(false);
  const [audioModalOpen, setAudioModalOpen] = useState(false);
  const [grabbingFrame, setGrabbingFrame] = useState(false);
  const [confirmResetOpen, setConfirmResetOpen] = useState(false);

  useEffect(() => {
    setTitle(clip.title);
  }, [clip.title]);

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    listen<{ job_id: string; percent: number }>("export-progress", (ev) => {
      if (activeExportJobRef.current && ev.payload.job_id === activeExportJobRef.current) {
        setExportProgress(Math.round(ev.payload.percent));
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

  useEffect(() => {
    const initialEdits: ClipEdits = {
      trim_start: clip.edits.trim_start ?? 0,
      trim_end: clip.edits.trim_end ?? clip.duration_secs,
      track_volumes: { ...clip.edits.track_volumes },
      track_mutes: { ...clip.edits.track_mutes },
      cut_ranges: [...(clip.edits.cut_ranges ?? [])],
      subtitles: clip.edits.subtitles ?? null,
      privacy_boxes: (clip.edits.privacy_boxes ?? []).map((b) => ({ ...b })),
      aspect_ratio: clip.edits.aspect_ratio ?? "original",
      crop_x: clip.edits.crop_x ?? 0.5,
      split_cam_x: clip.edits.split_cam_x ?? 0.85,
      split_cam_y: clip.edits.split_cam_y ?? 0.82,
      speed: clip.edits.speed ?? 1,
      fade_in_secs: clip.edits.fade_in_secs ?? 0,
      fade_out_secs: clip.edits.fade_out_secs ?? 0,
      split_points: [...(clip.edits.split_points ?? [])],
      bookmark_entries: [...(clip.edits.bookmark_entries ?? [])],
    };
    const initWords = clip.edits.subtitles?.words ?? [];
    const initStyle = clip.edits.subtitles?.style ?? DEFAULT_SUBTITLE_STYLE;
    const initAr = (clip.edits.aspect_ratio as AspectRatio | undefined) ?? "original";
    const initCropX = clip.edits.crop_x ?? 0.5;
    const initSplitCamX = clip.edits.split_cam_x ?? 0.85;
    const initSplitCamY = clip.edits.split_cam_y ?? 0.82;
    const initSpeed = clip.edits.speed ?? 1;
    const initFade = (clip.edits.fade_in_secs ?? 0) > 0.05;
    const initSplits = [...(clip.edits.split_points ?? [])];
    const savedBms = clip.edits.bookmark_entries ?? [];
    const initBmEntries: BookmarkEntry[] = (clip.bookmarks ?? []).map((t) => {
      const m = savedBms.find((b) => Math.abs(b.time_secs - t) < 0.25);
      return m ?? { time_secs: t, kind: "highlight", note: "" };
    });
    setEdits(initialEdits);
    setSubtitleWords(initWords);
    setSubtitleStyle(initStyle);
    setAspectRatio(initAr);
    setCropX(initCropX);
    setSplitCamX(initSplitCamX);
    setSplitCamY(initSplitCamY);
    setSpeed(initSpeed);
    setAudioFade(initFade);
    setSplitPoints(initSplits);
    setBookmarkEntries(initBmEntries);
    setSavedSnapshot(
      serializeEditsState(initialEdits, clip.title, initWords, initStyle, {
        aspectRatio: initAr,
        cropX: initCropX,
        splitCamX: initSplitCamX,
        splitCamY: initSplitCamY,
        speed: initSpeed,
        audioFade: initFade,
        splitPoints: initSplits,
        bookmarkEntries: initBmEntries,
      })
    );
    setUndoStack([]);
    setRedoStack([]);
  }, [clip.id]);

  useEffect(() => {
    onEditorModeChange?.(editorMode);
  }, [editorMode, onEditorModeChange]);

  useEffect(() => {
    return () => {
      onEditorModeChange?.(false);
      onDirtyChange?.(false);
      if (saveActionRef) saveActionRef.current = null;
    };
  }, [onEditorModeChange, onDirtyChange, saveActionRef]);

  useEffect(() => {
    const onFs = () => {
      setIsFullscreen(Boolean(document.fullscreenElement));
    };
    document.addEventListener("fullscreenchange", onFs);
    return () => document.removeEventListener("fullscreenchange", onFs);
  }, []);

  const toggleFullscreen = () => {
    const el = videoContainerRef.current;
    if (!el) return;
    if (document.fullscreenElement) {
      document.exitFullscreen().catch(() => {});
    } else {
      el.requestFullscreen().catch(() => {});
    }
  };

  useEffect(() => {
    setBookmarks([...(clip.bookmarks ?? [])]);
  }, [clip.id, clip.bookmarks]);

  // Generate/load cached 10-frame horizontal filmstrip + audio waveform peaks (mixed + per-track)
  useEffect(() => {
    let cancelled = false;
    setFilmstripUrl(null);
    setWaveform([]);
    setTrackWaveforms({});
    api
      .prepareClipFilmstrip(clip.id)
      .then((path) => {
        if (!cancelled) setFilmstripUrl(api.mediaUrl(path));
      })
      .catch(() => {});
    api
      .prepareClipWaveform(clip.id, 140)
      .then((peaks) => {
        if (!cancelled) setWaveform(peaks);
      })
      .catch(() => {});
    api
      .prepareClipTrackWaveforms(clip.id, 140)
      .then((map) => {
        if (!cancelled) setTrackWaveforms(map);
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [clip.id]);

  // Extract isolated audio tracks via fast stream-copy (-c:a copy) and wire Web Audio GainNodes
  useEffect(() => {
    let cancelled = false;
    setLoadingTracks(true);
    setMultiTrackReady(false);

    api
      .prepareClipAudioTracks(clip.id)
      .then((extracted) => {
        if (cancelled) return;
        setTracks(extracted);

        const ctx = new AudioContext();
        audioCtxRef.current = ctx;
        const nodes: Record<string, TrackAudioNode> = {};

        for (const t of extracted) {
          const el = new Audio(api.mediaUrl(t.file_path));
          el.crossOrigin = "anonymous";
          el.preload = "auto";
          const src = ctx.createMediaElementSource(el);
          const gain = ctx.createGain();
          const analyser = ctx.createAnalyser();
          analyser.fftSize = 256;
          analyser.smoothingTimeConstant = 0.65;
          const muted = edits.track_mutes[t.track_id] ?? false;
          const vol = edits.track_volumes[t.track_id] ?? 1.0;
          gain.gain.value = muted ? 0 : vol;
          src.connect(gain).connect(analyser).connect(ctx.destination);
          nodes[t.track_id] = { audio: el, gain, analyser };
        }

        trackNodesRef.current = nodes;
        setMultiTrackReady(extracted.length > 0);
      })
      .catch(() => {
        setMultiTrackReady(false);
      })
      .finally(() => {
        if (!cancelled) setLoadingTracks(false);
      });

    return () => {
      cancelled = true;
      Object.values(trackNodesRef.current).forEach((n) => {
        n.audio.pause();
        n.audio.src = "";
      });
      trackNodesRef.current = {};
      audioCtxRef.current?.close().catch(() => {});
      audioCtxRef.current = null;
    };
  }, [clip.id]);

  useEffect(() => {
    for (const [trackId, node] of Object.entries(trackNodesRef.current)) {
      const muted = edits.track_mutes[trackId] ?? false;
      const vol = edits.track_volumes[trackId] ?? 1.0;
      node.gain.gain.value = muted ? 0 : vol;
    }
  }, [edits.track_mutes, edits.track_volumes]);

  // Live per-track VU metering during playback via Web Audio AnalyserNode
  useEffect(() => {
    if (!playing || !multiTrackReady) {
      setLiveTrackLevels({});
      return;
    }
    const buf = new Float32Array(128);
    const interval = setInterval(() => {
      const next: Record<string, number> = {};
      for (const [id, node] of Object.entries(trackNodesRef.current)) {
        node.analyser.getFloatTimeDomainData(buf);
        let peak = 0;
        for (let i = 0; i < buf.length; i++) {
          const a = Math.abs(buf[i]);
          if (a > peak) peak = a;
        }
        next[id] = Math.min(1, peak * 1.4);
      }
      setLiveTrackLevels(next);
    }, 75);
    return () => clearInterval(interval);
  }, [playing, multiTrackReady]);

  const cloneEdits = (e: ClipEdits): ClipEdits => ({
    trim_start: e.trim_start,
    trim_end: e.trim_end,
    track_volumes: { ...e.track_volumes },
    track_mutes: { ...e.track_mutes },
    cut_ranges: (e.cut_ranges ?? []).map((c) => ({ ...c })),
    privacy_boxes: (e.privacy_boxes ?? []).map((b) => ({ ...b })),
  });

  const privacyBoxes = edits.privacy_boxes ?? [];

  const handleAddPrivacyBox = () => {
    pushUndoSnapshot();
    const offset = (privacyBoxes.length % 4) * 0.04;
    const nextBox: PrivacyBox = {
      id: `pb_${Date.now()}_${Math.random().toString(36).slice(2, 6)}`,
      x: Number(Math.min(0.7, 0.06 + offset).toFixed(3)),
      y: Number(Math.min(0.75, 0.68 - offset).toFixed(3)),
      w: 0.26,
      h: 0.16,
      style: "frosted",
    };
    setEdits((prev) => ({
      ...prev,
      privacy_boxes: [...(prev.privacy_boxes ?? []), nextBox],
    }));
  };

  const handleChangePrivacyBoxes = (next: PrivacyBox[]) => {
    setEdits((prev) => ({ ...prev, privacy_boxes: next }));
  };

  const handleChangePrivacyBoxStyle = (id: string, style: PrivacyBoxStyle) => {
    pushUndoSnapshot();
    setEdits((prev) => ({
      ...prev,
      privacy_boxes: (prev.privacy_boxes ?? []).map((b) =>
        b.id === id ? { ...b, style } : b
      ),
    }));
  };

  const handleRemovePrivacyBox = (id: string) => {
    pushUndoSnapshot();
    setEdits((prev) => ({
      ...prev,
      privacy_boxes: (prev.privacy_boxes ?? []).filter((b) => b.id !== id),
    }));
  };

  const handleClearPrivacyBoxes = () => {
    pushUndoSnapshot();
    setEdits((prev) => ({ ...prev, privacy_boxes: [] }));
  };

  const pushUndoSnapshot = (snapshot: ClipEdits = edits) => {
    setUndoStack((prev) => [...prev.slice(-39), cloneEdits(snapshot)]);
    setRedoStack([]);
  };

  const handleUndo = () => {
    setUndoStack((prev) => {
      if (prev.length === 0) return prev;
      const last = prev[prev.length - 1];
      setRedoStack((r) => [...r.slice(-39), cloneEdits(edits)]);
      setEdits(cloneEdits(last));
      return prev.slice(0, -1);
    });
  };

  const handleRedo = () => {
    setRedoStack((prev) => {
      if (prev.length === 0) return prev;
      const next = prev[prev.length - 1];
      setUndoStack((u) => [...u.slice(-39), cloneEdits(edits)]);
      setEdits(cloneEdits(next));
      return prev.slice(0, -1);
    });
  };

  useEffect(() => {
    if (videoRef.current) {
      videoRef.current.playbackRate = speed;
    }
    Object.values(trackNodesRef.current).forEach(({ audio }) => {
      audio.playbackRate = speed;
    });
  }, [speed, multiTrackReady]);

  const trimStart = edits.trim_start;
  const trimEnd = edits.trim_end ?? duration;
  const cutRanges = edits.cut_ranges ?? [];

  const handleSplitAtPlayhead = () => {
    if (currentTime <= trimStart + 0.25 || currentTime >= trimEnd - 0.25) {
      onNotify("Move the playhead inside the clip to split");
      return;
    }
    setSplitPoints((prev) => {
      if (prev.some((p) => Math.abs(p - currentTime) < 0.25)) return prev;
      return [...prev, Number(currentTime.toFixed(2))].sort((a, b) => a - b);
    });
    if (!editorMode) setEditorMode(true);
    onNotify("Split added. Hover any segment to cut it out.");
  };

  const handleToggleSegmentCut = (segStart: number, segEnd: number) => {
    pushUndoSnapshot();
    const mid = (segStart + segEnd) / 2;
    setEdits((prev) => {
      const existing = prev.cut_ranges ?? [];
      const alreadyCut = existing.some((c) => mid >= c.start && mid <= c.end);
      const nextCuts: CutRange[] = alreadyCut
        ? existing.filter((c) => !(mid >= c.start && mid <= c.end))
        : [...existing, { start: segStart, end: segEnd }].sort(
            (a, b) => a.start - b.start
          );
      return { ...prev, cut_ranges: nextCuts };
    });
  };

  const handleAddBookmark = async (kind: BookmarkKind = newBmKind) => {
    const t = Number(currentTime.toFixed(2));
    if (bookmarks.some((b) => Math.abs(b - t) < 0.25)) return;
    const next = [...bookmarks, t].sort((a, b) => a - b);
    const nextEntries: BookmarkEntry[] = [
      ...bookmarkEntries,
      { time_secs: t, kind, note: "" },
    ].sort((a, b) => a.time_secs - b.time_secs);
    setBookmarks(next);
    setBookmarkEntries(nextEntries);
    await api.updateClipBookmarks(clip.id, next).catch(() => {});
    onUpdated();
    onNotify(`Added ${kind} bookmark`);
  };

  const handleRemoveBookmark = async (index: number) => {
    const removedTime = bookmarks[index];
    const next = bookmarks.filter((_, i) => i !== index);
    const nextEntries = bookmarkEntries.filter(
      (b) => Math.abs(b.time_secs - removedTime) > 0.25
    );
    setBookmarks(next);
    setBookmarkEntries(nextEntries);
    await api.updateClipBookmarks(clip.id, next).catch(() => {});
    onUpdated();
    onNotify("Bookmark removed");
  };

  const jumpToBookmark = (direction: "prev" | "next") => {
    if (bookmarks.length === 0) return;
    const sorted = [...bookmarks].sort((a, b) => a - b);
    if (direction === "next") {
      const target = sorted.find((t) => t > currentTime + 0.15) ?? sorted[0];
      seekTo(target);
    } else {
      const earlier = sorted.filter((t) => t < currentTime - 0.15);
      const target =
        earlier.length > 0 ? earlier[earlier.length - 1] : sorted[sorted.length - 1];
      seekTo(target);
    }
  };

  const stepExactFrame = (deltaFrames: number) => {
    const v = videoRef.current;
    if (v && !v.paused) {
      v.pause();
      syncAllAudioTo(v.currentTime, false);
      setPlaying(false);
    }
    const fps = Math.max(15, clip.fps || 60);
    seekTo(currentTime + deltaFrames / fps);
  };

  const handleExtractBookmark = async (bmSecs: number, index: number) => {
    setExtractingBmIdx(index);
    try {
      const created = await api.extractBookmarkClip(clip.id, bmSecs, 15);
      onUpdated();
      onNotify(
        `Saved ${Math.round(created.duration_secs)}s highlight clip at ${formatDuration(bmSecs)}`
      );
    } catch (e) {
      onNotify(`Could not save bookmark clip: ${String(e)}`);
    } finally {
      setExtractingBmIdx(null);
    }
  };

  useEffect(() => {
    if (!bookmarksOpen) return;
    const onDown = (e: MouseEvent) => {
      if (
        bookmarksMenuRef.current &&
        !bookmarksMenuRef.current.contains(e.target as Node)
      ) {
        setBookmarksOpen(false);
      }
    };
    window.addEventListener("mousedown", onDown);
    return () => window.removeEventListener("mousedown", onDown);
  }, [bookmarksOpen]);

  const previewTrim = () => {
    const v = videoRef.current;
    if (!v) return;
    v.currentTime = trimStart;
    setCurrentTime(trimStart);
    v.play().catch(() => {});
    syncAllAudioTo(trimStart, true);
    setPlaying(true);
  };

  // Keyboard shortcuts when editing:
  // Space play/pause, Left/Right nudge, ,/. exact 1-frame step, [/] prev/next bookmark,
  // I/O trim bounds, S split, B bookmark, Ctrl+Z/Y undo/redo.
  // Safely guarded when typing, focusing controls, or inside any modal dialog.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (pendingLeaveAction !== null) {
        if (e.key === "Escape") {
          e.preventDefault();
          setPendingLeaveAction(null);
        }
        return;
      }
      if (gifModalOpen || audioModalOpen || confirmResetOpen) return;

      const target = e.target as HTMLElement | null;
      const tag = target?.tagName;
      if (
        tag === "INPUT" ||
        tag === "TEXTAREA" ||
        tag === "SELECT" ||
        target?.isContentEditable
      ) {
        return;
      }

      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "z") {
        e.preventDefault();
        if (e.shiftKey) {
          handleRedo();
        } else {
          handleUndo();
        }
        return;
      }
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "y") {
        e.preventDefault();
        handleRedo();
        return;
      }

      // Guard single-key shortcuts when a button/link has focus so Space/Enter activate the button naturally
      const onInteractiveControl = tag === "BUTTON" || tag === "A";
      if (onInteractiveControl && e.code === "Space") return;
      if (e.altKey || e.ctrlKey || e.metaKey) return;

      if (e.code === "Space") {
        e.preventDefault();
        togglePlay();
      } else if (e.key === ",") {
        e.preventDefault();
        stepExactFrame(-1);
      } else if (e.key === ".") {
        e.preventDefault();
        stepExactFrame(1);
      } else if (e.key === "[") {
        e.preventDefault();
        jumpToBookmark("prev");
      } else if (e.key === "]") {
        e.preventDefault();
        jumpToBookmark("next");
      } else if (e.key === "ArrowLeft") {
        e.preventDefault();
        if (e.shiftKey) {
          seekTo(currentTime - 1);
        } else {
          stepExactFrame(-1);
        }
      } else if (e.key === "ArrowRight") {
        e.preventDefault();
        if (e.shiftKey) {
          seekTo(currentTime + 1);
        } else {
          stepExactFrame(1);
        }
      } else if (e.key.toLowerCase() === "i" && !onInteractiveControl) {
        pushUndoSnapshot();
        const nextStart = Math.max(0, Math.min(currentTime, trimEnd - 0.5));
        setEdits((p) => ({ ...p, trim_start: nextStart }));
      } else if (e.key.toLowerCase() === "o" && !onInteractiveControl) {
        pushUndoSnapshot();
        const nextEnd = Math.min(duration, Math.max(currentTime, trimStart + 0.5));
        setEdits((p) => ({ ...p, trim_end: nextEnd }));
      } else if (e.key.toLowerCase() === "s" && !onInteractiveControl) {
        e.preventDefault();
        handleSplitAtPlayhead();
      } else if (e.key.toLowerCase() === "b" && !onInteractiveControl) {
        e.preventDefault();
        handleAddBookmark();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [
    currentTime,
    trimStart,
    trimEnd,
    duration,
    playing,
    edits,
    undoStack,
    redoStack,
    bookmarks,
    bookmarkEntries,
    editorMode,
    gifModalOpen,
    audioModalOpen,
    confirmResetOpen,
    pendingLeaveAction,
  ]);

  const commitTitle = async () => {
    const clean = title.trim();
    if (!clean) {
      setTitle(clip.title);
      return;
    }
    if (clean !== clip.title) {
      await api.renameClip(clip.id, clean);
      setSavedSnapshot((prev) => {
        try {
          const parsed = JSON.parse(prev);
          parsed.t = clean;
          return JSON.stringify(parsed);
        } catch {
          return prev;
        }
      });
      onUpdated();
      onNotify("Clip renamed");
    }
  };

  const syncAllAudioTo = (time: number, shouldPlay: boolean) => {
    if (audioCtxRef.current?.state === "suspended") {
      audioCtxRef.current.resume().catch(() => {});
    }
    Object.values(trackNodesRef.current).forEach(({ audio }) => {
      if (Math.abs(audio.currentTime - time) > 0.08) {
        audio.currentTime = time;
      }
      if (shouldPlay) {
        audio.play().catch(() => {});
      } else {
        audio.pause();
      }
    });
  };

  const togglePlay = () => {
    const v = videoRef.current;
    if (!v) return;
    if (v.paused) {
      if (v.currentTime < trimStart || v.currentTime >= trimEnd - 0.05) {
        v.currentTime = trimStart;
      }
      v.play().catch(() => {});
      syncAllAudioTo(v.currentTime, true);
      setPlaying(true);
    } else {
      v.pause();
      syncAllAudioTo(v.currentTime, false);
      setPlaying(false);
    }
  };

  const seekTo = (t: number) => {
    const clamped = Math.max(0, Math.min(duration, t));
    if (videoRef.current) {
      videoRef.current.currentTime = clamped;
    }
    setCurrentTime(clamped);
    syncAllAudioTo(clamped, playing);
  };

  const handleTimeUpdate = () => {
    const v = videoRef.current;
    if (!v) return;
    const t = v.currentTime;
    setCurrentTime(t);

    if (playing && cutRanges.length > 0) {
      const hit = cutRanges.find((c) => t >= c.start && t < c.end - 0.04);
      if (hit) {
        const jumpTo = Math.min(trimEnd, hit.end);
        v.currentTime = jumpTo;
        setCurrentTime(jumpTo);
        syncAllAudioTo(jumpTo, true);
        return;
      }
    }

    if (t >= trimEnd && playing) {
      v.currentTime = trimStart;
      syncAllAudioTo(trimStart, true);
      return;
    }

    if (playing && multiTrackReady) {
      Object.values(trackNodesRef.current).forEach(({ audio }) => {
        if (Math.abs(audio.currentTime - t) > 0.07) {
          audio.currentTime = t;
        }
      });
    }
  };

  const toggleMute = (trackId: string) => {
    pushUndoSnapshot();
    setEdits((prev) => ({
      ...prev,
      track_mutes: {
        ...prev.track_mutes,
        [trackId]: !prev.track_mutes[trackId],
      },
    }));
  };

  const setVolume = (trackId: string, val: number) => {
    setEdits((prev) => ({
      ...prev,
      track_volumes: {
        ...prev.track_volumes,
        [trackId]: val,
      },
      track_mutes: {
        ...prev.track_mutes,
        [trackId]: val <= 0.001,
      },
    }));
  };

  const soloTrack = (trackId: string) => {
    pushUndoSnapshot();
    setEdits((prev) => {
      const mutes: Record<string, boolean> = {};
      for (const t of tracks) {
        mutes[t.track_id] = t.track_id !== trackId;
      }
      return { ...prev, track_mutes: mutes };
    });
  };

  const currentExtraState = {
    aspectRatio,
    cropX,
    splitCamX,
    splitCamY,
    speed,
    audioFade,
    splitPoints,
    bookmarkEntries,
  };

  const isDirty =
    serializeEditsState(
      edits,
      title,
      subtitleWords,
      subtitleStyle,
      currentExtraState
    ) !== savedSnapshot;

  useEffect(() => {
    onDirtyChange?.(isDirty);
  }, [isDirty, onDirtyChange]);

  const handleSaveEdits = async (): Promise<boolean> => {
    setSaving(true);
    try {
      await commitTitle();
      const payload: ClipEdits = {
        ...edits,
        aspect_ratio: aspectRatio,
        crop_x: cropX,
        split_cam_x: splitCamX,
        split_cam_y: splitCamY,
        speed,
        fade_in_secs: audioFade ? 0.45 : 0,
        fade_out_secs: audioFade ? 0.65 : 0,
        split_points: splitPoints,
        bookmark_entries: bookmarkEntries,
        subtitles:
          subtitleWords.length > 0
            ? { words: subtitleWords, style: subtitleStyle }
            : null,
      };
      await api.saveClipEdits(clip.id, payload);
      setSavedSnapshot(
        serializeEditsState(
          payload,
          title.trim() || clip.title,
          subtitleWords,
          subtitleStyle,
          currentExtraState
        )
      );
      onUpdated();
      onNotify("Edits saved");
      return true;
    } catch (e) {
      onNotify(`Save failed: ${String(e)}`);
      return false;
    } finally {
      setSaving(false);
    }
  };

  useEffect(() => {
    if (saveActionRef) {
      saveActionRef.current = handleSaveEdits;
    }
  });

  const runLeaveAction = (action: "back" | "prev" | "next") => {
    if (action === "prev") {
      onPrevClip?.();
    } else if (action === "next") {
      onNextClip?.();
    } else {
      onBack();
    }
  };

  const handleRequestLeave = (action: "back" | "prev" | "next") => {
    if (action === "prev" && !hasPrev) return;
    if (action === "next" && !hasNext) return;
    if (isDirty) {
      setPendingLeaveAction(action);
    } else {
      runLeaveAction(action);
    }
  };

  const handleRequestBack = () => handleRequestLeave("back");

  const leaveRef = useRef(handleRequestLeave);
  leaveRef.current = handleRequestLeave;

  useEffect(() => {
    const onNavKey = (e: KeyboardEvent) => {
      if (!e.altKey || e.ctrlKey || e.metaKey || e.shiftKey) return;
      const target = e.target as HTMLElement | null;
      const tag = target?.tagName;
      if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT" || target?.isContentEditable) {
        return;
      }
      if (e.key === "ArrowLeft") {
        e.preventDefault();
        leaveRef.current("prev");
      } else if (e.key === "ArrowRight") {
        e.preventDefault();
        leaveRef.current("next");
      }
    };
    window.addEventListener("keydown", onNavKey);
    return () => window.removeEventListener("keydown", onNavKey);
  }, []);

  const handleCancelExport = async () => {
    const jobId = activeExportJobRef.current;
    if (!jobId) return;
    await api.cancelExport(jobId).catch(() => false);
  };

  const handleExport = async (copyToClipboard: boolean) => {
    let outputPath: string | null = null;
    if (!copyToClipboard) {
      const safeName = (title.trim() || clip.title || "clip")
        .replace(/[<>:"/\\|?*]+/g, "_")
        .replace(/\s+/g, " ")
        .trim();
      const baseDir = defaultExportDir.replace(/[\\/]+$/, "");
      const defaultPath = baseDir
        ? `${baseDir}\\${safeName || "clip"}.mp4`
        : `${safeName || "clip"}.mp4`;
      const picked = await api.pickExportPath(defaultPath);
      if (!picked) return;
      outputPath = picked;
    }

    const jobId = `exp-${Date.now()}-${Math.random().toString(36).slice(2, 7)}`;
    activeExportJobRef.current = jobId;
    setExportProgress(0);
    setExportingMode(copyToClipboard ? "copy" : "export");
    const payloadEdits: ClipEdits = {
      ...edits,
      aspect_ratio: aspectRatio,
      crop_x: cropX,
      split_cam_x: splitCamX,
      split_cam_y: splitCamY,
      speed,
      fade_in_secs: audioFade ? 0.45 : 0,
      fade_out_secs: audioFade ? 0.65 : 0,
      split_points: splitPoints,
      bookmark_entries: bookmarkEntries,
      subtitles:
        subtitleWords.length > 0
          ? { words: subtitleWords, style: subtitleStyle }
          : null,
    };
    try {
      const res = await api.exportClip(
        clip.id,
        payloadEdits,
        {
          target_size: exportPreset,
          aspect_ratio: aspectRatio,
          crop_x: cropX,
          split_cam_x: splitCamX,
          split_cam_y: splitCamY,
          speed,
          fade_in_secs: audioFade ? 0.45 : 0,
          fade_out_secs: audioFade ? 0.65 : 0,
          subtitles:
            subtitleWords.length > 0 && subtitleStyle.enabled
              ? { words: subtitleWords, style: subtitleStyle }
              : null,
          watermark: exportWatermark,
          copy_to_clipboard: copyToClipboard,
          output_path: outputPath,
        },
        jobId
      );
      if (res.copied_to_clipboard) {
        onNotify(`Copied clip (${formatBytes(res.file_size_bytes)}) to clipboard`);
      } else {
        onNotify(`Exported clip (${formatBytes(res.file_size_bytes)})`);
        await api.revealInExplorer(res.output_path);
      }
    } catch (e) {
      const msg = String(e);
      if (/cancelled/i.test(msg)) {
        onNotify("Export cancelled");
      } else {
        onNotify(`Export failed: ${msg}`);
      }
    } finally {
      activeExportJobRef.current = null;
      setExportingMode(null);
      setExportProgress(0);
    }
  };

  const handleGrabFrame = async () => {
    setGrabbingFrame(true);
    try {
      await api.grabClipFrame(clip.id, edits, {
        timestamp_secs: currentTime,
        aspect_ratio: aspectRatio,
        crop_x: cropX,
        split_cam_x: splitCamX,
        split_cam_y: splitCamY,
        subtitles:
          subtitleWords.length > 0 && subtitleStyle.enabled
            ? { words: subtitleWords, style: subtitleStyle }
            : null,
        top_text: "",
        bottom_text: "",
        watermark: exportWatermark,
        copy_to_clipboard: true,
      });
      onUpdated();
      onNotify("Saved frame PNG to Screenshots & copied to clipboard");
    } catch (e) {
      onNotify(`Grab frame failed: ${String(e)}`);
    } finally {
      setGrabbingFrame(false);
    }
  };

  const displayTracks =
    tracks.length > 0
      ? tracks
      : clip.tracks
          .filter((t) => t.kind !== "mix")
          .map((t) => ({
            track_id: t.id,
            label: t.label,
            kind: t.kind,
            file_path: "",
          }));

  const totalCutSecs = cutRanges.reduce(
    (sum, c) =>
      sum + Math.max(0, Math.min(c.end, trimEnd) - Math.max(c.start, trimStart)),
    0
  );
  const trimmedLen = Math.max(0.1, trimEnd - trimStart - totalCutSecs);

  const silentMixerIds = new Set(
    displayTracks
      .filter((t) => {
        const wf = trackWaveforms[t.track_id];
        return wf && wf.length > 0 && wf.every((v) => v < 0.01);
      })
      .map((t) => t.track_id)
  );
  const visibleMixerTracks =
    hideSilentMixer && silentMixerIds.size < displayTracks.length
      ? displayTracks.filter((t) => !silentMixerIds.has(t.track_id))
      : displayTracks;

  // Dedicated 1-click Discord / Voice chat track toggle detection
  const discordTracks = displayTracks.filter((t) => {
    if (t.kind === "comms") return true;
    const lbl = t.label.toLowerCase();
    return (
      lbl.includes("discord") ||
      lbl.includes("voice") ||
      lbl.includes("chat") ||
      lbl.includes("comms")
    );
  });
  const discordEnabled =
    discordTracks.length > 0 &&
    discordTracks.some((t) => !(edits.track_mutes[t.track_id] ?? false));

  const toggleAllDiscordTracks = (nextEnabled: boolean) => {
    if (discordTracks.length === 0) return;
    pushUndoSnapshot();
    setEdits((prev) => {
      const mutes = { ...prev.track_mutes };
      for (const t of discordTracks) {
        mutes[t.track_id] = !nextEnabled;
      }
      return { ...prev, track_mutes: mutes };
    });
  };

  const startDockResize = (e: React.MouseEvent) => {
    e.preventDefault();
    const startY = e.clientY;
    const initial = effectiveDockHeight;
    const onMove = (ev: MouseEvent) => {
      const delta = startY - ev.clientY;
      const maxH = Math.max(320, Math.round(window.innerHeight * 0.62));
      setDockHeight(Math.max(210, Math.min(maxH, initial + delta)));
    };
    const onUp = () => {
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
    };
    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
  };

  // Auto-fit dock height so V1 + all A1..An tracks are visible with zero scrolling on 1440p+
  const autoDockHeight = Math.max(
    240,
    Math.min(
      Math.round((typeof window !== "undefined" ? window.innerHeight : 1080) * 0.46),
      154 + displayTracks.length * 46
    )
  );
  const effectiveDockHeight = dockHeight ?? autoDockHeight;

  return (
    <div className="h-full flex flex-col overflow-hidden bg-surface-0">
      {/* Header */}
      <header className="px-6 py-3.5 border-b border-zinc-900 bg-surface-1/80 flex items-center justify-between gap-4 shrink-0">
        <div className="flex items-center gap-3 min-w-0 flex-1">
          <button
            type="button"
            onClick={handleRequestBack}
            title="Back to clips"
            className="p-2 rounded-xl bg-surface-2 hover:bg-surface-3 border border-zinc-800 text-zinc-300 hover:text-white transition-colors shrink-0"
          >
            <ArrowLeft className="w-4 h-4" />
          </button>

          {(onPrevClip || onNextClip) && (
            <div className="flex items-center rounded-xl bg-surface-2 border border-zinc-800 overflow-hidden shrink-0">
              <button
                type="button"
                disabled={!hasPrev}
                onClick={() => handleRequestLeave("prev")}
                title="Previous clip (Alt+←)"
                className="p-2 hover:bg-surface-3 text-zinc-300 hover:text-white disabled:opacity-30 disabled:pointer-events-none transition-colors"
              >
                <ChevronLeft className="w-4 h-4" />
              </button>
              {clipPositionLabel && (
                <span className="px-2 text-[11px] font-medium text-zinc-400 tabular-nums select-none border-x border-zinc-800">
                  {clipPositionLabel}
                </span>
              )}
              <button
                type="button"
                disabled={!hasNext}
                onClick={() => handleRequestLeave("next")}
                title="Next clip (Alt+→)"
                className="p-2 hover:bg-surface-3 text-zinc-300 hover:text-white disabled:opacity-30 disabled:pointer-events-none transition-colors"
              >
                <ChevronRight className="w-4 h-4" />
              </button>
            </div>
          )}

          <div className="relative flex-1 min-w-0 max-w-xl group flex items-center">
            <input
              ref={titleInputRef}
              type="text"
              value={title}
              onChange={(e) => setTitle(e.target.value)}
              onBlur={commitTitle}
              onKeyDown={(e) => {
                if (e.key === "Enter") {
                  e.preventDefault();
                  titleInputRef.current?.blur();
                } else if (e.key === "Escape") {
                  setTitle(clip.title);
                  titleInputRef.current?.blur();
                }
              }}
              placeholder="Name this clip..."
              className="w-full bg-transparent hover:bg-surface-2/60 focus:bg-surface-2 border border-transparent focus:border-accent/60 font-brand-black text-xl text-white focus:outline-none px-3 py-1.5 pr-8 rounded-xl transition-all"
            />
            <Pencil className="w-3.5 h-3.5 text-zinc-500 group-hover:text-zinc-300 pointer-events-none absolute right-2.5 transition-colors" />
          </div>

          <span className="px-2.5 py-1 rounded-lg bg-surface-2 border border-zinc-800 text-xs font-medium text-zinc-300 shrink-0 flex items-center gap-1.5">
            {gameIconUrl && (
              <img
                src={gameIconUrl}
                alt=""
                className="w-4 h-4 rounded-[3px] object-contain shrink-0"
              />
            )}
            {clip.game_name} · {clip.height}p{clip.fps}
          </span>
          {clip.clip_type === "recording" && (
            <span className="px-2.5 py-1 rounded-lg bg-rose-500/15 border border-rose-500/35 text-xs font-semibold text-rose-300 shrink-0 flex items-center gap-1.5">
              <span className="w-2 h-2 rounded-full bg-rose-400" />
              Recording
            </span>
          )}
          {clip.clip_type === "event" && (
            <span className="px-2.5 py-1 rounded-lg bg-violet-500/15 border border-violet-500/35 text-xs font-semibold text-violet-300 shrink-0 flex items-center gap-1.5">
              <Zap className="w-3 h-3 fill-violet-400 text-violet-400 shrink-0" />
              Game Event
            </span>
          )}
          {clip.clip_type === "event" &&
            (() => {
              const summary = formatEventSummary(clip);
              if (!summary) return null;
              const allNotes = (clip.edits?.bookmark_entries ?? [])
                .map((b) => b.note?.trim())
                .filter((n): n is string => Boolean(n));
              return (
                <span
                  title={allNotes.length > 1 ? allNotes.join("\n") : summary}
                  className="px-2.5 py-1 rounded-lg bg-surface-2 border border-white/[0.08] text-xs text-zinc-300 truncate max-w-[26rem]"
                >
                  {summary}
                </span>
              );
            })()}
        </div>

        <div className="flex items-center gap-2 shrink-0">
          <div ref={bookmarksMenuRef} className="relative">
            <button
              type="button"
              onClick={() => setBookmarksOpen((v) => !v)}
              title="Jump to bookmarks or extract standalone highlight clips (Press B to add)"
              className={`px-3 py-2 rounded-lg border text-xs font-semibold flex items-center gap-1.5 transition-colors ${
                bookmarksOpen || bookmarks.length > 0
                  ? "bg-surface-2 hover:bg-surface-3 border-white/[0.1] text-zinc-100"
                  : "bg-surface-2 hover:bg-surface-3 border-zinc-800 text-zinc-300 hover:text-white"
              }`}
            >
              <Bookmark
                className={`w-3.5 h-3.5 ${
                  bookmarks.length > 0
                    ? "text-amber-400 fill-amber-400"
                    : "text-zinc-400"
                }`}
              />
              <span>Bookmarks</span>
              {bookmarks.length > 0 && (
                <span className="px-1.5 py-0.2 rounded bg-amber-500/15 text-[10px] font-mono font-bold text-amber-300 tabular-nums">
                  {bookmarks.length}
                </span>
              )}
            </button>

            {bookmarksOpen && (
              <div className="absolute right-0 top-full mt-1.5 w-[22rem] rounded-lg bg-[#191b20] border border-white/[0.1] shadow-2xl z-50 overflow-hidden">
                <div className="px-3.5 py-2.5 border-b border-white/[0.06] space-y-2">
                  <div className="flex items-center justify-between gap-2">
                    <div className="text-xs font-semibold text-white">
                      Bookmarks ({bookmarks.length})
                    </div>
                    <div className="flex items-center gap-1">
                      {bookmarks.length > 0 && (
                        <>
                          <button
                            type="button"
                            onClick={() => jumpToBookmark("prev")}
                            title="Previous bookmark ([)"
                            aria-label="Previous bookmark"
                            className="p-1 rounded bg-surface-2 hover:bg-surface-3 text-zinc-300 hover:text-white transition-colors"
                          >
                            <ChevronLeft className="w-3.5 h-3.5" />
                          </button>
                          <button
                            type="button"
                            onClick={() => jumpToBookmark("next")}
                            title="Next bookmark (])"
                            aria-label="Next bookmark"
                            className="p-1 rounded bg-surface-2 hover:bg-surface-3 text-zinc-300 hover:text-white transition-colors"
                          >
                            <ChevronRight className="w-3.5 h-3.5" />
                          </button>
                        </>
                      )}
                      <button
                        type="button"
                        onClick={() => handleAddBookmark(newBmKind)}
                        className="px-2.5 py-1 rounded-md bg-accent hover:bg-accent-hover text-[11px] font-semibold text-white transition-colors"
                      >
                        + {formatDuration(currentTime)}
                      </button>
                    </div>
                  </div>
                  <div className="flex items-center gap-1">
                    {BOOKMARK_KINDS.map((k) => (
                      <button
                        key={k.id}
                        type="button"
                        onClick={() => setNewBmKind(k.id)}
                        className={`flex-1 py-1 rounded text-[10px] font-semibold flex items-center justify-center gap-1 transition-colors ${
                          newBmKind === k.id
                            ? "bg-white/[0.1] text-white"
                            : "bg-surface-0/70 text-zinc-400 hover:text-zinc-200"
                        }`}
                      >
                        <span className={`w-1.5 h-1.5 rounded-full ${k.dot}`} />
                        {k.label}
                      </button>
                    ))}
                  </div>
                </div>

                {bookmarks.length === 0 ? (
                  <div className="px-3.5 py-5 text-center space-y-1">
                    <div className="text-xs font-medium text-zinc-300">
                      No bookmarks on this clip yet
                    </div>
                    <div className="text-[11px] text-zinc-400 leading-relaxed">
                      Press <kbd className="px-1 py-0.5 rounded bg-surface-0 text-zinc-200 font-mono text-[10px]">B</kbd> to mark moments, or <kbd className="px-1 py-0.5 rounded bg-surface-0 text-zinc-200 font-mono text-[10px]">[</kbd> / <kbd className="px-1 py-0.5 rounded bg-surface-0 text-zinc-200 font-mono text-[10px]">]</kbd> to jump between them.
                    </div>
                  </div>
                ) : (
                  <>
                    <div className="max-h-64 overflow-y-auto divide-y divide-white/[0.05]">
                      {bookmarks.map((bm, idx) => {
                        const busy = extractingBmIdx === idx;
                        const entry = bookmarkEntries.find(
                          (b) => Math.abs(b.time_secs - bm) < 0.25
                        );
                        const kindMeta = bookmarkKindMeta(entry?.kind);
                        const kind = kindMeta.id;
                        const dotCls = kindMeta.dot;
                        return (
                          <div
                            key={`${bm}-${idx}`}
                            className="px-3 py-2 space-y-1.5 hover:bg-white/[0.03] transition-colors"
                          >
                            <div className="flex items-center justify-between gap-2">
                              <button
                                type="button"
                                onClick={() => seekTo(bm)}
                                className="flex items-center gap-2 min-w-0 text-left group"
                              >
                                <span className={`w-2 h-2 rounded-full ${dotCls} shrink-0`} />
                                <span className="font-mono text-xs font-semibold text-zinc-100 group-hover:text-accent tabular-nums">
                                  {formatDuration(bm)}
                                </span>
                                <span className="text-[10px] uppercase tracking-wide font-semibold text-zinc-400">
                                  {kind}
                                </span>
                              </button>

                              <div className="flex items-center gap-1 shrink-0">
                                <button
                                  type="button"
                                  disabled={extractingBmIdx !== null}
                                  onClick={() => handleExtractBookmark(bm, idx)}
                                  title="Create a standalone ±15s highlight clip without modifying this recording"
                                  className="px-2 py-1 rounded bg-surface-2 hover:bg-accent hover:text-white disabled:opacity-45 text-[11px] font-semibold text-zinc-200 flex items-center gap-1 transition-colors"
                                >
                                  {busy ? (
                                    <Loader2 className="w-3 h-3 animate-spin" />
                                  ) : (
                                    <Scissors className="w-3 h-3" />
                                  )}
                                  Save ±15s
                                </button>
                                <button
                                  type="button"
                                  aria-label="Remove bookmark"
                                  onClick={() => handleRemoveBookmark(idx)}
                                  title="Remove bookmark"
                                  className="p-1 rounded text-zinc-400 hover:text-rose-400 hover:bg-rose-500/10 transition-colors"
                                >
                                  <X className="w-3.5 h-3.5" />
                                </button>
                              </div>
                            </div>
                            <input
                              type="text"
                              value={entry?.note ?? ""}
                              placeholder="Add a short VOD note..."
                              onChange={(e) => {
                                const note = e.target.value;
                                setBookmarkEntries((prev) => {
                                  const exists = prev.some(
                                    (b) => Math.abs(b.time_secs - bm) < 0.25
                                  );
                                  if (exists) {
                                    return prev.map((b) =>
                                      Math.abs(b.time_secs - bm) < 0.25
                                        ? { ...b, note }
                                        : b
                                    );
                                  }
                                  return [...prev, { time_secs: bm, kind, note }];
                                });
                              }}
                              className="w-full bg-surface-0/80 border border-white/[0.06] rounded px-2 py-1 text-[11px] text-zinc-200 placeholder:text-zinc-500 focus:outline-none focus:border-accent"
                            />
                          </div>
                        );
                      })}
                    </div>
                    <div className="px-3.5 py-2 border-t border-white/[0.06] bg-surface-0/60 text-[10px] text-zinc-400">
                      Press <kbd className="font-mono text-zinc-200">[</kbd> / <kbd className="font-mono text-zinc-200">]</kbd> to jump · <kbd className="font-mono text-zinc-200">,</kbd> / <kbd className="font-mono text-zinc-200">.</kbd> to step 1 frame
                    </div>
                  </>
                )}
              </div>
            )}
          </div>

          {onOpenInClippyCut && (
            <button
              type="button"
              onClick={() => onOpenInClippyCut(clip)}
              title="Open this clip in the full multi-track Video Editor"
              className="px-3 py-2 rounded-xl border bg-surface-2 hover:bg-surface-3 border-zinc-800 text-xs font-semibold text-zinc-200 hover:text-white flex items-center gap-1.5 transition-colors"
            >
              <Scissors className="w-3.5 h-3.5 text-accent" />
              Open in Video Editor
            </button>
          )}

          <button
            type="button"
            onClick={() => setEditorMode((m) => !m)}
            title={
              editorMode
                ? "Switch back to compact Quick Edit view"
                : "Expand audio tracks and waveform timeline below"
            }
            className={`px-3 py-2 rounded-xl border text-xs font-semibold flex items-center gap-1.5 transition-all ${
              editorMode
                ? "bg-accent/18 border-accent/50 text-violet-200 shadow-sm shadow-accent/15"
                : "bg-surface-2 hover:bg-surface-3 border-zinc-800 text-zinc-200 hover:text-white"
            }`}
          >
            <LayoutList className="w-3.5 h-3.5 text-accent" />
            {editorMode ? "Quick Edit" : "Track View"}
          </button>

          <div className="w-px h-5 bg-zinc-800 mx-0.5" />

          <button
            type="button"
            disabled={undoStack.length === 0}
            onClick={handleUndo}
            title="Undo (Ctrl+Z)"
            className="p-2 rounded-xl bg-surface-2 hover:bg-surface-3 border border-zinc-800 text-zinc-300 hover:text-white disabled:opacity-35 transition-colors"
          >
            <Undo2 className="w-4 h-4" />
          </button>
          <button
            type="button"
            disabled={redoStack.length === 0}
            onClick={handleRedo}
            title="Redo (Ctrl+Y)"
            className="p-2 rounded-xl bg-surface-2 hover:bg-surface-3 border border-zinc-800 text-zinc-300 hover:text-white disabled:opacity-35 transition-colors"
          >
            <Redo2 className="w-4 h-4" />
          </button>
          <button
            type="button"
            disabled={saving}
            onClick={handleSaveEdits}
            className="relative px-4 py-2 rounded-xl bg-accent hover:bg-accent-hover text-xs font-semibold text-white flex items-center gap-1.5 shadow-sm shadow-accent/25 transition-colors"
          >
            {saving ? (
              <Loader2 className="w-3.5 h-3.5 animate-spin" />
            ) : (
              <Save className="w-3.5 h-3.5" />
            )}
            Save
            {!saving && isDirty && (
              <span
                title="Unsaved changes"
                className="w-2 h-2 rounded-full bg-amber-300 shadow-[0_0_6px_rgba(252,211,77,0.9)]"
              />
            )}
          </button>
          <button
            type="button"
            onClick={() => api.revealInExplorer(clip.file_path)}
            title="Show original raw file in File Explorer"
            className="p-2 rounded-xl bg-surface-2 hover:bg-surface-3 border border-zinc-800 text-zinc-400 hover:text-white transition-colors"
          >
            <FolderOpen className="w-4 h-4" />
          </button>
          <button
            type="button"
            onClick={() => onRequestDelete(clip)}
            title="Delete clip"
            className="p-2 rounded-xl bg-surface-2 hover:bg-rose-500/15 border border-zinc-800 hover:border-rose-500/40 text-zinc-400 hover:text-rose-400 transition-colors"
          >
            <Trash2 className="w-4 h-4" />
          </button>
        </div>
      </header>

      {/* Main Workspace: Quick View vs Premiere-Style Multi-Track Editor Mode */}
      <div className="flex-1 min-h-0 flex flex-col overflow-hidden">
        <div
          className={`flex-1 min-h-0 overflow-hidden grid grid-cols-1 ${
            editorMode ? "lg:grid-cols-[1fr_340px]" : "lg:grid-cols-[1fr_390px]"
          }`}
        >
          {/* Left: Video preview (+ compact trimmer in Quick View) */}
          <div className={`flex flex-col min-h-0 ${editorMode ? "p-3.5 pb-2.5 gap-2.5" : "p-6 gap-4"} overflow-hidden`}>
            <div
              ref={videoContainerRef}
              onClick={() => {
                if (cropDragMovedRef.current) {
                  cropDragMovedRef.current = false;
                  return;
                }
                togglePlay();
              }}
              onDoubleClick={(e) => {
                e.stopPropagation();
                toggleFullscreen();
              }}
              className={`relative flex-1 min-h-[180px] bg-black overflow-hidden flex items-center justify-center cursor-pointer group ${
                isFullscreen ? "rounded-none border-0" : "rounded-xl border border-white/[0.08]"
              }`}
            >
              <video
                ref={videoRef}
                src={api.mediaUrl(clip.file_path)}
                muted={multiTrackReady}
                onLoadedMetadata={(e) => {
                  const d = e.currentTarget.duration;
                  if (Number.isFinite(d) && d > 0) {
                    setDuration(d);
                    const initialStart = Math.max(
                      0,
                      Math.min(clip.edits.trim_start ?? 0, Math.max(0, d - 0.05))
                    );
                    if (initialStart > 0.01 && Math.abs(e.currentTarget.currentTime - initialStart) > 0.05) {
                      e.currentTarget.currentTime = initialStart;
                      setCurrentTime(initialStart);
                    }
                    setEdits((prev) => {
                      const nextEnd =
                        prev.trim_end === null
                          ? d
                          : Math.min(prev.trim_end, d);
                      if (nextEnd !== prev.trim_end) {
                        const updated = { ...prev, trim_end: nextEnd };
                        setSavedSnapshot((snap) =>
                          snap ===
                          serializeEditsState(
                            prev,
                            title,
                            subtitleWords,
                            subtitleStyle,
                            currentExtraState
                          )
                            ? serializeEditsState(
                                updated,
                                title,
                                subtitleWords,
                                subtitleStyle,
                                currentExtraState
                              )
                            : snap
                        );
                        return updated;
                      }
                      return prev;
                    });
                  }
                }}
                onTimeUpdate={handleTimeUpdate}
                onEnded={() => {
                  setPlaying(false);
                  syncAllAudioTo(trimStart, false);
                }}
                className="w-full h-full object-contain"
              />
              {/* Draggable visual crop frame guide for 9:16, Split 9:16, 4:5, or 1:1 */}
              {aspectRatio !== "original" && aspectRatio !== "vertical9x16_blur" && (() => {
                const targetRatio =
                  aspectRatio === "vertical9x16"
                    ? 9 / 16
                    : aspectRatio === "vertical9x16_split"
                      ? 1080 / Math.round(1920 * 0.62)
                      : aspectRatio === "portrait4x5"
                        ? 4 / 5
                        : 1;
                const srcRatio =
                  clip.width > 0 && clip.height > 0
                    ? clip.width / clip.height
                    : 16 / 9;
                const widthPct = Math.min(100, (targetRatio / srcRatio) * 100);
                const leftPct = (100 - widthPct) * cropX;
                return (
                  <div className="pointer-events-none absolute inset-0">
                    <div
                      onMouseDown={(e) => {
                        e.stopPropagation();
                        const container = videoContainerRef.current;
                        if (!container) return;
                        const rect = container.getBoundingClientRect();
                        const startX = e.clientX;
                        const startCrop = cropX;
                        const availPx = Math.max(1, rect.width * (1 - widthPct / 100));
                        cropDragMovedRef.current = false;
                        const onMove = (ev: MouseEvent) => {
                          const dx = ev.clientX - startX;
                          if (Math.abs(dx) > 3) cropDragMovedRef.current = true;
                          setCropX(Math.max(0, Math.min(1, startCrop + dx / availPx)));
                        };
                        const onUp = () => {
                          window.removeEventListener("mousemove", onMove);
                          window.removeEventListener("mouseup", onUp);
                        };
                        window.addEventListener("mousemove", onMove);
                        window.addEventListener("mouseup", onUp);
                      }}
                      title="Drag left or right to reframe your crop"
                      style={{
                        left: `${leftPct}%`,
                        width: `${widthPct}%`,
                      }}
                      className="pointer-events-auto cursor-ew-resize absolute top-0 bottom-0 border-2 border-accent/90 shadow-[0_0_0_9999px_rgba(0,0,0,0.58)] flex items-start justify-center"
                    >
                      <span className="mt-2 px-2 py-0.5 rounded bg-black/75 text-[10px] font-semibold text-zinc-100 select-none">
                        {aspectRatio === "vertical9x16_split"
                          ? "Top Gameplay · Drag to Pan"
                          : "Drag to Pan Crop"}
                      </span>
                    </div>
                    {aspectRatio === "vertical9x16_split" && (
                      <div
                        style={{
                          left: `${Math.max(0, Math.min(62, splitCamX * 100 - 19))}%`,
                          top: `${Math.max(0, Math.min(66, splitCamY * 100 - 17))}%`,
                          width: "38%",
                          height: "34%",
                        }}
                        className="pointer-events-none absolute border-2 border-dashed border-sky-400/90 rounded-sm bg-sky-400/10 flex items-start justify-start p-1"
                      >
                        <span className="px-1.5 py-0.5 rounded bg-black/80 text-[10px] font-semibold text-sky-300">
                          Bottom HUD / Cam
                        </span>
                      </div>
                    )}
                  </div>
                );
              })()}
              {aspectRatio === "vertical9x16_blur" && (
                <div className="pointer-events-none absolute top-3 left-3 px-2.5 py-1 rounded-md bg-black/75 border border-white/15 text-[11px] font-semibold text-zinc-100">
                  9:16 Blurred Fit (1080×1920) · Full 16:9 gameplay kept
                </div>
              )}
              {/* Interactive Irreversible Privacy Redaction boxes */}
              <PrivacyBoxOverlay
                containerRef={videoContainerRef}
                videoRef={videoRef}
                clipWidth={clip.width}
                clipHeight={clip.height}
                boxes={privacyBoxes}
                onStartDrag={() => pushUndoSnapshot()}
                onChangeBoxes={handleChangePrivacyBoxes}
              />
              {/* Live animated CapCut-style subtitle preview aligned to active crop frame */}
              <SubtitleLiveOverlay
                words={subtitleWords}
                style={subtitleStyle}
                currentTime={currentTime}
                aspectRatio={aspectRatio}
                cropX={cropX}
              />
              {!playing && (
                <div className="absolute inset-0 bg-black/25 flex items-center justify-center">
                  <div className="w-14 h-14 rounded-full bg-accent/95 text-white flex items-center justify-center shadow-2xl shadow-accent/50 group-hover:scale-105 transition-transform">
                    <Play className="w-6 h-6 fill-white ml-1" />
                  </div>
                </div>
              )}
              <button
                type="button"
                onClick={(e) => {
                  e.stopPropagation();
                  toggleFullscreen();
                }}
                title={isFullscreen ? "Exit fullscreen" : "Fullscreen preview (double-click video)"}
                className="absolute bottom-3 right-3 p-2 rounded-lg bg-black/65 hover:bg-black/85 border border-white/15 text-zinc-200 hover:text-white opacity-0 group-hover:opacity-100 transition-opacity z-20"
              >
                {isFullscreen ? (
                  <Minimize2 className="w-4 h-4" />
                ) : (
                  <Maximize2 className="w-4 h-4" />
                )}
              </button>
            </div>

            {/* Quick View Transport + Compact Filmstrip Timeline */}
            {!editorMode && (
              <div className="rounded-2xl bg-surface-1 border border-zinc-800/90 p-4 space-y-4 shrink-0">
                <div className="flex items-center justify-between gap-3">
                  <div className="flex items-center gap-3">
                    <button
                      type="button"
                      onClick={togglePlay}
                      className="w-9 h-9 rounded-xl bg-accent hover:bg-accent-hover text-white flex items-center justify-center transition-colors shadow-sm shadow-accent/30"
                    >
                      {playing ? (
                        <Pause className="w-4 h-4" />
                      ) : (
                        <Play className="w-4 h-4 fill-white ml-0.5" />
                      )}
                    </button>

                    <button
                      type="button"
                      onClick={previewTrim}
                      className="px-3 py-1.5 rounded-xl bg-surface-2 hover:bg-surface-3 border border-zinc-800 text-xs font-semibold text-zinc-200 hover:text-white flex items-center gap-1.5 transition-colors"
                    >
                      <Play className="w-3 h-3 text-accent fill-accent" />
                      Preview Trim
                    </button>

                    <div className="flex items-center gap-0.5">
                      <button
                        type="button"
                        onClick={() => stepExactFrame(-1)}
                        title={`Step back 1 frame (← or , · ${clip.fps || 60}fps)`}
                        aria-label="Step back 1 frame"
                        className="p-1.5 rounded-lg bg-surface-2 hover:bg-surface-3 border border-white/[0.06] text-zinc-300 hover:text-white transition-colors"
                      >
                        <ChevronLeft className="w-3.5 h-3.5" />
                      </button>
                      <button
                        type="button"
                        onClick={() => stepExactFrame(1)}
                        title={`Step forward 1 frame (→ or . · ${clip.fps || 60}fps)`}
                        aria-label="Step forward 1 frame"
                        className="p-1.5 rounded-lg bg-surface-2 hover:bg-surface-3 border border-white/[0.06] text-zinc-300 hover:text-white transition-colors"
                      >
                        <ChevronRight className="w-3.5 h-3.5" />
                      </button>
                    </div>

                    <div className="text-xs font-medium text-zinc-200 tabular-nums pl-1">
                      {formatDuration(currentTime)}{" "}
                      <span className="text-zinc-500">
                        / {formatDuration(duration)}
                      </span>
                    </div>
                  </div>

                  <div className="flex items-center gap-2">
                    <Select<number>
                      className="w-24"
                      value={speed}
                      onChange={setSpeed}
                      options={[
                        { value: 0.25, label: "0.25x" },
                        { value: 0.5, label: "0.5x" },
                        { value: 1, label: "1x" },
                        { value: 1.5, label: "1.5x" },
                        { value: 2, label: "2x" },
                      ]}
                    />
                    <div className="flex items-center gap-2 text-xs px-2.5 py-1.5 rounded-lg bg-surface-2/90 border border-zinc-800">
                      <Scissors className="w-3.5 h-3.5 text-accent" />
                      <span className="text-zinc-400">Trimmed:</span>
                      <span className="font-semibold text-white tabular-nums">
                        {(trimmedLen / speed).toFixed(1)}s
                      </span>
                    </div>
                  </div>
                </div>

                <TimelineTrimmer
                  duration={duration}
                  currentTime={currentTime}
                  trimStart={trimStart}
                  trimEnd={trimEnd}
                  cutRanges={cutRanges}
                  filmstripUrl={filmstripUrl}
                  waveform={waveform}
                  bookmarks={bookmarks}
                  bookmarkNotes={bookmarkNotes}
                  onSeek={seekTo}
                  onTrimDragStart={() => pushUndoSnapshot()}
                  onChangeTrim={(start, end) =>
                    setEdits((p) => ({ ...p, trim_start: start, trim_end: end }))
                  }
                />
              </div>
            )}
          </div>

          {/* Right: Independently Scrollable Inspector + ALWAYS-PINNED Export Card */}
          <aside className="border-l border-zinc-900 bg-surface-1/60 p-4 flex flex-col gap-3.5 overflow-hidden min-h-0">
            {editorMode ? (
              <>
                {/* Editor Mode Inspector: no duplicate track sliders (bottom timeline owns A1..An) */}
                <div className="flex items-center justify-between gap-2 shrink-0">
                  <div className="flex items-center gap-1.5">
                    <Captions className="w-4 h-4 text-accent" />
                    <span className="font-brand-black text-sm text-white">
                      Inspector
                    </span>
                    <span className="px-1.5 py-0.2 rounded bg-amber-500/15 border border-amber-500/35 text-[9px] font-bold uppercase tracking-wide text-amber-300">
                      Beta
                    </span>
                  </div>
                  <button
                    type="button"
                    onClick={() => setConfirmResetOpen(true)}
                    className="text-xs font-medium text-zinc-400 hover:text-zinc-100 flex items-center gap-1 transition-colors"
                    title="Reset trim, cuts, and audio levels"
                  >
                    <RotateCcw className="w-3 h-3" />
                    Reset
                  </button>
                </div>

                {/* Quick 1-click Discord / Voice Chat toggle stays handy in Editor Mode */}
                {discordTracks.length > 0 && (
                  <div
                    onClick={() => toggleAllDiscordTracks(!discordEnabled)}
                    className={`rounded-xl px-3 py-2 border cursor-pointer flex items-center justify-between gap-3 transition-all shrink-0 ${
                      discordEnabled
                        ? "bg-sky-500/[0.10] border-sky-500/35"
                        : "bg-surface-0/70 border-zinc-800/80 hover:border-zinc-700"
                    }`}
                  >
                    <div className="flex items-center gap-2 min-w-0">
                      <div className="w-6 h-6 rounded-lg bg-sky-500/18 text-sky-400 flex items-center justify-center shrink-0">
                        <Headphones className="w-3.5 h-3.5" />
                      </div>
                      <div className="min-w-0">
                        <div className="text-xs font-semibold text-zinc-100 leading-tight">
                          Discord / Voice Chat
                        </div>
                        <div className="text-[10px] text-zinc-400 truncate">
                          {discordEnabled
                            ? "Included in clip audio"
                            : "Muted from clip audio"}
                        </div>
                      </div>
                    </div>
                    <ToggleSwitch
                      checked={discordEnabled}
                      onChange={toggleAllDiscordTracks}
                      ariaLabel="Toggle Discord and Voice Chat audio"
                    />
                  </div>
                )}

                <div className="grid grid-cols-2 gap-1.5 p-1 rounded-xl bg-surface-0 border border-zinc-800/90 shrink-0">
                  <button
                    type="button"
                    onClick={() => setEditorInspectorTab("subtitles")}
                    className={`py-1.5 rounded-lg text-xs font-semibold flex items-center justify-center gap-1.5 transition-all ${
                      editorInspectorTab === "subtitles"
                        ? "bg-surface-2 text-white shadow-sm"
                        : "text-zinc-400 hover:text-zinc-200"
                    }`}
                  >
                    <Captions className="w-3.5 h-3.5 text-accent" />
                    Subtitles
                    <span className="px-1 py-0.2 rounded bg-amber-500/15 border border-amber-500/35 text-[9px] font-bold uppercase text-amber-300">
                      Beta
                    </span>
                  </button>
                  <button
                    type="button"
                    onClick={() => setEditorInspectorTab("privacy")}
                    className={`py-1.5 rounded-lg text-xs font-semibold flex items-center justify-center gap-1.5 transition-all ${
                      editorInspectorTab === "privacy"
                        ? "bg-surface-2 text-white shadow-sm"
                        : "text-zinc-400 hover:text-zinc-200"
                    }`}
                  >
                    <EyeOff className="w-3.5 h-3.5 text-accent" />
                    Blur
                    {privacyBoxes.length > 0 && (
                      <span className="px-1.5 py-0.2 rounded-full bg-accent/25 text-[10px] font-bold text-white tabular-nums">
                        {privacyBoxes.length}
                      </span>
                    )}
                  </button>
                </div>

                <div className="flex-1 min-h-0 overflow-y-auto pr-1">
                  {editorInspectorTab === "privacy" ? (
                    <PrivacyPanel
                      boxes={privacyBoxes}
                      onAddBox={handleAddPrivacyBox}
                      onChangeStyle={handleChangePrivacyBoxStyle}
                      onRemoveBox={handleRemovePrivacyBox}
                      onClearAll={handleClearPrivacyBoxes}
                    />
                  ) : (
                    <SubtitlePanel
                      clipId={clip.id}
                      tracks={clip.tracks}
                      words={subtitleWords}
                      style={subtitleStyle}
                      onChangeWords={setSubtitleWords}
                      onChangeStyle={setSubtitleStyle}
                      onSeek={seekTo}
                      onNotify={onNotify}
                    />
                  )}
                </div>
              </>
            ) : (
              <>
                {/* Panel Tab Switcher (Quick View) */}
                <div className="grid grid-cols-2 gap-1.5 p-1 rounded-xl bg-surface-0 border border-zinc-800/90 shrink-0">
                  <button
                    type="button"
                    onClick={() => setRightTab("audio")}
                    className={`py-2 rounded-lg text-xs font-semibold flex items-center justify-center gap-1.5 transition-all ${
                      rightTab === "audio"
                        ? "bg-surface-2 text-white shadow-sm"
                        : "text-zinc-400 hover:text-zinc-200"
                    }`}
                  >
                    <Sliders className="w-3.5 h-3.5 text-accent" />
                    Audio Mixer
                  </button>
                  <button
                    type="button"
                    onClick={() => setRightTab("subtitles")}
                    className={`py-2 rounded-lg text-xs font-semibold flex items-center justify-center gap-1.5 transition-all ${
                      rightTab === "subtitles"
                        ? "bg-surface-2 text-white shadow-sm"
                        : "text-zinc-400 hover:text-zinc-200"
                    }`}
                  >
                    <Captions className="w-3.5 h-3.5 text-accent" />
                    Subtitles
                    <span className="px-1.5 py-0.2 rounded bg-amber-500/15 border border-amber-500/35 text-[9px] font-bold uppercase tracking-wide text-amber-300">
                      Beta
                    </span>
                    {subtitleWords.length > 0 && subtitleStyle.enabled && (
                      <span className="w-1.5 h-1.5 rounded-full bg-emerald-400" />
                    )}
                  </button>
                </div>

                {/* Scrollable Middle Content (never pushes Export off-screen!) */}
                <div className="flex-1 min-h-0 overflow-y-auto pr-1 space-y-3">
                  {rightTab === "subtitles" ? (
                    <SubtitlePanel
                      clipId={clip.id}
                      tracks={clip.tracks}
                      words={subtitleWords}
                      style={subtitleStyle}
                      onChangeWords={setSubtitleWords}
                      onChangeStyle={setSubtitleStyle}
                      onSeek={seekTo}
                      onNotify={onNotify}
                    />
                  ) : (
                    <div className="space-y-3">
                      <div className="flex items-center justify-between gap-2">
                        <div className="flex items-center gap-2">
                          <Sliders className="w-4 h-4 text-accent" />
                          <h2 className="font-brand-black text-sm text-white">
                            Audio Mixer
                          </h2>
                          <span className="text-[10px] font-semibold px-1.5 py-0.5 rounded bg-surface-2 text-zinc-400 tabular-nums">
                            {visibleMixerTracks.length}
                          </span>
                        </div>
                        <div className="flex items-center gap-2">
                          {silentMixerIds.size > 0 &&
                            silentMixerIds.size < displayTracks.length && (
                              <button
                                type="button"
                                onClick={() => setHideSilentMixer((v) => !v)}
                                className="text-[11px] font-medium text-zinc-400 hover:text-accent flex items-center gap-1 transition-colors"
                                title="Hide tracks that recorded no audio"
                              >
                                {hideSilentMixer ? (
                                  <Eye className="w-3 h-3" />
                                ) : (
                                  <EyeOff className="w-3 h-3" />
                                )}
                                {hideSilentMixer
                                  ? `+${silentMixerIds.size}`
                                  : `Hide ${silentMixerIds.size} silent`}
                              </button>
                            )}
                          {loadingTracks ? (
                            <span className="text-xs text-zinc-400 flex items-center gap-1">
                              <Loader2 className="w-3 h-3 animate-spin" />
                            </span>
                          ) : (
                            <button
                              type="button"
                              onClick={() => setConfirmResetOpen(true)}
                              className="text-xs font-medium text-zinc-400 hover:text-zinc-100 flex items-center gap-1 transition-colors"
                              title="Reset trim and audio levels"
                            >
                              <RotateCcw className="w-3 h-3" />
                              Reset
                            </button>
                          )}
                        </div>
                      </div>

                      {/* Dedicated 1-click Discord / Voice Chat toggle */}
                      {discordTracks.length > 0 ? (
                        <div
                          onClick={() => toggleAllDiscordTracks(!discordEnabled)}
                          className={`rounded-xl px-3 py-2.5 border cursor-pointer flex items-center justify-between gap-3 transition-all ${
                            discordEnabled
                              ? "bg-sky-500/[0.10] border-sky-500/35"
                              : "bg-surface-0/70 border-zinc-800/80 hover:border-zinc-700"
                          }`}
                        >
                          <div className="flex items-center gap-2 min-w-0">
                            <div className="w-6 h-6 rounded-lg bg-sky-500/18 text-sky-400 flex items-center justify-center shrink-0">
                              <Headphones className="w-3.5 h-3.5" />
                            </div>
                            <div className="min-w-0">
                              <div className="text-xs font-semibold text-zinc-100 leading-tight">
                                Discord / Voice Chat
                              </div>
                              <div className="text-[10px] text-zinc-400 truncate">
                                {discordEnabled
                                  ? "Included in clip audio"
                                  : "Muted from clip audio"}
                              </div>
                            </div>
                          </div>
                          <ToggleSwitch
                            checked={discordEnabled}
                            onChange={toggleAllDiscordTracks}
                            ariaLabel="Toggle Discord and Voice Chat audio"
                          />
                        </div>
                      ) : (
                        <div className="rounded-xl px-3 py-2 bg-surface-0/60 border border-zinc-800/70 text-[11px] text-zinc-400 flex items-center gap-2">
                          <Headphones className="w-3.5 h-3.5 text-sky-400 shrink-0" />
                          <span>
                            Turn on{" "}
                            <strong className="text-zinc-200">
                              Isolate Discord
                            </strong>{" "}
                            in Settings → Audio to toggle Discord separately.
                          </span>
                        </div>
                      )}

                      <div className="space-y-2">
                        {visibleMixerTracks.map((track) => {
                          const muted = edits.track_mutes[track.track_id] ?? false;
                          const vol = edits.track_volumes[track.track_id] ?? 1.0;
                          const pct = Math.round(vol * 100);
                          const { icon: Icon, color, bg } = trackAccent(track.kind);
                          const { primary, secondary } = splitDeviceLabel(
                            cleanTrackLabel(track.label)
                          );
                          const isSilent = silentMixerIds.has(track.track_id);
                          const liveLvl = muted
                            ? 0
                            : Math.min(
                                100,
                                Math.round(
                                  Math.pow(
                                    Math.min(1, liveTrackLevels[track.track_id] ?? 0),
                                    0.65
                                  ) * 100
                                )
                              );

                          return (
                            <div
                              key={track.track_id}
                              className={`rounded-xl p-2.5 border transition-all ${
                                muted
                                  ? "bg-surface-0/70 border-zinc-800/70 opacity-60"
                                  : "bg-surface-2/80 border-zinc-800"
                              }`}
                            >
                              <div className="flex items-center justify-between gap-2 mb-2">
                                <div className="flex items-center gap-2 min-w-0">
                                  <div
                                    className={`w-6 h-6 rounded-lg ${bg} ${color} flex items-center justify-center shrink-0`}
                                  >
                                    <Icon className="w-3 h-3" />
                                  </div>
                                  <div className="min-w-0">
                                    <div className="flex items-center gap-1.5">
                                      <span
                                        title={track.label}
                                        className="text-xs font-semibold text-zinc-100 truncate"
                                      >
                                        {primary}
                                      </span>
                                      {isSilent && (
                                        <span className="text-[9px] font-medium px-1 py-0.2 rounded bg-surface-0 text-zinc-500 shrink-0">
                                          Silent
                                        </span>
                                      )}
                                    </div>
                                    {secondary && (
                                      <div className="text-[10px] text-zinc-500 truncate leading-tight">
                                        {secondary}
                                      </div>
                                    )}
                                  </div>
                                </div>

                                <div className="flex items-center gap-1 shrink-0">
                                  <span className="text-[10px] font-semibold text-zinc-400 tabular-nums w-8 text-right mr-0.5">
                                    {muted ? "Off" : `${pct}%`}
                                  </span>
                                  <button
                                    type="button"
                                    onClick={() => soloTrack(track.track_id)}
                                    title="Solo this track"
                                    className="px-1.5 py-0.5 rounded-md bg-surface-0 hover:bg-surface-3 border border-zinc-800 text-[10px] font-semibold text-zinc-400 hover:text-white transition-colors"
                                  >
                                    Solo
                                  </button>
                                  <button
                                    type="button"
                                    onClick={() => toggleMute(track.track_id)}
                                    title={muted ? "Unmute track" : "Mute track"}
                                    className={`p-1 rounded-md border transition-colors ${
                                      muted
                                        ? "bg-rose-500/20 border-rose-500/40 text-rose-400"
                                        : "bg-surface-0 hover:bg-surface-3 border-zinc-800 text-zinc-300"
                                    }`}
                                  >
                                    {muted ? (
                                      <VolumeX className="w-3 h-3" />
                                    ) : (
                                      <Volume2 className="w-3 h-3" />
                                    )}
                                  </button>
                                </div>
                              </div>

                              <div className="space-y-1.5">
                                <input
                                  type="range"
                                  min={0}
                                  max={2}
                                  step={0.05}
                                  value={muted ? 0 : vol}
                                  onMouseDown={() => pushUndoSnapshot()}
                                  onChange={(e) =>
                                    setVolume(
                                      track.track_id,
                                      parseFloat(e.target.value)
                                    )
                                  }
                                  className="w-full clippy-slider"
                                />
                                {playing && (
                                  <div className="h-1 w-full rounded-full bg-zinc-900 overflow-hidden">
                                    <div
                                      className={`h-full transition-[width] duration-75 ${
                                        liveLvl > 85
                                          ? "bg-rose-400"
                                          : liveLvl > 65
                                            ? "bg-amber-400"
                                            : "bg-emerald-400"
                                      }`}
                                      style={{ width: `${liveLvl}%` }}
                                    />
                                  </div>
                                )}
                              </div>
                            </div>
                          );
                        })}
                      </div>
                    </div>
                  )}
                </div>
              </>
            )}

            {/* Clean Export Section — Always Pinned at Bottom */}
            <div className="rounded-2xl bg-surface-2/80 border border-zinc-800 p-3.5 space-y-2.5 shrink-0">
              <div className="flex items-center justify-between">
                <span className="text-xs font-semibold text-zinc-200">
                  Export Clip
                </span>
                <span className="text-[11px] text-zinc-400 tabular-nums">
                  {(trimmedLen / speed).toFixed(1)}s
                </span>
              </div>

              <div className="space-y-2">
                <Select<AspectRatio>
                  value={aspectRatio}
                  onChange={setAspectRatio}
                  options={[
                    {
                      value: "original",
                      label: "16:9 Landscape (Original)",
                      hint: "Full game view",
                    },
                    {
                      value: "vertical9x16",
                      label: "9:16 TikTok & Shorts (1080×1920)",
                      hint: "Full HD pannable crop",
                    },
                    {
                      value: "vertical9x16_split",
                      label: "9:16 Split Gameplay + HUD/Cam",
                      hint: "Gameplay on top, zoomed cam/HUD below",
                    },
                    {
                      value: "vertical9x16_blur",
                      label: "9:16 Blurred Fit (1080×1920)",
                      hint: "Full gameplay over blurred backdrop",
                    },
                    {
                      value: "portrait4x5",
                      label: "4:5 Instagram & X (1080×1350)",
                      hint: "Tall feed portrait crop",
                    },
                    {
                      value: "square1x1",
                      label: "1:1 Square (1080×1080)",
                      hint: "Centered square crop",
                    },
                  ]}
                />

                {aspectRatio !== "original" && aspectRatio !== "vertical9x16_blur" && (
                  <div className="rounded-lg bg-surface-0/75 border border-white/[0.06] px-2.5 py-2 space-y-2">
                    <div className="space-y-1">
                      <div className="flex items-center justify-between text-[11px]">
                        <span className="text-zinc-300 font-medium">Horizontal Pan</span>
                        <button
                          type="button"
                          onClick={() => setCropX(0.5)}
                          className="text-[10px] text-zinc-400 hover:text-accent tabular-nums"
                        >
                          {Math.round(cropX * 100)}% (Reset)
                        </button>
                      </div>
                      <input
                        type="range"
                        aria-label="Crop horizontal pan"
                        min={0}
                        max={1}
                        step={0.01}
                        value={cropX}
                        onChange={(e) => setCropX(parseFloat(e.target.value))}
                        className="w-full clippy-slider"
                      />
                    </div>
                    {aspectRatio === "vertical9x16_split" && (
                      <div className="space-y-1">
                        <div className="text-[10px] font-medium text-zinc-400">
                          Bottom HUD / Facecam Corner
                        </div>
                        <div className="grid grid-cols-4 gap-1">
                          {(
                            [
                              { label: "Top-L", x: 0.16, y: 0.18 },
                              { label: "Top-R", x: 0.84, y: 0.18 },
                              { label: "Bot-L", x: 0.16, y: 0.82 },
                              { label: "Bot-R", x: 0.84, y: 0.82 },
                            ] as const
                          ).map((preset) => {
                            const active =
                              Math.abs(splitCamX - preset.x) < 0.05 &&
                              Math.abs(splitCamY - preset.y) < 0.05;
                            return (
                              <button
                                key={preset.label}
                                type="button"
                                onClick={() => {
                                  setSplitCamX(preset.x);
                                  setSplitCamY(preset.y);
                                }}
                                className={`py-1 rounded text-[10px] font-semibold transition-colors ${
                                  active
                                    ? "bg-sky-500/25 text-sky-300"
                                    : "bg-surface-2 text-zinc-400 hover:text-white"
                                }`}
                              >
                                {preset.label}
                              </button>
                            );
                          })}
                        </div>
                      </div>
                    )}
                  </div>
                )}

                <Select<ExportTargetSize>
                  value={exportPreset}
                  onChange={setExportPreset}
                  options={[
                    {
                      value: "original",
                      label: "Original Quality",
                      hint: "No extra compression",
                    },
                    {
                      value: "discord20_mb",
                      label: "Discord Free (under 20 MB)",
                      hint: "Fits standard Discord upload limit",
                    },
                    {
                      value: "discord50_mb",
                      label: "Discord Nitro Basic (under 50 MB)",
                      hint: "Nitro Basic & Level 2 boosted servers",
                    },
                    {
                      value: "discord100_mb",
                      label: "High (under 100 MB)",
                      hint: "Level 3 servers & Nitro (up to 1 GB)",
                    },
                  ]}
                />

                <div className="flex items-center justify-between pt-0.5 px-0.5">
                  <span className="text-[11px] font-medium text-zinc-300">
                    Smooth Audio Fade In / Out
                  </span>
                  <ToggleSwitch
                    checked={audioFade}
                    onChange={setAudioFade}
                    ariaLabel="Smooth Audio Fade In and Out"
                  />
                </div>

                <div className="flex items-center justify-between px-0.5">
                  <span
                    className="text-[11px] font-medium text-zinc-300"
                    title="Adds a subtle corner badge on exported clips & GIFs (raw clips are never touched)"
                  >
                    Clippy Watermark
                  </span>
                  <ToggleSwitch
                    checked={exportWatermark}
                    onChange={(v) => onToggleExportWatermark?.(v)}
                    ariaLabel="Clippy Watermark"
                  />
                </div>
              </div>

              {exportingMode !== null && (
                <div className="rounded-lg bg-surface-0 border border-white/[0.08] px-3 py-2 space-y-1.5">
                  <div className="flex items-center justify-between gap-2 text-[11px]">
                    <span className="font-semibold text-zinc-200 flex items-center gap-1.5 tabular-nums">
                      <Loader2 className="w-3 h-3 animate-spin text-accent" />
                      {exportingMode === "copy" ? "Preparing copy…" : "Exporting…"} {exportProgress}%
                    </span>
                    <button
                      type="button"
                      onClick={handleCancelExport}
                      className="text-[11px] font-semibold text-rose-400 hover:text-rose-300 transition-colors"
                    >
                      Cancel
                    </button>
                  </div>
                  <div className="h-1.5 w-full rounded-full bg-surface-2 overflow-hidden">
                    <div
                      className="h-full bg-accent transition-[width] duration-150"
                      style={{ width: `${Math.max(4, exportProgress)}%` }}
                    />
                  </div>
                </div>
              )}

              <div className="grid grid-cols-2 gap-2 pt-0.5">
                <button
                  type="button"
                  disabled={exportingMode !== null}
                  onClick={() => handleExport(false)}
                  className="clippy-btn-primary py-2.5 rounded-lg text-white text-xs font-semibold flex items-center justify-center gap-1.5 disabled:opacity-50"
                >
                  {exportingMode === "export" ? (
                    <Loader2 className="w-3.5 h-3.5 animate-spin" />
                  ) : (
                    <Download className="w-3.5 h-3.5" />
                  )}
                  Export
                </button>

                <button
                  type="button"
                  disabled={exportingMode !== null}
                  onClick={() => handleExport(true)}
                  className="py-2.5 rounded-lg clippy-surface hover:bg-surface-3 hover:border-white/[0.15] text-xs font-semibold text-zinc-100 flex items-center justify-center gap-1.5 active:scale-[0.98] disabled:opacity-50 transition-all"
                >
                  {exportingMode === "copy" ? (
                    <Loader2 className="w-3.5 h-3.5 animate-spin" />
                  ) : (
                    <Copy className="w-3.5 h-3.5 text-sky-400" />
                  )}
                  Copy File
                </button>
              </div>

              <div className="grid grid-cols-3 gap-1.5">
                <button
                  type="button"
                  disabled={exportingMode !== null}
                  onClick={() => {
                    if (playing) togglePlay();
                    setGifModalOpen(true);
                  }}
                  title="Create a short looping GIF (with optional text captions)"
                  className="py-2 rounded-md bg-surface-0 hover:bg-surface-3 text-[11px] font-semibold text-zinc-200 flex items-center justify-center gap-1 disabled:opacity-50 transition-colors"
                >
                  <Film className="w-3.5 h-3.5 text-zinc-400" />
                  GIF
                </button>

                <button
                  type="button"
                  disabled={grabbingFrame || exportingMode !== null}
                  onClick={handleGrabFrame}
                  title="Export the current frame as a PNG into Screenshots (includes blur & subtitles)"
                  className="py-2 rounded-md bg-surface-0 hover:bg-surface-3 text-[11px] font-semibold text-zinc-200 flex items-center justify-center gap-1 disabled:opacity-50 transition-colors"
                >
                  {grabbingFrame ? (
                    <Loader2 className="w-3.5 h-3.5 animate-spin" />
                  ) : (
                    <Camera className="w-3.5 h-3.5 text-zinc-400" />
                  )}
                  Frame
                </button>

                <button
                  type="button"
                  disabled={exportingMode !== null}
                  onClick={() => {
                    if (playing) togglePlay();
                    setAudioModalOpen(true);
                  }}
                  title="Export audio only (full mix or a single channel) as MP3, OGG, WAV, M4A, or FLAC"
                  className="py-2 rounded-md bg-surface-0 hover:bg-surface-3 text-[11px] font-semibold text-zinc-200 flex items-center justify-center gap-1 disabled:opacity-50 transition-colors"
                >
                  <Music className="w-3.5 h-3.5 text-zinc-400" />
                  Audio
                </button>
              </div>
            </div>
          </aside>
        </div>

        {/* Full-Width Bottom Multi-Track Studio Dock (Editor Mode) */}
        {editorMode && (
          <>
            <div
              onMouseDown={startDockResize}
              title="Drag to resize timeline"
              className="h-1.5 shrink-0 bg-zinc-900 hover:bg-accent/60 active:bg-accent cursor-ns-resize transition-colors flex items-center justify-center group"
            >
              <div className="w-10 h-0.5 rounded-full bg-zinc-700 group-hover:bg-white/70 transition-colors" />
            </div>
            <section
              style={{ height: `${effectiveDockHeight}px` }}
              className="shrink-0 bg-surface-1/95 px-4 py-2.5 flex flex-col overflow-hidden"
            >
              <StudioTimeline
                duration={duration}
                currentTime={currentTime}
                playing={playing}
                speed={speed}
                trimmedLen={trimmedLen}
                trimStart={trimStart}
                trimEnd={trimEnd}
                cutRanges={cutRanges}
                splitPoints={splitPoints}
                filmstripUrl={filmstripUrl}
                tracks={displayTracks}
                trackWaveforms={trackWaveforms}
                liveTrackLevels={liveTrackLevels}
                trackVolumes={edits.track_volumes}
                trackMutes={edits.track_mutes}
                bookmarks={bookmarks}
                bookmarkNotes={bookmarkNotes}
                videoSpec={`${clip.height}p · ${clip.fps}fps`}
                onTogglePlay={togglePlay}
                onPreviewTrim={previewTrim}
                onChangeSpeed={setSpeed}
                onSeek={seekTo}
                onTrimDragStart={() => pushUndoSnapshot()}
                onChangeTrim={(start, end) =>
                  setEdits((p) => ({ ...p, trim_start: start, trim_end: end }))
                }
                onSplitAtPlayhead={handleSplitAtPlayhead}
                onToggleSegmentCut={handleToggleSegmentCut}
                onClearCuts={() => {
                  pushUndoSnapshot();
                  setSplitPoints([]);
                  setEdits((p) => ({ ...p, cut_ranges: [] }));
                  onNotify("Restored all cut segments");
                }}
                onAddBookmark={handleAddBookmark}
                onRemoveBookmark={handleRemoveBookmark}
                onToggleMute={toggleMute}
                onSoloTrack={soloTrack}
                onChangeVolume={setVolume}
                onVolumeDragStart={() => pushUndoSnapshot()}
              />
            </section>
          </>
        )}
      </div>

      {/* Unsaved Edits Prompt when leaving clip */}
      {pendingLeaveAction !== null && (
        <div
          role="dialog"
          aria-modal="true"
          aria-label="Unsaved changes"
          onClick={() => setPendingLeaveAction(null)}
          className="fixed inset-0 z-50 bg-black/70 backdrop-blur-sm flex items-center justify-center p-4"
        >
          <div
            onClick={(e) => e.stopPropagation()}
            className="w-full max-w-md rounded-2xl bg-surface-1 border border-zinc-800 shadow-2xl p-6 space-y-5"
          >
            <div className="flex items-start gap-3.5">
              <div className="w-10 h-10 rounded-xl bg-amber-500/15 text-amber-400 flex items-center justify-center shrink-0">
                <AlertTriangle className="w-5 h-5" />
              </div>
              <div>
                <h3 className="font-brand-black text-lg text-white">
                  Unsaved changes
                </h3>
                <p className="text-xs text-zinc-400 mt-1 leading-relaxed">
                  You have unsaved trim, cut, or audio edits on this clip. Do you want to save them before leaving?
                </p>
              </div>
            </div>

            <div className="flex items-center justify-end gap-2">
              <button
                type="button"
                onClick={() => setPendingLeaveAction(null)}
                className="px-3.5 py-2 rounded-xl bg-surface-2 hover:bg-surface-3 border border-zinc-800 text-xs font-semibold text-zinc-300 transition-colors"
              >
                Cancel
              </button>
              <button
                type="button"
                onClick={() => {
                  const action = pendingLeaveAction;
                  setPendingLeaveAction(null);
                  runLeaveAction(action);
                }}
                className="px-3.5 py-2 rounded-xl bg-rose-600/15 hover:bg-rose-600/25 border border-rose-500/35 text-xs font-semibold text-rose-300 transition-colors"
              >
                Discard
              </button>
              <button
                type="button"
                onClick={async () => {
                  const action = pendingLeaveAction;
                  const ok = await handleSaveEdits();
                  setPendingLeaveAction(null);
                  if (ok) runLeaveAction(action);
                }}
                className="px-4 py-2 rounded-xl bg-accent hover:bg-accent-hover text-xs font-semibold text-white transition-colors shadow-sm shadow-accent/25"
              >
                Save & Leave
              </button>
            </div>
          </div>
        </div>
      )}

      <GifMakerModal
        open={gifModalOpen}
        clip={clip}
        edits={edits}
        aspectRatio={aspectRatio}
        cropX={cropX}
        splitCamX={splitCamX}
        splitCamY={splitCamY}
        watermark={exportWatermark}
        onToggleWatermark={(v) => onToggleExportWatermark?.(v)}
        initialStartSecs={currentTime}
        durationSecs={duration}
        defaultExportDir={defaultExportDir}
        onClose={() => setGifModalOpen(false)}
        onNotify={onNotify}
        onScreenshotSaved={onUpdated}
      />

      <AudioExportModal
        open={audioModalOpen}
        clip={clip}
        edits={edits}
        tracks={clip.tracks}
        trimmedDuration={trimmedLen}
        speed={speed}
        audioFade={audioFade}
        defaultExportDir={defaultExportDir}
        onClose={() => setAudioModalOpen(false)}
        onNotify={onNotify}
      />

      <ConfirmModal
        open={confirmResetOpen}
        title="Reset clip edits?"
        description="This resets your trim handles, middle cuts, and all audio track volumes back to their original levels."
        confirmLabel="Reset Edits"
        danger={false}
        onCancel={() => setConfirmResetOpen(false)}
        onConfirm={() => {
          setConfirmResetOpen(false);
          pushUndoSnapshot();
          setAspectRatio("original");
          setCropX(0.5);
          setSplitCamX(0.85);
          setSplitCamY(0.82);
          setSpeed(1);
          setSplitPoints([]);
          setAudioFade(false);
          setEdits({
            trim_start: 0,
            trim_end: duration,
            track_volumes: {},
            track_mutes: {},
            cut_ranges: [],
            privacy_boxes: [],
          });
          onNotify("Reset trim, cuts, and audio levels");
        }}
      />
    </div>
  );
}
