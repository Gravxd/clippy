export type ChangeKind = "added" | "improved" | "fixed";

export interface ChangeEntry {
  kind: ChangeKind;
  text: string;
}

export interface ReleaseNotes {
  version: string;
  date: string;
  headline: string;
  changes: ChangeEntry[];
}

export const CHANGELOG: ReleaseNotes[] = [
  {
    version: "0.1.17",
    date: "Latest",
    headline: "Background Performance & Memory Optimization",
    changes: [
      {
        kind: "improved",
        text: "Heavily optimized the background capture and hardware encoding pipeline (single-flush GPU submission, cached video processor & HDR views, zero-blit static frame reuse, and high-resolution frame pacing) for significantly lower CPU usage while gaming and idle.",
      },
      {
        kind: "improved",
        text: "Switched the daemon main loop, global hotkeys, IPC server, Discord Rich Presence, offline voice trigger, and microphone capture to event-driven waits, cutting idle background wakeups down to near zero.",
      },
      {
        kind: "improved",
        text: "Rebuilt the replay video ring buffer with recycled 2 MB slabs and coalesced audio chunks to eliminate long-uptime heap fragmentation and reduce background RAM overhead.",
      },
      {
        kind: "fixed",
        text: "Fixed false dropped-frame counts caused by Windows timer granularity, skipped unnecessary GPU work while paused, and paused the Windows speech engine automatically when muted or idle.",
      },
    ],
  },
  {
    version: "0.1.16",
    date: "Previous",
    headline: "Full Keyboard & Numpad Keybinds + Alt-Tab Capture Recovery",
    changes: [
      {
        kind: "fixed",
        text: "Fixed keybind recording for full-size, UK/ISO, and numpad keys (including Numpad *, +, -, /, ., Print Screen, Scroll Lock, Arrow keys, and F13–F24) — even when another app or overlay is already using the same shortcut.",
      },
      {
        kind: "improved",
        text: "Keybinds now display clean labels everywhere in Clippy (like Numpad * and PrtSc), and Mic Push-to-Talk supports the same full key list.",
      },
      {
        kind: "improved",
        text: "Added automatic capture recovery if a game window stops sending frames after minimizing and tabbing back in, plus a quick tip in Help & Feedback for keeping games live while tabbed out.",
      },
    ],
  },
  {
    version: "0.1.15",
    date: "Previous",
    headline: "Smoother Game Window Capture, Copy Debug Info & Plugins Page Polish",
    changes: [
      {
        kind: "added",
        text: "Copy Debug Info in Help & Feedback: copy your Clippy version, Windows build, CPU, GPU, RAM, encoder, and capture settings in one click for bug reports — no usernames, file paths, or personal info included.",
      },
      {
        kind: "improved",
        text: "Cleaned up the Plugins page layout so the Stream Deck and FiveM cards sit evenly with uncluttered headers and buttons.",
      },
      {
        kind: "improved",
        text: "Improved capture reliability across NVIDIA, AMD, Intel, and multi-GPU PCs, with smoother HDR display switching and automatic recovery if a graphics driver resets mid-game.",
      },
      {
        kind: "fixed",
        text: "Fixed rare Game Window capture glitches during heavy game launches, prevented duplicate capture sessions from ever overlapping, and improved frame sync for cleaner replays.",
      },
    ],
  },
  {
    version: "0.1.14",
    date: "Previous",
    headline: "FiveM Game Events (Beta), Native Rust Voice Engine, Updater & Reliability Hardening",
    changes: [
      {
        kind: "added",
        text: "FiveM Game Events (Beta): opt-in automatic clipping (or timeline bookmarks during Full Session Recording) for kills and deaths on servers running Clippy's open-source clippy_fivem server resource (github.com/Gravxd/clippy_fivem). Includes violet Game Event cards & Library filter, searchable event metadata (weapon, server ID, location, job/org), toggleable event sound, configurable clip cooldown, 1-click Blocked Servers, and Setup Wizard opt-in.",
      },
      {
        kind: "improved",
        text: "Replaced the hidden PowerShell speech helper with a direct native Rust Win32 SAPI 5 engine (zero background PowerShell child processes, lower idle RAM, and cleaner antivirus compatibility) and replaced PowerShell in Whisper downloads with System32 curl/tar.",
      },
      {
        kind: "improved",
        text: "Fresh installs now default Capture Source to Game Window (keeping Discord, desktop, and notifications private when Alt+Tabbed) and default the Save Clip keybind to F12. Existing users keep their chosen settings.",
      },
      {
        kind: "improved",
        text: "Installed Games now caches across Settings visits for instant 0 ms reopening, remembers failed cover lookups for the session, and tightens FiveM registry detection so third-party utilities aren't listed as games.",
      },
      {
        kind: "fixed",
        text: "Auto-updater reliability fixes: removed the 12 s whole-download timeout that broke updates on connections under ~43 Mbps, wrote a UTF-8 BOM + try/finally relaunch so non-ASCII Windows usernames update cleanly, and authenticated daemon shutdown so recordings finish flushing before replacing binaries.",
      },
      {
        kind: "fixed",
        text: "Data-loss and crash-safety fixes across exports, disk session muxing, config saves, Video Editor autosave races, and GPU/COM resource cleanup, plus FiveM Discord Rich Presence now displays the official FiveM icon instead of GTA V.",
      },
    ],
  },
  {
    version: "0.1.13",
    date: "Previous",
    headline: "Video Editor Studio, Instant Saving-to-Saved Notification, Single-File Full Sessions & Whisper Voice Verification",
    changes: [
      {
        kind: "added",
        text: "Video Editor (Multi-Clip Studio): non-destructive multi-clip timeline with virtualized Media Bin (game filter, favorites, bulk add, and external video/audio/PNG import), dual A/B gapless preview, 20 transitions with live preview, smooth animated zoom & pan keyframes (plus 1-click Zoom Punch), draggable text & image overlays with center snap, project-wide local Whisper Auto-Captions, expandable Game / Discord / Mic track sub-lanes, multi-lane Music & SFX with waveforms & auto-lowering, Beat Markers (M), TikTok/Shorts/Reels safe-zone guides, 2s autosave, Cancel Export, and .EDL export for Premiere & DaVinci Resolve.",
      },
      {
        kind: "added",
        text: "Instant live-morphing notifications: pressing your Save Clip keybind (or stopping a recording) now glides the dark-glass pill in immediately with \"Saving Clip...\" and an animated violet spinner, then smoothly morphs in-place into \"Clip Saved\" with an emerald checkmark once saved.",
      },
      {
        kind: "added",
        text: "Single-file Full Session Recording: added an \"Off (1 file)\" split option so entire multi-hour game sessions can auto-record into one continuous crash-safe file, plus a quick Auto-Record Full Game Sessions toggle right under Clip Length in Settings → Capture.",
      },
      {
        kind: "added",
        text: "Quick Edit upgrades: privacy blur boxes, speed controls, audio fade-in/out, Split-Cam vertical framing, and updated Discord size presets (Free <20 MB, Nitro Basic <50 MB, High <100 MB, Full Quality).",
      },
      {
        kind: "improved",
        text: "Two-stage Offline Voice Command pairs SAPI detection with local Whisper verification to cut out false triggers during Discord chat while keeping responsive pickup.",
      },
      {
        kind: "improved",
        text: "Updated export watermark with the Clippy logo positioned cleanly above Discord/player controls, redesigned full-width 2-column Plugins page, direct Settings links inside Help & Feedback FAQs, 1-frame (←/→) stepping in Quick Edit, and Stream Deck plugin v0.1.8 with IPC token auth.",
      },
      {
        kind: "fixed",
        text: "Fixed the sidebar Storage usage not matching the Settings → Storage total, copying a trimmed clip copying the raw untrimmed file, and Full Session Recording not stopping immediately when turned off mid-game or switching directly between games.",
      },
    ],
  },
  {
    version: "0.1.12",
    date: "Previous",
    headline: "Continuous Replay Buffer, Running-App Overrides, 10x Faster Editor Timeline & Clip Browsing",
    changes: [
      {
        kind: "added",
        text: "Next & Previous clip navigation buttons (plus Alt+Left / Alt+Right shortcuts) right in the Clip Editor header so you can step straight through your filtered clips. Deleting a clip inside the editor automatically advances to the next one.",
      },
      {
        kind: "improved",
        text: "Continuous replay buffer: clicking between apps, Alt+Tabbing out of fullscreen games, or audio source updates no longer reset or wipe your rolling clip buffer.",
      },
      {
        kind: "improved",
        text: "Per-application overrides now activate whenever an override app is running (regardless of window focus). If multiple override apps are running at the same time, the running app with the highest override settings takes priority.",
      },
      {
        kind: "improved",
        text: "Over 10x faster Clip Editor timeline loading: filmstrip thumbnails now use direct keyframe seeks (under 400ms even on multi-minute clips) and multi-track audio waveforms generate in parallel.",
      },
      {
        kind: "improved",
        text: "Library scroll position and active search, sort, and tag filters are now preserved when opening a clip and clicking Back.",
      },
      {
        kind: "improved",
        text: "Saving a trimmed clip now updates its library thumbnail to the trimmed start frame, displays the trimmed duration on the card, and opens the player directly at the trimmed start frame.",
      },
      {
        kind: "fixed",
        text: "Fixed a capture-restart loop when Discord ran multiple root processes by deterministically selecting Discord's main process tree and only scanning comms processes when separate Discord audio is enabled.",
      },
      {
        kind: "fixed",
        text: "Fixed Offline Voice Command false triggers during normal Discord conversation by adding a zero-RAM wildcard garbage sink, removing loose aliases, and scoring real phrase words without wildcard confidence inflation.",
      },
    ],
  },
  {
    version: "0.1.11",
    date: "Previous",
    headline: "Smart Full Screen Capture, Live Capture Switcher, Installed Game Cards & Library Upgrades",
    changes: [
      {
        kind: "added",
        text: "Smart Full Screen capture is now the default so overlays and notifications show up naturally, following whichever monitor your game is on while keeping game tagging, Discord Rich Presence, and Clippy's own overlays hidden from recordings. Switch between Full Screen and Game Window anytime in Settings → Capture.",
      },
      {
        kind: "added",
        text: "Clickable TitleBar capture switcher: click the live \"Clipping\" status to switch instantly between Auto, Whole Screen (any monitor), or any open window like FiveM or Discord.",
      },
      {
        kind: "added",
        text: "Auto-detected Installed Game Cards in Settings → Games across Steam, Epic, Rockstar, Xbox Game Pass, Ubisoft, EA, Battle.net, GOG, Riot, FiveM, and Roblox, with cover art and 1-click per-game quality overrides without launching the game first.",
      },
      {
        kind: "added",
        text: "Import external clips (.mp4, .mkv, .webm, .mov, .avi) via the Import button or by dragging and dropping files straight onto your Clip Library.",
      },
      {
        kind: "added",
        text: "Library power shortcuts: press Ctrl+A to select all filtered clips, or right-click any game tab to Select All, Favorite All, Delete Non-Favorites, or Delete All clips for that game.",
      },
      {
        kind: "added",
        text: "Editor Bookmarks menu: jump directly to saved markers and click Save ±15s to create a standalone lossless highlight clip without modifying your original Full Session recording.",
      },
      {
        kind: "added",
        text: "Added an Automatically Check for Updates toggle in Settings → System (on by default; fails silently when offline so it never interrupts you).",
      },
      {
        kind: "improved",
        text: "Reorganized Settings with horizontal underline sub-tabs (including separate Output and Microphone views) and upgraded the left Sidebar with quick-jump Games, Recordings, and a live Storage meter.",
      },
      {
        kind: "fixed",
        text: "Fixed 720p/1080p clips appearing small inside a black box during fullscreen playback on 1440p/4K monitors in the Clip Editor.",
      },
      {
        kind: "fixed",
        text: "Fixed Offline Voice Command accidentally triggering on partial phrases (like \"clip that\" when your wake phrase is \"leo clip that\") and added automatic recovery after sleep or mic changes.",
      },
    ],
  },
  {
    version: "0.1.10",
    date: "Previous",
    headline: "Crash-Safe Disk Streaming, AMD/Intel Export Support, Help Modal & Security Hardening",
    changes: [
      {
        kind: "improved",
        text: "Full Session Recording and Manual Long Recording now stream straight to disk every 1.5s instead of holding long recordings in RAM, with automatic crash recovery on startup if your PC restarts unexpectedly.",
      },
      {
        kind: "fixed",
        text: "Clip exports and montage stitching now support AMD (AMF), Intel (Quick Sync), and automatic CPU (x264) fallback instead of requiring NVIDIA NVENC.",
      },
      {
        kind: "fixed",
        text: "Fixed the auto-updater sometimes requiring a second restart when multiple versions behind (now supersedes older staged downloads and safely swaps locked binaries on Windows).",
      },
      {
        kind: "fixed",
        text: "Fixed a crash in the GIF Maker when selecting a start time near the very end of a clip.",
      },
      {
        kind: "added",
        text: "Audio-only & per-channel export in the Clip Editor — export your trimmed mix or any single audio track (Game, Discord, Mic) as MP3 (320k), OGG, WAV, M4A, or FLAC.",
      },
      {
        kind: "added",
        text: "Added a Help & Feedback (?) button in the sidebar linking straight to feature requests, ideas, and bug reports.",
      },
      {
        kind: "improved",
        text: "Refreshed the UI to a cleaner, zero-glow native dark charcoal theme with grouped inline Settings controls, / and Ctrl+K Settings search, and a cleaner Stream Deck Plugins page.",
      },
      {
        kind: "improved",
        text: "Smarter game detection now distinguishes real 3D games from Windows overlays and desktop apps (so Snipping Tool, browsers, and maximized utilities fall back cleanly to Desktop instead of being detected as games).",
      },
      {
        kind: "improved",
        text: "Made Offline Voice Command significantly more responsive to fast or casual speech (better mid-sentence matching, tuned confidence thresholds, accent/locale fallback, and disabled background-noise drift).",
      },
      {
        kind: "improved",
        text: "Moved the Blur tab into Editor Mode so Quick View stays clean and spacious while saved blur boxes still preview and export everywhere.",
      },
      {
        kind: "improved",
        text: "Hardened app security with SHA-256 verification for Whisper downloads and bundled FFmpeg, strict Content Security Policy, updater manifest checks, and browser CSRF protection on local IPC.",
      },
    ],
  },
  {
    version: "0.1.9",
    date: "Previous",
    headline: "GIF Maker, Grab Frame, Voice Command, Custom Save Sound & Whisper Turbo",
    changes: [
      {
        kind: "added",
        text: "GIF Maker in the Clip Editor: turn any 1s–10s clip moment into a crisp looping GIF with optional Top/Bottom caption text and one-click Copy GIF for Discord.",
      },
      {
        kind: "added",
        text: "Grab Frame button in the Clip Editor to export the current frame (including blur boxes, subtitles, or caption text) as a PNG straight into Screenshots and your clipboard.",
      },
      {
        kind: "added",
        text: "Multiple / secondary Save Clip keybinds so you can clip with both keyboard and mouse shortcuts.",
      },
      {
        kind: "added",
        text: "Custom Clip-Saved Sound picker in Settings → Capture (supports .wav, .mp3, .ogg, .m4a, .flac with a Test preview button).",
      },
      {
        kind: "added",
        text: "Offline Voice Clip Command (Beta, off by default): say \"Clippy clip that\" hands-free to save a clip using Windows' built-in offline speech engine.",
      },
      {
        kind: "improved",
        text: "Upgraded Auto Subtitles with Whisper Large-v3-Turbo (547 MB on-demand), 5-beam decoding, and dynamic speech leveling for much better accent and slang accuracy.",
      },
      {
        kind: "fixed",
        text: "Fixed the Video Quality bitrate slider jumping while dragging and added one-click Compact / Recommended / High / Ultra bitrate presets tailored to each resolution and framerate.",
      },
      {
        kind: "improved",
        text: "Updated the Accessibility icon in Settings and moved System to the bottom of the Settings sidebar.",
      },
    ],
  },
  {
    version: "0.1.8",
    date: "Previous",
    headline: "Discord Rich Presence, Full Session Recording, Blur Boxes & Mouse Keybinds",
    changes: [
      {
        kind: "added",
        text: "Discord Rich Presence showing the game you're clipping with official game art, a Clippy badge, and a Download Clippy button (toggleable in Settings → System & Setup Wizard).",
      },
      {
        kind: "added",
        text: "Full Session Recording with configurable auto-split intervals (5m–60m) that records from game launch to close and saves cleanly even if you exit mid-interval.",
      },
      {
        kind: "added",
        text: "Draggable Blur boxes in the Clip Editor (Frosted blur or Solid fill) baked directly into exported MP4 clips.",
      },
      {
        kind: "added",
        text: "Mouse button keybind support (Mouse3, Mouse4, Mouse5, plus modifier combos) for global clip shortcuts and Push-to-Talk.",
      },
      {
        kind: "added",
        text: "Only Capture While a Game Is Running option (0% GPU on Desktop, resumes automatically when a game launches).",
      },
      {
        kind: "improved",
        text: "Redesigned Settings search into a Ctrl+K command palette that jumps straight to and highlights the exact setting you searched for.",
      },
      {
        kind: "improved",
        text: "Installed Stream Deck plugins now auto-sync silently whenever Clippy updates.",
      },
    ],
  },
  {
    version: "0.1.7",
    date: "Previous",
    headline: "Window Close & Focus Fixes, Persistent Subtitles & Win Keybinds",
    changes: [
      {
        kind: "fixed",
        text: "Fixed the window close (X) button after adding the unsaved-changes guard.",
      },
      {
        kind: "fixed",
        text: "Clippy now reliably raises and focuses its window after finishing an auto-update or waking from a single-instance launch.",
      },
      {
        kind: "fixed",
        text: "Generated subtitles and styling now save with your clip and trigger the unsaved-changes prompt if you navigate away.",
      },
      {
        kind: "added",
        text: "Windows key (Win) modifier support in keybind recording (e.g. Win+Alt+S).",
      },
      {
        kind: "improved",
        text: "Moved Copy and Delete buttons onto the timestamp row on library cards so clip titles never get cut off early.",
      },
      {
        kind: "improved",
        text: "Resized Stream Deck action list icons to match Elgato's native full-size transparent style (update plugin in the Plugins tab).",
      },
    ],
  },
  {
    version: "0.1.6",
    date: "Previous",
    headline: "Stream Deck Screenshot & Bookmark Keys + Lower Memory Usage",
    changes: [
      {
        kind: "added",
        text: "Added Take Screenshot and Add Bookmark actions to the Elgato Stream Deck plugin (update in the Plugins tab).",
      },
      {
        kind: "improved",
        text: "Lowered Clippy Background RAM usage by skipping silent audio chunks in the replay buffer and freeing memory cleanly on reset.",
      },
      {
        kind: "improved",
        text: "Added a confirmation dialog before re-running the Setup Wizard so it can't be triggered by accident.",
      },
      {
        kind: "fixed",
        text: "Hardened replay buffer eviction so RAM stays strictly capped to your chosen clip length on all GPU drivers.",
      },
    ],
  },
  {
    version: "0.1.5",
    date: "Previous",
    headline: "Multi-Track Editor, Stream Deck Plugin, New Logo & 4K Capture",
    changes: [
      {
        kind: "added",
        text: "New Plugins tab with 1-click Elgato Stream Deck plugin — Take Clip and Record Toggle keys with a live recording timer.",
      },
      {
        kind: "added",
        text: "Premiere-style Editor Mode — collapsible sidebar, resizable multi-track timeline dock, per-track waveforms, live playback meters, middle-section split & cut, fullscreen video preview, and unsaved-changes prompts.",
      },
      {
        kind: "added",
        text: "4K (2160p) capture preset, Per-Game quality tiers (Standard / High / Ultra Mbps), and sharper H.264 High Profile + BT.709 color encoding.",
      },
      {
        kind: "added",
        text: "Library Sessions grouping, relative timestamps with full-date tooltips, All / Clips / Recordings filter, sorting, custom Clip Tags, and Multi-Select bulk actions.",
      },
      {
        kind: "added",
        text: "Live WASAPI audio meters in Settings → Audio, Mic Noise Gate, optional Push-to-Talk, and a 1-click Discord / Voice Chat toggle in the editor.",
      },
      {
        kind: "added",
        text: "Custom storage limit (GB), Space Used by Game bar, Manual Cleanup by game & timeframe, Save As export browse dialog, and Smooth Audio Fade In / Out.",
      },
      {
        kind: "improved",
        text: "Refreshed Clippy Bold-C logo across the app, taskbar, system tray, in-game toast, Stream Deck icons, and Windows installer.",
      },
      {
        kind: "improved",
        text: "Unclogged multi-device audio pickers (e.g. Wave Link), auto-selected default Windows audio in Setup Wizard, and Bookmark keybind unset by default.",
      },
      {
        kind: "fixed",
        text: "Fixed toggle switch thumb alignment across all UI scale percentages.",
      },
    ],
  },
  {
    version: "0.1.4",
    date: "Previous",
    headline: "Game Icons, Smooth Updates & UI Polish",
    changes: [
      {
        kind: "added",
        text: "Real game icons extracted locally for Library filter pills, clip cards, and the top bar.",
      },
      {
        kind: "added",
        text: "Separate System & Accessibility tabs, rotating AppData diagnostic logs, and smooth 80%–125% Interface Scale slider.",
      },
      {
        kind: "improved",
        text: "Interactive Check for Updates states, instant optimistic Pause/Resume feedback, and longer in-game clip toast visibility.",
      },
      {
        kind: "fixed",
        text: "Fixed hardware encoder session leak when changing settings repeatedly and prevented settings changes from interrupting active capture unnecessarily.",
      },
    ],
  },
];

export function compareVersions(a: string, b: string): number {
  const pa = a.replace(/^v/i, "").split(".").map((n) => parseInt(n, 10) || 0);
  const pb = b.replace(/^v/i, "").split(".").map((n) => parseInt(n, 10) || 0);
  for (let i = 0; i < Math.max(pa.length, pb.length); i++) {
    const diff = (pa[i] ?? 0) - (pb[i] ?? 0);
    if (diff !== 0) return diff;
  }
  return 0;
}
