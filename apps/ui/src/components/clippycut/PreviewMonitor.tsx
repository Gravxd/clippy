import { memo, useEffect, useMemo, useRef, useState } from "react";
import {
  Bookmark,
  ChevronLeft,
  ChevronRight,
  Film,
  Keyboard,
  Pause,
  Play,
  SkipBack,
  SkipForward,
  Volume2,
  VolumeX,
} from "lucide-react";
import type {
  ExtractedTrackFile,
  ProjectAspect,
  SubtitleExportPayload,
  TimelineAudioClip,
  TimelineOverlay,
  TransitionKind,
} from "../../types";
import { api } from "../../api";
import { SubtitleLiveOverlay } from "../SubtitlePanel";
import { SafeZoneOverlay, type SafeZonePlatform } from "./SafeZoneOverlay";
import {
  ASPECT_PRESETS,
  aspectDimensions,
  findActiveClipAtTime,
  findTransitionOverlapAtTime,
  fmtPreciseTime,
  type PlacedClip,
} from "./timelineMath";

interface PreviewMonitorProps {
  placed: PlacedClip[];
  totalDuration: number;
  overlays: TimelineOverlay[];
  audioClips: TimelineAudioClip[];
  subtitles: SubtitleExportPayload | null;
  aspect: ProjectAspect;
  fps: number;
  safeZone: SafeZonePlatform;
  autoDuckDb: number;
  playhead: number;
  playing: boolean;
  selectedOverlayId: string | null;
  onPlayheadChange: (next: number) => void;
  onPlayingChange: (next: boolean) => void;
  onSelectOverlay: (id: string) => void;
  onBeginUndoTransaction: () => void;
  onUpdateOverlayDirect: (id: string, patch: Partial<TimelineOverlay>) => void;
  onAddBeatMarker: () => void;
}

function transitionStyles(
  kind: TransitionKind,
  progress: number
): {
  outStyle: React.CSSProperties;
  inStyle: React.CSSProperties;
  flashBg?: string;
  flashOpacity?: number;
} {
  const p = Math.min(1, Math.max(0, progress));
  const smooth = p * p * (3 - 2 * p);

  switch (kind) {
    case "fade":
    case "pixelize":
      return {
        outStyle: { opacity: 1 - smooth },
        inStyle: { opacity: smooth },
      };
    case "fade_black":
      return {
        outStyle: { opacity: p < 0.5 ? 1 - p * 2 : 0 },
        inStyle: { opacity: p >= 0.5 ? (p - 0.5) * 2 : 0 },
        flashBg: "#000000",
        flashOpacity: p < 0.5 ? p * 2 : (1 - p) * 2,
      };
    case "fade_white":
      return {
        outStyle: { opacity: p < 0.5 ? 1 - p * 2 : 0 },
        inStyle: { opacity: p >= 0.5 ? (p - 0.5) * 2 : 0 },
        flashBg: "#FFFFFF",
        flashOpacity: p < 0.5 ? p * 2 : (1 - p) * 2,
      };
    case "zoom_in":
      return {
        outStyle: {
          opacity: 1 - smooth,
          transform: `scale(${(1 + smooth * 0.35).toFixed(3)})`,
        },
        inStyle: {
          opacity: smooth,
          transform: `scale(${(1.25 - smooth * 0.25).toFixed(3)})`,
        },
      };
    case "slide_left":
    case "smooth_left":
      return {
        outStyle: { transform: `translateX(${(-smooth * 100).toFixed(2)}%)` },
        inStyle: { transform: `translateX(${((1 - smooth) * 100).toFixed(2)}%)` },
      };
    case "slide_right":
    case "smooth_right":
      return {
        outStyle: { transform: `translateX(${(smooth * 100).toFixed(2)}%)` },
        inStyle: { transform: `translateX(${(-(1 - smooth) * 100).toFixed(2)}%)` },
      };
    case "slide_up":
      return {
        outStyle: { transform: `translateY(${(-smooth * 100).toFixed(2)}%)` },
        inStyle: { transform: `translateY(${((1 - smooth) * 100).toFixed(2)}%)` },
      };
    case "slide_down":
      return {
        outStyle: { transform: `translateY(${(smooth * 100).toFixed(2)}%)` },
        inStyle: { transform: `translateY(${(-(1 - smooth) * 100).toFixed(2)}%)` },
      };
    case "wipe_left":
      return {
        outStyle: {},
        inStyle: { clipPath: `inset(0 0 0 ${((1 - smooth) * 100).toFixed(2)}%)` },
      };
    case "wipe_right":
      return {
        outStyle: {},
        inStyle: { clipPath: `inset(0 ${((1 - smooth) * 100).toFixed(2)}% 0 0)` },
      };
    case "wipe_up":
      return {
        outStyle: {},
        inStyle: { clipPath: `inset(${((1 - smooth) * 100).toFixed(2)}% 0 0 0)` },
      };
    case "wipe_down":
      return {
        outStyle: {},
        inStyle: { clipPath: `inset(0 0 ${((1 - smooth) * 100).toFixed(2)}% 0)` },
      };
    case "circle_open":
      return {
        outStyle: {},
        inStyle: { clipPath: `circle(${(smooth * 75).toFixed(1)}% at 50% 50%)` },
      };
    case "circle_close":
      return {
        outStyle: { clipPath: `circle(${((1 - smooth) * 75).toFixed(1)}% at 50% 50%)`, zIndex: 2 },
        inStyle: { zIndex: 1 },
      };
    case "radial":
    case "diag_tl":
      return {
        outStyle: { opacity: 1 - smooth },
        inStyle: { opacity: smooth },
      };
    default:
      return { outStyle: { opacity: 0 }, inStyle: { opacity: 1 } };
  }
}

export const PreviewMonitor = memo(function PreviewMonitor({
  placed,
  totalDuration,
  overlays,
  audioClips,
  subtitles,
  aspect,
  fps,
  safeZone,
  autoDuckDb,
  playhead,
  playing,
  selectedOverlayId,
  onPlayheadChange,
  onPlayingChange,
  onSelectOverlay,
  onBeginUndoTransaction,
  onUpdateOverlayDirect,
  onAddBeatMarker,
}: PreviewMonitorProps) {
  const [monitorMuted, setMonitorMuted] = useState(false);
  const [shortcutsOpen, setShortcutsOpen] = useState(false);
  const [editingOverlayId, setEditingOverlayId] = useState<string | null>(null);
  const [snapGuide, setSnapGuide] = useState<{ x: boolean; y: boolean }>({ x: false, y: false });
  const [previewWidth, setPreviewWidth] = useState(640);

  const canvasBoxRef = useRef<HTMLDivElement>(null);
  const shortcutsRef = useRef<HTMLDivElement>(null);

  // Dual A/B video decks for gapless cuts and live transition previews
  const videoARef = useRef<HTMLVideoElement>(null);
  const videoBRef = useRef<HTMLVideoElement>(null);
  const blurBgRef = useRef<HTMLVideoElement>(null);
  const splitCamRef = useRef<HTMLVideoElement>(null);

  // Isolated multi-track audio cache per source_clip_id
  const [extractedTracksByClip, setExtractedTracksByClip] = useState<
    Record<string, ExtractedTrackFile[]>
  >({});
  const fetchingClipTracksRef = useRef<Set<string>>(new Set());
  const audioCtxRef = useRef<AudioContext | null>(null);
  const isolatedAudioElsRef = useRef<
    Map<string, { el: HTMLAudioElement; gain: GainNode; src: string }>
  >(new Map());

  // Pooled music/SFX <audio> elements so ALL overlapping audio clips play simultaneously
  const musicPoolRef = useRef<Map<string, HTMLAudioElement>>(new Map());

  const activeInfo = useMemo(
    () => findActiveClipAtTime(placed, playhead),
    [placed, playhead]
  );
  const transitionInfo = useMemo(
    () => findTransitionOverlapAtTime(placed, playhead),
    [placed, playhead]
  );

  // Determine which clip goes on Deck A (primary/incoming) and Deck B (outgoing/preloaded next)
  const primaryItem = transitionInfo ? transitionInfo.incoming : activeInfo?.item ?? null;
  const secondaryItem = useMemo(() => {
    if (transitionInfo) return transitionInfo.outgoing;
    if (!primaryItem) return null;
    return placed[primaryItem.index + 1] ?? null;
  }, [transitionInfo, primaryItem, placed]);

  const primaryUrl = primaryItem ? api.mediaUrl(primaryItem.clip.file_path) : "";
  const secondaryUrl = secondaryItem ? api.mediaUrl(secondaryItem.clip.file_path) : "";

  const activeOverlays = useMemo(
    () =>
      overlays
        .filter((o) => playhead >= o.start_secs && playhead <= o.start_secs + o.duration_secs)
        .sort((a, b) => (a.lane ?? 0) - (b.lane ?? 0)),
    [overlays, playhead]
  );

  const activeClipHasIsolatedTracks = Boolean(
    primaryItem?.clip.source_clip_id &&
      primaryItem.clip.audio_tracks &&
      primaryItem.clip.audio_tracks.length > 0
  );
  const activeIsolatedFiles = primaryItem?.clip.source_clip_id
    ? extractedTracksByClip[primaryItem.clip.source_clip_id] ?? null
    : null;
  const useIsolatedPlayback = Boolean(
    activeClipHasIsolatedTracks && activeIsolatedFiles && activeIsolatedFiles.length > 0
  );

  // Measure preview box width for exact proportional overlay typography
  useEffect(() => {
    const el = canvasBoxRef.current;
    if (!el) return;
    const ro = new ResizeObserver((entries) => {
      const w = entries[0]?.contentRect?.width;
      if (w && w > 40) setPreviewWidth(w);
    });
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  // Close shortcuts popover on outside click / Escape
  useEffect(() => {
    if (!shortcutsOpen) return;
    const onDown = (e: MouseEvent) => {
      if (!shortcutsRef.current?.contains(e.target as Node)) setShortcutsOpen(false);
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setShortcutsOpen(false);
    };
    window.addEventListener("mousedown", onDown);
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("mousedown", onDown);
      window.removeEventListener("keydown", onKey);
    };
  }, [shortcutsOpen]);

  // Lazily extract isolated tracks for Clippy clips on the timeline that have audio_tracks
  useEffect(() => {
    for (const pl of placed) {
      const cid = pl.clip.source_clip_id;
      if (!cid || !pl.clip.audio_tracks || pl.clip.audio_tracks.length === 0) continue;
      if (extractedTracksByClip[cid] || fetchingClipTracksRef.current.has(cid)) continue;
      fetchingClipTracksRef.current.add(cid);
      api
        .prepareClipAudioTracks(cid)
        .then((files) => {
          setExtractedTracksByClip((prev) => ({ ...prev, [cid]: files }));
        })
        .catch(() => {
          // Silently fall back to native video audio if extraction isn't available
        })
        .finally(() => {
          fetchingClipTracksRef.current.delete(cid);
        });
    }
  }, [placed, extractedTracksByClip]);

  // Cleanup Web Audio & pooled elements on unmount
  useEffect(() => {
    const isoMap = isolatedAudioElsRef.current;
    const musMap = musicPoolRef.current;
    return () => {
      for (const entry of isoMap.values()) {
        entry.el.pause();
        entry.el.src = "";
      }
      isoMap.clear();
      for (const el of musMap.values()) {
        el.pause();
        el.src = "";
      }
      musMap.clear();
      if (audioCtxRef.current) {
        audioCtxRef.current.close().catch(() => {});
        audioCtxRef.current = null;
      }
    };
  }, []);

  // Sync primary Deck A video element (+ blur bg / split cam mirrors when visible)
  useEffect(() => {
    const v = videoARef.current;
    if (!v || !primaryItem || !activeInfo) return;

    const targetTime = transitionInfo
      ? transitionInfo.incomingSourceTime
      : activeInfo.sourceTime;
    const speed = Math.min(4, Math.max(0.25, primaryItem.clip.speed || 1));

    if (v.dataset.src !== primaryUrl) {
      v.dataset.src = primaryUrl;
      v.src = primaryUrl;
      v.load();
    }
    v.playbackRate = speed;

    // Mute native <video> if isolated Web Audio tracks are driving playback
    const effectiveMuted = monitorMuted || primaryItem.clip.muted || useIsolatedPlayback;
    v.muted = effectiveMuted;
    v.volume = effectiveMuted ? 0 : Math.min(1, Math.max(0, primaryItem.clip.volume));

    const drift = Math.abs(v.currentTime - targetTime);
    if ((!playing && drift > 0.03) || (playing && drift > 0.22)) {
      try {
        v.currentTime = targetTime;
      } catch {
        // ignore before loadedmetadata
      }
    }

    if (playing && v.paused) {
      v.play().catch(() => {});
    } else if (!playing && !v.paused) {
      v.pause();
    }

    // Mirror to blurred backdrop or split-cam video if active
    for (const mirror of [blurBgRef.current, splitCamRef.current]) {
      if (!mirror) continue;
      if (mirror.dataset.src !== primaryUrl) {
        mirror.dataset.src = primaryUrl;
        mirror.src = primaryUrl;
        mirror.load();
      }
      mirror.muted = true;
      mirror.playbackRate = speed;
      if (Math.abs(mirror.currentTime - targetTime) > (playing ? 0.22 : 0.04)) {
        try {
          mirror.currentTime = targetTime;
        } catch {
          // ignore
        }
      }
      if (playing && mirror.paused) mirror.play().catch(() => {});
      else if (!playing && !mirror.paused) mirror.pause();
    }
  }, [
    primaryItem,
    primaryUrl,
    activeInfo,
    transitionInfo,
    playing,
    monitorMuted,
    useIsolatedPlayback,
  ]);

  // Sync secondary Deck B (preloads next clip when idle, plays outgoing clip during transition)
  useEffect(() => {
    const v = videoBRef.current;
    if (!v || !secondaryItem || !secondaryUrl) return;

    if (v.dataset.src !== secondaryUrl) {
      v.dataset.src = secondaryUrl;
      v.src = secondaryUrl;
      v.load();
    }
    v.muted = true;
    const speed = Math.min(4, Math.max(0.25, secondaryItem.clip.speed || 1));
    v.playbackRate = speed;

    if (transitionInfo) {
      const target = transitionInfo.outgoingSourceTime;
      if (Math.abs(v.currentTime - target) > (playing ? 0.22 : 0.04)) {
        try {
          v.currentTime = target;
        } catch {
          // ignore
        }
      }
      if (playing && v.paused) v.play().catch(() => {});
      else if (!playing && !v.paused) v.pause();
    } else {
      // Pre-cue next clip at its trim_start so switching to it is instant
      if (!v.paused) v.pause();
      if (Math.abs(v.currentTime - secondaryItem.clip.trim_start) > 0.15) {
        try {
          v.currentTime = secondaryItem.clip.trim_start;
        } catch {
          // ignore
        }
      }
    }
  }, [secondaryItem, secondaryUrl, transitionInfo, playing]);

  // Sync isolated multi-track audio via Web Audio GainNodes (supports >1.0 boost!)
  useEffect(() => {
    const map = isolatedAudioElsRef.current;

    if (!useIsolatedPlayback || !primaryItem || !activeInfo || !activeIsolatedFiles) {
      for (const entry of map.values()) {
        if (!entry.el.paused) entry.el.pause();
      }
      return;
    }

    if (!audioCtxRef.current && playing) {
      try {
        audioCtxRef.current = new AudioContext();
      } catch {
        return;
      }
    }
    const ctx = audioCtxRef.current;
    if (ctx && ctx.state === "suspended" && playing) {
      ctx.resume().catch(() => {});
    }

    const activeTrackIds = new Set<string>();
    const targetTime = transitionInfo
      ? transitionInfo.incomingSourceTime
      : activeInfo.sourceTime;
    const speed = Math.min(4, Math.max(0.25, primaryItem.clip.speed || 1));
    const clipVol = primaryItem.clip.muted || monitorMuted ? 0 : primaryItem.clip.volume;

    for (const mix of primaryItem.clip.audio_tracks ?? []) {
      const file = activeIsolatedFiles.find((f) => f.track_id === mix.track_id);
      if (!file) continue;
      const key = `${primaryItem.clip.source_clip_id}:${mix.track_id}`;
      activeTrackIds.add(key);

      let entry = map.get(key);
      const url = api.mediaUrl(file.file_path);
      if (!entry && ctx) {
        const el = new Audio();
        el.crossOrigin = "anonymous";
        el.preload = "auto";
        el.src = url;
        const srcNode = ctx.createMediaElementSource(el);
        const gain = ctx.createGain();
        srcNode.connect(gain);
        gain.connect(ctx.destination);
        entry = { el, gain, src: url };
        map.set(key, entry);
      }
      if (!entry) continue;

      const gainVal = mix.muted ? 0 : Math.max(0, Math.min(2, mix.volume * clipVol));
      entry.gain.gain.value = gainVal;
      entry.el.playbackRate = speed;

      const drift = Math.abs(entry.el.currentTime - targetTime);
      if ((!playing && drift > 0.05) || (playing && drift > 0.25)) {
        try {
          entry.el.currentTime = targetTime;
        } catch {
          // ignore
        }
      }
      if (playing && gainVal > 0.001) {
        if (entry.el.paused) entry.el.play().catch(() => {});
      } else if (!entry.el.paused) {
        entry.el.pause();
      }
    }

    for (const [k, entry] of map.entries()) {
      if (!activeTrackIds.has(k) && !entry.el.paused) {
        entry.el.pause();
      }
    }
  }, [
    useIsolatedPlayback,
    primaryItem,
    activeInfo,
    transitionInfo,
    activeIsolatedFiles,
    playing,
    monitorMuted,
  ]);

  // Sync ALL overlapping Music/SFX clips simultaneously via audio element pool
  useEffect(() => {
    const pool = musicPoolRef.current;
    const liveIds = new Set(audioClips.map((a) => a.id));

    // Clean up deleted audio clips from pool
    for (const [id, el] of pool.entries()) {
      if (!liveIds.has(id)) {
        el.pause();
        el.src = "";
        pool.delete(id);
      }
    }

    // Approximate auto-duck attenuation when a main clip has unmuted audio
    const mainHasAudio = Boolean(primaryItem && !primaryItem.clip.muted && primaryItem.clip.volume > 0.05);
    const duckGain = Math.pow(10, Math.min(0, autoDuckDb || -10) / 20);

    for (const ac of audioClips) {
      let el = pool.get(ac.id);
      const url = api.mediaUrl(ac.file_path);
      if (!el) {
        el = new Audio();
        el.preload = "auto";
        el.src = url;
        pool.set(ac.id, el);
      }

      const inRange = playhead >= ac.start_secs && playhead <= ac.start_secs + ac.duration_secs;
      if (!inRange || ac.muted || monitorMuted) {
        if (!el.paused) el.pause();
        continue;
      }

      const local = playhead - ac.start_secs;
      let fadeFactor = 1;
      if (ac.fade_in_secs > 0.05 && local < ac.fade_in_secs) {
        fadeFactor *= Math.max(0, local / ac.fade_in_secs);
      }
      if (ac.fade_out_secs > 0.05 && ac.duration_secs - local < ac.fade_out_secs) {
        fadeFactor *= Math.max(0, (ac.duration_secs - local) / ac.fade_out_secs);
      }
      const duckFactor = ac.auto_duck && mainHasAudio ? duckGain : 1;
      el.volume = Math.min(1, Math.max(0, ac.volume * fadeFactor * duckFactor));

      const target = ac.trim_start + local;
      if (Math.abs(el.currentTime - target) > (playing ? 0.25 : 0.06)) {
        try {
          el.currentTime = target;
        } catch {
          // ignore
        }
      }
      if (playing && el.paused) el.play().catch(() => {});
      else if (!playing && !el.paused) el.pause();
    }
  }, [audioClips, playhead, playing, monitorMuted, primaryItem, autoDuckDb]);

  // Direct canvas overlay drag with magnetic center-axis snap
  const startOverlayDrag = (e: React.MouseEvent, ov: TimelineOverlay) => {
    if (editingOverlayId === ov.id) return;
    e.stopPropagation();
    e.preventDefault();
    onSelectOverlay(ov.id);
    const box = canvasBoxRef.current?.getBoundingClientRect();
    if (!box) return;
    onBeginUndoTransaction();
    const startMouseX = e.clientX;
    const startMouseY = e.clientY;
    const origX = ov.x;
    const origY = ov.y;

    const onMove = (ev: MouseEvent) => {
      let nx = Math.min(0.95, Math.max(0.05, origX + (ev.clientX - startMouseX) / box.width));
      let ny = Math.min(0.95, Math.max(0.05, origY + (ev.clientY - startMouseY) / box.height));
      let snapX = false;
      let snapY = false;
      if (!ev.altKey) {
        if (Math.abs(nx - 0.5) < 0.025) {
          nx = 0.5;
          snapX = true;
        }
        if (Math.abs(ny - 0.5) < 0.025) {
          ny = 0.5;
          snapY = true;
        }
      }
      setSnapGuide({ x: snapX, y: snapY });
      onUpdateOverlayDirect(ov.id, { x: nx, y: ny });
    };
    const onUp = () => {
      setSnapGuide({ x: false, y: false });
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
    };
    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
  };

  // Direct corner scale drag for selected overlay
  const startOverlayScale = (e: React.MouseEvent, ov: TimelineOverlay) => {
    e.stopPropagation();
    e.preventDefault();
    onBeginUndoTransaction();
    const startX = e.clientX;
    const origScale = ov.scale || 1;
    const onMove = (ev: MouseEvent) => {
      const next = Math.min(3, Math.max(0.3, origScale + (ev.clientX - startX) / 140));
      onUpdateOverlayDirect(ov.id, { scale: Number(next.toFixed(2)) });
    };
    const onUp = () => {
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
    };
    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
  };

  const aspectInfo = ASPECT_PRESETS.find((a) => a.id === aspect) ?? ASPECT_PRESETS[0];
  const { w: outW } = aspectDimensions(aspect);
  const scaleFactor = previewWidth / Math.max(360, outW);

  const frameMode = primaryItem?.clip.frame_mode ?? "crop";
  const isNonLandscape = aspect !== "landscape16x9";
  const cropX = activeInfo?.cropX ?? 0.5;
  const zoom = activeInfo?.zoom ?? 1;

  const transFx = transitionInfo
    ? transitionStyles(transitionInfo.kind, transitionInfo.progress)
    : null;

  const stepFrame = (dir: -1 | 1) => {
    onPlayingChange(false);
    const next = Math.min(totalDuration, Math.max(0, playhead + dir / Math.max(1, fps)));
    onPlayheadChange(next);
  };

  return (
    <section className="flex-1 min-w-0 flex flex-col items-center justify-center bg-[#0b0c10] p-4 relative overflow-hidden">
      {/* Aspect-locked preview container */}
      <div
        ref={canvasBoxRef}
        onClick={() => {
          if (editingOverlayId) {
            setEditingOverlayId(null);
            return;
          }
          if (placed.length > 0) onPlayingChange(!playing);
        }}
        className="relative bg-black rounded-xl overflow-hidden border border-white/[0.1] shadow-2xl flex items-center justify-center cursor-pointer"
        style={{
          aspectRatio: aspectInfo.cssRatio,
          maxHeight: "calc(100% - 54px)",
          maxWidth: "100%",
          height:
            aspect === "vertical9x16" || aspect === "portrait4x5"
              ? "calc(100% - 54px)"
              : undefined,
          width:
            aspect === "landscape16x9" || aspect === "square1x1" ? "100%" : undefined,
        }}
      >
        {placed.length === 0 ? (
          <div className="flex flex-col items-center gap-2 text-center px-6 text-zinc-500">
            <Film className="w-8 h-8 text-zinc-600" />
            <p className="text-sm font-medium text-zinc-300">Your timeline is empty</p>
            <p className="text-xs text-zinc-500 max-w-[260px]">
              Click any clip on the left or import media to start building your edit.
            </p>
          </div>
        ) : (
          <>
            {/* Blurred ambient backdrop when frame_mode === blur_fit on non-16:9 */}
            {frameMode === "blur_fit" && isNonLandscape && (
              <video
                ref={blurBgRef}
                muted
                playsInline
                className="absolute inset-0 w-full h-full object-cover scale-110 blur-xl brightness-75 pointer-events-none"
              />
            )}

            {/* Secondary Deck B (preloaded next clip, or outgoing clip during transition) */}
            <video
              ref={videoBRef}
              muted
              playsInline
              className={`absolute inset-0 w-full h-full pointer-events-none ${
                frameMode === "blur_fit" && isNonLandscape ? "object-contain" : "object-cover"
              }`}
              style={{
                display: transitionInfo ? "block" : "none",
                objectPosition: `${((transitionInfo?.outgoing.clip.crop_x ?? 0.5) * 100).toFixed(1)}% 50%`,
                ...(transFx?.outStyle ?? {}),
              }}
            />

            {/* Primary Deck A (Split Cam dual layout OR standard crop/blur_fit) */}
            {frameMode === "split_cam" && aspect === "vertical9x16" ? (
              <div
                className="absolute inset-0 flex flex-col pointer-events-none"
                style={transFx?.inStyle}
              >
                <div className="relative w-full overflow-hidden" style={{ height: "62%" }}>
                  <video
                    ref={videoARef}
                    playsInline
                    className="w-full h-full object-cover"
                    style={{
                      objectPosition: `${(cropX * 100).toFixed(1)}% 50%`,
                      transform: `scale(${zoom.toFixed(3)})`,
                    }}
                  />
                </div>
                <div
                  className="relative w-full overflow-hidden border-t border-white/15"
                  style={{ height: "38%" }}
                >
                  <video
                    ref={splitCamRef}
                    muted
                    playsInline
                    className="w-full h-full object-cover"
                    style={{
                      objectPosition: `${((primaryItem?.clip.split_cam_x ?? 0.85) * 100).toFixed(1)}% ${((primaryItem?.clip.split_cam_y ?? 0.82) * 100).toFixed(1)}%`,
                      transform: "scale(1.8)",
                    }}
                  />
                </div>
              </div>
            ) : (
              <video
                ref={videoARef}
                playsInline
                className={`absolute inset-0 w-full h-full pointer-events-none ${
                  frameMode === "blur_fit" && isNonLandscape ? "object-contain" : "object-cover"
                }`}
                style={{
                  objectPosition: `${(cropX * 100).toFixed(1)}% 50%`,
                  transform: `scale(${zoom.toFixed(3)})`,
                  ...(transFx?.inStyle ?? {}),
                }}
              />
            )}

            {/* Dip-to-Black / Flash-White transition veil */}
            {transFx?.flashBg && (transFx.flashOpacity ?? 0) > 0.01 && (
              <div
                className="absolute inset-0 pointer-events-none z-10"
                style={{
                  backgroundColor: transFx.flashBg,
                  opacity: transFx.flashOpacity,
                }}
              />
            )}
          </>
        )}

        {/* Magnetic center snap lines during overlay drag */}
        {snapGuide.x && (
          <div className="pointer-events-none absolute top-0 bottom-0 left-1/2 w-px bg-accent/80 z-30" />
        )}
        {snapGuide.y && (
          <div className="pointer-events-none absolute left-0 right-0 top-1/2 h-px bg-accent/80 z-30" />
        )}

        {/* Live Text & Image Overlays (proportional font size matching FFmpeg export 1:1) */}
        {activeOverlays.map((ov) => {
          const isSel = selectedOverlayId === ov.id;
          const isEditing = editingOverlayId === ov.id;
          const renderedFontPx = Math.max(
            11,
            Math.round((ov.font_size || 48) * (ov.scale || 1) * scaleFactor)
          );
          return (
            <div
              key={ov.id}
              onMouseDown={(e) => startOverlayDrag(e, ov)}
              onClick={(e) => {
                e.stopPropagation();
                onSelectOverlay(ov.id);
              }}
              onDoubleClick={(e) => {
                if (ov.kind === "text") {
                  e.stopPropagation();
                  onBeginUndoTransaction();
                  setEditingOverlayId(ov.id);
                }
              }}
              className={`absolute z-20 -translate-x-1/2 -translate-y-1/2 cursor-grab active:cursor-grabbing select-none ${
                isSel ? "ring-1.5 ring-accent rounded" : ""
              }`}
              style={{
                left: `${ov.x * 100}%`,
                top: `${ov.y * 100}%`,
              }}
            >
              {ov.kind === "text" ? (
                isEditing ? (
                  <input
                    autoFocus
                    value={ov.text}
                    onChange={(e) => onUpdateOverlayDirect(ov.id, { text: e.target.value })}
                    onBlur={() => setEditingOverlayId(null)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter" || e.key === "Escape") {
                        setEditingOverlayId(null);
                      }
                    }}
                    onClick={(e) => e.stopPropagation()}
                    className="font-black text-center bg-black/75 border border-accent rounded px-2 py-0.5 focus:outline-none"
                    style={{
                      color: ov.color || "#FFFFFF",
                      fontSize: `${renderedFontPx}px`,
                    }}
                  />
                ) : (
                  <div
                    className="font-black whitespace-nowrap px-2 py-0.5 rounded leading-tight"
                    style={{
                      color: ov.color || "#FFFFFF",
                      fontSize: `${renderedFontPx}px`,
                      backgroundColor: ov.background_pill ? "rgba(0,0,0,0.68)" : "transparent",
                      textShadow: ov.background_pill
                        ? "none"
                        : "0 2px 6px rgba(0,0,0,0.9), 0 0 2px rgba(0,0,0,0.95)",
                    }}
                  >
                    {ov.text || "Double-click to edit"}
                  </div>
                )
              ) : ov.image_path ? (
                <img
                  src={api.mediaUrl(ov.image_path)}
                  alt=""
                  draggable={false}
                  style={{
                    width: `${Math.max(36, Math.round(previewWidth * 0.25 * (ov.scale || 1)))}px`,
                  }}
                  className="pointer-events-none select-none"
                />
              ) : null}

              {/* Corner resize handle when selected */}
              {isSel && !isEditing && (
                <div
                  onMouseDown={(e) => startOverlayScale(e, ov)}
                  title="Drag to scale"
                  className="absolute -bottom-1.5 -right-1.5 w-3 h-3 rounded-full bg-accent border-2 border-white cursor-nwse-resize"
                />
              )}
            </div>
          );
        })}

        {/* Live Project Auto-Captions (container already matches target aspect ratio) */}
        {subtitles && (
          <SubtitleLiveOverlay
            words={subtitles.words}
            style={subtitles.style}
            currentTime={playhead}
            aspectRatio="original"
          />
        )}

        {/* Platform Safe-Zone Guide */}
        <SafeZoneOverlay platform={safeZone} />
      </div>

      {/* Transport bar */}
      <div className="mt-3 flex items-center gap-2 px-3 py-1.5 rounded-full bg-[#15161d] border border-white/[0.08]">
        <button
          type="button"
          onClick={() => {
            onPlayingChange(false);
            onPlayheadChange(0);
          }}
          title="Jump to start (Home)"
          className="p-1 text-zinc-400 hover:text-white transition-colors"
        >
          <SkipBack className="w-3.5 h-3.5" />
        </button>

        <button
          type="button"
          onClick={() => stepFrame(-1)}
          title="Previous frame (←)"
          className="p-1 text-zinc-400 hover:text-white transition-colors"
        >
          <ChevronLeft className="w-3.5 h-3.5" />
        </button>

        <button
          type="button"
          onClick={() => placed.length > 0 && onPlayingChange(!playing)}
          title="Play / Pause (Space)"
          className="w-8 h-8 rounded-full bg-accent hover:bg-accent-hover text-white flex items-center justify-center transition-colors"
        >
          {playing ? (
            <Pause className="w-4 h-4 fill-current" />
          ) : (
            <Play className="w-4 h-4 fill-current ml-0.5" />
          )}
        </button>

        <button
          type="button"
          onClick={() => stepFrame(1)}
          title="Next frame (→)"
          className="p-1 text-zinc-400 hover:text-white transition-colors"
        >
          <ChevronRight className="w-3.5 h-3.5" />
        </button>

        <button
          type="button"
          onClick={() => {
            onPlayingChange(false);
            onPlayheadChange(totalDuration);
          }}
          title="Jump to end (End)"
          className="p-1 text-zinc-400 hover:text-white transition-colors"
        >
          <SkipForward className="w-3.5 h-3.5" />
        </button>

        <div className="w-px h-4 bg-white/[0.08] mx-0.5" />

        <span className="font-mono text-xs text-zinc-200 tabular-nums min-w-[106px] text-center">
          {fmtPreciseTime(playhead)}{" "}
          <span className="text-zinc-500">/ {fmtPreciseTime(totalDuration)}</span>
        </span>

        <div className="w-px h-4 bg-white/[0.08] mx-0.5" />

        <button
          type="button"
          onClick={onAddBeatMarker}
          title="Drop Beat Marker at playhead (M)"
          className="p-1 text-zinc-400 hover:text-amber-300 transition-colors"
        >
          <Bookmark className="w-3.5 h-3.5" />
        </button>

        <button
          type="button"
          onClick={() => setMonitorMuted((m) => !m)}
          title={monitorMuted ? "Unmute preview" : "Mute preview"}
          className="p-1 text-zinc-400 hover:text-white transition-colors"
        >
          {monitorMuted ? (
            <VolumeX className="w-3.5 h-3.5 text-rose-400" />
          ) : (
            <Volume2 className="w-3.5 h-3.5" />
          )}
        </button>

        {/* Clean Shortcuts popover button */}
        <div className="relative" ref={shortcutsRef}>
          <button
            type="button"
            onClick={() => setShortcutsOpen((v) => !v)}
            title="Keyboard shortcuts"
            className={`p-1 transition-colors ${
              shortcutsOpen ? "text-accent" : "text-zinc-400 hover:text-white"
            }`}
          >
            <Keyboard className="w-3.5 h-3.5" />
          </button>
          {shortcutsOpen && (
            <div className="absolute bottom-9 right-0 z-40 w-[235px] rounded-xl bg-[#161720] border border-white/[0.1] shadow-2xl p-3 text-[11px] space-y-1.5">
              <p className="text-[10px] font-semibold uppercase tracking-wider text-zinc-400 mb-2">
                Shortcuts
              </p>
              {[
                ["Space / K", "Play / Pause"],
                ["← / →", "Step 1 frame"],
                ["S", "Split clip at playhead"],
                ["V / C", "Select / Razor tool"],
                ["M", "Add beat marker"],
                ["Del", "Delete selected item"],
                ["Ctrl + Z / Y", "Undo / Redo"],
                ["Ctrl + S", "Save project"],
                ["Ctrl + Scroll", "Zoom timeline"],
              ].map(([k, desc]) => (
                <div key={k} className="flex items-center justify-between gap-2">
                  <span className="text-zinc-400">{desc}</span>
                  <kbd className="px-1.5 py-0.5 rounded bg-white/[0.06] border border-white/[0.08] font-mono text-[10px] text-zinc-200">
                    {k}
                  </kbd>
                </div>
              ))}
            </div>
          )}
        </div>
      </div>
    </section>
  );
});
