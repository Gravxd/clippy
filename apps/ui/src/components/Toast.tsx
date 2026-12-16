import { Check } from "lucide-react";

interface ToastProps {
  message: string | null;
  visible: boolean;
}

export function Toast({ message, visible }: ToastProps) {
  return (
    <div
      className={`pointer-events-none fixed bottom-6 left-1/2 -translate-x-1/2 z-[90] transition-all duration-300 ease-out ${
        visible
          ? "opacity-100 translate-y-0 scale-100"
          : "opacity-0 translate-y-2 scale-95"
      }`}
    >
      <div className="flex items-center gap-2.5 px-4 py-2.5 rounded-full bg-[#18181f]/95 backdrop-blur-xl border border-zinc-700/70 shadow-2xl shadow-black/60 text-xs font-medium text-zinc-100">
        <span className="w-4 h-4 rounded-full bg-accent/20 text-accent flex items-center justify-center shrink-0">
          <Check className="w-3 h-3" />
        </span>
        <span>{message ?? ""}</span>
      </div>
    </div>
  );
}
