import { useEffect, useRef, useState } from "react";
import { Camera, Copy, Download, Film, Loader2, X } from "lucide-react";
import type { AspectRatio, ClipEdits, ClipRecord } from "../types";
import { api, formatBytes, formatDuration } from "../api";
import { ToggleSwitch } from "./ToggleSwitch";

interface GifMakerModalProps {
  open: boolean;
  clip: ClipRecord;
  edits: ClipEdits;
  aspectRatio: AspectRatio;
  cropX?: number;
  splitCamX?: number;
  splitCamY?: number;
  watermark: boolean;
  onToggleWatermark: (enabled: boolean) => void;
  initialStartSecs: number;
  durationSecs: number;
  defaultExportDir: string;
  onClose: () => void;
  onNotify: (msg: string) => void;
  onScreenshotSaved?: () => void;
}

const LENGTH_PRESETS = [3, 5, 8, 10];

export function GifMakerModal({
  open,
  clip,
  edits,
  aspectRatio,
  cropX = 0.5,
  splitCamX = 0.85,
  splitCamY = 0.82,
  watermark,
  onToggleWatermark,
  initialStartSecs,
  durationSecs,
  defaultExportDir,
  onClose,
  onNotify,
  onScreenshotSaved,
}: GifMakerModalProps) {
  const previewVideoRef = useRef<HTMLVideoElement | null>(null);
  const maxClipDur = Math.max(1, durationSecs || clip.duration_secs || 5);

  const [gifLen, setGifLen] = useState<number>(() => Math.min(5, maxClipDur));
  const [startSecs, setStartSecs] = useState<number>(() =>
    Math.max(0, Math.min(initialStartSecs, Math.max(0, maxClipDur - Math.min(5, maxClipDur))))
  );
  const [quality, setQuality] = useState<"discord" | "hd">("discord");
  const [topText, setTopText] = useState("");
  const [bottomText, setBottomText] = useState("");
  const [busyMode, setBusyMode] = useState<"save" | "copy" | "frame" | null>(null);

  useEffect(() => {
    if (!open) return;
    const len = Math.min(5, Math.max(1, maxClipDur));
    setGifLen(len);
    setStartSecs(
      Number(
        Math.max(0, Math.min(initialStartSecs, Math.max(0, maxClipDur - len))).toFixed(1)
      )
    );
  }, [open, initialStartSecs, maxClipDur]);

  // Loop the muted preview strictly inside [startSecs, startSecs + gifLen]
  useEffect(() => {
    if (!open) return;
    const v = previewVideoRef.current;
    if (!v) return;
    v.currentTime = startSecs;
    v.play().catch(() => {});

    const onTime = () => {
      const end = Math.min(maxClipDur, startSecs + gifLen);
      if (v.currentTime >= end - 0.04 || v.currentTime < startSecs - 0.1) {
        v.currentTime = startSecs;
      }
    };
    v.addEventListener("timeupdate", onTime);
    return () => {
      v.removeEventListener("timeupdate", onTime);
      v.pause();
    };
  }, [open, startSecs, gifLen, maxClipDur]);

  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        onClose();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [open, onClose]);

  if (!open) return null;

  const maxStart = Math.max(0, maxClipDur - gifLen);
  const clampedStart = Math.min(startSecs, maxStart);
  const endSecs = Math.min(maxClipDur, clampedStart + gifLen);
  const width = quality === "hd" ? 640 : 480;
  const fps = quality === "hd" ? 20 : 15;

  const runGifExport = async (copyToClipboard: boolean) => {
    let outputPath: string | null = null;
    if (!copyToClipboard) {
      const safeName = (clip.title || "clip")
        .replace(/[<>:"/\\|?*]+/g, "_")
        .replace(/\s+/g, " ")
        .trim();
      const baseDir = defaultExportDir.replace(/[\\/]+$/, "");
      const defaultPath = baseDir
        ? `${baseDir}\\${safeName || "clip"}.gif`
        : `${safeName || "clip"}.gif`;
      const picked = await api.pickGifPath(defaultPath);
      if (!picked) return;
      outputPath = picked;
    }

    setBusyMode(copyToClipboard ? "copy" : "save");
    try {
      const res = await api.exportClipGif(clip.id, edits, {
        start_secs: clampedStart,
        duration_secs: gifLen,
        width,
        fps,
        top_text: topText,
        bottom_text: bottomText,
        aspect_ratio: aspectRatio,
        crop_x: cropX,
        split_cam_x: splitCamX,
        split_cam_y: splitCamY,
        watermark,
        copy_to_clipboard: copyToClipboard,
        output_path: outputPath,
      });
      if (res.copied_to_clipboard) {
        onNotify(`Copied GIF (${formatBytes(res.file_size_bytes)}) to clipboard`);
      } else {
        onNotify(`Saved GIF (${formatBytes(res.file_size_bytes)})`);
        await api.revealInExplorer(res.output_path);
      }
      onClose();
    } catch (e) {
      onNotify(`GIF export failed: ${String(e)}`);
    } finally {
      setBusyMode(null);
    }
  };

  const runFrameWithText = async () => {
    const v = previewVideoRef.current;
    const ts = v ? v.currentTime : clampedStart;
    setBusyMode("frame");
    try {
      await api.grabClipFrame(clip.id, edits, {
        timestamp_secs: ts,
        aspect_ratio: aspectRatio,
        crop_x: cropX,
        split_cam_x: splitCamX,
        split_cam_y: splitCamY,
        subtitles: null,
        top_text: topText,
        bottom_text: bottomText,
        watermark,
        copy_to_clipboard: true,
      });
      onScreenshotSaved?.();
      onNotify("Saved frame PNG to Screenshots & copied to clipboard");
    } catch (e) {
      onNotify(`Frame export failed: ${String(e)}`);
    } finally {
      setBusyMode(null);
    }
  };

  const blurBoxes = edits.privacy_boxes ?? [];

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-label="GIF Maker"
      onClick={onClose}
      className="fixed inset-0 z-50 bg-black/75 backdrop-blur-sm flex items-center justify-center p-4"
    >
      <div
        onClick={(e) => e.stopPropagation()}
        className="w-full max-w-2xl rounded-2xl bg-surface-1 border border-zinc-800 shadow-2xl overflow-hidden flex flex-col max-h-[90vh]"
      >
        <div className="px-5 py-3.5 border-b border-zinc-800/90 flex items-center justify-between">
          <div className="flex items-center gap-2.5">
            <div className="w-8 h-8 rounded-xl bg-accent/15 text-accent flex items-center justify-center">
              <Film className="w-4 h-4" />
            </div>
            <div>
              <h3 className="font-brand-black text-base text-white">GIF Maker</h3>
              <p className="text-[11px] text-zinc-400">
                Pick a short loop from your clip and optionally add caption text.
              </p>
            </div>
          </div>
          <button
            type="button"
            onClick={onClose}
            className="p-1.5 rounded-lg text-zinc-400 hover:text-white hover:bg-surface-2 transition-colors"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="p-5 space-y-4 overflow-y-auto">
          {/* Live looping GIF preview with caption + blur boxes */}
          <div className="relative rounded-xl bg-black border border-zinc-800 overflow-hidden aspect-video flex items-center justify-center">
            <video
              ref={previewVideoRef}
              src={api.mediaUrl(clip.file_path)}
              muted
              playsInline
              className="w-full h-full object-contain"
            />
            {blurBoxes.map((b) => (
              <div
                key={b.id}
                style={{
                  left: `${b.x * 100}%`,
                  top: `${b.y * 100}%`,
                  width: `${b.w * 100}%`,
                  height: `${b.h * 100}%`,
                }}
                className={`pointer-events-none absolute rounded-sm ${
                  b.style === "solid"
                    ? "bg-[#09090b]"
                    : "bg-zinc-950/65 backdrop-blur-xl"
                }`}
              />
            ))}
            {topText.trim() && (
              <div
                className="pointer-events-none absolute top-3 inset-x-4 text-center font-black uppercase tracking-wide text-white text-xl sm:text-2xl leading-tight"
                style={{
                  textShadow:
                    "-2px -2px 0 #000, 2px -2px 0 #000, -2px 2px 0 #000, 2px 2px 0 #000, 0 3px 8px rgba(0,0,0,0.8)",
                }}
              >
                {topText}
              </div>
            )}
            {bottomText.trim() && (
              <div
                className="pointer-events-none absolute bottom-3 inset-x-4 text-center font-black uppercase tracking-wide text-white text-xl sm:text-2xl leading-tight"
                style={{
                  textShadow:
                    "-2px -2px 0 #000, 2px -2px 0 #000, -2px 2px 0 #000, 2px 2px 0 #000, 0 3px 8px rgba(0,0,0,0.8)",
                }}
              >
                {bottomText}
              </div>
            )}
            <span className="absolute top-2.5 right-2.5 px-2 py-0.5 rounded-md bg-black/75 border border-white/10 text-[10px] font-semibold text-zinc-200 tabular-nums">
              {formatDuration(clampedStart)} → {formatDuration(endSecs)} ({gifLen.toFixed(0)}s)
            </span>
          </div>

          {/* Start time scrubber + length pills */}
          <div className="grid grid-cols-1 sm:grid-cols-[1fr_auto] gap-3 items-end">
            <div className="space-y-1.5">
              <div className="flex items-center justify-between text-xs">
                <span className="font-semibold text-zinc-200">Start Position</span>
                <span className="text-zinc-400 tabular-nums">
                  {formatDuration(clampedStart)} / {formatDuration(maxClipDur)}
                </span>
              </div>
              <input
                type="range"
                min={0}
                max={Math.max(0.1, maxStart)}
                step={0.1}
                disabled={maxStart <= 0.05}
                value={clampedStart}
                onChange={(e) => setStartSecs(parseFloat(e.target.value))}
                className="w-full clippy-slider"
              />
            </div>

            <div className="space-y-1.5">
              <div className="text-xs font-semibold text-zinc-200">Length</div>
              <div className="flex items-center gap-1">
                {LENGTH_PRESETS.map((secs) => {
                  const disabled = secs > maxClipDur + 0.5 && secs !== 3;
                  const effective = Math.min(secs, maxClipDur);
                  const active = Math.abs(gifLen - effective) < 0.25;
                  return (
                    <button
                      key={secs}
                      type="button"
                      disabled={disabled}
                      onClick={() => {
                        setGifLen(effective);
                        setStartSecs((s) =>
                          Math.max(0, Math.min(s, Math.max(0, maxClipDur - effective)))
                        );
                      }}
                      className={`px-2.5 py-1.5 rounded-lg text-xs font-semibold border transition-colors disabled:opacity-35 ${
                        active
                          ? "bg-accent/20 border-accent text-white"
                          : "bg-surface-2 border-zinc-800 text-zinc-400 hover:text-white"
                      }`}
                    >
                      {secs}s
                    </button>
                  );
                })}
              </div>
            </div>
          </div>

          {/* Optional Top & Bottom text captions */}
          <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
            <div className="space-y-1">
              <label className="text-xs font-semibold text-zinc-300">
                Top Text <span className="text-zinc-500 font-normal">(optional)</span>
              </label>
              <input
                type="text"
                value={topText}
                onChange={(e) => setTopText(e.target.value)}
                maxLength={60}
                placeholder="e.g. WAIT FOR IT..."
                className="w-full px-3 py-2 rounded-xl bg-surface-0 border border-zinc-800 focus:border-accent focus:outline-none text-xs text-zinc-100 placeholder:text-zinc-600"
              />
            </div>
            <div className="space-y-1">
              <label className="text-xs font-semibold text-zinc-300">
                Bottom Text <span className="text-zinc-500 font-normal">(optional)</span>
              </label>
              <input
                type="text"
                value={bottomText}
                onChange={(e) => setBottomText(e.target.value)}
                maxLength={60}
                placeholder="e.g. WHAT A SAVE!"
                className="w-full px-3 py-2 rounded-xl bg-surface-0 border border-zinc-800 focus:border-accent focus:outline-none text-xs text-zinc-100 placeholder:text-zinc-600"
              />
            </div>
          </div>

          {/* Quality selector */}
          <div className="flex flex-wrap items-center justify-between gap-3 rounded-xl bg-surface-0/70 border border-zinc-800/80 px-3.5 py-2.5">
            <div>
              <div className="text-xs font-semibold text-zinc-200">GIF Quality</div>
              <div className="text-[11px] text-zinc-500">
                Discord preset stays compact for fast chat embeds.
              </div>
            </div>
            <div className="inline-flex rounded-lg bg-surface-2 border border-zinc-800 p-0.5">
              <button
                type="button"
                onClick={() => setQuality("discord")}
                className={`px-2.5 py-1 rounded-md text-xs font-semibold transition-colors ${
                  quality === "discord"
                    ? "bg-accent text-white"
                    : "text-zinc-400 hover:text-zinc-200"
                }`}
              >
                Discord (480p · 15fps)
              </button>
              <button
                type="button"
                onClick={() => setQuality("hd")}
                className={`px-2.5 py-1 rounded-md text-xs font-semibold transition-colors ${
                  quality === "hd"
                    ? "bg-accent text-white"
                    : "text-zinc-400 hover:text-zinc-200"
                }`}
              >
                HD (640p · 20fps)
              </button>
            </div>
          </div>

          <div className="flex items-center justify-between pt-2 border-t border-zinc-800/70">
            <div>
              <div className="text-xs font-semibold text-zinc-200">Clippy Watermark</div>
              <div className="text-[11px] text-zinc-500">
                Subtle corner badge on exported GIFs &amp; frames (raw clips are never modified).
              </div>
            </div>
            <ToggleSwitch
              checked={watermark}
              onChange={onToggleWatermark}
              ariaLabel="Clippy Watermark"
            />
          </div>
        </div>

        <div className="px-5 py-3.5 border-t border-zinc-800/90 flex flex-wrap items-center justify-between gap-2 bg-surface-0/40">
          <button
            type="button"
            disabled={busyMode !== null}
            onClick={runFrameWithText}
            title="Export this exact frame (including blur & your text above) as a PNG into Screenshots"
            className="px-3 py-2 rounded-xl bg-surface-2 hover:bg-surface-3 border border-zinc-800 text-xs font-semibold text-zinc-200 flex items-center gap-1.5 disabled:opacity-50 transition-colors"
          >
            {busyMode === "frame" ? (
              <Loader2 className="w-3.5 h-3.5 animate-spin" />
            ) : (
              <Camera className="w-3.5 h-3.5 text-emerald-400" />
            )}
            Save Frame PNG
          </button>

          <div className="flex items-center gap-2">
            <button
              type="button"
              disabled={busyMode !== null}
              onClick={() => runGifExport(true)}
              className="px-3.5 py-2 rounded-xl bg-surface-2 hover:bg-surface-3 border border-zinc-700 text-xs font-semibold text-zinc-100 flex items-center gap-1.5 disabled:opacity-50 transition-colors"
            >
              {busyMode === "copy" ? (
                <Loader2 className="w-3.5 h-3.5 animate-spin" />
              ) : (
                <Copy className="w-3.5 h-3.5 text-sky-400" />
              )}
              Copy GIF
            </button>
            <button
              type="button"
              disabled={busyMode !== null}
              onClick={() => runGifExport(false)}
              className="px-4 py-2 rounded-xl bg-accent hover:bg-accent-hover text-white text-xs font-semibold flex items-center gap-1.5 shadow-md shadow-accent/25 disabled:opacity-50 transition-colors"
            >
              {busyMode === "save" ? (
                <Loader2 className="w-3.5 h-3.5 animate-spin" />
              ) : (
                <Download className="w-3.5 h-3.5" />
              )}
              Save GIF
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}
