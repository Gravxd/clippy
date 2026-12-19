use serde::Serialize;
use std::fs;
use std::path::PathBuf;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub const BUNDLED_PLUGIN_VERSION: &str = "0.1.8.0";
const PLUGIN_FOLDER_NAME: &str = "com.grav.clippy.sdPlugin";

const EMBEDDED_FILES: &[(&str, &[u8])] = &[
    (
        "manifest.json",
        include_bytes!("../../../../plugins/stream-deck/com.grav.clippy.sdPlugin/manifest.json"),
    ),
    (
        "bin/plugin.js",
        include_bytes!("../../../../plugins/stream-deck/com.grav.clippy.sdPlugin/bin/plugin.js"),
    ),
    (
        "imgs/category-icon.png",
        include_bytes!(
            "../../../../plugins/stream-deck/com.grav.clippy.sdPlugin/imgs/category-icon.png"
        ),
    ),
    (
        "imgs/category-icon@2x.png",
        include_bytes!(
            "../../../../plugins/stream-deck/com.grav.clippy.sdPlugin/imgs/category-icon@2x.png"
        ),
    ),
    (
        "imgs/plugin-icon.png",
        include_bytes!(
            "../../../../plugins/stream-deck/com.grav.clippy.sdPlugin/imgs/plugin-icon.png"
        ),
    ),
    (
        "imgs/plugin-icon@2x.png",
        include_bytes!(
            "../../../../plugins/stream-deck/com.grav.clippy.sdPlugin/imgs/plugin-icon@2x.png"
        ),
    ),
    (
        "imgs/take-clip.png",
        include_bytes!(
            "../../../../plugins/stream-deck/com.grav.clippy.sdPlugin/imgs/take-clip.png"
        ),
    ),
    (
        "imgs/take-clip@2x.png",
        include_bytes!(
            "../../../../plugins/stream-deck/com.grav.clippy.sdPlugin/imgs/take-clip@2x.png"
        ),
    ),
    (
        "imgs/take-clip-action.png",
        include_bytes!(
            "../../../../plugins/stream-deck/com.grav.clippy.sdPlugin/imgs/take-clip-action.png"
        ),
    ),
    (
        "imgs/take-clip-action@2x.png",
        include_bytes!(
            "../../../../plugins/stream-deck/com.grav.clippy.sdPlugin/imgs/take-clip-action@2x.png"
        ),
    ),
    (
        "imgs/record-idle.png",
        include_bytes!(
            "../../../../plugins/stream-deck/com.grav.clippy.sdPlugin/imgs/record-idle.png"
        ),
    ),
    (
        "imgs/record-idle@2x.png",
        include_bytes!(
            "../../../../plugins/stream-deck/com.grav.clippy.sdPlugin/imgs/record-idle@2x.png"
        ),
    ),
    (
        "imgs/record-active.png",
        include_bytes!(
            "../../../../plugins/stream-deck/com.grav.clippy.sdPlugin/imgs/record-active.png"
        ),
    ),
    (
        "imgs/record-active@2x.png",
        include_bytes!(
            "../../../../plugins/stream-deck/com.grav.clippy.sdPlugin/imgs/record-active@2x.png"
        ),
    ),
    (
        "imgs/record-action.png",
        include_bytes!(
            "../../../../plugins/stream-deck/com.grav.clippy.sdPlugin/imgs/record-action.png"
        ),
    ),
    (
        "imgs/record-action@2x.png",
        include_bytes!(
            "../../../../plugins/stream-deck/com.grav.clippy.sdPlugin/imgs/record-action@2x.png"
        ),
    ),
    (
        "imgs/screenshot.png",
        include_bytes!(
            "../../../../plugins/stream-deck/com.grav.clippy.sdPlugin/imgs/screenshot.png"
        ),
    ),
    (
        "imgs/screenshot@2x.png",
        include_bytes!(
            "../../../../plugins/stream-deck/com.grav.clippy.sdPlugin/imgs/screenshot@2x.png"
        ),
    ),
    (
        "imgs/screenshot-action.png",
        include_bytes!(
            "../../../../plugins/stream-deck/com.grav.clippy.sdPlugin/imgs/screenshot-action.png"
        ),
    ),
    (
        "imgs/screenshot-action@2x.png",
        include_bytes!(
            "../../../../plugins/stream-deck/com.grav.clippy.sdPlugin/imgs/screenshot-action@2x.png"
        ),
    ),
    (
        "imgs/bookmark.png",
        include_bytes!(
            "../../../../plugins/stream-deck/com.grav.clippy.sdPlugin/imgs/bookmark.png"
        ),
    ),
    (
        "imgs/bookmark@2x.png",
        include_bytes!(
            "../../../../plugins/stream-deck/com.grav.clippy.sdPlugin/imgs/bookmark@2x.png"
        ),
    ),
    (
        "imgs/bookmark-action.png",
        include_bytes!(
            "../../../../plugins/stream-deck/com.grav.clippy.sdPlugin/imgs/bookmark-action.png"
        ),
    ),
    (
        "imgs/bookmark-action@2x.png",
        include_bytes!(
            "../../../../plugins/stream-deck/com.grav.clippy.sdPlugin/imgs/bookmark-action@2x.png"
        ),
    ),
];

#[derive(Debug, Clone, Serialize)]
pub struct StreamDeckStatus {
    pub stream_deck_installed: bool,
    pub plugin_installed: bool,
    pub installed_version: Option<String>,
    pub bundled_version: String,
    pub plugin_dir: String,
}

fn stream_deck_plugins_root() -> Option<PathBuf> {
    let appdata = std::env::var_os("APPDATA")?;
    Some(PathBuf::from(appdata).join("Elgato").join("StreamDeck").join("Plugins"))
}

fn stream_deck_exe_path() -> Option<PathBuf> {
    for base in [
        std::env::var_os("ProgramFiles"),
        std::env::var_os("ProgramFiles(x86)"),
    ]
    .into_iter()
    .flatten()
    {
        let p = PathBuf::from(base)
            .join("Elgato")
            .join("StreamDeck")
            .join("StreamDeck.exe");
        if p.exists() {
            return Some(p);
        }
    }
    None
}

pub fn get_status() -> StreamDeckStatus {
    let root = stream_deck_plugins_root();
    let plugin_dir = root
        .as_ref()
        .map(|r| r.join(PLUGIN_FOLDER_NAME))
        .unwrap_or_default();

    let stream_deck_installed = stream_deck_exe_path().is_some()
        || root.as_ref().map(|r| r.exists()).unwrap_or(false);

    let manifest_path = plugin_dir.join("manifest.json");
    let installed_version = if manifest_path.exists() {
        fs::read_to_string(&manifest_path)
            .ok()
            .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
            .and_then(|v| v.get("Version").and_then(|s| s.as_str()).map(String::from))
    } else {
        None
    };

    StreamDeckStatus {
        stream_deck_installed,
        plugin_installed: manifest_path.exists(),
        installed_version,
        bundled_version: BUNDLED_PLUGIN_VERSION.to_string(),
        plugin_dir: plugin_dir.to_string_lossy().to_string(),
    }
}

pub fn install_plugin() -> Result<StreamDeckStatus, String> {
    let root = stream_deck_plugins_root()
        .ok_or_else(|| "Could not locate Windows AppData folder".to_string())?;
    let target = root.join(PLUGIN_FOLDER_NAME);
    fs::create_dir_all(&target).map_err(|e| format!("Failed creating plugin folder: {e}"))?;

    for (rel, bytes) in EMBEDDED_FILES {
        let dest = target.join(rel);
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed creating directory for {rel}: {e}"))?;
        }
        fs::write(&dest, bytes).map_err(|e| format!("Failed writing {rel}: {e}"))?;
    }

    Ok(get_status())
}

/// Silently updates an already-installed Stream Deck plugin when Clippy ships a newer version.
pub fn auto_sync_if_installed() {
    let status = get_status();
    if status.plugin_installed && status.installed_version.as_deref() != Some(BUNDLED_PLUGIN_VERSION) {
        match install_plugin() {
            Ok(_) => tracing::info!(
                "auto-synced Stream Deck plugin from {:?} to {}",
                status.installed_version,
                BUNDLED_PLUGIN_VERSION
            ),
            Err(e) => tracing::warn!("could not auto-sync Stream Deck plugin: {e}"),
        }
    }
}

pub fn uninstall_plugin() -> Result<StreamDeckStatus, String> {
    let root = stream_deck_plugins_root()
        .ok_or_else(|| "Could not locate Windows AppData folder".to_string())?;
    let target = root.join(PLUGIN_FOLDER_NAME);
    // Double-check exact folder name before removing
    if target.file_name().and_then(|n| n.to_str()) == Some(PLUGIN_FOLDER_NAME) && target.exists() {
        fs::remove_dir_all(&target)
            .map_err(|e| format!("Failed removing plugin folder (close Stream Deck first if locked): {e}"))?;
    }
    Ok(get_status())
}

pub fn restart_stream_deck_app() -> Result<bool, String> {
    #[cfg(windows)]
    {
        let Some(exe) = stream_deck_exe_path() else {
            return Ok(false);
        };
        let _ = std::process::Command::new("taskkill")
            .args(["/F", "/IM", "StreamDeck.exe"])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
        std::thread::sleep(std::time::Duration::from_millis(650));
        std::process::Command::new(&exe)
            .args(["--runinbk"])
            .spawn()
            .map_err(|e| format!("Could not relaunch Stream Deck: {e}"))?;
        Ok(true)
    }
    #[cfg(not(windows))]
    {
        Ok(false)
    }
}
