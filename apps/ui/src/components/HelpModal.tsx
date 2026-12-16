import { Bug, ExternalLink, FileText, HelpCircle, Lightbulb, Star, X } from "lucide-react";
import { api } from "../api";

interface HelpModalProps {
  open: boolean;
  appVersion: string;
  onClose: () => void;
  onNotify: (msg: string) => void;
}

const GITHUB_ISSUES_URL = "https://github.com/Gravxd/clippy/issues";
const GITHUB_SUGGESTION_URL =
  "https://github.com/Gravxd/clippy/issues/new?template=suggestion.yml";
const GITHUB_BUG_URL =
  "https://github.com/Gravxd/clippy/issues/new?template=bug_report.yml";
const GITHUB_REPO_URL = "https://github.com/Gravxd/clippy";

export function HelpModal({
  open,
  appVersion,
  onClose,
  onNotify,
}: HelpModalProps) {
  if (!open) return null;

  const openLink = (url: string) => {
    api.openExternalUrl(url).catch(() => {
      onNotify("Could not open browser link");
    });
  };

  return (
    <div
      onClick={onClose}
      className="fixed inset-0 z-50 bg-black/70 backdrop-blur-sm flex items-center justify-center p-4"
    >
      <div
        onClick={(e) => e.stopPropagation()}
        className="animate-panel-in w-full max-w-md rounded-xl bg-surface-2 border border-white/[0.08] shadow-2xl shadow-black/60 overflow-hidden"
      >
        <div className="px-5 py-4 border-b border-white/[0.06] flex items-center justify-between">
          <div className="flex items-center gap-2.5">
            <div className="w-8 h-8 rounded-lg bg-surface-1 text-zinc-200 flex items-center justify-center">
              <HelpCircle className="w-4 h-4" />
            </div>
            <div>
              <h3 className="font-brand-black text-base text-white">
                Help &amp; Feedback
              </h3>
              <p className="text-[11px] text-zinc-400">
                Request features, share ideas, or report a bug on GitHub.
              </p>
            </div>
          </div>
          <button
            type="button"
            onClick={onClose}
            className="p-1.5 rounded-lg text-zinc-400 hover:text-white hover:bg-surface-2 transition-colors"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="p-4 space-y-2.5">
          <button
            type="button"
            onClick={() => openLink(GITHUB_SUGGESTION_URL)}
            className="w-full text-left p-3.5 rounded-xl bg-surface-2/70 hover:bg-surface-2 border border-zinc-800 hover:border-accent/45 flex items-center justify-between gap-3 group transition-all"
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
            <ExternalLink className="w-3.5 h-3.5 text-zinc-500 group-hover:text-accent shrink-0 transition-colors" />
          </button>

          <button
            type="button"
            onClick={() => openLink(GITHUB_BUG_URL)}
            className="w-full text-left p-3.5 rounded-xl bg-surface-2/70 hover:bg-surface-2 border border-zinc-800 hover:border-rose-500/40 flex items-center justify-between gap-3 group transition-all"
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
            <ExternalLink className="w-3.5 h-3.5 text-zinc-500 group-hover:text-rose-400 shrink-0 transition-colors" />
          </button>

          <button
            type="button"
            onClick={() => openLink(GITHUB_ISSUES_URL)}
            className="w-full text-left p-3.5 rounded-xl bg-surface-2/70 hover:bg-surface-2 border border-zinc-800 hover:border-zinc-700 flex items-center justify-between gap-3 group transition-all"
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
            <ExternalLink className="w-3.5 h-3.5 text-zinc-500 group-hover:text-sky-400 shrink-0 transition-colors" />
          </button>
        </div>

        <div className="px-4 py-3 border-t border-zinc-800/90 bg-surface-0/40 flex items-center justify-between gap-2 text-[11px]">
          <button
            type="button"
            onClick={() => {
              api
                .openLogsFolder()
                .then(() => onNotify("Opened Clippy logs folder"))
                .catch(() => onNotify("Could not open logs folder"));
            }}
            className="inline-flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg bg-surface-2 hover:bg-surface-3 border border-zinc-800 text-zinc-300 hover:text-white font-medium transition-colors"
          >
            <FileText className="w-3 h-3 text-zinc-400" />
            Open Logs
          </button>

          <div className="flex items-center gap-2">
            {appVersion && (
              <span className="text-zinc-500 tabular-nums">v{appVersion}</span>
            )}
            <button
              type="button"
              onClick={() => openLink(GITHUB_REPO_URL)}
              className="inline-flex items-center gap-1 px-2.5 py-1.5 rounded-lg bg-surface-2 hover:bg-amber-400/10 border border-zinc-800 hover:border-amber-400/35 text-zinc-300 hover:text-amber-300 font-medium transition-colors"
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
