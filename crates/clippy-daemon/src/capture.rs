use crate::buffer::ReplayBuffer;
use crate::encoder::{mf_hardware::MfHardwareEncoder, EncoderConfig, VideoEncoder};
#[cfg(windows)]
use crate::hdr::win_hdr::{detect_monitor_hdr, HdrToneMapper};
use anyhow::{anyhow, Result};
use clippy_core::config::{CaptureSettings, Codec, Resolution};
use crossbeam_channel::{bounded, Receiver, Sender};
use parking_lot::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tracing::{info, warn};

pub struct CapturedFrameRgba {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

#[derive(Default)]
pub struct CaptureTelemetry {
    pub dropped_frames: AtomicU64,
    pub encoder_avg_us: AtomicU64,
    pub needs_restart: AtomicBool,
    pub warning: Mutex<Option<String>>,
}

pub struct CaptureSessionHandle {
    pub encoder_name: String,
    pub actual_codec: Codec,
    pub hdr_active: bool,
    pub output_width: u32,
    pub output_height: u32,
    pub telemetry: Arc<CaptureTelemetry>,
    stop: Arc<AtomicBool>,
    frame_wake_tx: Sender<()>,
    screenshot_req_tx: Sender<Sender<Result<CapturedFrameRgba>>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl CaptureSessionHandle {
    pub fn grab_screenshot(&self) -> Result<CapturedFrameRgba> {
        let (reply_tx, reply_rx) = bounded(1);
        self.screenshot_req_tx
            .try_send(reply_tx)
            .map_err(|_| anyhow!("capture thread busy or not accepting screenshot requests"))?;
        let _ = self.frame_wake_tx.try_send(());
        reply_rx
            .recv_timeout(Duration::from_secs(2))
            .map_err(|_| anyhow!("timed out capturing screenshot frame"))?
    }

    pub fn needs_restart(&self) -> bool {
        self.telemetry.needs_restart.load(Ordering::Relaxed)
    }

    pub fn stop(mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = self.frame_wake_tx.try_send(());
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

#[cfg(windows)]
fn create_video_processor(
    video_device: &windows::Win32::Graphics::Direct3D11::ID3D11VideoDevice,
    video_context: &windows::Win32::Graphics::Direct3D11::ID3D11VideoContext,
    nv12_tex: &windows::Win32::Graphics::Direct3D11::ID3D11Texture2D,
    src_w: u32,
    src_h: u32,
    out_w: u32,
    out_h: u32,
) -> Result<(
    windows::Win32::Graphics::Direct3D11::ID3D11VideoProcessorEnumerator,
    windows::Win32::Graphics::Direct3D11::ID3D11VideoProcessor,
    windows::Win32::Graphics::Direct3D11::ID3D11VideoProcessorOutputView,
)> {
    use windows::Win32::Graphics::Direct3D11::{
        ID3D11VideoProcessorOutputView, D3D11_TEX2D_VPOV, D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
        D3D11_VIDEO_PROCESSOR_COLOR_SPACE, D3D11_VIDEO_PROCESSOR_CONTENT_DESC,
        D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC, D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0,
        D3D11_VIDEO_USAGE_PLAYBACK_NORMAL, D3D11_VPOV_DIMENSION_TEXTURE2D,
    };

    unsafe {
        let vp_desc = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
            InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            InputWidth: src_w.max(2),
            InputHeight: src_h.max(2),
            OutputWidth: out_w.max(2),
            OutputHeight: out_h.max(2),
            Usage: D3D11_VIDEO_USAGE_PLAYBACK_NORMAL,
            ..Default::default()
        };
        let vp_enum = video_device.CreateVideoProcessorEnumerator(&vp_desc)?;
        let vp = video_device.CreateVideoProcessor(&vp_enum, 0)?;

        // Match the Media Foundation encoder's BT.709 colorimetry explicitly so colors never shift:
        // Input: full-range sRGB (RGB_Range=0, Nominal_Range=2 [0..255])
        // Output: limited-range BT.709 YCbCr (YCbCr_Matrix=1 [BT.709], Nominal_Range=1 [16..235])
        let in_cs = D3D11_VIDEO_PROCESSOR_COLOR_SPACE {
            _bitfield: 2 << 4,
        };
        let out_cs = D3D11_VIDEO_PROCESSOR_COLOR_SPACE {
            _bitfield: (1 << 2) | (1 << 4),
        };
        video_context.VideoProcessorSetStreamColorSpace(&vp, 0, &in_cs);
        video_context.VideoProcessorSetOutputColorSpace(&vp, &out_cs);

        let out_view_desc = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
            ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 {
                Texture2D: D3D11_TEX2D_VPOV { MipSlice: 0 },
            },
        };
        let mut out_view_opt: Option<ID3D11VideoProcessorOutputView> = None;
        video_device.CreateVideoProcessorOutputView(
            nv12_tex,
            &vp_enum,
            &out_view_desc,
            Some(&mut out_view_opt),
        )?;
        let out_view = out_view_opt
            .ok_or_else(|| anyhow!("CreateVideoProcessorOutputView returned None"))?;
        Ok((vp_enum, vp, out_view))
    }
}

#[cfg(windows)]
fn resolve_monitor_handle(
    display_id: Option<&str>,
) -> windows::Win32::Graphics::Gdi::HMONITOR {
    use windows::Win32::Foundation::{BOOL, LPARAM, POINT, RECT};
    use windows::Win32::Graphics::Gdi::{
        EnumDisplayMonitors, GetMonitorInfoW, MonitorFromPoint, HDC, HMONITOR, MONITORINFOEXW,
        MONITOR_DEFAULTTOPRIMARY,
    };

    if let Some(target_id) = display_id.filter(|s| !s.is_empty()) {
        struct SearchCtx<'a> {
            target: &'a str,
            found: Option<HMONITOR>,
        }
        unsafe extern "system" fn cb(
            hmon: HMONITOR,
            _hdc: HDC,
            _rect: *mut RECT,
            lparam: LPARAM,
        ) -> BOOL {
            let ctx = &mut *(lparam.0 as *mut SearchCtx<'_>);
            let mut info = MONITORINFOEXW::default();
            info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
            if GetMonitorInfoW(hmon, &mut info.monitorInfo as *mut _).as_bool() {
                let nul = info
                    .szDevice
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(info.szDevice.len());
                let dev = String::from_utf16_lossy(&info.szDevice[..nul]);
                if dev.eq_ignore_ascii_case(ctx.target) {
                    ctx.found = Some(hmon);
                    return BOOL(0);
                }
            }
            BOOL(1)
        }
        let mut ctx = SearchCtx {
            target: target_id,
            found: None,
        };
        unsafe {
            let _ = EnumDisplayMonitors(
                HDC::default(),
                None,
                Some(cb),
                LPARAM(&mut ctx as *mut _ as isize),
            );
        }
        if let Some(hmon) = ctx.found {
            return hmon;
        }
    }

    unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WgcTarget {
    Window(isize),
    Monitor(isize),
}

#[cfg(windows)]
pub fn monitor_handle_for_window(raw_hwnd: isize) -> isize {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Gdi::{
        MonitorFromRect, MonitorFromWindow, MONITOR_DEFAULTTOPRIMARY,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowPlacement, IsIconic, WINDOWPLACEMENT,
    };
    unsafe {
        let hwnd = HWND(raw_hwnd as *mut _);
        if IsIconic(hwnd).as_bool() {
            let mut wp = WINDOWPLACEMENT {
                length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
                ..Default::default()
            };
            if GetWindowPlacement(hwnd, &mut wp).is_ok() {
                return MonitorFromRect(&wp.rcNormalPosition, MONITOR_DEFAULTTOPRIMARY).0 as isize;
            }
        }
        MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY).0 as isize
    }
}

#[cfg(not(windows))]
pub fn monitor_handle_for_window(_raw_hwnd: isize) -> isize {
    0
}

#[cfg(windows)]
pub fn monitor_handle_for_display(display_id: Option<&str>) -> isize {
    resolve_monitor_handle(display_id).0 as isize
}

#[cfg(not(windows))]
pub fn monitor_handle_for_display(_display_id: Option<&str>) -> isize {
    0
}

#[cfg(windows)]
pub fn start_wgc_capture(
    target: WgcTarget,
    settings: CaptureSettings,
    buffer: ReplayBuffer,
    epoch: Instant,
    paused: Arc<AtomicBool>,
) -> Result<CaptureSessionHandle> {
    use windows::core::{IInspectable, Interface};
    use windows::Foundation::{TimeSpan, TypedEventHandler};
    use windows::Graphics::Capture::{Direct3D11CaptureFramePool, GraphicsCaptureItem};
    use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
    use windows::Graphics::DirectX::DirectXPixelFormat;
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::Graphics::Direct3D::{
        D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1,
    };
    use windows::Win32::Graphics::Direct3D11::{
        D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D, ID3D11VideoContext,
        ID3D11VideoDevice, ID3D11VideoProcessor, ID3D11VideoProcessorEnumerator,
        ID3D11VideoProcessorInputView, ID3D11VideoProcessorOutputView,
        D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
        D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_SDK_VERSION, D3D11_TEX2D_VPIV,
        D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT, D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC,
        D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0, D3D11_VIDEO_PROCESSOR_STREAM,
        D3D11_VPIV_DIMENSION_TEXTURE2D,
    };
    use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_NV12, DXGI_SAMPLE_DESC};
    use windows::Win32::Graphics::Dxgi::IDXGIDevice;
    use windows::Win32::System::WinRT::Direct3D11::{
        CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess,
    };
    use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
    use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};

    let (ready_tx, ready_rx) =
        crossbeam_channel::bounded::<Result<(String, Codec, bool, u32, u32)>>(1);
    let (screenshot_req_tx, screenshot_req_rx): (
        Sender<Sender<Result<CapturedFrameRgba>>>,
        Receiver<Sender<Result<CapturedFrameRgba>>>,
    ) = bounded(4);
    let telemetry = Arc::new(CaptureTelemetry::default());
    let telemetry_clone = telemetry.clone();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_clone = stop.clone();
    let (frame_wake_tx, frame_wake_rx) = bounded::<()>(1);
    let frame_wake_tx_handle = frame_wake_tx.clone();

    let thread = std::thread::spawn(move || {
        let init_res = (|| -> Result<(
            ID3D11Device,
            ID3D11DeviceContext,
            IDirect3DDevice,
            Direct3D11CaptureFramePool,
            windows::Graphics::Capture::GraphicsCaptureSession,
            GraphicsCaptureItem,
            ID3D11VideoDevice,
            ID3D11VideoContext,
            ID3D11VideoProcessorEnumerator,
            ID3D11VideoProcessor,
            ID3D11Texture2D,
            ID3D11VideoProcessorOutputView,
            MfHardwareEncoder,
            Option<HdrToneMapper>,
            DirectXPixelFormat,
            windows::Win32::Graphics::Gdi::HMONITOR,
            bool,
            i32,
            i32,
            u32,
            u32,
        )> {
            unsafe {
                let _ = RoInitialize(RO_INIT_MULTITHREADED);

                let levels = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0];
                let mut device_opt: Option<ID3D11Device> = None;
                let mut context_opt: Option<ID3D11DeviceContext> = None;
                D3D11CreateDevice(
                    None,
                    D3D_DRIVER_TYPE_HARDWARE,
                    None,
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
                    Some(&levels),
                    D3D11_SDK_VERSION,
                    Some(&mut device_opt),
                    None,
                    Some(&mut context_opt),
                )?;
                let device = device_opt.ok_or_else(|| anyhow!("D3D11CreateDevice returned None"))?;
                let context =
                    context_opt.ok_or_else(|| anyhow!("D3D11CreateDevice context None"))?;

                if let Ok(mt) =
                    device.cast::<windows::Win32::Graphics::Direct3D11::ID3D11Multithread>()
                {
                    let _ = mt.SetMultithreadProtected(true);
                }

                let dxgi_device: IDXGIDevice = device.cast()?;
                let inspectable: IInspectable =
                    CreateDirect3D11DeviceFromDXGIDevice(&dxgi_device)?;
                let winrt_device: IDirect3DDevice = inspectable.cast()?;

                let interop = windows::core::factory::<
                    GraphicsCaptureItem,
                    IGraphicsCaptureItemInterop,
                >()?;
                let (item, target_hmon): (GraphicsCaptureItem, windows::Win32::Graphics::Gdi::HMONITOR) =
                    match target {
                        WgcTarget::Window(raw_hwnd) => {
                            let hwnd = HWND(raw_hwnd as *mut _);
                            let hmon = windows::Win32::Graphics::Gdi::MonitorFromWindow(
                                hwnd,
                                windows::Win32::Graphics::Gdi::MONITOR_DEFAULTTOPRIMARY,
                            );
                            (interop.CreateForWindow(hwnd)?, hmon)
                        }
                        WgcTarget::Monitor(raw_hmon) => {
                            let hmon = if raw_hmon != 0 {
                                windows::Win32::Graphics::Gdi::HMONITOR(raw_hmon as *mut _)
                            } else {
                                resolve_monitor_handle(settings.display_id.as_deref())
                            };
                            (interop.CreateForMonitor(hmon)?, hmon)
                        }
                    };

                // Detect real Windows 11 DXGI HDR state for this monitor
                let hdr_info = detect_monitor_hdr(&device, target_hmon);
                let tone_mapper = if hdr_info.is_hdr && settings.hdr_tone_mapping {
                    match HdrToneMapper::new(&device, hdr_info) {
                        Ok(tm) => Some(tm),
                        Err(e) => {
                            warn!("HDR tone-mapper init failed (falling back to SDR capture): {e}");
                            None
                        }
                    }
                } else {
                    None
                };
                let pixel_format = if tone_mapper.is_some() {
                    DirectXPixelFormat::R16G16B16A16Float
                } else {
                    DirectXPixelFormat::B8G8R8A8UIntNormalized
                };

                let src_size = item.Size()?;
                let src_w = (src_size.Width.max(2) as u32) & !1;
                let src_h = (src_size.Height.max(2) as u32) & !1;

                let (out_w, out_h) = match settings.resolution.dimensions() {
                    Some((w, h)) => (w & !1, h & !1),
                    None => (src_w, src_h),
                };

                let frame_pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
                    &winrt_device,
                    pixel_format,
                    3,
                    src_size,
                )?;
                let wake_tx = frame_wake_tx.clone();
                let _ = frame_pool.FrameArrived(&TypedEventHandler::new(move |_, _| {
                    let _ = wake_tx.try_send(());
                    Ok(())
                }));
                let session = frame_pool.CreateCaptureSession(&item)?;
                let _ = session.SetIsBorderRequired(false);
                let _ = session.SetIsCursorCaptureEnabled(settings.capture_cursor);
                // Cap WGC compositor copies near target capture FPS (Win11 22H2+, best-effort)
                let min_update_100ns = (10_000_000i64 / settings.fps.max(1) as i64) * 85 / 100;
                let _ = session.SetMinUpdateInterval(TimeSpan {
                    Duration: min_update_100ns.max(10_000),
                });

                let video_device: ID3D11VideoDevice = device.cast()?;
                let video_context: ID3D11VideoContext = context.cast()?;

                let nv12_desc = D3D11_TEXTURE2D_DESC {
                    Width: out_w,
                    Height: out_h,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_NV12,
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
                    CPUAccessFlags: 0,
                    MiscFlags: 0,
                };
                let mut nv12_tex_opt: Option<ID3D11Texture2D> = None;
                device.CreateTexture2D(&nv12_desc, None, Some(&mut nv12_tex_opt))?;
                let nv12_tex =
                    nv12_tex_opt.ok_or_else(|| anyhow!("CreateTexture2D NV12 failed"))?;

                let (vp_enum, vp, out_view) = create_video_processor(
                    &video_device,
                    &video_context,
                    &nv12_tex,
                    src_w,
                    src_h,
                    out_w,
                    out_h,
                )?;

                let encoder = MfHardwareEncoder::new(
                    &device,
                    &EncoderConfig {
                        width: out_w,
                        height: out_h,
                        fps: settings.fps,
                        bitrate_kbps: settings.bitrate_kbps,
                        codec: settings.codec,
                    },
                )?;

                session.StartCapture()?;

                info!(
                    "WGC capture active: {}x{} -> {}x{} @ {}fps ({}, hdr_tonemap={})",
                    src_w,
                    src_h,
                    out_w,
                    out_h,
                    settings.fps,
                    encoder.name(),
                    tone_mapper.is_some()
                );

                Ok((
                    device,
                    context,
                    winrt_device,
                    frame_pool,
                    session,
                    item,
                    video_device,
                    video_context,
                    vp_enum,
                    vp,
                    nv12_tex,
                    out_view,
                    encoder,
                    tone_mapper,
                    pixel_format,
                    target_hmon,
                    hdr_info.is_hdr,
                    src_size.Width,
                    src_size.Height,
                    out_w,
                    out_h,
                ))
            }
        })();

        let (
            device,
            context,
            winrt_device,
            frame_pool,
            session,
            _item,
            video_device,
            video_context,
            mut vp_enum,
            mut vp,
            nv12_tex,
            mut out_view,
            mut encoder,
            mut tone_mapper,
            pixel_format,
            target_hmon,
            initial_hdr,
            mut pool_w,
            mut pool_h,
            out_w,
            out_h,
        ) = match init_res {
            Ok(tuple) => {
                if stop_clone.load(Ordering::Relaxed)
                    || ready_tx
                        .send(Ok((
                            tuple.12.name().to_string(),
                            tuple.12.codec(),
                            tuple.13.is_some(),
                            tuple.19,
                            tuple.20,
                        )))
                        .is_err()
                {
                    let _ = tuple.4.Close();
                    let _ = tuple.3.Close();
                    return;
                }
                tuple
            }
            Err(e) => {
                let _ = ready_tx.send(Err(e));
                return;
            }
        };

        let session_started = Instant::now();
        let frame_interval = Duration::from_secs_f64(1.0 / settings.fps.max(1) as f64);
        let duration_100ns = (10_000_000i64) / (settings.fps.max(1) as i64);
        // Owned GPU copy of the latest captured frame so closing the WGC frame never exposes a pooled surface race
        let mut owned_copy_tex: Option<(ID3D11Texture2D, u32, u32, u32)> = None;
        let mut last_tex: Option<(ID3D11Texture2D, i32, i32)> = None;
        let mut wgc_time_anchor: Option<(i64, i64)> = None; // (first_sys_rel_100ns, epoch_100ns_at_first)
        let mut last_frame_pts_100ns: Option<i64> = None;
        let mut ever_received_frame = false;
        let mut consecutive_errors = 0u32;
        let mut last_hdr_check = Instant::now();
        let mut next_tick = Instant::now();

        while !stop_clone.load(Ordering::Relaxed) {
            let mut resized_this_tick = false;
            let mut latest_arrived_pts_100ns: Option<i64> = None;

            while let Ok(frame) = frame_pool.TryGetNextFrame() {
                ever_received_frame = true;
                if let Ok(content_size) = frame.ContentSize() {
                    if content_size.Width >= 64
                        && content_size.Height >= 64
                        && (content_size.Width != pool_w || content_size.Height != pool_h)
                    {
                        let old_area = (pool_w as i64) * (pool_h as i64);
                        let new_area = (content_size.Width as i64) * (content_size.Height as i64);

                        // If configured for Native resolution and the window changed size (e.g. windowed -> fullscreen),
                        // ask the daemon to cleanly recreate the encoder at the new native dimensions.
                        if settings.resolution == Resolution::Native
                            && ((content_size.Width as u32 & !1) != out_w
                                || (content_size.Height as u32 & !1) != out_h)
                        {
                            info!(
                                "Native capture window resized {}x{} -> {}x{}, triggering encoder re-init",
                                out_w, out_h, content_size.Width, content_size.Height
                            );
                            let _ = frame.Close();
                            telemetry_clone.needs_restart.store(true, Ordering::Relaxed);
                            break;
                        }

                        info!(
                            "WGC window resized {}x{} -> {}x{}, recreating frame pool & scaler",
                            pool_w, pool_h, content_size.Width, content_size.Height
                        );

                        if frame_pool
                            .Recreate(
                                &winrt_device,
                                pixel_format,
                                3,
                                content_size,
                            )
                            .is_ok()
                        {
                            if let Ok((new_enum, new_vp, new_out)) = create_video_processor(
                                &video_device,
                                &video_context,
                                &nv12_tex,
                                content_size.Width as u32,
                                content_size.Height as u32,
                                out_w,
                                out_h,
                            ) {
                                vp_enum = new_enum;
                                vp = new_vp;
                                out_view = new_out;
                                pool_w = content_size.Width;
                                pool_h = content_size.Height;
                                owned_copy_tex = None;
                                last_tex = None;
                                resized_this_tick = true;

                                if session_started.elapsed() < Duration::from_secs(12)
                                    && new_area > old_area * 12 / 10
                                {
                                    buffer.clear_video_only();
                                }
                            }
                        }
                        let _ = frame.Close();
                        continue;
                    }

                    if !resized_this_tick {
                        // Anchor WGC's high-precision SystemRelativeTime to our daemon epoch
                        if let Ok(sys_ts) = frame.SystemRelativeTime() {
                            let epoch_now = (epoch.elapsed().as_nanos() / 100) as i64;
                            let (base_sys, base_epoch) =
                                *wgc_time_anchor.get_or_insert((sys_ts.Duration, epoch_now));
                            let mapped = base_epoch + (sys_ts.Duration - base_sys);
                            if (mapped - epoch_now).abs() < 5_000_000 {
                                latest_arrived_pts_100ns = Some(mapped);
                            } else {
                                wgc_time_anchor = Some((sys_ts.Duration, epoch_now));
                                latest_arrived_pts_100ns = Some(epoch_now);
                            }
                        }

                        if let Ok(surface) = frame.Surface() {
                            if let Ok(access) = surface.cast::<IDirect3DDxgiInterfaceAccess>() {
                                if let Ok(tex) = unsafe { access.GetInterface::<ID3D11Texture2D>() }
                                {
                                    unsafe {
                                        let mut sdesc = D3D11_TEXTURE2D_DESC::default();
                                        tex.GetDesc(&mut sdesc);
                                        let fmt_u32 = sdesc.Format.0 as u32;
                                        let need_alloc = match &owned_copy_tex {
                                            Some((_, w, h, f)) => {
                                                *w != sdesc.Width || *h != sdesc.Height || *f != fmt_u32
                                            }
                                            None => true,
                                        };
                                        if need_alloc {
                                            let copy_desc = D3D11_TEXTURE2D_DESC {
                                                Width: sdesc.Width,
                                                Height: sdesc.Height,
                                                MipLevels: 1,
                                                ArraySize: 1,
                                                Format: sdesc.Format,
                                                SampleDesc: DXGI_SAMPLE_DESC {
                                                    Count: 1,
                                                    Quality: 0,
                                                },
                                                Usage: D3D11_USAGE_DEFAULT,
                                                BindFlags: (D3D11_BIND_SHADER_RESOURCE.0
                                                    | D3D11_BIND_RENDER_TARGET.0)
                                                    as u32,
                                                CPUAccessFlags: 0,
                                                MiscFlags: 0,
                                            };
                                            let mut cp_opt: Option<ID3D11Texture2D> = None;
                                            if device
                                                .CreateTexture2D(&copy_desc, None, Some(&mut cp_opt))
                                                .is_ok()
                                            {
                                                if let Some(cp) = cp_opt {
                                                    owned_copy_tex =
                                                        Some((cp, sdesc.Width, sdesc.Height, fmt_u32));
                                                }
                                            }
                                        }
                                        if let Some((ref cp_tex, _, _, _)) = owned_copy_tex {
                                            context.CopyResource(cp_tex, &tex);
                                            last_tex = Some((
                                                cp_tex.clone(),
                                                content_size.Width,
                                                content_size.Height,
                                            ));
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                let _ = frame.Close();
            }

            if telemetry_clone.needs_restart.load(Ordering::Relaxed) {
                break;
            }

            // Detect sustained zero-frame arrival on a Window target (e.g. exclusive fullscreen without FSO)
            if !ever_received_frame
                && matches!(target, WgcTarget::Window(_))
                && session_started.elapsed() >= Duration::from_secs(6)
            {
                let mut w = telemetry_clone.warning.lock();
                if w.is_none() {
                    *w = Some(
                        "No frames received from this game window. Switch to Full Screen capture or Borderless Windowed."
                            .to_string(),
                    );
                }
            } else if ever_received_frame {
                let mut w = telemetry_clone.warning.lock();
                if w.is_some() {
                    *w = None;
                }
            }

            // Detect mid-session HDR / Auto HDR toggles every 4s
            if settings.hdr_tone_mapping && last_hdr_check.elapsed() >= Duration::from_secs(4) {
                last_hdr_check = Instant::now();
                let cur_hdr = detect_monitor_hdr(&device, target_hmon).is_hdr;
                if cur_hdr != initial_hdr {
                    info!(
                        "display HDR state changed ({} -> {}), triggering capture restart",
                        initial_hdr, cur_hdr
                    );
                    telemetry_clone.needs_restart.store(true, Ordering::Relaxed);
                    break;
                }
            }

            if paused.load(Ordering::Relaxed) || resized_this_tick || last_tex.is_none() {
                while let Ok(reply_tx) = screenshot_req_rx.try_recv() {
                    let _ = reply_tx.send(Err(anyhow!(
                        "capture is paused or no frame is ready yet"
                    )));
                }
            }

            let now_tick = Instant::now();
            let due_for_encode = now_tick >= next_tick;
            if !paused.load(Ordering::Relaxed)
                && !resized_this_tick
                && (due_for_encode || !screenshot_req_rx.is_empty())
            {
                if let Some((raw_tex, cw, ch)) = &last_tex {
                    // When capturing an HDR display (FP16 scRGB), run GPU HLSL tone-mapping into BGRA8 first
                    let src_tex: ID3D11Texture2D = if let Some(ref mut tm) = tone_mapper {
                        let mut rdesc = D3D11_TEXTURE2D_DESC::default();
                        unsafe { raw_tex.GetDesc(&mut rdesc) };
                        match tm.tone_map(&device, &context, raw_tex, rdesc.Width, rdesc.Height) {
                            Ok(mapped) => mapped.clone(),
                            Err(e) => {
                                warn!("HDR tone-map frame error: {e}");
                                raw_tex.clone()
                            }
                        }
                    } else {
                        raw_tex.clone()
                    };
                    let src_tex = &src_tex;

                    // Handle any on-demand screenshot grab cleanly via a temporary CPU-read staging texture
                    while let Ok(reply_tx) = screenshot_req_rx.try_recv() {
                        let shot_res = unsafe {
                            use windows::Win32::Graphics::Direct3D11::{
                                D3D11_BOX, D3D11_CPU_ACCESS_READ, D3D11_MAPPED_SUBRESOURCE,
                                D3D11_MAP_READ, D3D11_USAGE_STAGING,
                            };
                            let mut sdesc = D3D11_TEXTURE2D_DESC::default();
                            src_tex.GetDesc(&mut sdesc);
                            let sw = (*cw).min(sdesc.Width as i32).max(2) as u32;
                            let sh = (*ch).min(sdesc.Height as i32).max(2) as u32;
                            let staging_desc = D3D11_TEXTURE2D_DESC {
                                Width: sw,
                                Height: sh,
                                MipLevels: 1,
                                ArraySize: 1,
                                Format: sdesc.Format,
                                SampleDesc: DXGI_SAMPLE_DESC {
                                    Count: 1,
                                    Quality: 0,
                                },
                                Usage: D3D11_USAGE_STAGING,
                                BindFlags: 0,
                                CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                                MiscFlags: 0,
                            };
                            let mut st_opt: Option<ID3D11Texture2D> = None;
                            device
                                .CreateTexture2D(&staging_desc, None, Some(&mut st_opt))
                                .map_err(|e| anyhow!("CreateTexture2D staging failed: {e}"))
                                .and_then(|()| {
                                    let st = st_opt
                                        .ok_or_else(|| anyhow!("staging texture was None"))?;
                                    let src_box = D3D11_BOX {
                                        left: 0,
                                        top: 0,
                                        front: 0,
                                        right: sw,
                                        bottom: sh,
                                        back: 1,
                                    };
                                    context.CopySubresourceRegion(
                                        &st,
                                        0,
                                        0,
                                        0,
                                        0,
                                        src_tex,
                                        0,
                                        Some(&src_box),
                                    );
                                    let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
                                    context
                                        .Map(&st, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                                        .map_err(|e| anyhow!("Map staging failed: {e}"))?;
                                    let row_bytes = (sw as usize) * 4;
                                    let pitch = mapped.RowPitch as usize;
                                    let mut bgra = Vec::with_capacity(row_bytes * sh as usize);
                                    let base = mapped.pData as *const u8;
                                    for row in 0..(sh as usize) {
                                        let slice = std::slice::from_raw_parts(
                                            base.add(row * pitch),
                                            row_bytes,
                                        );
                                        bgra.extend_from_slice(slice);
                                    }
                                    context.Unmap(&st, 0);
                                    Ok(CapturedFrameRgba {
                                        width: sw,
                                        height: sh,
                                        bgra,
                                    })
                                })
                        };
                        let _ = reply_tx.send(shot_res);
                    }

                    if !due_for_encode {
                        continue;
                    }

                    unsafe {
                        let in_view_desc = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
                            FourCC: 0,
                            ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
                            Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0 {
                                Texture2D: D3D11_TEX2D_VPIV {
                                    MipSlice: 0,
                                    ArraySlice: 0,
                                },
                            },
                        };
                        let mut in_view_opt: Option<ID3D11VideoProcessorInputView> = None;
                        if video_device
                            .CreateVideoProcessorInputView(
                                src_tex,
                                &vp_enum,
                                &in_view_desc,
                                Some(&mut in_view_opt),
                            )
                            .is_ok()
                        {
                            if let Some(in_view) = in_view_opt {
                                let mut desc = D3D11_TEXTURE2D_DESC::default();
                                src_tex.GetDesc(&mut desc);
                                let actual_w = (*cw).min(desc.Width as i32).max(2);
                                let actual_h = (*ch).min(desc.Height as i32).max(2);

                                let src_rect = RECT {
                                    left: 0,
                                    top: 0,
                                    right: actual_w,
                                    bottom: actual_h,
                                };
                                let dst_rect = RECT {
                                    left: 0,
                                    top: 0,
                                    right: out_w as i32,
                                    bottom: out_h as i32,
                                };
                                video_context.VideoProcessorSetStreamSourceRect(
                                    &vp,
                                    0,
                                    true,
                                    Some(&src_rect),
                                );
                                video_context.VideoProcessorSetStreamDestRect(
                                    &vp,
                                    0,
                                    true,
                                    Some(&dst_rect),
                                );
                                video_context.VideoProcessorSetOutputTargetRect(
                                    &vp,
                                    true,
                                    Some(&dst_rect),
                                );

                                let [mut stream] = [D3D11_VIDEO_PROCESSOR_STREAM {
                                    Enable: true.into(),
                                    pInputSurface: std::mem::ManuallyDrop::new(Some(in_view)),
                                    ..Default::default()
                                }];

                                let blt_res = video_context.VideoProcessorBlt(
                                    &vp,
                                    &out_view,
                                    0,
                                    std::slice::from_ref(&stream),
                                );
                                std::mem::ManuallyDrop::drop(&mut stream.pInputSurface);

                                if blt_res.is_ok() {
                                    context.Flush();
                                    let wall_100ns = (epoch.elapsed().as_nanos() / 100) as i64;
                                    let candidate_pts = latest_arrived_pts_100ns.unwrap_or(wall_100ns);
                                    let pts_100ns = match last_frame_pts_100ns {
                                        Some(prev) => candidate_pts.max(prev + 1_000),
                                        None => candidate_pts,
                                    };
                                    last_frame_pts_100ns = Some(pts_100ns);

                                    let enc_start = Instant::now();
                                    match encoder.encode_nv12_texture(
                                        &nv12_tex,
                                        pts_100ns,
                                        duration_100ns,
                                    ) {
                                        Ok(packets) => {
                                            consecutive_errors = 0;
                                            let enc_us = enc_start.elapsed().as_micros() as u64;
                                            let prev_avg = telemetry_clone
                                                .encoder_avg_us
                                                .load(Ordering::Relaxed);
                                            let next_avg = if prev_avg == 0 {
                                                enc_us
                                            } else {
                                                (prev_avg * 7 + enc_us) / 8
                                            };
                                            telemetry_clone
                                                .encoder_avg_us
                                                .store(next_avg, Ordering::Relaxed);
                                            for pkt in packets {
                                                buffer.push_video(pkt);
                                            }
                                        }
                                        Err(e) => {
                                            consecutive_errors += 1;
                                            telemetry_clone
                                                .dropped_frames
                                                .fetch_add(1, Ordering::Relaxed);
                                            if consecutive_errors == 1 {
                                                warn!("encode error: {e}");
                                            }
                                            if consecutive_errors >= 5
                                                || device.GetDeviceRemovedReason().is_err()
                                            {
                                                warn!("capture device/encoder stalled ({consecutive_errors} errors) — requesting restart");
                                                *telemetry_clone.warning.lock() = Some(
                                                    "GPU capture interrupted — restarting automatically..."
                                                        .to_string(),
                                                );
                                                telemetry_clone
                                                    .needs_restart
                                                    .store(true, Ordering::Relaxed);
                                            }
                                        }
                                    }
                                } else {
                                    consecutive_errors += 1;
                                    telemetry_clone
                                        .dropped_frames
                                        .fetch_add(1, Ordering::Relaxed);
                                    if consecutive_errors >= 5
                                        || device.GetDeviceRemovedReason().is_err()
                                    {
                                        warn!("D3D11 VideoProcessorBlt failed repeatedly — requesting restart");
                                        telemetry_clone
                                            .needs_restart
                                            .store(true, Ordering::Relaxed);
                                    }
                                }
                            }
                        } else {
                            consecutive_errors += 1;
                            telemetry_clone
                                .dropped_frames
                                .fetch_add(1, Ordering::Relaxed);
                            if consecutive_errors >= 5 || device.GetDeviceRemovedReason().is_err() {
                                warn!("CreateVideoProcessorInputView failed repeatedly — requesting restart");
                                telemetry_clone.needs_restart.store(true, Ordering::Relaxed);
                            }
                        }
                    }
                }
            }

            if telemetry_clone.needs_restart.load(Ordering::Relaxed) {
                break;
            }

            let now = Instant::now();
            if due_for_encode {
                if now.duration_since(next_tick) > frame_interval {
                    telemetry_clone
                        .dropped_frames
                        .fetch_add(1, Ordering::Relaxed);
                    next_tick = now + frame_interval;
                } else {
                    next_tick = (next_tick + frame_interval).min(now + frame_interval);
                }
            }
            if next_tick > now {
                // Cap wait so stop() and pause state transitions stay responsive even if frames stop.
                let wait = (next_tick - now).min(Duration::from_millis(100));
                let _ = frame_wake_rx.recv_timeout(wait);
            }
        }

        while let Ok(reply_tx) = screenshot_req_rx.try_recv() {
            let _ = reply_tx.send(Err(anyhow!("capture stopped")));
        }
        let _ = session.Close();
        let _ = frame_pool.Close();
        info!("WGC capture stopped cleanly");
    });

    let init_ok = ready_rx
        .recv_timeout(Duration::from_secs(5))
        .map_err(|_| anyhow!("WGC capture initialization timed out"))
        .and_then(|res| res);
    let (encoder_name, actual_codec, hdr_active, output_width, output_height) = match init_ok {
        Ok(v) => v,
        Err(e) => {
            stop.store(true, Ordering::Relaxed);
            let _ = frame_wake_tx_handle.try_send(());
            return Err(e);
        }
    };

    Ok(CaptureSessionHandle {
        encoder_name,
        actual_codec,
        hdr_active,
        output_width,
        output_height,
        telemetry,
        stop,
        frame_wake_tx: frame_wake_tx_handle,
        screenshot_req_tx,
        thread: Some(thread),
    })
}

#[cfg(not(windows))]
pub fn start_wgc_capture(
    _target: WgcTarget,
    _settings: CaptureSettings,
    _buffer: ReplayBuffer,
    _epoch: Instant,
    _paused: Arc<AtomicBool>,
) -> Result<CaptureSessionHandle> {
    Err(anyhow!("WGC capture is Windows 11 only"))
}
