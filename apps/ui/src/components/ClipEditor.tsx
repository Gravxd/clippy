import { useEffect, useRef, useState } from "react";
import {
  ArrowLeft,
  Captions,
  Copy,
  Download,
  Gamepad2,
  Headphones,
  Loader2,
  Mic,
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
} from "lucide-react";
import type {
  AspectRatio,
  AudioTrackKind,
  ClipEdits,
  ClipRecord,
  ExportTargetSize,
  ExtractedTrackFile,
  SubtitleStyle,
  SubtitleWord,
} from "../types";
import { api, formatBytes, formatDuration } from "../api";
import { Select } from "./Select";
import { ConfirmModal } from "./ConfirmModal";
import { TimelineTrimmer } from "./TimelineTrimmer";
import {
  DEFAULT_SUBTITLE_STYLE,
  SubtitleLiveOverlay,
  SubtitlePanel,
} from "./SubtitlePanel";

interface ClipEditorProps {
  clip: ClipRecord;
  gameIconUrl?: string | null;
  defaultExportDir: string;
  onBack: () => void;
  onUpdated: () => void;
  onNotify: (msg: string) => void;
  onRequestDelete: (clip: ClipRecord) => void;
}

interface TrackAudioNode {
  audio: HTMLAudioElement;
  gain: GainNode;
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
  onBack,
  onUpdated,
  onNotify,
  onRequestDelete,
}: ClipEditorProps) {
  const videoRef = useRef<HTMLVideoElement | null>(null);
  const titleInputRef = useRef<HTMLInputElement | null>(null);
  const audioCtxRef = useRef<AudioContext | null>(null);
  const trackNodesRef = useRef<Record<string, TrackAudioNode>>({});

  const [title, setTitle] = useState(clip.title);
  const [filmstripUrl, setFilmstripUrl] = useState<string | null>(null);
  const [waveform, setWaveform] = useState<number[]>([]);
  const [tracks, setTracks] = useState<ExtractedTrackFile[]>([]);
  const [loadingTracks, setLoadingTracks] = useState(true);
  const [multiTrackReady, setMultiTrackReady] = useState(false);

  const [playing, setPlaying] = useState(false);
  const [currentTime, setCurrentTime] = useState(clip.edits.trim_start || 0);
  const [duration, setDuration] = useState(clip.duration_secs || 30);

  const [edits, setEdits] = useState<ClipEdits>(() => ({
    trim_start: clip.edits.trim_start ?? 0,
    trim_end: clip.edits.trim_end ?? clip.duration_secs,
    track_volumes: { ...clip.edits.track_volumes },
    track_mutes: { ...clip.edits.track_mutes },
  }));

  const [exportPreset, setExportPreset] =
    useState<ExportTargetSize>("original");
  const [aspectRatio, setAspectRatio] = useState<AspectRatio>("original");
  const [speed, setSpeed] = useState<number>(1);
  const [rightTab, setRightTab] = useState<"audio" | "subtitles">("audio");
  const [subtitleWords, setSubtitleWords] = useState<SubtitleWord[]>([]);
  const [subtitleStyle, setSubtitleStyle] = useState<SubtitleStyle>(
    DEFAULT_SUBTITLE_STYLE
  );
  const [undoStack, setUndoStack] = useState<ClipEdits[]>([]);
  const [redoStack, setRedoStack] = useState<ClipEdits[]>([]);
  const [saving, setSaving] = useState(false);
  const [exportingMode, setExportingMode] = useState<"export" | "copy" | null>(
    null
  );
  const [confirmResetOpen, setConfirmResetOpen] = useState(false);

  useEffect(() => {
    setTitle(clip.title);
  }, [clip.title]);

  // Generate/load cached 10-frame horizontal filmstrip + audio waveform peaks
  useEffect(() => {
    let cancelled = false;
    setFilmstripUrl(null);
    setWaveform([]);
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
          const muted = edits.track_mutes[t.track_id] ?? false;
          const vol = edits.track_volumes[t.track_id] ?? 1.0;
          gain.gain.value = muted ? 0 : vol;
          src.connect(gain).connect(ctx.destination);
          nodes[t.track_id] = { audio: el, gain };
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

  const cloneEdits = (e: ClipEdits): ClipEdits => ({
    trim_start: e.trim_start,
    trim_end: e.trim_end,
    track_volumes: { ...e.track_volumes },
    track_mutes: { ...e.track_mutes },
  });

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

  const previewTrim = () => {
    const v = videoRef.current;
    if (!v) return;
    v.currentTime = trimStart;
    setCurrentTime(trimStart);
    v.play().catch(() => {});
    syncAllAudioTo(trimStart, true);
    setPlaying(true);
  };

  // Keyboard shortcuts when editing (Space play/pause, Left/Right nudge, I/O trim bounds, Ctrl+Z/Y undo/redo)
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const tag = (e.target as HTMLElement | null)?.tagName;
      if (tag === "INPUT" || tag === "TEXTAREA") return;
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
      if (e.code === "Space") {
        e.preventDefault();
        togglePlay();
      } else if (e.key === "ArrowLeft") {
        e.preventDefault();
        seekTo(currentTime - (e.shiftKey ? 0.1 : 1));
      } else if (e.key === "ArrowRight") {
        e.preventDefault();
        seekTo(currentTime + (e.shiftKey ? 0.1 : 1));
      } else if (e.key.toLowerCase() === "i") {
        pushUndoSnapshot();
        const nextStart = Math.max(0, Math.min(currentTime, trimEnd - 0.5));
        setEdits((p) => ({ ...p, trim_start: nextStart }));
      } else if (e.key.toLowerCase() === "o") {
        pushUndoSnapshot();
        const nextEnd = Math.min(duration, Math.max(currentTime, trimStart + 0.5));
        setEdits((p) => ({ ...p, trim_end: nextEnd }));
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [currentTime, trimStart, trimEnd, duration, playing, edits, undoStack, redoStack]);

  const commitTitle = async () => {
    const clean = title.trim();
    if (!clean) {
      setTitle(clip.title);
      return;
    }
    if (clean !== clip.title) {
      await api.renameClip(clip.id, clean);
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

  const handleSaveEdits = async () => {
    setSaving(true);
    try {
      await commitTitle();
      await api.saveClipEdits(clip.id, edits);
      onUpdated();
      onNotify("Edits saved");
    } finally {
      setSaving(false);
    }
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

    setExportingMode(copyToClipboard ? "copy" : "export");
    try {
      const res = await api.exportClip(clip.id, edits, {
        target_size: exportPreset,
        aspect_ratio: aspectRatio,
        speed,
        subtitles:
          subtitleWords.length > 0 && subtitleStyle.enabled
            ? { words: subtitleWords, style: subtitleStyle }
            : null,
        copy_to_clipboard: copyToClipboard,
        output_path: outputPath,
      });
      if (res.copied_to_clipboard) {
        onNotify(`Copied clip (${formatBytes(res.file_size_bytes)}) to clipboard`);
      } else {
        onNotify(`Exported clip (${formatBytes(res.file_size_bytes)})`);
        await api.revealInExplorer(res.output_path);
      }
    } catch (e) {
      onNotify(`Export failed: ${String(e)}`);
    } finally {
      setExportingMode(null);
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

  const trimmedLen = Math.max(0.1, trimEnd - trimStart);

  return (
    <div className="h-full flex flex-col overflow-hidden bg-surface-0">
      {/* Header */}
      <header className="px-6 py-3.5 border-b border-zinc-900 bg-surface-1/80 flex items-center justify-between gap-4 shrink-0">
        <div className="flex items-center gap-3 min-w-0 flex-1">
          <button
            type="button"
            onClick={onBack}
            className="p-2 rounded-xl bg-surface-2 hover:bg-surface-3 border border-zinc-800 text-zinc-300 hover:text-white transition-colors"
          >
            <ArrowLeft className="w-4 h-4" />
          </button>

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
        </div>

        <div className="flex items-center gap-2 shrink-0">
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
            className="px-4 py-2 rounded-xl bg-accent hover:bg-accent-hover text-xs font-semibold text-white flex items-center gap-1.5 shadow-sm shadow-accent/25 transition-colors"
          >
            {saving ? (
              <Loader2 className="w-3.5 h-3.5 animate-spin" />
            ) : (
              <Save className="w-3.5 h-3.5" />
            )}
            Save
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

      {/* Main split */}
      <div className="flex-1 overflow-hidden grid grid-cols-1 lg:grid-cols-[1fr_390px]">
        {/* Left: Video preview + trimmer */}
        <div className="flex flex-col p-6 gap-4 overflow-y-auto">
          <div
            onClick={togglePlay}
            className="relative flex-1 min-h-[320px] rounded-2xl bg-black border border-zinc-800 overflow-hidden flex items-center justify-center cursor-pointer group"
          >
            <video
              ref={videoRef}
              src={api.mediaUrl(clip.file_path)}
              muted={multiTrackReady}
              onLoadedMetadata={(e) => {
                const d = e.currentTarget.duration;
                if (Number.isFinite(d) && d > 0) {
                  setDuration(d);
                  setEdits((prev) => ({
                    ...prev,
                    trim_end:
                      prev.trim_end === null
                        ? d
                        : Math.min(prev.trim_end, d),
                  }));
                }
              }}
              onTimeUpdate={handleTimeUpdate}
              onEnded={() => {
                setPlaying(false);
                syncAllAudioTo(trimStart, false);
              }}
              className="max-h-full max-w-full object-contain"
            />
            {/* Live visual crop frame guide for 9:16 Vertical (Shorts/TikTok) or 1:1 Square */}
            {aspectRatio !== "original" && (
              <div className="pointer-events-none absolute inset-0 flex items-center justify-center">
                <div
                  className={`h-full border-2 border-accent/90 shadow-[0_0_0_9999px_rgba(0,0,0,0.58)] ${
                    aspectRatio === "vertical9x16"
                      ? "aspect-[9/16]"
                      : "aspect-square"
                  }`}
                />
              </div>
            )}
            {/* Live animated CapCut-style subtitle preview */}
            <SubtitleLiveOverlay
              words={subtitleWords}
              style={subtitleStyle}
              currentTime={currentTime}
            />
            {!playing && (
              <div className="absolute inset-0 bg-black/25 flex items-center justify-center">
                <div className="w-16 h-16 rounded-full bg-accent/95 text-white flex items-center justify-center shadow-2xl shadow-accent/50 group-hover:scale-105 transition-transform">
                  <Play className="w-7 h-7 fill-white ml-1" />
                </div>
              </div>
            )}
          </div>

          {/* Transport + Medal/Clipchamp Filmstrip Timeline */}
          <div className="rounded-2xl bg-surface-1 border border-zinc-800/90 p-4 space-y-4">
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
              filmstripUrl={filmstripUrl}
              waveform={waveform}
              bookmarks={clip.bookmarks ?? []}
              onSeek={seekTo}
              onTrimDragStart={() => pushUndoSnapshot()}
              onChangeTrim={(start, end) =>
                setEdits((p) => ({ ...p, trim_start: start, trim_end: end }))
              }
            />
          </div>
        </div>

        {/* Right: Audio Mixer / Auto Subtitles + Clean Export */}
        <aside className="border-l border-zinc-900 bg-surface-1/60 p-5 flex flex-col justify-between gap-5 overflow-y-auto">
          <div className="space-y-4">
            {/* Panel Tab Switcher */}
            <div className="grid grid-cols-2 gap-1.5 p-1 rounded-xl bg-surface-0 border border-zinc-800/90">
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
              <div className="space-y-4">
                <div className="flex items-center justify-between">
                  <div className="flex items-center gap-2">
                    <Sliders className="w-4 h-4 text-accent" />
                    <h2 className="font-brand-black text-base text-white">
                      Audio Mixer
                    </h2>
                  </div>
                  {loadingTracks ? (
                    <span className="text-xs text-zinc-400 flex items-center gap-1">
                      <Loader2 className="w-3 h-3 animate-spin" /> Loading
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

                <p className="text-xs text-zinc-400 leading-relaxed">
                  Mute or rebalance individual audio devices anytime. Your
                  original clip file stays untouched.
                </p>

                <div className="space-y-3">
                  {displayTracks.map((track) => {
                const muted = edits.track_mutes[track.track_id] ?? false;
                const vol = edits.track_volumes[track.track_id] ?? 1.0;
                const pct = Math.round(vol * 100);
                const { icon: Icon, color, bg } = trackAccent(track.kind);

                return (
                  <div
                    key={track.track_id}
                    className={`rounded-2xl p-3.5 border transition-all ${
                      muted
                        ? "bg-surface-0/70 border-zinc-800/70 opacity-65"
                        : "bg-surface-2/80 border-zinc-800"
                    }`}
                  >
                    <div className="flex items-center justify-between gap-2 mb-2.5">
                      <div className="flex items-center gap-2.5 min-w-0">
                        <div
                          className={`w-7 h-7 rounded-lg ${bg} ${color} flex items-center justify-center shrink-0`}
                        >
                          <Icon className="w-3.5 h-3.5" />
                        </div>
                        <div className="min-w-0">
                          <div
                            title={track.label}
                            className="text-xs font-semibold text-zinc-100 leading-snug line-clamp-2"
                          >
                            {cleanTrackLabel(track.label)}
                          </div>
                          <div className="text-[11px] text-zinc-400">
                            {muted ? "Muted" : `${pct}%`}
                          </div>
                        </div>
                      </div>

                      <div className="flex items-center gap-1 shrink-0">
                        <button
                          type="button"
                          onClick={() => soloTrack(track.track_id)}
                          title="Solo this track"
                          className="px-2 py-1 rounded-lg bg-surface-0 hover:bg-surface-3 border border-zinc-800 text-[11px] font-semibold text-zinc-400 hover:text-white transition-colors"
                        >
                          Solo
                        </button>
                        <button
                          type="button"
                          onClick={() => toggleMute(track.track_id)}
                          title={muted ? "Unmute track" : "Mute track"}
                          className={`p-1.5 rounded-lg border transition-colors ${
                            muted
                              ? "bg-rose-500/20 border-rose-500/40 text-rose-400"
                              : "bg-surface-0 border-zinc-800 text-zinc-300 hover:text-white"
                          }`}
                        >
                          {muted ? (
                            <VolumeX className="w-3.5 h-3.5" />
                          ) : (
                            <Volume2 className="w-3.5 h-3.5" />
                          )}
                        </button>
                      </div>
                    </div>

                    <input
                      type="range"
                      min={0}
                      max={2}
                      step={0.05}
                      value={muted ? 0 : vol}
                      onMouseDown={() => pushUndoSnapshot()}
                      onChange={(e) =>
                        setVolume(track.track_id, parseFloat(e.target.value))
                      }
                      className="w-full clippy-slider"
                    />
                  </div>
                );
              })}
                </div>
              </div>
            )}
          </div>

          {/* Clean Export Section */}
          <div className="rounded-2xl bg-surface-2/80 border border-zinc-800 p-4 space-y-3">
            <div className="text-xs font-semibold text-zinc-200">
              Export Clip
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
                    label: "9:16 Vertical",
                    hint: "Centered crop for TikTok & Shorts",
                  },
                  {
                    value: "square1x1",
                    label: "1:1 Square",
                    hint: "Centered square crop",
                  },
                ]}
              />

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
                  value: "discord10_mb",
                  label: "Compact (under 10 MB)",
                  hint: "Best for quick chat uploads",
                },
                {
                  value: "discord25_mb",
                  label: "Medium (under 25 MB)",
                  hint: "Balanced quality & size",
                },
                {
                  value: "discord50_mb",
                  label: "High (under 50 MB)",
                  hint: "Higher bitrate",
                },
              ]}
            />
            </div>

            <div className="grid grid-cols-2 gap-2">
              <button
                type="button"
                disabled={exportingMode !== null}
                onClick={() => handleExport(false)}
                className="py-2.5 rounded-xl bg-accent hover:bg-accent-hover text-white text-xs font-semibold flex items-center justify-center gap-1.5 shadow-md shadow-accent/20 disabled:opacity-50 transition-colors"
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
                className="py-2.5 rounded-xl bg-surface-0 hover:bg-surface-3 border border-zinc-700 text-xs font-semibold text-zinc-100 flex items-center justify-center gap-1.5 disabled:opacity-50 transition-colors"
              >
                {exportingMode === "copy" ? (
                  <Loader2 className="w-3.5 h-3.5 animate-spin" />
                ) : (
                  <Copy className="w-3.5 h-3.5 text-sky-400" />
                )}
                Copy File
              </button>
            </div>
          </div>
        </aside>
      </div>

      <ConfirmModal
        open={confirmResetOpen}
        title="Reset clip edits?"
        description="This resets your trim handles and all audio track volumes back to their original levels."
        confirmLabel="Reset Edits"
        danger={false}
        onCancel={() => setConfirmResetOpen(false)}
        onConfirm={() => {
          setConfirmResetOpen(false);
          pushUndoSnapshot();
          setSpeed(1);
          setEdits({
            trim_start: 0,
            trim_end: duration,
            track_volumes: {},
            track_mutes: {},
          });
          onNotify("Reset trim and audio levels");
        }}
      />
    </div>
  );
}
