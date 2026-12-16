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
        CoTaskMemFree(Some(activate_ptr as *const _));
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
}
