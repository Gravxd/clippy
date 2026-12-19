export type SafeZonePlatform = "none" | "tiktok" | "shorts" | "reels" | "threads";

interface SafeZoneOverlayProps {
  platform: SafeZonePlatform;
}

export function SafeZoneOverlay({ platform }: SafeZoneOverlayProps) {
  if (platform === "none") return null;

  const isVertical = platform === "tiktok" || platform === "shorts" || platform === "reels";
  const labelMap: Record<Exclude<SafeZonePlatform, "none">, string> = {
    tiktok: "TikTok UI Safe Zone",
    shorts: "YouTube Shorts Safe Zone",
    reels: "Instagram Reels Safe Zone",
    threads: "Threads / Feed Safe Zone",
  };

  return (
    <div className="pointer-events-none absolute inset-0 z-20 select-none overflow-hidden">
      {/* Top platform chrome */}
      <div
        className="absolute top-0 inset-x-0 bg-rose-500/10 border-b border-dashed border-rose-400/50 flex items-center justify-center"
        style={{ height: isVertical ? "11%" : "8%" }}
      >
        <span className="text-[9px] font-semibold uppercase tracking-wider text-rose-300/80 bg-black/50 px-1.5 py-0.5 rounded">
          {labelMap[platform]} · Top UI
        </span>
      </div>

      {/* Right-hand engagement buttons on TikTok / Shorts / Reels */}
      {isVertical && (
        <div
          className="absolute right-0 bg-rose-500/10 border-l border-dashed border-rose-400/50 flex flex-col items-center justify-end gap-2.5 pb-4"
          style={{
            top: "42%",
            bottom: "20%",
            width: platform === "tiktok" ? "17%" : "15%",
          }}
        >
          <span className="w-5 h-5 rounded-full border border-rose-300/50 bg-rose-500/15" />
          <span className="w-5 h-5 rounded-full border border-rose-300/50 bg-rose-500/15" />
          <span className="w-5 h-5 rounded-full border border-rose-300/50 bg-rose-500/15" />
        </div>
      )}

      {/* Bottom caption / account / scrubber bar */}
      <div
        className="absolute bottom-0 inset-x-0 bg-rose-500/10 border-t border-dashed border-rose-400/50 flex items-start justify-start p-2"
        style={{ height: platform === "tiktok" ? "21%" : isVertical ? "19%" : "11%" }}
      >
        <span className="text-[9px] font-medium text-rose-300/80 bg-black/50 px-1.5 py-0.5 rounded">
          Keep subtitles &amp; HUD above this line
        </span>
      </div>
    </div>
  );
}
