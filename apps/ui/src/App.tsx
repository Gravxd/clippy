import { useCallback, useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { api, formatBytes } from "./api";
import type { AppConfig, ClipRecord, DaemonStatus, UpdateState } from "./types";
import { OnboardingWizard } from "./components/OnboardingWizard";
import { Sidebar, type NavTab } from "./components/Sidebar";
import { ClipLibrary } from "./components/ClipLibrary";
import { ClipEditor } from "./components/ClipEditor";
import { SettingsView } from "./components/SettingsView";
import { ConfirmModal } from "./components/ConfirmModal";
import { Toast } from "./components/Toast";
import { TitleBar } from "./components/TitleBar";

const DEFAULT_DAEMON: DaemonStatus = {
  running: false,
  capturing: false,
  paused: false,
  long_recording: false,
  long_recording_secs: 0,
  mic_muted: false,
  active_game: null,
  active_process: null,
  active_comms_pid: null,
  buffer_seconds_filled: 0,
  buffer_ram_mb: 0,
  encoder_name: "Offline",
  last_clip_id: null,
  last_clip_at: null,
  last_error: null,
};

export function App() {
  const [config, setConfig] = useState<AppConfig | null>(null);
  const [showWizard, setShowWizard] = useState(false);
  const [activeTab, setActiveTab] = useState<NavTab>("clips");
  const [clips, setClips] = useState<ClipRecord[]>([]);
  const [selectedClip, setSelectedClip] = useState<ClipRecord | null>(null);
  const [pendingDelete, setPendingDelete] = useState<ClipRecord | null>(null);
  const [daemon, setDaemon] = useState<DaemonStatus>(DEFAULT_DAEMON);
  const [updateState, setUpdateState] = useState<UpdateState>({ state: "idle" });

  const [toastMsg, setToastMsg] = useState<string | null>(null);
  const [toastVisible, setToastVisible] = useState(false);
  const toastTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  const notify = useCallback((msg: string) => {
    setToastMsg(msg);
    setToastVisible(true);
    if (toastTimerRef.current) clearTimeout(toastTimerRef.current);
    toastTimerRef.current = setTimeout(() => setToastVisible(false), 2400);
  }, []);

  // Suppress default browser right-click menu outside text inputs so Clippy feels native
  useEffect(() => {
    const onCtx = (e: MouseEvent) => {
      const tag = (e.target as HTMLElement | null)?.tagName;
      if (tag !== "INPUT" && tag !== "TEXTAREA") {
        e.preventDefault();
      }
    };
    window.addEventListener("contextmenu", onCtx);
    return () => window.removeEventListener("contextmenu", onCtx);
  }, []);

  const refreshClips = useCallback(async () => {
    try {
      const list = await api.listClips();
      setClips(list);
      setSelectedClip((prev) =>
        prev ? list.find((c) => c.id === prev.id) ?? null : null
      );
    } catch {
      // ignore on first boot
    }
  }, []);

  useEffect(() => {
    api
      .getConfig()
      .then(async (cfg) => {
        setConfig(cfg);
        setShowWizard(!cfg.wizard_completed);
        if (cfg.wizard_completed) {
          const st = await api.getDaemonStatus().catch(() => DEFAULT_DAEMON);
          if (st.running) {
            setDaemon(st);
          } else {
            await api.startDaemon().catch(() => false);
          }
        }
      })
      .catch(() => {});
    refreshClips();
  }, [refreshClips]);

  // Apply live accessibility preferences (reduced motion, high contrast, text scale)
  useEffect(() => {
    if (!config) return;
    const root = document.documentElement;
    const acc = config.accessibility ?? {
      reduced_motion: false,
      high_contrast: false,
      text_scale: "normal",
    };
    root.classList.toggle("reduce-motion", Boolean(acc.reduced_motion));
    root.classList.toggle("high-contrast", Boolean(acc.high_contrast));
    root.classList.toggle("text-scale-large", acc.text_scale === "large");
    root.classList.toggle("text-scale-xl", acc.text_scale === "xl");
  }, [config]);

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    api.getUpdateState().then(setUpdateState).catch(() => {});
    listen<UpdateState>("update-state", (e) => {
      setUpdateState(e.payload);
    })
      .then((fn) => {
        unlisten = fn;
      })
      .catch(() => {});
    return () => {
      unlisten?.();
    };
  }, []);

  useEffect(() => {
    let cancelled = false;
    let lastClipId: string | null = null;
    let timer: ReturnType<typeof setTimeout>;

    const tick = async () => {
      const st = await api.getDaemonStatus().catch(() => DEFAULT_DAEMON);
      if (cancelled) return;
      setDaemon(st);
      if (st.last_clip_id && st.last_clip_id !== lastClipId) {
        lastClipId = st.last_clip_id;
        refreshClips();
      }
      timer = setTimeout(tick, st.running ? 1500 : 300);
    };

    tick();
    return () => {
      cancelled = true;
      clearTimeout(timer);
    };
  }, [refreshClips]);

  if (!config) {
    return (
      <div className="h-screen w-screen bg-surface-0 flex flex-col overflow-hidden">
        <TitleBar />
        <div className="flex-1 flex items-center justify-center">
          <div className="font-brand-black text-3xl text-white animate-pulse">
            CLIPPY
          </div>
        </div>
      </div>
    );
  }

  if (showWizard) {
    return (
      <div className="h-screen w-screen bg-surface-0 flex flex-col overflow-hidden">
        <TitleBar />
        <OnboardingWizard
          initialConfig={config}
          onComplete={(saved, initialDaemon) => {
            setConfig(saved);
            if (initialDaemon) setDaemon(initialDaemon);
            setShowWizard(false);
            refreshClips();
          }}
        />
      </div>
    );
  }

  const toggleNotifications = async () => {
    const next: AppConfig = {
      ...config,
      capture: {
        ...config.capture,
        show_clip_notification: !config.capture.show_clip_notification,
      },
    };
    const saved = await api.saveConfig(next);
    setConfig(saved);
    notify(
      saved.capture.show_clip_notification
        ? "In-game alerts enabled"
        : "In-game alerts muted"
    );
  };

  return (
    <div className="h-screen w-screen bg-surface-0 flex flex-col overflow-hidden relative">
      <TitleBar daemon={daemon} config={config} />
      <div className="flex-1 flex overflow-hidden">
      <Sidebar
        activeTab={activeTab}
        onSelectTab={(tab) => {
          setSelectedClip(null);
          setActiveTab(tab);
        }}
        daemon={daemon}
        updateState={updateState}
        saveHotkey={config.hotkeys.save_clip}
        onSaveClipNow={async () => {
          try {
            await api.sendDaemonCommand("save_clip");
            setTimeout(refreshClips, 900);
          } catch {
            notify("Clippy Background isn't running yet.");
          }
        }}
        onTogglePause={() =>
          api.sendDaemonCommand("toggle_pause").catch(() => {})
        }
        onStartDaemon={async () => {
          const started = await api.startDaemon().catch(() => false);
          if (!started) notify("Could not start Clippy Background");
        }}
        onInstallUpdate={async () => {
          try {
            await api.installUpdate();
          } catch (e) {
            notify(`Update failed: ${String(e)}`);
          }
        }}
        clipCount={clips.length}
        favoriteCount={clips.filter((c) => c.favorite).length}
      />

      <main className="flex-1 overflow-hidden">
        {selectedClip ? (
          <ClipEditor
            clip={selectedClip}
            onBack={() => setSelectedClip(null)}
            onUpdated={refreshClips}
            onNotify={notify}
            onRequestDelete={(clip) => setPendingDelete(clip)}
          />
        ) : activeTab === "settings" ? (
          <SettingsView
            config={config}
            onConfigSaved={setConfig}
            onRerunWizard={() => setShowWizard(true)}
          />
        ) : (
          <ClipLibrary
            clips={clips}
            onlyFavorites={activeTab === "favorites"}
            saveHotkey={config.hotkeys.save_clip}
            showNotifications={config.capture.show_clip_notification}
            onToggleNotifications={toggleNotifications}
            onOpenClip={setSelectedClip}
            onRenameClip={async (clip, nextTitle) => {
              await api.renameClip(clip.id, nextTitle);
              refreshClips();
              notify("Clip renamed");
            }}
            onToggleFavorite={async (clip) => {
              await api.toggleFavorite(clip.id, !clip.favorite);
              refreshClips();
            }}
            onDeleteClip={(clip) => setPendingDelete(clip)}
            onCopyClip={async (clip) => {
              await api.copyClipToClipboard(clip.file_path);
              notify("Copied clip file to clipboard");
            }}
          />
        )}
      </main>
      </div>

      <ConfirmModal
        open={pendingDelete !== null}
        title="Delete this clip?"
        description={
          pendingDelete
            ? `"${pendingDelete.title}" (${formatBytes(pendingDelete.file_size_bytes)}) will be permanently removed from your computer.`
            : ""
        }
        confirmLabel="Delete Clip"
        onCancel={() => setPendingDelete(null)}
        onConfirm={async () => {
          if (!pendingDelete) return;
          const target = pendingDelete;
          setPendingDelete(null);
          await api.deleteClip(target.id);
          refreshClips();
          notify("Clip deleted");
        }}
      />

      <Toast message={toastMsg} visible={toastVisible} />
    </div>
  );
}
export default App;
