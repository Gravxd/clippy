use crate::config::AppConfig;
use crate::db::ClippyDb;
use crate::game_icons::{cached_icon_path, extract_and_cache_game_icon};
use crate::storage::list_drives;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstalledGame {
    pub id: String,
    pub name: String,
    pub process_name: String,
    pub launcher: String,
    pub cover_path: Option<String>,
    pub icon_path: Option<String>,
    pub install_dir: Option<String>,
}

const KNOWN_STEAM_EXES: &[(&str, &str)] = &[
    ("730", "cs2.exe"),
    ("252950", "RocketLeague.exe"),
    ("271590", "GTA5.exe"),
    ("3240220", "GTA5_Enhanced.exe"),
    ("1172470", "r5apex.exe"),
    ("252490", "RustClient.exe"),
    ("359550", "RainbowSix.exe"),
    ("570", "dota2.exe"),
    ("553850", "helldivers2.exe"),
    ("1245620", "eldenring.exe"),
    ("1144200", "ReadyOrNot-Win64-Shipping.exe"),
    ("2767030", "Marvel-Win64-Shipping.exe"),
    ("1422450", "deadlock.exe"),
    ("1938090", "cod.exe"),
    ("2357570", "Overwatch.exe"),
    ("589290", "Holdfast NaW.exe"),
    ("1091500", "Cyberpunk2077.exe"),
    ("1174180", "RDR2.exe"),
    ("578080", "TslGame.exe"),
    ("1085660", "destiny2.exe"),
    ("230410", "Warframe.x64.exe"),
    ("440", "tf_win64.exe"),
    ("4000", "gmod.exe"),
    ("105600", "Terraria.exe"),
    ("413150", "Stardew Valley.exe"),
    ("892970", "valheim.exe"),
    ("1623730", "Palworld-Win64-Shipping.exe"),
    ("1966720", "Lethal Company.exe"),
    ("2881650", "Content Warning.exe"),
    ("1086940", "bg3_dx11.exe"),
    ("1599340", "LOSTARK.exe"),
];

const SKIP_STEAM_APPIDS: &[&str] = &[
    "228980",  // Steamworks Common Redistributables
    "250820",  // SteamVR
    "1070560", // Steam Linux Runtime
    "1391110", // Steam Linux Runtime - Soldier
    "1628350", // Steam Linux Runtime - Sniper
    "431960",  // Wallpaper Engine
];

const SKIP_EXE_SUBSTRINGS: &[&str] = &[
    "unins",
    "uninstall",
    "setup",
    "redist",
    "vcredist",
    "dxsetup",
    "crash",
    "reporter",
    "easyanticheat",
    "battleye",
    "beservice",
    "updater",
    "ueprereq",
    "prereq",
    "helper",
    "cefprocess",
    "webhelper",
    "bootstrapper",
    "launcher",
    "unitycrashhandler",
    "createdump",
    "dotnet",
    "directx",
    "physx",
    "openal",
    "vc_redist",
];

fn normalize_key(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

fn clean_display_name(raw: &str) -> String {
    raw.replace(['®', '™'], "").trim().to_string()
}

fn is_non_game_app_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.contains("redistributable")
        || lower.contains("prerequisites")
        || lower.contains("social club")
        || lower.contains("anticheat")
        || lower.contains("anti-cheat")
        || lower.starts_with("proton ")
        || lower.starts_with("steam linux runtime")
        || lower.ends_with(" dedicated server")
        || lower.ends_with(" soundtrack")
        || lower.ends_with(" sdk")
        || lower.ends_with(" launcher")
        || lower.ends_with(" utils")
        || lower.ends_with(" utilities")
        || lower == "steamvr"
        || lower == "wallpaper engine"
        || lower == "ubisoft connect"
        || lower == "battle.net"
        || lower == "ea app"
        || lower == "ea core"
        || lower == "origin"
        || lower == "catalyst"
        || lower == "riot client"
}

fn clean_icon_exe_path(raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim().trim_matches('"');
    let before_comma = trimmed.split(',').next().unwrap_or(trimmed).trim().trim_matches('"');
    if before_comma.is_empty() {
        return None;
    }
    let p = PathBuf::from(before_comma);
    p.exists().then_some(p)
}

fn normalize_path_key(p: &str) -> String {
    p.trim()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_ascii_lowercase()
}

/// Checks standard Unreal Engine / game install locations for local splash banner art
/// (e.g. `FortniteGame\Content\Splash\Splash.bmp`). 100% offline.
fn find_local_splash_cover(dir: &Path) -> Option<String> {
    const NAMES: &[&str] = &["Splash.png", "Splash.jpg", "Splash.bmp"];
    let direct_dirs = [dir.join("Splash"), dir.join("Content").join("Splash")];
    for sd in &direct_dirs {
        for name in NAMES {
            let p = sd.join(name);
            if p.exists() {
                return Some(p.to_string_lossy().to_string());
            }
        }
    }
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let sub = entry.path();
            if !sub.is_dir() {
                continue;
            }
            let splash_dir = sub.join("Content").join("Splash");
            if !splash_dir.is_dir() {
                continue;
            }
            for name in NAMES {
                let p = splash_dir.join(name);
                if p.exists() {
                    return Some(p.to_string_lossy().to_string());
                }
            }
        }
    }
    None
}

fn merge_game_entry(existing: &mut InstalledGame, incoming: InstalledGame) {
    // Prefer the more specific display name (e.g. "Grand Theft Auto V Legacy" over "Grand Theft Auto V")
    if incoming.name.len() > existing.name.len()
        && normalize_key(&incoming.name).starts_with(&normalize_key(&existing.name))
    {
        existing.name = incoming.name;
    }
    if existing.cover_path.is_none() && incoming.cover_path.is_some() {
        existing.cover_path = incoming.cover_path;
    }
    if existing.icon_path.is_none() && incoming.icon_path.is_some() {
        existing.icon_path = incoming.icon_path;
    }
    if existing.process_name.is_empty() && !incoming.process_name.is_empty() {
        existing.process_name = incoming.process_name;
    }
    if existing.install_dir.is_none() && incoming.install_dir.is_some() {
        existing.install_dir = incoming.install_dir;
    }
    if existing.launcher == "Library" && incoming.launcher != "Library" {
        existing.launcher = incoming.launcher;
    }
}

fn deduplicate_games(found: Vec<InstalledGame>) -> Vec<InstalledGame> {
    // Pass 1: merge entries that point to the exact same install directory on disk
    // (prevents duplicates like Rockstar registry "Grand Theft Auto V" vs Uninstall "Grand Theft Auto V Legacy")
    let mut by_dir: HashMap<String, usize> = HashMap::new();
    let mut pass1: Vec<InstalledGame> = Vec::new();
    for g in found {
        let dir_key = g
            .install_dir
            .as_deref()
            .map(normalize_path_key)
            .filter(|s| !s.is_empty());
        if let Some(dk) = dir_key {
            if let Some(&idx) = by_dir.get(&dk) {
                merge_game_entry(&mut pass1[idx], g);
                continue;
            }
            by_dir.insert(dk, pass1.len());
        }
        pass1.push(g);
    }

    // Pass 2: merge remaining entries by normalized display name
    let mut by_key: HashMap<String, InstalledGame> = HashMap::new();
    for g in pass1 {
        let key = normalize_key(&g.name);
        if key.is_empty() || key == "desktop" || key == "imported" {
            continue;
        }
        match by_key.get_mut(&key) {
            Some(existing) => merge_game_entry(existing, g),
            None => {
                by_key.insert(key, g);
            }
        }
    }

    let mut out: Vec<InstalledGame> = by_key.into_values().collect();
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}

/// Discovers locally installed games from Steam, Epic Games, Rockstar, Ubisoft, EA,
/// Battle.net, GOG, Riot, Xbox Game Pass, FiveM, Roblox, and Clippy's library.
/// 100% offline, read-only, and fast.
pub fn discover_installed_games() -> Vec<InstalledGame> {
    let mut found: Vec<InstalledGame> = Vec::new();

    #[cfg(windows)]
    {
        scan_steam_games(&mut found);
        scan_epic_manifests(&mut found);
        scan_registry_uninstall_games(&mut found);
        scan_rockstar_registry(&mut found);
        scan_gog_registry(&mut found);
        scan_riot_games(&mut found);
        scan_xbox_games(&mut found);
        scan_fivem(&mut found);
        scan_roblox(&mut found);
    }

    merge_library_games(&mut found);

    let mut out = deduplicate_games(found);
    // Attach local Unreal Engine / game splash banners for any non-Steam game lacking cover art
    for g in &mut out {
        if g.cover_path.is_none() {
            if let Some(ref dir) = g.install_dir {
                g.cover_path = find_local_splash_cover(Path::new(dir));
            }
        }
    }
    out
}

fn merge_library_games(out: &mut Vec<InstalledGame>) {
    let Ok(db) = ClippyDb::open(&AppConfig::db_path()) else {
        return;
    };
    let Ok(clips) = db.list_clips() else {
        return;
    };
    let mut seen = HashSet::new();
    for c in clips {
        let name = clean_display_name(&c.game_name);
        if name.is_empty()
            || name.eq_ignore_ascii_case("desktop")
            || name.eq_ignore_ascii_case("imported")
        {
            continue;
        }
        let key = normalize_key(&name);
        if !seen.insert(key.clone()) {
            continue;
        }
        let icon = cached_icon_path(&name);
        out.push(InstalledGame {
            id: format!("library:{key}"),
            name,
            process_name: c.process_name,
            launcher: "Library".to_string(),
            cover_path: None,
            icon_path: icon.exists().then(|| icon.to_string_lossy().to_string()),
            install_dir: None,
        });
    }
}

/// Parses Steam `libraryfolders.vdf` to extract all Steam library folder paths.
pub fn parse_steam_library_paths(vdf_content: &str) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    for line in vdf_content.lines() {
        let tokens = extract_quoted_tokens(line);
        if tokens.len() >= 2 && tokens[0].eq_ignore_ascii_case("path") {
            let unescaped = tokens[1].replace("\\\\", "\\");
            let p = PathBuf::from(unescaped);
            if !paths.contains(&p) {
                paths.push(p);
            }
        }
    }
    paths
}

/// Parses a Steam `appmanifest_<id>.acf` file for `(appid, name, installdir)`.
pub fn parse_steam_appmanifest(acf_content: &str) -> Option<(String, String, String)> {
    let mut appid = String::new();
    let mut name = String::new();
    let mut installdir = String::new();
    for line in acf_content.lines() {
        let tokens = extract_quoted_tokens(line);
        if tokens.len() >= 2 {
            match tokens[0].to_ascii_lowercase().as_str() {
                "appid" if appid.is_empty() => appid = tokens[1].clone(),
                "name" if name.is_empty() => name = tokens[1].clone(),
                "installdir" if installdir.is_empty() => installdir = tokens[1].clone(),
                _ => {}
            }
        }
    }
    if appid.is_empty() || name.is_empty() {
        None
    } else {
        Some((appid, name, installdir))
    }
}

fn extract_quoted_tokens(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '"' {
            let mut buf = String::new();
            while let Some(ch) = chars.next() {
                if ch == '\\' {
                    if let Some(&next) = chars.peek() {
                        if next == '"' || next == '\\' {
                            buf.push(next);
                            chars.next();
                            continue;
                        }
                    }
                    buf.push(ch);
                } else if ch == '"' {
                    break;
                } else {
                    buf.push(ch);
                }
            }
            out.push(buf);
        }
    }
    out
}

#[cfg(windows)]
mod win_reg {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, HKEY, KEY_READ, RRF_RT_REG_SZ,
    };

    fn to_wide(s: &str) -> Vec<u16> {
        OsStr::new(s).encode_wide().chain(Some(0)).collect()
    }

    pub fn read_string(root: HKEY, subkey: &str, value: &str) -> Option<String> {
        let sk = to_wide(subkey);
        let val = to_wide(value);
        let mut buf = vec![0u16; 512];
        let mut byte_len = (buf.len() * 2) as u32;
        let status = unsafe {
            RegGetValueW(
                root,
                PCWSTR(sk.as_ptr()),
                PCWSTR(val.as_ptr()),
                RRF_RT_REG_SZ,
                None,
                Some(buf.as_mut_ptr() as *mut _),
                Some(&mut byte_len),
            )
        };
        if status.is_ok() && byte_len >= 2 {
            let len = (byte_len as usize / 2).saturating_sub(1);
            Some(String::from_utf16_lossy(&buf[..len]))
        } else {
            None
        }
    }

    pub fn list_subkeys(root: HKEY, subkey: &str) -> Vec<String> {
        let sk = to_wide(subkey);
        let mut hkey = HKEY::default();
        let open_res = unsafe { RegOpenKeyExW(root, PCWSTR(sk.as_ptr()), 0, KEY_READ, &mut hkey) };
        if open_res != ERROR_SUCCESS {
            return Vec::new();
        }
        let mut out = Vec::new();
        let mut idx = 0u32;
        let mut name_buf = vec![0u16; 256];
        loop {
            let mut len = name_buf.len() as u32;
            let res = unsafe {
                RegEnumKeyExW(
                    hkey,
                    idx,
                    PWSTR(name_buf.as_mut_ptr()),
                    &mut len,
                    None,
                    PWSTR::null(),
                    None,
                    None,
                )
            };
            if res != ERROR_SUCCESS {
                break;
            }
            out.push(String::from_utf16_lossy(&name_buf[..len as usize]));
            idx += 1;
        }
        unsafe {
            let _ = RegCloseKey(hkey);
        }
        out
    }
}

#[cfg(windows)]
fn find_steam_root() -> Option<PathBuf> {
    use windows::Win32::System::Registry::HKEY_CURRENT_USER;

    if let Some(raw) = win_reg::read_string(HKEY_CURRENT_USER, r"Software\Valve\Steam", "SteamPath")
    {
        let p = PathBuf::from(raw.replace('/', "\\"));
        if p.exists() {
            return Some(p);
        }
    }

    for candidate in [r"C:\Program Files (x86)\Steam", r"C:\Program Files\Steam"] {
        let p = PathBuf::from(candidate);
        if p.exists() {
            return Some(p);
        }
    }
    None
}

#[cfg(windows)]
fn find_steam_cover(steam_root: &Path, appid: &str) -> Option<String> {
    let cache = steam_root.join("appcache").join("librarycache");
    let direct_candidates = [
        cache.join(format!("{appid}_header.jpg")),
        cache.join(format!("{appid}_library_hero.jpg")),
        cache.join(format!("{appid}_library_600x900.jpg")),
        cache.join(appid).join("header.jpg"),
        cache.join(appid).join("library_hero.jpg"),
        cache.join(appid).join("library_600x900.jpg"),
        cache.join(appid).join("library_capsule.jpg"),
    ];
    for p in direct_candidates {
        if p.exists() {
            return Some(p.to_string_lossy().to_string());
        }
    }

    let app_dir = cache.join(appid);
    if let Ok(entries) = fs::read_dir(&app_dir) {
        let mut fallback: Option<PathBuf> = None;
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                for name in ["header.jpg", "library_hero.jpg", "library_600x900.jpg"] {
                    let candidate = p.join(name);
                    if candidate.exists() {
                        if name == "header.jpg" {
                            return Some(candidate.to_string_lossy().to_string());
                        }
                        if fallback.is_none() {
                            fallback = Some(candidate);
                        }
                    }
                }
            } else if let Some(fname) = p.file_name().and_then(|s| s.to_str()) {
                let lower = fname.to_ascii_lowercase();
                if lower.ends_with(".jpg") || lower.ends_with(".png") {
                    if lower.contains("header") {
                        return Some(p.to_string_lossy().to_string());
                    }
                    if fallback.is_none()
                        && (lower.contains("library") || lower.contains("capsule"))
                    {
                        fallback = Some(p);
                    }
                }
            }
        }
        if let Some(fb) = fallback {
            return Some(fb.to_string_lossy().to_string());
        }
    }
    None
}

#[cfg(windows)]
fn scan_steam_games(out: &mut Vec<InstalledGame>) {
    let Some(steam_root) = find_steam_root() else {
        return;
    };

    let mut libraries = vec![steam_root.clone()];
    let vdf_path = steam_root.join("steamapps").join("libraryfolders.vdf");
    if let Ok(content) = fs::read_to_string(&vdf_path) {
        for p in parse_steam_library_paths(&content) {
            if !libraries.iter().any(|existing| existing.eq(&p)) {
                libraries.push(p);
            }
        }
    }

    for lib in libraries {
        let steamapps = lib.join("steamapps");
        let Ok(entries) = fs::read_dir(&steamapps) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(fname) = path.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            if !fname.starts_with("appmanifest_") || !fname.ends_with(".acf") {
                continue;
            }
            let Ok(content) = fs::read_to_string(&path) else {
                continue;
            };
            let Some((appid, raw_name, installdir)) = parse_steam_appmanifest(&content) else {
                continue;
            };
            let name = clean_display_name(&raw_name);
            if SKIP_STEAM_APPIDS.contains(&appid.as_str()) || is_non_game_app_name(&name) {
                continue;
            }

            let game_dir = if installdir.is_empty() {
                None
            } else {
                let d = steamapps.join("common").join(&installdir);
                d.exists().then_some(d)
            };

            let known_exe = KNOWN_STEAM_EXES
                .iter()
                .find(|(id, _)| *id == appid)
                .map(|(_, exe)| (*exe).to_string());

            let detected_exe_path = game_dir.as_deref().and_then(find_primary_exe_in_dir);
            if known_exe.is_none() && detected_exe_path.is_none() {
                continue;
            }
            let process_name = known_exe
                .or_else(|| {
                    detected_exe_path
                        .as_ref()
                        .and_then(|p| p.file_name())
                        .and_then(|s| s.to_str())
                        .map(|s| s.to_string())
                })
                .unwrap_or_default();

            let cover_path = find_steam_cover(&steam_root, &appid);
            let icon_path = resolve_or_extract_icon(&name, detected_exe_path.as_deref(), None);

            out.push(InstalledGame {
                id: format!("steam:{appid}"),
                name,
                process_name,
                launcher: "Steam".to_string(),
                cover_path,
                icon_path,
                install_dir: game_dir.map(|d| d.to_string_lossy().to_string()),
            });
        }
    }
}

#[cfg(windows)]
fn resolve_or_extract_icon(
    name: &str,
    exe_path: Option<&Path>,
    fallback_icon_exe: Option<&Path>,
) -> Option<String> {
    let cached = cached_icon_path(name);
    if cached.exists() {
        return Some(cached.to_string_lossy().to_string());
    }
    if let Some(exe) = exe_path {
        if let Some(p) = extract_and_cache_game_icon(exe, name) {
            return Some(p.to_string_lossy().to_string());
        }
    }
    if let Some(fb) = fallback_icon_exe {
        if let Some(p) = extract_and_cache_game_icon(fb, name) {
            return Some(p.to_string_lossy().to_string());
        }
    }
    None
}

#[cfg(windows)]
fn scan_epic_manifests(out: &mut Vec<InstalledGame>) {
    let program_data =
        std::env::var("ProgramData").unwrap_or_else(|_| r"C:\ProgramData".to_string());
    let local_app_data = std::env::var("LOCALAPPDATA").unwrap_or_default();

    let mut manifest_dirs = vec![PathBuf::from(&program_data)
        .join("Epic")
        .join("EpicGamesLauncher")
        .join("Data")
        .join("Manifests")];
    if !local_app_data.is_empty() {
        manifest_dirs.push(
            PathBuf::from(&local_app_data)
                .join("EpicGamesLauncher")
                .join("Data")
                .join("Manifests"),
        );
        manifest_dirs.push(
            PathBuf::from(&local_app_data)
                .join("Epic Games")
                .join("Launcher")
                .join("Data")
                .join("Manifests"),
        );
    }

    for manifests_dir in manifest_dirs {
        let Ok(entries) = fs::read_dir(&manifests_dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("item") {
                continue;
            }
            let Ok(raw) = fs::read_to_string(&path) else {
                continue;
            };
            let Ok(json) = serde_json::from_str::<serde_json::Value>(&raw) else {
                continue;
            };
            if json
                .get("bIsIncompleteInstall")
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
            {
                continue;
            }
            if let Some(cats) = json.get("AppCategories").and_then(|v| v.as_array()) {
                let is_non_game = cats.iter().any(|c| {
                    c.as_str()
                        .map(|s| {
                            let l = s.to_ascii_lowercase();
                            l.contains("engines") || l.contains("plugins") || l.contains("editors")
                        })
                        .unwrap_or(false)
                });
                if is_non_game {
                    continue;
                }
            }

            let Some(name) = json
                .get("DisplayName")
                .and_then(|v| v.as_str())
                .map(clean_display_name)
                .filter(|s| !s.is_empty() && !is_non_game_app_name(s))
            else {
                continue;
            };
            let app_name = json
                .get("AppName")
                .and_then(|v| v.as_str())
                .unwrap_or(&name)
                .to_string();
            if let Some(main_app) = json.get("MainGameAppName").and_then(|v| v.as_str()) {
                if !main_app.is_empty() && !main_app.eq_ignore_ascii_case(&app_name) {
                    continue;
                }
            }

            let install_loc = json
                .get("InstallLocation")
                .and_then(|v| v.as_str())
                .map(PathBuf::from)
                .filter(|p| p.exists());
            let launch_exe = json
                .get("LaunchExecutable")
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());

            let exe_path = match (&install_loc, &launch_exe) {
                (Some(dir), Some(rel)) => find_primary_exe_in_dir(dir).or_else(|| {
                    let direct = dir.join(rel);
                    direct.exists().then_some(direct)
                }),
                (Some(dir), None) => find_primary_exe_in_dir(dir),
                _ => None,
            };

            let process_name = exe_path
                .as_ref()
                .and_then(|p| p.file_name())
                .and_then(|s| s.to_str())
                .map(|s| s.to_string())
                .or_else(|| {
                    launch_exe
                        .as_deref()
                        .and_then(|s| Path::new(s).file_name())
                        .and_then(|s| s.to_str())
                        .map(|s| s.to_string())
                })
                .unwrap_or_default();
            if process_name.is_empty() {
                continue;
            }

            let icon_path = resolve_or_extract_icon(&name, exe_path.as_deref(), None);

            out.push(InstalledGame {
                id: format!("epic:{app_name}"),
                name,
                process_name,
                launcher: "Epic".to_string(),
                cover_path: None,
                icon_path,
                install_dir: install_loc.map(|d| d.to_string_lossy().to_string()),
            });
        }
    }

    // Also parse ProgramData\Epic\UnrealEngineLauncher\LauncherInstalled.dat if present
    let installed_dat = PathBuf::from(&program_data)
        .join("Epic")
        .join("UnrealEngineLauncher")
        .join("LauncherInstalled.dat");
    if let Ok(raw) = fs::read_to_string(&installed_dat) {
        if let Ok(json) = serde_json::from_str::<serde_json::Value>(&raw) {
            if let Some(list) = json.get("InstallationList").and_then(|v| v.as_array()) {
                for item in list {
                    let Some(loc_str) = item.get("InstallLocation").and_then(|v| v.as_str()) else {
                        continue;
                    };
                    let loc = PathBuf::from(loc_str);
                    if !loc.exists() {
                        continue;
                    }
                    let app_name = item
                        .get("AppName")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .trim();
                    if app_name.starts_with("UE_") {
                        continue;
                    }
                    let folder_name = loc
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or(app_name);
                    let name = clean_display_name(folder_name);
                    if name.is_empty() || is_non_game_app_name(&name) {
                        continue;
                    }
                    let Some(exe_path) = find_primary_exe_in_dir(&loc) else {
                        continue;
                    };
                    let process_name = exe_path
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("")
                        .to_string();
                    let icon_path = resolve_or_extract_icon(&name, Some(&exe_path), None);
                    out.push(InstalledGame {
                        id: format!("epic:{}", normalize_key(&name)),
                        name,
                        process_name,
                        launcher: "Epic".to_string(),
                        cover_path: None,
                        icon_path,
                        install_dir: Some(loc.to_string_lossy().to_string()),
                    });
                }
            }
        }
    }
}

/// Scans Windows Uninstall registry hives for Epic (modern per-user `EpicGames-*`),
/// Rockstar, Ubisoft, EA, Battle.net, and FiveM Enhanced installations.
#[cfg(windows)]
fn scan_registry_uninstall_games(out: &mut Vec<InstalledGame>) {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};

    let roots = [
        (HKEY_CURRENT_USER, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
        (HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
        (HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"),
    ];

    for (hive, base) in roots {
        for sub in win_reg::list_subkeys(hive, base) {
            if sub.starts_with("Steam App ") {
                // Steam scanner already handles Steam apps with full cover art
                continue;
            }
            let full = format!("{base}\\{sub}");
            let Some(raw_name) = win_reg::read_string(hive, &full, "DisplayName") else {
                continue;
            };
            let name = clean_display_name(&raw_name);
            if name.is_empty() || is_non_game_app_name(&name) {
                continue;
            }
            let publisher = win_reg::read_string(hive, &full, "Publisher").unwrap_or_default();
            let pub_lower = publisher.to_ascii_lowercase();
            let sub_lower = sub.to_ascii_lowercase();

            let launcher: Option<&str> = if sub_lower.starts_with("epicgames-") {
                Some("Epic")
            } else if sub_lower.contains("citizenfx_fivem")
                || sub_lower == "fivem"
                || sub_lower == "fivem-for-gtav-enhanced"
                || (sub_lower.starts_with("fivem")
                    && (pub_lower.contains("cfx.re")
                        || pub_lower.contains("citizenfx")
                        || pub_lower.contains("rockstar")))
            {
                Some("FiveM")
            } else if pub_lower.contains("rockstar games") {
                Some("Rockstar")
            } else if sub_lower.starts_with("uplay install ") || pub_lower == "ubisoft" {
                Some("Ubisoft")
            } else if pub_lower.contains("blizzard") || pub_lower.contains("activision") {
                Some("Battle.net")
            } else if pub_lower.contains("electronic arts") {
                Some("EA")
            } else {
                None
            };
            let Some(launcher) = launcher else {
                continue;
            };

            let install_loc = win_reg::read_string(hive, &full, "InstallLocation")
                .map(|s| PathBuf::from(s.trim().trim_matches('"')))
                .filter(|p| p.exists() && p.is_dir());
            let icon_exe = win_reg::read_string(hive, &full, "DisplayIcon")
                .as_deref()
                .and_then(clean_icon_exe_path);

            let detected_exe = install_loc
                .as_deref()
                .and_then(find_primary_exe_in_dir)
                .or_else(|| {
                    icon_exe.clone().filter(|p| {
                        p.extension()
                            .and_then(|e| e.to_str())
                            .map(|e| e.eq_ignore_ascii_case("exe"))
                            .unwrap_or(false)
                    })
                });

            // FiveM runs as FiveM_GTAProcess.exe even though its install folder has FiveM.exe
            let process_name = if launcher == "FiveM" {
                "FiveM_GTAProcess.exe".to_string()
            } else {
                let Some(ref exe) = detected_exe else {
                    continue;
                };
                exe.file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_string()
            };
            if process_name.is_empty() {
                continue;
            }
            if install_loc.is_none() && detected_exe.is_none() {
                continue;
            }

            let icon_path = resolve_or_extract_icon(
                &name,
                detected_exe.as_deref(),
                icon_exe.as_deref(),
            );

            out.push(InstalledGame {
                id: format!("{}:{}", launcher.to_ascii_lowercase(), normalize_key(&name)),
                name,
                process_name,
                launcher: launcher.to_string(),
                cover_path: None,
                icon_path,
                install_dir: install_loc.map(|d| d.to_string_lossy().to_string()),
            });
        }
    }
}

#[cfg(windows)]
fn scan_rockstar_registry(out: &mut Vec<InstalledGame>) {
    use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE;

    for base in [
        r"SOFTWARE\WOW6432Node\Rockstar Games",
        r"SOFTWARE\Rockstar Games",
    ] {
        for sub in win_reg::list_subkeys(HKEY_LOCAL_MACHINE, base) {
            let mut name = clean_display_name(&sub);
            if name.eq_ignore_ascii_case("GTAV Enhanced") {
                name = "Grand Theft Auto V Enhanced".to_string();
            }
            if name.is_empty() || is_non_game_app_name(&name) || name.eq_ignore_ascii_case("launcher") {
                continue;
            }
            let full = format!("{base}\\{sub}");
            let Some(folder) = win_reg::read_string(HKEY_LOCAL_MACHINE, &full, "InstallFolder")
                .or_else(|| win_reg::read_string(HKEY_LOCAL_MACHINE, &full, "GameFolder"))
                .map(PathBuf::from)
                .filter(|p| p.exists() && p.is_dir())
            else {
                continue;
            };
            let Some(exe) = find_primary_exe_in_dir(&folder) else {
                continue;
            };
            let process_name = exe
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_string();
            if process_name.is_empty() {
                continue;
            }
            let icon_path = resolve_or_extract_icon(&name, Some(&exe), None);
            out.push(InstalledGame {
                id: format!("rockstar:{}", normalize_key(&name)),
                name,
                process_name,
                launcher: "Rockstar".to_string(),
                cover_path: None,
                icon_path,
                install_dir: Some(folder.to_string_lossy().to_string()),
            });
        }
    }
}

#[cfg(windows)]
fn scan_gog_registry(out: &mut Vec<InstalledGame>) {
    use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE;

    let base = r"SOFTWARE\WOW6432Node\GOG.com\Games";
    for sub in win_reg::list_subkeys(HKEY_LOCAL_MACHINE, base) {
        let full = format!("{base}\\{sub}");
        let Some(name) = win_reg::read_string(HKEY_LOCAL_MACHINE, &full, "gameName")
            .map(|s| clean_display_name(&s))
            .filter(|s| !s.is_empty() && !is_non_game_app_name(s))
        else {
            continue;
        };
        let exe_path = win_reg::read_string(HKEY_LOCAL_MACHINE, &full, "exe")
            .map(PathBuf::from)
            .filter(|p| p.exists());
        let install_dir = win_reg::read_string(HKEY_LOCAL_MACHINE, &full, "path")
            .map(PathBuf::from)
            .filter(|p| p.exists());
        let chosen_exe = exe_path.or_else(|| install_dir.as_deref().and_then(find_primary_exe_in_dir));
        let Some(exe) = chosen_exe else {
            continue;
        };
        let process_name = exe
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string();
        if process_name.is_empty() {
            continue;
        }
        let icon_path = resolve_or_extract_icon(&name, Some(&exe), None);
        out.push(InstalledGame {
            id: format!("gog:{sub}"),
            name,
            process_name,
            launcher: "GOG".to_string(),
            cover_path: None,
            icon_path,
            install_dir: install_dir.map(|d| d.to_string_lossy().to_string()),
        });
    }
}

#[cfg(windows)]
fn scan_riot_games(out: &mut Vec<InstalledGame>) {
    let program_data =
        std::env::var("ProgramData").unwrap_or_else(|_| r"C:\ProgramData".to_string());
    let meta_dir = PathBuf::from(program_data)
        .join("Riot Games")
        .join("Metadata");

    let riot_titles = [
        (
            "valorant.live",
            "VALORANT",
            "VALORANT-Win64-Shipping.exe",
            r"C:\Riot Games\VALORANT\live\VALORANT.exe",
        ),
        (
            "league_of_legends.live",
            "League of Legends",
            "League of Legends.exe",
            r"C:\Riot Games\League of Legends\Game\League of Legends.exe",
        ),
    ];

    for (meta_sub, display_name, proc_name, fallback_exe) in riot_titles {
        let has_meta = meta_dir.join(meta_sub).exists();
        let fallback_path = PathBuf::from(fallback_exe);
        if !has_meta && !fallback_path.exists() {
            continue;
        }
        let icon_path = resolve_or_extract_icon(
            display_name,
            fallback_path.exists().then_some(fallback_path.as_path()),
            None,
        );

        out.push(InstalledGame {
            id: format!("riot:{meta_sub}"),
            name: display_name.to_string(),
            process_name: proc_name.to_string(),
            launcher: "Riot".to_string(),
            cover_path: None,
            icon_path,
            install_dir: fallback_path
                .parent()
                .filter(|p| p.exists())
                .map(|p| p.to_string_lossy().to_string()),
        });
    }
}

#[cfg(windows)]
fn scan_xbox_games(out: &mut Vec<InstalledGame>) {
    let drives = list_drives().unwrap_or_default();
    let mut roots: Vec<PathBuf> = drives
        .into_iter()
        .map(|d| PathBuf::from(d.mount_path).join("XboxGames"))
        .collect();
    if roots.is_empty() {
        roots.push(PathBuf::from(r"C:\XboxGames"));
    }

    for root in roots {
        let Ok(entries) = fs::read_dir(&root) else {
            continue;
        };
        for entry in entries.flatten() {
            let game_dir = entry.path();
            if !game_dir.is_dir() {
                continue;
            }
            let content_dir = game_dir.join("Content");
            let config_path = content_dir.join("MicrosoftGame.config");
            let Ok(xml) = fs::read_to_string(&config_path) else {
                continue;
            };

            // Xbox DLCs / Add-On packs have no <Executable Name="..."> entry
            let Some(exe_rel) =
                extract_xml_attr(&xml, "Executable", "Name").filter(|s| !s.trim().is_empty())
            else {
                continue;
            };

            let folder_name = game_dir
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("Xbox Game")
                .to_string();
            let raw_name = extract_xml_attr(&xml, "ShellVisuals", "DefaultDisplayName")
                .or_else(|| extract_xml_tag(&xml, "DisplayName"))
                .filter(|s| !s.starts_with("ms-resource:") && !s.trim().is_empty())
                .unwrap_or(folder_name);
            let name = clean_display_name(&raw_name);
            if name.is_empty() || is_non_game_app_name(&name) {
                continue;
            }

            let exe_path = {
                let direct = content_dir.join(&exe_rel);
                if direct.exists() {
                    Some(direct)
                } else {
                    find_primary_exe_in_dir(&content_dir)
                }
            };
            let process_name = exe_path
                .as_ref()
                .and_then(|p| p.file_name())
                .and_then(|s| s.to_str())
                .map(|s| s.to_string())
                .or_else(|| {
                    Path::new(&exe_rel)
                        .file_name()
                        .and_then(|s| s.to_str())
                        .map(|s| s.to_string())
                })
                .unwrap_or_default();
            if process_name.is_empty() {
                continue;
            }

            let cover_rel = extract_xml_attr(&xml, "ShellVisuals", "SplashScreenImage")
                .or_else(|| extract_xml_attr(&xml, "ShellVisuals", "Square480x480Logo"))
                .or_else(|| extract_xml_attr(&xml, "ShellVisuals", "Square150x150Logo"));
            let cover_path = cover_rel
                .as_deref()
                .map(|r| content_dir.join(r))
                .filter(|p| p.exists())
                .map(|p| p.to_string_lossy().to_string());

            let icon_path = resolve_or_extract_icon(&name, exe_path.as_deref(), None);

            let slug = normalize_key(&name);
            out.push(InstalledGame {
                id: format!("xbox:{slug}"),
                name,
                process_name,
                launcher: "Xbox".to_string(),
                cover_path,
                icon_path,
                install_dir: Some(game_dir.to_string_lossy().to_string()),
            });
        }
    }
}

#[cfg(windows)]
fn scan_fivem(out: &mut Vec<InstalledGame>) {
    let Ok(local_app_data) = std::env::var("LOCALAPPDATA") else {
        return;
    };
    let variants = [
        ("FiveM", "FiveM", "FiveM.exe"),
        ("FiveM for GTAV Enhanced", "FiveM for GTAV Enhanced", "FiveM.exe"),
    ];
    for (folder, display, exe_name) in variants {
        let dir = PathBuf::from(&local_app_data).join(folder);
        let exe = dir.join(exe_name);
        if !exe.exists() {
            continue;
        }
        let icon_path = resolve_or_extract_icon(display, Some(&exe), None);
        out.push(InstalledGame {
            id: format!("fivem:{}", normalize_key(display)),
            name: display.to_string(),
            process_name: "FiveM_GTAProcess.exe".to_string(),
            launcher: "FiveM".to_string(),
            cover_path: None,
            icon_path,
            install_dir: Some(dir.to_string_lossy().to_string()),
        });
    }
}

#[cfg(windows)]
fn scan_roblox(out: &mut Vec<InstalledGame>) {
    let Ok(local_app_data) = std::env::var("LOCALAPPDATA") else {
        return;
    };
    let versions_dir = PathBuf::from(local_app_data).join("Roblox").join("Versions");
    let Ok(entries) = fs::read_dir(&versions_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let exe = entry.path().join("RobloxPlayerBeta.exe");
        if exe.exists() {
            let icon_path = resolve_or_extract_icon("Roblox", Some(&exe), None);
            out.push(InstalledGame {
                id: "roblox".to_string(),
                name: "Roblox".to_string(),
                process_name: "RobloxPlayerBeta.exe".to_string(),
                launcher: "Roblox".to_string(),
                cover_path: None,
                icon_path,
                install_dir: Some(entry.path().to_string_lossy().to_string()),
            });
            break;
        }
    }
}

fn extract_xml_attr(xml: &str, tag: &str, attr: &str) -> Option<String> {
    let needle = format!("<{tag}");
    let start = xml.find(&needle)?;
    let rest = &xml[start..];
    let end = rest.find('>')?;
    let elem = &rest[..end];
    let attr_needle = format!("{attr}=\"");
    let a_start = elem.find(&attr_needle)? + attr_needle.len();
    let val_rest = &elem[a_start..];
    let a_end = val_rest.find('"')?;
    Some(val_rest[..a_end].trim().to_string())
}

fn extract_xml_tag(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].find(&close)?;
    Some(xml[start..start + end].trim().to_string())
}

/// Searches up to depth 4 inside a game's install directory for the most likely game executable.
fn find_primary_exe_in_dir(dir: &Path) -> Option<PathBuf> {
    let mut candidates: Vec<(PathBuf, u64, bool)> = Vec::new();
    let mut stack: Vec<(PathBuf, u8)> = vec![(dir.to_path_buf(), 0)];

    while let Some((cur, depth)) = stack.pop() {
        let Ok(entries) = fs::read_dir(&cur) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if meta.is_dir() {
                if depth < 4 {
                    let fname = path
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    if matches!(
                        fname.as_str(),
                        "_commonredist"
                            | "redist"
                            | "directx"
                            | "easyanticheat"
                            | "battleye"
                            | "crashreportclient"
                            | "engine"
                    ) {
                        continue;
                    }
                    stack.push((path, depth + 1));
                }
                continue;
            }
            if !path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("exe"))
                .unwrap_or(false)
            {
                continue;
            }
            let Some(fname) = path.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            let lower = fname.to_ascii_lowercase();
            if SKIP_EXE_SUBSTRINGS.iter().any(|bad| lower.contains(bad)) {
                continue;
            }
            let is_shipping = lower.contains("-win64-shipping.exe")
                || lower.contains("_dx11.exe")
                || lower.contains("_dx12.exe");
            candidates.push((path, meta.len(), is_shipping));
        }
    }

    candidates.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| b.1.cmp(&a.1)));
    candidates.into_iter().next().map(|(p, _, _)| p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_steam_library_vdf_and_appmanifest() {
        let vdf = r#"
"libraryfolders"
{
    "0"
    {
        "path"      "C:\\Program Files (x86)\\Steam"
    }
    "1"
    {
        "path"      "D:\\SteamLibrary"
    }
}
"#;
        let paths = parse_steam_library_paths(vdf);
        assert_eq!(paths.len(), 2);
        assert_eq!(paths[0], PathBuf::from(r"C:\Program Files (x86)\Steam"));
        assert_eq!(paths[1], PathBuf::from(r"D:\SteamLibrary"));

        let acf = r#"
"AppState"
{
    "appid"         "730"
    "name"          "Counter-Strike 2"
    "installdir"    "Counter-Strike Global Offensive"
}
"#;
        let parsed = parse_steam_appmanifest(acf).expect("manifest parses");
        assert_eq!(parsed.0, "730");
        assert_eq!(parsed.1, "Counter-Strike 2");
        assert_eq!(parsed.2, "Counter-Strike Global Offensive");
    }

    #[test]
    fn live_discovery_excludes_launchers_and_dlc_stubs() {
        assert!(is_non_game_app_name("Rockstar Games Launcher"));
        assert!(is_non_game_app_name("Minecraft Launcher"));
        assert!(is_non_game_app_name("UE Prerequisites (x64)"));
        assert!(!is_non_game_app_name("Grand Theft Auto V Enhanced"));
        assert!(!is_non_game_app_name("Fortnite"));
        assert!(!is_non_game_app_name("Red Dead Redemption 2"));
    }

    #[test]
    fn deduplicates_same_install_dir_and_prefers_specific_name() {
        let deduped = deduplicate_games(vec![
            InstalledGame {
                id: "rockstar:gtav".into(),
                name: "Grand Theft Auto V".into(),
                process_name: "GTA5.exe".into(),
                launcher: "Rockstar".into(),
                cover_path: None,
                icon_path: None,
                install_dir: Some(r"D:\Grand Theft Auto V Legacy\".into()),
            },
            InstalledGame {
                id: "rockstar:gtavlegacy".into(),
                name: "Grand Theft Auto V Legacy".into(),
                process_name: "GTA5.exe".into(),
                launcher: "Rockstar".into(),
                cover_path: None,
                icon_path: Some("icon.png".into()),
                install_dir: Some(r"d:\grand theft auto v legacy".into()),
            },
            InstalledGame {
                id: "rockstar:gtavenhanced".into(),
                name: "Grand Theft Auto V Enhanced".into(),
                process_name: "GTA5_Enhanced.exe".into(),
                launcher: "Rockstar".into(),
                cover_path: None,
                icon_path: None,
                install_dir: Some(r"C:\Program Files\Rockstar Games\Grand Theft Auto V Enhanced".into()),
            },
        ]);
        assert_eq!(deduped.len(), 2);
        assert_eq!(deduped[0].name, "Grand Theft Auto V Enhanced");
        assert_eq!(deduped[1].name, "Grand Theft Auto V Legacy");
        assert_eq!(deduped[1].icon_path.as_deref(), Some("icon.png"));
    }
}
