<p align="center">
  <img src="docs/logo.png" alt="Clippy Logo" width="88" height="88" />
</p>

<h1 align="center">CLIPPY</h1>

<p align="center">
  <strong>Clipping done simply.</strong><br/>
  A fast, ultra-lightweight Windows 11 game clipper built in Rust — designed as a clean, performance-first alternative to Medal and SteelSeries Moments.
</p>

<p align="center">
  <img alt="Platform" src="https://img.shields.io/badge/Platform-Windows%2011-0078D6?style=flat-square&logo=windows11&logoColor=white" />
  <img alt="Backend" src="https://img.shields.io/badge/Engine-Rust%20%2B%20GPU%20Hardware%20Encode-7C5CFF?style=flat-square" />
  <img alt="UI" src="https://img.shields.io/badge/UI-Tauri%20v2%20%2B%20React-18181C?style=flat-square" />
  <img alt="License" src="https://img.shields.io/badge/License-MIT-34D399?style=flat-square" />
</p>

---

<p align="center">
  <img src="docs/screenshots/library.jpg" alt="Clippy Library View" width="100%" />
</p>

## Why Clippy?

Most modern game clippers ship multi-gigabyte Electron bundles, run 8–10 background processes, and eat 1.5–2+ GB of RAM while you're trying to play.

**Clippy** splits recording and browsing into two lean processes:
- **`Clippy Background`** (`~4 MB` pure Rust binary) handles GPU hardware capture, multi-track audio, global Raw Input keybinds, and the RAM replay buffer — with **zero browser engine loaded while you game**.
- **`Clippy`** (`~12.5 MB` Tauri v2 + WebView2 UI) only runs when you open your library or editor, and releases its UI memory the instant you close the window.

### Real-World Benchmark (Windows 11 · RTX 5090 · Rocket League @ 720p 60fps)

Measured side-by-side on the same machine while both apps were actively capturing Rocket League:

| Metric | **Clippy** | **Medal** | Improvement |
| :--- | :---: | :---: | :---: |
| **Install Footprint on Disk** | **16.5 MB** | 1,701.9 MB (1.7 GB) | **103× smaller** |
| **Running Processes (UI Open)** | **2** (`1` while gaming) | 9 | **4.5–9× fewer** |
| **Active Threads** | **90** | 532 | **5.9× fewer** |
| **Total Working Set RAM (UI + Recording)** | **235.8 MB** *(incl. 2m RAM buffer)* | 2,211.0 MB (2.21 GB) | **9.4× less RAM** |
| **Idle SSD Writes While Buffering** | **0 MB/s** *(RAM ring buffer)* | Disk-backed | **Zero SSD wear** |

---

## Features

- **Hardware-Accelerated GPU Capture** — Captures directly via Windows 11 Graphics Capture and hardware GPU scaling/encoding (NVIDIA NVENC / AMD AMF / Intel QSV) with Per-Monitor DPI awareness (full 1440p/4K → crisp 720p/1080p/1440p with zero cropping).
- **Multi-Track Audio Mixing** — Select one or multiple Output devices (e.g., Game + Chat/Discord outputs) and Input devices (Microphones), each recorded on its own isolated audio track alongside a universally playable full mix.
- **Filmstrip Trim & Non-Destructive Clip Editor** — Drag either end of a 10-frame video filmstrip bar to trim, preview cleanly, rename clips inline (`Enter` to save), solo/mute/rebalance individual audio tracks in real time, and export at original quality or compact sizes (`10 MB` / `25 MB` / `50 MB`) with 1-click clipboard file copy.
- **Instant Replay + Long Recording** — Save your last `15s` up to `10m` with one keypress, or bind an optional **Hold / Tap Long Recording** keybind for full gameplay sessions.
- **Smart Game Detection** — Automatically detects Steam, Epic, Riot, FiveM, and fullscreen games (staying locked onto your game even when you alt-tab), with auto-generated game filter pills in your library.
- **Clean In-Game Feedback** — Subtle, click-through dark-glass pill toast overlay with smooth slide & fade animations and a soft confirmation chime (toggleable in one click).
- **First-Time Setup Wizard & Storage Management** — Guided onboarding with live Windows drive capacity bars, custom folder selection, and automatic oldest-unstarred clip cleanup.
- **System, Accessibility & Auto-Updates** — Windows startup & minimized tray toggles, Reduced Motion, High-Contrast Borders, Interface Text Scaling, single-instance focus handoff, and automatic startup update checks via GitHub Releases.

<p align="center">
  <img src="docs/screenshots/editor.jpg" alt="Clippy Clip Editor and Audio Mixer" width="100%" />
</p>

---

## Architecture

```text
clippy/
├── crates/
│   ├── clippy-core/         # Config, SQLite clip library, Win32 drive & audio scanners, FFmpeg post-proc
│   └── clippy-daemon/       # "Clippy Background" — WGC + D3D11 scaler + HW MFT encoder + WASAPI + Raw Input
├── apps/
│   └── ui/                  # Tauri v2 + React + TypeScript + Tailwind CSS UI + GitHub Releases updater
├── scripts/
│   └── install-local.ps1    # Silent per-user Windows installer & updater (%LOCALAPPDATA%\Programs\Clippy)
└── .github/workflows/
    └── release.yml          # Automated Windows release packaging + SHA-256 updater manifest
```

---

## Building & Installing Locally (Windows 11)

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

MIT — Published by **Grav**.
