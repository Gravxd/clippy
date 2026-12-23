import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type MutableRefObject,
} from "react";
import { listen } from "@tauri-apps/api/event";
import {
  Check,
  ChevronDown,
  Copy,
  Download,
  FileCode2,
  FolderOpen,
  Loader2,
  Plus,
  Redo2,
  Save,
  Trash2,
  Undo2,
  X,
} from "lucide-react";
import type {
  AudioMasteringSettings,
  ClipRecord,
  ExportResult,
  ExportTargetSize,
  LocalMediaProbe,
  ProjectAspect,
  ProjectDocument,
  ProjectRecord,
  SubtitleStyle,
  TimelineAudioClip,
  TimelineClip,
  TimelineOverlay,
  TransitionKind,
  WhisperStatus,
} from "../../types";
import { api, formatBytes } from "../../api";
import { Select } from "../Select";
import { ConfirmModal } from "../ConfirmModal";
import { ToggleSwitch } from "../ToggleSwitch";
import { DEFAULT_SUBTITLE_STYLE } from "../SubtitlePanel";
import { MediaBin, type TextPresetItem } from "./MediaBin";
import { PreviewMonitor } from "./PreviewMonitor";
import { EditorTimeline, type EditorSelection } from "./EditorTimeline";
import { ClipInspector } from "./ClipInspector";
import type { SafeZonePlatform } from "./SafeZoneOverlay";
import {
  clipRecordToTimelineClips,
  collectRemappedProjectSubtitles,
  computeTimelineLayout,
  createNewProject,
  findActiveClipAtTime,
  makeId,
  nextFreeAudioLane,
  nextFreeOverlayLane,
  sampleClipKeyframes,
} from "./timelineMath";

interface ClippyCutViewProps {
  clips: ClipRecord[];
  gameIcons: Record<string, string>;
  defaultWatermark: boolean;
  defaultExportDir: string;
  incomingClips?: ClipRecord[] | null;
  onConsumedIncoming?: () => void;
  onDirtyChange?: (dirty: boolean) => void;
  saveActionRef?: MutableRefObject<(() => Promise<boolean>) | null>;
  onNotify: (msg: string) => void;
}

const MAX_UNDO = 60;

export function ClippyCutView({
  clips,
  gameIcons,
  defaultWatermark,
  defaultExportDir,
  incomingClips,
  onConsumedIncoming,
  onDirtyChange,
  saveActionRef,
  onNotify,
}: ClippyCutViewProps) {
  const [projects, setProjects] = useState<ProjectRecord[]>([]);
  const [project, setProject] = useState<ProjectRecord>(() =>
    createNewProject("Untitled Edit", [], defaultWatermark)
  );
  const projectRef = useRef<ProjectRecord>(project);
  projectRef.current = project;

  const [saveState, setSaveState] = useState<"saved" | "dirty" | "saving">("saved");
  const editRevRef = useRef(0);
  const [confirmDeleteProject, setConfirmDeleteProject] = useState(false);
  const [importedAssets, setImportedAssets] = useState<LocalMediaProbe[]>([]);
  const [whisperStatus, setWhisperStatus] = useState<WhisperStatus | null>(null);
  const [captionBusy, setCaptionBusy] = useState(false);

  // Playback & interaction state
  const [playhead, setPlayhead] = useState(0);
  const [playing, setPlaying] = useState(false);
  const [tool, setTool] = useState<"select" | "razor">("select");
  const [snapEnabled, setSnapEnabled] = useState(true);
  const [selection, setSelection] = useState<EditorSelection>(null);

  // Clean transaction undo/redo stacks (never mutated inside state updaters)
  const [undoStack, setUndoStack] = useState<ProjectDocument[]>([]);
  const [redoStack, setRedoStack] = useState<ProjectDocument[]>([]);

  // Export popover & persistent result banner
  const [exportOpen, setExportOpen] = useState(false);
  const [advancedExportOpen, setAdvancedExportOpen] = useState(false);
  const [exportTarget, setExportTarget] = useState<ExportTargetSize>("original");
  const [exportCopy, setExportCopy] = useState(false);
  const [exporting, setExporting] = useState(false);
  const [cancellingExport, setCancellingExport] = useState(false);
  const [exportPct, setExportPct] = useState(0);
  const [lastExportResult, setLastExportResult] = useState<ExportResult | null>(null);
  const exportPopoverRef = useRef<HTMLDivElement>(null);
  const activeExportJobIdRef = useRef<string | null>(null);

  const rafRef = useRef<number | null>(null);
  const lastFrameRef = useRef<number>(0);

  const doc = project.document;
  const safeZone: SafeZonePlatform = (doc.safe_zone as SafeZonePlatform) || "none";
  const beatMarkers = doc.beat_markers ?? [];

  const { placed, totalDuration } = useMemo(
    () => computeTimelineLayout(doc.clips),
    [doc.clips]
  );

  const remappedSubtitles = useMemo(
    () => collectRemappedProjectSubtitles(placed),
    [placed]
  );

  const selectedClip = useMemo(
    () =>
      selection?.kind === "clip"
        ? doc.clips.find((c) => c.id === selection.id) ?? null
        : null,
    [doc.clips, selection]
  );
  const selectedClipPlaced = useMemo(
    () =>
      selection?.kind === "clip"
        ? placed.find((p) => p.clip.id === selection.id) ?? null
        : null,
    [placed, selection]
  );
  const selectedOverlay = useMemo(
    () =>
      selection?.kind === "overlay"
        ? doc.overlays.find((o) => o.id === selection.id) ?? null
        : null,
    [doc.overlays, selection]
  );
  const selectedAudio = useMemo(
    () =>
      selection?.kind === "audio"
        ? doc.audio_clips.find((a) => a.id === selection.id) ?? null
        : null,
    [doc.audio_clips, selection]
  );

  // Sync dirty status up to App.tsx for tab-switch & window-close protection
  useEffect(() => {
    onDirtyChange?.(saveState === "dirty" || saveState === "saving");
  }, [saveState, onDirtyChange]);

  // Cleanup dirty flag & cancel any active render on unmount
  useEffect(() => {
    return () => {
      onDirtyChange?.(false);
      if (activeExportJobIdRef.current) {
        api.cancelExport(activeExportJobIdRef.current).catch(() => {});
        activeExportJobIdRef.current = null;
      }
    };
  }, [onDirtyChange]);

  // Persist helper (uses editRevRef so edits made mid-save are never marked saved)
  const persistProject = useCallback(
    async (target: ProjectRecord, silent = false): Promise<boolean> => {
      const startRev = editRevRef.current;
      setSaveState("saving");
      try {
        const stamped: ProjectRecord = {
          ...target,
          updated_at: new Date().toISOString(),
        };
        await api.saveProject(stamped);
        setProject((prev) => (prev.id === stamped.id ? { ...prev, updated_at: stamped.updated_at } : prev));
        setProjects((prev) => {
          const exists = prev.some((p) => p.id === stamped.id);
          return exists
            ? prev.map((p) => (p.id === stamped.id ? stamped : p))
            : [stamped, ...prev];
        });
        setSaveState(editRevRef.current === startRev ? "saved" : "dirty");
        if (!silent) onNotify(`Saved "${stamped.name}"`);
        return true;
      } catch (e) {
        setSaveState("dirty");
        if (!silent) onNotify(`Save failed: ${String(e)}`);
        return false;
      }
    },
    [onNotify]
  );

  // Register save callback for App.tsx's "Save & Leave" / "Save & Close" modal
  useEffect(() => {
    if (!saveActionRef) return;
    saveActionRef.current = () => persistProject(projectRef.current, true);
    return () => {
      saveActionRef.current = null;
    };
  }, [saveActionRef, persistProject]);

  // Debounced autosave (2 seconds after last edit)
  useEffect(() => {
    if (saveState !== "dirty") return;
    const timer = setTimeout(() => {
      persistProject(projectRef.current, true);
    }, 2000);
    return () => clearTimeout(timer);
  }, [saveState, project, persistProject]);

  // Load saved projects + Whisper status on mount
  useEffect(() => {
    let active = true;
    api
      .listProjects()
      .then((list) => {
        if (!active) return;
        setProjects(list);
        if (incomingClips && incomingClips.length > 0) {
          // Reuse existing single-clip project if one already exists for this clip
          if (incomingClips.length === 1) {
            const targetId = incomingClips[0].id;
            const existing = list.find(
              (p) =>
                p.document.clips.length > 0 &&
                p.document.clips.every((c) => c.source_clip_id === targetId)
            );
            if (existing) {
              setProject(existing);
              setSelection(
                existing.document.clips[0]
                  ? { kind: "clip", id: existing.document.clips[0].id }
                  : null
              );
              setSaveState("saved");
              onConsumedIncoming?.();
              return;
            }
          }
          const title =
            incomingClips.length === 1
              ? incomingClips[0].title || "New Edit"
              : `${incomingClips[0].game_name || "Montage"} (${incomingClips.length} clips)`;
          const fresh = createNewProject(title, incomingClips, defaultWatermark);
          setProject(fresh);
          setSelection(
            fresh.document.clips[0]
              ? { kind: "clip", id: fresh.document.clips[0].id }
              : null
          );
          setSaveState("dirty");
          onConsumedIncoming?.();
        } else if (list.length > 0) {
          setProject(list[0]);
          setSelection(
            list[0].document.clips[0]
              ? { kind: "clip", id: list[0].document.clips[0].id }
              : null
          );
          setSaveState("saved");
        }
      })
      .catch(() => {});

    api.getWhisperStatus().then(setWhisperStatus).catch(() => {});

    return () => {
      active = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // Handle incoming clips pushed later while Video Editor is already mounted
  useEffect(() => {
    if (!incomingClips || incomingClips.length === 0) return;
    if (incomingClips.length === 1) {
      const targetId = incomingClips[0].id;
      const existing = projects.find(
        (p) =>
          p.document.clips.length > 0 &&
          p.document.clips.every((c) => c.source_clip_id === targetId)
      );
      if (existing) {
        setProject(existing);
        setPlayhead(0);
        setPlaying(false);
        setUndoStack([]);
        setRedoStack([]);
        setSelection(
          existing.document.clips[0]
            ? { kind: "clip", id: existing.document.clips[0].id }
            : null
        );
        setSaveState("saved");
        onConsumedIncoming?.();
        return;
      }
    }
    const title =
      incomingClips.length === 1
        ? incomingClips[0].title || "New Edit"
        : `${incomingClips[0].game_name || "Montage"} (${incomingClips.length} clips)`;
    const fresh = createNewProject(title, incomingClips, defaultWatermark);
    setProject(fresh);
    setPlayhead(0);
    setPlaying(false);
    setUndoStack([]);
    setRedoStack([]);
    setSelection(
      fresh.document.clips[0] ? { kind: "clip", id: fresh.document.clips[0].id } : null
    );
    setSaveState("dirty");
    onConsumedIncoming?.();
  }, [incomingClips, projects, defaultWatermark, onConsumedIncoming]);

  // Close export popover on Escape or outside click
  useEffect(() => {
    if (!exportOpen) return;
    const onDown = (e: MouseEvent) => {
      if (!exportPopoverRef.current?.contains(e.target as Node)) {
        setExportOpen(false);
      }
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setExportOpen(false);
    };
    window.addEventListener("mousedown", onDown);
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("mousedown", onDown);
      window.removeEventListener("keydown", onKey);
    };
  }, [exportOpen]);

  // Clean transaction undo snapshot (call ONCE before drag/slider/text edit)
  const beginUndoTransaction = useCallback(() => {
    const snap = structuredClone(projectRef.current.document);
    setUndoStack((s) => [...s.slice(-(MAX_UNDO - 1)), snap]);
    setRedoStack([]);
  }, []);

  // Mutate document safely (NEVER mutating undo inside setProject updater!)
  const mutateDoc = useCallback(
    (updater: (d: ProjectDocument) => ProjectDocument, pushUndo = true) => {
      if (pushUndo) {
        const snap = structuredClone(projectRef.current.document);
        setUndoStack((s) => [...s.slice(-(MAX_UNDO - 1)), snap]);
        setRedoStack([]);
      }
      editRevRef.current += 1;
      setProject((prev) => ({
        ...prev,
        updated_at: new Date().toISOString(),
        document: updater(prev.document),
      }));
      setSaveState("dirty");
    },
    []
  );

  const handleUndo = useCallback(() => {
    if (undoStack.length === 0) return;
    const last = undoStack[undoStack.length - 1];
    const currentSnap = structuredClone(projectRef.current.document);
    setUndoStack((s) => s.slice(0, -1));
    setRedoStack((r) => [...r.slice(-(MAX_UNDO - 1)), currentSnap]);
    editRevRef.current += 1;
    setProject((prev) => ({
      ...prev,
      updated_at: new Date().toISOString(),
      document: last,
    }));
    setSaveState("dirty");
  }, [undoStack]);

  const handleRedo = useCallback(() => {
    if (redoStack.length === 0) return;
    const next = redoStack[redoStack.length - 1];
    const currentSnap = structuredClone(projectRef.current.document);
    setRedoStack((r) => r.slice(0, -1));
    setUndoStack((s) => [...s.slice(-(MAX_UNDO - 1)), currentSnap]);
    editRevRef.current += 1;
    setProject((prev) => ({
      ...prev,
      updated_at: new Date().toISOString(),
      document: next,
    }));
    setSaveState("dirty");
  }, [redoStack]);

  // Smooth RAF playback clock
  useEffect(() => {
    if (!playing) {
      if (rafRef.current) cancelAnimationFrame(rafRef.current);
      rafRef.current = null;
      return;
    }
    lastFrameRef.current = performance.now();
    const step = (now: number) => {
      const dt = Math.min(0.1, (now - lastFrameRef.current) / 1000);
      lastFrameRef.current = now;
      setPlayhead((prev) => {
        const next = prev + dt;
        if (next >= Math.max(0.05, totalDuration)) {
          setPlaying(false);
          return totalDuration;
        }
        return next;
      });
      rafRef.current = requestAnimationFrame(step);
    };
    rafRef.current = requestAnimationFrame(step);
    return () => {
      if (rafRef.current) cancelAnimationFrame(rafRef.current);
      rafRef.current = null;
    };
  }, [playing, totalDuration]);

  // Clamp playhead when clips shorten or are deleted
  useEffect(() => {
    if (playhead > totalDuration && totalDuration > 0) {
      setPlayhead(totalDuration);
    } else if (totalDuration === 0 && playhead !== 0) {
      setPlayhead(0);
    }
  }, [totalDuration, playhead]);

  // --- Clip, Overlay, Audio & Marker Operations ---

  const handleAddClip = useCallback(
    (clip: ClipRecord) => {
      const items = clipRecordToTimelineClips(clip);
      mutateDoc((d) => ({ ...d, clips: [...d.clips, ...items] }));
      if (items[0]) setSelection({ kind: "clip", id: items[0].id });
    },
    [mutateDoc]
  );

  const handleAddClipsBulk = useCallback(
    (list: ClipRecord[]) => {
      const items = list.flatMap((c) => clipRecordToTimelineClips(c));
      if (items.length === 0) return;
      mutateDoc((d) => ({ ...d, clips: [...d.clips, ...items] }));
      setSelection({ kind: "clip", id: items[0].id });
      onNotify(`Added ${list.length} clips to timeline`);
    },
    [mutateDoc, onNotify]
  );

  const handleAddImportedAsset = useCallback(
    (asset: LocalMediaProbe) => {
      if (asset.media_kind === "video") {
        const vc: TimelineClip = {
          id: makeId("vc"),
          source_clip_id: null,
          file_path: asset.file_path,
          label: asset.label,
          source_duration: asset.duration_secs,
          trim_start: 0,
          trim_end: asset.duration_secs,
          speed: 1,
          volume: 1,
          muted: false,
          audio_fade_in: 0,
          audio_fade_out: 0,
          frame_mode: "crop",
          crop_x: 0.5,
          zoom: 1,
          split_cam_x: 0.85,
          split_cam_y: 0.82,
          keyframes: [],
          transition_in: "none",
          transition_duration: 0.35,
          has_audio: asset.has_audio,
        };
        mutateDoc((d) => ({ ...d, clips: [...d.clips, vc] }));
        setSelection({ kind: "clip", id: vc.id });
      } else if (asset.media_kind === "audio") {
        const dur = Math.min(asset.duration_secs, Math.max(10, totalDuration || 30));
        const lane = nextFreeAudioLane(projectRef.current.document.audio_clips, playhead, dur);
        const ac: TimelineAudioClip = {
          id: makeId("ac"),
          lane,
          file_path: asset.file_path,
          label: asset.label,
          source_duration: asset.duration_secs,
          start_secs: playhead,
          trim_start: 0,
          duration_secs: dur,
          volume: 0.65,
          muted: false,
          fade_in_secs: 0.5,
          fade_out_secs: 1.0,
          auto_duck: true,
        };
        mutateDoc((d) => ({ ...d, audio_clips: [...d.audio_clips, ac] }));
        setSelection({ kind: "audio", id: ac.id });
      } else if (asset.media_kind === "image") {
        const dur = 4;
        const lane = nextFreeOverlayLane(projectRef.current.document.overlays, playhead, dur);
        const ov: TimelineOverlay = {
          id: makeId("ov"),
          kind: "image",
          lane,
          start_secs: playhead,
          duration_secs: dur,
          x: 0.5,
          y: 0.5,
          scale: 1,
          text: "",
          color: "#FFFFFF",
          font_size: 48,
          background_pill: false,
          image_path: asset.file_path,
        };
        mutateDoc((d) => ({ ...d, overlays: [...d.overlays, ov] }));
        setSelection({ kind: "overlay", id: ov.id });
      }
    },
    [mutateDoc, playhead, totalDuration]
  );

  const handleImportAssets = useCallback(async () => {
    try {
      const paths = await api.pickProjectAssets();
      if (!paths.length) return;
      const probed: LocalMediaProbe[] = [];
      for (const p of paths) {
        try {
          probed.push(await api.probeLocalMedia(p));
        } catch (e) {
          onNotify(`Could not import ${p}: ${String(e)}`);
        }
      }
      if (probed.length > 0) {
        setImportedAssets((prev) => {
          const seen = new Set(prev.map((x) => x.file_path));
          return [...probed.filter((x) => !seen.has(x.file_path)), ...prev];
        });
        for (const a of probed) {
          handleAddImportedAsset(a);
        }
        onNotify(`Imported ${probed.length} asset${probed.length === 1 ? "" : "s"}`);
      }
    } catch (e) {
      onNotify(`Import failed: ${String(e)}`);
    }
  }, [handleAddImportedAsset, onNotify]);

  const handleAddTextPreset = useCallback(
    (preset?: TextPresetItem) => {
      const p: TextPresetItem = preset ?? {
        label: "Impact Title",
        text: "CLUTCH MOMENT",
        size: 64,
        color: "#FFFFFF",
        bg: false,
        y: 0.22,
      };
      const dur = 3.5;
      const lane = nextFreeOverlayLane(projectRef.current.document.overlays, playhead, dur);
      const ov: TimelineOverlay = {
        id: makeId("ov"),
        kind: "text",
        lane,
        start_secs: playhead,
        duration_secs: dur,
        x: 0.5,
        y: p.y,
        scale: 1,
        text: p.text,
        color: p.color,
        font_size: p.size,
        background_pill: p.bg,
        image_path: null,
      };
      mutateDoc((d) => ({ ...d, overlays: [...d.overlays, ov] }));
      setSelection({ kind: "overlay", id: ov.id });
    },
    [mutateDoc, playhead]
  );

  const handleSplitAtPlayhead = useCallback(
    (explicitClipId?: string, atTimelineTime?: number) => {
      const t = atTimelineTime ?? playhead;
      const targetPlaced = explicitClipId
        ? placed.find((p) => p.clip.id === explicitClipId) ?? null
        : findActiveClipAtTime(placed, t)?.item ?? null;
      if (!targetPlaced) return;

      const localOut = t - targetPlaced.start;
      if (localOut < 0.15 || targetPlaced.duration - localOut < 0.15) {
        onNotify("Move the playhead inside the clip to split it");
        return;
      }

      const orig = targetPlaced.clip;
      const speed = Math.min(4, Math.max(0.25, orig.speed || 1));
      const splitSrc = orig.trim_start + localOut * speed;

      const leftClip: TimelineClip = {
        ...structuredClone(orig),
        trim_end: splitSrc,
        audio_fade_out: 0,
      };
      const rightClip: TimelineClip = {
        ...structuredClone(orig),
        id: makeId("vc"),
        trim_start: splitSrc,
        audio_fade_in: 0,
        transition_in: "none",
      };

      mutateDoc((d) => {
        const idx = d.clips.findIndex((c) => c.id === orig.id);
        if (idx < 0) return d;
        const next = [...d.clips];
        next.splice(idx, 1, leftClip, rightClip);
        return { ...d, clips: next };
      });
      setSelection({ kind: "clip", id: rightClip.id });
    },
    [placed, playhead, mutateDoc, onNotify]
  );

  const handleReorderClip = useCallback(
    (fromIdx: number, toIdx: number) => {
      mutateDoc((d) => {
        if (fromIdx < 0 || fromIdx >= d.clips.length) return d;
        const next = [...d.clips];
        const [moved] = next.splice(fromIdx, 1);
        next.splice(Math.max(0, Math.min(next.length, toIdx)), 0, moved);
        // Clip 0 cannot have an incoming transition
        if (next[0] && next[0].transition_in !== "none") {
          next[0] = { ...next[0], transition_in: "none" };
        }
        return { ...d, clips: next };
      });
    },
    [mutateDoc]
  );

  const handleDuplicateClip = useCallback(
    (id: string) => {
      mutateDoc((d) => {
        const idx = d.clips.findIndex((c) => c.id === id);
        if (idx < 0) return d;
        const copy: TimelineClip = {
          ...structuredClone(d.clips[idx]),
          id: makeId("vc"),
          transition_in: "none",
        };
        const next = [...d.clips];
        next.splice(idx + 1, 0, copy);
        return { ...d, clips: next };
      });
    },
    [mutateDoc]
  );

  const handleDeleteClip = useCallback(
    (id: string) => {
      mutateDoc((d) => ({ ...d, clips: d.clips.filter((c) => c.id !== id) }));
      setSelection((sel) => (sel?.kind === "clip" && sel.id === id ? null : sel));
    },
    [mutateDoc]
  );

  const handleDeleteOverlay = useCallback(
    (id: string) => {
      mutateDoc((d) => ({ ...d, overlays: d.overlays.filter((o) => o.id !== id) }));
      setSelection((sel) => (sel?.kind === "overlay" && sel.id === id ? null : sel));
    },
    [mutateDoc]
  );

  const handleDuplicateOverlay = useCallback(
    (id: string) => {
      mutateDoc((d) => {
        const orig = d.overlays.find((o) => o.id === id);
        if (!orig) return d;
        const nextStart = orig.start_secs + orig.duration_secs;
        const copy: TimelineOverlay = {
          ...structuredClone(orig),
          id: makeId("ov"),
          start_secs: nextStart,
          lane: nextFreeOverlayLane(d.overlays, nextStart, orig.duration_secs),
        };
        return { ...d, overlays: [...d.overlays, copy] };
      });
    },
    [mutateDoc]
  );

  const handleDeleteAudio = useCallback(
    (id: string) => {
      mutateDoc((d) => ({ ...d, audio_clips: d.audio_clips.filter((a) => a.id !== id) }));
      setSelection((sel) => (sel?.kind === "audio" && sel.id === id ? null : sel));
    },
    [mutateDoc]
  );

  const handleAddBeatMarker = useCallback(() => {
    const t = Number(playhead.toFixed(3));
    mutateDoc((d) => {
      const existing = d.beat_markers ?? [];
      if (existing.some((m) => Math.abs(m - t) < 0.08)) return d;
      return { ...d, beat_markers: [...existing, t].sort((a, b) => a - b) };
    });
  }, [playhead, mutateDoc]);

  const handleRemoveBeatMarker = useCallback(
    (idx: number) => {
      mutateDoc((d) => ({
        ...d,
        beat_markers: (d.beat_markers ?? []).filter((_, i) => i !== idx),
      }));
    },
    [mutateDoc]
  );

  const handleAddKeyframeAtPlayhead = useCallback(
    (clipId: string) => {
      const pl = placed.find((p) => p.clip.id === clipId);
      if (!pl) return;
      const speed = Math.min(4, Math.max(0.25, pl.clip.speed || 1));
      const outElapsed = Math.max(0, Math.min(pl.duration, playhead - pl.start));
      const srcTime = Number(
        Math.min(pl.clip.trim_end, pl.clip.trim_start + outElapsed * speed).toFixed(3)
      );
      const sampled = sampleClipKeyframes(
        pl.clip.keyframes,
        pl.clip.crop_x,
        pl.clip.zoom,
        outElapsed,
        pl.clip.trim_start,
        speed
      );
      mutateDoc((d) => ({
        ...d,
        clips: d.clips.map((c) => {
          if (c.id !== clipId) return c;
          const filtered = c.keyframes.filter((k) => Math.abs(k.time_secs - srcTime) > 0.05);
          return {
            ...c,
            keyframes: [
              ...filtered,
              {
                time_secs: srcTime,
                crop_x: sampled.cropX,
                zoom: sampled.zoom,
                source_time_based: true,
              },
            ].sort((a, b) => a.time_secs - b.time_secs),
          };
        }),
      }));
    },
    [placed, playhead, mutateDoc]
  );

  const handleAddZoomPunch = useCallback(
    (clipId: string) => {
      const pl = placed.find((p) => p.clip.id === clipId);
      if (!pl) return;
      const speed = Math.min(4, Math.max(0.25, pl.clip.speed || 1));
      const outElapsed = Math.max(0, Math.min(pl.duration, playhead - pl.start));
      const centerSrc = Math.min(
        pl.clip.trim_end - 0.15,
        Math.max(pl.clip.trim_start + 0.15, pl.clip.trim_start + outElapsed * speed)
      );
      const t0 = Math.max(pl.clip.trim_start, centerSrc - 0.18 * speed);
      const t1 = Math.min(pl.clip.trim_end, centerSrc + 0.12 * speed);
      const t2 = Math.min(pl.clip.trim_end, centerSrc + 0.7 * speed);
      const cx = pl.clip.crop_x;

      const punch = [
        { time_secs: Number(t0.toFixed(3)), crop_x: cx, zoom: 1.0, source_time_based: true },
        { time_secs: Number(t1.toFixed(3)), crop_x: cx, zoom: 1.32, source_time_based: true },
        { time_secs: Number(t2.toFixed(3)), crop_x: cx, zoom: 1.0, source_time_based: true },
      ];
      mutateDoc((d) => ({
        ...d,
        clips: d.clips.map((c) => {
          if (c.id !== clipId) return c;
          const kept = c.keyframes.filter(
            (k) => k.time_secs < t0 - 0.05 || k.time_secs > t2 + 0.05
          );
          return {
            ...c,
            keyframes: [...kept, ...punch].sort((a, b) => a.time_secs - b.time_secs),
          };
        }),
      }));
      onNotify("Added Zoom Punch animation at playhead");
    },
    [placed, playhead, mutateDoc, onNotify]
  );

  // Local Whisper Auto-Captions for the selected Clippy clip
  const handleGenerateCaptionsForSelected = useCallback(async () => {
    const target = selectedClip ?? doc.clips[0];
    if (!target?.source_clip_id) {
      onNotify("Select a Clippy clip on the timeline to generate captions");
      return;
    }
    setCaptionBusy(true);
    try {
      const status = await api.getWhisperStatus();
      setWhisperStatus(status);
      if (!status.installed) {
        onNotify("Downloading local Whisper caption engine (~75 MB)...");
      }
      // Prefer Mic track stream if available, otherwise Mix (0)
      const micTrack = target.audio_tracks?.find((t) => t.kind === "mic");
      const streamIdx = micTrack ? micTrack.stream_index : 0;
      const words = await api.generateClipSubtitles(
        target.source_clip_id,
        streamIdx,
        "base"
      );
      api.getWhisperStatus().then(setWhisperStatus).catch(() => {});
      if (!words || words.length === 0) {
        onNotify("No speech detected in that clip");
        return;
      }
      const existingStyle =
        doc.clips.find((c) => c.subtitles?.style)?.subtitles?.style ??
        DEFAULT_SUBTITLE_STYLE;
      mutateDoc((d) => ({
        ...d,
        clips: d.clips.map((c) =>
          c.id === target.id
            ? { ...c, subtitles: { words, style: { ...existingStyle, enabled: true } } }
            : c
        ),
      }));
      onNotify(`Generated ${words.length} caption words`);
    } catch (e) {
      onNotify(`Caption generation failed: ${String(e)}`);
    } finally {
      setCaptionBusy(false);
    }
  }, [selectedClip, doc.clips, mutateDoc, onNotify]);

  // Keyboard shortcuts (including Ctrl+S inside inputs!)
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "s") {
        e.preventDefault();
        persistProject(projectRef.current, false);
        return;
      }

      const tag = (e.target as HTMLElement | null)?.tagName;
      if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") return;

      if (e.code === "Space" || e.key.toLowerCase() === "k") {
        e.preventDefault();
        if (placed.length > 0) setPlaying((p) => !p);
      } else if (e.key === "ArrowLeft") {
        e.preventDefault();
        setPlaying(false);
        setPlayhead((t) => Math.max(0, t - 1 / Math.max(1, doc.fps || 60)));
      } else if (e.key === "ArrowRight") {
        e.preventDefault();
        setPlaying(false);
        setPlayhead((t) => Math.min(totalDuration, t + 1 / Math.max(1, doc.fps || 60)));
      } else if (e.key === "Home") {
        e.preventDefault();
        setPlaying(false);
        setPlayhead(0);
      } else if (e.key === "End") {
        e.preventDefault();
        setPlaying(false);
        setPlayhead(totalDuration);
      } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "z") {
        e.preventDefault();
        if (e.shiftKey) handleRedo();
        else handleUndo();
      } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "y") {
        e.preventDefault();
        handleRedo();
      } else if (!e.ctrlKey && !e.metaKey && e.key.toLowerCase() === "s") {
        e.preventDefault();
        handleSplitAtPlayhead();
      } else if (!e.ctrlKey && !e.metaKey && e.key.toLowerCase() === "v") {
        setTool("select");
      } else if (!e.ctrlKey && !e.metaKey && e.key.toLowerCase() === "c") {
        setTool("razor");
      } else if (!e.ctrlKey && !e.metaKey && e.key.toLowerCase() === "m") {
        e.preventDefault();
        handleAddBeatMarker();
      } else if (e.key === "Delete" || e.key === "Backspace") {
        if (!selection) return;
        e.preventDefault();
        if (selection.kind === "clip") handleDeleteClip(selection.id);
        else if (selection.kind === "overlay") handleDeleteOverlay(selection.id);
        else if (selection.kind === "audio") handleDeleteAudio(selection.id);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [
    placed.length,
    totalDuration,
    doc.fps,
    selection,
    handleUndo,
    handleRedo,
    handleSplitAtPlayhead,
    handleAddBeatMarker,
    handleDeleteClip,
    handleDeleteOverlay,
    handleDeleteAudio,
    persistProject,
  ]);

  // Switch or create project (auto-saving current dirty project first so nothing is lost!)
  const handleSelectProject = async (id: string) => {
    const found = projects.find((p) => p.id === id);
    if (!found || found.id === project.id) return;
    if (saveState === "dirty") {
      const ok = await persistProject(projectRef.current, true);
      if (!ok) {
        onNotify("Save failed — stayed on current project so edits aren't lost");
        return;
      }
    }
    setPlaying(false);
    setPlayhead(0);
    setUndoStack([]);
    setRedoStack([]);
    setProject(found);
    setSelection(
      found.document.clips[0] ? { kind: "clip", id: found.document.clips[0].id } : null
    );
    setSaveState("saved");
  };

  const handleCreateNewProject = async () => {
    if (saveState === "dirty") {
      const ok = await persistProject(projectRef.current, true);
      if (!ok) {
        onNotify("Save failed — stayed on current project so edits aren't lost");
        return;
      }
    }
    const fresh = createNewProject(
      `Edit ${projects.length + 1}`,
      [],
      defaultWatermark
    );
    setPlaying(false);
    setPlayhead(0);
    setUndoStack([]);
    setRedoStack([]);
    setSelection(null);
    setProject(fresh);
    setSaveState("dirty");
  };

  const handleDeleteCurrentProject = async () => {
    const idToDelete = project.id;
    try {
      await api.deleteProject(idToDelete);
      const remaining = projects.filter((p) => p.id !== idToDelete);
      setProjects(remaining);
      const next =
        remaining[0] ?? createNewProject("Untitled Edit", [], defaultWatermark);
      setProject(next);
      setSelection(
        next.document.clips[0] ? { kind: "clip", id: next.document.clips[0].id } : null
      );
      setPlayhead(0);
      setPlaying(false);
      setUndoStack([]);
      setRedoStack([]);
      setSaveState("saved");
      onNotify("Project deleted");
    } catch (e) {
      onNotify(`Delete failed: ${String(e)}`);
    }
  };

  // Render MP4 export with accurate 0-100% progress + persistent Export Complete card
  const handleExportProject = async () => {
    if (doc.clips.length === 0) {
      onNotify("Add at least one clip before exporting");
      return;
    }
    let outputPath: string | null = null;
    if (!exportCopy) {
      const safeName = project.name.replace(/[^\w\s-]/g, "").trim() || "clippy_edit";
      outputPath = await api.pickExportPath(`${defaultExportDir}\\${safeName}.mp4`);
      if (!outputPath) return;
    }

    const jobId = makeId("render");
    activeExportJobIdRef.current = jobId;
    setExporting(true);
    setCancellingExport(false);
    setExportPct(2);
    setExportOpen(false);
    setLastExportResult(null);

    let unlisten: (() => void) | undefined;
    try {
      unlisten = await listen<{ job_id: string; percent: number }>(
        "export-progress",
        (ev) => {
          if (ev.payload?.job_id === jobId) {
            setExportPct(Math.min(99, Math.max(2, Math.round(ev.payload.percent))));
          }
        }
      );

      await persistProject(projectRef.current, true);
      const res = await api.renderProject(
        projectRef.current,
        {
          target_size: exportTarget,
          copy_to_clipboard: exportCopy,
          output_path: outputPath,
        },
        jobId
      );
      setExportPct(100);
      setLastExportResult(res);
      onNotify(
        res.copied_to_clipboard
          ? `Exported & copied to clipboard (${formatBytes(res.file_size_bytes)})`
          : `Exported video (${formatBytes(res.file_size_bytes)})`
      );
    } catch (e) {
      const msg = String(e);
      if (msg.toLowerCase().includes("cancelled")) {
        onNotify("Export cancelled");
      } else {
        onNotify(`Export failed: ${msg}`);
      }
    } finally {
      unlisten?.();
      activeExportJobIdRef.current = null;
      setExporting(false);
      setCancellingExport(false);
    }
  };

  const handleCancelExport = async () => {
    const jobId = activeExportJobIdRef.current;
    if (!jobId || cancellingExport) return;
    setCancellingExport(true);
    try {
      const cancelled = await api.cancelExport(jobId);
      if (!cancelled) {
        setCancellingExport(false);
      }
    } catch {
      setCancellingExport(false);
    }
  };

  const handleExportEdl = async () => {
    if (doc.clips.length === 0) {
      onNotify("Add at least one clip first");
      return;
    }
    const safeName = project.name.replace(/[^\w\s-]/g, "").trim() || "clippy_edit";
    const path = await api.pickEdlExportPath(`${defaultExportDir}\\${safeName}.edl`);
    if (!path) return;
    try {
      await api.exportProjectEdl(projectRef.current, path);
      setExportOpen(false);
      onNotify("Exported timeline (.edl) for Premiere / DaVinci Resolve");
    } catch (e) {
      onNotify(`EDL export failed: ${String(e)}`);
    }
  };

  return (
    <div className="h-full w-full flex flex-col bg-[#0e0f13] text-zinc-100 overflow-hidden select-none">
      {/* TOP BAR */}
      <header className="h-12 px-3.5 border-b border-white/[0.06] bg-[#13141a] flex items-center justify-between gap-3 shrink-0">
        <div className="flex items-center gap-2 min-w-0">
          {projects.length > 0 && (
            <div className="w-[156px] shrink-0">
              <Select
                compact
                value={projects.some((p) => p.id === project.id) ? project.id : ""}
                onChange={handleSelectProject}
                options={projects.map((p) => ({ value: p.id, label: p.name }))}
                ariaLabel="Switch saved project"
              />
            </div>
          )}

          <input
            value={project.name}
            onChange={(e) => {
              const name = e.target.value;
              editRevRef.current += 1;
              setProject((p) => ({ ...p, name }));
              setSaveState("dirty");
            }}
            placeholder="Project name..."
            className="h-7 w-[180px] px-2.5 rounded-lg bg-[#0d0e13] border border-white/[0.07] text-xs font-semibold text-zinc-100 focus:outline-none focus:border-accent/60"
          />

          <button
            type="button"
            onClick={handleCreateNewProject}
            title="Start a new project"
            className="h-7 px-2 rounded-lg bg-white/[0.05] hover:bg-white/[0.09] text-zinc-300 text-xs font-medium flex items-center gap-1 transition-colors"
          >
            <Plus className="w-3.5 h-3.5" />
            New
          </button>

          {projects.some((p) => p.id === project.id) && (
            <button
              type="button"
              onClick={() => setConfirmDeleteProject(true)}
              title="Delete this project"
              className="h-7 w-7 rounded-lg text-zinc-500 hover:text-rose-400 hover:bg-rose-500/10 flex items-center justify-center transition-colors"
            >
              <Trash2 className="w-3.5 h-3.5" />
            </button>
          )}
        </div>

        <div className="flex items-center gap-2 shrink-0">
          {/* Autosave status pill */}
          <span className="text-[11px] text-zinc-400 flex items-center gap-1.5 mr-1">
            {saveState === "saving" ? (
              <>
                <Loader2 className="w-3 h-3 animate-spin text-accent" />
                Saving...
              </>
            ) : saveState === "saved" ? (
              <>
                <Check className="w-3 h-3 text-emerald-400" />
                Saved
              </>
            ) : (
              <span className="text-amber-300/90">Unsaved changes</span>
            )}
          </span>

          <button
            type="button"
            onClick={handleUndo}
            disabled={undoStack.length === 0}
            title="Undo (Ctrl+Z)"
            className="h-7 w-7 rounded-lg bg-white/[0.04] hover:bg-white/[0.08] disabled:opacity-30 flex items-center justify-center text-zinc-300"
          >
            <Undo2 className="w-3.5 h-3.5" />
          </button>
          <button
            type="button"
            onClick={handleRedo}
            disabled={redoStack.length === 0}
            title="Redo (Ctrl+Y)"
            className="h-7 w-7 rounded-lg bg-white/[0.04] hover:bg-white/[0.08] disabled:opacity-30 flex items-center justify-center text-zinc-300"
          >
            <Redo2 className="w-3.5 h-3.5" />
          </button>

          <button
            type="button"
            onClick={() => persistProject(projectRef.current, false)}
            title="Save project now (Ctrl+S)"
            className="h-7 px-2.5 rounded-lg bg-white/[0.06] hover:bg-white/[0.11] text-zinc-200 text-xs font-medium flex items-center gap-1.5 transition-colors"
          >
            <Save className="w-3.5 h-3.5" />
            Save
          </button>

          {/* Export Popover */}
          <div className="relative flex items-center gap-1.5" ref={exportPopoverRef}>
            {exporting && (
              <button
                type="button"
                disabled={cancellingExport}
                onClick={handleCancelExport}
                title="Cancel current export"
                className="h-8 px-2.5 rounded-lg bg-rose-500/15 hover:bg-rose-500/25 border border-rose-500/35 disabled:opacity-50 text-rose-300 text-xs font-semibold flex items-center gap-1 transition-colors"
              >
                <X className="w-3.5 h-3.5" />
                {cancellingExport ? "Stopping..." : "Cancel"}
              </button>
            )}
            <button
              type="button"
              disabled={exporting || doc.clips.length === 0}
              onClick={() => setExportOpen((v) => !v)}
              className="h-8 px-3.5 rounded-lg bg-accent hover:bg-accent-hover disabled:opacity-45 text-white text-xs font-semibold flex items-center gap-1.5 transition-colors"
            >
              {exporting ? (
                <>
                  <Loader2 className="w-3.5 h-3.5 animate-spin" />
                  Exporting {exportPct}%
                </>
              ) : (
                <>
                  <Download className="w-3.5 h-3.5" />
                  Export Video
                  <ChevronDown className="w-3 h-3 opacity-80" />
                </>
              )}
            </button>

            {exportOpen && (
              <div className="absolute right-0 top-10 z-50 w-[290px] rounded-xl bg-[#161720] border border-white/[0.1] shadow-2xl p-3.5 space-y-3">
                <div className="space-y-1.5">
                  <span className="text-[10px] font-semibold uppercase tracking-wider text-zinc-400">
                    Quality &amp; Size Limit
                  </span>
                  <div className="space-y-1">
                    {(
                      [
                        { id: "original", label: "Full Quality", sub: "Best clarity · Nitro 1 GB / YouTube" },
                        { id: "discord20_mb", label: "Discord Free (< 20 MB)", sub: "Fits free Discord uploads" },
                        { id: "discord50_mb", label: "Discord Nitro Basic (< 50 MB)", sub: "Higher bitrate under 50 MB" },
                        { id: "discord100_mb", label: "High Quality (< 100 MB)", sub: "Nitro / Level 3 servers" },
                      ] as { id: ExportTargetSize; label: string; sub: string }[]
                    ).map((opt) => (
                      <button
                        key={opt.id}
                        type="button"
                        onClick={() => setExportTarget(opt.id)}
                        className={`w-full px-2.5 py-2 rounded-lg border text-left transition-colors ${
                          exportTarget === opt.id
                            ? "bg-accent/15 border-accent text-white"
                            : "bg-[#111218] border-white/[0.06] text-zinc-300 hover:border-white/20"
                        }`}
                      >
                        <div className="text-xs font-semibold">{opt.label}</div>
                        <div className="text-[10px] text-zinc-400">{opt.sub}</div>
                      </button>
                    ))}
                  </div>
                </div>

                <div className="flex items-center justify-between gap-2 text-xs text-zinc-300">
                  <span>Copy video to clipboard (skip Save dialog)</span>
                  <ToggleSwitch
                    checked={exportCopy}
                    onChange={setExportCopy}
                    ariaLabel="Copy video to clipboard"
                  />
                </div>

                <button
                  type="button"
                  onClick={handleExportProject}
                  className="w-full h-9 rounded-lg bg-accent hover:bg-accent-hover text-white text-xs font-semibold flex items-center justify-center gap-1.5 transition-colors"
                >
                  <Download className="w-3.5 h-3.5" />
                  {exportCopy ? "Render & Copy Video" : "Render & Save MP4"}
                </button>

                {/* Folded Advanced (EDL) */}
                <div className="pt-2 border-t border-white/[0.06]">
                  <button
                    type="button"
                    onClick={() => setAdvancedExportOpen((v) => !v)}
                    className="w-full flex items-center justify-between text-[11px] text-zinc-400 hover:text-zinc-200"
                  >
                    <span>Advanced Export</span>
                    <ChevronDown
                      className={`w-3.5 h-3.5 transition-transform ${
                        advancedExportOpen ? "rotate-180" : ""
                      }`}
                    />
                  </button>
                  {advancedExportOpen && (
                    <button
                      type="button"
                      onClick={handleExportEdl}
                      className="mt-2 w-full py-1.5 px-2.5 rounded-lg bg-white/[0.05] hover:bg-white/[0.09] text-[11px] text-zinc-200 flex items-center justify-center gap-1.5"
                    >
                      <FileCode2 className="w-3.5 h-3.5 text-zinc-400" />
                      Export Timeline (.EDL) for Premiere / Resolve
                    </button>
                  )}
                </div>
              </div>
            )}
          </div>
        </div>
      </header>

      {/* EXPORT PROGRESS / PERSISTENT COMPLETE BANNER */}
      {exporting && (
        <div className="h-1.5 w-full bg-[#15161d] shrink-0 overflow-hidden">
          <div
            className="h-full bg-accent transition-all duration-200"
            style={{ width: `${exportPct}%` }}
          />
        </div>
      )}

      {lastExportResult && !exporting && (
        <div className="px-4 py-2 bg-emerald-500/12 border-b border-emerald-500/25 flex items-center justify-between gap-3 shrink-0">
          <div className="flex items-center gap-2 text-xs text-emerald-200 min-w-0">
            <Check className="w-4 h-4 text-emerald-400 shrink-0" />
            <span className="font-semibold">Export complete</span>
            <span className="text-emerald-300/80 font-mono text-[11px]">
              ({formatBytes(lastExportResult.file_size_bytes)})
            </span>
          </div>
          <div className="flex items-center gap-1.5 shrink-0">
            <button
              type="button"
              onClick={() => api.revealInExplorer(lastExportResult.output_path)}
              className="h-7 px-2.5 rounded-md bg-white/[0.08] hover:bg-white/[0.14] text-xs text-zinc-100 flex items-center gap-1.5"
            >
              <FolderOpen className="w-3.5 h-3.5" />
              Open Folder
            </button>
            <button
              type="button"
              onClick={async () => {
                await api.copyClipToClipboard(lastExportResult.output_path);
                onNotify("Copied exported video to clipboard");
              }}
              className="h-7 px-2.5 rounded-md bg-white/[0.08] hover:bg-white/[0.14] text-xs text-zinc-100 flex items-center gap-1.5"
            >
              <Copy className="w-3.5 h-3.5" />
              Copy File
            </button>
            <button
              type="button"
              onClick={() => setLastExportResult(null)}
              className="p-1 text-zinc-400 hover:text-white"
              title="Dismiss"
            >
              <X className="w-3.5 h-3.5" />
            </button>
          </div>
        </div>
      )}

      {/* MAIN UPPER WORKSPACE: MediaBin | PreviewMonitor | ClipInspector */}
      <div className="flex-1 min-h-0 flex overflow-hidden">
        <MediaBin
          clips={clips}
          gameIcons={gameIcons}
          importedAssets={importedAssets}
          timelineClips={doc.clips}
          selectedClipId={selection?.kind === "clip" ? selection.id : null}
          aspect={doc.aspect}
          fps={doc.fps}
          safeZone={safeZone}
          whisperStatus={whisperStatus}
          captionBusy={captionBusy}
          onAddClip={handleAddClip}
          onAddClipsBulk={handleAddClipsBulk}
          onImportAssets={handleImportAssets}
          onAddImportedAsset={handleAddImportedAsset}
          onApplyTransition={(targetClipId, kind: TransitionKind) =>
            mutateDoc((d) => ({
              ...d,
              clips: d.clips.map((c) =>
                c.id === targetClipId ? { ...c, transition_in: kind } : c
              ),
            }))
          }
          onAddTextPreset={handleAddTextPreset}
          onChangeAspect={(aspect: ProjectAspect) =>
            mutateDoc((d) => ({ ...d, aspect }))
          }
          onChangeFps={(fps: number) => mutateDoc((d) => ({ ...d, fps }))}
          onChangeSafeZone={(zone: SafeZonePlatform) =>
            mutateDoc((d) => ({ ...d, safe_zone: zone }), false)
          }
          onGenerateCaptionsForSelected={handleGenerateCaptionsForSelected}
          onUpdateProjectSubtitleStyle={(patch: Partial<SubtitleStyle>) =>
            mutateDoc((d) => ({
              ...d,
              clips: d.clips.map((c) =>
                c.subtitles
                  ? {
                      ...c,
                      subtitles: {
                        ...c.subtitles,
                        style: { ...c.subtitles.style, ...patch },
                      },
                    }
                  : c
              ),
            }))
          }
          onClearSelectedCaptions={() => {
            const target = selectedClip ?? doc.clips[0];
            if (!target) return;
            mutateDoc((d) => ({
              ...d,
              clips: d.clips.map((c) =>
                c.id === target.id ? { ...c, subtitles: null } : c
              ),
            }));
          }}
        />

        <PreviewMonitor
          placed={placed}
          totalDuration={totalDuration}
          overlays={doc.overlays}
          audioClips={doc.audio_clips}
          subtitles={remappedSubtitles}
          aspect={doc.aspect}
          fps={doc.fps}
          safeZone={safeZone}
          autoDuckDb={doc.mastering.auto_duck_db}
          playhead={playhead}
          playing={playing}
          selectedOverlayId={selection?.kind === "overlay" ? selection.id : null}
          onPlayheadChange={setPlayhead}
          onPlayingChange={setPlaying}
          onSelectOverlay={(id) => setSelection({ kind: "overlay", id })}
          onBeginUndoTransaction={beginUndoTransaction}
          onUpdateOverlayDirect={(id, patch) =>
            mutateDoc(
              (d) => ({
                ...d,
                overlays: d.overlays.map((o) => (o.id === id ? { ...o, ...patch } : o)),
              }),
              false
            )
          }
          onAddBeatMarker={handleAddBeatMarker}
        />

        <ClipInspector
          selectedClip={selectedClip}
          selectedClipPlaced={selectedClipPlaced}
          selectedOverlay={selectedOverlay}
          selectedAudio={selectedAudio}
          aspect={doc.aspect}
          playhead={playhead}
          totalDuration={totalDuration}
          clipCount={doc.clips.length}
          beatMarkerCount={beatMarkers.length}
          mastering={doc.mastering}
          watermark={doc.watermark}
          onBeginUndoTransaction={beginUndoTransaction}
          onUpdateClip={(id, patch, undoable = true) =>
            mutateDoc(
              (d) => ({
                ...d,
                clips: d.clips.map((c) => (c.id === id ? { ...c, ...patch } : c)),
              }),
              undoable
            )
          }
          onUpdateClipTrack={(clipId, trackId, patch, undoable = true) =>
            mutateDoc(
              (d) => ({
                ...d,
                clips: d.clips.map((c) =>
                  c.id === clipId
                    ? {
                        ...c,
                        audio_tracks: (c.audio_tracks ?? []).map((t) =>
                          t.track_id === trackId ? { ...t, ...patch } : t
                        ),
                      }
                    : c
                ),
              }),
              undoable
            )
          }
          onAddKeyframeAtPlayhead={handleAddKeyframeAtPlayhead}
          onAddZoomPunch={handleAddZoomPunch}
          onRemoveKeyframe={(clipId, kfIdx) =>
            mutateDoc((d) => ({
              ...d,
              clips: d.clips.map((c) =>
                c.id === clipId
                  ? { ...c, keyframes: c.keyframes.filter((_, i) => i !== kfIdx) }
                  : c
              ),
            }))
          }
          onJumpToTime={(t) => {
            setPlaying(false);
            setPlayhead(Math.max(0, Math.min(totalDuration, t)));
          }}
          onSplitClip={(clipId) => handleSplitAtPlayhead(clipId)}
          onDeleteClip={handleDeleteClip}
          onUpdateOverlay={(id, patch, undoable = true) =>
            mutateDoc(
              (d) => ({
                ...d,
                overlays: d.overlays.map((o) => (o.id === id ? { ...o, ...patch } : o)),
              }),
              undoable
            )
          }
          onDeleteOverlay={handleDeleteOverlay}
          onUpdateAudio={(id, patch, undoable = true) =>
            mutateDoc(
              (d) => ({
                ...d,
                audio_clips: d.audio_clips.map((a) =>
                  a.id === id ? { ...a, ...patch } : a
                ),
              }),
              undoable
            )
          }
          onDeleteAudio={handleDeleteAudio}
          onUpdateMastering={(patch: Partial<AudioMasteringSettings>) =>
            mutateDoc((d) => ({ ...d, mastering: { ...d.mastering, ...patch } }))
          }
          onToggleWatermark={(watermark) => mutateDoc((d) => ({ ...d, watermark }))}
        />
      </div>

      {/* RESIZABLE MULTI-TRACK TIMELINE */}
      <EditorTimeline
        placed={placed}
        totalDuration={totalDuration}
        overlays={doc.overlays}
        audioClips={doc.audio_clips}
        beatMarkers={beatMarkers}
        playhead={playhead}
        selection={selection}
        tool={tool}
        snapEnabled={snapEnabled}
        onToolChange={setTool}
        onSnapChange={setSnapEnabled}
        onPlayheadChange={setPlayhead}
        onPlayingChange={setPlaying}
        onSelect={setSelection}
        onBeginUndoTransaction={beginUndoTransaction}
        onTrimClip={(id, trimStart, trimEnd) =>
          mutateDoc(
            (d) => ({
              ...d,
              clips: d.clips.map((c) =>
                c.id === id ? { ...c, trim_start: trimStart, trim_end: trimEnd } : c
              ),
            }),
            false
          )
        }
        onReorderClip={handleReorderClip}
        onSplitAtPlayhead={handleSplitAtPlayhead}
        onDuplicateClip={handleDuplicateClip}
        onDeleteClip={handleDeleteClip}
        onToggleClipMute={(id) =>
          mutateDoc((d) => ({
            ...d,
            clips: d.clips.map((c) => (c.id === id ? { ...c, muted: !c.muted } : c)),
          }))
        }
        onToggleClipTrackMute={(clipId, trackId) =>
          mutateDoc((d) => ({
            ...d,
            clips: d.clips.map((c) =>
              c.id === clipId
                ? {
                    ...c,
                    audio_tracks: (c.audio_tracks ?? []).map((t) =>
                      t.track_id === trackId ? { ...t, muted: !t.muted } : t
                    ),
                  }
                : c
            ),
          }))
        }
        onRemoveKeyframe={(clipId, kfIdx) =>
          mutateDoc((d) => ({
            ...d,
            clips: d.clips.map((c) =>
              c.id === clipId
                ? { ...c, keyframes: c.keyframes.filter((_, i) => i !== kfIdx) }
                : c
            ),
          }))
        }
        onMoveResizeOverlay={(id, start, duration, lane) =>
          mutateDoc(
            (d) => ({
              ...d,
              overlays: d.overlays.map((o) =>
                o.id === id
                  ? {
                      ...o,
                      start_secs: start,
                      duration_secs: duration,
                      ...(lane !== undefined ? { lane } : {}),
                    }
                  : o
              ),
            }),
            false
          )
        }
        onDuplicateOverlay={handleDuplicateOverlay}
        onDeleteOverlay={handleDeleteOverlay}
        onMoveResizeAudio={(id, start, trimStart, duration, lane) =>
          mutateDoc(
            (d) => ({
              ...d,
              audio_clips: d.audio_clips.map((a) =>
                a.id === id
                  ? {
                      ...a,
                      start_secs: start,
                      trim_start: trimStart,
                      duration_secs: duration,
                      ...(lane !== undefined ? { lane } : {}),
                    }
                  : a
              ),
            }),
            false
          )
        }
        onToggleAudioMute={(id) =>
          mutateDoc((d) => ({
            ...d,
            audio_clips: d.audio_clips.map((a) =>
              a.id === id ? { ...a, muted: !a.muted } : a
            ),
          }))
        }
        onDeleteAudio={handleDeleteAudio}
        onAddText={() => handleAddTextPreset()}
        onImportAssets={handleImportAssets}
        onAddBeatMarker={handleAddBeatMarker}
        onRemoveBeatMarker={handleRemoveBeatMarker}
      />

      <ConfirmModal
        open={confirmDeleteProject}
        title="Delete this project?"
        description={`"${project.name || "Untitled Edit"}" will be removed from Video Editor. Your original clips will not be deleted.`}
        confirmLabel="Delete Project"
        onCancel={() => setConfirmDeleteProject(false)}
        onConfirm={() => {
          setConfirmDeleteProject(false);
          handleDeleteCurrentProject();
        }}
      />
    </div>
  );
}
