import { useEffect, useState } from "react";
import {
  BookmarkPlus,
  Camera,
  CheckCircle2,
  CircleDot,
  Download,
  FolderOpen,
  Loader2,
  RefreshCw,
  Scissors,
  Trash2,
} from "lucide-react";
import type { StreamDeckStatus } from "../types";
import { api } from "../api";
import { ConfirmModal } from "./ConfirmModal";

interface PluginsViewProps {
  onNotify: (msg: string) => void;
}

export function PluginsView({ onNotify }: PluginsViewProps) {
  const [sdStatus, setSdStatus] = useState<StreamDeckStatus | null>(null);
  const [busy, setBusy] = useState<"install" | "uninstall" | "restart" | null>(
    null
  );
  const [confirmUninstall, setConfirmUninstall] = useState(false);

  const refresh = () => {
    api.getStreamDeckStatus().then(setSdStatus).catch(() => {});
  };

  useEffect(() => {
    refresh();
  }, []);

  const needsUpdate =
    sdStatus?.plugin_installed &&
    sdStatus.installed_version !== sdStatus.bundled_version;

  const handleInstall = async () => {
    setBusy("install");
    try {
      const next = await api.installStreamDeckPlugin();
      setSdStatus(next);
      onNotify("Stream Deck plugin installed. Restart Stream Deck to load it.");
    } catch (e) {
      onNotify(`Install failed: ${String(e)}`);
    } finally {
      setBusy(null);
    }
  };

  const handleRestartSd = async () => {
    setBusy("restart");
    try {
      const ok = await api.restartStreamDeck();
      onNotify(
        ok
          ? "Restarted Elgato Stream Deck. Look for the Clippy category."
          : "Stream Deck executable not found"
      );
    } catch (e) {
      onNotify(`Could not restart Stream Deck: ${String(e)}`);
    } finally {
      setBusy(null);
    }
  };

  const handleUninstall = async () => {
    setConfirmUninstall(false);
    setBusy("uninstall");
    try {
      const next = await api.uninstallStreamDeckPlugin();
      setSdStatus(next);
      onNotify("Removed Stream Deck plugin");
    } catch (e) {
      onNotify(`Uninstall failed: ${String(e)}`);
    } finally {
      setBusy(null);
    }
  };

  return (
    <div className="h-full flex flex-col overflow-hidden bg-surface-1">
      <header className="px-7 py-4 border-b border-white/[0.06] flex items-center justify-between gap-4 shrink-0">
        <div>
          <h1 className="text-xl font-bold text-white tracking-tight">Plugins</h1>
          <p className="text-xs text-zinc-400 mt-0.5">
            Connect Clippy to hardware controllers and companion tools.
          </p>
        </div>
        <button
          type="button"
          onClick={refresh}
          className="px-3 py-2 rounded-md bg-surface-2 hover:bg-surface-3 text-xs font-semibold text-zinc-200 hover:text-white flex items-center gap-1.5 transition-colors"
        >
          <RefreshCw className="w-3.5 h-3.5 text-zinc-400" />
          Refresh
        </button>
      </header>

      <div className="flex-1 overflow-y-auto px-7 py-6">
        <div className="grid grid-cols-1 xl:grid-cols-2 gap-5 items-start">
          {/* Stream Deck Plugin Card */}
          <div className="rounded-lg bg-surface-2 border border-white/[0.06] overflow-hidden">
            <div className="p-5 flex items-start justify-between gap-4 flex-wrap border-b border-white/[0.06]">
              <div className="flex items-start gap-3.5 min-w-0 flex-1">
                <div
                  className="w-11 h-11 rounded-lg bg-[#111216] border border-white/[0.08] flex items-center justify-center shrink-0"
                  aria-hidden="true"
                >
                  <svg width="26" height="19" viewBox="0 0 28 20" fill="none">
                    <rect x="0.75" y="0.75" width="26.5" height="18.5" rx="3" stroke="#525663" strokeWidth="1.2" fill="#181a20" />
                    <rect x="3.5" y="3.5" width="3.5" height="3.2" rx="0.8" fill="#7c5cff" />
                    <rect x="8.3" y="3.5" width="3.5" height="3.2" rx="0.8" fill="#e4e6eb" />
                    <rect x="13.1" y="3.5" width="3.5" height="3.2" rx="0.8" fill="#e4e6eb" />
                    <rect x="17.9" y="3.5" width="3.5" height="3.2" rx="0.8" fill="#e4e6eb" />
                    <rect x="22.7" y="3.5" width="1.8" height="3.2" rx="0.6" fill="#6d727c" />
                    <rect x="3.5" y="8.4" width="3.5" height="3.2" rx="0.8" fill="#e4e6eb" />
                    <rect x="8.3" y="8.4" width="3.5" height="3.2" rx="0.8" fill="#ef4444" />
                    <rect x="13.1" y="8.4" width="3.5" height="3.2" rx="0.8" fill="#e4e6eb" />
                    <rect x="17.9" y="8.4" width="3.5" height="3.2" rx="0.8" fill="#e4e6eb" />
                    <rect x="22.7" y="8.4" width="1.8" height="3.2" rx="0.6" fill="#6d727c" />
                    <rect x="3.5" y="13.3" width="3.5" height="3.2" rx="0.8" fill="#6d727c" />
                    <rect x="8.3" y="13.3" width="3.5" height="3.2" rx="0.8" fill="#6d727c" />
                    <rect x="13.1" y="13.3" width="3.5" height="3.2" rx="0.8" fill="#6d727c" />
                    <rect x="17.9" y="13.3" width="3.5" height="3.2" rx="0.8" fill="#6d727c" />
                    <rect x="22.7" y="13.3" width="1.8" height="3.2" rx="0.6" fill="#6d727c" />
                  </svg>
                </div>
                <div className="min-w-0">
                  <div className="flex items-center gap-2 flex-wrap">
                    <h2 className="text-base font-bold text-white tracking-tight">
                      Stream Deck
                    </h2>
                    {sdStatus?.plugin_installed ? (
                      <span className="px-2 py-0.5 rounded bg-emerald-500/15 text-emerald-300 text-[11px] font-semibold inline-flex items-center gap-1">
                        <CheckCircle2 className="w-3 h-3" />
                        Installed
                        {sdStatus.installed_version
                          ? ` · v${sdStatus.installed_version.split(".").slice(0, 3).join(".")}`
                          : ""}
                      </span>
                    ) : sdStatus?.stream_deck_installed ? (
                      <span className="px-2 py-0.5 rounded bg-sky-500/15 text-sky-300 text-[11px] font-semibold">
                        Detected
                      </span>
                    ) : (
                      <span className="px-2 py-0.5 rounded bg-surface-0 text-zinc-400 text-[11px] font-semibold">
                        Not Detected
                      </span>
                    )}
                  </div>
                  <p className="text-xs text-zinc-400 mt-1 leading-relaxed">
                    Trigger instant clips, toggle recordings, grab screenshots, and drop
                    bookmarks from physical keys with live timer feedback.
                  </p>
                  <p className="text-[11px] text-zinc-500 mt-1.5">
                    Made for Stream Deck by Clippy. Not affiliated with or endorsed by Elgato.
                  </p>
                </div>
              </div>

              <div className="flex items-center gap-2 shrink-0">
                {!sdStatus?.plugin_installed || needsUpdate ? (
                  <button
                    type="button"
                    disabled={busy !== null}
                    onClick={handleInstall}
                    className="clippy-btn-primary px-3.5 py-1.5 rounded-md disabled:opacity-50 text-xs font-semibold flex items-center gap-1.5"
                  >
                    {busy === "install" ? (
                      <Loader2 className="w-3.5 h-3.5 animate-spin" />
                    ) : (
                      <Download className="w-3.5 h-3.5" />
                    )}
                    {needsUpdate ? "Update" : "Install"}
                  </button>
                ) : (
                  <button
                    type="button"
                    disabled={busy !== null}
                    onClick={handleInstall}
                    title="Reinstall plugin files"
                    className="px-3 py-1.5 rounded-md bg-surface-3 hover:bg-white/[0.12] text-xs font-semibold text-zinc-200 flex items-center gap-1.5 transition-colors"
                  >
                    {busy === "install" ? (
                      <Loader2 className="w-3.5 h-3.5 animate-spin" />
                    ) : (
                      <RefreshCw className="w-3.5 h-3.5 text-zinc-400" />
                    )}
                    Reinstall
                  </button>
                )}

                {sdStatus?.plugin_installed && sdStatus.stream_deck_installed && (
                  <button
                    type="button"
                    disabled={busy !== null}
                    onClick={handleRestartSd}
                    className="px-3 py-1.5 rounded-md bg-emerald-500/15 hover:bg-emerald-500/22 text-xs font-semibold text-emerald-300 flex items-center gap-1.5 transition-colors"
                  >
                    {busy === "restart" ? (
                      <Loader2 className="w-3.5 h-3.5 animate-spin" />
                    ) : (
                      <RefreshCw className="w-3.5 h-3.5" />
                    )}
                    Restart
                  </button>
                )}

                {sdStatus?.plugin_installed && (
                  <button
                    type="button"
                    disabled={busy !== null}
                    onClick={() => setConfirmUninstall(true)}
                    title="Uninstall Stream Deck plugin"
                    className="p-1.5 rounded-md bg-surface-0 hover:bg-rose-500/15 text-zinc-400 hover:text-rose-400 transition-colors"
                  >
                    <Trash2 className="w-3.5 h-3.5" />
                  </button>
                )}
              </div>
            </div>

            <div className="p-5 space-y-3.5">
              <div className="text-[10px] font-semibold uppercase tracking-wider text-zinc-500">
                Included Actions
              </div>

              <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
                <div className="rounded-lg bg-surface-1 p-3 flex items-start gap-2.5">
                  <div className="w-8 h-8 rounded-md bg-surface-2 text-zinc-200 flex items-center justify-center shrink-0">
                    <Scissors className="w-3.5 h-3.5" />
                  </div>
                  <div className="min-w-0">
                    <div className="text-xs font-semibold text-white">Take Clip</div>
                    <p className="text-[11px] text-zinc-400 mt-0.5 leading-snug">
                      Saves your instant replay right away with confirmation flash.
                    </p>
                  </div>
                </div>

                <div className="rounded-lg bg-surface-1 p-3 flex items-start gap-2.5">
                  <div className="w-8 h-8 rounded-md bg-surface-2 text-rose-400 flex items-center justify-center shrink-0">
                    <CircleDot className="w-3.5 h-3.5" />
                  </div>
                  <div className="min-w-0">
                    <div className="text-xs font-semibold text-white">Record Toggle</div>
                    <p className="text-[11px] text-zinc-400 mt-0.5 leading-snug">
                      Starts or stops full-session recording with live elapsed timer.
                    </p>
                  </div>
                </div>

                <div className="rounded-lg bg-surface-1 p-3 flex items-start gap-2.5">
                  <div className="w-8 h-8 rounded-md bg-surface-2 text-zinc-200 flex items-center justify-center shrink-0">
                    <Camera className="w-3.5 h-3.5" />
                  </div>
                  <div className="min-w-0">
                    <div className="text-xs font-semibold text-white">Take Screenshot</div>
                    <p className="text-[11px] text-zinc-400 mt-0.5 leading-snug">
                      Captures a full-res PNG directly into your Screenshots tab.
                    </p>
                  </div>
                </div>

                <div className="rounded-lg bg-surface-1 p-3 flex items-start gap-2.5">
                  <div className="w-8 h-8 rounded-md bg-surface-2 text-zinc-200 flex items-center justify-center shrink-0">
                    <BookmarkPlus className="w-3.5 h-3.5" />
                  </div>
                  <div className="min-w-0">
                    <div className="text-xs font-semibold text-white">Add Bookmark</div>
                    <p className="text-[11px] text-zinc-400 mt-0.5 leading-snug">
                      Drops a timeline marker in your active replay or recording.
                    </p>
                  </div>
                </div>
              </div>

              <div className="rounded-lg bg-surface-1 px-3.5 py-2.5 flex items-center justify-between gap-3 flex-wrap text-[11px] text-zinc-400">
                <span>
                  Click <strong className="text-zinc-200">Restart</strong> after installing, then
                  drag <strong className="text-zinc-200">Clippy</strong> actions onto any key.
                </span>
                {sdStatus?.plugin_installed && sdStatus.plugin_dir && (
                  <button
                    type="button"
                    onClick={() => api.revealInExplorer(sdStatus.plugin_dir)}
                    className="text-[11px] font-semibold text-zinc-300 hover:text-white flex items-center gap-1.5 shrink-0"
                  >
                    <FolderOpen className="w-3.5 h-3.5 text-zinc-400" />
                    Plugin Folder
                  </button>
                )}
              </div>
            </div>
          </div>
        </div>
      </div>

      <ConfirmModal
        open={confirmUninstall}
        title="Remove Stream Deck plugin?"
        description="This deletes the Clippy plugin from your Elgato Stream Deck plugins folder. You can reinstall it anytime."
        confirmLabel="Remove Plugin"
        danger
        onCancel={() => setConfirmUninstall(false)}
        onConfirm={handleUninstall}
      />
    </div>
  );
}
