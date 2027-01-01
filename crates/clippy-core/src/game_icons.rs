use crate::config::AppConfig;
use parking_lot::Mutex;
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

fn sanitize_slug(name: &str) -> String {
    let s: String = name
        .trim()
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    if s.is_empty() {
        "unknown".to_string()
    } else {
        s
    }
}

pub fn game_icons_dir() -> PathBuf {
    AppConfig::cache_dir().join("game-icons")
}

pub fn cached_icon_path(game_name: &str) -> PathBuf {
    game_icons_dir().join(format!("{}.png", sanitize_slug(game_name)))
}

/// Extracts the high-resolution embedded icon from a Windows executable (with full
/// RGBA transparency) and caches it as a PNG in `%APPDATA%\Clippy\Clippy\data\cache\game-icons\`.
#[cfg(windows)]
pub fn extract_and_cache_game_icon(exe_path: &Path, game_name: &str) -> Option<PathBuf> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Graphics::Gdi::{
        CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC,
        BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
    };
    use windows::Win32::UI::Shell::ExtractIconExW;
    use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};

    if game_name.trim().is_empty() || game_name.eq_ignore_ascii_case("desktop") {
        return None;
    }

    static CACHED_SLUGS: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    let slug = sanitize_slug(game_name);
    let out_path = game_icons_dir().join(format!("{slug}.png"));
    if CACHED_SLUGS.get_or_init(|| Mutex::new(HashSet::new())).lock().contains(&slug) {
        return Some(out_path);
    }
    if out_path.exists() {
        CACHED_SLUGS.get_or_init(|| Mutex::new(HashSet::new())).lock().insert(slug);
        return Some(out_path);
    }
    if !exe_path.exists() {
        return None;
    }
    let _ = fs::create_dir_all(game_icons_dir());

    let wide: Vec<u16> = OsStr::new(exe_path)
        .encode_wide()
        .chain(Some(0))
        .collect();

    unsafe {
        let mut hicon = HICON::default();
        let extracted = ExtractIconExW(PCWSTR(wide.as_ptr()), 0, Some(&mut hicon), None, 1);
        if extracted == 0 || hicon.0.is_null() {
            return None;
        }

        let mut icon_info = ICONINFO::default();
        if GetIconInfo(hicon, &mut icon_info).is_err() {
            let _ = DestroyIcon(hicon);
            return None;
        }

        let result = (|| -> Option<PathBuf> {
            let hbm_color = icon_info.hbmColor;
            if hbm_color.is_invalid() {
                return None;
            }
            let mut bmp = BITMAP::default();
            if GetObjectW(
                hbm_color,
                std::mem::size_of::<BITMAP>() as i32,
                Some(&mut bmp as *mut _ as *mut _),
            ) == 0
            {
                return None;
            }

            let w = bmp.bmWidth.max(1) as u32;
            let h = bmp.bmHeight.max(1) as u32;
            let pixel_count = (w * h) as usize;
            let mut bgra = vec![0u8; pixel_count * 4];

            let mut bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w as i32,
                    biHeight: -(h as i32), // top-down DIB
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };

            let screen_dc = GetDC(None);
            let mem_dc = CreateCompatibleDC(screen_dc);
            let rows = GetDIBits(
                mem_dc,
                hbm_color,
                0,
                h,
                Some(bgra.as_mut_ptr() as *mut _),
                &mut bmi,
                DIB_RGB_COLORS,
            );

            // Check if color bitmap actually carries alpha; if all-zero, reconstruct alpha from hbmMask
            let has_alpha = bgra.chunks_exact(4).any(|px| px[3] != 0);
            if rows > 0 && !has_alpha && !icon_info.hbmMask.is_invalid() {
                let mut mask_bgra = vec![0u8; pixel_count * 4];
                let mask_rows = GetDIBits(
                    mem_dc,
                    icon_info.hbmMask,
                    0,
                    h,
                    Some(mask_bgra.as_mut_ptr() as *mut _),
                    &mut bmi,
                    DIB_RGB_COLORS,
                );
                if mask_rows > 0 {
                    for (px, m) in bgra.chunks_exact_mut(4).zip(mask_bgra.chunks_exact(4)) {
                        // In Win32 icon masks, 0 = opaque pixel, 255 = transparent pixel
                        px[3] = if m[0] == 0 { 255 } else { 0 };
                    }
                } else {
                    for px in bgra.chunks_exact_mut(4) {
                        px[3] = 255;
                    }
                }
            }

            let _ = DeleteDC(mem_dc);
            ReleaseDC(None, screen_dc);

            if rows == 0 {
                return None;
            }

            let mut rgba = Vec::with_capacity(bgra.len());
            for px in bgra.chunks_exact(4) {
                rgba.push(px[2]); // R
                rgba.push(px[1]); // G
                rgba.push(px[0]); // B
                rgba.push(px[3]); // A
            }

            let file = File::create(&out_path).ok()?;
            let writer = BufWriter::new(file);
            let mut enc = png::Encoder::new(writer, w, h);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut wtr = enc.write_header().ok()?;
            wtr.write_image_data(&rgba).ok()?;
            Some(out_path)
        })();

        if !icon_info.hbmColor.is_invalid() {
            let _ = DeleteObject(icon_info.hbmColor);
        }
        if !icon_info.hbmMask.is_invalid() {
            let _ = DeleteObject(icon_info.hbmMask);
        }
        let _ = DestroyIcon(hicon);
        if result.is_some() {
            CACHED_SLUGS.get_or_init(|| Mutex::new(HashSet::new())).lock().insert(slug);
        }
        result
    }
}

#[cfg(not(windows))]
pub fn extract_and_cache_game_icon(_exe_path: &Path, _game_name: &str) -> Option<PathBuf> {
    None
}

/// Resolves cached PNG icon paths for all known `(game_name, process_name)` pairs,
/// automatically extracting icons on the fly for any currently running game that isn't cached yet.
pub fn resolve_game_icons(pairs: &[(String, String)]) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let mut missing: Vec<(&str, &str)> = Vec::new();

    for (game, proc_name) in pairs {
        if game.trim().is_empty() || game.eq_ignore_ascii_case("desktop") {
            continue;
        }
        if out.contains_key(game) {
            continue;
        }
        let p = cached_icon_path(game);
        if p.exists() {
            out.insert(game.clone(), p.to_string_lossy().to_string());
        } else if !proc_name.is_empty() && !proc_name.eq_ignore_ascii_case("desktop") {
            missing.push((game.as_str(), proc_name.as_str()));
        }
    }

    #[cfg(windows)]
    if !missing.is_empty() {
        let running = find_running_exe_paths();
        for (game, proc_name) in missing {
            if let Some(exe_path) = running.get(&proc_name.to_lowercase()) {
                if let Some(cached) = extract_and_cache_game_icon(exe_path, game) {
                    out.insert(game.to_string(), cached.to_string_lossy().to_string());
                }
            }
        }
    }

    out
}

#[cfg(windows)]
fn find_running_exe_paths() -> HashMap<String, PathBuf> {
    use windows::core::PWSTR;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_FORMAT,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };

    let mut map = HashMap::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return map;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                let nul = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let exe = String::from_utf16_lossy(&entry.szExeFile[..nul]);
                let key = exe.to_lowercase();
                if let std::collections::hash_map::Entry::Vacant(e) = map.entry(key) {
                    if let Ok(h) =
                        OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, entry.th32ProcessID)
                    {
                        let mut buf = vec![0u16; 512];
                        let mut len = buf.len() as u32;
                        if QueryFullProcessImageNameW(
                            h,
                            PROCESS_NAME_FORMAT(0),
                            PWSTR(buf.as_mut_ptr()),
                            &mut len,
                        )
                        .is_ok()
                        {
                            let path = PathBuf::from(String::from_utf16_lossy(&buf[..len as usize]));
                            e.insert(path);
                        }
                        let _ = CloseHandle(h);
                    }
                }
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    map
}
