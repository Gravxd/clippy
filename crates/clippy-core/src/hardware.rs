use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HardwareCapabilities {
    pub h264: bool,
    pub hevc: bool,
    pub av1: bool,
    pub h264_name: Option<String>,
    pub hevc_name: Option<String>,
    pub av1_name: Option<String>,
    pub hdr_display_active: bool,
}

#[cfg(windows)]
pub const MF_VIDEO_FORMAT_AV1_GUID: windows::core::GUID =
    windows::core::GUID::from_u128(0x31305641_0000_0010_8000_00aa00389b71);

#[cfg(windows)]
pub fn probe_hardware_capabilities() -> HardwareCapabilities {
    use windows::core::{Interface, GUID};
    use windows::Win32::Graphics::Dxgi::Common::DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020;
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1, IDXGIOutput6};
    use windows::Win32::Media::MediaFoundation::{
        IMFActivate, MFStartup, MFTEnumEx, MFT_CATEGORY_VIDEO_ENCODER, MFT_ENUM_FLAG_ASYNCMFT,
        MFT_ENUM_FLAG_HARDWARE, MFT_ENUM_FLAG_SORTANDFILTER, MFT_FRIENDLY_NAME_Attribute,
        MFT_REGISTER_TYPE_INFO, MFMediaType_Video, MFVideoFormat_H264, MFVideoFormat_HEVC,
        MF_VERSION,
    };
    use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, COINIT_MULTITHREADED};

    unsafe fn find_hw_encoder(subtype: GUID) -> Option<String> {
        let output_info = MFT_REGISTER_TYPE_INFO {
            guidMajorType: MFMediaType_Video,
            guidSubtype: subtype,
        };
        let mut activate_ptr: *mut Option<IMFActivate> = std::ptr::null_mut();
        let mut count = 0u32;
        if MFTEnumEx(
            MFT_CATEGORY_VIDEO_ENCODER,
            MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_ASYNCMFT | MFT_ENUM_FLAG_SORTANDFILTER,
            None,
            Some(&output_info),
            &mut activate_ptr,
            &mut count,
        )
        .is_err()
            || count == 0
            || activate_ptr.is_null()
        {
            return None;
        }

        struct ActivateArrayGuard(*mut Option<IMFActivate>, usize);
        impl Drop for ActivateArrayGuard {
            fn drop(&mut self) {
                unsafe {
                    for i in 0..self.1 {
                        std::ptr::drop_in_place(self.0.add(i));
                    }
                    CoTaskMemFree(Some(self.0 as *const _));
                }
            }
        }
        let _guard = ActivateArrayGuard(activate_ptr, count as usize);
        let activates = std::slice::from_raw_parts(activate_ptr, count as usize);
        let mut best: Option<String> = None;
        for act_opt in activates {
            if let Some(act) = act_opt {
                if let Ok(len) = act.GetStringLength(&MFT_FRIENDLY_NAME_Attribute) {
                    let mut buf = vec![0u16; len as usize + 1];
                    if act
                        .GetString(&MFT_FRIENDLY_NAME_Attribute, &mut buf, None)
                        .is_ok()
                    {
                        let nul = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
                        let name = String::from_utf16_lossy(&buf[..nul]);
                        if best.is_none() || name.to_lowercase().contains("nvidia") {
                            best = Some(name);
                            if best
                                .as_deref()
                                .map(|s| s.to_lowercase().contains("nvidia"))
                                .unwrap_or(false)
                            {
                                break;
                            }
                        }
                    }
                }
            }
        }
        best.or_else(|| Some("Hardware GPU Encoder".to_string()))
    }

    unsafe fn any_hdr_display_active() -> bool {
        let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() else {
            return false;
        };
        let mut a_idx = 0u32;
        while let Ok(adapter) = factory.EnumAdapters(a_idx) {
            a_idx += 1;
            let mut o_idx = 0u32;
            while let Ok(output) = adapter.EnumOutputs(o_idx) {
                o_idx += 1;
                if let Ok(out6) = output.cast::<IDXGIOutput6>() {
                    if let Ok(desc1) = out6.GetDesc1() {
                        if desc1.ColorSpace == DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020 {
                            return true;
                        }
                    }
                }
            }
        }
        false
    }

    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let _ = MFStartup(MF_VERSION, 0);

        let h264_name = find_hw_encoder(MFVideoFormat_H264);
        let hevc_name = find_hw_encoder(MFVideoFormat_HEVC);
        let av1_name = find_hw_encoder(MF_VIDEO_FORMAT_AV1_GUID);
        let hdr_display_active = any_hdr_display_active();

        HardwareCapabilities {
            h264: h264_name.is_some(),
            hevc: hevc_name.is_some(),
            av1: av1_name.is_some(),
            h264_name,
            hevc_name,
            av1_name,
            hdr_display_active,
        }
    }
}

#[cfg(not(windows))]
pub fn probe_hardware_capabilities() -> HardwareCapabilities {
    HardwareCapabilities {
        h264: false,
        hevc: false,
        av1: false,
        h264_name: None,
        hevc_name: None,
        av1_name: None,
        hdr_display_active: false,
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GpuDebugInfo {
    pub name: String,
    pub vram_gb: f64,
    pub displays: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemDebugInfo {
    pub os: String,
    pub cpu: String,
    pub cpu_threads: usize,
    pub ram_gb: u64,
    pub gpus: Vec<GpuDebugInfo>,
}

#[cfg(windows)]
pub fn probe_system_debug_info() -> SystemDebugInfo {
    use windows::core::PCWSTR;
    use windows::Win32::Graphics::Dxgi::{
        CreateDXGIFactory1, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE,
    };
    use windows::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ, REG_DWORD,
        REG_SZ, REG_VALUE_TYPE,
    };
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

    fn to_wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    unsafe fn reg_read_string(subkey: &str, value_name: &str) -> Option<String> {
        let mut hkey = HKEY::default();
        let sk = to_wide(subkey);
        if RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(sk.as_ptr()),
            0,
            KEY_READ,
            &mut hkey,
        )
        .is_err()
        {
            return None;
        }
        let vn = to_wide(value_name);
        let mut ty = REG_VALUE_TYPE::default();
        let mut cb = 0u32;
        let query_len = RegQueryValueExW(
            hkey,
            PCWSTR(vn.as_ptr()),
            None,
            Some(&mut ty),
            None,
            Some(&mut cb),
        );
        let out = if query_len.is_ok() && ty == REG_SZ && cb >= 2 && cb <= 4096 {
            let mut buf = vec![0u16; (cb as usize).div_ceil(2)];
            let mut cb2 = (buf.len() * 2) as u32;
            if RegQueryValueExW(
                hkey,
                PCWSTR(vn.as_ptr()),
                None,
                Some(&mut ty),
                Some(buf.as_mut_ptr() as *mut u8),
                Some(&mut cb2),
            )
            .is_ok()
            {
                let nul = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
                let s = String::from_utf16_lossy(&buf[..nul]).trim().to_string();
                if s.is_empty() { None } else { Some(s) }
            } else {
                None
            }
        } else {
            None
        };
        let _ = RegCloseKey(hkey);
        out
    }

    unsafe fn reg_read_u32(subkey: &str, value_name: &str) -> Option<u32> {
        let mut hkey = HKEY::default();
        let sk = to_wide(subkey);
        if RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(sk.as_ptr()),
            0,
            KEY_READ,
            &mut hkey,
        )
        .is_err()
        {
            return None;
        }
        let vn = to_wide(value_name);
        let mut ty = REG_VALUE_TYPE::default();
        let mut val = 0u32;
        let mut cb = std::mem::size_of::<u32>() as u32;
        let ok = RegQueryValueExW(
            hkey,
            PCWSTR(vn.as_ptr()),
            None,
            Some(&mut ty),
            Some(&mut val as *mut u32 as *mut u8),
            Some(&mut cb),
        )
        .is_ok()
            && ty == REG_DWORD;
        let _ = RegCloseKey(hkey);
        ok.then_some(val)
    }

    unsafe {
        let cv = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
        let build_str = reg_read_string(cv, "CurrentBuildNumber").unwrap_or_default();
        let build_num: u32 = build_str.parse().unwrap_or(0);
        let ubr = reg_read_u32(cv, "UBR");
        let display_ver = reg_read_string(cv, "DisplayVersion");
        let win_name = if build_num >= 22000 {
            "Windows 11"
        } else if build_num > 0 {
            "Windows 10"
        } else {
            "Windows"
        };
        let os = match (display_ver, build_num, ubr) {
            (Some(dv), b, Some(u)) if b > 0 => format!("{win_name} {dv} (Build {b}.{u})"),
            (Some(dv), b, None) if b > 0 => format!("{win_name} {dv} (Build {b})"),
            (None, b, Some(u)) if b > 0 => format!("{win_name} (Build {b}.{u})"),
            (None, b, None) if b > 0 => format!("{win_name} (Build {b})"),
            _ => win_name.to_string(),
        };

        let cpu = reg_read_string(
            r"HARDWARE\DESCRIPTION\System\CentralProcessor\0",
            "ProcessorNameString",
        )
        .unwrap_or_else(|| "Unknown".to_string());
        let cpu_threads = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(0);

        let mut mem = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        let ram_gb = if GlobalMemoryStatusEx(&mut mem).is_ok() {
            ((mem.ullTotalPhys as f64) / (1024.0 * 1024.0 * 1024.0)).round() as u64
        } else {
            0
        };

        let mut gpus = Vec::new();
        if let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() {
            let mut a_idx = 0u32;
            while let Ok(adapter) = factory.EnumAdapters1(a_idx) {
                a_idx += 1;
                let Ok(desc) = adapter.GetDesc1() else {
                    continue;
                };
                if (desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) != 0 {
                    continue;
                }
                let nul = desc
                    .Description
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(desc.Description.len());
                let name = String::from_utf16_lossy(&desc.Description[..nul])
                    .trim()
                    .to_string();
                let vram_gb = ((desc.DedicatedVideoMemory as f64)
                    / (1024.0 * 1024.0 * 1024.0)
                    * 10.0)
                    .round()
                    / 10.0;
                let mut displays = 0u32;
                while adapter.EnumOutputs(displays).is_ok() {
                    displays += 1;
                }
                gpus.push(GpuDebugInfo {
                    name,
                    vram_gb,
                    displays,
                });
            }
        }

        SystemDebugInfo {
            os,
            cpu,
            cpu_threads,
            ram_gb,
            gpus,
        }
    }
}

#[cfg(not(windows))]
pub fn probe_system_debug_info() -> SystemDebugInfo {
    SystemDebugInfo {
        os: std::env::consts::OS.to_string(),
        cpu: "Unknown".to_string(),
        cpu_threads: std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(0),
        ram_gb: 0,
        gpus: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires physical Windows 11 GPU hardware"]
    fn print_live_hardware_capabilities() {
        let caps = probe_hardware_capabilities();
        println!("LIVE HARDWARE CAPS: {caps:#?}");
        assert!(caps.h264, "expected hardware H.264 encoder on Windows 11");
    }

    #[test]
    fn system_debug_info_probes_cleanly() {
        let info = probe_system_debug_info();
        assert!(!info.os.is_empty());
        assert!(!info.cpu.is_empty());
    }
}
