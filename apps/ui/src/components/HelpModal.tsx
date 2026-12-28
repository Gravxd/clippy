import { useEffect, useState } from "react";
import {
  ArrowRight,
  Bug,
  Check,
  ChevronDown,
  Copy,
  ExternalLink,
  FileText,
  HelpCircle,
  Lightbulb,
  Loader2,
  Star,
  X,
} from "lucide-react";
import { api } from "../api";
import type { SettingsSection } from "./SettingsView";

interface HelpModalProps {
  open: boolean;
  appVersion: string;
  onClose: () => void;
  onNotify: (msg: string) => void;
  onOpenSettings?: (section: SettingsSection, tab?: string) => void;
}

const GITHUB_ISSUES_URL = "https://github.com/Gravxd/clippy/issues";
const GITHUB_SUGGESTION_URL =
  "https://github.com/Gravxd/clippy/issues/new?template=suggestion.yml";
const GITHUB_BUG_URL =
  "https://github.com/Gravxd/clippy/issues/new?template=bug_report.yml";
const GITHUB_REPO_URL = "https://github.com/Gravxd/clippy";

const TROUBLESHOOTING_FAQ: {
  id: string;
  q: string;
  a: string;
  actionLabel: string;
  section: SettingsSection;
  tab?: string;
}[] = [
  {
    id: "black-screen",
    q: "Black screen, frozen game while tabbed out, or not capturing",
    a: "Use Borderless Windowed in-game, and turn off 'Pause Game on Focus Loss' (e.g. in FiveM / GTA V Graphics settings) so your game keeps rendering while tabbed out. You can also switch the capture target in the top bar to Whole Screen.",
    actionLabel: "Open Capture Settings",
    section: "capture",
    tab: "behavior",
  },
  {
    id: "missing-audio",
    q: "Missing mic or Discord audio in clips",
    a: "Confirm your headset and microphone are checked and show live green bars when speaking. Enable Isolate Discord if you want a separate voice slider.",
    actionLabel: "Open Audio Settings",
    section: "audio",
    tab: "devices",
  },
  {
    id: "hotkey",
    q: "Save Clip hotkey doesn't trigger in-game",
    a: "Make sure a Save Clip key (like F12) is bound and the top bar says Clipping. If your game runs as Administrator, try running Clippy as Administrator too.",
    actionLabel: "Open Keybinds",
    section: "hotkeys",
    tab: "shortcuts",
  },
];

export function HelpModal({
  open,
  appVersion,
  onClose,
  onNotify,
  onOpenSettings,
}: HelpModalProps) {
  const [openFaq, setOpenFaq] = useState<string | null>(null);
  const [copyingDebug, setCopyingDebug] = useState(false);
  const [copiedDebug, setCopiedDebug] = useState(false);

  useEffect(() => {
    if (!open) {
      setCopiedDebug(false);
      return;
    }
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        onClose();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [open, onClose]);

  if (!open) return null;

  const openLink = (url: string) => {
    api.openExternalUrl(url).catch(() => {
      onNotify("Could not open browser link");
    });
  };

  const handleCopyDebugInfo = async () => {
    if (copyingDebug) return;
    setCopyingDebug(true);
    try {
      const info = await api.getDebugInfo();
      await navigator.clipboard.writeText(info);
      setCopiedDebug(true);
      onNotify("Debug info copied to clipboard");
      window.setTimeout(() => setCopiedDebug(false), 2500);
    } catch {
      onNotify("Could not copy debug info");
    } finally {
      setCopyingDebug(false);
    }
  };

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-label="Help and Feedback"
      onClick={onClose}
      className="fixed inset-0 z-50 bg-black/70 backdrop-blur-sm flex items-center justify-center p-4"
    >
      <div
        onClick={(e) => e.stopPropagation()}
        className="animate-panel-in w-full max-w-lg rounded-xl bg-surface-2 border border-white/[0.08] shadow-2xl shadow-black/60 overflow-hidden flex flex-col max-h-[88vh]"
      >
        <div className="px-5 py-4 border-b border-white/[0.06] flex items-center justify-between shrink-0">
          <div className="flex items-center gap-2.5">
            <div className="w-8 h-8 rounded-lg bg-surface-1 text-zinc-200 flex items-center justify-center">
              <HelpCircle className="w-4 h-4" />
            </div>
            <div>
              <h3 className="font-brand-black text-base text-white">
                Help &amp; Feedback
              </h3>
              <p className="text-[11px] text-zinc-400">
                Quick troubleshooting, feature requests, and bug reports.
              </p>
            </div>
          </div>
          <button
            type="button"
            aria-label="Close Help modal"
            onClick={onClose}
            className="p-1.5 rounded-lg text-zinc-400 hover:text-white hover:bg-surface-3 transition-colors"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="p-4 space-y-3 overflow-y-auto">
          {/* Quick Troubleshooting FAQ */}
          <div className="space-y-1.5">
            <div className="px-1 text-[10px] font-semibold uppercase tracking-wider text-zinc-400">
              Quick Fixes
            </div>
            <div className="rounded-xl bg-surface-1 border border-white/[0.06] divide-y divide-white/[0.06] overflow-hidden">
              {TROUBLESHOOTING_FAQ.map((item) => {
                const expanded = openFaq === item.id;
                return (
                  <div key={item.id}>
                    <button
                      type="button"
                      aria-expanded={expanded}
                      onClick={() => setOpenFaq(expanded ? null : item.id)}
                      className="w-full px-3.5 py-2.5 flex items-center justify-between gap-2 text-left hover:bg-white/[0.03] transition-colors"
                    >
                      <span className="text-xs font-semibold text-zinc-100">
                        {item.q}
                      </span>
                      <ChevronDown
                        className={`w-3.5 h-3.5 text-zinc-400 shrink-0 transition-transform ${
                          expanded ? "rotate-180 text-white" : ""
                        }`}
                      />
                    </button>
                    {expanded && (
                      <div className="px-3.5 pb-3 space-y-2">
                        <p className="text-[11px] text-zinc-300 leading-relaxed">
                          {item.a}
                        </p>
                        {onOpenSettings && (
                          <button
                            type="button"
                            onClick={() => {
                              onClose();
                              onOpenSettings(item.section, item.tab);
                            }}
                            className="inline-flex items-center gap-1 text-[11px] font-semibold text-accent hover:text-violet-300 transition-colors"
                          >
                            {item.actionLabel}
                            <ArrowRight className="w-3 h-3" />
                          </button>
                        )}
                      </div>
                    )}
                  </div>
                );
              })}
            </div>
          </div>

          {/* GitHub Links */}
          <div className="space-y-2">
            <div className="px-1 text-[10px] font-semibold uppercase tracking-wider text-zinc-400">
              Community &amp; GitHub
            </div>
            <button
              type="button"
              onClick={() => openLink(GITHUB_SUGGESTION_URL)}
              className="w-full text-left p-3 rounded-xl bg-surface-1 hover:bg-surface-3/60 border border-white/[0.06] hover:border-accent/45 flex items-center justify-between gap-3 group transition-colors"
            >
              <div className="flex items-start gap-3">
                <div className="w-8 h-8 rounded-lg bg-accent/15 text-accent flex items-center justify-center shrink-0 mt-0.5">
                  <Lightbulb className="w-4 h-4" />
                </div>
                <div>
                  <div className="text-xs font-semibold text-white">
                    Request a Feature or Share an Idea
                  </div>
                  <div className="text-[11px] text-zinc-400 mt-0.5">
                    Suggest new tools, capture options, or quality-of-life tweaks.
                  </div>
                </div>
              </div>
              <ExternalLink className="w-3.5 h-3.5 text-zinc-400 group-hover:text-accent shrink-0 transition-colors" />
            </button>

            <button
              type="button"
              onClick={() => openLink(GITHUB_BUG_URL)}
              className="w-full text-left p-3 rounded-xl bg-surface-1 hover:bg-surface-3/60 border border-white/[0.06] hover:border-rose-500/40 flex items-center justify-between gap-3 group transition-colors"
            >
              <div className="flex items-start gap-3">
                <div className="w-8 h-8 rounded-lg bg-rose-500/15 text-rose-400 flex items-center justify-center shrink-0 mt-0.5">
                  <Bug className="w-4 h-4" />
                </div>
                <div>
                  <div className="text-xs font-semibold text-white">
                    Report a Bug
                  </div>
                  <div className="text-[11px] text-zinc-400 mt-0.5">
                    Something broken or acting strange? Let us know so we can fix it.
                  </div>
                </div>
              </div>
              <ExternalLink className="w-3.5 h-3.5 text-zinc-400 group-hover:text-rose-400 shrink-0 transition-colors" />
            </button>

            <button
              type="button"
              onClick={() => openLink(GITHUB_ISSUES_URL)}
              className="w-full text-left p-3 rounded-xl bg-surface-1 hover:bg-surface-3/60 border border-white/[0.06] hover:border-white/[0.15] flex items-center justify-between gap-3 group transition-colors"
            >
              <div className="flex items-start gap-3">
                <div className="w-8 h-8 rounded-lg bg-sky-500/15 text-sky-400 flex items-center justify-center shrink-0 mt-0.5">
                  <ExternalLink className="w-4 h-4" />
                </div>
                <div>
                  <div className="text-xs font-semibold text-white">
                    Browse &amp; Upvote Issues
                  </div>
                  <div className="text-[11px] text-zinc-400 mt-0.5">
                    View open suggestions on GitHub and react with 👍 to vote.
                  </div>
                </div>
              </div>
              <ExternalLink className="w-3.5 h-3.5 text-zinc-400 group-hover:text-sky-400 shrink-0 transition-colors" />
            </button>
          </div>

          {/* Copy Debug Info */}
          <div className="space-y-1.5">
            <div className="px-1 text-[10px] font-semibold uppercase tracking-wider text-zinc-400">
              Diagnostics
            </div>
            <button
              type="button"
              disabled={copyingDebug}
              onClick={handleCopyDebugInfo}
              className="w-full text-left p-3 rounded-xl bg-surface-1 hover:bg-surface-3/60 border border-white/[0.06] hover:border-emerald-500/40 flex items-center justify-between gap-3 group transition-colors disabled:opacity-60"
            >
              <div className="flex items-start gap-3">
                <div
                  className={`w-8 h-8 rounded-lg flex items-center justify-center shrink-0 mt-0.5 transition-colors ${
                    copiedDebug
                      ? "bg-emerald-500/20 text-emerald-300"
                      : "bg-surface-2 text-zinc-200 group-hover:text-emerald-300"
                  }`}
                >
                  {copyingDebug ? (
                    <Loader2 className="w-4 h-4 animate-spin" />
                  ) : copiedDebug ? (
                    <Check className="w-4 h-4" />
                  ) : (
                    <Copy className="w-4 h-4" />
                  )}
                </div>
                <div>
                  <div className="text-xs font-semibold text-white">
                    {copiedDebug ? "Debug Info Copied!" : "Copy Debug Info"}
                  </div>
                  <div className="text-[11px] text-zinc-400 mt-0.5 leading-relaxed">
                    Copies your Clippy version, Windows build, CPU, GPU, RAM, encoder, and
                    capture settings to paste into a bug report. No usernames, file paths, or
                    personal info included.
                  </div>
                </div>
              </div>
              <span className="text-[11px] font-semibold text-zinc-300 group-hover:text-emerald-300 shrink-0">
                {copiedDebug ? "Copied" : "Copy"}
              </span>
            </button>
          </div>
        </div>

        <div className="px-4 py-3 border-t border-white/[0.06] bg-surface-0/40 flex items-center justify-between gap-2 text-[11px] shrink-0">
          <button
            type="button"
            onClick={() => {
              api
                .openLogsFolder()
                .then(() => onNotify("Opened Clippy logs folder"))
                .catch(() => onNotify("Could not open logs folder"));
            }}
            className="inline-flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg bg-surface-1 hover:bg-surface-3 border border-white/[0.06] text-zinc-300 hover:text-white font-medium transition-colors"
          >
            <FileText className="w-3 h-3 text-zinc-400" />
            Open Logs
          </button>

          <div className="flex items-center gap-2">
            {appVersion && (
              <span className="text-zinc-400 tabular-nums">v{appVersion}</span>
            )}
            <button
              type="button"
              onClick={() => openLink(GITHUB_REPO_URL)}
              className="inline-flex items-center gap-1 px-2.5 py-1.5 rounded-lg bg-surface-1 hover:bg-amber-400/10 border border-white/[0.06] hover:border-amber-400/35 text-zinc-300 hover:text-amber-300 font-medium transition-colors"
            >
              <Star className="w-3 h-3 text-amber-400" />
              Star on GitHub
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}
