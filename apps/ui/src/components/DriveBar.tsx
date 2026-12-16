import { HardDrive, Check } from "lucide-react";
import type { DriveInfo } from "../types";
import { formatBytes } from "../api";

interface DriveBarProps {
  drive: DriveInfo;
  selected?: boolean;
  clippyBytesOnDrive?: number;
  onSelect?: (drive: DriveInfo) => void;
}

export function DriveBar({
  drive,
  selected = false,
  clippyBytesOnDrive = 0,
  onSelect,
}: DriveBarProps) {
  const usedPct = Math.min(100, Math.max(0, drive.used_percent));
  const clippyPct =
    drive.total_bytes > 0
      ? Math.min(usedPct, (clippyBytesOnDrive / drive.total_bytes) * 100)
      : 0;
  const otherUsedPct = Math.max(0, usedPct - clippyPct);

  const barColor =
    usedPct > 90
      ? "bg-rose-500"
      : usedPct > 75
        ? "bg-amber-400"
        : "bg-zinc-500";

  return (
    <button
      type="button"
      onClick={() => onSelect?.(drive)}
      className={`w-full text-left rounded-xl p-3.5 border transition-all ${
        selected
          ? "bg-accent-soft border-accent shadow-[0_0_0_1px_rgba(124,92,255,0.4)]"
          : "bg-surface-2/80 border-zinc-800 hover:border-zinc-700 hover:bg-surface-2"
      }`}
    >
      <div className="flex items-center justify-between gap-3 mb-2">
        <div className="flex items-center gap-2.5 min-w-0">
          <div
            className={`w-8 h-8 rounded-lg flex items-center justify-center shrink-0 ${
              selected
                ? "bg-accent text-white"
                : "bg-surface-3 text-zinc-400"
            }`}
          >
            <HardDrive className="w-4 h-4" />
          </div>
          <div className="min-w-0">
            <div className="flex items-center gap-2">
              <span className="font-bold text-sm text-zinc-100">
                {drive.letter}
              </span>
              <span className="text-xs text-zinc-400 truncate">
                {drive.label}
              </span>
              <span className="text-[10px] uppercase tracking-wider px-1.5 py-0.5 rounded bg-surface-3 text-zinc-400">
                {drive.drive_type}
              </span>
            </div>
            <div className="text-xs text-zinc-400 mt-0.5">
              <span className="text-emerald-400 font-semibold">
                {formatBytes(drive.free_bytes)} free
              </span>{" "}
              of {formatBytes(drive.total_bytes)}
            </div>
          </div>
        </div>

        <div className="flex items-center gap-2 shrink-0">
          <span className="text-xs font-semibold tabular-nums text-zinc-300">
            {usedPct.toFixed(0)}% used
          </span>
          {selected && (
            <span className="w-5 h-5 rounded-full bg-accent text-white flex items-center justify-center">
              <Check className="w-3.5 h-3.5" />
            </span>
          )}
        </div>
      </div>

      {/* Capacity bar */}
      <div className="h-2.5 w-full rounded-full bg-surface-0 overflow-hidden flex border border-zinc-800/80">
        <div
          className={`${barColor} h-full transition-all duration-300`}
          style={{ width: `${otherUsedPct}%` }}
          title={`Other files: ${formatBytes(Math.max(0, drive.used_bytes - clippyBytesOnDrive))}`}
        />
        {clippyPct > 0.1 && (
          <div
            className="bg-accent h-full transition-all duration-300"
            style={{ width: `${clippyPct}%` }}
            title={`Clippy clips: ${formatBytes(clippyBytesOnDrive)}`}
          />
        )}
      </div>

      {clippyBytesOnDrive > 0 && (
        <div className="flex items-center gap-3 mt-1.5 text-[11px] text-zinc-400">
          <span className="flex items-center gap-1">
            <span className="w-2 h-2 rounded-full bg-accent inline-block" />
            Clippy: {formatBytes(clippyBytesOnDrive)}
          </span>
          <span className="flex items-center gap-1">
            <span className="w-2 h-2 rounded-full bg-emerald-400 inline-block" />
            Available: {formatBytes(drive.free_bytes)}
          </span>
        </div>
      )}
    </button>
  );
}
