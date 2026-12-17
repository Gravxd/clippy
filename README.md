<p align="center">
  <img src="docs/logo.png" alt="Clippy Logo" width="88" height="88" />
</p>

<h1 align="center">CLIPPY</h1>

<p align="center">
  <strong>Clipping done simply.</strong><br/>
  A fast, lightweight Windows 11 game clipper — built as a clean, performance-first alternative to Medal and SteelSeries Moments.
</p>

<p align="center">
  <a href="https://github.com/Gravxd/clippy/releases/latest/download/Clippy-Setup.exe">
    <img alt="Download Clippy for Windows 11" src="docs/download-button.svg" width="340" />
  </a>
  <br/>
  <sub><a href="https://github.com/Gravxd/clippy/releases/latest">View release notes &amp; all downloads</a></sub>
</p>

<p align="center">
  <img alt="Platform" src="https://img.shields.io/badge/Platform-Windows%2011-0078D6?style=flat-square&logo=windows11&logoColor=white" />
  <img alt="Cost" src="https://img.shields.io/badge/Free%20%26%20Open%20Source-No%20Accounts-7C5CFF?style=flat-square" />
  <img alt="License" src="https://img.shields.io/badge/License-GPL--3.0-34D399?style=flat-square" />
</p>

---

## Quick Download & Install

1. Click **[Download Clippy for Windows 11](https://github.com/Gravxd/clippy/releases/latest/download/Clippy-Setup.exe)** — everything you need is built in (no zip files, no extra downloads, no manual setup).
2. Run the installer (installs in seconds with no admin prompt required) and pick your quality, storage drive, audio devices, and clip keybind in the quick setup wizard.
3. Future updates download and install smoothly on startup, with a clean **What's New** summary after updating.

---

<p align="center">
  <img src="docs/screenshots/library.jpg" alt="Clippy Library View" width="100%" />
</p>

## Why Clippy?

Most game clippers eat gigabytes of memory, clutter your PC with background services, and get in the way while you're playing.

**Clippy** stays fast, clean, and out of your way:
- **Lightweight while you play** — Capture runs quietly in `Clippy Background`, while the library window uses zero memory whenever it's closed.
- **No wasted SSD wear** — Your recent gameplay stays in memory and only writes to your drive when you actually save a clip.
- **Private & local** — No accounts, no forced cloud uploads, and no clutter. All your clips and screenshots stay right on your PC, organized and ready to edit or share in seconds.

---

## Features

### Clipping, Recording & Screenshots
- **Smart Full Screen & Live Capture Switcher** — Captures your game's monitor in full screen by default so overlays and notifications show up naturally (while keeping Clippy's own toast and `REC` indicator hidden from recordings), or switch to **Game Window** anytime. Click the live **Clipping** badge in the title bar to switch between **Auto**, **Whole Screen** (any monitor), or any open window like FiveM or Discord on the fly.
- **Continuous Replay Buffer** — Save the last `15s`, `30s`, `1m`, `2m`, `3m`, `5m`, or `10m` with a single keypress, from balanced `720p · 60fps` up to `1080p`, `1440p`, `4K (2160p)`, or `Native` at `120fps` with per-resolution bitrate presets. Clicking between apps, Alt+Tabbing out of fullscreen games, or audio source updates keep your rolling buffer continuous without resetting.
- **Full Session & Long Recording** — Record entire gaming sessions automatically from game launch to close with configurable split intervals (`5m`–`60m`), or use a manual **Hold** / **Tap** shortcut with an optional corner `REC` timer badge. Streams straight to disk with crash recovery so you never lose footage if your PC restarts unexpectedly.
- **Elgato Stream Deck Plugin** — 1-click Stream Deck integration built right into the **Plugins** tab with **Take Clip**, **Record Toggle** (with live active state & timer), **Take Screenshot**, and **Add Bookmark** keys, kept automatically in sync on update.
- **Multiple Keybinds, Mouse & Controller Shortcuts** — Bind primary and secondary Save Clip shortcuts using keyboard keys, `Win` combos, side mouse buttons (`Mouse3` / `Mouse4` / `Mouse5`), or an Xbox / controller combo (`LB + RB + Back`, `Back + Y`, etc.).
- **Offline Voice Clip Command *(Beta)*** — Optional hands-free clipping (off by default): say *"Clippy clip that"* (or your own custom wake phrase) using Windows' built-in offline speech engine, with a zero-RAM conversation filter and automatic recovery after sleep or mic changes.
- **Instant Screenshots & Frame Grab** — Dedicated **Screenshots** tab for full-resolution captures, plus a **Grab Frame** button in the editor to export any video frame (with blur boxes, subtitles, or captions) straight to Screenshots and your clipboard.
- **Installed Game Cards, Running-App Overrides & Discord Rich Presence** — Automatically discovers installed games across Steam, Epic, Rockstar, Xbox Game Pass, Ubisoft, EA, Battle.net, GOG, Riot, FiveM, and Roblox with cover art for 1-click per-game quality overrides without launching the game first. Overrides activate whenever an override app is running (independent of window focus, prioritizing the highest running override), alongside optional **Only Capture While a Game Is Running** mode (`0%` GPU on desktop), **Ignored Apps**, and **Discord Rich Presence**.
- **Vibrant HDR Colors Automatically** — Playing with Windows 11 HDR enabled? Clippy automatically converts HDR gameplay into accurate, vibrant colors instead of washed-out clips.
- **Subtle Alerts & Custom Save Sound** — Clean dark popup in whichever screen corner you choose, paired with Clippy's default chime or your own custom `.wav` / `.mp3` / `.ogg` / `.m4a` / `.flac` sound with adjustable volume.

### Multi-Track Audio & App Filtering
- **Separate Audio Tracks & Live Meters** — Pick one or multiple Output devices (e.g., Game + Chat channels) and Input devices (Microphones) with live audio meters, clean multi-device search (great for setups like Elgato Wave Link), and a 1-click **Discord / Voice Chat** toggle right in the clip editor.
- **Mic Noise Gate & Push-to-Talk** — Keep keyboard clatter and background hum out of your mic track with an adjustable noise gate or optional Push-to-Talk key (keyboard or mouse button).
- **Mute Background Music & Browsers** — Toggle **Record Game Audio Only** or 1-click mute **YouTube Music / Chrome**, **Spotify**, **Edge**, **Firefox**, or **Brave** so background music never ruins a clip — no virtual audio cables needed.
- **Isolate Discord** — Optionally keep Discord on its own separate audio track so you can mute or rebalance friends anytime after clipping.

### Built-In Clip Editor
- **Quick View, Multi-Track Editor & Fast Clip Browsing** — Trim and share in seconds, step straight through clips with **Next / Previous** buttons (`Alt+Left` / `Alt+Right`) while preserving your library scroll position on Back, or click **Editor Mode** to collapse the sidebar and open a resizable multi-track timeline with stacked **Video + individual Audio tracks**, per-track waveforms, live playback meters, middle-section **Split & Cut**, and true full-bleed fullscreen playback.
- **Fast Filmstrip, Waveform & Smart Trim Previews** — Direct keyframe-seek filmstrip rendering and parallel multi-track waveforms load even multi-minute recordings in under half a second. Saving a trimmed clip automatically updates its library thumbnail, shows the trimmed duration on the card, and opens playback directly at your trimmed start frame.
- **Bookmarks & 1-Click Highlight Extraction** — Jump straight to saved timestamps from the header **Bookmarks** menu and click **Save ±15s** to create a standalone lossless highlight clip without modifying your original Full Session recording.
- **Live Multi-Track Audio Mixer** — Mute, Solo, hide silent channels, or rebalance every audio device in real time without touching your original clip file.
- **Blur Boxes** — Draw draggable **Frosted** or **Solid** blur boxes in Editor Mode to cover chat windows, usernames, or notifications before sharing.
- **GIF Maker, Grab Frame & Audio-Only Export** — Turn any `1s`–`10s` moment into a looping GIF with optional top/bottom captions, grab a single PNG frame straight into Screenshots, or export trimmed audio (your full mixer balance or any single isolated channel) as `MP3`, `OGG`, `WAV`, `M4A`, or `FLAC`.
- **Playback Speed, Smooth Fades & Undo/Redo** — Slow-mo or speed up clips (`0.25x`–`2x`), toggle smooth **Audio Fade In / Out**, undo/redo freely (`Ctrl+Z` / `Ctrl+Y`), and never lose work thanks to unsaved-changes prompts.
- **Auto Subtitles *(Beta)*** — Generate animated word-by-word captions locally on your PC (with Fast, Balanced, or **Whisper Large-v3-Turbo** accuracy), customizable styles, fonts, highlight colors, text size, placement, and quick word editing.
- **Vertical & Square Crops** — Switch between **16:9 Landscape**, **9:16 Vertical (TikTok / Shorts / Reels)**, and **1:1 Square** with a live crop guide.
- **Organized Library, Drag-and-Drop Import & Montages** — Automatically groups consecutive clips into visual **Gaming Sessions**, filters by **All / Clips / Recordings**, game, or custom tags, supports importing external videos (`.mp4`, `.mkv`, `.webm`, `.mov`, `.avi`) via button or drag-and-drop, right-click actions on any game tab, `Ctrl+A` select-all, bulk delete/favorite, and **Clip Stitching** into highlight montages.
- **Quick Sharing & Export** — Rename clips inline (`Enter` to save), right-click for quick actions, browse where to save exports at Original quality or compact sizes (`10 MB` / `25 MB` / `50 MB`) with automatic GPU + CPU encoder fallback, or **Copy File** straight to your clipboard to paste anywhere.

### Easy Management, System & Accessibility
- **Refined Navigation & Ctrl+K / `/` Settings Search** — Quick-jump **Games**, **Recordings**, and a live **Storage** meter in the sidebar, clean horizontal sub-tabs across Settings, and a command palette (`Ctrl+K` or `/`) to jump straight to any option.
- **Visual Storage & Manual Cleanup** — Pick any drive with live capacity bars, view **Space Used by Game**, set a preset or custom GB storage cap, and manually clean up old clips by game and timeframe while keeping favorites safe.
- **System, Help & Accessibility** — Windows startup & minimized tray options, Reduced Motion, High-Contrast Borders, a smooth **Interface Scale slider (`80%`–`125%`)**, single-window focus handling, built-in diagnostic logs, in-app **Help & Feedback** modal, and optional automatic background update checks (fails silently when offline).

<p align="center">
  <img src="docs/screenshots/editor.jpg" alt="Clippy Clip Editor, Audio Waveform, and Mixer" width="100%" />
</p>

---

## Feedback & Suggestions

- **Have an idea?** [Submit a Feature Suggestion](https://github.com/Gravxd/clippy/issues/new?template=suggestion.yml) or drop a **👍** on [existing suggestions](https://github.com/Gravxd/clippy/issues?q=is%3Aissue+is%3Aopen+label%3Aenhancement+sort%3Areactions-%2B1-desc) to upvote them.
- **Found a bug?** [Report a Bug](https://github.com/Gravxd/clippy/issues/new?template=bug_report.yml).

---

## License

**[GNU General Public License v3.0 (GPL-3.0)](LICENSE)** — Published by **Grav**.

You are free to use, fork, study, and modify Clippy. Any redistributed or modified versions must remain open-source under the same GPL-3.0 license with attribution.
