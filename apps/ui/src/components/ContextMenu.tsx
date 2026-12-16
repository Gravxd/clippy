import { useEffect, useRef } from "react";
import type { LucideIcon } from "lucide-react";

export type ContextMenuTone = "default" | "edit" | "export" | "star" | "danger";

export type ContextMenuEntry =
  | { kind: "separator" }
  | {
      kind: "command";
      label: string;
      icon: LucideIcon;
      tone?: ContextMenuTone;
      shortcut?: string;
      bold?: boolean;
      danger?: boolean;
      run: () => void;
    };

interface ContextMenuProps {
  x: number;
  y: number;
  items: ContextMenuEntry[];
  onClose: () => void;
}

function toneClass(tone: ContextMenuTone | undefined, danger?: boolean): string {
  if (danger || tone === "danger") return "text-rose-400";
  switch (tone) {
    case "edit":
      return "text-accent";
    case "export":
      return "text-sky-400";
    case "star":
      return "text-amber-400";
    default:
      return "text-zinc-400";
  }
}

export function ContextMenu({ x, y, items, onClose }: ContextMenuProps) {
  const ref = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const onDown = (e: MouseEvent) => {
      if (!ref.current?.contains(e.target as Node)) onClose();
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("mousedown", onDown, true);
    window.addEventListener("keydown", onKey);
    window.addEventListener("blur", onClose);
    return () => {
      window.removeEventListener("mousedown", onDown, true);
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("blur", onClose);
    };
  }, [onClose]);

  useEffect(() => {
    const node = ref.current;
    if (!node) return;
    const rect = node.getBoundingClientRect();
    if (rect.right > window.innerWidth - 8) {
      node.style.left = `${Math.max(8, window.innerWidth - rect.width - 8)}px`;
    }
    if (rect.bottom > window.innerHeight - 8) {
      node.style.top = `${Math.max(8, window.innerHeight - rect.height - 8)}px`;
    }
  }, [x, y]);

  return (
    <div
      ref={ref}
      style={{ left: x, top: y }}
      className="animate-menu-pop fixed z-[100] min-w-[216px] rounded-xl bg-[#16161b]/95 backdrop-blur-xl border border-zinc-700/70 shadow-2xl shadow-black/70 p-1.5 select-none"
    >
      {items.map((entry, idx) => {
        if (entry.kind === "separator") {
          return (
            <div
              key={`sep-${idx}`}
              className="my-1.5 h-px bg-zinc-800/90 mx-1.5"
            />
          );
        }
        const Icon = entry.icon;
        return (
          <button
            key={entry.label}
            type="button"
            onClick={() => {
              entry.run();
              onClose();
            }}
            className={`w-full flex items-center justify-between gap-4 px-2.5 py-2 rounded-lg text-xs transition-colors ${
              entry.danger
                ? "text-rose-400 hover:bg-rose-500/15 hover:text-rose-300"
                : "text-zinc-200 hover:bg-white/[0.07] hover:text-white"
            } ${entry.bold ? "font-semibold" : "font-medium"}`}
          >
            <span className="flex items-center gap-2.5">
              <Icon
                className={`w-3.5 h-3.5 shrink-0 ${toneClass(entry.tone, entry.danger)}`}
              />
              <span>{entry.label}</span>
            </span>
            {entry.shortcut && (
              <span className="text-[11px] text-zinc-500 font-normal">
                {entry.shortcut}
              </span>
            )}
          </button>
        );
      })}
    </div>
  );
}
