import { AlertCircle, Check } from "lucide-react";

interface ToastProps {
  message: string | null;
  visible: boolean;
  isError?: boolean;
}

export function Toast({ message, visible, isError = false }: ToastProps) {
  return (
    <div
      role={isError ? "alert" : "status"}
      aria-live={isError ? "assertive" : "polite"}
      aria-atomic="true"
      className={`pointer-events-none fixed bottom-6 left-1/2 -translate-x-1/2 z-[90] transition-all duration-300 ease-out ${
        visible
          ? "opacity-100 translate-y-0 scale-100"
          : "opacity-0 translate-y-2 scale-95"
      }`}
    >
      <div
        className={`flex items-center gap-2.5 px-4 py-2.5 rounded-full bg-[#18181f]/95 backdrop-blur-xl border shadow-2xl shadow-black/60 text-xs font-medium text-zinc-100 ${
          isError ? "border-rose-500/50" : "border-white/[0.12]"
        }`}
      >
        <span
          className={`w-4 h-4 rounded-full flex items-center justify-center shrink-0 ${
            isError
              ? "bg-rose-500/20 text-rose-400"
              : "bg-accent/20 text-accent"
          }`}
        >
          {isError ? (
            <AlertCircle className="w-3 h-3" />
          ) : (
            <Check className="w-3 h-3" />
          )}
        </span>
        <span>{message ?? ""}</span>
      </div>
    </div>
  );
}
