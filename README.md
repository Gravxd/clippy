<p align="center">
  <img src="docs/logo.png" alt="Clippy Logo" width="88" height="88" />
</p>

<h1 align="center">CLIPPY</h1>

<p align="center">
  <strong>Clipping done simply.</strong><br/>
  A fast, lightweight Windows 11 game clipper built in Rust — designed as a clean, performance-first alternative to Medal and SteelSeries Moments.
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
  <img alt="Backend" src="https://img.shields.io/badge/Engine-Rust%20%2B%20GPU%20Hardware%20Encode-7C5CFF?style=flat-square" />
  <img alt="UI" src="https://img.shields.io/badge/UI-Tauri%20v2%20%2B%20React-18181C?style=flat-square" />
  <img alt="License" src="https://img.shields.io/badge/License-GPL--3.0-34D399?style=flat-square" />
</p>

---

## Quick Download & Install

1. Click **[Download Clippy for Windows 11](https://github.com/Gravxd/clippy/releases/latest)** — FFmpeg is bundled inside so there are **zero extra installs or prerequisites**.
2. Run the installer (installs quietly in seconds with no admin prompt required) and follow the quick 30-second setup wizard.
3. Future updates download and apply automatically on startup.

---

<p align="center">
  <img src="docs/screenshots/library.jpg" alt="Clippy Library View" width="100%" />
</p>

## Why Clippy?

Most modern game clippers ship multi-gigabyte Electron bundles, run 8–10 background processes, and keep a full browser engine in memory while you're trying to play.

**Clippy** stays light and out of your way by splitting recording and browsing into two lean processes:
- **`Clippy Background`** (`clippy-background.exe`) is a small native Rust background process that handles GPU hardware capture, multi-track audio, global keybinds, controller shortcuts, and the RAM replay buffer — with **zero browser engine loaded while you game** and **zero idle SSD writes** until you save a clip.
- **`Clippy`** (`clippy-ui.exe`) is a Tauri v2 desktop UI that only runs when you open your library or editor, releasing its window memory the instant you close it.

The goal is simple: a fast, clean, performance-oriented alternative to heavier clippers like Medal and SteelSeries Moments, without background clutter.

---

## Features

- **Hardware-Accelerated GPU Capture (H.264, H.265 & AV1 + Auto HDR Tone-Mapping)** — Captures directly via Windows 11 Graphics Capture and hardware GPU scaling/encoding (NVIDIA NVENC / AMD AMF / Intel QSV), with real hardware AV1 support on RTX 40/50 / RX 7000+ / Arc GPUs, automatic DXGI HDR-to-SDR GPU tone-mapping, and Per-Monitor DPI awareness (full 1440p/4K downscaled cleanly to 720p/1080p/1440p with zero cropping).
- **Multi-Track Audio Mixing, App Filtering & Timeline Waveforms** — Select one or multiple Output devices and Input devices (Microphones), mute specific apps like **YouTube Music / Chrome / Spotify** or toggle **Game Audio Only** + isolated **Discord** track via Windows 11 Process Loopback (zero virtual cables), and spot loud moments instantly on the docked timeline waveform.
- **Filmstrip Trim, Zoom, Subtitles, Crop & Clip Stitching** — Zoom (`1x`–`8x` or `Ctrl + Scroll`) and drag either end of a 10-frame video filmstrip + audio waveform bar, adjust playback speed (`0.25x`–`2x`), use Undo/Redo (`Ctrl+Z`/`Ctrl+Y`), generate **CapCut-style animated word-by-word subtitles** locally with Whisper (custom font, color, size & position), crop for **9:16 Vertical (TikTok / Shorts / Reels)** or **1:1 Square**, stitch clips into montages, and export at original quality or compact sizes (`10 MB` / `25 MB` / `50 MB`).
- **Instant Replay, Long Recording & Screenshots** — Save your last `15s` up to `10m` with one keypress (or an optional **Xbox / XInput controller shortcut**), bind an optional **Hold / Tap Long Recording** hotkey for full sessions, or snap lossless PNGs into a dedicated **Screenshots** tab.
- **Smart Game Detection & Per-Game Overrides** — Automatically detects Steam, Epic, Riot, FiveM, and fullscreen games (staying locked onto your game even when you alt-tab, and cleanly falling back to your chosen Desktop display when no game is running), with auto-generated game filter pills and per-game quality/duration overrides.
- **Clean In-Game Feedback** — Subtle, click-through dark-glass pill toast overlay with smooth slide & fade animations and a soft confirmation chime (toggleable in one click).
- **First-Time Setup Wizard & Storage Management** — Guided onboarding with live Windows drive capacity bars, custom folder selection, and automatic oldest-unstarred clip cleanup.
- **System, Accessibility & Auto-Updates** — Windows startup & minimized tray toggles, Reduced Motion, High-Contrast Borders, Interface Text Scaling, single-instance focus handoff, and automatic startup updates via GitHub Releases.

<p align="center">
  <img src="docs/screenshots/editor.jpg" alt="Clippy Clip Editor and Audio Mixer" width="100%" />
</p>

---

## Architecture

```text
clippy/
├── crates/
│   ├── clippy-core/         # Config, SQLite clip & screenshot library, Win32 display/drive/audio scanners, FFmpeg post-proc
│   └── clippy-daemon/       # "Clippy Background" — WGC + D3D11 scaler + HW MFT encoder + WASAPI + Raw Input + XInput
├── apps/
│   └── ui/                  # Tauri v2 + React + TypeScript + Tailwind CSS UI + GitHub Releases updater
├── scripts/
│   └── install-local.ps1    # Silent per-user Windows installer & updater (%LOCALAPPDATA%\Programs\Clippy)
└── .github/workflows/
    └── release.yml          # Automated Windows release packaging + SHA-256 updater manifest
```

---

## Building from Source (Windows 11)

### Prerequisites
- **Windows 11** (64-bit)
- **Rust** (`stable-x86_64-pc-windows-msvc`) + Visual Studio C++ Build Tools
- **Bun** (or Node.js)
- **FFmpeg** on `PATH`

### Quick Silent Install
```powershell
.\scripts\install-local.ps1 -Rebuild -LaunchUi
```

This compiles the UI and release binaries (`clippy-background.exe` and `clippy-ui.exe`), installs silently to `%LOCALAPPDATA%\Programs\Clippy`, creates Desktop & Start Menu shortcuts, and launches Clippy.

### Development Mode
```powershell
cd apps\ui
bun install
bun run tauri dev
```

---

## License

**[GNU General Public License v3.0 (GPL-3.0)](LICENSE)** — Published by **Grav**.

You are free to use, fork, study, and modify Clippy. Any redistributed or modified versions must remain open-source under the same GPL-3.0 license with attribution.
