import { useMemo, useState } from "react";
import { ChevronDown, ChevronUp, Headphones, Mic, Search, Volume2 } from "lucide-react";
import type { AudioDevice } from "../types";
import { ToggleSwitch } from "./ToggleSwitch";

interface AudioDevicePickerProps {
  title: string;
  subtitle: string;
  kind: "output" | "input";
  devices: AudioDevice[];
  selectedIds: string[];
  deviceGains: Record<string, number>;
  levels?: Record<string, number>;
  onChangeSelected: (nextIds: string[]) => void;
  onChangeGain: (deviceId: string, gain: number) => void;
}

export function splitDeviceLabel(raw: string): {
  primary: string;
  secondary: string | null;
} {
  const trimmed = raw.trim();
  const open = trimmed.indexOf("(");
  const close = trimmed.lastIndexOf(")");
  if (open > 0 && close > open + 1) {
    const prefix = trimmed.slice(0, open).trim();
    const inner = trimmed.slice(open + 1, close).trim();
    const lowerPrefix = prefix.toLowerCase();
    const generic = [
      "headphones",
      "headset earphone",
      "headset microphone",
      "speakers",
      "microphone",
      "line",
      "line in",
    ].includes(lowerPrefix);
    if (generic) {
      const cleaned = inner.replace(/^\d+-\s*/, "");
      return { primary: cleaned || inner, secondary: prefix };
    }
    return {
      primary: prefix,
      secondary: inner.replace(/High Definition Audio/i, "HD Audio"),
    };
  }
  return { primary: trimmed, secondary: null };
}

export function AudioDevicePicker({
  title,
  subtitle,
  kind,
  devices,
  selectedIds,
  deviceGains,
  levels,
  onChangeSelected,
  onChangeGain,
}: AudioDevicePickerProps) {
  const Icon = kind === "output" ? Headphones : Mic;
  const [query, setQuery] = useState("");
  const [showAllInactive, setShowAllInactive] = useState(false);

  const toggle = (id: string, nextChecked: boolean) => {
    if (nextChecked) {
      if (!selectedIds.includes(id)) onChangeSelected([...selectedIds, id]);
    } else {
      onChangeSelected(selectedIds.filter((x) => x !== id));
    }
  };

  const { activeDevices, inactiveDevices } = useMemo(() => {
    const q = query.trim().toLowerCase();
    const filtered = q
      ? devices.filter((d) => d.name.toLowerCase().includes(q))
      : devices;
    const active: AudioDevice[] = [];
    const inactive: AudioDevice[] = [];
    for (const d of filtered) {
      if (selectedIds.includes(d.id)) {
        active.push(d);
      } else {
        inactive.push(d);
      }
    }
    return { activeDevices: active, inactiveDevices: inactive };
  }, [devices, selectedIds, query]);

  // Auto-collapse extra inactive devices when a user has many virtual audio channels (e.g. Elgato Wave Link)
  const shouldCollapseInactive =
    !query.trim() &&
    activeDevices.length > 0 &&
    inactiveDevices.length > 3 &&
    !showAllInactive;
  const visibleInactive = shouldCollapseInactive
    ? inactiveDevices.slice(0, 2)
    : inactiveDevices;
  const hiddenCount = inactiveDevices.length - visibleInactive.length;

  const renderDeviceRow = (dev: AudioDevice, enabled: boolean) => {
    const gain = deviceGains[dev.id] ?? 1.0;
    const pct = Math.round(gain * 100);
    const { primary, secondary } = splitDeviceLabel(dev.name);
    const rawLevel = levels?.[dev.id] ?? 0;
    // Slight perceptual boost so normal speech / quiet game sound registers clearly
    const levelPct = Math.min(100, Math.round(Math.pow(Math.min(1, rawLevel), 0.65) * 100));
    const meterColor =
      levelPct > 86
        ? "bg-rose-400"
        : levelPct > 65
          ? "bg-amber-400"
          : "bg-emerald-400";

    return (
      <div
        key={dev.id}
        onClick={() => toggle(dev.id, !enabled)}
        className={`rounded-xl border px-3.5 py-2.5 cursor-pointer transition-all ${
          enabled
            ? "bg-accent/[0.08] border-accent/35"
            : "bg-surface-0/70 border-zinc-800/80 hover:border-zinc-700"
        }`}
      >
        <div className="flex items-center justify-between gap-3">
          <div className="min-w-0 flex items-center gap-2">
            <div className="min-w-0">
              <div className="flex items-center gap-1.5 min-w-0">
                <span
                  title={dev.name}
                  className={`text-xs font-medium truncate ${
                    enabled ? "text-white" : "text-zinc-300"
                  }`}
                >
                  {primary}
                </span>
                {dev.is_default && (
                  <span className="text-[10px] font-medium px-1.5 py-0.5 rounded bg-surface-2 text-zinc-400 shrink-0">
                    Default
                  </span>
                )}
              </div>
              {secondary && (
                <div className="text-[10px] text-zinc-500 truncate leading-tight mt-0.5">
                  {secondary}
                </div>
              )}
            </div>
          </div>

          <div className="flex items-center gap-2.5 shrink-0">
            {levels && !enabled && levelPct > 4 && (
              <div
                className="w-10 h-1.5 rounded-full bg-zinc-800 overflow-hidden"
                title="Live audio activity"
              >
                <div
                  className="h-full bg-emerald-400/80 transition-[width] duration-75"
                  style={{ width: `${levelPct}%` }}
                />
              </div>
            )}
            <ToggleSwitch
              checked={enabled}
              onChange={(next) => toggle(dev.id, next)}
              ariaLabel={`Toggle ${dev.name}`}
            />
          </div>
        </div>

        {enabled && (
          <div
            onClick={(e) => e.stopPropagation()}
            className="mt-2.5 pt-2.5 border-t border-white/[0.06] space-y-2"
          >
            <div className="flex items-center gap-3">
              <Volume2 className="w-3.5 h-3.5 text-zinc-400 shrink-0" />
              <input
                type="range"
                min={0}
                max={2}
                step={0.05}
                value={gain}
                onChange={(e) =>
                  onChangeGain(dev.id, parseFloat(e.target.value))
                }
                className="flex-1 clippy-slider"
              />
              <span className="text-[11px] font-semibold text-zinc-300 tabular-nums w-9 text-right">
                {pct}%
              </span>
            </div>

            {levels && (
              <div className="flex items-center gap-2">
                <span className="text-[10px] font-medium text-zinc-500 w-8 shrink-0">
                  Level
                </span>
                <div className="flex-1 h-1.5 rounded-full bg-zinc-900 border border-zinc-800/80 overflow-hidden">
                  <div
                    className={`h-full rounded-full ${meterColor} transition-[width] duration-75`}
                    style={{ width: `${levelPct}%` }}
                  />
                </div>
              </div>
            )}
          </div>
        )}
      </div>
    );
  };

  return (
    <div className="rounded-2xl bg-surface-1 border border-zinc-800/90 p-4 space-y-3">
      <div className="flex items-center justify-between gap-2">
        <div className="flex items-center gap-2.5">
          <div className="w-8 h-8 rounded-xl bg-accent-soft text-accent flex items-center justify-center shrink-0">
            <Icon className="w-4 h-4" />
          </div>
          <div>
            <div className="text-sm font-semibold text-zinc-100">{title}</div>
            <div className="text-xs text-zinc-400">{subtitle}</div>
          </div>
        </div>
        <span className="px-2.5 py-1 rounded-full bg-surface-2 border border-zinc-800 text-[11px] font-semibold text-zinc-300 shrink-0">
          {selectedIds.length === 0
            ? "Windows Default"
            : `${selectedIds.length} active`}
        </span>
      </div>

      {devices.length > 5 && (
        <div className="relative">
          <Search className="w-3.5 h-3.5 text-zinc-500 absolute left-3 top-1/2 -translate-y-1/2" />
          <input
            type="text"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder={`Filter ${devices.length} ${kind} devices...`}
            className="w-full bg-surface-0 border border-zinc-800 rounded-xl pl-8 pr-3 py-1.5 text-xs text-zinc-100 placeholder:text-zinc-500 focus:outline-none focus:border-accent"
          />
        </div>
      )}

      <div className="space-y-2 max-h-72 overflow-y-auto pr-1">
        {devices.length === 0 ? (
          <div className="text-xs text-zinc-500 py-3 text-center">
            No {kind} devices detected
          </div>
        ) : activeDevices.length === 0 && visibleInactive.length === 0 ? (
          <div className="text-xs text-zinc-500 py-3 text-center">
            No devices match &ldquo;{query}&rdquo;
          </div>
        ) : (
          <>
            {activeDevices.map((d) => renderDeviceRow(d, true))}
            {visibleInactive.map((d) => renderDeviceRow(d, false))}
            {hiddenCount > 0 && (
              <button
                type="button"
                onClick={() => setShowAllInactive(true)}
                className="w-full py-2 rounded-xl bg-surface-0/60 hover:bg-surface-2 border border-dashed border-zinc-800 text-[11px] font-semibold text-zinc-400 hover:text-zinc-200 flex items-center justify-center gap-1.5 transition-colors"
              >
                <ChevronDown className="w-3.5 h-3.5" />
                Show {hiddenCount} more {kind} {hiddenCount === 1 ? "device" : "devices"}
              </button>
            )}
            {showAllInactive && !query.trim() && activeDevices.length > 0 && inactiveDevices.length > 3 && (
              <button
                type="button"
                onClick={() => setShowAllInactive(false)}
                className="w-full py-1.5 rounded-xl text-[11px] font-medium text-zinc-500 hover:text-zinc-300 flex items-center justify-center gap-1 transition-colors"
              >
                <ChevronUp className="w-3.5 h-3.5" />
                Hide inactive devices
              </button>
            )}
          </>
        )}
      </div>
    </div>
  );
}
