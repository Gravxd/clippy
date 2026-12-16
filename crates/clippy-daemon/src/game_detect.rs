use clippy_core::config::AppConfig;
use std::path::Path;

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
    "\\xboxgames\\",
    "\\battle.net\\",
    "\\fivem\\",
    "\\fivem.app\\",
];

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
fn inspect_hwnd(hwnd: windows::Win32::Foundation::HWND, config: &AppConfig) -> Option<DetectedTarget> {
    use windows::core::PWSTR;
    use windows::Win32::Foundation::{CloseHandle, RECT};
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
    };

    unsafe {
        if hwnd.0.is_null() || !IsWindowVisible(hwnd).as_bool() {
            return None;
        }

        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return None;
        }

        let proc_handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut path_buf = vec![0u16; 1024];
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
        // Never treat Windows OS / SystemApps / overlays (e.g. TextInputHost / Windows Input Experience) as games
        if lower_path.starts_with("c:\\windows\\")
            || lower_path.contains("\\systemapps\\")
            || lower_path.contains("\\nvidia corporation\\")
        {
            return None;
        }

        let process_name = Path::new(&full_path)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("unknown.exe")
            .to_string();

        let lower = process_name.to_lowercase();
        const ALWAYS_IGNORE: &[&str] = &[
            "textinputhost.exe",
            "shellexperiencehost.exe",
            "startmenuexperiencehost.exe",
            "searchhost.exe",
            "applicationframehost.exe",
            "lockapp.exe",
            "gamebar.exe",
            "nvidia overlay.exe",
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
        ];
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

        let mut title_buf = vec![0u16; 256];
        let title_len = GetWindowTextW(hwnd, &mut title_buf);
        let window_title = if title_len > 0 {
            String::from_utf16_lossy(&title_buf[..title_len as usize])
        } else {
            String::new()
        };

        let mut win_rect = RECT::default();
        let (has_size, covers_monitor) = if GetWindowRect(hwnd, &mut win_rect).is_ok() {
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
            (ww >= 800 && wh >= 450, covers)
        } else {
            (false, false)
        };

        let is_explicit = config
            .games
            .custom_game_executables
            .iter()
            .any(|g| g.eq_ignore_ascii_case(&lower));

        let known_or_library =
            is_explicit || is_known_game_exe(&process_name) || is_path_in_game_library(&full_path);

        // Require the game to actually have opened its main window (skip tiny splash/minimized startup boxes)
        let is_game = if known_or_library {
            has_size && !IsIconic(hwnd).as_bool()
        } else {
            covers_monitor && !window_title.is_empty() && !IsIconic(hwnd).as_bool()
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
        if let Some(target) = inspect_hwnd(fg, config) {
            return Some(target);
        }

        // 2. If we were already capturing a game and its window is still alive, stay locked onto it!
        if let Some(raw) = sticky_hwnd {
            let hwnd = HWND(raw as *mut _);
            if IsWindow(hwnd).as_bool() {
                if let Some(target) = inspect_hwnd(hwnd, config) {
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
            if let Some(target) = inspect_hwnd(hwnd, ctx.config) {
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

#[cfg(not(windows))]
pub fn detect_best_game_target(
    _config: &AppConfig,
    _sticky_hwnd: Option<isize>,
) -> Option<DetectedTarget> {
    None
}

/// Finds the root PID of a running comms app (e.g. Discord.exe) so Process Loopback
/// captures the entire Discord process tree (audio utility subprocess included).
#[cfg(windows)]
pub fn find_comms_root_pid(comms_apps: &[String]) -> Option<u32> {
    use std::collections::HashMap;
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

        matches
            .iter()
            .find(|(_, parent)| !matches.contains_key(parent))
            .map(|(&pid, _)| pid)
            .or_else(|| matches.keys().next().copied())
    }
}

/// Finds the root PID of each running executable listed in `app_exes` (e.g. `chrome.exe`, `Spotify.exe`),
/// so Windows 11 Process Loopback excludes or isolates each app's entire process tree.
#[cfg(windows)]
pub fn find_root_pids_for_apps(app_exes: &[String]) -> Vec<u32> {
    use std::collections::HashMap;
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
            if let Some(&pid) = procs
                .iter()
                .find(|(_, parent)| !procs.contains_key(parent))
                .map(|(pid, _)| pid)
                .or_else(|| procs.keys().next())
            {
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
