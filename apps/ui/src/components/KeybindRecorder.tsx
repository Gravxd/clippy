import { useEffect, useRef, useState } from "react";
import { Keyboard, X } from "lucide-react";
import { api } from "../api";

interface KeybindRecorderProps {
  label: string;
  description?: string;
  value: string;
  allowClear?: boolean;
  onChange: (next: string) => void;
}

const MODIFIER_KEYS = new Set(["Control", "Shift", "Alt", "Meta", "OS", "AltGraph"]);

const DISPLAY_KEY_MAP: Record<string, string> = {
  NumpadMultiply: "Numpad *",
  NumpadAdd: "Numpad +",
  NumpadSubtract: "Numpad -",
  NumpadDecimal: "Numpad .",
  NumpadDivide: "Numpad /",
  "*": "Numpad *",
  Backquote: "`",
  IntlBackslash: "\\",
  Oem8: "OEM8",
  Menu: "Menu",
  PrintScreen: "PrtSc",
  ScrollLock: "Scroll Lock",
  ArrowUp: "Up",
  ArrowDown: "Down",
  ArrowLeft: "Left",
  ArrowRight: "Right",
};

export function formatKeybindLabel(spec: string): string {
  const trimmed = spec.trim();
  if (!trimmed) return "";
  if (trimmed === "+") return "Numpad +";
  const normalized = trimmed.replace(/\+\+$/, "+NumpadAdd").replace(/Numpad\s*\+/gi, "NumpadAdd");
  return normalized
    .split("+")
    .map((part) => {
      const p = part.trim();
      return DISPLAY_KEY_MAP[p] ?? p;
    })
    .filter(Boolean)
    .join(" + ");
}

function normalizeKey(e: KeyboardEvent): string {
  // Prefer physical key code for letters, digits, numpad & function keys so Shift/Alt
  // combinations never record shifted symbols.
  if (/^Key([A-Z])$/.test(e.code)) return e.code.slice(3);
  if (/^Digit([0-9])$/.test(e.code)) return e.code.slice(5);
  if (/^Numpad([0-9])$/.test(e.code)) return e.code;
  if (/^F([1-9]|1[0-9]|2[0-4])$/.test(e.code)) return e.code;

  const codeMap: Record<string, string> = {
    NumpadMultiply: "NumpadMultiply",
    NumpadAdd: "NumpadAdd",
    NumpadSubtract: "NumpadSubtract",
    NumpadDecimal: "NumpadDecimal",
    NumpadDivide: "NumpadDivide",
    NumpadEnter: "Enter",
    Space: "Space",
    Backquote: "Backquote",
    Minus: "-",
    Equal: "=",
    BracketLeft: "[",
    BracketRight: "]",
    Backslash: "\\",
    IntlBackslash: "IntlBackslash",
    Semicolon: ";",
    Quote: "'",
    Comma: ",",
    Period: ".",
    Slash: "/",
    PrintScreen: "PrintScreen",
    ScrollLock: "ScrollLock",
    CapsLock: "CapsLock",
    NumLock: "NumLock",
    ArrowUp: "ArrowUp",
    ArrowDown: "ArrowDown",
    ArrowLeft: "ArrowLeft",
    ArrowRight: "ArrowRight",
    Insert: "Insert",
    Delete: "Delete",
    Home: "Home",
    End: "End",
    PageUp: "PageUp",
    PageDown: "PageDown",
    Pause: "Pause",
    Tab: "Tab",
    Enter: "Enter",
    Backspace: "Backspace",
  };
  if (codeMap[e.code]) return codeMap[e.code];

  const key = e.key;
  if (key === " ") return "Space";
  if (key === "`" || key === "~") return "Backquote";
  if (key.length === 1) return key.toUpperCase();
  if (/^F\d{1,2}$/i.test(key)) return key.toUpperCase();
  return key;
}

function formatKeyEvent(e: KeyboardEvent, winHeld: boolean): string | null {
  if (
    MODIFIER_KEYS.has(e.key) ||
    e.code === "MetaLeft" ||
    e.code === "MetaRight"
  ) {
    return null;
  }

  const hasWin =
    winHeld ||
    e.metaKey ||
    e.getModifierState("Meta") ||
    e.getModifierState("OS");

  const parts: string[] = [];
  if (hasWin) parts.push("Win");
  if (e.ctrlKey) parts.push("Ctrl");
  if (e.altKey) parts.push("Alt");
  if (e.shiftKey) parts.push("Shift");

  parts.push(normalizeKey(e));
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
  const winHeldRef = useRef(false);
  const buttonRef = useRef<HTMLButtonElement>(null);
  const onChangeRef = useRef(onChange);
  onChangeRef.current = onChange;

  useEffect(() => {
    if (!recording) {
      winHeldRef.current = false;
      return;
    }

    let cancelled = false;
    let usingNativeCapture = true;

    // Capture directly via Win32 Raw Input so keys owned by overlays/Windows (F12, Alt+F10,
    // PrintScreen, F8) and every 100%/ISO/Numpad/F13-F24 key match the daemon 1-to-1.
    api
      .captureNextKeybind(allowClear)
      .then((captured) => {
        if (cancelled) return;
        if (captured !== null) {
          onChangeRef.current(captured);
        }
        setRecording(false);
      })
      .catch(() => {
        usingNativeCapture = false;
      });

    const onKeyDown = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();

      if (e.key === "Escape") {
        winHeldRef.current = false;
        setRecording(false);
        return;
      }

      if (usingNativeCapture) return;

      if (
        e.key === "Meta" ||
        e.key === "OS" ||
        e.code === "MetaLeft" ||
        e.code === "MetaRight"
      ) {
        winHeldRef.current = true;
        return;
      }

      if (
        allowClear &&
        e.key === "Backspace" &&
        !e.ctrlKey &&
        !e.altKey &&
        !e.shiftKey &&
        !e.metaKey &&
        !winHeldRef.current
      ) {
        onChangeRef.current("");
        winHeldRef.current = false;
        setRecording(false);
        return;
      }

      const formatted = formatKeyEvent(e, winHeldRef.current);
      if (formatted) {
        onChangeRef.current(formatted);
        winHeldRef.current = false;
        setRecording(false);
      }
    };

    const onKeyUp = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();

      if (usingNativeCapture) return;

      if (
        e.key === "Meta" ||
        e.key === "OS" ||
        e.code === "MetaLeft" ||
        e.code === "MetaRight"
      ) {
        winHeldRef.current = false;
        return;
      }
      // Chromium/WebView2 on Windows only fires keyup (never keydown) for PrintScreen.
      if (e.code === "PrintScreen" || e.key === "PrintScreen") {
        const formatted = formatKeyEvent(e, winHeldRef.current);
        if (formatted) {
          onChangeRef.current(formatted);
          winHeldRef.current = false;
          setRecording(false);
        }
      }
    };

    const onMouseDown = (e: MouseEvent) => {
      const hasModifier =
        winHeldRef.current || e.metaKey || e.ctrlKey || e.altKey || e.shiftKey;

      // Plain left click outside the recorder button cancels recording cleanly.
      if (e.button === 0 && !hasModifier) {
        if (buttonRef.current && !buttonRef.current.contains(e.target as Node)) {
          setRecording(false);
        }
        return;
      }
      if (e.button === 2 && !hasModifier) {
        return;
      }

      e.preventDefault();
      e.stopPropagation();

      if (usingNativeCapture) return;

      const mouseMap: Record<number, string> = {
        0: "Mouse1",
        1: "Mouse3",
        2: "Mouse2",
        3: "Mouse4",
        4: "Mouse5",
      };
      const mouseLabel = mouseMap[e.button];
      if (!mouseLabel) return;
      const parts: string[] = [];
      if (winHeldRef.current || e.metaKey) parts.push("Win");
      if (e.ctrlKey) parts.push("Ctrl");
      if (e.altKey) parts.push("Alt");
      if (e.shiftKey) parts.push("Shift");
      parts.push(mouseLabel);
      onChangeRef.current(parts.join("+"));
      winHeldRef.current = false;
      setRecording(false);
    };

    const suppressAux = (e: MouseEvent) => {
      if (e.button === 1 || e.button === 3 || e.button === 4) {
        e.preventDefault();
        e.stopPropagation();
      }
    };

    const suppressContext = (e: MouseEvent) => {
      if (winHeldRef.current || e.metaKey || e.ctrlKey || e.altKey || e.shiftKey) {
        e.preventDefault();
        e.stopPropagation();
      }
    };

    window.addEventListener("keydown", onKeyDown, true);
    window.addEventListener("keyup", onKeyUp, true);
    window.addEventListener("mousedown", onMouseDown, true);
    window.addEventListener("mouseup", suppressAux, true);
    window.addEventListener("auxclick", suppressAux, true);
    window.addEventListener("contextmenu", suppressContext, true);
    return () => {
      cancelled = true;
      api.cancelKeybindCapture().catch(() => {});
      window.removeEventListener("keydown", onKeyDown, true);
      window.removeEventListener("keyup", onKeyUp, true);
      window.removeEventListener("mousedown", onMouseDown, true);
      window.removeEventListener("mouseup", suppressAux, true);
      window.removeEventListener("auxclick", suppressAux, true);
      window.removeEventListener("contextmenu", suppressContext, true);
    };
  }, [recording, allowClear]);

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
          ref={buttonRef}
          type="button"
          title={
            recording
              ? allowClear
                ? "Press any key or mouse button (Esc to cancel, Backspace to clear)"
                : "Press any key or mouse button (Esc to cancel)"
              : "Click to change keybind"
          }
          onClick={(e) => {
            if (e.ctrlKey || e.altKey || e.shiftKey || e.metaKey) return;
            e.currentTarget.blur();
            setRecording((r) => !r);
          }}
          className={`min-w-[144px] px-3.5 py-2 rounded-xl text-xs font-semibold flex items-center justify-center gap-2 border transition-all ${
            recording
              ? "bg-accent text-white border-accent animate-pulse shadow-sm shadow-accent/30"
              : hasValue
                ? "bg-surface-0 text-zinc-100 border-zinc-700 hover:border-accent"
                : "bg-surface-0/70 text-zinc-500 border-zinc-800 hover:border-zinc-700 hover:text-zinc-300"
          }`}
        >
          <Keyboard className="w-3.5 h-3.5" />
          {recording
            ? "Press key or mouse..."
            : hasValue
              ? formatKeybindLabel(value)
              : "Not set"}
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
