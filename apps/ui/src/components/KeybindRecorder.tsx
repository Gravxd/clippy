import { useEffect, useState } from "react";
import { Keyboard, X } from "lucide-react";

interface KeybindRecorderProps {
  label: string;
  description?: string;
  value: string;
  allowClear?: boolean;
  onChange: (next: string) => void;
}

function formatKeyEvent(e: KeyboardEvent): string | null {
  const ignoreOnly = ["Control", "Shift", "Alt", "Meta"];
  if (ignoreOnly.includes(e.key)) return null;

  const parts: string[] = [];
  if (e.ctrlKey) parts.push("Ctrl");
  if (e.altKey) parts.push("Alt");
  if (e.shiftKey) parts.push("Shift");

  let key = e.key;
  if (key === " ") key = "Space";
  else if (key === "`" || key === "~") key = "Backquote";
  else if (key.length === 1) key = key.toUpperCase();
  else if (/^F\d{1,2}$/i.test(key)) key = key.toUpperCase();

  parts.push(key);
  return parts.join("+");
}

export function KeybindRecorder({
  label,
  description,
  value,
  allowClear = true,
  onChange,
}: KeybindRecorderProps) {
  const [recording, setRecording] = useState(false);

  useEffect(() => {
    if (!recording) return;
    const onKeyDown = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      if (e.key === "Escape") {
        setRecording(false);
        return;
      }
      if (
        allowClear &&
        (e.key === "Backspace" || e.key === "Delete") &&
        !e.ctrlKey &&
        !e.altKey &&
        !e.shiftKey
      ) {
        onChange("");
        setRecording(false);
        return;
      }
      const formatted = formatKeyEvent(e);
      if (formatted) {
        onChange(formatted);
        setRecording(false);
      }
    };
    window.addEventListener("keydown", onKeyDown, true);
    return () => window.removeEventListener("keydown", onKeyDown, true);
  }, [recording, allowClear, onChange]);

  const hasValue = value.trim().length > 0;

  return (
    <div className="flex items-center justify-between gap-4 rounded-2xl bg-surface-1 border border-zinc-800/90 px-4 py-3.5">
      <div>
        <div className="text-sm font-semibold text-zinc-100">{label}</div>
        {description && (
          <div className="text-xs text-zinc-400 mt-0.5">{description}</div>
        )}
      </div>

      <div className="flex items-center gap-2 shrink-0">
        <button
          type="button"
          onClick={() => setRecording((r) => !r)}
          className={`min-w-[144px] px-3.5 py-2 rounded-xl text-xs font-semibold flex items-center justify-center gap-2 border transition-all ${
            recording
              ? "bg-accent text-white border-accent animate-pulse shadow-sm shadow-accent/30"
              : hasValue
                ? "bg-surface-0 text-zinc-100 border-zinc-700 hover:border-accent"
                : "bg-surface-0/70 text-zinc-500 border-zinc-800 hover:border-zinc-700 hover:text-zinc-300"
          }`}
        >
          <Keyboard className="w-3.5 h-3.5" />
          {recording ? "Press a key..." : hasValue ? value : "Not set"}
        </button>

        {allowClear && hasValue && !recording && (
          <button
            type="button"
            onClick={() => onChange("")}
            title="Clear keybind"
            className="p-2 rounded-xl bg-surface-2 hover:bg-rose-500/15 border border-zinc-800 hover:border-rose-500/40 text-zinc-400 hover:text-rose-400 transition-colors"
          >
            <X className="w-3.5 h-3.5" />
          </button>
        )}
      </div>
    </div>
  );
}
