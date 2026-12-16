use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AudioDeviceKind {
    Output,
    Input,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioDevice {
    pub id: String,
    pub name: String,
    pub kind: AudioDeviceKind,
    pub is_default: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunningApp {
    pub exe_name: String,
    pub pid: u32,
}

#[cfg(windows)]
pub fn list_audio_devices() -> Result<Vec<AudioDevice>> {
    use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
    use windows::Win32::Media::Audio::{
        eCapture, eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator,
        DEVICE_STATE_ACTIVE,
    };
    use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED, STGM_READ,
    };

    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);

        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;

        let mut devices = Vec::new();
        for (flow, kind) in [
            (eRender, AudioDeviceKind::Output),
            (eCapture, AudioDeviceKind::Input),
        ] {
            let default_id = enumerator
                .GetDefaultAudioEndpoint(flow, eConsole)
                .ok()
                .and_then(|d| d.GetId().ok())
                .and_then(|pw| {
                    let s = pw.to_string().ok();
                    CoTaskMemFree(Some(pw.0 as *const _));
                    s
                });

            let Ok(collection) = enumerator.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE) else {
                continue;
            };
            let count = collection.GetCount().unwrap_or(0);
            for i in 0..count {
                let Ok(dev) = collection.Item(i) else {
                    continue;
                };
                let Ok(id_pw) = dev.GetId() else {
                    continue;
                };
                let id = id_pw.to_string().unwrap_or_default();
                CoTaskMemFree(Some(id_pw.0 as *const _));

                let name = dev
                    .OpenPropertyStore(STGM_READ)
                    .ok()
                    .and_then(|store| store.GetValue(&PKEY_Device_FriendlyName).ok())
                    .and_then(|pv| {
                        let pw = PropVariantToStringAlloc(&pv).ok()?;
                        let s = pw.to_string().ok();
                        CoTaskMemFree(Some(pw.0 as *const _));
                        s
                    })
                    .unwrap_or_else(|| "Unknown Audio Device".to_string());

                let is_default = default_id.as_deref() == Some(id.as_str());
                devices.push(AudioDevice {
                    id,
                    name,
                    kind,
                    is_default,
                });
            }
        }

        // Default devices first, then alphabetical
        devices.sort_by(|a, b| b.is_default.cmp(&a.is_default).then(a.name.cmp(&b.name)));
        Ok(devices)
    }
}

#[cfg(not(windows))]
pub fn list_audio_devices() -> Result<Vec<AudioDevice>> {
    Ok(Vec::new())
}

/// Samples live peak audio levels (`0.0..=1.0`) for each requested Windows audio endpoint
/// via `IAudioMeterInformation`. Fast, read-only, and never interrupts playback or capture.
#[cfg(windows)]
pub fn get_audio_device_levels(device_ids: &[String]) -> HashMap<String, f32> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
    use windows::Win32::Media::Audio::{IMMDeviceEnumerator, MMDeviceEnumerator};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED,
    };

    let mut out = HashMap::with_capacity(device_ids.len());
    if device_ids.is_empty() {
        return out;
    }

    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let Ok(enumerator) =
            CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL)
        else {
            return out;
        };

        for id in device_ids {
            let wide: Vec<u16> = OsStr::new(id).encode_wide().chain(Some(0)).collect();
            let Ok(dev) = enumerator.GetDevice(PCWSTR(wide.as_ptr())) else {
                continue;
            };
            let Ok(meter) = dev.Activate::<IAudioMeterInformation>(CLSCTX_ALL, None) else {
                continue;
            };
            if let Ok(peak) = meter.GetPeakValue() {
                out.insert(id.clone(), peak.clamp(0.0, 1.0));
            }
        }
    }
    out
}

#[cfg(not(windows))]
pub fn get_audio_device_levels(_device_ids: &[String]) -> HashMap<String, f32> {
    HashMap::new()
}

#[cfg(windows)]
pub fn list_running_apps() -> Result<Vec<RunningApp>> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };

    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)?;
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };

        let mut seen = BTreeSet::new();
        let mut apps = Vec::new();
        if Process32FirstW(snapshot, &mut entry).is_ok() {
            loop {
                let nul = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let exe = String::from_utf16_lossy(&entry.szExeFile[..nul]);
                let lower = exe.to_lowercase();
                if lower.ends_with(".exe") && !seen.contains(&lower) {
                    seen.insert(lower);
                    apps.push(RunningApp {
                        exe_name: exe,
                        pid: entry.th32ProcessID,
                    });
                }
                if Process32NextW(snapshot, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snapshot);
        apps.sort_by(|a, b| a.exe_name.to_lowercase().cmp(&b.exe_name.to_lowercase()));
        Ok(apps)
    }
}

#[cfg(not(windows))]
pub fn list_running_apps() -> Result<Vec<RunningApp>> {
    Ok(Vec::new())
}
