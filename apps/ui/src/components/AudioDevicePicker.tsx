import { Headphones, Mic, Volume2 } from "lucide-react";
import type { AudioDevice } from "../types";
import { ToggleSwitch } from "./ToggleSwitch";

interface AudioDevicePickerProps {
  title: string;
  subtitle: string;
  kind: "output" | "input";
  devices: AudioDevice[];
  selectedIds: string[];
  deviceGains: Record<string, number>;
  onChangeSelected: (nextIds: string[]) => void;
  onChangeGain: (deviceId: string, gain: number) => void;
}

export function AudioDevicePicker({
  title,
  subtitle,
  kind,
  devices,
  selectedIds,
  deviceGains,
  onChangeSelected,
  onChangeGain,
}: AudioDevicePickerProps) {
  const Icon = kind === "output" ? Headphones : Mic;

  const toggle = (id: string, nextChecked: boolean) => {
    if (nextChecked) {
      if (!selectedIds.includes(id)) onChangeSelected([...selectedIds, id]);
    } else {
      onChangeSelected(selectedIds.filter((x) => x !== id));
    }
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

      <div className="space-y-2 max-h-60 overflow-y-auto pr-1">
        {devices.length === 0 ? (
          <div className="text-xs text-zinc-500 py-3 text-center">
            No {kind} devices detected
          </div>
        ) : (
          devices.map((dev) => {
            const enabled = selectedIds.includes(dev.id);
            const gain = deviceGains[dev.id] ?? 1.0;
            const pct = Math.round(gain * 100);

            return (
              <div
                key={dev.id}
                onClick={() => toggle(dev.id, !enabled)}
                className={`rounded-xl border px-3.5 py-2.5 cursor-pointer transition-all ${
                  enabled
                    ? "bg-accent-soft/70 border-accent/50"
                    : "bg-surface-0/70 border-zinc-800/80 hover:border-zinc-700"
                }`}
              >
                <div className="flex items-center justify-between gap-3">
                  <div className="min-w-0 flex items-center gap-2">
                    <span
                      className={`text-xs font-medium truncate ${
                        enabled ? "text-white" : "text-zinc-300"
                      }`}
                    >
                      {dev.name}
                    </span>
                    {dev.is_default && (
                      <span className="text-[10px] font-medium px-1.5 py-0.5 rounded bg-surface-2 text-zinc-400 shrink-0">
                        Default
                      </span>
                    )}
                  </div>
                  <ToggleSwitch
                    checked={enabled}
                    onChange={(next) => toggle(dev.id, next)}
                    ariaLabel={`Toggle ${dev.name}`}
                  />
                </div>

                {enabled && (
                  <div
                    onClick={(e) => e.stopPropagation()}
                    className="mt-2.5 pt-2.5 border-t border-white/[0.06] flex items-center gap-3"
                  >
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
                )}
              </div>
            );
          })
        )}
      </div>
    </div>
  );
}
