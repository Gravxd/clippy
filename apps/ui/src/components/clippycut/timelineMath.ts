import type {
  ClipRecord,
  ClipTrackMix,
  CropKeyframe,
  ProjectAspect,
  ProjectDocument,
  ProjectRecord,
  SubtitleExportPayload,
  SubtitleStyle,
  SubtitleWord,
  TimelineAudioClip,
  TimelineClip,
  TimelineOverlay,
  TransitionKind,
} from "../../types";

export interface PlacedClip {
  clip: TimelineClip;
  index: number;
  start: number;
  end: number;
  duration: number;
  overlapIn: number;
}

export interface TransitionOverlap {
  outgoing: PlacedClip;
  incoming: PlacedClip;
  kind: TransitionKind;
  progress: number; // 0..1
  outgoingSourceTime: number;
  incomingSourceTime: number;
}

export const TRANSITION_OPTIONS: {
  id: TransitionKind;
  label: string;
  group: "Basic" | "Motion" | "Stylized";
}[] = [
  { id: "none", label: "Cut", group: "Basic" },
  { id: "fade", label: "Cross Dissolve", group: "Basic" },
  { id: "fade_black", label: "Dip to Black", group: "Basic" },
  { id: "fade_white", label: "Flash White", group: "Basic" },
  { id: "zoom_in", label: "Zoom Punch", group: "Motion" },
  { id: "smooth_left", label: "Whip Left", group: "Motion" },
  { id: "smooth_right", label: "Whip Right", group: "Motion" },
  { id: "slide_left", label: "Slide Left", group: "Motion" },
  { id: "slide_right", label: "Slide Right", group: "Motion" },
  { id: "slide_up", label: "Slide Up", group: "Motion" },
  { id: "slide_down", label: "Slide Down", group: "Motion" },
  { id: "wipe_left", label: "Wipe Left", group: "Motion" },
  { id: "wipe_right", label: "Wipe Right", group: "Motion" },
  { id: "wipe_up", label: "Wipe Up", group: "Motion" },
  { id: "wipe_down", label: "Wipe Down", group: "Motion" },
  { id: "circle_open", label: "Iris Open", group: "Stylized" },
  { id: "circle_close", label: "Iris Close", group: "Stylized" },
  { id: "radial", label: "Radial Spin", group: "Stylized" },
  { id: "pixelize", label: "Pixel Dissolve", group: "Stylized" },
  { id: "diag_tl", label: "Diagonal Slash", group: "Stylized" },
];

export const ASPECT_PRESETS: {
  id: ProjectAspect;
  label: string;
  desc: string;
  dims: string;
  outW: number;
  outH: number;
  cssRatio: string;
}[] = [
  {
    id: "landscape16x9",
    label: "16:9",
    desc: "YouTube / Discord",
    dims: "1920x1080",
    outW: 1920,
    outH: 1080,
    cssRatio: "16 / 9",
  },
  {
    id: "vertical9x16",
    label: "9:16",
    desc: "TikTok / Shorts",
    dims: "1080x1920",
    outW: 1080,
    outH: 1920,
    cssRatio: "9 / 16",
  },
  {
    id: "portrait4x5",
    label: "4:5",
    desc: "Instagram Feed",
    dims: "1080x1350",
    outW: 1080,
    outH: 1350,
    cssRatio: "4 / 5",
  },
  {
    id: "square1x1",
    label: "1:1",
    desc: "Square",
    dims: "1080x1080",
    outW: 1080,
    outH: 1080,
    cssRatio: "1 / 1",
  },
];

export function aspectDimensions(aspect: ProjectAspect): { w: number; h: number } {
  const found = ASPECT_PRESETS.find((a) => a.id === aspect);
  return found ? { w: found.outW, h: found.outH } : { w: 1920, h: 1080 };
}

export function clipEffectiveDuration(clip: TimelineClip): number {
  const speed = Math.min(4, Math.max(0.25, clip.speed || 1));
  const raw = Math.max(0.1, (clip.trim_end ?? clip.source_duration) - (clip.trim_start ?? 0));
  return Math.max(0.1, raw / speed);
}

export function computeTimelineLayout(clips: TimelineClip[]): {
  placed: PlacedClip[];
  totalDuration: number;
} {
  const placed: PlacedClip[] = [];
  let cursor = 0;

  for (let i = 0; i < clips.length; i++) {
    const clip = clips[i];
    const duration = clipEffectiveDuration(clip);
    let overlapIn = 0;
    if (i > 0 && clip.transition_in !== "none") {
      const prevDur = placed[i - 1].duration;
      const maxOv = Math.max(0.1, Math.min(duration * 0.45, prevDur * 0.45));
      overlapIn = Math.min(maxOv, Math.max(0.1, clip.transition_duration || 0.35));
    }
    const start = Math.max(0, cursor - overlapIn);
    const end = start + duration;
    placed.push({ clip, index: i, start, end, duration, overlapIn });
    cursor = end;
  }

  return { placed, totalDuration: cursor };
}

function keyframeOutputTime(kf: CropKeyframe, trimStart: number, speed: number): number {
  const safeSpeed = Math.min(4, Math.max(0.25, speed || 1));
  if (kf.source_time_based) {
    return (kf.time_secs - trimStart) / safeSpeed;
  }
  return kf.time_secs / safeSpeed;
}

/**
 * Samples pan/zoom keyframes with smoothstep easing (`u*u*(3-2*u)`), matching
 * the Rust FFmpeg `build_smoothstep_expr` filter 1:1.
 */
export function sampleClipKeyframes(
  keyframes: CropKeyframe[],
  fallbackCropX: number,
  fallbackZoom: number,
  outputElapsed: number,
  trimStart = 0,
  speed = 1
): { cropX: number; zoom: number } {
  if (!keyframes || keyframes.length === 0) {
    return { cropX: fallbackCropX, zoom: fallbackZoom };
  }
  const pts = keyframes
    .map((k) => ({
      t: keyframeOutputTime(k, trimStart, speed),
      cropX: k.crop_x,
      zoom: k.zoom,
    }))
    .sort((a, b) => a.t - b.t);

  if (outputElapsed <= pts[0].t) {
    return { cropX: pts[0].cropX, zoom: pts[0].zoom };
  }
  const last = pts[pts.length - 1];
  if (outputElapsed >= last.t) {
    return { cropX: last.cropX, zoom: last.zoom };
  }
  for (let i = 0; i < pts.length - 1; i++) {
    const a = pts[i];
    const b = pts[i + 1];
    if (outputElapsed >= a.t && outputElapsed <= b.t) {
      const span = Math.max(0.001, b.t - a.t);
      const u = Math.min(1, Math.max(0, (outputElapsed - a.t) / span));
      const smooth = u * u * (3 - 2 * u);
      return {
        cropX: a.cropX + (b.cropX - a.cropX) * smooth,
        zoom: a.zoom + (b.zoom - a.zoom) * smooth,
      };
    }
  }
  return { cropX: fallbackCropX, zoom: fallbackZoom };
}

export function findActiveClipAtTime(
  placed: PlacedClip[],
  timelineTime: number
): {
  item: PlacedClip;
  sourceTime: number;
  outputElapsed: number;
  localTimeBeforeSpeed: number;
  cropX: number;
  zoom: number;
} | null {
  if (placed.length === 0) return null;
  for (let i = placed.length - 1; i >= 0; i--) {
    const item = placed[i];
    if (timelineTime >= item.start - 0.001 && timelineTime <= item.end + 0.001) {
      const outputElapsed = Math.max(0, Math.min(item.duration, timelineTime - item.start));
      const speed = Math.min(4, Math.max(0.25, item.clip.speed || 1));
      const localTimeBeforeSpeed = outputElapsed * speed;
      const sourceTime = Math.min(
        item.clip.trim_end,
        item.clip.trim_start + localTimeBeforeSpeed
      );
      const { cropX, zoom } = sampleClipKeyframes(
        item.clip.keyframes,
        item.clip.crop_x,
        item.clip.zoom,
        outputElapsed,
        item.clip.trim_start,
        speed
      );
      return { item, sourceTime, outputElapsed, localTimeBeforeSpeed, cropX, zoom };
    }
  }
  const first = placed[0];
  return {
    item: first,
    sourceTime: first.clip.trim_start,
    outputElapsed: 0,
    localTimeBeforeSpeed: 0,
    cropX: first.clip.crop_x,
    zoom: first.clip.zoom,
  };
}

export function findTransitionOverlapAtTime(
  placed: PlacedClip[],
  timelineTime: number
): TransitionOverlap | null {
  for (let i = 1; i < placed.length; i++) {
    const incoming = placed[i];
    if (incoming.overlapIn <= 0.005 || incoming.clip.transition_in === "none") continue;
    const outgoing = placed[i - 1];
    const start = incoming.start;
    const end = incoming.start + incoming.overlapIn;
    if (timelineTime >= start && timelineTime <= end) {
      const progress = Math.min(1, Math.max(0, (timelineTime - start) / Math.max(0.001, incoming.overlapIn)));
      const outSpeed = Math.min(4, Math.max(0.25, outgoing.clip.speed || 1));
      const inSpeed = Math.min(4, Math.max(0.25, incoming.clip.speed || 1));
      const outgoingSourceTime = Math.min(
        outgoing.clip.trim_end,
        outgoing.clip.trim_start + Math.max(0, timelineTime - outgoing.start) * outSpeed
      );
      const incomingSourceTime = Math.min(
        incoming.clip.trim_end,
        incoming.clip.trim_start + Math.max(0, timelineTime - incoming.start) * inSpeed
      );
      return {
        outgoing,
        incoming,
        kind: incoming.clip.transition_in,
        progress,
        outgoingSourceTime,
        incomingSourceTime,
      };
    }
  }
  return null;
}

/**
 * Remaps enabled Whisper captions from all timeline clips onto unified project time,
 * matching Rust `collect_project_subtitles` 1:1.
 */
export function collectRemappedProjectSubtitles(
  placed: PlacedClip[]
): SubtitleExportPayload | null {
  let style: SubtitleStyle | null = null;
  const words: SubtitleWord[] = [];

  for (const pl of placed) {
    const sub = pl.clip.subtitles;
    if (!sub || !sub.style?.enabled || !sub.words?.length) continue;
    if (!style) style = sub.style;
    const speed = Math.min(4, Math.max(0.25, pl.clip.speed || 1));
    const tIn = Math.max(0, pl.clip.trim_start);
    const tOut = Math.max(tIn + 0.1, pl.clip.trim_end);

    for (const w of sub.words) {
      if (w.end_secs <= tIn || w.start_secs >= tOut) continue;
      const clampedS = Math.max(w.start_secs, tIn) - tIn;
      const clampedE = Math.min(w.end_secs, tOut) - tIn;
      const outS = pl.start + clampedS / speed;
      const outE = pl.start + clampedE / speed;
      if (outE - outS >= 0.03) {
        words.push({
          text: w.text,
          start_secs: outS,
          end_secs: outE,
        });
      }
    }
  }

  if (!style || words.length === 0) return null;
  words.sort((a, b) => a.start_secs - b.start_secs);
  return { words, style };
}

/** Plain-English time format matching Quick Edit (`M:SS.s`). */
export function fmtPreciseTime(secs: number): string {
  const safe = Math.max(0, Number.isFinite(secs) ? secs : 0);
  const mins = Math.floor(safe / 60);
  const rem = safe - mins * 60;
  const whole = Math.floor(rem);
  const tenths = Math.floor((rem - whole) * 10);
  return `${mins}:${whole.toString().padStart(2, "0")}.${tenths}`;
}

export function fmtRulerTime(secs: number): string {
  const safe = Math.max(0, Number.isFinite(secs) ? secs : 0);
  const mins = Math.floor(safe / 60);
  const rem = safe - mins * 60;
  if (Math.abs(rem - Math.round(rem)) < 0.05) {
    return `${mins}:${Math.round(rem).toString().padStart(2, "0")}`;
  }
  return `${mins}:${rem.toFixed(1).padStart(4, "0")}`;
}

export function makeId(prefix: string): string {
  return `${prefix}-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 7)}`;
}

export function buildClipTrackMixes(clip: ClipRecord): ClipTrackMix[] {
  const isolated = (clip.tracks ?? []).filter((t) => t.kind !== "mix");

  if (isolated.length === 0) return [];
  const vols = clip.edits?.track_volumes ?? {};
  const mutes = clip.edits?.track_mutes ?? {};
  return isolated.map((track) => ({
    track_id: track.id,
    stream_index: track.stream_index,
    kind: track.kind,
    label: track.label || track.kind,
    volume: typeof vols[track.id] === "number" ? vols[track.id] : 1,
    muted: Boolean(mutes[track.id]),
  }));
}

/**
 * Converts a library ClipRecord into one or more TimelineClips.
 * Preserves Quick Edit trims, cut_ranges (split into segments), speed, fades,
 * isolated audio track mixes, aspect framing, and Whisper subtitles.
 */
export function clipRecordToTimelineClips(clip: ClipRecord): TimelineClip[] {
  const total = Math.max(0.2, clip.duration_secs || 10);
  const trimStart = Math.max(0, Math.min(total - 0.1, clip.edits?.trim_start ?? 0));
  const trimEnd = Math.max(
    trimStart + 0.2,
    Math.min(total, clip.edits?.trim_end ?? total)
  );

  // Split around Quick Edit cut_ranges so deleted middle sections stay deleted
  const cuts = (clip.edits?.cut_ranges ?? [])
    .filter((r) => r.end > trimStart + 0.05 && r.start < trimEnd - 0.05)
    .sort((a, b) => a.start - b.start);

  const segments: { start: number; end: number }[] = [];
  let cursor = trimStart;
  for (const cut of cuts) {
    const s = Math.max(cursor, cut.start);
    const e = Math.min(trimEnd, cut.end);
    if (s - cursor >= 0.15) {
      segments.push({ start: cursor, end: s });
    }
    cursor = Math.max(cursor, e);
  }
  if (trimEnd - cursor >= 0.15 || segments.length === 0) {
    segments.push({ start: cursor, end: Math.max(cursor + 0.2, trimEnd) });
  }

  const audioTracks = buildClipTrackMixes(clip);
  const frameMode =
    clip.edits?.aspect_ratio === "vertical9x16_blur"
      ? "blur_fit"
      : clip.edits?.aspect_ratio === "vertical9x16_split"
      ? "split_cam"
      : "crop";

  return segments.map((seg, idx) => ({
    id: makeId("vc"),
    source_clip_id: clip.id,
    file_path: clip.file_path,
    label:
      segments.length > 1
        ? `${clip.title || clip.game_name || "Clip"} (${idx + 1})`
        : clip.title || clip.game_name || "Clip",
    source_duration: total,
    trim_start: seg.start,
    trim_end: seg.end,
    speed: clip.edits?.speed ?? 1,
    volume: 1,
    muted: false,
    audio_fade_in: idx === 0 ? clip.edits?.fade_in_secs ?? 0 : 0,
    audio_fade_out: idx === segments.length - 1 ? clip.edits?.fade_out_secs ?? 0 : 0,
    audio_tracks: audioTracks.map((t) => ({ ...t })),
    subtitles: clip.edits?.subtitles ? structuredClone(clip.edits.subtitles) : null,
    frame_mode: frameMode,
    crop_x: clip.edits?.crop_x ?? 0.5,
    zoom: 1,
    split_cam_x: clip.edits?.split_cam_x ?? 0.85,
    split_cam_y: clip.edits?.split_cam_y ?? 0.82,
    keyframes: [],
    transition_in: "none",
    transition_duration: 0.35,
    has_audio: clip.tracks.length > 0 ? true : null,
  }));
}

export function clipRecordToTimelineClip(clip: ClipRecord): TimelineClip {
  return clipRecordToTimelineClips(clip)[0];
}

export function nextFreeOverlayLane(
  overlays: TimelineOverlay[],
  start: number,
  duration: number
): number {
  const end = start + duration;
  for (let lane = 0; lane < 8; lane++) {
    const collides = overlays.some((ov) => {
      if ((ov.lane ?? 0) !== lane) return false;
      const ovEnd = ov.start_secs + ov.duration_secs;
      return start < ovEnd - 0.05 && end > ov.start_secs + 0.05;
    });
    if (!collides) return lane;
  }
  return 0;
}

export function nextFreeAudioLane(
  audioClips: TimelineAudioClip[],
  start: number,
  duration: number
): number {
  const end = start + duration;
  for (let lane = 0; lane < 8; lane++) {
    const collides = audioClips.some((ac) => {
      if ((ac.lane ?? 0) !== lane) return false;
      const acEnd = ac.start_secs + ac.duration_secs;
      return start < acEnd - 0.05 && end > ac.start_secs + 0.05;
    });
    if (!collides) return lane;
  }
  return 0;
}

export function createNewProject(
  name = "Untitled Montage",
  initialClips: ClipRecord[] = [],
  watermark = true
): ProjectRecord {
  const now = new Date().toISOString();
  const timelineClips = initialClips.flatMap((c) => clipRecordToTimelineClips(c));
  const initialAspect: ProjectAspect = (() => {
    const firstAr = initialClips[0]?.edits?.aspect_ratio;
    if (
      firstAr === "vertical9x16" ||
      firstAr === "vertical9x16_blur" ||
      firstAr === "vertical9x16_split"
    ) {
      return "vertical9x16";
    }
    if (firstAr === "portrait4x5") return "portrait4x5";
    if (firstAr === "square1x1") return "square1x1";
    return "landscape16x9";
  })();

  const doc: ProjectDocument = {
    version: 1,
    aspect: initialAspect,
    fps: 60,
    clips: timelineClips,
    overlays: [],
    audio_clips: [],
    beat_markers: [],
    safe_zone: "none",
    mastering: {
      normalize_loudness: true,
      target_lufs: -14,
      voice_cleanup: false,
      auto_duck_db: -10,
    },
    watermark,
  };
  return {
    id: makeId("proj"),
    name,
    created_at: now,
    updated_at: now,
    document: doc,
  };
}
