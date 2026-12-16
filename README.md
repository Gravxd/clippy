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

1. Click **[Download Clippy for Windows 11](https://github.com/Gravxd/clippy/releases/latest/download/Clippy-Setup.exe)** — everything you need is built in (no zip files, no FFmpeg setup, no extra installs).
2. Run the installer (installs quietly in seconds with no admin prompt required) and pick your quality, storage drive, audio devices, and clip keybind in the 30-second setup wizard.
3. Future updates check and install automatically on startup.

---

<p align="center">
  <img src="docs/screenshots/library.jpg" alt="Clippy Library View" width="100%" />
</p>

## Why Clippy?

Most game clippers eat gigabytes of RAM, run a dozen background processes, and get in the way while you're playing.

**Clippy** stays fast and invisible while you game:
- **Lightweight in the background** — Recording runs in a tiny dedicated background app (`Clippy Background`) while the library window uses zero memory whenever it's closed.
- **No wasted SSD wear** — Your recent gameplay stays in memory and only writes to your drive when you actually save a clip.
- **No clutter, no required accounts** — All clips and screenshots stay right on your PC, organized by game and ready to edit or share in seconds.

---

## Features

### Clipping, Recording & Screenshots
- **Instant Replay Clips** — Save the last `15s`, `30s`, `1m`, `2m`, `3m`, `5m`, or `10m` with a single keypress (defaults to a balanced `720p · 60fps · 30s`, or crank up to `1080p`, `1440p`, `4K (2160p)`, or `Native` and `120fps`).
- **Long Recording** — Optional **Hold** or **Tap** shortcut (plus optional corner `REC` timer pill) to record full matches straight into your library, clearly badged as **Recordings** so they stand out from instant clips.
- **Elgato Stream Deck Plugin** — Built-in 1-click Stream Deck integration right from the **Plugins** tab with **Take Clip** and **Record Toggle** keys (complete with live active state and elapsed timer on your button).
- **Instant Screenshots** — Optional hotkey and dedicated **Screenshots** tab for full-resolution lossless captures with lightbox viewing and 1-click copy.
- **Controller / Gamepad Shortcuts** — Bind an optional Xbox / controller button combo (`LB + RB + Back`, `Back + Y`, etc.) to clip without taking your hands off the controller.
- **Smart Game Detection & Game Icons** — Automatically detects Steam, Epic, Riot, FiveM, and fullscreen games (staying locked onto your game even if you alt-tab, and falling back cleanly to your chosen monitor when no game is open) with real game icons in your library filters and an **Ignored Apps** list.
- **Per-Game Quality Overrides** — Keep compact defaults for everyday games while recording specific favorites at higher resolution, framerate, or length automatically.
- **Vibrant HDR Colors Automatically** — Playing in Windows 11 HDR? Clippy automatically converts HDR gameplay into accurate, vibrant colors instead of washed-out clips.
- **Subtle In-Game Alerts** — Clean dark-glass popup in any screen corner you pick + soft confirmation chime with adjustable volume whenever a clip or screenshot saves.

### Multi-Track Audio & App Filtering
- **Separate Audio Tracks & Live Meters** — Select one or multiple Output devices (e.g., Game + Chat headset channels) and Input devices (Microphones) with live audio level meters, search/filtering for multi-device setups (like Elgato Wave Link), and a 1-click **Discord / Voice Chat** toggle in the clip mixer.
- **Mic Noise Gate & Push-to-Talk** — Keep mechanical keyboard clatter and background hum out of your mic track with an adjustable noise gate or optional Push-to-Talk key.
- **Mute Background Music & Browsers** — Toggle **Record Game Audio Only** or 1-click mute **YouTube Music / Chrome**, **Spotify**, **Edge**, **Firefox**, or **Brave** so background music never ruins a clip — no virtual audio cables required.
- **Isolate Discord** — Optionally record Discord on its own separate audio track so you can mute or rebalance friends in the editor.

### Built-In Clip Editor
- **Quick View & Premiere-Style Editor Mode** — Review and trim in seconds, or click **Editor Mode** to break your clip into stacked **Video + individual Audio tracks** with per-track waveforms, live playback level meters, middle-section **Split & Cut**, and clickable timeline bookmarks.
- **Filmstrip + Audio Waveform Trimmer** — Drag either end of the visual filmstrip bar, spot loud moments instantly on the docked audio waveform, and zoom (`1x`–`8x` or `Ctrl + Scroll`) for precision trimming on long clips.
- **Live Multi-Track Audio Mixer** — Mute, Solo, hide silent channels, or adjust every audio device in real time without touching your original clip file.
- **Playback Speed, Smooth Audio Fades & Undo/Redo** — Slow-mo or speed up clips (`0.25x`–`2x`), toggle smooth **Audio Fade In / Out**, and undo/redo edits effortlessly (`Ctrl+Z` / `Ctrl+Y`).
- **Auto Subtitles *(Beta)*** — Generate animated, CapCut-style word-by-word captions right on your PC with customizable styles, fonts, highlight colors, text size, vertical placement, and inline word editing.
- **Vertical & Square Crops** — Switch between **16:9 Landscape**, **9:16 Vertical (TikTok / Shorts / Reels)**, and **1:1 Square** with a live framing guide.
- **Library Organization & Montages** — Sort by Newest, Oldest, Largest, or Longest, tag clips, use **Select** mode for bulk delete, bulk favorite, or **Clip Stitching** into highlight montages.
- **Quick Sharing & Export Browse** — Rename clips inline (`Enter` to save), right-click for quick actions, browse where to save exports (defaulting to your clips folder) at Original quality or compact targets (`10 MB` / `25 MB` / `50 MB`), or **Copy File** straight to your clipboard to paste anywhere.

### Easy Management, System & Accessibility
- **Visual Storage & Manual Cleanup** — Pick any drive with live capacity bars, view **Space Used by Game**, set a preset or custom GB storage limit, and manually clean up clips by game and timeframe (while keeping favorites safe).
- **System, Updates & Accessibility** — Windows startup & minimized tray toggles, Reduced Motion, High-Contrast Borders, a smooth **Interface Scale slider (`80%`–`125%`)**, single-instance focus handling, built-in diagnostic logs, automatic background updates, and a clean **What's New** changelog after updating.

<p align="center">
  <img src="docs/screenshots/editor.jpg" alt="Clippy Clip Editor, Audio Waveform, and Mixer" width="100%" />
</p>

---

## Under the Hood (Technical Details)

For developers and power users curious about how Clippy is engineered:

- **Split-Process Architecture:**
  - **`clippy-background.exe`** (*Clippy Background*) — Native Rust service handling capture, encoding, audio, global input, and replay buffering with zero WebView/browser overhead loaded while gaming.
  - **`clippy-ui.exe`** (*Clippy*) — Tauri v2 + React + TypeScript + Tailwind CSS desktop interface that loads on demand and releases all window memory when closed.
- **GPU Capture & Encoding Pipeline:**
  - Captures via **Windows 11 Graphics Capture (WGC)** with **Per-Monitor DPI Awareness V2** and dynamic frame-pool/scaler resizing.
  - GPU-side scaling and color conversion via **`ID3D11VideoProcessor`** directly to NV12 surfaces (zero CPU pixel copies during normal recording).
  - Encodes via asynchronous **Windows Media Foundation Hardware MFTs** (NVIDIA NVENC / AMD AMF / Intel QSV) with hardware capability probing for **H.264**, **H.265 (HEVC)**, and **AV1** (On2 IVF framing + OBU keyframe detection + `-c:v copy` faststart MP4 muxing) and proper `IMFShutdown` lifecycle management.
  - **HDR Tone-Mapping:** Queries `IDXGIOutput6::GetDesc1()` (`DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020`) and the user's live Windows SDR white-level slider via `DisplayConfigGetDeviceInfo`; when HDR is active, captures `R16G16B16A16_FLOAT` scRGB and runs a pure-GPU D3D11 HLSL MaxRGB shoulder roll-off shader into sRGB BGRA8.
- **Audio & Input Engine:**
  - Sample-contiguous 48 kHz stereo WASAPI capture (mono/stereo/5.1/7.1 downmixing + 16/24/32-bit PCM support) plus Windows 11 **Process Loopback** (`AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK` in both `INCLUDE` and `EXCLUDE` modes).
  - Global keyboard shortcuts via **Win32 Raw Input (`RIDEV_INPUTSINK`)** (works with `F12` and fullscreen games without low-level hooks) + **XInput** controller combo polling.
  - Click-through per-pixel-alpha in-game toast overlay via Win32 `UpdateLayeredWindow` and in-memory PCM chime playback.
- **Media, Subtitles & Packaging:**
  - **Bundled FFmpeg** shipped alongside Clippy for stream-copy muxing, waveform/filmstrip caching, crop/speed/montage export, and ASS subtitle burn-in.
  - **Local Whisper (`whisper.cpp`)** downloaded on-demand on first subtitle generation into `%APPDATA%\Clippy\Clippy\data\whisper`, generating word-level JSON offsets and animated ASS captions.
  - Local **SQLite** clip/screenshot index, cached Win32 `ExtractIconExW` game icons, rotating 5 MB AppData logs + crash panic handler (`%APPDATA%\Clippy\Clippy\data\logs`), Inno Setup 6 per-user installer (`Clippy-Setup.exe`), and SHA-256 verified GitHub Releases auto-updater.

### Project Structure

```text
clippy/
├── crates/
│   ├── clippy-core/         # Config, SQLite DB, hardware/display/audio scanners, icons, logging, FFmpeg & Whisper subtitles
│   └── clippy-daemon/       # "Clippy Background" — WGC, D3D11 scaler & HDR HLSL shader, HW MFT encoder, WASAPI, Raw Input & XInput
├── apps/
│   └── ui/                  # Tauri v2 + React + TypeScript + Tailwind CSS UI + SHA-256 GitHub Releases updater
├── installer/
│   └── clippy.iss           # Inno Setup 6 single-click per-user Windows installer
├── scripts/
│   └── install-local.ps1    # Local silent Windows installer & updater
└── .github/workflows/
    └── release.yml          # Cached Windows CI build, Clippy-Setup.exe packaging & latest.json manifest
```

### Building from Source (Windows 11)

**Prerequisites:** Windows 11 (64-bit), Rust (`stable-x86_64-pc-windows-msvc`) + Visual Studio C++ Build Tools, Bun (or Node.js), and FFmpeg on `PATH`.

```powershell
# Build & silently install locally to %LOCALAPPDATA%\Programs\Clippy
.\scripts\install-local.ps1 -Rebuild -LaunchUi
```

```powershell
# Development mode (hot-reload UI)
cd apps\ui
bun install
bun run tauri dev
```

---

## License

**[GNU General Public License v3.0 (GPL-3.0)](LICENSE)** — Published by **Grav**.

You are free to use, fork, study, and modify Clippy. Any redistributed or modified versions must remain open-source under the same GPL-3.0 license with attribution.
