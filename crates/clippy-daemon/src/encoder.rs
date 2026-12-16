use crate::buffer::EncodedVideoPacket;
use anyhow::{anyhow, bail, Result};
use clippy_core::config::Codec;
use tracing::info;

#[cfg(windows)]
use windows::Win32::Graphics::Direct3D11::ID3D11Texture2D;

pub struct EncoderConfig {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub bitrate_kbps: u32,
    pub codec: Codec,
}

#[cfg(windows)]
pub trait VideoEncoder: Send {
    fn name(&self) -> &str;
    fn encode_nv12_texture(
        &mut self,
        texture: &ID3D11Texture2D,
        pts_100ns: i64,
        duration_100ns: i64,
    ) -> Result<Vec<EncodedVideoPacket>>;
}

#[cfg(windows)]
pub mod mf_hardware {
    use super::*;
    use windows::core::{Interface, GUID};
    use windows::Win32::Graphics::Direct3D11::ID3D11Device;
    use windows::Win32::Graphics::Dxgi::IDXGISurface;
    use windows::Win32::Media::MediaFoundation::{
        IMFActivate, IMFDXGIDeviceManager, IMFMediaBuffer, IMFMediaEventGenerator, IMFMediaType,
        IMFSample, IMFTransform, MFCreateDXGIDeviceManager, MFCreateDXGISurfaceBuffer,
        MFCreateMediaType, MFCreateMemoryBuffer, MFCreateSample, MFStartup, MFTEnumEx,
        METransformHaveOutput, METransformNeedInput, MFT_CATEGORY_VIDEO_ENCODER,
        MFT_ENUM_FLAG_ASYNCMFT, MFT_ENUM_FLAG_HARDWARE, MFT_ENUM_FLAG_SORTANDFILTER,
        MFT_FRIENDLY_NAME_Attribute, MFT_MESSAGE_COMMAND_FLUSH,
        MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, MFT_MESSAGE_NOTIFY_START_OF_STREAM,
        MFT_MESSAGE_SET_D3D_MANAGER, MFT_OUTPUT_DATA_BUFFER, MFT_OUTPUT_STREAM_PROVIDES_SAMPLES,
        MFT_REGISTER_TYPE_INFO, MFMediaType_Video, MFSampleExtension_CleanPoint,
        MFVideoFormat_H264, MFVideoFormat_HEVC, MFVideoFormat_NV12,
        MFVideoInterlace_Progressive, MF_E_NO_EVENTS_AVAILABLE,
        MF_E_TRANSFORM_NEED_MORE_INPUT, MF_E_TRANSFORM_STREAM_CHANGE, MF_EVENT_FLAG_NO_WAIT,
        MF_MT_AVG_BITRATE, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE, MF_MT_INTERLACE_MODE,
        MF_MT_MAJOR_TYPE, MF_MT_PIXEL_ASPECT_RATIO, MF_MT_SUBTYPE,
        MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, MF_TRANSFORM_ASYNC, MF_TRANSFORM_ASYNC_UNLOCK,
        MF_VERSION,
    };
    use windows::Win32::System::Com::CoTaskMemFree;

    const MF_STARTUP_FULL: u32 = 0;

    fn pack_u64(hi: u32, lo: u32) -> u64 {
        ((hi as u64) << 32) | (lo as u64)
    }

    fn contains_keyframe_nal(data: &[u8], codec: Codec) -> bool {
        let len = data.len();
        let mut i = 0;
        while i + 4 < len {
            let start_len = if data[i] == 0 && data[i + 1] == 0 && data[i + 2] == 1 {
                3
            } else if data[i] == 0
                && data[i + 1] == 0
                && data[i + 2] == 0
                && data[i + 3] == 1
            {
                4
            } else {
                i += 1;
                continue;
            };
            let nal_byte = data[i + start_len];
            match codec {
                Codec::H264 => {
                    let nal_type = nal_byte & 0x1F;
                    if nal_type == 5 || nal_type == 7 {
                        return true;
                    }
                }
                Codec::Hevc => {
                    let nal_type = (nal_byte >> 1) & 0x3F;
                    if nal_type == 19 || nal_type == 20 || nal_type == 32 {
                        return true;
                    }
                }
                Codec::Av1 => {}
            }
            i += start_len + 1;
        }
        false
    }

    pub struct MfHardwareEncoder {
        mft: IMFTransform,
        event_gen: Option<IMFMediaEventGenerator>,
        pending_inputs: usize,
        _dxgi_manager: IMFDXGIDeviceManager,
        encoder_name: String,
        mft_provides_samples: bool,
        output_buf_size: u32,
        width: u32,
        height: u32,
        codec: Codec,
    }

    unsafe impl Send for MfHardwareEncoder {}

    impl MfHardwareEncoder {
        pub fn new(device: &ID3D11Device, cfg: &EncoderConfig) -> Result<Self> {
            unsafe {
                MFStartup(MF_VERSION, MF_STARTUP_FULL)?;

                let subtype: GUID = match cfg.codec {
                    Codec::H264 => MFVideoFormat_H264,
                    Codec::Hevc => MFVideoFormat_HEVC,
                    Codec::Av1 => MFVideoFormat_H264, // Fallback to H264 for MF hardware compat
                };

                let output_info = MFT_REGISTER_TYPE_INFO {
                    guidMajorType: MFMediaType_Video,
                    guidSubtype: subtype,
                };

                let mut activate_ptr: *mut Option<IMFActivate> = std::ptr::null_mut();
                let mut count = 0u32;
                MFTEnumEx(
                    MFT_CATEGORY_VIDEO_ENCODER,
                    MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_ASYNCMFT | MFT_ENUM_FLAG_SORTANDFILTER,
                    None,
                    Some(&output_info),
                    &mut activate_ptr,
                    &mut count,
                )?;

                if count == 0 || activate_ptr.is_null() {
                    bail!("no hardware Media Foundation video encoder found");
                }

                let activates = std::slice::from_raw_parts(activate_ptr, count as usize);
                // Prefer NVIDIA NVENC if present
                let mut chosen_idx = 0usize;
                let mut chosen_name = "Hardware GPU Encoder".to_string();
                for (i, act_opt) in activates.iter().enumerate() {
                    if let Some(act) = act_opt {
                        let name = read_friendly_name(act).unwrap_or_default();
                        if i == 0 && !name.is_empty() {
                            chosen_name = name.clone();
                        }
                        if name.to_lowercase().contains("nvidia") {
                            chosen_idx = i;
                            chosen_name = name;
                            break;
                        }
                    }
                }

                let activate = activates[chosen_idx]
                    .as_ref()
                    .ok_or_else(|| anyhow!("chosen hardware MFT activate was null"))?;
                let mft: IMFTransform = activate.ActivateObject()?;

                for act_opt in activates {
                    let _ = act_opt;
                }
                CoTaskMemFree(Some(activate_ptr as *const _));

                // Unlock async hardware MFT (required for NVIDIA NVENC / AMD AMF / Intel QSV MFTs)
                let mut is_async = false;
                if let Ok(attrs) = mft.GetAttributes() {
                    if attrs.GetUINT32(&MF_TRANSFORM_ASYNC).unwrap_or(0) != 0 {
                        attrs.SetUINT32(&MF_TRANSFORM_ASYNC_UNLOCK, 1)?;
                        is_async = true;
                    }
                    let _ = attrs.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1);
                }

                // Bind D3D11 device manager for zero-copy GPU texture encoding
                let mut reset_token = 0u32;
                let mut dxgi_manager_opt: Option<IMFDXGIDeviceManager> = None;
                MFCreateDXGIDeviceManager(&mut reset_token, &mut dxgi_manager_opt)?;
                let dxgi_manager = dxgi_manager_opt
                    .ok_or_else(|| anyhow!("MFCreateDXGIDeviceManager returned None"))?;
                dxgi_manager.ResetDevice(device, reset_token)?;

                let mgr_unk = dxgi_manager.as_raw() as usize;
                let _ = mft.ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, mgr_unk);

                // Configure output media type (H.264 / HEVC)
                let out_type: IMFMediaType = MFCreateMediaType()?;
                out_type.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
                out_type.SetGUID(&MF_MT_SUBTYPE, &subtype)?;
                out_type.SetUINT32(&MF_MT_AVG_BITRATE, cfg.bitrate_kbps * 1000)?;
                out_type.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
                out_type.SetUINT64(&MF_MT_FRAME_SIZE, pack_u64(cfg.width, cfg.height))?;
                out_type.SetUINT64(&MF_MT_FRAME_RATE, pack_u64(cfg.fps, 1))?;
                out_type.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack_u64(1, 1))?;
                mft.SetOutputType(0, &out_type, 0)?;

                // Configure input media type (NV12 GPU textures)
                let in_type: IMFMediaType = MFCreateMediaType()?;
                in_type.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
                in_type.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)?;
                in_type.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
                in_type.SetUINT64(&MF_MT_FRAME_SIZE, pack_u64(cfg.width, cfg.height))?;
                in_type.SetUINT64(&MF_MT_FRAME_RATE, pack_u64(cfg.fps, 1))?;
                in_type.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack_u64(1, 1))?;
                mft.SetInputType(0, &in_type, 0)?;

                let out_info = mft.GetOutputStreamInfo(0)?;
                let mft_provides_samples =
                    (out_info.dwFlags & MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 as u32) != 0;
                let output_buf_size = out_info.cbSize.max(512 * 1024);

                let event_gen = if is_async {
                    mft.cast::<IMFMediaEventGenerator>().ok()
                } else {
                    None
                };

                mft.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
                mft.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;

                info!(
                    "initialized zero-copy GPU hardware encoder: {} ({}x{} @ {}fps, {} kbps, async={})",
                    chosen_name, cfg.width, cfg.height, cfg.fps, cfg.bitrate_kbps, is_async
                );

                Ok(Self {
                    mft,
                    event_gen,
                    pending_inputs: 0,
                    _dxgi_manager: dxgi_manager,
                    encoder_name: chosen_name,
                    mft_provides_samples,
                    output_buf_size,
                    width: cfg.width,
                    height: cfg.height,
                    codec: cfg.codec,
                })
            }
        }
    }

    impl Drop for MfHardwareEncoder {
        fn drop(&mut self) {
            unsafe {
                let _ = self.mft.ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0);
            }
        }
    }

    impl VideoEncoder for MfHardwareEncoder {
        fn name(&self) -> &str {
            &self.encoder_name
        }

        fn encode_nv12_texture(
            &mut self,
            texture: &ID3D11Texture2D,
            pts_100ns: i64,
            duration_100ns: i64,
        ) -> Result<Vec<EncodedVideoPacket>> {
            unsafe {
                let surface: IDXGISurface = texture.cast()?;
                let buffer: IMFMediaBuffer = MFCreateDXGISurfaceBuffer(
                    &ID3D11Texture2D::IID,
                    &surface,
                    0,
                    false,
                )?;
                // NV12 size = width * height * 3 / 2
                let nv12_len = self.width * self.height * 3 / 2;
                let _ = buffer.SetCurrentLength(nv12_len);

                let sample: IMFSample = MFCreateSample()?;
                sample.AddBuffer(&buffer)?;
                sample.SetSampleTime(pts_100ns)?;
                sample.SetSampleDuration(duration_100ns)?;

                let mut packets = Vec::new();

                if let Some(ev_gen) = self.event_gen.clone() {
                    // Async hardware MFT (NVIDIA NVENC / AMD AMF / Intel QSV):
                    // Drain pending events; feed input when NeedInput is signaled, collect output on HaveOutput.
                    let mut submitted = false;
                    for _ in 0..16 {
                        if !submitted && self.pending_inputs > 0 {
                            if self.mft.ProcessInput(0, &sample, 0).is_ok() {
                                self.pending_inputs -= 1;
                                submitted = true;
                            }
                        }
                        let flags = if submitted {
                            MF_EVENT_FLAG_NO_WAIT
                        } else {
                            windows::Win32::Media::MediaFoundation::MEDIA_EVENT_GENERATOR_GET_EVENT_FLAGS(0)
                        };
                        match ev_gen.GetEvent(flags) {
                            Ok(event) => {
                                let et = event.GetType().unwrap_or(0);
                                if et == METransformNeedInput.0 as u32 {
                                    if !submitted {
                                        if self.mft.ProcessInput(0, &sample, 0).is_ok() {
                                            submitted = true;
                                        } else {
                                            self.pending_inputs += 1;
                                        }
                                    } else {
                                        self.pending_inputs += 1;
                                    }
                                } else if et == METransformHaveOutput.0 as u32 {
                                    if let Some(pkt) = self.pull_output_packet(pts_100ns) {
                                        packets.push(pkt);
                                    }
                                }
                            }
                            Err(e) if e.code() == MF_E_NO_EVENTS_AVAILABLE => break,
                            Err(_) => break,
                        }
                    }
                    return Ok(packets);
                }

                // Synchronous MFT path
                let _ = self.mft.ProcessInput(0, &sample, 0);
                while let Some(pkt) = self.pull_output_packet(pts_100ns) {
                    packets.push(pkt);
                }

                Ok(packets)
            }
        }
    }

    impl MfHardwareEncoder {
        unsafe fn pull_output_packet(&mut self, fallback_pts_100ns: i64) -> Option<EncodedVideoPacket> {
            loop {
                let mut out_sample_opt = if self.mft_provides_samples {
                    None
                } else {
                    let s: IMFSample = MFCreateSample().ok()?;
                    let b: IMFMediaBuffer = MFCreateMemoryBuffer(self.output_buf_size).ok()?;
                    s.AddBuffer(&b).ok()?;
                    Some(s)
                };

                let mut out_buf = [MFT_OUTPUT_DATA_BUFFER {
                    dwStreamID: 0,
                    pSample: std::mem::ManuallyDrop::new(out_sample_opt.take()),
                    dwStatus: 0,
                    pEvents: std::mem::ManuallyDrop::new(None),
                }];
                let mut status = 0u32;

                let res = self.mft.ProcessOutput(0, &mut out_buf, &mut status);
                let [first] = out_buf;
                let sample_taken = std::mem::ManuallyDrop::into_inner(first.pSample);
                let _events = std::mem::ManuallyDrop::into_inner(first.pEvents);

                match res {
                    Ok(()) => {
                        if let Some(out_s) = sample_taken {
                            let pts_us = out_s.GetSampleTime().unwrap_or(fallback_pts_100ns) / 10;
                            let clean_point = out_s
                                .GetUINT32(&MFSampleExtension_CleanPoint)
                                .unwrap_or(0)
                                != 0;
                            if let Ok(buf) = out_s.ConvertToContiguousBuffer() {
                                let mut ptr: *mut u8 = std::ptr::null_mut();
                                let mut cur_len = 0u32;
                                if buf.Lock(&mut ptr, None, Some(&mut cur_len)).is_ok() {
                                    let pkt = if cur_len > 0 && !ptr.is_null() {
                                        let data =
                                            std::slice::from_raw_parts(ptr, cur_len as usize)
                                                .to_vec();
                                        let is_keyframe = clean_point
                                            || contains_keyframe_nal(&data, self.codec);
                                        Some(EncodedVideoPacket {
                                            pts_us,
                                            is_keyframe,
                                            data,
                                        })
                                    } else {
                                        None
                                    };
                                    let _ = buf.Unlock();
                                    return pkt;
                                }
                            }
                        }
                        return None;
                    }
                    Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return None,
                    Err(e) if e.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                        if let Ok(new_type) = self.mft.GetOutputAvailableType(0, 0) {
                            let _ = self.mft.SetOutputType(0, &new_type, 0);
                        }
                        continue;
                    }
                    Err(_) => return None,
                }
            }
        }
    }

    unsafe fn read_friendly_name(act: &IMFActivate) -> Option<String> {
        let len = act.GetStringLength(&MFT_FRIENDLY_NAME_Attribute).ok()? as usize;
        let mut buf = vec![0u16; len + 1];
        act.GetString(&MFT_FRIENDLY_NAME_Attribute, &mut buf, None)
            .ok()?;
        let nul = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..nul]))
    }
}
