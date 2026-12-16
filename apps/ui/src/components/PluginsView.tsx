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
            Connect Clippy to hardware controllers and desk accessories.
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

      <div className="flex-1 overflow-y-auto px-10 py-8">
        <div className="max-w-4xl mx-auto space-y-6">
          {/* Stream Deck Plugin Card */}
          <div className="rounded-lg bg-surface-2 border border-white/[0.06] overflow-hidden">
            <div className="p-6 flex items-start justify-between gap-5 flex-wrap border-b border-white/[0.06]">
              <div className="flex items-start gap-4 min-w-0">
                {/* Clean Stream Deck 5x3 hardware keypad mark */}
                <div
                  className="w-12 h-12 rounded-lg bg-[#111216] border border-white/[0.08] flex items-center justify-center shrink-0"
                  aria-hidden="true"
                >
                  <svg width="28" height="20" viewBox="0 0 28 20" fill="none">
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
                  <div className="flex items-center gap-2.5 flex-wrap">
                    <h2 className="text-lg font-bold text-white tracking-tight">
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
                        Stream Deck Detected
                      </span>
                    ) : (
                      <span className="px-2 py-0.5 rounded bg-surface-0 text-zinc-400 text-[11px] font-semibold">
                        Stream Deck Not Detected
                      </span>
                    )}
                  </div>
                  <p className="text-xs text-zinc-400 mt-1.5 leading-relaxed max-w-xl">
                    Save instant clips, toggle long recordings, take screenshots,
                    and drop timeline bookmarks directly from physical Stream Deck
                    keys with live recording status and timer feedback.
                  </p>
                  <p className="text-[11px] text-zinc-500 mt-2">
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
                    className="clippy-btn-primary px-4 py-2 rounded-md disabled:opacity-50 text-xs font-semibold flex items-center gap-1.5"
                  >
                    {busy === "install" ? (
                      <Loader2 className="w-3.5 h-3.5 animate-spin" />
                    ) : (
                      <Download className="w-3.5 h-3.5" />
                    )}
                    {needsUpdate ? "Update Plugin" : "Install Plugin"}
                  </button>
                ) : (
                  <button
                    type="button"
                    disabled={busy !== null}
                    onClick={handleInstall}
                    title="Reinstall plugin files"
                    className="px-3.5 py-2 rounded-md bg-surface-3 hover:bg-white/[0.12] text-xs font-semibold text-zinc-200 flex items-center gap-1.5 transition-colors"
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
                    className="px-3.5 py-2 rounded-md bg-emerald-500/15 hover:bg-emerald-500/22 text-xs font-semibold text-emerald-300 flex items-center gap-1.5 transition-colors"
                  >
                    {busy === "restart" ? (
                      <Loader2 className="w-3.5 h-3.5 animate-spin" />
                    ) : (
                      <RefreshCw className="w-3.5 h-3.5" />
                    )}
                    Restart Stream Deck
                  </button>
                )}

                {sdStatus?.plugin_installed && (
                  <button
                    type="button"
                    disabled={busy !== null}
                    onClick={() => setConfirmUninstall(true)}
                    title="Uninstall Stream Deck plugin"
                    className="p-2 rounded-md bg-surface-0 hover:bg-rose-500/15 text-zinc-400 hover:text-rose-400 transition-colors"
                  >
                    <Trash2 className="w-4 h-4" />
                  </button>
                )}
              </div>
            </div>

            {/* Included Actions Preview */}
            <div className="p-6 space-y-4">
              <div className="text-[11px] font-semibold uppercase tracking-wider text-zinc-500">
                Included Actions
              </div>

              <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
                <div className="rounded-lg bg-surface-1 p-4 flex items-start gap-3">
                  <div className="w-9 h-9 rounded-md bg-surface-2 text-zinc-200 flex items-center justify-center shrink-0">
                    <Scissors className="w-4 h-4" />
                  </div>
                  <div>
                    <div className="text-sm font-semibold text-white">
                      Take Clip
                    </div>
                    <p className="text-xs text-zinc-400 mt-1 leading-relaxed">
                      Saves your instant replay clip right away and flashes a
                      confirmation check on your Stream Deck key.
                    </p>
                  </div>
                </div>

                <div className="rounded-lg bg-surface-1 p-4 flex items-start gap-3">
                  <div className="w-9 h-9 rounded-md bg-surface-2 text-rose-400 flex items-center justify-center shrink-0">
                    <CircleDot className="w-4 h-4" />
                  </div>
                  <div>
                    <div className="text-sm font-semibold text-white">
                      Record Toggle
                    </div>
                    <p className="text-xs text-zinc-400 mt-1 leading-relaxed">
                      Starts or stops a full-session Long Recording with a red
                      active state and live elapsed timer on the key.
                    </p>
                  </div>
                </div>

                <div className="rounded-lg bg-surface-1 p-4 flex items-start gap-3">
                  <div className="w-9 h-9 rounded-md bg-surface-2 text-zinc-200 flex items-center justify-center shrink-0">
                    <Camera className="w-4 h-4" />
                  </div>
                  <div>
                    <div className="text-sm font-semibold text-white">
                      Take Screenshot
                    </div>
                    <p className="text-xs text-zinc-400 mt-1 leading-relaxed">
                      Captures a crisp full-resolution PNG screenshot straight
                      into your Clippy Screenshots gallery.
                    </p>
                  </div>
                </div>

                <div className="rounded-lg bg-surface-1 p-4 flex items-start gap-3">
                  <div className="w-9 h-9 rounded-md bg-surface-2 text-zinc-200 flex items-center justify-center shrink-0">
                    <BookmarkPlus className="w-4 h-4" />
                  </div>
                  <div>
                    <div className="text-sm font-semibold text-white">
                      Add Bookmark
                    </div>
                    <p className="text-xs text-zinc-400 mt-1 leading-relaxed">
                      Marks the exact highlight moment in your active replay or
                      long recording so you can jump straight to it in the
                      editor.
                    </p>
                  </div>
                </div>
              </div>

              {/* Quick Setup Steps + Open Plugin Folder */}
              <div className="rounded-lg bg-surface-1 px-4 py-3 flex items-center justify-between gap-4 flex-wrap text-xs text-zinc-400">
                <span>
                  After installing, click{" "}
                  <strong className="text-zinc-200">Restart Stream Deck</strong>{" "}
                  and drag <strong className="text-zinc-200">Clippy</strong>{" "}
                  actions from the right-hand Actions panel onto any key.
                </span>
                {sdStatus?.plugin_installed && sdStatus.plugin_dir && (
                  <button
                    type="button"
                    onClick={() => api.revealInExplorer(sdStatus.plugin_dir)}
                    className="text-xs font-semibold text-zinc-300 hover:text-white flex items-center gap-1.5 shrink-0"
                  >
                    <FolderOpen className="w-3.5 h-3.5 text-zinc-400" />
                    Show Plugin Folder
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
