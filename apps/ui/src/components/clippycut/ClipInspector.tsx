import { memo } from "react";
import {
  AudioLines,
  Bookmark,
  Diamond,
  Film,
  Music,
  Scissors,
  Sliders,
  Sparkles,
  Trash2,
  Type,
  Volume2,
  VolumeX,
  Wand2,
  Zap,
} from "lucide-react";
import type {
  AudioMasteringSettings,
  ClipFrameMode,
  ProjectAspect,
  TimelineAudioClip,
  TimelineClip,
  TimelineOverlay,
  TransitionKind,
} from "../../types";
import { Select } from "../Select";
import { ToggleSwitch } from "../ToggleSwitch";
import {
  fmtPreciseTime,
  sampleClipKeyframes,
  TRANSITION_OPTIONS,
  type PlacedClip,
} from "./timelineMath";

const TEXT_SWATCHES = [
  "#FFFFFF",
  "#FACC15",
  "#A78BFA",
  "#38BDF8",
  "#34D399",
  "#FB7185",
  "#F97316",
];

interface ClipInspectorProps {
  selectedClip: TimelineClip | null;
  selectedClipPlaced: PlacedClip | null;
  selectedOverlay: TimelineOverlay | null;
  selectedAudio: TimelineAudioClip | null;
  aspect: ProjectAspect;
  playhead: number;
  totalDuration: number;
  clipCount: number;
  beatMarkerCount: number;
  mastering: AudioMasteringSettings;
  watermark: boolean;
  onBeginUndoTransaction: () => void;
  onUpdateClip: (id: string, patch: Partial<TimelineClip>, undoable?: boolean) => void;
  onUpdateClipTrack: (
    clipId: string,
    trackId: string,
    patch: { volume?: number; muted?: boolean },
    undoable?: boolean
  ) => void;
  onAddKeyframeAtPlayhead: (clipId: string) => void;
  onAddZoomPunch: (clipId: string) => void;
  onRemoveKeyframe: (clipId: string, kfIndex: number) => void;
  onJumpToTime: (t: number) => void;
  onSplitClip: (clipId: string) => void;
  onDeleteClip: (clipId: string) => void;
  onUpdateOverlay: (id: string, patch: Partial<TimelineOverlay>, undoable?: boolean) => void;
  onDeleteOverlay: (id: string) => void;
  onUpdateAudio: (id: string, patch: Partial<TimelineAudioClip>, undoable?: boolean) => void;
  onDeleteAudio: (id: string) => void;
  onUpdateMastering: (patch: Partial<AudioMasteringSettings>) => void;
  onToggleWatermark: (next: boolean) => void;
}

export const ClipInspector = memo(function ClipInspector({
  selectedClip,
  selectedClipPlaced,
  selectedOverlay,
  selectedAudio,
  aspect,
  playhead,
  totalDuration,
  clipCount,
  beatMarkerCount,
  mastering,
  watermark,
  onBeginUndoTransaction,
  onUpdateClip,
  onUpdateClipTrack,
  onAddKeyframeAtPlayhead,
  onAddZoomPunch,
  onRemoveKeyframe,
  onJumpToTime,
  onSplitClip,
  onDeleteClip,
  onUpdateOverlay,
  onDeleteOverlay,
  onUpdateAudio,
  onDeleteAudio,
  onUpdateMastering,
  onToggleWatermark,
}: ClipInspectorProps) {
  // Compute current playhead's source time inside selected clip for live pan/zoom feedback
  const clipSpeed = selectedClip ? Math.min(4, Math.max(0.25, selectedClip.speed || 1)) : 1;
  const outputElapsed = selectedClipPlaced
    ? Math.max(0, Math.min(selectedClipPlaced.duration, playhead - selectedClipPlaced.start))
    : 0;
  const currentSourceTime = selectedClip
    ? Math.min(selectedClip.trim_end, selectedClip.trim_start + outputElapsed * clipSpeed)
    : 0;

  // Check if playhead is right on top of an existing keyframe (so dragging sliders edits it directly!)
  const activeKfIndex = selectedClip
    ? selectedClip.keyframes.findIndex((kf) => {
        const kfOut = kf.source_time_based
          ? (kf.time_secs - selectedClip.trim_start) / clipSpeed
          : kf.time_secs / clipSpeed;
        return Math.abs(kfOut - outputElapsed) < 0.16;
      })
    : -1;

  const liveSample = selectedClip
    ? sampleClipKeyframes(
        selectedClip.keyframes,
        selectedClip.crop_x,
        selectedClip.zoom,
        outputElapsed,
        selectedClip.trim_start,
        clipSpeed
      )
    : { cropX: 0.5, zoom: 1 };

  const handlePanOrZoomChange = (field: "crop_x" | "zoom", value: number) => {
    if (!selectedClip) return;
    if (selectedClip.keyframes.length === 0) {
      onUpdateClip(selectedClip.id, { [field]: value }, false);
      return;
    }
    if (activeKfIndex >= 0) {
      const nextKfs = selectedClip.keyframes.map((k, idx) =>
        idx === activeKfIndex ? { ...k, [field]: value } : k
      );
      onUpdateClip(selectedClip.id, { keyframes: nextKfs }, false);
    } else {
      // Automatically create a source-time keyframe at playhead so sliders always respond!
      const nextKf = {
        time_secs: Number(currentSourceTime.toFixed(3)),
        crop_x: field === "crop_x" ? value : liveSample.cropX,
        zoom: field === "zoom" ? value : liveSample.zoom,
        source_time_based: true,
      };
      onUpdateClip(
        selectedClip.id,
        { keyframes: [...selectedClip.keyframes, nextKf] },
        false
      );
    }
  };

  return (
    <aside className="w-[292px] shrink-0 border-l border-white/[0.06] bg-[#131419] flex flex-col overflow-y-auto p-3 space-y-3">
      {/* VIDEO CLIP INSPECTOR */}
      {selectedClip && (
        <div className="space-y-3">
          <div className="flex items-center justify-between gap-2 pb-2 border-b border-white/[0.06]">
            <div className="min-w-0">
              <div className="flex items-center gap-1.5 text-[10px] font-semibold uppercase tracking-wider text-accent">
                <Film className="w-3 h-3" />
                Selected Clip
              </div>
              <p className="text-xs font-semibold text-zinc-100 truncate mt-0.5">
                {selectedClip.label}
              </p>
            </div>
            <div className="flex items-center gap-1 shrink-0">
              <button
                type="button"
                onClick={() => onSplitClip(selectedClip.id)}
                title="Split clip at playhead (S)"
                className="p-1.5 rounded-md bg-white/[0.05] hover:bg-white/[0.1] text-zinc-300"
              >
                <Scissors className="w-3.5 h-3.5" />
              </button>
              <button
                type="button"
                onClick={() => onDeleteClip(selectedClip.id)}
                title="Delete clip (Del)"
                className="p-1.5 rounded-md bg-rose-500/10 hover:bg-rose-500/20 text-rose-400"
              >
                <Trash2 className="w-3.5 h-3.5" />
              </button>
            </div>
          </div>

          {/* Speed */}
          <div className="space-y-1.5">
            <div className="flex justify-between text-[11px]">
              <span className="text-zinc-400 font-medium">Speed</span>
              <span className="font-mono text-zinc-200">{selectedClip.speed}x</span>
            </div>
            <div className="grid grid-cols-6 gap-1">
              {[0.25, 0.5, 1, 1.5, 2, 4].map((s) => (
                <button
                  key={s}
                  type="button"
                  onClick={() => onUpdateClip(selectedClip.id, { speed: s }, true)}
                  className={`py-1 rounded-md text-[10.5px] font-medium border transition-colors ${
                    selectedClip.speed === s
                      ? "bg-accent/20 border-accent text-white"
                      : "bg-[#191b22] border-white/[0.06] text-zinc-400 hover:text-zinc-200"
                  }`}
                >
                  {s}x
                </button>
              ))}
            </div>
          </div>

          {/* Volume & Fades */}
          <div className="p-2.5 rounded-xl bg-[#191b22] border border-white/[0.06] space-y-2.5">
            <div className="flex items-center justify-between">
              <span className="text-[11px] font-semibold text-zinc-200 flex items-center gap-1.5">
                <Volume2 className="w-3.5 h-3.5 text-sky-400" />
                Clip Audio
              </span>
              <div className="flex items-center gap-2">
                <span className="text-[10px] text-zinc-400">Mute</span>
                <ToggleSwitch
                  checked={selectedClip.muted}
                  onChange={(muted) => onUpdateClip(selectedClip.id, { muted }, true)}
                  ariaLabel="Mute clip audio"
                />
              </div>
            </div>

            <div className="space-y-1">
              <div className="flex justify-between text-[11px]">
                <span className="text-zinc-400">Volume</span>
                <span className="font-mono text-zinc-200">
                  {Math.round(selectedClip.volume * 100)}%
                </span>
              </div>
              <input
                type="range"
                min={0}
                max={2}
                step={0.05}
                value={selectedClip.volume}
                onMouseDown={onBeginUndoTransaction}
                onChange={(e) =>
                  onUpdateClip(selectedClip.id, { volume: Number(e.target.value) }, false)
                }
                className="clippy-slider w-full"
              />
            </div>

            <div className="grid grid-cols-2 gap-2">
              <div className="space-y-1">
                <div className="flex justify-between text-[10px] text-zinc-400">
                  <span>Fade In</span>
                  <span className="font-mono">{(selectedClip.audio_fade_in ?? 0).toFixed(1)}s</span>
                </div>
                <input
                  type="range"
                  min={0}
                  max={3}
                  step={0.1}
                  value={selectedClip.audio_fade_in ?? 0}
                  onMouseDown={onBeginUndoTransaction}
                  onChange={(e) =>
                    onUpdateClip(
                      selectedClip.id,
                      { audio_fade_in: Number(e.target.value) },
                      false
                    )
                  }
                  className="clippy-slider w-full"
                />
              </div>
              <div className="space-y-1">
                <div className="flex justify-between text-[10px] text-zinc-400">
                  <span>Fade Out</span>
                  <span className="font-mono">
                    {(selectedClip.audio_fade_out ?? 0).toFixed(1)}s
                  </span>
                </div>
                <input
                  type="range"
                  min={0}
                  max={3}
                  step={0.1}
                  value={selectedClip.audio_fade_out ?? 0}
                  onMouseDown={onBeginUndoTransaction}
                  onChange={(e) =>
                    onUpdateClip(
                      selectedClip.id,
                      { audio_fade_out: Number(e.target.value) },
                      false
                    )
                  }
                  className="clippy-slider w-full"
                />
              </div>
            </div>

            {/* Per-track isolated mixer (Game / Discord / Mic) */}
            {selectedClip.audio_tracks && selectedClip.audio_tracks.length > 0 && (
              <div className="pt-2 border-t border-white/[0.06] space-y-2">
                <p className="text-[10px] font-semibold uppercase tracking-wider text-zinc-500 flex items-center gap-1">
                  <AudioLines className="w-3 h-3" />
                  Track Mixer
                </p>
                {selectedClip.audio_tracks.map((tr) => {
                  const dotColor =
                    tr.kind === "game"
                      ? "#38BDF8"
                      : tr.kind === "mic"
                      ? "#34D399"
                      : "#A78BFA";
                  return (
                    <div key={tr.track_id} className="space-y-1">
                      <div className="flex items-center justify-between gap-2 text-[11px]">
                        <span className="flex items-center gap-1.5 text-zinc-200 truncate">
                          <span
                            className="w-2 h-2 rounded-full shrink-0"
                            style={{ backgroundColor: dotColor }}
                          />
                          <span className="truncate">
                            {tr.kind === "comms" ? "Discord / Comms" : tr.label}
                          </span>
                        </span>
                        <div className="flex items-center gap-1.5 shrink-0">
                          <span className="font-mono text-[10px] text-zinc-400">
                            {Math.round(tr.volume * 100)}%
                          </span>
                          <button
                            type="button"
                            onClick={() =>
                              onUpdateClipTrack(
                                selectedClip.id,
                                tr.track_id,
                                { muted: !tr.muted },
                                true
                              )
                            }
                            className={`p-0.5 rounded ${
                              tr.muted
                                ? "text-rose-400 bg-rose-500/15"
                                : "text-zinc-400 hover:text-white"
                            }`}
                          >
                            {tr.muted ? (
                              <VolumeX className="w-3 h-3" />
                            ) : (
                              <Volume2 className="w-3 h-3" />
                            )}
                          </button>
                        </div>
                      </div>
                      <input
                        type="range"
                        min={0}
                        max={2}
                        step={0.05}
                        disabled={tr.muted}
                        value={tr.volume}
                        onMouseDown={onBeginUndoTransaction}
                        onChange={(e) =>
                          onUpdateClipTrack(
                            selectedClip.id,
                            tr.track_id,
                            { volume: Number(e.target.value) },
                            false
                          )
                        }
                        className="clippy-slider w-full disabled:opacity-40"
                      />
                    </div>
                  );
                })}
              </div>
            )}
          </div>

          {/* Framing, Pan & Animated Zoom Keyframes */}
          <div className="p-2.5 rounded-xl bg-[#191b22] border border-white/[0.06] space-y-2.5">
            <span className="text-[11px] font-semibold text-zinc-200 flex items-center gap-1.5">
              <Sparkles className="w-3.5 h-3.5 text-accent" />
              Framing &amp; Motion
            </span>

            {aspect !== "landscape16x9" && (
              <div className="grid grid-cols-3 gap-1">
                {(
                  [
                    { id: "crop", label: "Crop" },
                    { id: "blur_fit", label: "Blur Fit" },
                    { id: "split_cam", label: "Split Cam" },
                  ] as { id: ClipFrameMode; label: string }[]
                ).map((m) => (
                  <button
                    key={m.id}
                    type="button"
                    onClick={() => onUpdateClip(selectedClip.id, { frame_mode: m.id }, true)}
                    className={`py-1 rounded-md text-[10.5px] font-medium border transition-colors ${
                      selectedClip.frame_mode === m.id
                        ? "bg-accent/20 border-accent text-white"
                        : "bg-[#121318] border-white/[0.06] text-zinc-400 hover:text-zinc-200"
                    }`}
                  >
                    {m.label}
                  </button>
                ))}
              </div>
            )}

            <div className="space-y-1">
              <div className="flex justify-between text-[11px]">
                <span className="text-zinc-400">
                  Horizontal Pan
                  {activeKfIndex >= 0 && (
                    <span className="ml-1 text-[9px] text-amber-300">(Keyframe)</span>
                  )}
                </span>
                <span className="font-mono text-zinc-200">
                  {Math.round(liveSample.cropX * 100)}%
                </span>
              </div>
              <input
                type="range"
                min={0}
                max={1}
                step={0.01}
                value={liveSample.cropX}
                onMouseDown={onBeginUndoTransaction}
                onChange={(e) => handlePanOrZoomChange("crop_x", Number(e.target.value))}
                className="clippy-slider w-full"
              />
            </div>

            <div className="space-y-1">
              <div className="flex justify-between text-[11px]">
                <span className="text-zinc-400">Zoom</span>
                <span className="font-mono text-zinc-200">{liveSample.zoom.toFixed(2)}x</span>
              </div>
              <input
                type="range"
                min={1}
                max={2.2}
                step={0.02}
                value={liveSample.zoom}
                onMouseDown={onBeginUndoTransaction}
                onChange={(e) => handlePanOrZoomChange("zoom", Number(e.target.value))}
                className="clippy-slider w-full"
              />
            </div>

            {selectedClip.frame_mode === "split_cam" && aspect === "vertical9x16" && (
              <div className="grid grid-cols-2 gap-2 pt-1">
                <div className="space-y-1">
                  <div className="flex justify-between text-[10px] text-zinc-400">
                    <span>Cam X</span>
                    <span className="font-mono">
                      {Math.round(selectedClip.split_cam_x * 100)}%
                    </span>
                  </div>
                  <input
                    type="range"
                    min={0}
                    max={1}
                    step={0.02}
                    value={selectedClip.split_cam_x}
                    onMouseDown={onBeginUndoTransaction}
                    onChange={(e) =>
                      onUpdateClip(
                        selectedClip.id,
                        { split_cam_x: Number(e.target.value) },
                        false
                      )
                    }
                    className="clippy-slider w-full"
                  />
                </div>
                <div className="space-y-1">
                  <div className="flex justify-between text-[10px] text-zinc-400">
                    <span>Cam Y</span>
                    <span className="font-mono">
                      {Math.round(selectedClip.split_cam_y * 100)}%
                    </span>
                  </div>
                  <input
                    type="range"
                    min={0}
                    max={1}
                    step={0.02}
                    value={selectedClip.split_cam_y}
                    onMouseDown={onBeginUndoTransaction}
                    onChange={(e) =>
                      onUpdateClip(
                        selectedClip.id,
                        { split_cam_y: Number(e.target.value) },
                        false
                      )
                    }
                    className="clippy-slider w-full"
                  />
                </div>
              </div>
            )}

            {/* Quick Zoom Punch + Keyframe Controls */}
            <div className="grid grid-cols-2 gap-1.5 pt-1">
              <button
                type="button"
                onClick={() => onAddZoomPunch(selectedClip.id)}
                title="Drop a smooth zoom-in and back-out effect right at the playhead"
                className="py-1.5 px-2 rounded-lg bg-accent/15 hover:bg-accent/25 border border-accent/35 text-[11px] font-medium text-accent flex items-center justify-center gap-1 transition-colors"
              >
                <Zap className="w-3 h-3" />
                Zoom Punch
              </button>
              <button
                type="button"
                onClick={() => onAddKeyframeAtPlayhead(selectedClip.id)}
                className="py-1.5 px-2 rounded-lg bg-white/[0.05] hover:bg-white/[0.09] border border-white/[0.08] text-[11px] font-medium text-zinc-200 flex items-center justify-center gap-1 transition-colors"
              >
                <Diamond className="w-3 h-3 text-amber-400" />
                + Keyframe
              </button>
            </div>

            {selectedClip.keyframes.length > 0 && (
              <div className="space-y-1 pt-1">
                {selectedClip.keyframes.map((kf, idx) => {
                  const outT = kf.source_time_based
                    ? (kf.time_secs - selectedClip.trim_start) / clipSpeed
                    : kf.time_secs / clipSpeed;
                  return (
                    <div
                      key={idx}
                      className="flex items-center justify-between text-[10.5px] bg-[#121318] px-2 py-1 rounded-md border border-white/[0.05]"
                    >
                      <button
                        type="button"
                        onClick={() =>
                          selectedClipPlaced &&
                          onJumpToTime(selectedClipPlaced.start + Math.max(0, outT))
                        }
                        className="flex items-center gap-1.5 text-zinc-300 hover:text-white font-mono"
                      >
                        <span className="w-2 h-2 rotate-45 bg-amber-400 inline-block" />
                        {Math.max(0, outT).toFixed(1)}s · {kf.zoom.toFixed(2)}x
                      </button>
                      <button
                        type="button"
                        onClick={() => onRemoveKeyframe(selectedClip.id, idx)}
                        className="text-zinc-500 hover:text-rose-400"
                      >
                        <Trash2 className="w-3 h-3" />
                      </button>
                    </div>
                  );
                })}
              </div>
            )}
          </div>

          {/* Incoming Transition (only for clip #2 onwards) */}
          {selectedClipPlaced && selectedClipPlaced.index > 0 && (
            <div className="p-2.5 rounded-xl bg-[#191b22] border border-white/[0.06] space-y-2">
              <span className="text-[11px] font-semibold text-zinc-200 flex items-center gap-1.5">
                <Wand2 className="w-3.5 h-3.5 text-accent" />
                Incoming Transition
              </span>
              <Select
                compact
                value={selectedClip.transition_in}
                onChange={(v) =>
                  onUpdateClip(selectedClip.id, { transition_in: v as TransitionKind }, true)
                }
                options={TRANSITION_OPTIONS.map((t) => ({ value: t.id, label: t.label }))}
                ariaLabel="Incoming transition"
              />
              {selectedClip.transition_in !== "none" && (
                <div className="space-y-1">
                  <div className="flex justify-between text-[10px] text-zinc-400">
                    <span>Duration</span>
                    <span className="font-mono">
                      {selectedClip.transition_duration.toFixed(2)}s
                    </span>
                  </div>
                  <input
                    type="range"
                    min={0.15}
                    max={1.5}
                    step={0.05}
                    value={selectedClip.transition_duration}
                    onMouseDown={onBeginUndoTransaction}
                    onChange={(e) =>
                      onUpdateClip(
                        selectedClip.id,
                        { transition_duration: Number(e.target.value) },
                        false
                      )
                    }
                    className="clippy-slider w-full"
                  />
                </div>
              )}
            </div>
          )}
        </div>
      )}

      {/* OVERLAY INSPECTOR */}
      {selectedOverlay && (
        <div className="space-y-3">
          <div className="flex items-center justify-between pb-2 border-b border-white/[0.06]">
            <div className="flex items-center gap-1.5 text-xs font-semibold text-amber-300">
              <Type className="w-3.5 h-3.5" />
              {selectedOverlay.kind === "text" ? "Text Overlay" : "Image Overlay"}
            </div>
            <button
              type="button"
              onClick={() => onDeleteOverlay(selectedOverlay.id)}
              className="p-1.5 rounded-md bg-rose-500/10 hover:bg-rose-500/20 text-rose-400"
            >
              <Trash2 className="w-3.5 h-3.5" />
            </button>
          </div>

          {selectedOverlay.kind === "text" && (
            <>
              <div className="space-y-1">
                <span className="text-[11px] text-zinc-400">Text</span>
                <input
                  value={selectedOverlay.text}
                  onFocus={onBeginUndoTransaction}
                  onChange={(e) =>
                    onUpdateOverlay(selectedOverlay.id, { text: e.target.value }, false)
                  }
                  className="w-full h-8 px-2.5 rounded-lg bg-[#191b22] border border-white/[0.08] text-xs text-zinc-100 focus:outline-none focus:border-accent"
                />
              </div>

              <div className="space-y-1.5">
                <span className="text-[11px] text-zinc-400">Color</span>
                <div className="flex items-center gap-1.5">
                  {TEXT_SWATCHES.map((hex) => (
                    <button
                      key={hex}
                      type="button"
                      onClick={() => onUpdateOverlay(selectedOverlay.id, { color: hex }, true)}
                      className={`w-5 h-5 rounded-full border-2 ${
                        selectedOverlay.color.toLowerCase() === hex.toLowerCase()
                          ? "border-white scale-110"
                          : "border-transparent"
                      }`}
                      style={{ backgroundColor: hex }}
                    />
                  ))}
                  <input
                    type="color"
                    value={selectedOverlay.color || "#FFFFFF"}
                    onChange={(e) =>
                      onUpdateOverlay(selectedOverlay.id, { color: e.target.value }, false)
                    }
                    className="w-6 h-6 rounded bg-transparent cursor-pointer border-0"
                    title="Custom color"
                  />
                </div>
              </div>

              <div className="space-y-1">
                <div className="flex justify-between text-[11px]">
                  <span className="text-zinc-400">Font Size</span>
                  <span className="font-mono text-zinc-200">{selectedOverlay.font_size}px</span>
                </div>
                <input
                  type="range"
                  min={20}
                  max={120}
                  value={selectedOverlay.font_size}
                  onMouseDown={onBeginUndoTransaction}
                  onChange={(e) =>
                    onUpdateOverlay(
                      selectedOverlay.id,
                      { font_size: Number(e.target.value) },
                      false
                    )
                  }
                  className="clippy-slider w-full"
                />
              </div>

              <div className="flex items-center justify-between">
                <span className="text-xs text-zinc-300">Background Box</span>
                <ToggleSwitch
                  checked={selectedOverlay.background_pill}
                  onChange={(background_pill) =>
                    onUpdateOverlay(selectedOverlay.id, { background_pill }, true)
                  }
                  ariaLabel="Toggle text background box"
                />
              </div>
            </>
          )}

          <div className="space-y-1">
            <div className="flex justify-between text-[11px]">
              <span className="text-zinc-400">Scale</span>
              <span className="font-mono text-zinc-200">
                {Math.round((selectedOverlay.scale || 1) * 100)}%
              </span>
            </div>
            <input
              type="range"
              min={0.3}
              max={2.5}
              step={0.05}
              value={selectedOverlay.scale || 1}
              onMouseDown={onBeginUndoTransaction}
              onChange={(e) =>
                onUpdateOverlay(selectedOverlay.id, { scale: Number(e.target.value) }, false)
              }
              className="clippy-slider w-full"
            />
          </div>

          <div className="grid grid-cols-2 gap-2">
            <div className="space-y-1">
              <div className="flex justify-between text-[10px] text-zinc-400">
                <span>Pos X</span>
                <span className="font-mono">{Math.round(selectedOverlay.x * 100)}%</span>
              </div>
              <input
                type="range"
                min={0.05}
                max={0.95}
                step={0.01}
                value={selectedOverlay.x}
                onMouseDown={onBeginUndoTransaction}
                onChange={(e) =>
                  onUpdateOverlay(selectedOverlay.id, { x: Number(e.target.value) }, false)
                }
                className="clippy-slider w-full"
              />
            </div>
            <div className="space-y-1">
              <div className="flex justify-between text-[10px] text-zinc-400">
                <span>Pos Y</span>
                <span className="font-mono">{Math.round(selectedOverlay.y * 100)}%</span>
              </div>
              <input
                type="range"
                min={0.05}
                max={0.95}
                step={0.01}
                value={selectedOverlay.y}
                onMouseDown={onBeginUndoTransaction}
                onChange={(e) =>
                  onUpdateOverlay(selectedOverlay.id, { y: Number(e.target.value) }, false)
                }
                className="clippy-slider w-full"
              />
            </div>
          </div>

          <div className="space-y-1">
            <span className="text-[11px] text-zinc-400">Overlay Lane</span>
            <Select
              compact
              value={String(selectedOverlay.lane ?? 0)}
              onChange={(v) => onUpdateOverlay(selectedOverlay.id, { lane: Number(v) }, true)}
              options={[0, 1, 2, 3].map((l) => ({ value: String(l), label: `Overlays ${l + 1}` }))}
              ariaLabel="Overlay lane"
            />
          </div>
        </div>
      )}

      {/* MUSIC / SFX INSPECTOR */}
      {selectedAudio && (
        <div className="space-y-3">
          <div className="flex items-center justify-between pb-2 border-b border-white/[0.06]">
            <div className="min-w-0">
              <div className="flex items-center gap-1.5 text-[10px] font-semibold uppercase tracking-wider text-emerald-400">
                <Music className="w-3 h-3" />
                Music &amp; SFX
              </div>
              <p className="text-xs font-semibold text-zinc-100 truncate mt-0.5">
                {selectedAudio.label}
              </p>
            </div>
            <button
              type="button"
              onClick={() => onDeleteAudio(selectedAudio.id)}
              className="p-1.5 rounded-md bg-rose-500/10 hover:bg-rose-500/20 text-rose-400 shrink-0"
            >
              <Trash2 className="w-3.5 h-3.5" />
            </button>
          </div>

          <div className="flex items-center justify-between">
            <span className="text-xs text-zinc-300">Mute Track</span>
            <ToggleSwitch
              checked={selectedAudio.muted}
              onChange={(muted) => onUpdateAudio(selectedAudio.id, { muted }, true)}
              ariaLabel="Mute audio track"
            />
          </div>

          <div className="space-y-1">
            <div className="flex justify-between text-[11px]">
              <span className="text-zinc-400">Volume</span>
              <span className="font-mono text-zinc-200">
                {Math.round(selectedAudio.volume * 100)}%
              </span>
            </div>
            <input
              type="range"
              min={0}
              max={1.5}
              step={0.05}
              value={selectedAudio.volume}
              onMouseDown={onBeginUndoTransaction}
              onChange={(e) =>
                onUpdateAudio(selectedAudio.id, { volume: Number(e.target.value) }, false)
              }
              className="clippy-slider w-full"
            />
          </div>

          <div className="grid grid-cols-2 gap-2">
            <div className="space-y-1">
              <div className="flex justify-between text-[10px] text-zinc-400">
                <span>Fade In</span>
                <span className="font-mono">{selectedAudio.fade_in_secs.toFixed(1)}s</span>
              </div>
              <input
                type="range"
                min={0}
                max={4}
                step={0.1}
                value={selectedAudio.fade_in_secs}
                onMouseDown={onBeginUndoTransaction}
                onChange={(e) =>
                  onUpdateAudio(
                    selectedAudio.id,
                    { fade_in_secs: Number(e.target.value) },
                    false
                  )
                }
                className="clippy-slider w-full"
              />
            </div>
            <div className="space-y-1">
              <div className="flex justify-between text-[10px] text-zinc-400">
                <span>Fade Out</span>
                <span className="font-mono">{selectedAudio.fade_out_secs.toFixed(1)}s</span>
              </div>
              <input
                type="range"
                min={0}
                max={4}
                step={0.1}
                value={selectedAudio.fade_out_secs}
                onMouseDown={onBeginUndoTransaction}
                onChange={(e) =>
                  onUpdateAudio(
                    selectedAudio.id,
                    { fade_out_secs: Number(e.target.value) },
                    false
                  )
                }
                className="clippy-slider w-full"
              />
            </div>
          </div>

          <div className="flex items-center justify-between gap-2 pt-1">
            <div>
              <span className="text-xs text-zinc-200 block">Lower music when talking</span>
              <span className="text-[10px] text-zinc-500">
                Gently dips music under voice &amp; gameplay
              </span>
            </div>
            <ToggleSwitch
              checked={selectedAudio.auto_duck}
              onChange={(auto_duck) => onUpdateAudio(selectedAudio.id, { auto_duck }, true)}
              ariaLabel="Lower music when talking"
            />
          </div>

          <div className="space-y-1">
            <span className="text-[11px] text-zinc-400">Audio Lane</span>
            <Select
              compact
              value={String(selectedAudio.lane ?? 0)}
              onChange={(v) => onUpdateAudio(selectedAudio.id, { lane: Number(v) }, true)}
              options={[0, 1, 2, 3].map((l) => ({
                value: String(l),
                label: `Music & SFX ${l + 1}`,
              }))}
              ariaLabel="Music lane"
            />
          </div>
        </div>
      )}

      {/* CLEAN EMPTY STATE WHEN NOTHING SELECTED */}
      {!selectedClip && !selectedOverlay && !selectedAudio && (
        <div className="p-3.5 rounded-xl bg-[#191b22] border border-white/[0.06] space-y-2.5 text-center">
          <div className="w-8 h-8 rounded-lg bg-white/[0.05] text-zinc-400 flex items-center justify-center mx-auto">
            <Sliders className="w-4 h-4" />
          </div>
          <p className="text-xs font-medium text-zinc-200">Nothing selected</p>
          <p className="text-[11px] text-zinc-500 leading-relaxed">
            Click any video clip, text overlay, or music track on the timeline to edit its speed, audio, framing, or animations.
          </p>
          <div className="pt-2 border-t border-white/[0.06] grid grid-cols-2 gap-2 text-[10.5px] text-zinc-400">
            <div className="bg-[#121318] rounded-lg py-1.5 px-2">
              <span className="block text-zinc-500">Duration</span>
              <span className="font-mono text-zinc-200">{fmtPreciseTime(totalDuration)}</span>
            </div>
            <div className="bg-[#121318] rounded-lg py-1.5 px-2">
              <span className="block text-zinc-500">Clips</span>
              <span className="font-mono text-zinc-200">{clipCount}</span>
            </div>
          </div>
          {beatMarkerCount > 0 && (
            <div className="text-[10.5px] text-amber-300/90 flex items-center justify-center gap-1">
              <Bookmark className="w-3 h-3" />
              {beatMarkerCount} beat marker{beatMarkerCount === 1 ? "" : "s"}
            </div>
          )}
        </div>
      )}

      {/* AUDIO & BRANDING (PLAIN ENGLISH, TOGGLE SWITCHES) */}
      <div className="p-3 rounded-xl bg-[#191b22] border border-white/[0.06] space-y-3 mt-auto">
        <span className="text-[10px] font-semibold uppercase tracking-wider text-zinc-500 flex items-center gap-1.5">
          <Sliders className="w-3 h-3" />
          Audio &amp; Branding
        </span>

        <div className="flex items-center justify-between gap-2">
          <div>
            <span className="text-xs text-zinc-200 block">Auto-Balance Volume</span>
            <span className="text-[10px] text-zinc-500">Evens out loud and quiet clips</span>
          </div>
          <ToggleSwitch
            checked={mastering.normalize_loudness}
            onChange={(normalize_loudness) => onUpdateMastering({ normalize_loudness })}
            ariaLabel="Auto-Balance Volume"
          />
        </div>

        <div className="flex items-center justify-between gap-2">
          <div>
            <span className="text-xs text-zinc-200 block">Clean up mic noise</span>
            <span className="text-[10px] text-zinc-500">Reduces background fan &amp; hiss</span>
          </div>
          <ToggleSwitch
            checked={mastering.voice_cleanup}
            onChange={(voice_cleanup) => onUpdateMastering({ voice_cleanup })}
            ariaLabel="Clean up mic noise"
          />
        </div>

        <div className="flex items-center justify-between gap-2">
          <div>
            <span className="text-xs text-zinc-200 block">Show Clippy logo</span>
            <span className="text-[10px] text-zinc-500">Subtle watermark on export</span>
          </div>
          <ToggleSwitch
            checked={watermark}
            onChange={onToggleWatermark}
            ariaLabel="Show Clippy logo"
          />
        </div>
      </div>
    </aside>
  );
});
