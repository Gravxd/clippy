import { useEffect, useState } from "react";
import {
  BookmarkPlus,
  Camera,
  CheckCircle2,
  CircleDot,
  Download,
  FolderOpen,
  Grid2x2,
  Loader2,
  Puzzle,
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
      onNotify("Stream Deck plugin installed — restart Stream Deck to load it");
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
          ? "Restarted Elgato Stream Deck — look for the Clippy category"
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
    <div className="h-full flex flex-col overflow-hidden">
      <header className="px-7 py-5 border-b border-zinc-900 flex items-center justify-between gap-4 shrink-0">
        <div>
          <h1 className="font-brand-black text-2xl text-white">Plugins</h1>
          <p className="text-xs text-zinc-400 mt-0.5">
            Connect Clippy to hardware controllers and desk accessories.
          </p>
        </div>
        <button
          type="button"
          onClick={refresh}
          className="px-3 py-2 rounded-xl bg-surface-1 hover:bg-surface-2 border border-zinc-800 text-xs font-semibold text-zinc-300 hover:text-white flex items-center gap-1.5 transition-colors"
        >
          <RefreshCw className="w-3.5 h-3.5 text-zinc-400" />
          Refresh
        </button>
      </header>

      <div className="flex-1 overflow-y-auto px-10 py-8">
        <div className="max-w-4xl mx-auto space-y-6">
          {/* Elgato Stream Deck Plugin Card */}
          <div className="rounded-2xl bg-surface-1 border border-zinc-800/90 overflow-hidden">
            <div className="p-6 flex items-start justify-between gap-5 flex-wrap border-b border-zinc-800/80 bg-gradient-to-r from-accent/[0.08] via-transparent to-transparent">
              <div className="flex items-start gap-4 min-w-0">
                <div className="w-12 h-12 rounded-2xl bg-accent/15 border border-accent/35 text-accent flex items-center justify-center shrink-0">
                  <Grid2x2 className="w-6 h-6" />
                </div>
                <div className="min-w-0">
                  <div className="flex items-center gap-2.5 flex-wrap">
                    <h2 className="font-brand-black text-xl text-white">
                      Elgato Stream Deck
                    </h2>
                    {sdStatus?.plugin_installed ? (
                      <span className="px-2.5 py-0.5 rounded-full bg-emerald-500/15 border border-emerald-500/35 text-emerald-300 text-[11px] font-semibold inline-flex items-center gap-1">
                        <CheckCircle2 className="w-3 h-3" />
                        Installed
                        {sdStatus.installed_version
                          ? ` · v${sdStatus.installed_version.split(".").slice(0, 3).join(".")}`
                          : ""}
                      </span>
                    ) : sdStatus?.stream_deck_installed ? (
                      <span className="px-2.5 py-0.5 rounded-full bg-sky-500/15 border border-sky-500/35 text-sky-300 text-[11px] font-semibold">
                        Stream Deck Detected
                      </span>
                    ) : (
                      <span className="px-2.5 py-0.5 rounded-full bg-surface-2 border border-zinc-800 text-zinc-400 text-[11px] font-semibold">
                        Stream Deck Not Detected
                      </span>
                    )}
                  </div>
                  <p className="text-xs text-zinc-400 mt-1.5 leading-relaxed max-w-xl">
                    Save instant clips, toggle long recordings, take screenshots,
                    and drop timeline bookmarks directly from physical Stream Deck
                    keys — with live recording status and timer feedback.
                  </p>
                </div>
              </div>

              <div className="flex items-center gap-2 shrink-0">
                {!sdStatus?.plugin_installed || needsUpdate ? (
                  <button
                    type="button"
                    disabled={busy !== null}
                    onClick={handleInstall}
                    className="px-4 py-2.5 rounded-xl bg-accent hover:bg-accent-hover disabled:opacity-50 text-white text-xs font-semibold flex items-center gap-1.5 shadow-md shadow-accent/25 transition-colors"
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
                    className="px-3.5 py-2 rounded-xl bg-surface-2 hover:bg-surface-3 border border-zinc-700 text-xs font-semibold text-zinc-200 flex items-center gap-1.5 transition-colors"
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
                    className="px-3.5 py-2 rounded-xl bg-emerald-500/15 hover:bg-emerald-500/22 border border-emerald-500/35 text-xs font-semibold text-emerald-300 flex items-center gap-1.5 transition-colors"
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
                    className="p-2 rounded-xl bg-surface-0 hover:bg-rose-500/15 border border-zinc-800 hover:border-rose-500/40 text-zinc-400 hover:text-rose-400 transition-colors"
                  >
                    <Trash2 className="w-4 h-4" />
                  </button>
                )}
              </div>
            </div>

            {/* Included Actions Preview */}
            <div className="p-6 space-y-4">
              <div className="text-xs font-semibold uppercase tracking-wider text-zinc-500">
                Included Actions
              </div>

              <div className="grid grid-cols-1 md:grid-cols-2 gap-3.5">
                <div className="rounded-xl bg-surface-0/80 border border-zinc-800/90 p-4 flex items-start gap-3.5">
                  <div className="w-10 h-10 rounded-xl bg-accent/18 border border-accent/35 text-accent flex items-center justify-center shrink-0">
                    <Scissors className="w-5 h-5" />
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

                <div className="rounded-xl bg-surface-0/80 border border-zinc-800/90 p-4 flex items-start gap-3.5">
                  <div className="w-10 h-10 rounded-xl bg-rose-500/18 border border-rose-500/35 text-rose-400 flex items-center justify-center shrink-0">
                    <CircleDot className="w-5 h-5" />
                  </div>
                  <div>
                    <div className="text-sm font-semibold text-white">
                      Record Toggle
                    </div>
                    <p className="text-xs text-zinc-400 mt-1 leading-relaxed">
                      Starts or stops a full-session Long Recording with a
                      glowing red active state and live elapsed timer on the
                      key.
                    </p>
                  </div>
                </div>

                <div className="rounded-xl bg-surface-0/80 border border-zinc-800/90 p-4 flex items-start gap-3.5">
                  <div className="w-10 h-10 rounded-xl bg-sky-500/18 border border-sky-500/35 text-sky-400 flex items-center justify-center shrink-0">
                    <Camera className="w-5 h-5" />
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

                <div className="rounded-xl bg-surface-0/80 border border-zinc-800/90 p-4 flex items-start gap-3.5">
                  <div className="w-10 h-10 rounded-xl bg-amber-500/18 border border-amber-500/35 text-amber-400 flex items-center justify-center shrink-0">
                    <BookmarkPlus className="w-5 h-5" />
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
              <div className="rounded-xl bg-surface-0/60 border border-zinc-800/70 px-4 py-3 flex items-center justify-between gap-4 flex-wrap text-xs text-zinc-400">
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
                    <FolderOpen className="w-3.5 h-3.5 text-accent" />
                    Show Plugin Folder
                  </button>
                )}
              </div>
            </div>
          </div>

          {/* Placeholder for future integrations */}
          <div className="rounded-2xl bg-surface-1/50 border border-dashed border-zinc-800 p-5 flex items-center gap-3.5 text-zinc-500">
            <Puzzle className="w-5 h-5 shrink-0" />
            <div className="text-xs">
              More integrations and Stream Deck actions (like Mic Mute and
              Pause/Resume Clipping) can be added right here as Clippy grows.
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
