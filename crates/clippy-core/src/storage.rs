use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DisplayInfo {
    pub id: String,
    pub name: String,
    pub width: i32,
    pub height: i32,
    pub is_primary: bool,
}

#[cfg(windows)]
pub fn list_displays() -> Result<Vec<DisplayInfo>> {
    use windows::Win32::Foundation::{BOOL, LPARAM, RECT};
    use windows::Win32::Graphics::Gdi::{
        EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW,
    };

    const MONITORINFOF_PRIMARY: u32 = 1;

    unsafe extern "system" fn cb(
        hmon: HMONITOR,
        _hdc: HDC,
        _rect: *mut RECT,
        lparam: LPARAM,
    ) -> BOOL {
        let list = &mut *(lparam.0 as *mut Vec<DisplayInfo>);
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(hmon, &mut info.monitorInfo as *mut _).as_bool() {
            let nul = info
                .szDevice
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(info.szDevice.len());
            let device = String::from_utf16_lossy(&info.szDevice[..nul]);
            let r = info.monitorInfo.rcMonitor;
            let w = r.right - r.left;
            let h = r.bottom - r.top;
            let is_primary = (info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY) != 0;
            let idx = list.len() + 1;
            list.push(DisplayInfo {
                id: device,
                name: format!("Display {idx} · {w}×{h}"),
                width: w,
                height: h,
                is_primary,
            });
        }
        BOOL(1)
    }

    let mut displays: Vec<DisplayInfo> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(
            HDC::default(),
            None,
            Some(cb),
            LPARAM(&mut displays as *mut _ as isize),
        );
    }
    displays.sort_by(|a, b| b.is_primary.cmp(&a.is_primary).then(a.name.cmp(&b.name)));
    Ok(displays)
}

#[cfg(not(windows))]
pub fn list_displays() -> Result<Vec<DisplayInfo>> {
    Ok(Vec::new())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DriveInfo {
    pub letter: String,
    pub label: String,
    pub mount_path: String,
    pub total_bytes: u64,
    pub free_bytes: u64,
    pub used_bytes: u64,
    pub used_percent: f64,
    pub drive_type: String,
}

#[cfg(windows)]
pub fn list_drives() -> Result<Vec<DriveInfo>> {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{
        GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDriveStringsW, GetVolumeInformationW,
    };

    const DRIVE_REMOVABLE: u32 = 2;
    const DRIVE_FIXED: u32 = 3;
    const DRIVE_REMOTE: u32 = 4;

    let mut buffer = vec![0u16; 512];
    let len = unsafe { GetLogicalDriveStringsW(Some(&mut buffer)) } as usize;
    if len == 0 {
        return Ok(Vec::new());
    }

    let mut drives = Vec::new();
    let mut start = 0;
    while start < len {
        let end = buffer[start..len]
            .iter()
            .position(|&c| c == 0)
            .map(|p| start + p)
            .unwrap_or(len);
        if end == start {
            break;
        }
        let slice = &buffer[start..=end];
        let mount = String::from_utf16_lossy(&buffer[start..end]);
        start = end + 1;

        let dtype = unsafe { GetDriveTypeW(PCWSTR(slice.as_ptr())) };
        let drive_type = match dtype {
            DRIVE_FIXED => "Local Disk",
            DRIVE_REMOVABLE => "Removable",
            DRIVE_REMOTE => "Network",
            _ => continue,
        };

        let mut free_avail = 0u64;
        let mut total = 0u64;
        let mut total_free = 0u64;
        let ok = unsafe {
            GetDiskFreeSpaceExW(
                PCWSTR(slice.as_ptr()),
                Some(&mut free_avail),
                Some(&mut total),
                Some(&mut total_free),
            )
        };
        if ok.is_err() || total == 0 {
            continue;
        }

        let mut vol_name = vec![0u16; 256];
        let label = unsafe {
            if GetVolumeInformationW(
                PCWSTR(slice.as_ptr()),
                Some(&mut vol_name),
                None,
                None,
                None,
                None,
            )
            .is_ok()
            {
                let nul = vol_name.iter().position(|&c| c == 0).unwrap_or(vol_name.len());
                let s = String::from_utf16_lossy(&vol_name[..nul]);
                if s.is_empty() {
                    drive_type.to_string()
                } else {
                    s
                }
            } else {
                drive_type.to_string()
            }
        };

        let used = total.saturating_sub(free_avail);
        let used_percent = ((used as f64 / total as f64) * 1000.0).round() / 10.0;
        let letter = mount.trim_end_matches('\\').to_string();

        drives.push(DriveInfo {
            letter,
            label,
            mount_path: mount,
            total_bytes: total,
            free_bytes: free_avail,
            used_bytes: used,
            used_percent,
            drive_type: drive_type.to_string(),
        });
    }

    Ok(drives)
}

#[cfg(not(windows))]
pub fn list_drives() -> Result<Vec<DriveInfo>> {
    Ok(Vec::new())
}

pub fn dir_size_bytes(path: &Path) -> u64 {
    if !path.exists() {
        return 0;
    }
    let mut total = 0u64;
    let mut stack = vec![path.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if meta.is_dir() {
                stack.push(entry.path());
            } else {
                total = total.saturating_add(meta.len());
            }
        }
    }
    total
}
