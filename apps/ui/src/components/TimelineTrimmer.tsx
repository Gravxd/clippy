import { useEffect, useMemo, useRef, useState } from "react";
import { ZoomIn, ZoomOut } from "lucide-react";
import type { CutRange } from "../types";

interface TimelineTrimmerProps {
  duration: number;
  currentTime: number;
  trimStart: number;
  trimEnd: number;
  cutRanges?: CutRange[];
  filmstripUrl: string | null;
  waveform?: number[];
  bookmarks: number[];
  bookmarkNotes?: string[];
  onSeek: (time: number) => void;
  onChangeTrim: (start: number, end: number) => void;
  onTrimDragStart?: () => void;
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

export function TimelineTrimmer({
  duration,
  currentTime,
  trimStart,
  trimEnd,
  cutRanges = [],
  filmstripUrl,
  waveform = [],
  bookmarks,
  bookmarkNotes,
  onSeek,
  onChangeTrim,
  onTrimDragStart,
}: TimelineTrimmerProps) {
  const scrollRef = useRef<HTMLDivElement | null>(null);
  const barRef = useRef<HTMLDivElement | null>(null);
  const [drag, setDrag] = useState<DragMode>(null);
  const [zoom, setZoom] = useState(1);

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
    const rect = barRef.current?.getBoundingClientRect();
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
    for (let t = 0; t <= safeDur; t += step) {
      out.push(t);
    }
    if (out.length === 0 || safeDur - out[out.length - 1] > step * 0.45) {
      out.push(safeDur);
    }
    return out;
  }, [safeDur, zoom]);

  const startPct = (trimStart / safeDur) * 100;
  const endPct = (trimEnd / safeDur) * 100;
  const playheadPct = Math.max(0, Math.min(100, (currentTime / safeDur) * 100));

  return (
    <div className="select-none space-y-2">
      {/* Scrollable zoom viewport */}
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
        className={`w-full ${
          zoom > 1 ? "overflow-x-auto pb-1.5" : "overflow-x-hidden"
        }`}
      >
        <div
          style={{ width: `${zoom * 100}%` }}
          className="px-2.5 space-y-1.5"
        >
          {/* Time ruler */}
          <div
            onMouseDown={(e) => {
              setDrag("playhead");
              onSeek(clientXToTime(e.clientX));
            }}
            className="relative h-5 cursor-pointer"
          >
            {ticks.map((t) => {
              const pct = (t / safeDur) * 100;
              const isLast = t === safeDur;
              return (
                <div
                  key={t}
                  style={{ left: `${pct}%` }}
                  className={`absolute top-0 flex flex-col items-center ${
                    pct === 0
                      ? "translate-x-0 items-start"
                      : isLast
                        ? "-translate-x-full items-end"
                        : "-translate-x-1/2"
                  }`}
                >
                  <span className="text-[10px] font-medium text-zinc-500 tabular-nums leading-none">
                    {fmtRuler(t)}
                  </span>
                  <span className="w-px h-1.5 bg-zinc-700 mt-1" />
                </div>
              );
            })}
          </div>

          {/* Unified Filmstrip + Audio Waveform clip bar + trim handles */}
          <div
            ref={barRef}
            onMouseDown={(e) => {
              setDrag("playhead");
              onSeek(clientXToTime(e.clientX));
            }}
            className="relative h-[88px] rounded-xl bg-surface-0 border border-zinc-800/90 overflow-visible cursor-pointer"
          >
            {/* Inner clipped filmstrip, audio waveform lane & trim curtains */}
            <div className="absolute inset-0 rounded-xl overflow-hidden flex flex-col">
              {/* Top lane: Video Filmstrip */}
              <div className="relative h-14 w-full shrink-0">
                {filmstripUrl ? (
                  <div
                    className="w-full h-full bg-cover bg-center"
                    style={{
                      backgroundImage: `url("${filmstripUrl}")`,
                      backgroundSize: "100% 100%",
                    }}
                  />
                ) : (
                  <div className="w-full h-full bg-gradient-to-r from-surface-2 via-surface-3/70 to-surface-2 animate-pulse" />
                )}
                <div className="absolute inset-0 bg-black/15 pointer-events-none" />
              </div>

              {/* Bottom lane: Audio Waveform Peaks */}
              <div className="relative flex-1 w-full bg-[#0d0d12] border-t border-zinc-800/80 px-0.5 flex items-center">
                {waveform.length > 0 ? (
                  <div className="w-full h-full flex items-center gap-[1.5px] py-1">
                    {waveform.map((amp, idx) => {
                      const barPct = ((idx + 0.5) / waveform.length) * 100;
                      const inSelection =
                        barPct >= startPct && barPct <= endPct;
                      const passed = barPct <= playheadPct;
                      const heightPct = Math.max(12, Math.round(amp * 100));
                      return (
                        <div
                          key={idx}
                          style={{ height: `${heightPct}%` }}
                          className={`flex-1 rounded-full transition-colors duration-75 ${
                            !inSelection
                              ? "bg-zinc-700/45"
                              : passed
                                ? "bg-violet-300"
                                : "bg-accent/75"
                          }`}
                        />
                      );
                    })}
                  </div>
                ) : (
                  <div className="w-full h-[2px] bg-zinc-800/70 rounded-full mx-2" />
                )}
              </div>

              {/* Trimmed-out left curtain */}
              {startPct > 0 && (
                <div
                  style={{ width: `${startPct}%` }}
                  className="absolute inset-y-0 left-0 bg-black/75 backdrop-blur-[1px] pointer-events-none"
                />
              )}

              {/* Trimmed-out right curtain */}
              {endPct < 100 && (
                <div
                  style={{ width: `${100 - endPct}%` }}
                  className="absolute inset-y-0 right-0 bg-black/75 backdrop-blur-[1px] pointer-events-none"
                />
              )}

              {/* Middle cut sections */}
              {cutRanges.map((c, idx) => {
                const l = (c.start / safeDur) * 100;
                const w = ((c.end - c.start) / safeDur) * 100;
                return (
                  <div
                    key={`cut-${idx}`}
                    style={{
                      left: `${l}%`,
                      width: `${w}%`,
                      backgroundImage:
                        "repeating-linear-gradient(135deg, rgba(136,19,55,0.65), rgba(136,19,55,0.65) 5px, rgba(244,63,94,0.3) 5px, rgba(244,63,94,0.3) 10px)",
                    }}
                    className="absolute inset-y-0 pointer-events-none"
                  />
                );
              })}

              {/* Interactive clickable bookmark pins */}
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
                    title={`${bookmarkNotes?.[i] ? `${bookmarkNotes[i]} · ` : ""}Jump to bookmark at ${fmtPrecise(bm)}`}
                    className="absolute top-[50px] -translate-x-1/2 z-20 w-2.5 h-2.5 rounded-full bg-amber-400 hover:scale-125 ring-2 ring-black/75 transition-transform"
                  />
                );
              })}
            </div>

            {/* Active selection frame (top & bottom accent rail) */}
            <div
              style={{
                left: `${startPct}%`,
                width: `${Math.max(0, endPct - startPct)}%`,
              }}
              className="absolute inset-y-0 border-y-[3px] border-accent pointer-events-none rounded-sm shadow-[0_0_20px_rgba(124,92,255,0.18)]"
            />

            {/* Left Trim Handle */}
            <div
              style={{ left: `${startPct}%` }}
              onMouseDown={(e) => {
                e.stopPropagation();
                onTrimDragStart?.();
                setDrag("start");
              }}
              title="Drag to adjust clip start"
              className="group absolute -top-[2px] -bottom-[2px] -translate-x-1/2 z-20 w-4 flex items-center justify-center cursor-ew-resize"
            >
              <div
                className={`w-3.5 h-full rounded-l-lg bg-accent flex items-center justify-center shadow-lg transition-transform ${
                  drag === "start"
                    ? "scale-x-110 bg-violet-400"
                    : "group-hover:bg-violet-400"
                }`}
              >
                <div className="w-[2px] h-5 rounded-full bg-white/90" />
              </div>
              {drag === "start" && (
                <div className="absolute -top-8 left-1/2 -translate-x-1/2 px-2 py-0.5 rounded-md bg-accent text-white text-[11px] font-semibold tabular-nums whitespace-nowrap shadow-lg">
                  {fmtPrecise(trimStart)}
                </div>
              )}
            </div>

            {/* Right Trim Handle */}
            <div
              style={{ left: `${endPct}%` }}
              onMouseDown={(e) => {
                e.stopPropagation();
                onTrimDragStart?.();
                setDrag("end");
              }}
              title="Drag to adjust clip end"
              className="group absolute -top-[2px] -bottom-[2px] -translate-x-1/2 z-20 w-4 flex items-center justify-center cursor-ew-resize"
            >
              <div
                className={`w-3.5 h-full rounded-r-lg bg-accent flex items-center justify-center shadow-lg transition-transform ${
                  drag === "end"
                    ? "scale-x-110 bg-violet-400"
                    : "group-hover:bg-violet-400"
                }`}
              >
                <div className="w-[2px] h-5 rounded-full bg-white/90" />
              </div>
              {drag === "end" && (
                <div className="absolute -top-8 left-1/2 -translate-x-1/2 px-2 py-0.5 rounded-md bg-accent text-white text-[11px] font-semibold tabular-nums whitespace-nowrap shadow-lg">
                  {fmtPrecise(trimEnd)}
                </div>
              )}
            </div>

            {/* Playhead Scrubber Needle */}
            <div
              style={{ left: `${playheadPct}%` }}
              onMouseDown={(e) => {
                e.stopPropagation();
                setDrag("playhead");
              }}
              className="absolute -top-2 -bottom-1 -translate-x-1/2 z-30 w-3 flex flex-col items-center cursor-ew-resize"
            >
              <div className="w-3 h-3 rounded-full bg-white shadow-md shadow-black/70 ring-2 ring-accent/80 shrink-0" />
              <div className="w-[2px] flex-1 bg-white shadow-[0_0_6px_rgba(0,0,0,0.8)]" />
            </div>
          </div>
        </div>
      </div>

      {/* Footer: Bounds + Zoom controls */}
      <div className="flex items-center justify-between gap-3 text-[11px] text-zinc-500 pt-0.5">
        <span>
          In{" "}
          <strong className="text-zinc-300 tabular-nums">
            {fmtPrecise(trimStart)}
          </strong>{" "}
          · Out{" "}
          <strong className="text-zinc-300 tabular-nums">
            {fmtPrecise(trimEnd)}
          </strong>
        </span>

        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={() => applyZoom(zoom - 0.5)}
            disabled={zoom <= 1}
            title="Zoom out timeline"
            className="p-1 rounded-md bg-surface-2 hover:bg-surface-3 border border-zinc-800 text-zinc-300 disabled:opacity-40 transition-colors"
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
            title="Zoom timeline (or Ctrl + Scroll)"
            className="w-24 clippy-slider"
          />
          <button
            type="button"
            onClick={() => applyZoom(zoom + 0.5)}
            disabled={zoom >= 8}
            title="Zoom in timeline"
            className="p-1 rounded-md bg-surface-2 hover:bg-surface-3 border border-zinc-800 text-zinc-300 disabled:opacity-40 transition-colors"
          >
            <ZoomIn className="w-3.5 h-3.5" />
          </button>
          <button
            type="button"
            onClick={() => applyZoom(1)}
            disabled={zoom === 1}
            title="Reset zoom to fit"
            className="w-10 text-center tabular-nums font-semibold text-zinc-300 hover:text-white disabled:text-zinc-500 transition-colors"
          >
            {zoom.toFixed(zoom % 1 === 0 ? 0 : 1)}x
          </button>
        </div>
      </div>
    </div>
  );
}
