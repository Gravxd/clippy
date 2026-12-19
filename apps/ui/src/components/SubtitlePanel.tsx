import { useEffect, useState } from "react";
import { Captions, Loader2, Sparkles, Trash2, X } from "lucide-react";
import type {
  AudioTrackMeta,
  SubtitleStyle,
  SubtitleWord,
  WhisperStatus,
} from "../types";
import { api } from "../api";
import { Select } from "./Select";
import { ToggleSwitch } from "./ToggleSwitch";

export const DEFAULT_SUBTITLE_STYLE: SubtitleStyle = {
  enabled: true,
  preset: "capcut_pop",
  font_family: "Arial Black",
  highlight_color: "#FACC15",
  text_color: "#FFFFFF",
  font_size: 46,
  position_y: 78,
  words_per_line: 3,
  uppercase: true,
};

const HIGHLIGHT_SWATCHES = [
  { label: "Yellow", hex: "#FACC15" },
  { label: "Purple", hex: "#8B6CFF" },
  { label: "Cyan", hex: "#22D3EE" },
  { label: "Emerald", hex: "#34D399" },
  { label: "Coral", hex: "#FB7185" },
  { label: "White", hex: "#FFFFFF" },
];

export interface ActiveCaptionPhrase {
  words: SubtitleWord[];
  activeIndex: number;
}

/**
 * Computes the exact phrase & highlighted word at `currentTime` using the same
 * grouping logic as the Rust ASS exporter so preview matches export pixel-for-pixel.
 */
export function getActiveCaptionPhrase(
  words: SubtitleWord[],
  currentTime: number,
  wordsPerLine: number
): ActiveCaptionPhrase | null {
  if (!words.length) return null;
  const perLine = Math.max(1, Math.min(6, wordsPerLine));

  const phrases: SubtitleWord[][] = [];
  let cur: SubtitleWord[] = [];
  for (const w of words) {
    if (!w.text.trim()) continue;
    const gap = cur.length > 0 ? w.start_secs - cur[cur.length - 1].end_secs : 0;
    if (cur.length >= perLine || (cur.length > 0 && gap > 0.55)) {
      phrases.push(cur);
      cur = [];
    }
    cur.push(w);
  }
  if (cur.length > 0) phrases.push(cur);

  for (const phrase of phrases) {
    const pStart = phrase[0].start_secs;
    const pEnd = phrase[phrase.length - 1].end_secs + 0.12;
    if (currentTime >= pStart && currentTime <= pEnd) {
      let activeIndex = 0;
      for (let i = 0; i < phrase.length; i++) {
        if (currentTime >= phrase[i].start_secs) {
          activeIndex = i;
        }
      }
      return { words: phrase, activeIndex };
    }
  }
  return null;
}

interface SubtitleOverlayProps {
  words: SubtitleWord[];
  style: SubtitleStyle;
  currentTime: number;
  aspectRatio?: import("../types").AspectRatio;
  cropX?: number;
}

export function SubtitleLiveOverlay({
  words,
  style,
  currentTime,
  aspectRatio = "original",
  cropX = 0.5,
}: SubtitleOverlayProps) {
  if (!style.enabled || words.length === 0) return null;
  const active = getActiveCaptionPhrase(words, currentTime, style.words_per_line);
  if (!active) return null;

  const isCleanBar = style.preset === "clean_bar";
  const isNeon = style.preset === "neon_glow";
  const isNarrowPortrait =
    aspectRatio === "vertical9x16" ||
    aspectRatio === "vertical9x16_blur" ||
    aspectRatio === "vertical9x16_split";
  const isPortrait4x5 = aspectRatio === "portrait4x5";
  const isSquare = aspectRatio === "square1x1";

  // Scale preview size proportionally to portrait/narrow frames so it matches ASS export
  const ratioScale = isNarrowPortrait ? 0.72 : isPortrait4x5 ? 0.84 : isSquare ? 0.88 : 1;
  const previewPx = Math.max(13, Math.round(style.font_size * 0.58 * ratioScale));

  // Align horizontal center with the active crop window when panning a 9:16 / 4:5 / 1:1 crop
  const cropWidthPct = isNarrowPortrait
    ? 31.6
    : isPortrait4x5
      ? 45
      : isSquare
        ? 56.25
        : 90;
  const centerPct =
    aspectRatio === "vertical9x16" ||
    aspectRatio === "vertical9x16_split" ||
    aspectRatio === "portrait4x5" ||
    aspectRatio === "square1x1"
      ? cropWidthPct / 2 + (100 - cropWidthPct) * Math.max(0, Math.min(1, cropX))
      : 50;

  return (
    <div
      style={{
        top: `${style.position_y}%`,
        left: `${centerPct}%`,
        width: `${Math.min(92, cropWidthPct * 0.94)}%`,
      }}
      className="pointer-events-none absolute -translate-x-1/2 -translate-y-1/2 flex justify-center z-20"
    >
      <div
        style={{
          fontFamily: `"${style.font_family}", "Satoshi", sans-serif`,
          fontSize: `${previewPx}px`,
          lineHeight: 1.15,
        }}
        className={`inline-flex flex-wrap items-center justify-center gap-x-2 gap-y-1 text-center font-black tracking-tight max-w-full ${
          isCleanBar
            ? "px-4 py-1.5 rounded-xl bg-black/75 backdrop-blur-sm shadow-xl"
            : ""
        }`}
      >
        {active.words.map((w, idx) => {
          const isCurrent = idx === active.activeIndex;
          const label = style.uppercase ? w.text.toUpperCase() : w.text;
          return (
            <span
              key={`${w.start_secs}-${idx}`}
              style={{
                color: isCurrent ? style.highlight_color : style.text_color,
                textShadow: isCleanBar
                  ? "0 2px 4px rgba(0,0,0,0.8)"
                  : isNeon
                    ? `0 0 14px ${isCurrent ? style.highlight_color : "rgba(0,0,0,0.9)"}, 0 3px 0 #000, -2px -2px 0 #000, 2px -2px 0 #000, -2px 2px 0 #000, 2px 2px 0 #000`
                    : "0 3px 0 #000, -2px -2px 0 #000, 2px -2px 0 #000, -2px 2px 0 #000, 2px 2px 0 #000",
                transform:
                  isCurrent && !isCleanBar ? "scale(1.12)" : "scale(1)",
              }}
              className="inline-block transition-transform duration-100"
            >
              {label}
            </span>
          );
        })}
      </div>
    </div>
  );
}

interface SubtitlePanelProps {
  clipId: string;
  tracks: AudioTrackMeta[];
  words: SubtitleWord[];
  style: SubtitleStyle;
  onChangeWords: (next: SubtitleWord[]) => void;
  onChangeStyle: (next: SubtitleStyle) => void;
  onSeek: (time: number) => void;
  onNotify: (msg: string) => void;
}

export function SubtitlePanel({
  clipId,
  tracks,
  words,
  style,
  onChangeWords,
  onChangeStyle,
  onSeek,
  onNotify,
}: SubtitlePanelProps) {
  const [whisperStatus, setWhisperStatus] = useState<WhisperStatus | null>(null);
  const [selectedStream, setSelectedStream] = useState<number>(() => {
    const mic = tracks.find((t) => t.kind === "mic");
    return mic ? mic.stream_index : 0;
  });
  const [modelTier, setModelTier] = useState<"base" | "small" | "turbo">("turbo");
  const [generating, setGenerating] = useState(false);

  useEffect(() => {
    const mic = tracks.find((t) => t.kind === "mic");
    if (mic) setSelectedStream(mic.stream_index);
  }, [clipId]);

  useEffect(() => {
    api.getWhisperStatus().then(setWhisperStatus).catch(() => {});
  }, []);

  const handleGenerate = async () => {
    setGenerating(true);
    try {
      if (whisperStatus && !whisperStatus.installed) {
        onNotify("Downloading local Whisper model (first time only)...");
      }
      const generated = await api.generateClipSubtitles(
        clipId,
        selectedStream,
        modelTier
      );
      onChangeWords(generated);
      onChangeStyle({ ...style, enabled: true });
      api.getWhisperStatus().then(setWhisperStatus).catch(() => {});
      if (generated.length === 0) {
        onNotify("No speech detected on that audio track");
      } else {
        onNotify(`Generated ${generated.length} synced subtitle words`);
      }
    } catch (e) {
      onNotify(`Subtitle generation failed: ${String(e)}`);
    } finally {
      setGenerating(false);
    }
  };

  const cleanLabel = (raw: string) => {
    const open = raw.indexOf("(");
    if (open > 0) {
      const close = raw.lastIndexOf(")");
      const inner = (
        close > open + 1
          ? raw.slice(open + 1, close)
          : raw.slice(open + 1).replace(/\.{3}$/, "")
      )
        .trim()
        .replace(/^\d+-\s*/, "");
      if (inner) return inner;
    }
    return raw;
  };

  const trackOptions =
    tracks.length > 0
      ? tracks.map((t) => ({
          value: t.stream_index,
          label: cleanLabel(t.label),
          hint: t.kind === "mic" ? "Recommended (cleanest speech)" : undefined,
        }))
      : [{ value: 0, label: "Full Mix" }];

  return (
    <div className="space-y-4">
      <div className="space-y-2.5">
        <div className="flex items-center justify-between">
          <div className="flex items-center gap-2">
            <Captions className="w-4 h-4 text-accent" />
            <h2 className="font-brand-black text-base text-white">
              Auto Subtitles
            </h2>
            <span className="px-1.5 py-0.5 rounded-md bg-amber-500/15 border border-amber-500/35 text-[10px] font-bold uppercase tracking-wide text-amber-300">
              Beta
            </span>
          </div>
          {words.length > 0 && (
            <button
              type="button"
              onClick={() => onChangeWords([])}
              className="text-xs font-medium text-zinc-400 hover:text-rose-400 flex items-center gap-1 transition-colors"
            >
              <Trash2 className="w-3 h-3" /> Clear
            </button>
          )}
        </div>

        <p className="text-xs text-zinc-400 leading-relaxed">
          Experimental local speech-to-text captions. Accuracy can vary with
          background noise, so using your isolated Mic track gives the cleanest
          results.
        </p>

        <div className="space-y-2">
          <div className="grid grid-cols-2 gap-2">
            <Select<number>
              value={selectedStream}
              onChange={setSelectedStream}
              options={trackOptions}
            />
            <Select<"base" | "small" | "turbo">
              value={modelTier}
              onChange={setModelTier}
              options={[
                { value: "base", label: "Fast (Base)", hint: "148 MB · ~2s" },
                {
                  value: "small",
                  label: "Balanced (Small)",
                  hint: "465 MB · sharp",
                },
                {
                  value: "turbo",
                  label: "Turbo (Large-v3)",
                  hint: "547 MB · best for accents & slang",
                },
              ]}
            />
          </div>
          <button
            type="button"
            disabled={generating}
            onClick={handleGenerate}
            className="w-full py-2.5 rounded-xl bg-accent hover:bg-accent-hover text-white text-xs font-semibold flex items-center justify-center gap-2 shadow-md shadow-accent/25 disabled:opacity-60 transition-colors"
          >
            {generating ? (
              <>
                <Loader2 className="w-3.5 h-3.5 animate-spin" />
                {whisperStatus?.installed
                  ? "Transcribing speech..."
                  : "Installing Whisper & transcribing..."}
              </>
            ) : (
              <>
                <Sparkles className="w-3.5 h-3.5" />
                {words.length > 0 ? "Regenerate Subtitles" : "Generate Subtitles"}
              </>
            )}
          </button>
        </div>
      </div>

      {words.length > 0 && (
        <div className="space-y-3.5 pt-2 border-t border-zinc-800/80">
          <div className="flex items-center justify-between">
            <span className="text-xs font-semibold text-zinc-200">
              Show &amp; Burn Subtitles
            </span>
            <ToggleSwitch
              checked={style.enabled}
              onChange={(enabled) => onChangeStyle({ ...style, enabled })}
              ariaLabel="Enable Subtitles"
            />
          </div>

          <div className="grid grid-cols-2 gap-2">
            <div>
              <label className="text-[11px] font-medium text-zinc-400 block mb-1">
                Style
              </label>
              <Select<SubtitleStyle["preset"]>
                value={style.preset}
                onChange={(preset) => onChangeStyle({ ...style, preset })}
                options={[
                  { value: "capcut_pop", label: "CapCut Pop" },
                  { value: "neon_glow", label: "Neon Glow" },
                  { value: "clean_bar", label: "Clean Bar" },
                ]}
              />
            </div>

            <div>
              <label className="text-[11px] font-medium text-zinc-400 block mb-1">
                Font
              </label>
              <Select<string>
                value={style.font_family}
                onChange={(font_family) =>
                  onChangeStyle({ ...style, font_family })
                }
                options={[
                  { value: "Arial Black", label: "Arial Black" },
                  { value: "Impact", label: "Impact" },
                  { value: "Segoe UI Black", label: "Segoe Black" },
                  { value: "Bahnschrift", label: "Bahnschrift" },
                ]}
              />
            </div>
          </div>

          {/* Highlight Color Swatches */}
          <div className="space-y-1.5">
            <div className="flex items-center justify-between text-[11px] text-zinc-400">
              <span>Active Word Color</span>
              <button
                type="button"
                onClick={() =>
                  onChangeStyle({ ...style, uppercase: !style.uppercase })
                }
                className={`px-2 py-0.5 rounded-md border text-[10px] font-semibold transition-colors ${
                  style.uppercase
                    ? "bg-accent/20 border-accent/50 text-accent"
                    : "bg-surface-0 border-zinc-800 text-zinc-400"
                }`}
              >
                ALL CAPS
              </button>
            </div>
            <div className="flex items-center gap-2">
              {HIGHLIGHT_SWATCHES.map((sw) => {
                const active =
                  style.highlight_color.toLowerCase() === sw.hex.toLowerCase();
                return (
                  <button
                    key={sw.hex}
                    type="button"
                    title={sw.label}
                    onClick={() =>
                      onChangeStyle({ ...style, highlight_color: sw.hex })
                    }
                    style={{ backgroundColor: sw.hex }}
                    className={`w-6 h-6 rounded-full border-2 transition-transform ${
                      active
                        ? "border-white scale-110 shadow-md"
                        : "border-zinc-800 hover:scale-105"
                    }`}
                  />
                );
              })}
            </div>
          </div>

          {/* Size & Position Sliders */}
          <div className="space-y-2">
            <div className="flex justify-between text-[11px]">
              <span className="text-zinc-400">Text Size</span>
              <span className="text-zinc-200 font-semibold tabular-nums">
                {style.font_size}px
              </span>
            </div>
            <input
              type="range"
              min={28}
              max={68}
              step={2}
              value={style.font_size}
              onChange={(e) =>
                onChangeStyle({ ...style, font_size: Number(e.target.value) })
              }
              className="w-full clippy-slider"
            />
          </div>

          <div className="space-y-2">
            <div className="flex justify-between text-[11px]">
              <span className="text-zinc-400">Vertical Position</span>
              <span className="text-zinc-200 font-semibold tabular-nums">
                {style.position_y}%
              </span>
            </div>
            <input
              type="range"
              min={15}
              max={90}
              step={1}
              value={style.position_y}
              onChange={(e) =>
                onChangeStyle({ ...style, position_y: Number(e.target.value) })
              }
              className="w-full clippy-slider"
            />
          </div>

          <div className="flex items-center justify-between">
            <span className="text-[11px] text-zinc-400">Words Per Line</span>
            <div className="flex items-center gap-1">
              {[2, 3, 4].map((n) => (
                <button
                  key={n}
                  type="button"
                  onClick={() =>
                    onChangeStyle({ ...style, words_per_line: n })
                  }
                  className={`w-7 h-6 rounded-md text-xs font-semibold border transition-colors ${
                    style.words_per_line === n
                      ? "bg-accent text-white border-accent"
                      : "bg-surface-0 text-zinc-400 border-zinc-800 hover:text-white"
                  }`}
                >
                  {n}
                </button>
              ))}
            </div>
          </div>

          {/* Inline Word Editor */}
          <div className="space-y-1.5">
            <div className="text-[11px] font-medium text-zinc-400">
              Edit Words ({words.length}) · click to jump or fix typos
            </div>
            <div className="max-h-40 overflow-y-auto rounded-xl bg-surface-0/80 border border-zinc-800 p-2 flex flex-wrap gap-1.5">
              {words.map((w, idx) => (
                <div
                  key={`${w.start_secs}-${idx}`}
                  className="group inline-flex items-center rounded-md bg-surface-2/90 border border-zinc-800 focus-within:border-accent"
                >
                  <input
                    type="text"
                    value={w.text}
                    onFocus={() => onSeek(w.start_secs)}
                    onChange={(e) => {
                      const next = [...words];
                      next[idx] = { ...next[idx], text: e.target.value };
                      onChangeWords(next);
                    }}
                    style={{ width: `${Math.max(3, w.text.length + 1.5)}ch` }}
                    className="px-1.5 py-0.5 bg-transparent text-[11px] text-zinc-100 focus:outline-none text-center"
                  />
                  <button
                    type="button"
                    title="Remove word"
                    onClick={() =>
                      onChangeWords(words.filter((_, i) => i !== idx))
                    }
                    className="pr-1 text-zinc-500 hover:text-rose-400 transition-colors"
                  >
                    <X className="w-2.5 h-2.5" />
                  </button>
                </div>
              ))}
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
