import { useEffect } from "react";
import { ArrowRight, Sparkles, Star, X } from "lucide-react";
import { CHANGELOG, compareVersions, type ChangeKind } from "../changelog";
import { api } from "../api";
import { ClippyLogo } from "./ClippyLogo";

interface ChangelogModalProps {
  open: boolean;
  currentVersion: string;
  previousVersion: string | null;
  onClose: () => void;
}

function kindBadge(kind: ChangeKind) {
  switch (kind) {
    case "added":
      return {
        label: "Added",
        cls: "bg-emerald-500/15 text-emerald-300 border-emerald-500/35",
      };
    case "improved":
      return {
        label: "Improved",
        cls: "bg-sky-500/15 text-sky-300 border-sky-500/35",
      };
    case "fixed":
      return {
        label: "Fixed",
        cls: "bg-amber-500/15 text-amber-300 border-amber-500/35",
      };
  }
}

export function ChangelogModal({
  open,
  currentVersion,
  previousVersion,
  onClose,
}: ChangelogModalProps) {
  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [open, onClose]);

  if (!open) return null;

  const relevantReleases = previousVersion
    ? CHANGELOG.filter(
        (r) =>
          compareVersions(r.version, previousVersion) > 0 &&
          compareVersions(r.version, currentVersion) <= 0
      )
    : CHANGELOG.slice(0, 2);

  const releases =
    relevantReleases.length > 0 ? relevantReleases : CHANGELOG.slice(0, 1);

  return (
    <div
      onClick={onClose}
      className="fixed inset-0 z-50 bg-black/75 backdrop-blur-sm flex items-center justify-center p-4"
    >
      <div
        onClick={(e) => e.stopPropagation()}
        className="w-full max-w-xl max-h-[82vh] rounded-2xl bg-surface-1 border border-zinc-800 shadow-2xl flex flex-col overflow-hidden"
      >
        {/* Header */}
        <div className="px-6 py-5 border-b border-zinc-800/90 flex items-start justify-between gap-4 bg-gradient-to-r from-accent/[0.10] via-transparent to-transparent">
          <div className="flex items-center gap-3.5">
            <ClippyLogo size={38} className="shrink-0" />
            <div>
              <div className="flex items-center gap-2 flex-wrap">
                <h2 className="font-brand-black text-xl text-white leading-none">
                  What&apos;s New in Clippy
                </h2>
                {previousVersion && previousVersion !== currentVersion ? (
                  <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full bg-accent/15 border border-accent/35 text-[11px] font-semibold text-accent tabular-nums">
                    v{previousVersion}
                    <ArrowRight className="w-2.5 h-2.5" />
                    v{currentVersion}
                  </span>
                ) : (
                  <span className="px-2 py-0.5 rounded-full bg-accent/15 border border-accent/35 text-[11px] font-semibold text-accent tabular-nums">
                    v{currentVersion}
                  </span>
                )}
              </div>
              <p className="text-xs text-zinc-400 mt-1 flex items-center gap-1.5">
                <Sparkles className="w-3 h-3 text-accent" />
                Here&apos;s what changed in your update.
              </p>
            </div>
          </div>

          <button
            type="button"
            onClick={onClose}
            aria-label="Close What's New"
            className="p-1.5 rounded-lg text-zinc-400 hover:text-white hover:bg-surface-2 transition-colors"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        {/* Scrollable diff entries */}
        <div className="flex-1 overflow-y-auto px-6 py-5 space-y-6">
          {releases.map((rel) => (
            <div key={rel.version} className="space-y-3">
              <div className="flex items-center justify-between gap-2">
                <div className="text-sm font-bold text-white">
                  {rel.headline}
                </div>
                <span className="text-[11px] font-semibold text-zinc-400 tabular-nums shrink-0">
                  v{rel.version}
                </span>
              </div>

              <ul className="space-y-2.5">
                {rel.changes.map((item, idx) => {
                  const badge = kindBadge(item.kind);
                  return (
                    <li
                      key={idx}
                      className="flex items-start gap-2.5 text-xs text-zinc-300 leading-relaxed"
                    >
                      <span
                        className={`mt-0.5 px-1.5 py-0.5 rounded-md border text-[10px] font-bold uppercase tracking-wide shrink-0 w-16 text-center ${badge.cls}`}
                      >
                        {badge.label}
                      </span>
                      <span>{item.text}</span>
                    </li>
                  );
                })}
              </ul>
            </div>
          ))}
        </div>

        {/* Footer */}
        <div className="px-6 py-3.5 border-t border-zinc-800/90 bg-surface-0/40 flex items-center justify-between gap-3">
          <button
            type="button"
            onClick={() =>
              api.openExternalUrl("https://github.com/Gravxd/clippy").catch(() => {})
            }
            className="text-xs font-medium text-zinc-400 hover:text-amber-300 flex items-center gap-1.5 transition-colors"
          >
            <Star className="w-3.5 h-3.5 text-amber-400" />
            Enjoying Clippy? Star on GitHub
          </button>
          <button
            type="button"
            onClick={onClose}
            className="px-5 py-2 rounded-xl bg-accent hover:bg-accent-hover text-xs font-semibold text-white shadow-sm shadow-accent/25 transition-colors"
          >
            Got it
          </button>
        </div>
      </div>
    </div>
  );
}
