use clippy_core::config::AppConfig;
use parking_lot::Mutex;
use std::collections::HashMap;
use std::path::Path;
use std::sync::OnceLock;

#[derive(Debug, Clone)]
pub struct DetectedTarget {
    pub hwnd: isize,
    pub pid: u32,
    pub process_name: String,
    pub game_name: String,
}

const KNOWN_GAME_EXES: &[(&str, &str)] = &[
    ("rocketleague.exe", "Rocket League"),
    ("fivem_gtaprocess.exe", "FiveM"),
    ("fivem_b", "FiveM"),
    ("gta5.exe", "Grand Theft Auto V"),
    ("gta5_enhanced.exe", "Grand Theft Auto V"),
    ("cs2.exe", "Counter-Strike 2"),
    ("valorant-win64-shipping.exe", "VALORANT"),
    ("fortniteclient-win64-shipping.exe", "Fortnite"),
    ("readyornot-win64-shipping.exe", "Ready or Not"),
    ("readyornotsteam-win64-shipping.exe", "Ready or Not"),
    ("holdfast naw.exe", "Holdfast: Nations At War"),
    ("r5apex.exe", "Apex Legends"),
    ("overwatch.exe", "Overwatch 2"),
    ("rustclient.exe", "Rust"),
    ("cod.exe", "Call of Duty"),
    ("escapefromtarkov.exe", "Escape from Tarkov"),
    ("helldivers2.exe", "Helldivers 2"),
    ("eldenring.exe", "Elden Ring"),
    ("javaw.exe", "Minecraft"),
    ("minecraft.windows.exe", "Minecraft"),
    ("league of legends.exe", "League of Legends"),
    ("dota2.exe", "Dota 2"),
    ("rainbowsix.exe", "Rainbow Six Siege"),
    ("rainbowsix_dx11.exe", "Rainbow Six Siege"),
    ("deadlock.exe", "Deadlock"),
    ("marvel-win64-shipping.exe", "Marvel Rivals"),
];

const GAME_PATH_MARKERS: &[&str] = &[
    "\\steamapps\\common\\",
    "\\epic games\\",
    "\\riot games\\",
    "\\rockstar games\\",
    "\\ubisoft game launcher\\games\\",
    "\\ea games\\",
    "\\origin games\\",
    "\\xboxgames\\",
    "\\battle.net\\",
    "\\gog galaxy\\games\\",
    "\\fivem\\",
    "\\fivem.app\\",
    "\\curseforge\\",
    "\\hoyoverse\\",
    "\\wargaming",
];

const ALWAYS_IGNORE: &[&str] = &[
    "textinputhost.exe",
    "shellexperiencehost.exe",
    "startmenuexperiencehost.exe",
    "searchhost.exe",
    "applicationframehost.exe",
    "lockapp.exe",
    "gamebar.exe",
    "nvidia overlay.exe",
    "snippingtool.exe",
    "screenclippinghost.exe",
    "sharex.exe",
    "lightshot.exe",
    "gyazo.exe",
    "obs64.exe",
    "obs32.exe",
    "streamlabs obs.exe",
    "clippy-ui.exe",
    "clippy-background.exe",
    "clippy-daemon.exe",
    "medal.exe",
    "medalencoder.exe",
    "discord.exe",
    "t3 code.exe",
    "t3 code (beta).exe",
    "t3-code.exe",
    "explorer.exe",
    "chrome.exe",
    "msedge.exe",
    "firefox.exe",
    "brave.exe",
    "opera.exe",
    "vivaldi.exe",
    "spotify.exe",
    "code.exe",
    "cursor.exe",
    "windowsterminal.exe",
    "wt.exe",
    "notepad.exe",
    "photos.exe",
    "vlc.exe",
    "mpv.exe",
    // Game launchers & anti-cheat helpers (prevent alt-tabbing to launchers from hijacking capture)
    "steam.exe",
    "steamwebhelper.exe",
    "epicgameslauncher.exe",
    "epicwebhelper.exe",
    "riotclientservices.exe",
    "riotclientux.exe",
    "riotclientuxrender.exe",
    "battle.net.exe",
    "blizzardbrowser.exe",
    "eadesktop.exe",
    "eabackgroundservice.exe",
    "origin.exe",
    "upc.exe",
    "ubisoftconnect.exe",
    "galaxyclient.exe",
    "launcher.exe",
    "launcherpatcher.exe",
    "rockstarservice.exe",
    "socialclubhelper.exe",
    "xboxpcapp.exe",
    "curseforge.exe",
    "overwolf.exe",
    "vgc.exe",
    "vgtray.exe",
    "easyanticheat.exe",
    "easyanticheat_eos.exe",
    "beservice.exe",
    "battleye.exe",
];

const DESKTOP_FRAMEWORK_DLLS: &[&str] = &[
    "chrome.dll",
    "msedge.dll",
    "libcef.dll",
    "xul.dll",
    "microsoft.ui.xaml.dll",
    "windows.ui.xaml.dll",
    "wpfgfx_v0400.dll",
    "qt6widgets.dll",
    "qt5widgets.dll",
];

const GAME_GRAPHICS_DLLS: &[&str] = &[
    "d3d12.dll",
    "d3d12core.dll",
    "d3d11.dll",
    "d3d9.dll",
    "d3d8.dll",
    "vulkan-1.dll",
    "opengl32.dll",
    "unityplayer.dll",
    "steam_api64.dll",
    "steam_api.dll",
    "eossdk-win64-shipping.dll",
    "xinput1_4.dll",
    "xinput1_3.dll",
    "dinput8.dll",
];

fn classify_process_modules<'a>(modules: impl IntoIterator<Item = &'a str>) -> bool {
    let mut has_3d_or_game_dll = false;
    for raw in modules {
        let m = raw.to_ascii_lowercase();
        if DESKTOP_FRAMEWORK_DLLS.iter().any(|&d| m == d) {
            return false;
        }
        if GAME_GRAPHICS_DLLS.iter().any(|&g| m == g) {
            has_3d_or_game_dll = true;
        }
    }
    has_3d_or_game_dll
}

fn is_system_or_utility_path(lower_path: &str) -> bool {
    lower_path.starts_with("c:\\windows\\")
        || lower_path.contains("\\systemapps\\")
        || lower_path.contains("\\nvidia corporation\\")
        || lower_path.contains("\\windowsapps\\microsoft.")
}

#[cfg(windows)]
fn process_looks_like_3d_game(pid: u32) -> bool {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Module32FirstW, Module32NextW, MODULEENTRY32W,
        TH32CS_SNAPMODULE, TH32CS_SNAPMODULE32,
    };

    static PID_CACHE: OnceLock<Mutex<HashMap<u32, bool>>> = OnceLock::new();
    let cache = PID_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(&cached) = cache.lock().get(&pid) {
        return cached;
    }

    let result = unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32, pid) else {
            return false;
        };
        let mut entry = MODULEENTRY32W {
            dwSize: std::mem::size_of::<MODULEENTRY32W>() as u32,
            ..Default::default()
        };
        let mut names = Vec::new();
        if Module32FirstW(snap, &mut entry).is_ok() {
            loop {
                let nul = entry
                    .szModule
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szModule.len());
                names.push(String::from_utf16_lossy(&entry.szModule[..nul]));
                if Module32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
        classify_process_modules(names.iter().map(|s| s.as_str()))
    };

    let mut guard = cache.lock();
    if guard.len() >= 256 {
        guard.clear();
    }
    guard.insert(pid, result);
    result
}

fn clean_game_title(process_name: &str, window_title: &str) -> String {
    let lower_exe = process_name.to_lowercase();
    for (pattern, friendly) in KNOWN_GAME_EXES {
        if lower_exe == *pattern || lower_exe.starts_with(pattern) {
            return (*friendly).to_string();
        }
    }

    let trimmed = window_title.trim();
    if !trimmed.is_empty() {
        // Strip engine suffixes like "Rocket League (64-bit, DX11, Cooked)"
        if let Some((before, _)) = trimmed.split_once(" (64-bit") {
            let b = before.trim();
            if !b.is_empty() {
                return b.to_string();
            }
        }
        return trimmed.to_string();
    }

    process_name
        .trim_end_matches(".exe")
        .trim_end_matches(".EXE")
        .to_string()
}

fn is_path_in_game_library(full_path: &str) -> bool {
    let lower = full_path.to_lowercase();
    GAME_PATH_MARKERS.iter().any(|m| lower.contains(m))
}

fn is_known_game_exe(process_name: &str) -> bool {
    let lower = process_name.to_lowercase();
    KNOWN_GAME_EXES
        .iter()
        .any(|(pat, _)| lower == *pat || lower.starts_with(pat))
}

#[cfg(windows)]
fn inspect_hwnd(
    hwnd: windows::Win32::Foundation::HWND,
    config: &AppConfig,
    allow_minimized: bool,
) -> Option<DetectedTarget> {
    use windows::core::PWSTR;
    use windows::Win32::Foundation::{CloseHandle, RECT};
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromRect, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowLongW, GetWindowPlacement, GetWindowRect, GetWindowTextW,
        GetWindowThreadProcessId, IsIconic, IsWindowVisible, GWL_STYLE, WINDOWPLACEMENT,
        WS_CAPTION,
    };

    unsafe {
        if hwnd.0.is_null() || !IsWindowVisible(hwnd).as_bool() {
            return None;
        }
        let minimized = IsIconic(hwnd).as_bool();
        if minimized && !allow_minimized {
            return None;
        }

        // Fast-reject tiny/non-game windows (tooltips, overlays, tray helpers) via user32 rect
        // BEFORE calling OpenProcess + QueryFullProcessImageNameW.
        let mut cached_rect: Option<RECT> = None;
        if !minimized {
            let mut r = RECT::default();
            if GetWindowRect(hwnd, &mut r).is_err() {
                return None;
            }
            let ww = r.right - r.left;
            let wh = r.bottom - r.top;
            if ww < 800 || wh < 450 {
                return None;
            }
            cached_rect = Some(r);
        }

        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return None;
        }

        let proc_handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut path_buf = [0u16; 1024];
        let mut size = path_buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            proc_handle,
            PROCESS_NAME_WIN32,
            PWSTR(path_buf.as_mut_ptr()),
            &mut size,
        );
        let _ = CloseHandle(proc_handle);
        if ok.is_err() || size == 0 {
            return None;
        }

        let full_path = String::from_utf16_lossy(&path_buf[..size as usize]);
        let lower_path = full_path.to_lowercase();

        let process_name = Path::new(&full_path)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("unknown.exe")
            .to_string();

        let lower = process_name.to_lowercase();
        if ALWAYS_IGNORE.contains(&lower.as_str()) {
            return None;
        }

        let is_ignored = config
            .games
            .ignored_executables
            .iter()
            .any(|ig| ig.eq_ignore_ascii_case(&lower));
        if is_ignored {
            return None;
        }

        let is_explicit = config
            .games
            .custom_game_executables
            .iter()
            .any(|g| g.eq_ignore_ascii_case(&lower));

        let known_or_library =
            is_explicit || is_known_game_exe(&process_name) || is_path_in_game_library(&full_path);

        // Skip Windows OS / SystemApps / WindowsApps Microsoft utilities (like Snipping Tool)
        // unless the user explicitly added it or it's a known game (e.g. Minecraft UWP)
        if !known_or_library && is_system_or_utility_path(&lower_path) {
            return None;
        }

        let mut title_buf = [0u16; 256];
        let title_len = GetWindowTextW(hwnd, &mut title_buf);
        let window_title = if title_len > 0 {
            String::from_utf16_lossy(&title_buf[..title_len as usize])
        } else {
            String::new()
        };

        let (has_size, covers_monitor) = if minimized {
            let mut wp = WINDOWPLACEMENT {
                length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
                ..Default::default()
            };
            if GetWindowPlacement(hwnd, &mut wp).is_ok() {
                let r = wp.rcNormalPosition;
                let ww = r.right - r.left;
                let wh = r.bottom - r.top;
                let mon = MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST);
                let mut mi = MONITORINFO {
                    cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                let covers = if GetMonitorInfoW(mon, &mut mi).as_bool() {
                    let mw = (mi.rcMonitor.right - mi.rcMonitor.left).max(1);
                    let mh = (mi.rcMonitor.bottom - mi.rcMonitor.top).max(1);
                    ww * 10 >= mw * 9 && wh * 10 >= mh * 9
                } else {
                    false
                };
                (ww >= 800 && wh >= 450, covers)
            } else {
                (true, true)
            }
        } else if let Some(win_rect) = cached_rect {
            let ww = win_rect.right - win_rect.left;
            let wh = win_rect.bottom - win_rect.top;
            let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            let covers = if GetMonitorInfoW(mon, &mut mi).as_bool() {
                let mw = (mi.rcMonitor.right - mi.rcMonitor.left).max(1);
                let mh = (mi.rcMonitor.bottom - mi.rcMonitor.top).max(1);
                ww * 10 >= mw * 9 && wh * 10 >= mh * 9
            } else {
                false
            };
            (true, covers)
        } else {
            (false, false)
        };

        // Require the game to actually have opened its main window (skip tiny splash/minimized startup boxes).
        // Unknown apps must be true borderless/fullscreen (no WS_CAPTION titlebar) AND load a 3D game/graphics DLL
        // without being a browser, Electron, WinUI, WPF, or Qt desktop app.
        let is_game = if known_or_library {
            has_size
        } else if covers_monitor && !window_title.is_empty() {
            let style = GetWindowLongW(hwnd, GWL_STYLE);
            let has_titlebar = (style & WS_CAPTION.0 as i32) == WS_CAPTION.0 as i32;
            !has_titlebar && process_looks_like_3d_game(pid)
        } else {
            false
        };

        if !is_game {
            return None;
        }

        let game_name = clean_game_title(&process_name, &window_title);
        clippy_core::game_icons::extract_and_cache_game_icon(Path::new(&full_path), &game_name);

        Some(DetectedTarget {
            hwnd: hwnd.0 as isize,
            pid,
            game_name,
            process_name,
        })
    }
}

/// Finds the best active game window—preferring the foreground game, or keeping/finding
/// a running game in the background (so alt-tabbing to Clippy or Discord still clips the game!).
#[cfg(windows)]
pub fn detect_best_game_target(
    config: &AppConfig,
    sticky_hwnd: Option<isize>,
) -> Option<DetectedTarget> {
    use windows::Win32::Foundation::{BOOL, HWND, LPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GetForegroundWindow, IsWindow};

    unsafe {
        // 1. Check foreground window first
        let fg = GetForegroundWindow();
        if let Some(target) = inspect_hwnd(fg, config, false) {
            return Some(target);
        }

        // 2. If we were already capturing a game and its window is still alive, stay locked onto it
        //    even while minimized (Alt+Tabbing out of fullscreen-exclusive games won't reset capture).
        if let Some(raw) = sticky_hwnd {
            let hwnd = HWND(raw as *mut _);
            if IsWindow(hwnd).as_bool() {
                if let Some(target) = inspect_hwnd(hwnd, config, true) {
                    return Some(target);
                }
            }
        }

        // 3. Otherwise scan all visible top-level windows for a running Steam/Epic/Riot/known game
        struct EnumCtx<'a> {
            config: &'a AppConfig,
            found: Option<DetectedTarget>,
        }
        unsafe extern "system" fn enum_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
            let ctx = &mut *(lparam.0 as *mut EnumCtx<'_>);
            if let Some(target) = inspect_hwnd(hwnd, ctx.config, false) {
                ctx.found = Some(target);
                return BOOL(0); // stop at first top-most game window (Z-order)
            }
            BOOL(1)
        }

        let mut ctx = EnumCtx {
            config,
            found: None,
        };
        let _ = EnumWindows(Some(enum_cb), LPARAM(&mut ctx as *mut _ as isize));
        ctx.found
    }
}

/// Returns `true` when `game_hwnd` is visible (not minimized) and not covered by another
/// focused window on the same monitor. On multi-monitor setups, focusing Discord/Clippy on a
/// second monitor still returns `true` because the game remains unobstructed on its own monitor.
#[cfg(windows)]
pub fn is_window_visible_on_monitor(game_hwnd: isize) -> bool {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Gdi::{MonitorFromWindow, MONITOR_DEFAULTTONEAREST};
    use windows::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible,
    };

    if game_hwnd == 0 {
        return false;
    }
    unsafe {
        let hwnd = HWND(game_hwnd as *mut _);
        if !IsWindow(hwnd).as_bool() || !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool()
        {
            return false;
        }
        let fg = GetForegroundWindow();
        if fg.0.is_null() || fg == hwnd {
            return true;
        }
        let mut game_pid = 0u32;
        let mut fg_pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut game_pid));
        GetWindowThreadProcessId(fg, Some(&mut fg_pid));
        if game_pid != 0 && game_pid == fg_pid {
            return true;
        }
        let game_mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let fg_mon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
        fg_mon != game_mon
    }
}

#[cfg(not(windows))]
pub fn is_window_visible_on_monitor(_game_hwnd: isize) -> bool {
    true
}

/// Lists all currently running process executable names (lowercase, deduplicated) so
/// per-application overrides apply whenever an override app is running regardless of focus.
#[cfg(windows)]
pub fn list_running_process_names() -> Vec<String> {
    use std::collections::HashSet;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };

    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return Vec::new();
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };

        let mut names: HashSet<String> = HashSet::new();
        if Process32FirstW(snapshot, &mut entry).is_ok() {
            loop {
                let nul = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let exe = String::from_utf16_lossy(&entry.szExeFile[..nul]);
                if !exe.is_empty() {
                    names.insert(exe.to_ascii_lowercase());
                }
                if Process32NextW(snapshot, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snapshot);
        names.into_iter().collect()
    }
}

/// Lists display names of all open game windows (including minimized ones) so display-name
/// overrides from Installed Game Cards stay active regardless of window focus.
#[cfg(windows)]
pub fn list_running_game_names(config: &AppConfig) -> Vec<String> {
    use windows::Win32::Foundation::{BOOL, HWND, LPARAM};
    use windows::Win32::UI::WindowsAndMessaging::EnumWindows;

    struct EnumCtx<'a> {
        config: &'a AppConfig,
        names: Vec<String>,
    }
    unsafe extern "system" fn enum_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &mut *(lparam.0 as *mut EnumCtx<'_>);
        if let Some(target) = inspect_hwnd(hwnd, ctx.config, true) {
            if !ctx
                .names
                .iter()
                .any(|n| n.eq_ignore_ascii_case(&target.game_name))
            {
                ctx.names.push(target.game_name);
            }
        }
        BOOL(1)
    }

    unsafe {
        let mut ctx = EnumCtx {
            config,
            names: Vec::new(),
        };
        let _ = EnumWindows(Some(enum_cb), LPARAM(&mut ctx as *mut _ as isize));
        ctx.names
    }
}

#[cfg(not(windows))]
pub fn foreground_process_name() -> Option<String> {
    None
}

#[cfg(not(windows))]
pub fn list_running_process_names() -> Vec<String> {
    Vec::new()
}

#[cfg(not(windows))]
pub fn list_running_game_names(_config: &AppConfig) -> Vec<String> {
    Vec::new()
}

#[cfg(not(windows))]
pub fn detect_best_game_target(
    _config: &AppConfig,
    _sticky_hwnd: Option<isize>,
) -> Option<DetectedTarget> {
    None
}

/// Picks the primary root PID from a map of `pid -> parent_pid` for a single executable.
/// Prefers roots (whose parent is not in the map) that own the most child processes in the
/// map (e.g. Discord's main process tree over an independent crash/clips helper), breaking
/// ties by lowest PID so repeated scans never oscillate due to HashMap iteration order.
fn pick_primary_root_pid(procs: &HashMap<u32, u32>) -> Option<u32> {
    if procs.is_empty() {
        return None;
    }
    let mut child_counts: HashMap<u32, usize> = HashMap::new();
    for &parent in procs.values() {
        if procs.contains_key(&parent) {
            *child_counts.entry(parent).or_insert(0) += 1;
        }
    }
    let roots: Vec<u32> = procs
        .iter()
        .filter(|(_, parent)| !procs.contains_key(parent))
        .map(|(&pid, _)| pid)
        .collect();
    let candidates = if roots.is_empty() {
        procs.keys().copied().collect()
    } else {
        roots
    };
    candidates.into_iter().min_by_key(|&pid| {
        let children = child_counts.get(&pid).copied().unwrap_or(0);
        (std::cmp::Reverse(children), pid)
    })
}

/// Finds the root PID of a running comms app (e.g. Discord.exe) so Process Loopback
/// captures the entire Discord process tree (audio utility subprocess included).
#[cfg(windows)]
pub fn find_comms_root_pid(comms_apps: &[String]) -> Option<u32> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };

    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };

        let mut matches: HashMap<u32, u32> = HashMap::new();
        if Process32FirstW(snapshot, &mut entry).is_ok() {
            loop {
                let nul = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let exe = String::from_utf16_lossy(&entry.szExeFile[..nul]);
                if comms_apps.iter().any(|app| app.eq_ignore_ascii_case(&exe)) {
                    matches.insert(entry.th32ProcessID, entry.th32ParentProcessID);
                }
                if Process32NextW(snapshot, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snapshot);

        pick_primary_root_pid(&matches)
    }
}

/// Finds the root PID of each running executable listed in `app_exes` (e.g. `chrome.exe`, `Spotify.exe`),
/// so Windows 11 Process Loopback excludes or isolates each app's entire process tree.
#[cfg(windows)]
pub fn find_root_pids_for_apps(app_exes: &[String]) -> Vec<u32> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };

    if app_exes.is_empty() {
        return Vec::new();
    }

    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return Vec::new();
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };

        let mut by_exe: HashMap<String, HashMap<u32, u32>> = HashMap::new();
        if Process32FirstW(snapshot, &mut entry).is_ok() {
            loop {
                let nul = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let exe = String::from_utf16_lossy(&entry.szExeFile[..nul]);
                if app_exes.iter().any(|app| app.eq_ignore_ascii_case(&exe)) {
                    by_exe
                        .entry(exe.to_lowercase())
                        .or_default()
                        .insert(entry.th32ProcessID, entry.th32ParentProcessID);
                }
                if Process32NextW(snapshot, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snapshot);

        let mut roots = Vec::new();
        for (_exe, procs) in by_exe {
            if let Some(pid) = pick_primary_root_pid(&procs) {
                roots.push(pid);
            }
        }
        roots.sort_unstable();
        roots
    }
}

#[cfg(not(windows))]
pub fn find_comms_root_pid(_comms_apps: &[String]) -> Option<u32> {
    None
}

#[cfg(not(windows))]
pub fn find_root_pids_for_apps(_app_exes: &[String]) -> Vec<u32> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distinguishes_3d_games_from_desktop_and_winui_apps() {
        // Real standalone DirectX / Vulkan / Unity games
        assert!(classify_process_modules(["ntdll.dll", "d3d11.dll", "UnityPlayer.dll"]));
        assert!(classify_process_modules(["kernel32.dll", "vulkan-1.dll"]));
        assert!(classify_process_modules(["kernel32.dll", "d3d12.dll"]));

        // WinUI3 / Snipping Tool / browsers / Electron / Qt apps load d3d11 for UI compositing
        assert!(!classify_process_modules([
            "ntdll.dll",
            "d3d11.dll",
            "Microsoft.UI.Xaml.dll"
        ]));
        assert!(!classify_process_modules(["ntdll.dll", "d3d11.dll", "chrome.dll"]));
        assert!(!classify_process_modules(["ntdll.dll", "d3d11.dll", "Qt6Widgets.dll"]));
        // Plain utility with no 3D graphics runtime
        assert!(!classify_process_modules(["ntdll.dll", "user32.dll", "gdi32.dll"]));
    }

    #[test]
    fn skips_microsoft_store_utilities_like_snipping_tool() {
        assert!(is_system_or_utility_path(
            "c:\\program files\\windowsapps\\microsoft.screensketch_11.2409.25.0_x64__8wekyb3d8bbwe\\snippingtool\\snippingtool.exe"
        ));
        assert!(ALWAYS_IGNORE.contains(&"snippingtool.exe"));
        assert!(ALWAYS_IGNORE.contains(&"screenclippinghost.exe"));
        assert!(!is_system_or_utility_path(
            "d:\\games\\indiegame\\indiegame.exe"
        ));
    }

    #[test]
    fn picks_primary_root_pid_deterministically_when_multiple_roots_exist() {
        // Discord frequently runs two root Discord.exe processes: the main tree (with 5+
        // child renderer/audio processes) and a standalone helper/clips host (0 children).
        for _ in 0..50 {
            let mut procs = HashMap::new();
            procs.insert(24860, 25276);
            procs.insert(19272, 19284);
            procs.insert(18260, 19272);
            procs.insert(18500, 19272);
            procs.insert(18556, 19272);
            procs.insert(20220, 19272);
            assert_eq!(pick_primary_root_pid(&procs), Some(19272));
        }

        // When two roots have equal child counts, lowest PID wins deterministically.
        for _ in 0..50 {
            let mut procs = HashMap::new();
            procs.insert(9000, 100);
            procs.insert(4000, 200);
            assert_eq!(pick_primary_root_pid(&procs), Some(4000));
        }
    }
}
