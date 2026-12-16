import { useEffect, useRef, useState, type RefObject } from "react";
import { Plus, Shield, Trash2, X } from "lucide-react";
import type { PrivacyBox, PrivacyBoxStyle } from "../types";

interface VideoRect {
  left: number;
  top: number;
  width: number;
  height: number;
}

function measureRenderedVideoRect(
  container: HTMLDivElement | null,
  video: HTMLVideoElement | null,
  fallbackW: number,
  fallbackH: number
): VideoRect | null {
  if (!container || !video) return null;
  const cRect = container.getBoundingClientRect();
  const vRect = video.getBoundingClientRect();
  if (cRect.width < 10 || cRect.height < 10 || vRect.width < 10 || vRect.height < 10) {
    return null;
  }

  const natW = video.videoWidth || fallbackW || 16;
  const natH = video.videoHeight || fallbackH || 9;
  const natAspect = natW / natH;
  const elAspect = vRect.width / vRect.height;

  let drawW = vRect.width;
  let drawH = vRect.height;
  if (elAspect > natAspect) {
    drawW = vRect.height * natAspect;
  } else {
    drawH = vRect.width / natAspect;
  }

  const left = vRect.left - cRect.left + (vRect.width - drawW) / 2;
  const top = vRect.top - cRect.top + (vRect.height - drawH) / 2;
  return { left, top, width: drawW, height: drawH };
}

interface PrivacyBoxOverlayProps {
  containerRef: RefObject<HTMLDivElement | null>;
  videoRef: RefObject<HTMLVideoElement | null>;
  clipWidth: number;
  clipHeight: number;
  boxes: PrivacyBox[];
  onStartDrag: () => void;
  onChangeBoxes: (next: PrivacyBox[]) => void;
}

export function PrivacyBoxOverlay({
  containerRef,
  videoRef,
  clipWidth,
  clipHeight,
  boxes,
  onStartDrag,
  onChangeBoxes,
}: PrivacyBoxOverlayProps) {
  const [rect, setRect] = useState<VideoRect | null>(null);
  const [activeId, setActiveId] = useState<string | null>(null);
  const dragRef = useRef<{
    id: string;
    mode: "move" | "resize";
    startClientX: number;
    startClientY: number;
    orig: PrivacyBox;
  } | null>(null);

  useEffect(() => {
    const update = () => {
      setRect(
        measureRenderedVideoRect(
          containerRef.current,
          videoRef.current,
          clipWidth,
          clipHeight
        )
      );
    };
    update();
    const ro = new ResizeObserver(update);
    if (containerRef.current) ro.observe(containerRef.current);
    if (videoRef.current) ro.observe(videoRef.current);
    const vid = videoRef.current;
    vid?.addEventListener("loadedmetadata", update);
    window.addEventListener("resize", update);
    document.addEventListener("fullscreenchange", update);
    return () => {
      ro.disconnect();
      vid?.removeEventListener("loadedmetadata", update);
      window.removeEventListener("resize", update);
      document.removeEventListener("fullscreenchange", update);
    };
  }, [containerRef, videoRef, clipWidth, clipHeight, boxes.length]);

  if (boxes.length === 0 || !rect) return null;

  const updateBox = (id: string, patch: Partial<PrivacyBox>) => {
    onChangeBoxes(boxes.map((b) => (b.id === id ? { ...b, ...patch } : b)));
  };

  const removeBox = (id: string) => {
    onStartDrag();
    onChangeBoxes(boxes.filter((b) => b.id !== id));
  };

  const beginPointer = (
    e: React.PointerEvent,
    box: PrivacyBox,
    mode: "move" | "resize"
  ) => {
    e.preventDefault();
    e.stopPropagation();
    onStartDrag();
    setActiveId(box.id);
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    dragRef.current = {
      id: box.id,
      mode,
      startClientX: e.clientX,
      startClientY: e.clientY,
      orig: { ...box },
    };
  };

  const handlePointerMove = (e: React.PointerEvent) => {
    const d = dragRef.current;
    if (!d || !rect) return;
    e.stopPropagation();
    const dx = (e.clientX - d.startClientX) / rect.width;
    const dy = (e.clientY - d.startClientY) / rect.height;

    if (d.mode === "move") {
      const nx = Math.max(0, Math.min(1 - d.orig.w, d.orig.x + dx));
      const ny = Math.max(0, Math.min(1 - d.orig.h, d.orig.y + dy));
      updateBox(d.id, {
        x: Number(nx.toFixed(4)),
        y: Number(ny.toFixed(4)),
      });
    } else {
      const nw = Math.max(0.04, Math.min(1 - d.orig.x, d.orig.w + dx));
      const nh = Math.max(0.04, Math.min(1 - d.orig.y, d.orig.h + dy));
      updateBox(d.id, {
        w: Number(nw.toFixed(4)),
        h: Number(nh.toFixed(4)),
      });
    }
  };

  const endPointer = (e: React.PointerEvent) => {
    if (!dragRef.current) return;
    e.stopPropagation();
    dragRef.current = null;
    try {
      (e.currentTarget as HTMLElement).releasePointerCapture(e.pointerId);
    } catch {
      // ignore if already released
    }
  };

  return (
    <div
      className="pointer-events-none absolute z-20"
      style={{
        left: rect.left,
        top: rect.top,
        width: rect.width,
        height: rect.height,
      }}
    >
      {boxes.map((box, index) => {
        const isActive = activeId === box.id;
        return (
          <div
            key={box.id}
            onClick={(e) => {
              e.stopPropagation();
              setActiveId(box.id);
            }}
            onDoubleClick={(e) => e.stopPropagation()}
            onPointerDown={(e) => beginPointer(e, box, "move")}
            onPointerMove={handlePointerMove}
            onPointerUp={endPointer}
            onPointerCancel={endPointer}
            style={{
              left: `${box.x * 100}%`,
              top: `${box.y * 100}%`,
              width: `${box.w * 100}%`,
              height: `${box.h * 100}%`,
            }}
            className={`pointer-events-auto absolute group/pbox select-none cursor-move rounded-md border transition-colors ${
              box.style === "solid"
                ? "bg-[#09090b]"
                : "bg-zinc-950/65 backdrop-blur-2xl"
            } ${
              isActive
                ? "border-accent shadow-[0_0_0_1px_rgba(139,92,246,0.5)]"
                : "border-white/35 hover:border-accent/80"
            }`}
          >
            {box.style === "frosted" && (
              <div
                className="absolute inset-0 rounded-md opacity-25 pointer-events-none"
                style={{
                  backgroundImage:
                    "repeating-linear-gradient(45deg, rgba(255,255,255,0.12) 0px, rgba(255,255,255,0.12) 4px, transparent 4px, transparent 10px)",
                }}
              />
            )}

            {/* Floating mini toolbar */}
            <div
              onPointerDown={(e) => e.stopPropagation()}
              className="absolute -top-7 left-0 flex items-center gap-1 px-1.5 py-0.5 rounded-lg bg-[#0d0d12]/95 border border-zinc-700/90 shadow-lg opacity-0 group-hover/pbox:opacity-100 focus-within:opacity-100 transition-opacity whitespace-nowrap"
            >
              <span className="text-[10px] font-semibold text-zinc-400 px-1">
                #{index + 1}
              </span>
              <button
                type="button"
                onClick={(e) => {
                  e.stopPropagation();
                  onStartDrag();
                  updateBox(box.id, {
                    style: box.style === "frosted" ? "solid" : "frosted",
                  });
                }}
                className="px-1.5 py-0.5 rounded text-[10px] font-semibold bg-surface-2 hover:bg-surface-3 text-zinc-200 transition-colors"
                title="Switch between Irreversible Frosted Mosaic and Solid Blackout"
              >
                {box.style === "frosted" ? "Frosted" : "Solid"}
              </button>
              <button
                type="button"
                onClick={(e) => {
                  e.stopPropagation();
                  removeBox(box.id);
                }}
                className="p-0.5 rounded text-zinc-400 hover:text-rose-400 transition-colors"
                title="Remove privacy box"
              >
                <X className="w-3 h-3" />
              </button>
            </div>

            {/* Bottom-right resize handle */}
            <div
              onPointerDown={(e) => beginPointer(e, box, "resize")}
              onPointerMove={handlePointerMove}
              onPointerUp={endPointer}
              onPointerCancel={endPointer}
              title="Drag to resize"
              className="absolute -right-1.5 -bottom-1.5 w-3.5 h-3.5 rounded-sm bg-accent border border-white/80 cursor-nwse-resize shadow-md hover:scale-110 transition-transform"
            />
          </div>
        );
      })}
    </div>
  );
}

interface PrivacyPanelProps {
  boxes: PrivacyBox[];
  onAddBox: () => void;
  onChangeStyle: (id: string, style: PrivacyBoxStyle) => void;
  onRemoveBox: (id: string) => void;
  onClearAll: () => void;
}

export function PrivacyPanel({
  boxes,
  onAddBox,
  onChangeStyle,
  onRemoveBox,
  onClearAll,
}: PrivacyPanelProps) {
  return (
    <div className="space-y-3">
      <div className="flex items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <Shield className="w-4 h-4 text-accent" />
          <h2 className="font-brand-black text-sm text-white">Privacy Redaction</h2>
          {boxes.length > 0 && (
            <span className="text-[10px] font-semibold px-1.5 py-0.5 rounded bg-accent/15 text-accent tabular-nums">
              {boxes.length}
            </span>
          )}
        </div>
        {boxes.length > 0 && (
          <button
            type="button"
            onClick={onClearAll}
            className="text-[11px] font-medium text-zinc-400 hover:text-rose-400 transition-colors"
          >
            Clear all
          </button>
        )}
      </div>

      <p className="text-[11px] text-zinc-400 leading-relaxed">
        Hide chat windows, usernames, IPs, or notifications before sharing. Drag boxes directly on the video preview and resize from the corner.
      </p>

      <button
        type="button"
        onClick={onAddBox}
        className="w-full py-2.5 px-3 rounded-xl bg-accent/15 hover:bg-accent/25 border border-accent/40 text-xs font-semibold text-white flex items-center justify-center gap-2 transition-colors"
      >
        <Plus className="w-3.5 h-3.5 text-accent" />
        Add Privacy Box
      </button>

      {boxes.length > 0 && (
        <div className="space-y-2">
          {boxes.map((box, idx) => (
            <div
              key={box.id}
              className="rounded-xl p-2.5 bg-surface-2/80 border border-zinc-800 flex items-center justify-between gap-2"
            >
              <div className="min-w-0">
                <div className="text-xs font-semibold text-zinc-100">
                  Redaction #{idx + 1}
                </div>
                <div className="text-[10px] text-zinc-500 tabular-nums">
                  {Math.round(box.w * 100)}% × {Math.round(box.h * 100)}% area
                </div>
              </div>
              <div className="flex items-center gap-1.5 shrink-0">
                <div className="inline-flex rounded-lg bg-surface-0 border border-zinc-800 p-0.5">
                  {(["frosted", "solid"] as const).map((style) => (
                    <button
                      key={style}
                      type="button"
                      onClick={() => onChangeStyle(box.id, style)}
                      className={`px-2 py-0.5 rounded-md text-[10px] font-semibold capitalize transition-colors ${
                        box.style === style
                          ? "bg-accent text-white"
                          : "text-zinc-400 hover:text-zinc-200"
                      }`}
                    >
                      {style}
                    </button>
                  ))}
                </div>
                <button
                  type="button"
                  onClick={() => onRemoveBox(box.id)}
                  title="Remove privacy box"
                  className="p-1.5 rounded-lg bg-surface-0 hover:bg-rose-500/15 border border-zinc-800 hover:border-rose-500/40 text-zinc-400 hover:text-rose-400 transition-colors"
                >
                  <Trash2 className="w-3 h-3" />
                </button>
              </div>
            </div>
          ))}
        </div>
      )}

      <div className="rounded-xl px-3 py-2.5 bg-emerald-500/[0.06] border border-emerald-500/20 text-[11px] text-zinc-300 leading-relaxed">
        <strong className="text-emerald-300 font-semibold">Irreversible on export:</strong>{" "}
        Frosted mode destroys pixel detail before blurring and Solid mode replaces pixels completely, permanently burned into exported MP4 frames so it cannot be reversed or AI-deblurred.
      </div>
    </div>
  );
}
