use crate::buffer::{ReplayBuffer, TrackSpec, AUDIO_CHANNELS, AUDIO_SAMPLE_RATE};
use anyhow::{anyhow, Result};
use clippy_core::audio_devices::{list_audio_devices, AudioDeviceKind};
use clippy_core::config::AudioSettings;
use clippy_core::db::AudioTrackKind;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tracing::{info, warn};

/// Converts arbitrary PCM format (float32 or i16, mono/stereo/5.1/7.1, any sample rate)
/// into crisp interleaved 48kHz stereo i16 PCM inside reusable scratch buffers.
/// Returns `true` if any output sample exceeds the silence floor (`abs > 2`).
fn convert_to_48k_stereo_i16_into(
    raw: &[u8],
    frames: usize,
    src_rate: u32,
    src_channels: usize,
    is_float: bool,
    bits_per_sample: u16,
    stereo_scratch: &mut Vec<f32>,
    out: &mut Vec<i16>,
) -> bool {
    out.clear();
    if frames == 0 || src_channels == 0 {
        return false;
    }

    // Fast path: 48kHz stereo f32 (standard Windows WASAPI mix format) — single pass, zero intermediate Vec.
    if (src_rate == AUDIO_SAMPLE_RATE || src_rate == 0)
        && src_channels == 2
        && is_float
        && bits_per_sample == 32
    {
        let floats = unsafe {
            std::slice::from_raw_parts(raw.as_ptr() as *const f32, frames * 2)
        };
        out.reserve(floats.len());
        let mut audible = false;
        for &s in floats {
            let v = (s.clamp(-1.0, 1.0) * 32767.0) as i16;
            if v.abs() > 2 {
                audible = true;
            }
            out.push(v);
        }
        return audible;
    }

    let out_frames = if src_rate == AUDIO_SAMPLE_RATE || src_rate == 0 {
        frames
    } else {
        ((frames as u64 * AUDIO_SAMPLE_RATE as u64) / src_rate as u64).max(1) as usize
    };

    stereo_scratch.clear();
    stereo_scratch.reserve(frames * 2);
    if is_float && bits_per_sample == 32 {
        let floats = unsafe {
            std::slice::from_raw_parts(raw.as_ptr() as *const f32, frames * src_channels)
        };
        for f in 0..frames {
            let base = f * src_channels;
            let (l, r) = downmix_frame_f32(&floats[base..base + src_channels]);
            stereo_scratch.push(l);
            stereo_scratch.push(r);
        }
    } else if bits_per_sample == 16 {
        let ints = unsafe {
            std::slice::from_raw_parts(raw.as_ptr() as *const i16, frames * src_channels)
        };
        for f in 0..frames {
            let base = f * src_channels;
            let l = ints[base] as f32 / 32768.0;
            let r = if src_channels > 1 {
                ints[base + 1] as f32 / 32768.0
            } else {
                l
            };
            stereo_scratch.push(l);
            stereo_scratch.push(r);
        }
    } else if bits_per_sample == 24 {
        // 24-bit packed PCM (common on USB DACs/mics)
        for f in 0..frames {
            let base = f * src_channels * 3;
            let read_s24 = |off: usize| -> f32 {
                let b0 = raw[off] as i32;
                let b1 = raw[off + 1] as i32;
                let b2 = raw[off + 2] as i8 as i32;
                ((b2 << 16) | (b1 << 8) | b0) as f32 / 8_388_608.0
            };
            let l = read_s24(base);
            let r = if src_channels > 1 {
                read_s24(base + 3)
            } else {
                l
            };
            stereo_scratch.push(l);
            stereo_scratch.push(r);
        }
    } else if bits_per_sample == 32 && !is_float {
        let ints = unsafe {
            std::slice::from_raw_parts(raw.as_ptr() as *const i32, frames * src_channels)
        };
        for f in 0..frames {
            let base = f * src_channels;
            let l = ints[base] as f32 / 2_147_483_648.0;
            let r = if src_channels > 1 {
                ints[base + 1] as f32 / 2_147_483_648.0
            } else {
                l
            };
            stereo_scratch.push(l);
            stereo_scratch.push(r);
        }
    } else {
        return false;
    }

    out.reserve(out_frames * 2);
    let mut audible = false;
    if out_frames == frames {
        for &s in stereo_scratch.iter() {
            let v = (s.clamp(-1.0, 1.0) * 32767.0) as i16;
            if v.abs() > 2 {
                audible = true;
            }
            out.push(v);
        }
    } else {
        let ratio = (frames as f64) / (out_frames as f64);
        for i in 0..out_frames {
            let pos = i as f64 * ratio;
            let idx = (pos as usize).min(frames - 1);
            let next = (idx + 1).min(frames - 1);
            let frac = (pos - idx as f64) as f32;
            let l = stereo_scratch[idx * 2] * (1.0 - frac) + stereo_scratch[next * 2] * frac;
            let r = stereo_scratch[idx * 2 + 1] * (1.0 - frac) + stereo_scratch[next * 2 + 1] * frac;
            let lv = (l.clamp(-1.0, 1.0) * 32767.0) as i16;
            let rv = (r.clamp(-1.0, 1.0) * 32767.0) as i16;
            if lv.abs() > 2 || rv.abs() > 2 {
                audible = true;
            }
            out.push(lv);
            out.push(rv);
        }
    }
    audible
}

/// Cleanly downmixes mono, stereo, 5.1, or 7.1 surround frames (common on gaming headsets/Sonar)
/// into stereo without losing center/surround channels.
fn downmix_frame_f32(ch: &[f32]) -> (f32, f32) {
    match ch.len() {
        0 => (0.0, 0.0),
        1 => (ch[0], ch[0]),
        2 => (ch[0], ch[1]),
        6 => {
            // 5.1: FL, FR, FC, LFE, BL, BR
            let c = ch[2] * 0.707;
            let l = ch[0] + c + ch[4] * 0.707;
            let r = ch[1] + c + ch[5] * 0.707;
            (l.clamp(-1.0, 1.0), r.clamp(-1.0, 1.0))
        }
        8 => {
            // 7.1: FL, FR, FC, LFE, BL, BR, SL, SR
            let c = ch[2] * 0.707;
            let l = ch[0] + c + ch[4] * 0.6 + ch[6] * 0.6;
            let r = ch[1] + c + ch[5] * 0.6 + ch[7] * 0.6;
            (l.clamp(-1.0, 1.0), r.clamp(-1.0, 1.0))
        }
        _ => (ch[0], ch[1]),
    }
}

#[derive(Debug, Clone, Copy)]
struct MicProcessing {
    noise_gate: bool,
    gate_threshold: f32,
    ptt_vk: Option<u16>,
}

fn parse_ptt_vk(spec: &str) -> Option<u16> {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return None;
    }
    #[cfg(windows)]
    if let Some(parsed) = clippy_core::hotkeys::parse_keybind_spec(trimmed) {
        return Some(parsed.vk);
    }
    // Allow bare modifier keys (Alt/Ctrl/Shift/Caps) as Push-to-Talk keys.
    let upper = trimmed.to_uppercase();
    let key = upper.split('+').next_back().unwrap_or("").trim();
    match key {
        "ALT" => Some(0x12),
        "CTRL" | "CONTROL" => Some(0x11),
        "SHIFT" => Some(0x10),
        "CAPS" => Some(0x14),
        _ => None,
    }
}

/// Smooth soft-knee noise gate + Push-to-Talk envelope applied to 48kHz stereo i16 mic audio.
/// Uses a ~180ms hold and gentle release so speech never chops mid-word.
struct MicGateState {
    env: f32,
    hold_frames: usize,
    ptt_hold_frames: usize,
}

impl MicGateState {
    fn new() -> Self {
        Self {
            env: 1.0,
            hold_frames: 0,
            ptt_hold_frames: 0,
        }
    }

    fn process(&mut self, pcm: &mut [i16], cfg: MicProcessing) {
        if pcm.is_empty() || (!cfg.noise_gate && cfg.ptt_vk.is_none()) {
            return;
        }
        let frames = pcm.len() / AUDIO_CHANNELS;

        #[cfg(windows)]
        let ptt_down = cfg.ptt_vk.map(|vk| unsafe {
            (windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(vk as i32) as u16
                & 0x8000)
                != 0
        });
        #[cfg(not(windows))]
        let ptt_down: Option<bool> = None;

        if let Some(down) = ptt_down {
            if down {
                self.ptt_hold_frames = (AUDIO_SAMPLE_RATE as usize) / 5; // 200ms tail
            }
        }

        // Compute packet RMS for stable gate detection
        let mut sum_sq = 0.0f64;
        for &s in pcm.iter() {
            let v = s as f64 / 32768.0;
            sum_sq += v * v;
        }
        let rms = (sum_sq / pcm.len().max(1) as f64).sqrt() as f32;
        if cfg.noise_gate && rms >= cfg.gate_threshold {
            self.hold_frames = (AUDIO_SAMPLE_RATE as usize * 180) / 1000;
        }

        let attack_step = 1.0 / (AUDIO_SAMPLE_RATE as f32 * 0.008); // 8ms fast open
        let release_step = 1.0 / (AUDIO_SAMPLE_RATE as f32 * 0.120); // 120ms smooth close

        for f in 0..frames {
            let ptt_open = match ptt_down {
                Some(true) => true,
                Some(false) => {
                    if self.ptt_hold_frames > 0 {
                        self.ptt_hold_frames -= 1;
                        true
                    } else {
                        false
                    }
                }
                None => true,
            };

            let gate_open = if !cfg.noise_gate {
                true
            } else if self.hold_frames > 0 {
                self.hold_frames -= 1;
                true
            } else {
                false
            };

            let target = if ptt_open && gate_open { 1.0 } else { 0.0 };
            if target > self.env {
                self.env = (self.env + attack_step).min(1.0);
            } else {
                self.env = (self.env - release_step).max(0.0);
            }

            if self.env < 0.999 {
                let idx = f * AUDIO_CHANNELS;
                pcm[idx] = (pcm[idx] as f32 * self.env) as i16;
                pcm[idx + 1] = (pcm[idx + 1] as f32 * self.env) as i16;
            }
        }
    }
}

#[cfg(windows)]
mod win_audio {
    use super::*;
    use crate::win_sync::WinEvent;
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows::core::{implement, IUnknown, Interface, PCWSTR, PROPVARIANT};
    use windows::Win32::Media::Audio::{
        eCapture, eConsole, eRender, ActivateAudioInterfaceAsync,
        IActivateAudioInterfaceAsyncOperation, IActivateAudioInterfaceCompletionHandler,
        IActivateAudioInterfaceCompletionHandler_Impl, IAudioCaptureClient, IAudioClient,
        IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, AUDCLNT_BUFFERFLAGS_SILENT,
        AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_EVENTCALLBACK, AUDCLNT_STREAMFLAGS_LOOPBACK,
        AUDIOCLIENT_ACTIVATION_PARAMS, AUDIOCLIENT_ACTIVATION_PARAMS_0,
        AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK, AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS,
        PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE,
        PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE, VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
        WAVEFORMATEX, WAVEFORMATEXTENSIBLE,
    };
    use windows::Win32::Media::KernelStreaming::WAVE_FORMAT_EXTENSIBLE;
    use windows::Win32::Media::Multimedia::KSDATAFORMAT_SUBTYPE_IEEE_FLOAT;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, BLOB, CLSCTX_ALL, COINIT_MULTITHREADED,
    };
    use windows::Win32::System::Threading::WaitForMultipleObjects;
    use windows::Win32::System::Variant::VT_BLOB;

    const WAVE_FORMAT_IEEE_FLOAT: u16 = 3;
    /// Coalesce ~50ms of 48kHz stereo PCM per ReplayBuffer push to cut mutex locks and Arc churn 5x.
    const COALESCE_SAMPLES: usize = 2_400 * AUDIO_CHANNELS;

    #[repr(C)]
    struct StackBlobPropVariant {
        vt: u16,
        reserved1: u16,
        reserved2: u16,
        reserved3: u16,
        blob: BLOB,
    }

    #[implement(IActivateAudioInterfaceCompletionHandler)]
    struct ActivationHandler {
        tx: crossbeam_channel::Sender<()>,
    }

    impl IActivateAudioInterfaceCompletionHandler_Impl for ActivationHandler_Impl {
        fn ActivateCompleted(
            &self,
            _activateoperation: Option<&IActivateAudioInterfaceAsyncOperation>,
        ) -> windows::core::Result<()> {
            let _ = self.tx.send(());
            Ok(())
        }
    }

    unsafe fn activate_process_loopback(pid: u32, exclude: bool) -> Result<IAudioClient> {
        let mode = if exclude {
            PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE
        } else {
            PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE
        };
        let mut params = AUDIOCLIENT_ACTIVATION_PARAMS {
            ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
            Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
                ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                    TargetProcessId: pid,
                    ProcessLoopbackMode: mode,
                },
            },
        };

        let pv = StackBlobPropVariant {
            vt: VT_BLOB.0,
            reserved1: 0,
            reserved2: 0,
            reserved3: 0,
            blob: BLOB {
                cbSize: std::mem::size_of::<AUDIOCLIENT_ACTIVATION_PARAMS>() as u32,
                pBlobData: &mut params as *mut _ as *mut u8,
            },
        };

        let (tx, rx) = crossbeam_channel::bounded(1);
        let handler: IActivateAudioInterfaceCompletionHandler = ActivationHandler { tx }.into();

        let op = ActivateAudioInterfaceAsync(
            VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
            &IAudioClient::IID,
            Some(&pv as *const StackBlobPropVariant as *const PROPVARIANT),
            &handler,
        )?;

        rx.recv_timeout(Duration::from_secs(3))
            .map_err(|_| anyhow!("timed out activating process loopback for pid {pid}"))?;

        let mut hr = windows::core::HRESULT(0);
        let mut unknown: Option<IUnknown> = None;
        op.GetActivateResult(&mut hr, &mut unknown)?;
        hr.ok()?;

        let unk = unknown.ok_or_else(|| anyhow!("process loopback returned null IUnknown"))?;
        let client: IAudioClient = unk.cast()?;
        Ok(client)
    }

    unsafe fn open_device_by_id_or_default(
        is_capture: bool,
        device_id: Option<&str>,
    ) -> Result<IMMDevice> {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        if let Some(id) = device_id.filter(|s| !s.is_empty()) {
            let mut wide: Vec<u16> = OsStr::new(id).encode_wide().collect();
            wide.push(0);
            if let Ok(dev) = enumerator.GetDevice(PCWSTR(wide.as_ptr())) {
                return Ok(dev);
            }
        }
        let flow = if is_capture { eCapture } else { eRender };
        Ok(enumerator.GetDefaultAudioEndpoint(flow, eConsole)?)
    }

    fn inspect_wave_format(fmt: *const WAVEFORMATEX) -> (u32, usize, bool, u16) {
        unsafe {
            let wfx = &*fmt;
            let rate = wfx.nSamplesPerSec;
            let ch = wfx.nChannels as usize;
            let bits = wfx.wBitsPerSample;
            let is_float = if wfx.wFormatTag == WAVE_FORMAT_IEEE_FLOAT {
                true
            } else if wfx.wFormatTag as u32 == WAVE_FORMAT_EXTENSIBLE {
                let ext = &*(fmt as *const WAVEFORMATEXTENSIBLE);
                let sub = std::ptr::addr_of!(ext.SubFormat).read_unaligned();
                sub == KSDATAFORMAT_SUBTYPE_IEEE_FLOAT
            } else {
                false
            };
            (rate, ch, is_float, bits)
        }
    }

    unsafe fn run_capture_loop(
        client: IAudioClient,
        audio_event: Option<WinEvent>,
        rate: u32,
        channels: usize,
        is_float: bool,
        bits: u16,
        track_id: &str,
        buffer: ReplayBuffer,
        epoch: Instant,
        stop: Arc<AtomicBool>,
        stop_event: Option<Arc<WinEvent>>,
        mute_flag: Option<Arc<AtomicBool>>,
        mic_proc: Option<MicProcessing>,
    ) -> Result<()> {
        let capture: IAudioCaptureClient = client.GetService()?;
        client.Start()?;

        let bytes_per_frame = channels * (bits as usize / 8).max(1);
        let mut cursor_pts_us: Option<i64> = None;
        let mut gate_state = MicGateState::new();
        let mut stereo_scratch: Vec<f32> = Vec::new();
        let mut pkt_scratch: Vec<i16> = Vec::with_capacity(1024 * AUDIO_CHANNELS);
        let mut coalesce_buf: Vec<i16> = Vec::with_capacity(COALESCE_SAMPLES);
        let mut coalesce_start_pts: i64 = 0;
        let mut coalesce_end_pts: i64 = 0;
        let mut last_trim = Instant::now();

        let flush_coalesced = |buf: &mut Vec<i16>, start_pts: i64| {
            if !buf.is_empty() {
                buffer.push_audio_slice(track_id, start_pts, buf);
                buf.clear();
            }
        };

        while !stop.load(Ordering::Relaxed) {
            match (&audio_event, &stop_event) {
                (Some(aev), Some(sev)) => {
                    let handles = [sev.raw(), aev.raw()];
                    WaitForMultipleObjects(&handles, false, 1000);
                }
                (Some(aev), None) => {
                    aev.wait_timeout(250);
                }
                (None, Some(sev)) => {
                    // 30ms poll inside a 200ms WASAPI loopback buffer (~4x fewer wakeups than 8ms, huge overrun headroom)
                    sev.wait_timeout(30);
                }
                (None, None) => {
                    std::thread::sleep(Duration::from_millis(30));
                }
            }
            if stop.load(Ordering::Relaxed) {
                break;
            }

            let mut pushed_any = false;
            loop {
                let packet_len = match capture.GetNextPacketSize() {
                    Ok(len) => len,
                    Err(e) => {
                        flush_coalesced(&mut coalesce_buf, coalesce_start_pts);
                        let _ = client.Stop();
                        return Err(anyhow!("WASAPI GetNextPacketSize failed ({track_id}): {e}"));
                    }
                };
                if packet_len == 0 {
                    break;
                }
                let mut data_ptr: *mut u8 = std::ptr::null_mut();
                let mut num_frames = 0u32;
                let mut flags = 0u32;
                if let Err(e) =
                    capture.GetBuffer(&mut data_ptr, &mut num_frames, &mut flags, None, None)
                {
                    flush_coalesced(&mut coalesce_buf, coalesce_start_pts);
                    let _ = client.Stop();
                    return Err(anyhow!("WASAPI GetBuffer failed ({track_id}): {e}"));
                }

                let now_us = epoch.elapsed().as_micros() as i64;
                let muted = mute_flag
                    .as_ref()
                    .map(|m| m.load(Ordering::Relaxed))
                    .unwrap_or(false)
                    || (flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32) != 0;

                if num_frames > 0 && !data_ptr.is_null() {
                    if muted {
                        // Zero allocations and zero mutex locks for silent/muted packets.
                        let out_frames = if rate == AUDIO_SAMPLE_RATE || rate == 0 {
                            num_frames as i64
                        } else {
                            ((num_frames as u64 * AUDIO_SAMPLE_RATE as u64) / rate as u64).max(1)
                                as i64
                        };
                        let pkt_dur_us = (out_frames * 1_000_000) / AUDIO_SAMPLE_RATE as i64;
                        let wall_start_us = now_us - pkt_dur_us;
                        let pts_us = match cursor_pts_us {
                            Some(cur) if (wall_start_us - cur).abs() < 150_000 => cur,
                            _ => wall_start_us,
                        };
                        cursor_pts_us = Some(pts_us + pkt_dur_us);
                        flush_coalesced(&mut coalesce_buf, coalesce_start_pts);
                    } else {
                        let byte_len = num_frames as usize * bytes_per_frame;
                        let raw = std::slice::from_raw_parts(data_ptr, byte_len);
                        let mut audible = convert_to_48k_stereo_i16_into(
                            raw,
                            num_frames as usize,
                            rate,
                            channels,
                            is_float,
                            bits,
                            &mut stereo_scratch,
                            &mut pkt_scratch,
                        );
                        if let Some(mp) = mic_proc {
                            gate_state.process(&mut pkt_scratch, mp);
                            if audible {
                                audible = pkt_scratch.iter().any(|&s| s.abs() > 2);
                            }
                        }
                        let out_frames = (pkt_scratch.len() / AUDIO_CHANNELS) as i64;
                        let pkt_dur_us = (out_frames * 1_000_000) / AUDIO_SAMPLE_RATE as i64;

                        let wall_start_us = now_us - pkt_dur_us;
                        let pts_us = match cursor_pts_us {
                            Some(cur) if (wall_start_us - cur).abs() < 150_000 => cur,
                            _ => wall_start_us,
                        };
                        cursor_pts_us = Some(pts_us + pkt_dur_us);

                        if audible {
                            if !coalesce_buf.is_empty() && (pts_us - coalesce_end_pts).abs() > 5_000
                            {
                                flush_coalesced(&mut coalesce_buf, coalesce_start_pts);
                            }
                            if coalesce_buf.is_empty() {
                                coalesce_start_pts = pts_us;
                            }
                            coalesce_buf.extend_from_slice(&pkt_scratch);
                            coalesce_end_pts = pts_us + pkt_dur_us;
                            if coalesce_buf.len() >= COALESCE_SAMPLES {
                                flush_coalesced(&mut coalesce_buf, coalesce_start_pts);
                                pushed_any = true;
                            }
                        } else {
                            flush_coalesced(&mut coalesce_buf, coalesce_start_pts);
                        }
                    }
                }
                let _ = capture.ReleaseBuffer(num_frames);
            }

            if !pushed_any && last_trim.elapsed() >= Duration::from_secs(1) {
                if !coalesce_buf.is_empty() {
                    flush_coalesced(&mut coalesce_buf, coalesce_start_pts);
                } else {
                    buffer.trim_audio(track_id, epoch.elapsed().as_micros() as i64);
                }
                last_trim = Instant::now();
            }
        }

        flush_coalesced(&mut coalesce_buf, coalesce_start_pts);
        let _ = client.Stop();
        Ok(())
    }

    pub fn run_process_loopback_thread(
        pid: u32,
        exclude: bool,
        track_id: String,
        buffer: ReplayBuffer,
        epoch: Instant,
        stop: Arc<AtomicBool>,
        stop_event: Option<Arc<WinEvent>>,
    ) {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let wfx = WAVEFORMATEX {
                wFormatTag: WAVE_FORMAT_IEEE_FLOAT,
                nChannels: 2,
                nSamplesPerSec: AUDIO_SAMPLE_RATE,
                nAvgBytesPerSec: AUDIO_SAMPLE_RATE * 2 * 4,
                nBlockAlign: 8,
                wBitsPerSample: 32,
                cbSize: 0,
            };

            let client = match activate_process_loopback(pid, exclude) {
                Ok(c) => c,
                Err(e) => {
                    warn!(
                        "process loopback ({}) activation failed for pid {pid} ({track_id}): {e}",
                        if exclude { "exclude" } else { "include" }
                    );
                    return;
                }
            };

            // WASAPI loopback uses timer-driven polling (Microsoft's audio engine does not reliably
            // signal EVENTCALLBACK for loopback streams); use a 200ms buffer with 30ms polling.
            if let Err(e) = client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_LOOPBACK,
                2_000_000,
                0,
                &wfx,
                None,
            ) {
                warn!("process loopback Initialize failed for pid {pid}: {e}");
                return;
            }

            info!(
                "started WASAPI process loopback ({}) for pid {pid} ({track_id})",
                if exclude { "exclude" } else { "include" }
            );
            let _ = run_capture_loop(
                client,
                None,
                AUDIO_SAMPLE_RATE,
                2,
                true,
                32,
                &track_id,
                buffer,
                epoch,
                stop,
                stop_event,
                None,
                None,
            );
        }
    }

    pub fn run_device_capture_thread(
        is_mic: bool,
        device_id: Option<String>,
        track_id: String,
        buffer: ReplayBuffer,
        epoch: Instant,
        stop: Arc<AtomicBool>,
        stop_event: Option<Arc<WinEvent>>,
        mute_flag: Option<Arc<AtomicBool>>,
        mic_proc: Option<MicProcessing>,
    ) {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let mut logged_failure = false;

            // Automatically recover if the headset/DAC disconnects, monitor sleeps, or Windows swaps default endpoint
            while !stop.load(Ordering::Relaxed) {
                let mut init_and_run = || -> Result<()> {
                    let device = open_device_by_id_or_default(is_mic, device_id.as_deref())?;
                    let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
                    let mix_fmt = client.GetMixFormat()?;
                    let (rate, channels, is_float, bits) = inspect_wave_format(mix_fmt);

                    // Event-driven capture is supported for microphones (eCapture), whereas render
                    // loopback (AUDCLNT_STREAMFLAGS_LOOPBACK) can return S_OK with EVENTCALLBACK
                    // without ever signaling the event on Windows 10/11 — use 200ms buffer + 30ms poll.
                    let mut audio_event = if is_mic { WinEvent::new_auto() } else { None };
                    let mut event_driven = false;
                    let init_client: Result<IAudioClient> = if is_mic {
                        if let Some(ref aev) = audio_event {
                            if client
                                .Initialize(
                                    AUDCLNT_SHAREMODE_SHARED,
                                    AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
                                    1_000_000,
                                    0,
                                    mix_fmt,
                                    None,
                                )
                                .and_then(|()| client.SetEventHandle(aev.raw()))
                                .is_ok()
                            {
                                event_driven = true;
                                Ok(client)
                            } else {
                                audio_event = None;
                                let fallback: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
                                fallback.Initialize(
                                    AUDCLNT_SHAREMODE_SHARED,
                                    0,
                                    2_000_000,
                                    0,
                                    mix_fmt,
                                    None,
                                )?;
                                Ok(fallback)
                            }
                        } else {
                            client.Initialize(
                                AUDCLNT_SHAREMODE_SHARED,
                                0,
                                2_000_000,
                                0,
                                mix_fmt,
                                None,
                            )?;
                            Ok(client)
                        }
                    } else {
                        client.Initialize(
                            AUDCLNT_SHAREMODE_SHARED,
                            AUDCLNT_STREAMFLAGS_LOOPBACK,
                            2_000_000,
                            0,
                            mix_fmt,
                            None,
                        )?;
                        Ok(client)
                    };
                    CoTaskMemFree(Some(mix_fmt as *const _));
                    let client = init_client?;

                    info!(
                        "started WASAPI {} capture ({track_id}, {rate}Hz {channels}ch {bits}bit float={is_float}, event_driven={event_driven})",
                        if is_mic { "input" } else { "output loopback" }
                    );
                    logged_failure = false;
                    run_capture_loop(
                        client,
                        audio_event,
                        rate,
                        channels,
                        is_float,
                        bits,
                        &track_id,
                        buffer.clone(),
                        epoch,
                        stop.clone(),
                        stop_event.clone(),
                        mute_flag.clone(),
                        mic_proc,
                    )
                };

                match init_and_run() {
                    Ok(()) => break,
                    Err(e) => {
                        if stop.load(Ordering::Relaxed) {
                            break;
                        }
                        if !logged_failure {
                            warn!("WASAPI capture interrupted ({track_id}), will auto-reconnect: {e}");
                            logged_failure = true;
                        }
                        if let Some(ref sev) = stop_event {
                            sev.wait_timeout(1200);
                        } else {
                            for _ in 0..12 {
                                if stop.load(Ordering::Relaxed) {
                                    break;
                                }
                                std::thread::sleep(Duration::from_millis(100));
                            }
                        }
                    }
                }
            }
        }
    }
}

pub struct MultiTrackAudioHandle {
    stop: Arc<AtomicBool>,
    #[cfg(windows)]
    stop_event: Option<Arc<crate::win_sync::WinEvent>>,
    handles: Vec<std::thread::JoinHandle<()>>,
}

impl MultiTrackAudioHandle {
    pub fn stop(self) {
        self.stop.store(true, Ordering::Relaxed);
        #[cfg(windows)]
        if let Some(ref sev) = self.stop_event {
            sev.signal();
        }
        for h in self.handles {
            let _ = h.join();
        }
    }
}

/// Turns verbose Windows endpoint names like `"Headphones (3- A50 Game)"` or
/// `"Headset Earphone (2- A50 Voice)"` into crisp mixer labels (`"A50 Game"`, `"A50 Voice"`).
fn short_device_label(raw: &str) -> String {
    let trimmed = raw.trim();
    if let (Some(open), Some(close)) = (trimmed.find('('), trimmed.rfind(')')) {
        if close > open + 1 {
            let prefix = trimmed[..open].trim().to_lowercase();
            let generic_prefix = matches!(
                prefix.as_str(),
                "headphones"
                    | "headset earphone"
                    | "headset microphone"
                    | "speakers"
                    | "microphone"
                    | "line"
                    | "line in"
                    | "digital audio (s/pdif)"
            );
            if generic_prefix {
                let mut inner = trimmed[open + 1..close].trim();
                // Strip Windows numeric USB port prefixes like "2- " or "3- "
                if let Some(dash) = inner.find("- ") {
                    if inner[..dash].chars().all(|c| c.is_ascii_digit()) {
                        inner = inner[dash + 2..].trim();
                    }
                }
                if !inner.is_empty() {
                    return inner.to_string();
                }
            }
        }
    }
    trimmed.to_string()
}

pub fn start_multi_track_audio(
    settings: &AudioSettings,
    game_pid: Option<u32>,
    comms_pid: Option<u32>,
    excluded_pids: &[u32],
    buffer: ReplayBuffer,
    epoch: Instant,
    mic_muted: Arc<AtomicBool>,
) -> MultiTrackAudioHandle {
    let stop = Arc::new(AtomicBool::new(false));
    let mut handles = Vec::new();
    let mut specs = Vec::new();

    let device_names: HashMap<String, (String, AudioDeviceKind)> = list_audio_devices()
        .unwrap_or_default()
        .into_iter()
        .map(|d| (d.id, (d.name, d.kind)))
        .collect();

    // Determine whether to use Windows 11 Process Loopback for Game-Only or App Exclusion:
    // - If `game_audio_only` is enabled and a game is active -> INCLUDE(game_pid) only.
    // - Else if 2+ muted apps are running and a game is active -> INCLUDE(game_pid) so none leak in.
    // - Else if 1 muted app is running -> EXCLUDE(excluded_pid) directly on the primary output stream.
    let use_game_only = game_pid.is_some()
        && (settings.game_audio_only || excluded_pids.len() >= 2);
    let single_excluded_pid = if !use_game_only && excluded_pids.len() == 1 {
        Some(excluded_pids[0])
    } else {
        None
    };

    // Resolve output devices: multi-select `output_device_ids`, falling back to legacy single or Windows Default
    let outputs: Vec<Option<String>> = if !settings.output_device_ids.is_empty() {
        settings
            .output_device_ids
            .iter()
            .cloned()
            .map(Some)
            .collect()
    } else if settings.capture_game_track {
        vec![settings.output_device_id.clone()]
    } else {
        Vec::new()
    };

    // Resolve input (mic) devices: multi-select `input_device_ids`, falling back to legacy single or Windows Default
    let inputs: Vec<Option<String>> = if !settings.input_device_ids.is_empty() {
        settings
            .input_device_ids
            .iter()
            .cloned()
            .map(Some)
            .collect()
    } else if settings.capture_mic_track {
        vec![settings.mic_device_id.clone()]
    } else {
        Vec::new()
    };

    // Register TrackSpecs in ReplayBuffer before spawning threads
    let mut output_jobs: Vec<(String, Option<String>)> = Vec::new();
    let mut loopback_jobs: Vec<(String, u32, bool)> = Vec::new();

    if use_game_only {
        if let Some(gpid) = game_pid {
            let track_id = "game_only".to_string();
            specs.push(TrackSpec {
                id: track_id.clone(),
                label: "Game Audio".to_string(),
                kind: AudioTrackKind::Game,
                gain: settings.game_gain,
            });
            loopback_jobs.push((track_id, gpid, false));
        }
    } else if let Some(excl_pid) = single_excluded_pid {
        let track_id = "out_filtered".to_string();
        specs.push(TrackSpec {
            id: track_id.clone(),
            label: "Game / Desktop (Filtered)".to_string(),
            kind: AudioTrackKind::Game,
            gain: settings.game_gain,
        });
        loopback_jobs.push((track_id, excl_pid, true));
    } else {
        for (idx, dev_id) in outputs.into_iter().enumerate() {
            let track_id = format!("out_{idx}");
            let label = match dev_id
                .as_ref()
                .and_then(|id| device_names.get(id))
                .map(|(n, _)| short_device_label(n))
            {
                Some(name) => name,
                None => {
                    if idx == 0 {
                        "Game / Desktop Audio".to_string()
                    } else {
                        format!("Output {}", idx + 1)
                    }
                }
            };
            let lower_label = label.to_lowercase();
            let kind = if lower_label.contains("chat")
                || lower_label.contains("discord")
                || lower_label.contains("voice")
            {
                AudioTrackKind::Comms
            } else {
                AudioTrackKind::Game
            };
            let gain = dev_id
                .as_ref()
                .and_then(|id| settings.device_gains.get(id).copied())
                .unwrap_or(settings.game_gain);
            specs.push(TrackSpec {
                id: track_id.clone(),
                label,
                kind,
                gain,
            });
            output_jobs.push((track_id, dev_id));
        }
    }

    if settings.capture_comms_track {
        if let Some(pid) = comms_pid {
            let track_id = "discord".to_string();
            specs.push(TrackSpec {
                id: track_id.clone(),
                label: "Discord".to_string(),
                kind: AudioTrackKind::Comms,
                gain: settings.comms_gain,
            });
            loopback_jobs.push((track_id, pid, false));
        }
    }

    let mut input_jobs = Vec::new();
    for (idx, dev_id) in inputs.into_iter().enumerate() {
        let track_id = format!("mic_{idx}");
        let label = match dev_id
            .as_ref()
            .and_then(|id| device_names.get(id))
            .map(|(n, _)| short_device_label(n))
        {
            Some(name) => name,
            None => {
                if idx == 0 {
                    "Microphone".to_string()
                } else {
                    format!("Microphone {}", idx + 1)
                }
            }
        };
        let gain = dev_id
            .as_ref()
            .and_then(|id| settings.device_gains.get(id).copied())
            .unwrap_or(settings.mic_gain);
        specs.push(TrackSpec {
            id: track_id.clone(),
            label,
            kind: AudioTrackKind::Mic,
            gain,
        });
        input_jobs.push((track_id, dev_id));
    }

    buffer.set_tracks(specs);

    #[cfg(windows)]
    let stop_event = crate::win_sync::WinEvent::new_manual().map(Arc::new);

    #[cfg(windows)]
    {
        for (track_id, dev_id) in output_jobs {
            let b = buffer.clone();
            let s = stop.clone();
            let sev = stop_event.clone();
            handles.push(std::thread::spawn(move || {
                win_audio::run_device_capture_thread(
                    false, dev_id, track_id, b, epoch, s, sev, None, None,
                );
            }));
        }

        for (track_id, pid, exclude) in loopback_jobs {
            let b = buffer.clone();
            let s = stop.clone();
            let sev = stop_event.clone();
            handles.push(std::thread::spawn(move || {
                win_audio::run_process_loopback_thread(pid, exclude, track_id, b, epoch, s, sev);
            }));
        }

        let mic_proc = if settings.mic_noise_gate || !settings.mic_push_to_talk_key.trim().is_empty()
        {
            let db = settings.mic_noise_gate_db.clamp(-60.0, -15.0);
            Some(MicProcessing {
                noise_gate: settings.mic_noise_gate,
                gate_threshold: 10f32.powf(db / 20.0),
                ptt_vk: parse_ptt_vk(&settings.mic_push_to_talk_key),
            })
        } else {
            None
        };

        for (track_id, dev_id) in input_jobs {
            let b = buffer.clone();
            let s = stop.clone();
            let sev = stop_event.clone();
            let m = mic_muted.clone();
            handles.push(std::thread::spawn(move || {
                win_audio::run_device_capture_thread(
                    true, dev_id, track_id, b, epoch, s, sev, Some(m), mic_proc,
                );
            }));
        }
    }

    MultiTrackAudioHandle {
        stop,
        #[cfg(windows)]
        stop_event,
        handles,
    }
}
