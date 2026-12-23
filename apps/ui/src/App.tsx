import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { AlertTriangle } from "lucide-react";
import { api, clipHasSavedEdits, formatBytes } from "./api";
import type {
  AppConfig,
  CaptureTargetOverride,
  ClipRecord,
  DaemonStatus,
  ScreenshotRecord,
  UpdateState,
} from "./types";
import { OnboardingWizard } from "./components/OnboardingWizard";
import { Sidebar, type NavTab, type SidebarGameEntry } from "./components/Sidebar";
import { ClipLibrary } from "./components/ClipLibrary";
import { ScreenshotGallery } from "./components/ScreenshotGallery";
import { ClipEditor } from "./components/ClipEditor";
import { ClippyCutView } from "./components/ClippyCutView";
import { PluginsView } from "./components/PluginsView";
import { SettingsView, type SettingsSection } from "./components/SettingsView";
import { ConfirmModal } from "./components/ConfirmModal";
import { ChangelogModal } from "./components/ChangelogModal";
import { HelpModal } from "./components/HelpModal";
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
  last_screenshot_id: null,
  last_error: null,
};

export function App() {
  const [config, setConfig] = useState<AppConfig | null>(null);
  const [showWizard, setShowWizard] = useState(false);
  const [activeTab, setActiveTab] = useState<NavTab>("clips");
  const [sidebarGame, setSidebarGame] = useState<string>("All");
  const [settingsSection, setSettingsSection] = useState<SettingsSection | undefined>(undefined);
  const [settingsTab, setSettingsTab] = useState<string | undefined>(undefined);
  const [clips, setClips] = useState<ClipRecord[]>([]);
  const [screenshots, setScreenshots] = useState<ScreenshotRecord[]>([]);
  const [gameIcons, setGameIcons] = useState<Record<string, string>>({});
  const [selectedClip, setSelectedClip] = useState<ClipRecord | null>(null);
  const [incomingStudioClips, setIncomingStudioClips] = useState<ClipRecord[] | null>(null);
  const [editorQueueIds, setEditorQueueIds] = useState<string[]>([]);
  const [, setEditorMode] = useState(false);
  const [editorDirty, setEditorDirty] = useState(false);
  const editorDirtyRef = useRef(false);
  const bypassCloseRef = useRef(false);
  const editorSaveRef = useRef<(() => Promise<boolean>) | null>(null);
  const [pendingNav, setPendingNav] = useState<
    { type: "tab"; tab: NavTab } | { type: "close" } | null
  >(null);
  const [pendingDelete, setPendingDelete] = useState<ClipRecord | null>(null);
  const [helpOpen, setHelpOpen] = useState(false);
  const [pendingDeleteShot, setPendingDeleteShot] =
    useState<ScreenshotRecord | null>(null);
  const [daemon, setDaemon] = useState<DaemonStatus>(DEFAULT_DAEMON);
  const [updateState, setUpdateState] = useState<UpdateState>({ state: "idle" });
  const [appVersion, setAppVersion] = useState<string>("");
  const [changelogOpen, setChangelogOpen] = useState(false);
  const [previousVersion, setPreviousVersion] = useState<string | null>(null);
  const [confirmRerunWizard, setConfirmRerunWizard] = useState(false);

  const [toastMsg, setToastMsg] = useState<string | null>(null);
  const [toastVisible, setToastVisible] = useState(false);
  const [toastIsError, setToastIsError] = useState(false);
  const toastTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  const notify = useCallback((msg: string) => {
    const isErr = /failed|error|could not|unable|cancelled/i.test(msg);
    setToastMsg(msg);
    setToastIsError(isErr);
    setToastVisible(true);
    if (toastTimerRef.current) clearTimeout(toastTimerRef.current);
    toastTimerRef.current = setTimeout(
      () => setToastVisible(false),
      isErr ? 4500 : 2800
    );
  }, []);

  useEffect(() => {
    if (pendingNav === null) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        setPendingNav(null);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [pendingNav]);

  useEffect(() => {
    editorDirtyRef.current = (selectedClip !== null || activeTab === "clippycut") && editorDirty;
  }, [selectedClip, activeTab, editorDirty]);

  // Prompt before closing Clippy if the clip editor has unsaved trim/cut/audio edits
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    getCurrentWindow()
      .onCloseRequested((event) => {
        if (bypassCloseRef.current) return;
        if (editorDirtyRef.current) {
          event.preventDefault();
          setPendingNav({ type: "close" });
        }
      })
      .then((fn) => {
        unlisten = fn;
      })
      .catch(() => {});
    return () => {
      unlisten?.();
    };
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
      const [clipList, shotList, rawIcons] = await Promise.all([
        api.listClips(),
        api.listScreenshots().catch(() => [] as ScreenshotRecord[]),
        api.getGameIcons().catch(() => ({} as Record<string, string>)),
      ]);
      setClips(clipList);
      setScreenshots(shotList);
      const urls: Record<string, string> = {};
      for (const [game, path] of Object.entries(rawIcons)) {
        urls[game] = api.mediaUrl(path);
      }
      setGameIcons(urls);
      setSelectedClip((prev) =>
        prev ? clipList.find((c) => c.id === prev.id) ?? null : null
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

  // Apply live accessibility preferences (reduced motion, high contrast, interface scale)
  useEffect(() => {
    if (!config) return;
    const root = document.documentElement;
    const acc = config.accessibility ?? {
      reduced_motion: false,
      high_contrast: false,
      text_scale: "100",
    };
    root.classList.toggle("reduce-motion", Boolean(acc.reduced_motion));
    root.classList.toggle("high-contrast", Boolean(acc.high_contrast));

    const parsed = Number(acc.text_scale);
    const pct = Number.isFinite(parsed) && parsed >= 75 && parsed <= 135
      ? parsed
      : acc.text_scale === "large"
        ? 90
        : 100;
    // 100% default = 19px root scale (matches former Extra Large cleanly on 1440p+)
    root.style.fontSize = `${((19 * pct) / 100).toFixed(2)}px`;
  }, [config]);

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    api.getUpdateState().then(setUpdateState).catch(() => {});
    api
      .getAppVersion()
      .then((ver) => {
        setAppVersion(ver);
        try {
          const seenKey = "clippy.lastSeenVersion";
          const seen = localStorage.getItem(seenKey);
          if (!seen) {
            localStorage.setItem(seenKey, ver);
          } else if (seen !== ver) {
            setPreviousVersion(seen);
            setChangelogOpen(true);
            localStorage.setItem(seenKey, ver);
          }
        } catch {
          // ignore storage errors
        }
      })
      .catch(() => {});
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
    let lastShotId: string | null = null;
    let timer: ReturnType<typeof setTimeout>;

    const tick = async () => {
      const st = await api.getDaemonStatus().catch(() => DEFAULT_DAEMON);
      if (cancelled) return;
      setDaemon(st);
      if (
        (st.last_clip_id && st.last_clip_id !== lastClipId) ||
        (st.last_screenshot_id && st.last_screenshot_id !== lastShotId)
      ) {
        lastClipId = st.last_clip_id;
        lastShotId = st.last_screenshot_id;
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

  const sidebarGames = useMemo<SidebarGameEntry[]>(() => {
    const counts = new Map<string, number>();
    for (const c of clips) {
      const name = c.game_name || "Desktop";
      counts.set(name, (counts.get(name) ?? 0) + 1);
    }
    return Array.from(counts.entries())
      .sort((a, b) => b[1] - a[1])
      .map(([name, count]) => ({
        name,
        count,
        iconUrl: gameIcons[name],
      }));
  }, [clips, gameIcons]);

  const [diskUsedBytes, setDiskUsedBytes] = useState<number | null>(null);

  useEffect(() => {
    if (!config?.storage.clips_dir) return;
    let alive = true;
    api
      .getStorageOverview(config.storage.clips_dir)
      .then((ov) => {
        if (alive) setDiskUsedBytes(ov.clippy_used_bytes);
      })
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, [config?.storage.clips_dir, clips, screenshots]);

  const storageUsedBytes = useMemo(
    () =>
      diskUsedBytes ??
      clips.reduce((s, c) => s + c.file_size_bytes, 0) +
        screenshots.reduce((s, sh) => s + sh.file_size_bytes, 0),
    [diskUsedBytes, clips, screenshots]
  );

  // Ordered clip queue for Next / Previous browsing inside ClipEditor
  const editorQueue = useMemo(() => {
    if (editorQueueIds.length === 0) return clips;
    const byId = new Map(clips.map((c) => [c.id, c]));
    const resolved = editorQueueIds
      .map((id) => byId.get(id))
      .filter((c): c is ClipRecord => Boolean(c));
    return resolved.length > 0 ? resolved : clips;
  }, [editorQueueIds, clips]);

  const editorIndex = useMemo(
    () =>
      selectedClip
        ? editorQueue.findIndex((c) => c.id === selectedClip.id)
        : -1,
    [editorQueue, selectedClip]
  );
  const prevEditorClip =
    editorIndex > 0 ? editorQueue[editorIndex - 1] : null;
  const nextEditorClip =
    editorIndex >= 0 && editorIndex + 1 < editorQueue.length
      ? editorQueue[editorIndex + 1]
      : null;
  const clipPositionLabel =
    editorIndex >= 0 && editorQueue.length > 1
      ? `${editorIndex + 1} / ${editorQueue.length}`
      : null;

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

  const handleSaveClipNow = async () => {
    try {
      await api.sendDaemonCommand("save_clip");
      setTimeout(refreshClips, 900);
    } catch {
      notify("Clippy Background isn't running yet.");
    }
  };

  const handleTogglePause = async () => {
    const prevPaused = daemon.paused;
    // Optimistic instant feedback so Pause/Resume feels immediate with zero 1s poll lag
    setDaemon((d) => ({ ...d, paused: !d.paused }));
    try {
      await api.sendDaemonCommand("toggle_pause");
      const fresh = await api.getDaemonStatus().catch(() => null);
      if (fresh) setDaemon(fresh);
    } catch {
      setDaemon((d) => ({ ...d, paused: prevPaused }));
    }
  };

  const handleStartDaemon = async () => {
    const started = await api.startDaemon().catch(() => false);
    if (!started) notify("Could not start Clippy Background");
  };

  const handleSelectCaptureOverride = async (target: CaptureTargetOverride) => {
    setDaemon((d) => ({ ...d, capture_override: target }));
    try {
      await api.setCaptureOverride(target);
      const label =
        target.mode === "auto"
          ? "Auto"
          : target.mode === "full_screen"
            ? target.label ?? "Whole Screen"
            : target.title;
      notify(`Capture target: ${label}`);
      setTimeout(async () => {
        const fresh = await api.getDaemonStatus().catch(() => null);
        if (fresh) setDaemon(fresh);
      }, 350);
    } catch (e) {
      notify(`Could not switch capture target: ${String(e)}`);
    }
  };

  const handleImportClips = async (paths: string[], gameName?: string | null) => {
    if (paths.length === 0) return;
    try {
      notify(
        paths.length === 1
          ? "Importing video..."
          : `Importing ${paths.length} videos...`
      );
      const imported = await api.importClips(paths, gameName ?? null);
      await refreshClips();
      if (imported.length > 0) {
        notify(
          `Imported ${imported.length} ${imported.length === 1 ? "clip" : "clips"}`
        );
      } else {
        notify("No supported video files were imported");
      }
    } catch (e) {
      notify(`Import failed: ${String(e)}`);
    }
  };

  return (
    <div className="h-screen w-screen bg-surface-0 flex flex-col overflow-hidden relative">
      <TitleBar
        daemon={daemon}
        config={config}
        gameIcons={gameIcons}
        onSaveClipNow={handleSaveClipNow}
        onTogglePause={handleTogglePause}
        onStartDaemon={handleStartDaemon}
        onSelectCaptureOverride={handleSelectCaptureOverride}
        onOpenSettings={() => {
          setSelectedClip(null);
          setEditorMode(false);
          setSettingsSection("capture");
          setSettingsTab(undefined);
          setActiveTab("settings");
        }}
      />
      <div className="flex-1 flex overflow-hidden">
      <Sidebar
        activeTab={activeTab}
        selectedGame={sidebarGame}
        collapsed={false}
        onSelectTab={(tab) => {
          if ((selectedClip || activeTab === "clippycut") && editorDirty) {
            setPendingNav({ type: "tab", tab });
            return;
          }
          setSelectedClip(null);
          setEditorMode(false);
          setEditorDirty(false);
          if (tab === "clips" || tab === "recordings" || tab === "favorites") {
            setSidebarGame("All");
          }
          if (tab === "settings") {
            setSettingsSection(undefined);
            setSettingsTab(undefined);
          }
          setActiveTab(tab);
        }}
        onSelectGame={(game) => {
          if ((selectedClip || activeTab === "clippycut") && editorDirty) {
            setPendingNav({ type: "tab", tab: "clips" });
            return;
          }
          setSelectedClip(null);
          setEditorMode(false);
          setEditorDirty(false);
          setSidebarGame(game);
          setActiveTab("clips");
        }}
        onOpenStorageSettings={() => {
          if ((selectedClip || activeTab === "clippycut") && editorDirty) {
            setPendingNav({ type: "tab", tab: "settings" });
            return;
          }
          setSelectedClip(null);
          setEditorMode(false);
          setEditorDirty(false);
          setSettingsSection("storage");
          setSettingsTab(undefined);
          setActiveTab("settings");
        }}
        updateState={updateState}
        onInstallUpdate={async () => {
          try {
            await api.installUpdate();
          } catch (e) {
            notify(`Update failed: ${String(e)}`);
          }
        }}
        clipCount={clips.length}
        recordingCount={clips.filter((c) => c.clip_type === "recording").length}
        screenshotCount={screenshots.length}
        favoriteCount={clips.filter((c) => c.favorite).length}
        games={sidebarGames}
        storageUsedBytes={storageUsedBytes}
        storageMaxGb={config.storage.max_storage_gb}
        onOpenHelp={() => setHelpOpen(true)}
      />

      <main className="flex-1 overflow-hidden">
        {selectedClip && (
          <ClipEditor
            key={selectedClip.id}
            clip={selectedClip}
            gameIconUrl={gameIcons[selectedClip.game_name] ?? null}
            defaultExportDir={config.storage.clips_dir}
            exportWatermark={config.export_watermark ?? true}
            onToggleExportWatermark={async (enabled) => {
              const next: AppConfig = { ...config, export_watermark: enabled };
              setConfig(next);
              try {
                const saved = await api.saveConfig(next);
                setConfig(saved);
              } catch {
                // keep optimistic UI state
              }
            }}
            onBack={() => {
              setSelectedClip(null);
              setEditorMode(false);
              setEditorDirty(false);
            }}
            hasPrev={prevEditorClip !== null}
            hasNext={nextEditorClip !== null}
            clipPositionLabel={clipPositionLabel}
            onPrevClip={() => {
              if (!prevEditorClip) return;
              setEditorDirty(false);
              setSelectedClip(prevEditorClip);
            }}
            onNextClip={() => {
              if (!nextEditorClip) return;
              setEditorDirty(false);
              setSelectedClip(nextEditorClip);
            }}
            onEditorModeChange={setEditorMode}
            onDirtyChange={setEditorDirty}
            saveActionRef={editorSaveRef}
            onUpdated={refreshClips}
            onNotify={notify}
            onRequestDelete={(clip) => setPendingDelete(clip)}
            onOpenInClippyCut={(clip) => {
              setIncomingStudioClips([clip]);
              setSelectedClip(null);
              setEditorMode(false);
              setEditorDirty(false);
              setActiveTab("clippycut");
            }}
          />
        )}
        {!selectedClip && activeTab === "clippycut" && (
          <ClippyCutView
            clips={clips}
            gameIcons={gameIcons}
            defaultWatermark={config.export_watermark ?? true}
            defaultExportDir={config.storage.clips_dir}
            incomingClips={incomingStudioClips}
            onConsumedIncoming={() => setIncomingStudioClips(null)}
            onDirtyChange={setEditorDirty}
            saveActionRef={editorSaveRef}
            onNotify={notify}
          />
        )}
        {!selectedClip && activeTab === "plugins" && (
          <PluginsView
            gameEventsEnabled={config.game_events?.enabled ?? false}
            onOpenGameEventsSettings={() => {
              setSettingsSection("games");
              setSettingsTab("events");
              setActiveTab("settings");
            }}
            onNotify={notify}
          />
        )}
        {!selectedClip && activeTab === "settings" && (
          <SettingsView
            config={config}
            daemon={daemon}
            clips={clips}
            updateState={updateState}
            initialSection={settingsSection}
            initialTab={settingsTab}
            onInstallUpdate={async () => {
              try {
                await api.installUpdate();
              } catch (e) {
                notify(`Update failed: ${String(e)}`);
              }
            }}
            onConfigSaved={setConfig}
            onClipsChanged={refreshClips}
            onNotify={notify}
            onRerunWizard={() => setConfirmRerunWizard(true)}
            onOpenChangelog={() => {
              setPreviousVersion(null);
              setChangelogOpen(true);
            }}
          />
        )}
        {!selectedClip && activeTab === "screenshots" && (
          <ScreenshotGallery
            screenshots={screenshots}
            gameIcons={gameIcons}
            screenshotHotkey={config.hotkeys.take_screenshot ?? ""}
            onTakeNow={async () => {
              try {
                await api.sendDaemonCommand("take_screenshot");
                setTimeout(refreshClips, 600);
              } catch {
                notify("Clippy Background isn't running yet.");
              }
            }}
            onRename={async (shot, nextTitle) => {
              await api.renameScreenshot(shot.id, nextTitle);
              refreshClips();
              notify("Screenshot renamed");
            }}
            onToggleFavorite={async (shot) => {
              await api.toggleScreenshotFavorite(shot.id, !shot.favorite);
              refreshClips();
            }}
            onDelete={(shot) => setPendingDeleteShot(shot)}
            onCopy={async (shot) => {
              await api.copyClipToClipboard(shot.file_path);
              notify("Copied screenshot file to clipboard");
            }}
          />
        )}
        {(activeTab === "clips" ||
          activeTab === "recordings" ||
          activeTab === "favorites") && (
          <div className={selectedClip ? "hidden" : "h-full"}>
            <ClipLibrary
              active={selectedClip === null}
              clips={clips}
              gameIcons={gameIcons}
              onlyFavorites={activeTab === "favorites"}
              onlyRecordings={activeTab === "recordings"}
              selectedGame={sidebarGame}
              onSelectedGameChange={setSidebarGame}
              saveHotkey={config.hotkeys.save_clip}
              showNotifications={config.capture.show_clip_notification}
              onToggleNotifications={toggleNotifications}
              onOpenClip={(clip, orderedList) => {
                setEditorQueueIds(orderedList.map((c) => c.id));
                setSelectedClip(clip);
              }}
              onRenameClip={async (clip, nextTitle) => {
                await api.renameClip(clip.id, nextTitle);
                refreshClips();
                notify("Clip renamed");
              }}
              onToggleFavorite={async (clip) => {
                await api.toggleFavorite(clip.id, !clip.favorite);
                refreshClips();
              }}
              onUpdateTags={async (clip, tags) => {
                await api.updateClipTags(clip.id, tags);
                refreshClips();
                notify("Updated clip tags");
              }}
              onDeleteClip={(clip) => setPendingDelete(clip)}
              onBulkDeleteClips={async (clipIds) => {
                const res = await api.deleteClipsBulk(clipIds);
                refreshClips();
                notify(
                  `Deleted ${res.deleted_count} ${res.deleted_count === 1 ? "clip" : "clips"} (${formatBytes(res.freed_bytes)} freed)`
                );
              }}
              onBulkFavoriteClips={async (clipIds, favorite) => {
                await api.setFavoritesBulk(clipIds, favorite);
                refreshClips();
                notify(
                  `Added ${clipIds.length} ${clipIds.length === 1 ? "clip" : "clips"} to Favorites`
                );
              }}
              onCopyClip={async (clip) => {
                if (clipHasSavedEdits(clip)) {
                  try {
                    const res = await api.exportClip(clip.id, clip.edits, {
                      target_size: "original",
                      aspect_ratio: clip.edits.aspect_ratio ?? "original",
                      crop_x: clip.edits.crop_x ?? 0.5,
                      split_cam_x: clip.edits.split_cam_x ?? 0.85,
                      split_cam_y: clip.edits.split_cam_y ?? 0.82,
                      speed: clip.edits.speed ?? 1,
                      fade_in_secs: clip.edits.fade_in_secs ?? 0,
                      fade_out_secs: clip.edits.fade_out_secs ?? 0,
                      subtitles:
                        clip.edits.subtitles?.style?.enabled &&
                        (clip.edits.subtitles.words?.length ?? 0) > 0
                          ? clip.edits.subtitles
                          : null,
                      watermark: config.export_watermark ?? true,
                      copy_to_clipboard: true,
                      output_path: null,
                    });
                    notify(
                      `Copied edited clip (${formatBytes(res.file_size_bytes)}) to clipboard`
                    );
                  } catch (e) {
                    notify(`Copy failed: ${String(e)}`);
                  }
                } else {
                  await api.copyClipToClipboard(clip.file_path);
                  notify("Copied clip file to clipboard");
                }
              }}
              onCopyForDiscord={async (clip, targetSize) => {
                try {
                  notify(
                    targetSize === "discord20_mb"
                      ? "Compressing clip under 20 MB for Discord..."
                      : "Compressing clip under 50 MB for Discord..."
                  );
                  const res = await api.exportClip(clip.id, clip.edits, {
                    target_size: targetSize,
                    aspect_ratio: clip.edits.aspect_ratio ?? "original",
                    crop_x: clip.edits.crop_x ?? 0.5,
                    split_cam_x: clip.edits.split_cam_x ?? 0.85,
                    split_cam_y: clip.edits.split_cam_y ?? 0.82,
                    speed: clip.edits.speed ?? 1,
                    fade_in_secs: clip.edits.fade_in_secs ?? 0,
                    fade_out_secs: clip.edits.fade_out_secs ?? 0,
                    subtitles:
                      clip.edits.subtitles?.style?.enabled &&
                      (clip.edits.subtitles.words?.length ?? 0) > 0
                        ? clip.edits.subtitles
                        : null,
                    watermark: config.export_watermark ?? true,
                    copy_to_clipboard: true,
                    output_path: null,
                  });
                  notify(
                    `Copied for Discord (${formatBytes(res.file_size_bytes)}) to clipboard`
                  );
                } catch (e) {
                  notify(`Discord copy failed: ${String(e)}`);
                }
              }}
              onCopyOriginalClip={async (clip) => {
                await api.copyClipToClipboard(clip.file_path);
                notify("Copied original raw file to clipboard");
              }}
              onStitchClips={async (clipIds) => {
                try {
                  const created = await api.stitchSelectedClips(clipIds, "");
                  await refreshClips();
                  setEditorQueueIds([]);
                  setSelectedClip(created);
                  notify(`Stitched ${clipIds.length} clips into montage`);
                } catch (e) {
                  notify(`Stitch failed: ${String(e)}`);
                }
              }}
              onOpenInClippyCut={(selectedList) => {
                setIncomingStudioClips(selectedList);
                setSelectedClip(null);
                setEditorMode(false);
                setEditorDirty(false);
                setActiveTab("clippycut");
              }}
              onImportClips={handleImportClips}
            />
          </div>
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
          try {
            const deleted = await api.deleteClip(target.id);
            if (!deleted) {
              notify("Could not delete clip file (it may be open in another app)");
              return;
            }
            if (selectedClip?.id === target.id) {
              const fallbackNext = nextEditorClip ?? prevEditorClip ?? null;
              setEditorDirty(false);
              setSelectedClip(fallbackNext);
              if (!fallbackNext) setEditorMode(false);
            }
            refreshClips();
            notify("Clip deleted");
          } catch (e) {
            notify(`Delete failed: ${String(e)}`);
          }
        }}
      />

      <ConfirmModal
        open={pendingDeleteShot !== null}
        title="Delete this screenshot?"
        description={
          pendingDeleteShot
            ? `"${pendingDeleteShot.title}" (${formatBytes(pendingDeleteShot.file_size_bytes)}) will be permanently removed from your computer.`
            : ""
        }
        confirmLabel="Delete Screenshot"
        onCancel={() => setPendingDeleteShot(null)}
        onConfirm={async () => {
          if (!pendingDeleteShot) return;
          const target = pendingDeleteShot;
          setPendingDeleteShot(null);
          try {
            await api.deleteScreenshot(target.id);
            refreshClips();
            notify("Screenshot deleted");
          } catch (e) {
            notify(`Delete failed: ${String(e)}`);
          }
        }}
      />

      {/* Unsaved Edits Prompt on Tab Switch or Window Close */}
      {pendingNav !== null && (
        <div
          role="dialog"
          aria-modal="true"
          aria-label="Unsaved changes"
          onClick={() => setPendingNav(null)}
          className="fixed inset-0 z-50 bg-black/70 backdrop-blur-sm flex items-center justify-center p-4"
        >
          <div
            onClick={(e) => e.stopPropagation()}
            className="w-full max-w-md rounded-2xl bg-surface-1 border border-zinc-800 shadow-2xl p-6 space-y-5"
          >
            <div className="flex items-start gap-3.5">
              <div className="w-10 h-10 rounded-xl bg-amber-500/15 text-amber-400 flex items-center justify-center shrink-0">
                <AlertTriangle className="w-5 h-5" />
              </div>
              <div>
                <h3 className="font-brand-black text-lg text-white">
                  {pendingNav.type === "close"
                    ? "Unsaved edits before closing"
                    : "Unsaved changes"}
                </h3>
                <p className="text-xs text-zinc-400 mt-1 leading-relaxed">
                  You have unsaved edits on your open{" "}
                  {selectedClip ? "clip" : "project"}. Save them before{" "}
                  {pendingNav.type === "close"
                    ? "closing Clippy?"
                    : selectedClip
                    ? "leaving this clip?"
                    : "leaving the Video Editor?"}
                </p>
              </div>
            </div>

            <div className="flex items-center justify-end gap-2">
              <button
                type="button"
                onClick={() => setPendingNav(null)}
                className="px-3.5 py-2 rounded-xl bg-surface-2 hover:bg-surface-3 border border-zinc-800 text-xs font-semibold text-zinc-300 transition-colors"
              >
                Cancel
              </button>
              <button
                type="button"
                onClick={async () => {
                  const action = pendingNav;
                  setPendingNav(null);
                  setEditorDirty(false);
                  editorDirtyRef.current = false;
                  if (action.type === "close") {
                    bypassCloseRef.current = true;
                    await getCurrentWindow().destroy();
                  } else {
                    setSelectedClip(null);
                    setEditorMode(false);
                    setActiveTab(action.tab);
                  }
                }}
                className="px-3.5 py-2 rounded-xl bg-rose-600/15 hover:bg-rose-600/25 border border-rose-500/35 text-xs font-semibold text-rose-300 transition-colors"
              >
                Discard
              </button>
              <button
                type="button"
                onClick={async () => {
                  const action = pendingNav;
                  const ok = editorSaveRef.current
                    ? await editorSaveRef.current()
                    : true;
                  if (!ok) return;
                  setPendingNav(null);
                  setEditorDirty(false);
                  editorDirtyRef.current = false;
                  if (action.type === "close") {
                    bypassCloseRef.current = true;
                    await getCurrentWindow().destroy();
                  } else {
                    setSelectedClip(null);
                    setEditorMode(false);
                    setActiveTab(action.tab);
                  }
                }}
                className="px-4 py-2 rounded-xl bg-accent hover:bg-accent-hover text-xs font-semibold text-white transition-colors shadow-sm shadow-accent/25"
              >
                {pendingNav.type === "close" ? "Save & Close" : "Save & Leave"}
              </button>
            </div>
          </div>
        </div>
      )}

      <ConfirmModal
        open={confirmRerunWizard}
        title="Re-run the Setup Wizard?"
        description="This walks you through your capture quality, audio devices, and storage location again. None of your existing clips or screenshots will be deleted."
        confirmLabel="Run Setup Wizard"
        danger={false}
        onCancel={() => setConfirmRerunWizard(false)}
        onConfirm={() => {
          setConfirmRerunWizard(false);
          setShowWizard(true);
        }}
      />

      <ChangelogModal
        open={changelogOpen && !showWizard}
        currentVersion={appVersion || "0.1.14"}
        previousVersion={previousVersion}
        onClose={() => setChangelogOpen(false)}
      />

      <HelpModal
        open={helpOpen}
        appVersion={appVersion}
        onClose={() => setHelpOpen(false)}
        onNotify={notify}
        onOpenSettings={(section, tab) => {
          if ((selectedClip || activeTab === "clippycut") && editorDirty) {
            setPendingNav({ type: "tab", tab: "settings" });
            return;
          }
          setSelectedClip(null);
          setEditorMode(false);
          setEditorDirty(false);
          setSettingsSection(section);
          setSettingsTab(tab);
          setActiveTab("settings");
        }}
      />

      <Toast message={toastMsg} visible={toastVisible} isError={toastIsError} />
    </div>
  );
}
export default App;
