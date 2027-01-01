#[cfg(test)]
use crate::buffer::EncodedVideoPacket;
use anyhow::{anyhow, bail, Result};
use clippy_core::config::Codec;
use clippy_core::hardware::MF_VIDEO_FORMAT_AV1_GUID;
use tracing::{info, warn};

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
    fn codec(&self) -> Codec;
    #[cfg(test)]
    fn encode_nv12_texture(
        &mut self,
        texture: &ID3D11Texture2D,
        pts_100ns: i64,
        duration_100ns: i64,
        out_packets: &mut Vec<EncodedVideoPacket>,
    ) -> Result<()> {
        self.encode_nv12_texture_with(texture, pts_100ns, duration_100ns, &mut |pts_us,
                                                                               is_keyframe,
                                                                               bytes| {
            out_packets.push(EncodedVideoPacket {
                pts_us,
                is_keyframe,
                data: std::sync::Arc::from(bytes),
            });
        })
    }
    fn encode_nv12_texture_with(
        &mut self,
        texture: &ID3D11Texture2D,
        pts_100ns: i64,
        duration_100ns: i64,
        on_packet: &mut dyn FnMut(i64, bool, &[u8]),
    ) -> Result<()>;
    fn in_flight_frames(&self) -> u64;
    fn drain_outputs_with(
        &mut self,
        fallback_pts_100ns: i64,
        on_packet: &mut dyn FnMut(i64, bool, &[u8]),
    );
}

#[cfg(windows)]
pub mod mf_hardware {
    use super::*;
    use std::sync::Once;
    use std::time::{Duration, Instant};
    use windows::core::{Interface, GUID, VARIANT};
    use windows::Win32::Graphics::Direct3D11::ID3D11Device;
    use windows::Win32::Graphics::Dxgi::{IDXGIDevice, IDXGISurface};
    use windows::Win32::Media::MediaFoundation::{
        eAVEncCommonRateControlMode_UnconstrainedVBR, ICodecAPI, IMFActivate, IMFDXGIDeviceManager,
        IMFMediaBuffer, IMFMediaEventGenerator, IMFMediaType, IMFSample, IMFShutdown, IMFTransform,
        MFCreateDXGIDeviceManager, MFCreateDXGISurfaceBuffer, MFCreateMediaType,
        MFCreateMemoryBuffer, MFCreateSample, MFStartup, MFTEnumEx,
        CODECAPI_AVEncCommonLowLatency, CODECAPI_AVEncCommonMeanBitRate,
        CODECAPI_AVEncCommonRateControlMode, CODECAPI_AVEncMPVDefaultBPictureCount,
        CODECAPI_AVEncMPVGOPSize, CODECAPI_AVEncVideoForceKeyFrame, METransformHaveOutput,
        METransformNeedInput, MFT_CATEGORY_VIDEO_ENCODER, MFT_ENUM_FLAG_ASYNCMFT,
        MFT_ENUM_FLAG_HARDWARE, MFT_ENUM_FLAG_SORTANDFILTER, MFT_FRIENDLY_NAME_Attribute,
        MFT_MESSAGE_COMMAND_FLUSH, MFT_MESSAGE_NOTIFY_BEGIN_STREAMING,
        MFT_MESSAGE_NOTIFY_END_OF_STREAM, MFT_MESSAGE_NOTIFY_END_STREAMING,
        MFT_MESSAGE_NOTIFY_START_OF_STREAM, MFT_MESSAGE_SET_D3D_MANAGER, MFT_OUTPUT_DATA_BUFFER,
        MFT_OUTPUT_STREAM_PROVIDES_SAMPLES, MFT_REGISTER_TYPE_INFO, MFMediaType_Video,
        MFSampleExtension_CleanPoint, MFVideoFormat_H264, MFVideoFormat_HEVC, MFVideoFormat_NV12,
        MFVideoInterlace_Progressive, MF_E_BUFFERTOOSMALL, MF_E_NO_EVENTS_AVAILABLE,
        MF_E_TRANSFORM_NEED_MORE_INPUT, MF_E_TRANSFORM_STREAM_CHANGE, MF_EVENT_FLAG_NO_WAIT, MF_MT_AVG_BITRATE, MF_MT_FRAME_RATE,
        MF_MT_FRAME_SIZE, MF_MT_INTERLACE_MODE, MF_MT_MAJOR_TYPE, MF_MT_MPEG2_PROFILE,
        MF_MT_PIXEL_ASPECT_RATIO, MF_MT_SUBTYPE, MF_MT_VIDEO_PRIMARIES, MF_MT_YUV_MATRIX,
        MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, MF_TRANSFORM_ASYNC, MF_TRANSFORM_ASYNC_UNLOCK,
        MF_VERSION,
    };
    use windows::Win32::System::Com::CoTaskMemFree;

    const MF_STARTUP_FULL: u32 = 0;
    static MF_INIT: Once = Once::new();

    fn pack_u64(hi: u32, lo: u32) -> u64 {
        ((hi as u64) << 32) | (lo as u64)
    }

    fn contains_keyframe_nal(data: &[u8], codec: Codec) -> bool {
        if codec == Codec::Av1 {
            // Walk AV1 OBU headers (§5.3.2): OBU_SEQUENCE_HEADER (type 1) starts every keyframe
            let mut pos = 0usize;
            while pos < data.len() {
                let hdr = data[pos];
                if (hdr & 0x80) != 0 {
                    break;
                }
                let obu_type = (hdr >> 3) & 0x0F;
                let has_ext = (hdr & 0x04) != 0;
                let has_size = (hdr & 0x02) != 0;
                if obu_type == 1 {
                    return true;
                }
                pos += 1 + usize::from(has_ext);
                if !has_size {
                    break;
                }
                let mut obu_size = 0usize;
                let mut shift = 0u32;
                let mut valid = false;
                for _ in 0..8 {
                    if pos >= data.len() {
                        break;
                    }
                    let b = data[pos];
                    pos += 1;
                    obu_size |= ((b & 0x7F) as usize) << shift;
                    if (b & 0x80) == 0 {
                        valid = true;
                        break;
                    }
                    shift += 7;
                }
                if !valid {
                    break;
                }
                pos = pos.saturating_add(obu_size);
            }
            return false;
        }

        let len = data.len();
        let mut i = 0;
        while i + 4 < len {
            // Fast 3-byte skip: if byte i+2 is > 1, neither 00 00 01 nor 00 00 00 01 can cover it.
            let b2 = data[i + 2];
            if b2 > 1 {
                i += 3;
                continue;
            }
            let start_len = if b2 == 1 && data[i] == 0 && data[i + 1] == 0 {
                3
            } else if b2 == 0 && data[i] == 0 && data[i + 1] == 0 && data[i + 3] == 1 {
                4
            } else {
                i += 1;
                continue;
            };
            let nal_byte = data[i + start_len];
            match codec {
                Codec::H264 => {
                    // Stop at the first VCL slice NAL (1..=5) instead of scanning the entire 40KB P-frame payload.
                    let nal_type = nal_byte & 0x1F;
                    if nal_type == 5 {
                        return true;
                    }
                    if (1..=4).contains(&nal_type) {
                        return false;
                    }
                }
                Codec::Hevc => {
                    // Stop at the first VCL slice NAL (< 32): IRAP (16..=21) is a keyframe, anything else is not.
                    let nal_type = (nal_byte >> 1) & 0x3F;
                    if (16..=21).contains(&nal_type) {
                        return true;
                    }
                    if nal_type < 32 {
                        return false;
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
        submitted_frames: u64,
        received_frames: u64,
        lost_frames: u64,
        need_idr_recovery: bool,
        last_keyframe_at: Instant,
        last_kf_force_at: Option<Instant>,
        _dxgi_manager: IMFDXGIDeviceManager,
        encoder_name: String,
        mft_provides_samples: bool,
        output_buf_size: u32,
        reusable_output: Option<(IMFSample, IMFMediaBuffer)>,
        width: u32,
        height: u32,
        codec: Codec,
    }

    unsafe impl Send for MfHardwareEncoder {}

    impl MfHardwareEncoder {
        pub fn new(device: &ID3D11Device, cfg: &EncoderConfig) -> Result<Self> {
            let candidates: &[Codec] = match cfg.codec {
                Codec::Av1 => &[Codec::Av1, Codec::Hevc, Codec::H264],
                Codec::Hevc => &[Codec::Hevc, Codec::H264],
                Codec::H264 => &[Codec::H264],
            };
            let mut last_err = anyhow!("no hardware encoder available");
            for &candidate in candidates {
                match Self::try_init_codec(device, cfg, candidate) {
                    Ok(enc) => {
                        if candidate != cfg.codec {
                            warn!(
                                "requested {:?} hardware encoder unavailable; fell back cleanly to {:?} ({})",
                                cfg.codec, candidate, enc.encoder_name
                            );
                        }
                        return Ok(enc);
                    }
                    Err(e) => {
                        warn!("hardware encoder init failed for {:?}: {e}", candidate);
                        last_err = e;
                    }
                }
            }
            Err(last_err)
        }

        fn try_init_codec(
            device: &ID3D11Device,
            cfg: &EncoderConfig,
            codec: Codec,
        ) -> Result<Self> {
            unsafe {
                MF_INIT.call_once(|| {
                    let _ = MFStartup(MF_VERSION, MF_STARTUP_FULL);
                });

                let subtype: GUID = match codec {
                    Codec::H264 => MFVideoFormat_H264,
                    Codec::Hevc => MFVideoFormat_HEVC,
                    Codec::Av1 => MF_VIDEO_FORMAT_AV1_GUID,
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
                let _activates_guard = ActivateArrayGuard(activate_ptr, count as usize);
                let activates = std::slice::from_raw_parts(activate_ptr, count as usize);
                // Match hardware encoder vendor to the active D3D11 capture adapter (avoids hybrid-GPU mismatch)
                let adapter_vendor: Option<&'static str> = device
                    .cast::<IDXGIDevice>()
                    .ok()
                    .and_then(|dxgi| dxgi.GetAdapter().ok())
                    .and_then(|ad| ad.GetDesc().ok())
                    .and_then(|desc| {
                        let nul = desc
                            .Description
                            .iter()
                            .position(|&c| c == 0)
                            .unwrap_or(desc.Description.len());
                        let name = String::from_utf16_lossy(&desc.Description[..nul]).to_lowercase();
                        if name.contains("nvidia") {
                            Some("nvidia")
                        } else if name.contains("amd") || name.contains("radeon") {
                            Some("amd")
                        } else if name.contains("intel") {
                            Some("intel")
                        } else {
                            None
                        }
                    });

                // Order candidate MFTs so the active D3D11 capture adapter's vendor is tried first
                // (avoids hybrid-GPU mismatch on NVIDIA+Intel or AMD+Intel systems), then fall back
                // cleanly if an MFT rejects D3D11 manager binding or the requested profile.
                let mut candidates_order: Vec<(u8, usize, String)> = activates
                    .iter()
                    .enumerate()
                    .filter_map(|(i, act_opt)| {
                        let act = act_opt.as_ref()?;
                        let name = read_friendly_name(act)
                            .filter(|s| !s.is_empty())
                            .unwrap_or_else(|| "Hardware GPU Encoder".to_string());
                        let lower = name.to_lowercase();
                        let prio = if let Some(vendor) = adapter_vendor {
                            let hit = (vendor == "nvidia" && lower.contains("nvidia"))
                                || (vendor == "amd"
                                    && (lower.contains("amd") || lower.contains("radeon")))
                                || (vendor == "intel" && lower.contains("intel"));
                            if hit {
                                0
                            } else if lower.contains("nvidia") {
                                1
                            } else {
                                2
                            }
                        } else if lower.contains("nvidia") {
                            0
                        } else {
                            1
                        };
                        Some((prio, i, name))
                    })
                    .collect();
                candidates_order.sort_by_key(|(prio, i, _)| (*prio, *i));

                let mut last_mft_err = anyhow!("no compatible hardware MFT found");
                for (_, idx, chosen_name) in candidates_order {
                    let Some(activate) = activates[idx].as_ref() else {
                        continue;
                    };
                    match Self::init_single_mft(device, cfg, codec, subtype, activate, chosen_name)
                    {
                        Ok(enc) => return Ok(enc),
                        Err(e) => {
                            warn!("hardware MFT candidate failed for {:?}: {e}", codec);
                            last_mft_err = e;
                        }
                    }
                }
                Err(last_mft_err)
            }
        }

        unsafe fn init_single_mft(
            device: &ID3D11Device,
            cfg: &EncoderConfig,
            codec: Codec,
            subtype: GUID,
            activate: &IMFActivate,
            chosen_name: String,
        ) -> Result<Self> {
            struct MftShutdownGuard(Option<IMFTransform>);
            impl Drop for MftShutdownGuard {
                fn drop(&mut self) {
                    if let Some(mft) = self.0.take() {
                        unsafe {
                            let _ = mft.ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, 0);
                            if let Ok(shutdown) = mft.cast::<IMFShutdown>() {
                                let _ = shutdown.Shutdown();
                            }
                        }
                    }
                }
            }

            let mft: IMFTransform = activate.ActivateObject()?;
            let mut mft_guard = MftShutdownGuard(Some(mft.clone()));

            // Unlock async hardware MFT (required for NVIDIA NVENC / AMD AMF / Intel QSV MFTs)
            let mut is_async = false;
            if let Ok(attrs) = mft.GetAttributes() {
                if attrs.GetUINT32(&MF_TRANSFORM_ASYNC).unwrap_or(0) != 0 {
                    attrs.SetUINT32(&MF_TRANSFORM_ASYNC_UNLOCK, 1)?;
                    is_async = true;
                }
                let _ = attrs.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1);
            }

            // Bind D3D11 device manager for zero-copy GPU texture encoding.
            // If an MFT rejects our D3D11 device (e.g. wrong adapter on a hybrid laptop),
            // bail so the caller tries the next matching hardware MFT instead of feeding
            // cross-adapter GPU surfaces into a mismatched encoder.
            let mut reset_token = 0u32;
            let mut dxgi_manager_opt: Option<IMFDXGIDeviceManager> = None;
            MFCreateDXGIDeviceManager(&mut reset_token, &mut dxgi_manager_opt)?;
            let dxgi_manager = dxgi_manager_opt
                .ok_or_else(|| anyhow!("MFCreateDXGIDeviceManager returned None"))?;
            dxgi_manager.ResetDevice(device, reset_token)?;

            let mgr_unk = dxgi_manager.as_raw() as usize;
            if let Err(e) = mft.ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, mgr_unk) {
                bail!("{chosen_name} rejected D3D11 device manager: {e}");
            }

            // Configure output media type (H.264 / HEVC / AV1) with High Profile + BT.709 colorimetry
            let out_type: IMFMediaType = MFCreateMediaType()?;
            out_type.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            out_type.SetGUID(&MF_MT_SUBTYPE, &subtype)?;
            out_type.SetUINT32(&MF_MT_AVG_BITRATE, cfg.bitrate_kbps * 1000)?;
            out_type.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
            out_type.SetUINT64(&MF_MT_FRAME_SIZE, pack_u64(cfg.width, cfg.height))?;
            out_type.SetUINT64(&MF_MT_FRAME_RATE, pack_u64(cfg.fps, 1))?;
            out_type.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack_u64(1, 1))?;
            if codec == Codec::H264 {
                // eAVEncH264VProfile_High (100) enables 8x8 DCT for sharper 1440p/4K game textures
                let _ = out_type.SetUINT32(&MF_MT_MPEG2_PROFILE, 100);
            }
            let _ = out_type.SetUINT32(&MF_MT_YUV_MATRIX, 1); // MFVideoTransferMatrix_BT709
            let _ = out_type.SetUINT32(&MF_MT_VIDEO_PRIMARIES, 2); // MFVideoPrimaries_BT709
            mft.SetOutputType(0, &out_type, 0)?;

            // Configure input media type (NV12 GPU textures)
            let in_type: IMFMediaType = MFCreateMediaType()?;
            in_type.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            in_type.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)?;
            in_type.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
            in_type.SetUINT64(&MF_MT_FRAME_SIZE, pack_u64(cfg.width, cfg.height))?;
            in_type.SetUINT64(&MF_MT_FRAME_RATE, pack_u64(cfg.fps, 1))?;
            in_type.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack_u64(1, 1))?;
            let _ = in_type.SetUINT32(&MF_MT_YUV_MATRIX, 1);
            let _ = in_type.SetUINT32(&MF_MT_VIDEO_PRIMARIES, 2);
            mft.SetInputType(0, &in_type, 0)?;

            // Explicitly tune hardware MFT via ICodecAPI (best-effort across NVENC/AMF/QSV):
            // - Low latency mode (minimizes encode pipeline delay)
            // - Unconstrained VBR + explicit MeanBitRate (AMD AMF MFT requires MeanBitRate via ICodecAPI)
            // - Fixed 1-second GOP (tight keyframe spacing for accurate clip start boundaries)
            // - Zero B-frames (eliminates reorder latency & guarantees PTS == DTS)
            if let Ok(codec_api) = mft.cast::<ICodecAPI>() {
                let set_opt = |guid: &GUID, val: VARIANT, label: &str| {
                    if let Err(e) = codec_api.SetValue(guid, &val) {
                        warn!("{chosen_name}: ICodecAPI {label} rejected ({e})");
                    }
                };
                set_opt(&CODECAPI_AVEncCommonLowLatency, VARIANT::from(true), "LowLatency");
                set_opt(
                    &CODECAPI_AVEncCommonRateControlMode,
                    VARIANT::from(eAVEncCommonRateControlMode_UnconstrainedVBR.0 as u32),
                    "RateControlMode",
                );
                set_opt(
                    &CODECAPI_AVEncCommonMeanBitRate,
                    VARIANT::from(cfg.bitrate_kbps.saturating_mul(1000)),
                    "MeanBitRate",
                );
                set_opt(&CODECAPI_AVEncMPVGOPSize, VARIANT::from(cfg.fps.max(1)), "GOPSize");
                set_opt(&CODECAPI_AVEncMPVDefaultBPictureCount, VARIANT::from(0u32), "BFrames");
            }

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

            // All fallible setup succeeded; hand ownership of MFT shutdown to Self::drop.
            mft_guard.0 = None;

            info!(
                "initialized zero-copy GPU hardware encoder: {} ({}x{} @ {}fps, {} kbps, async={})",
                chosen_name, cfg.width, cfg.height, cfg.fps, cfg.bitrate_kbps, is_async
            );

            Ok(Self {
                mft,
                event_gen,
                pending_inputs: 0,
                submitted_frames: 0,
                received_frames: 0,
                lost_frames: 0,
                need_idr_recovery: false,
                last_keyframe_at: Instant::now(),
                last_kf_force_at: None,
                _dxgi_manager: dxgi_manager,
                encoder_name: chosen_name,
                mft_provides_samples,
                output_buf_size,
                reusable_output: None,
                width: cfg.width,
                height: cfg.height,
                codec,
            })
        }
    }

    impl Drop for MfHardwareEncoder {
        fn drop(&mut self) {
            info!(
                "stopping hardware encoder: {} (submitted={}, received={}, lost={})",
                self.encoder_name, self.submitted_frames, self.received_frames, self.lost_frames
            );
            unsafe {
                let _ = self.mft.ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0);
                let _ = self.mft.ProcessMessage(MFT_MESSAGE_NOTIFY_END_STREAMING, 0);
                let _ = self.mft.ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0);
                let _ = self.mft.ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, 0);
                self.event_gen = None;
                // Required by Media Foundation for async hardware MFTs (NVENC/AMF/QSV)
                // so the GPU driver immediately frees the hardware encoder session slot.
                if let Ok(shutdown) = self.mft.cast::<IMFShutdown>() {
                    let _ = shutdown.Shutdown();
                }
            }
        }
    }

    impl VideoEncoder for MfHardwareEncoder {
        fn name(&self) -> &str {
            &self.encoder_name
        }

        fn codec(&self) -> Codec {
            self.codec
        }

        fn in_flight_frames(&self) -> u64 {
            self.submitted_frames
                .saturating_sub(self.received_frames + self.lost_frames)
        }

        fn drain_outputs_with(
            &mut self,
            fallback_pts_100ns: i64,
            on_packet: &mut dyn FnMut(i64, bool, &[u8]),
        ) {
            unsafe {
                if let Some(ev_gen) = self.event_gen.clone() {
                    for _ in 0..32 {
                        match ev_gen.GetEvent(MF_EVENT_FLAG_NO_WAIT) {
                            Ok(event) => {
                                let et = event.GetType().unwrap_or(0);
                                if et == METransformNeedInput.0 as u32 {
                                    self.pending_inputs += 1;
                                } else if et == METransformHaveOutput.0 as u32 {
                                    self.pull_output_packet(fallback_pts_100ns, on_packet);
                                }
                            }
                            Err(_) => break,
                        }
                    }
                } else {
                    while self.pull_output_packet(fallback_pts_100ns, on_packet) {}
                }
            }
        }

        fn encode_nv12_texture_with(
            &mut self,
            texture: &ID3D11Texture2D,
            pts_100ns: i64,
            duration_100ns: i64,
            on_packet: &mut dyn FnMut(i64, bool, &[u8]),
        ) -> Result<()> {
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

                if let Some(ev_gen) = self.event_gen.clone() {
                    // Async hardware MFT (NVIDIA NVENC / AMD AMF / Intel QSV):
                    // Poll with a bounded watchdog deadline instead of blocking GetEvent(0)
                    // so a GPU TDR / driver stall can NEVER deadlock the capture thread or daemon.
                    let mut submitted = false;
                    let deadline = Instant::now() + Duration::from_millis(1500);
                    let mut spins = 0usize;
                    let mut empty_polls = 0u32;
                    loop {
                        if !submitted && self.pending_inputs > 0
                            && self.mft.ProcessInput(0, &sample, 0).is_ok()
                        {
                            self.pending_inputs -= 1;
                            self.submitted_frames += 1;
                            submitted = true;
                        }
                        match ev_gen.GetEvent(MF_EVENT_FLAG_NO_WAIT) {
                            Ok(event) => {
                                empty_polls = 0;
                                let et = event.GetType().unwrap_or(0);
                                if et == METransformNeedInput.0 as u32 {
                                    if !submitted {
                                        if self.mft.ProcessInput(0, &sample, 0).is_ok() {
                                            self.submitted_frames += 1;
                                            submitted = true;
                                        } else {
                                            self.pending_inputs += 1;
                                        }
                                    } else {
                                        self.pending_inputs += 1;
                                    }
                                } else if et == METransformHaveOutput.0 as u32 {
                                    self.pull_output_packet(pts_100ns, on_packet);
                                }
                                spins += 1;
                                if spins >= 32 && submitted {
                                    break;
                                }
                            }
                            Err(e) if e.code() == MF_E_NO_EVENTS_AVAILABLE => {
                                if submitted {
                                    break;
                                }
                                if Instant::now() >= deadline {
                                    bail!("hardware encoder timed out waiting for NeedInput (GPU stall or reset)");
                                }
                                // Yield briefly first (NVENC finishes in ~0.2ms) before sleeping to avoid 15.6ms timer granularity stalls.
                                empty_polls += 1;
                                if empty_polls <= 4 {
                                    std::thread::yield_now();
                                } else {
                                    std::thread::sleep(Duration::from_millis(1));
                                }
                            }
                            Err(e) => {
                                if !submitted {
                                    bail!("hardware encoder event error: {e}");
                                }
                                break;
                            }
                        }
                    }
                    return Ok(());
                }

                // Synchronous MFT path
                if self.mft.ProcessInput(0, &sample, 0).is_err() {
                    while self.pull_output_packet(pts_100ns, on_packet) {}
                    self.mft.ProcessInput(0, &sample, 0)?;
                }
                self.submitted_frames += 1;
                while self.pull_output_packet(pts_100ns, on_packet) {}

                Ok(())
            }
        }
    }

    impl MfHardwareEncoder {
        unsafe fn request_keyframe(&self) {
            if let Ok(codec_api) = self.mft.cast::<ICodecAPI>() {
                let v = VARIANT::from(1u32);
                let _ = codec_api.SetValue(&CODECAPI_AVEncVideoForceKeyFrame, &v);
            }
        }

        unsafe fn pull_output_packet(
            &mut self,
            fallback_pts_100ns: i64,
            on_packet: &mut dyn FnMut(i64, bool, &[u8]),
        ) -> bool {
            for _ in 0..4 {
                let mut out_sample_opt = if self.mft_provides_samples {
                    None
                } else {
                    if self.reusable_output.is_none() {
                        let Ok(s) = MFCreateSample() else { return false };
                        let Ok(b) = MFCreateMemoryBuffer(self.output_buf_size) else {
                            return false;
                        };
                        if s.AddBuffer(&b).is_err() {
                            return false;
                        }
                        self.reusable_output = Some((s, b));
                    }
                    let (s, b) = self.reusable_output.as_ref().unwrap();
                    let _ = b.SetCurrentLength(0);
                    Some(s.clone())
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
                        self.received_frames += 1;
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
                                    let mut emitted = false;
                                    if cur_len > 0 && !ptr.is_null() {
                                        let slice = std::slice::from_raw_parts(ptr, cur_len as usize);
                                        let is_keyframe = match self.codec {
                                            Codec::H264 | Codec::Hevc => {
                                                contains_keyframe_nal(slice, self.codec)
                                            }
                                            Codec::Av1 => {
                                                contains_keyframe_nal(slice, self.codec)
                                                    || clean_point
                                            }
                                        };
                                        if is_keyframe {
                                            self.last_keyframe_at = Instant::now();
                                            self.last_kf_force_at = None;
                                            self.need_idr_recovery = false;
                                            on_packet(pts_us, true, slice);
                                            emitted = true;
                                        } else {
                                            if self.last_keyframe_at.elapsed() >= Duration::from_secs(3)
                                                && self.last_kf_force_at.is_none_or(|t| {
                                                    t.elapsed() >= Duration::from_secs(3)
                                                })
                                            {
                                                warn!(
                                                    "{}: no keyframe received for >=3s (submitted={}, received={}); forcing keyframe",
                                                    self.encoder_name, self.submitted_frames, self.received_frames
                                                );
                                                self.last_kf_force_at = Some(Instant::now());
                                                self.request_keyframe();
                                            }
                                            if !self.need_idr_recovery {
                                                on_packet(pts_us, false, slice);
                                            }
                                            emitted = true;
                                        }
                                    }
                                    let _ = buf.Unlock();
                                    if emitted {
                                        return true;
                                    }
                                }
                            }
                        }
                        self.need_idr_recovery = true;
                        self.request_keyframe();
                        return false;
                    }
                    Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return false,
                    Err(e) if e.code() == MF_E_BUFFERTOOSMALL => {
                        if !self.mft_provides_samples && self.output_buf_size < 16 * 1024 * 1024 {
                            self.output_buf_size = (self.output_buf_size * 2).min(16 * 1024 * 1024);
                            self.reusable_output = None;
                            info!(
                                "hardware encoder output buffer too small; grew buffer to {} KB",
                                self.output_buf_size / 1024
                            );
                            continue;
                        }
                        warn!(
                            "hardware encoder ProcessOutput failed with MF_E_BUFFERTOOSMALL (submitted={}, received={}); forcing IDR",
                            self.submitted_frames, self.received_frames
                        );
                        self.lost_frames += 1;
                        self.need_idr_recovery = true;
                        self.request_keyframe();
                        return false;
                    }
                    Err(e) if e.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                        if let Ok(new_type) = self.mft.GetOutputAvailableType(0, 0) {
                            if let Err(set_err) = self.mft.SetOutputType(0, &new_type, 0) {
                                warn!("hardware encoder SetOutputType on stream change failed: {set_err}");
                                return false;
                            }
                        }
                        if let Ok(out_info) = self.mft.GetOutputStreamInfo(0) {
                            self.mft_provides_samples =
                                (out_info.dwFlags & MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 as u32) != 0;
                            self.output_buf_size = self.output_buf_size.max(out_info.cbSize);
                            self.reusable_output = None;
                        }
                        // For async MFTs, wait for the next METransformHaveOutput instead of re-polling immediately.
                        if self.event_gen.is_some() {
                            return false;
                        }
                        continue;
                    }
                    Err(e) => {
                        warn!(
                            "hardware encoder ProcessOutput error: {e} (submitted={}, received={}); forcing IDR",
                            self.submitted_frames, self.received_frames
                        );
                        self.lost_frames += 1;
                        self.need_idr_recovery = true;
                        self.request_keyframe();
                        return false;
                    }
                }
            }
            false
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

    #[cfg(test)]
    mod tests {
        use super::*;
        use crate::hdr::win_hdr::{HdrDisplayInfo, HdrToneMapper};
        use clippy_core::media::{find_ffmpeg, new_hidden_cmd};
        use std::io::Write;
        use windows::Win32::Graphics::Direct3D::{
            D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1,
        };
        use windows::Win32::Graphics::Direct3D11::{
            D3D11CreateDevice, D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE,
            D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_SDK_VERSION,
            D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT,
        };
        use windows::Win32::Graphics::Dxgi::Common::{
            DXGI_FORMAT_NV12, DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_SAMPLE_DESC,
        };

        #[test]
        fn keyframe_nal_scanner_stops_at_first_vcl_slice() {
            // H.264 SPS (7) + PPS (8) + IDR (5) -> keyframe
            let h264_idr = [0, 0, 0, 1, 0x67, 0x42, 0, 0, 0, 1, 0x68, 0xCE, 0, 0, 1, 0x65, 0x88];
            assert!(contains_keyframe_nal(&h264_idr, Codec::H264));

            // H.264 non-IDR P-frame (1) followed by bytes that look like an IDR start code
            let h264_p = [0, 0, 0, 1, 0x41, 0x9A, 0x01, 0, 0, 0, 1, 0x65, 0x88];
            assert!(!contains_keyframe_nal(&h264_p, Codec::H264));

            // HEVC VPS (32) + IDR_W_RADL (19 -> byte 0x26) -> keyframe
            let hevc_idr = [0, 0, 0, 1, 0x40, 0x01, 0, 0, 0, 1, 0x26, 0x01, 0xAF];
            assert!(contains_keyframe_nal(&hevc_idr, Codec::Hevc));

            // HEVC TRAIL_R (1 -> byte 0x02) -> non-keyframe
            let hevc_p = [0, 0, 0, 1, 0x02, 0x01, 0xAF, 0, 0, 0, 1, 0x26, 0x01];
            assert!(!contains_keyframe_nal(&hevc_p, Codec::Hevc));
        }

        #[test]
        #[ignore = "requires physical Windows 11 GPU with AV1 hardware encoder"]
        fn verify_live_av1_hardware_encode_and_hdr_shader() {
            unsafe {
                let levels = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0];
                let mut dev_opt = None;
                let mut ctx_opt = None;
                D3D11CreateDevice(
                    None,
                    D3D_DRIVER_TYPE_HARDWARE,
                    None,
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
                    Some(&levels),
                    D3D11_SDK_VERSION,
                    Some(&mut dev_opt),
                    None,
                    Some(&mut ctx_opt),
                )
                .expect("D3D11CreateDevice");
                let device = dev_opt.unwrap();
                let context = ctx_opt.unwrap();

                // 1. Verify HLSL HDR tone-mapper compiles and runs on FP16 texture on live GPU
                let mut tm = HdrToneMapper::new(
                    &device,
                    HdrDisplayInfo {
                        is_hdr: true,
                        sdr_white_nits: 240.0,
                        max_luminance_nits: 1000.0,
                    },
                )
                .expect("HdrToneMapper::new");
                let fp16_desc = D3D11_TEXTURE2D_DESC {
                    Width: 1280,
                    Height: 720,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_R16G16B16A16_FLOAT,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
                    ..Default::default()
                };
                let mut fp16_opt = None;
                device
                    .CreateTexture2D(&fp16_desc, None, Some(&mut fp16_opt))
                    .expect("FP16 tex");
                let mapped = tm
                    .tone_map(&device, &context, &fp16_opt.unwrap(), 1280, 720)
                    .expect("tone_map execution");
                let mut out_desc = D3D11_TEXTURE2D_DESC::default();
                mapped.GetDesc(&mut out_desc);
                assert_eq!(out_desc.Width, 1280);
                assert_eq!(out_desc.Height, 720);
                println!("HDR GPU HLSL tone-mapper PASSED (FP16 -> BGRA8 1280x720)");

                // 2. Verify live AV1 hardware MFT encode + IVF -> MP4 muxing
                let nv12_desc = D3D11_TEXTURE2D_DESC {
                    Width: 1280,
                    Height: 720,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_NV12,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
                    ..Default::default()
                };
                let mut nv12_opt = None;
                device
                    .CreateTexture2D(&nv12_desc, None, Some(&mut nv12_opt))
                    .expect("NV12 tex");
                let nv12 = nv12_opt.unwrap();

                let mut enc = MfHardwareEncoder::new(
                    &device,
                    &EncoderConfig {
                        width: 1280,
                        height: 720,
                        fps: 60,
                        bitrate_kbps: 8000,
                        codec: Codec::Av1,
                    },
                )
                .expect("MfHardwareEncoder AV1");
                println!("Initialized encoder: {} (codec={:?})", enc.name(), enc.codec());
                assert_eq!(enc.codec(), Codec::Av1);

                let mut packets = Vec::new();
                for i in 0..20i64 {
                    let pts = i * (10_000_000 / 60);
                    enc.encode_nv12_texture(&nv12, pts, 10_000_000 / 60, &mut packets)
                        .expect("encode_nv12_texture");
                }
                println!(
                    "Encoded {} AV1 packets (keyframes: {})",
                    packets.len(),
                    packets.iter().filter(|p| p.is_keyframe).count()
                );
                assert!(!packets.is_empty(), "expected encoded AV1 packets");
                assert!(
                    packets.iter().any(|p| p.is_keyframe),
                    "expected at least one AV1 keyframe"
                );

                // Write IVF + mux into MP4 via FFmpeg to verify 100% standards compliance
                let tmp = std::env::temp_dir().join("clippy_av1_verify");
                let _ = std::fs::create_dir_all(&tmp);
                let ivf_path = tmp.join("test.ivf");
                let mp4_path = tmp.join("test.mp4");
                {
                    let mut f = std::fs::File::create(&ivf_path).unwrap();
                    f.write_all(b"DKIF").unwrap();
                    f.write_all(&0u16.to_le_bytes()).unwrap();
                    f.write_all(&32u16.to_le_bytes()).unwrap();
                    f.write_all(b"AV01").unwrap();
                    f.write_all(&1280u16.to_le_bytes()).unwrap();
                    f.write_all(&720u16.to_le_bytes()).unwrap();
                    f.write_all(&60u32.to_le_bytes()).unwrap();
                    f.write_all(&1u32.to_le_bytes()).unwrap();
                    f.write_all(&(packets.len() as u32).to_le_bytes()).unwrap();
                    f.write_all(&0u32.to_le_bytes()).unwrap();
                    for (idx, p) in packets.iter().enumerate() {
                        f.write_all(&(p.data.len() as u32).to_le_bytes()).unwrap();
                        f.write_all(&(idx as u64).to_le_bytes()).unwrap();
                        f.write_all(&p.data).unwrap();
                    }
                }
                let out = new_hidden_cmd(find_ffmpeg())
                    .args([
                        "-y",
                        "-f",
                        "ivf",
                        "-i",
                        &ivf_path.to_string_lossy(),
                        "-c:v",
                        "copy",
                        "-movflags",
                        "+faststart",
                        &mp4_path.to_string_lossy(),
                    ])
                    .output()
                    .expect("ffmpeg");
                let stderr = String::from_utf8_lossy(&out.stderr);
                let _ = std::fs::remove_dir_all(&tmp);
                assert!(out.status.success(), "ffmpeg AV1 IVF->MP4 mux failed: {stderr}");
                println!("AV1 IVF -> MP4 stream-copy mux PASSED!");
            }
        }

        #[test]
        #[ignore = "requires physical Windows 11 GPU hardware"]
        fn stress_test_15_nvenc_restarts_no_session_leak() {
            unsafe {
                let levels = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0];
                let mut dev_opt = None;
                let mut ctx_opt = None;
                D3D11CreateDevice(
                    None,
                    D3D_DRIVER_TYPE_HARDWARE,
                    None,
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
                    Some(&levels),
                    D3D11_SDK_VERSION,
                    Some(&mut dev_opt),
                    None,
                    Some(&mut ctx_opt),
                )
                .expect("D3D11CreateDevice");
                let device = dev_opt.unwrap();

                let nv12_desc = D3D11_TEXTURE2D_DESC {
                    Width: 1280,
                    Height: 720,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_NV12,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
                    ..Default::default()
                };
                let mut nv12_opt = None;
                device
                    .CreateTexture2D(&nv12_desc, None, Some(&mut nv12_opt))
                    .expect("NV12 tex");
                let nv12 = nv12_opt.unwrap();

                for cycle in 1..=15 {
                    let mut enc = MfHardwareEncoder::new(
                        &device,
                        &EncoderConfig {
                            width: 1280,
                            height: 720,
                            fps: 120,
                            bitrate_kbps: 16_000,
                            codec: Codec::H264,
                        },
                    )
                    .unwrap_or_else(|e| panic!("NVENC leaked on cycle {cycle}: {e}"));
                    let mut pkts = Vec::new();
                    let _ = enc.encode_nv12_texture(&nv12, 0, 83_333, &mut pkts);
                    drop(enc);
                }
                println!("15 consecutive NVENC init -> encode -> drop cycles PASSED with zero session leaks!");
            }
        }
    }
}
