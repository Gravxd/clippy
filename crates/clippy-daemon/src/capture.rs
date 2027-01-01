use crate::buffer::ReplayBuffer;
use crate::encoder::{mf_hardware::MfHardwareEncoder, EncoderConfig, VideoEncoder};
#[cfg(windows)]
use crate::hdr::win_hdr::{detect_monitor_hdr_with_factory, HdrToneMapper};
#[cfg(windows)]
use crate::win_sync::{HighResTimer, WinEvent};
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
    #[cfg(windows)]
    wake_event: Option<Arc<WinEvent>>,
    #[cfg(not(windows))]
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
        self.signal_wake();
        reply_rx
            .recv_timeout(Duration::from_secs(2))
            .map_err(|_| anyhow!("timed out capturing screenshot frame"))?
    }

    pub fn needs_restart(&self) -> bool {
        self.telemetry.needs_restart.load(Ordering::Relaxed)
    }

    pub fn stop(mut self) {
        self.stop_inner();
    }

    fn signal_wake(&self) {
        #[cfg(windows)]
        if let Some(ref ev) = self.wake_event {
            ev.signal();
        }
        #[cfg(not(windows))]
        let _ = self.frame_wake_tx.try_send(());
    }

    fn stop_inner(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.signal_wake();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for CaptureSessionHandle {
    fn drop(&mut self) {
        self.stop_inner();
    }
}

#[cfg(windows)]
const NV12_POOL_INITIAL: usize = 4;
#[cfg(windows)]
const NV12_POOL_MAX: usize = 24;

#[cfg(windows)]
unsafe fn create_nv12_slot(
    device: &windows::Win32::Graphics::Direct3D11::ID3D11Device,
    video_device: &windows::Win32::Graphics::Direct3D11::ID3D11VideoDevice,
    vp_enum: &windows::Win32::Graphics::Direct3D11::ID3D11VideoProcessorEnumerator,
    out_w: u32,
    out_h: u32,
) -> Result<(
    windows::Win32::Graphics::Direct3D11::ID3D11Texture2D,
    windows::Win32::Graphics::Direct3D11::ID3D11VideoProcessorOutputView,
)> {
    use windows::Win32::Graphics::Direct3D11::{
        ID3D11Texture2D, ID3D11VideoProcessorOutputView, D3D11_BIND_RENDER_TARGET,
        D3D11_BIND_SHADER_RESOURCE, D3D11_TEX2D_VPOV, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT,
        D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC, D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0,
        D3D11_VPOV_DIMENSION_TEXTURE2D,
    };
    use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_NV12, DXGI_SAMPLE_DESC};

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
    let nv12_tex = nv12_tex_opt.ok_or_else(|| anyhow!("CreateTexture2D NV12 failed"))?;

    let out_view_desc = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
        ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
        Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 {
            Texture2D: D3D11_TEX2D_VPOV { MipSlice: 0 },
        },
    };
    let mut out_view_opt: Option<ID3D11VideoProcessorOutputView> = None;
    video_device.CreateVideoProcessorOutputView(
        &nv12_tex,
        vp_enum,
        &out_view_desc,
        Some(&mut out_view_opt),
    )?;
    let out_view =
        out_view_opt.ok_or_else(|| anyhow!("CreateVideoProcessorOutputView returned None"))?;
    Ok((nv12_tex, out_view))
}

#[cfg(windows)]
fn create_video_processor(
    video_device: &windows::Win32::Graphics::Direct3D11::ID3D11VideoDevice,
    video_context: &windows::Win32::Graphics::Direct3D11::ID3D11VideoContext,
    nv12_textures: &[windows::Win32::Graphics::Direct3D11::ID3D11Texture2D],
    src_w: u32,
    src_h: u32,
    out_w: u32,
    out_h: u32,
) -> Result<(
    windows::Win32::Graphics::Direct3D11::ID3D11VideoProcessorEnumerator,
    windows::Win32::Graphics::Direct3D11::ID3D11VideoProcessor,
    Vec<windows::Win32::Graphics::Direct3D11::ID3D11VideoProcessorOutputView>,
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
            InputWidth: src_w.max(2) & !1,
            InputHeight: src_h.max(2) & !1,
            OutputWidth: out_w.max(2) & !1,
            OutputHeight: out_h.max(2) & !1,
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
        // Disable driver-side "video enhancements" (sharpening, denoise, contrast boost)
        video_context.VideoProcessorSetStreamAutoProcessingMode(&vp, 0, false);

        let out_view_desc = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
            ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 {
                Texture2D: D3D11_TEX2D_VPOV { MipSlice: 0 },
            },
        };
        let mut out_views = Vec::with_capacity(nv12_textures.len());
        for nv12_tex in nv12_textures {
            let mut out_view_opt: Option<ID3D11VideoProcessorOutputView> = None;
            video_device.CreateVideoProcessorOutputView(
                nv12_tex,
                &vp_enum,
                &out_view_desc,
                Some(&mut out_view_opt),
            )?;
            let out_view = out_view_opt
                .ok_or_else(|| anyhow!("CreateVideoProcessorOutputView returned None"))?;
            out_views.push(out_view);
        }
        Ok((vp_enum, vp, out_views))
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
        D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_UNKNOWN, D3D_FEATURE_LEVEL_11_0,
        D3D_FEATURE_LEVEL_11_1,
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
    use windows::Win32::Graphics::Dxgi::{
        CreateDXGIFactory1, IDXGIAdapter, IDXGIDevice, IDXGIFactory1,
        DXGI_ADAPTER_FLAG_SOFTWARE,
    };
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
    let wake_event = WinEvent::new_auto().map(Arc::new);
    let wake_event_handle = wake_event.clone();
    let wake_on_frame = Arc::new(AtomicBool::new(true));
    let wake_on_frame_cb = wake_on_frame.clone();
    let video_gen = buffer.next_video_generation();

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
            Vec<ID3D11Texture2D>,
            Vec<ID3D11VideoProcessorOutputView>,
            MfHardwareEncoder,
            Option<HdrToneMapper>,
            DirectXPixelFormat,
            windows::Win32::Graphics::Gdi::HMONITOR,
            Option<IDXGIFactory1>,
            bool,
            i32,
            i32,
            u32,
            u32,
        )> {
            unsafe {
                let _ = RoInitialize(RO_INIT_MULTITHREADED);

                let target_hmon: windows::Win32::Graphics::Gdi::HMONITOR = match target {
                    WgcTarget::Window(raw_hwnd) => {
                        let hwnd = HWND(raw_hwnd as *mut _);
                        windows::Win32::Graphics::Gdi::MonitorFromWindow(
                            hwnd,
                            windows::Win32::Graphics::Gdi::MONITOR_DEFAULTTOPRIMARY,
                        )
                    }
                    WgcTarget::Monitor(raw_hmon) => {
                        if raw_hmon != 0 {
                            windows::Win32::Graphics::Gdi::HMONITOR(raw_hmon as *mut _)
                        } else {
                            resolve_monitor_handle(settings.display_id.as_deref())
                        }
                    }
                };

                // Enumerate all hardware DXGI adapters, placing the adapter that owns `target_hmon`
                // first (multi-GPU / laptop setups) and keeping remaining hardware GPUs as fallbacks.
                let dxgi_factory = CreateDXGIFactory1::<IDXGIFactory1>().ok();
                let mut adapter_candidates: Vec<(bool, IDXGIAdapter, String)> = Vec::new();
                if let Some(ref factory) = dxgi_factory {
                    let mut a_idx = 0u32;
                    while let Ok(adapter1) = factory.EnumAdapters1(a_idx) {
                        a_idx += 1;
                        let Ok(desc1) = adapter1.GetDesc1() else {
                            continue;
                        };
                        if (desc1.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) != 0 {
                            continue;
                        }
                        let nul = desc1
                            .Description
                            .iter()
                            .position(|&c| c == 0)
                            .unwrap_or(desc1.Description.len());
                        let name = String::from_utf16_lossy(&desc1.Description[..nul]);
                        let Ok(adapter) = adapter1.cast::<IDXGIAdapter>() else {
                            continue;
                        };
                        let mut owns_monitor = false;
                        let mut o_idx = 0u32;
                        while let Ok(output) = adapter.EnumOutputs(o_idx) {
                            o_idx += 1;
                            if let Ok(odesc) = output.GetDesc() {
                                if odesc.Monitor == target_hmon {
                                    owns_monitor = true;
                                    break;
                                }
                            }
                        }
                        adapter_candidates.push((owns_monitor, adapter, name));
                    }
                }
                // Monitor-owning adapter first, preserving DXGI enumeration order for the rest.
                adapter_candidates.sort_by_key(|(owns, _, _)| !*owns);

                let levels = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0];
                let create_d3d = |adapter: Option<&IDXGIAdapter>| -> Result<(ID3D11Device, ID3D11DeviceContext)> {
                    let mut device_opt: Option<ID3D11Device> = None;
                    let mut context_opt: Option<ID3D11DeviceContext> = None;
                    let driver_type = if adapter.is_some() {
                        D3D_DRIVER_TYPE_UNKNOWN
                    } else {
                        D3D_DRIVER_TYPE_HARDWARE
                    };
                    D3D11CreateDevice(
                        adapter,
                        driver_type,
                        None,
                        D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
                        Some(&levels),
                        D3D11_SDK_VERSION,
                        Some(&mut device_opt),
                        None,
                        Some(&mut context_opt),
                    )?;
                    let dev = device_opt.ok_or_else(|| anyhow!("D3D11CreateDevice returned None"))?;
                    let ctx = context_opt.ok_or_else(|| anyhow!("D3D11CreateDevice context None"))?;
                    if let Ok(mt) =
                        dev.cast::<windows::Win32::Graphics::Direct3D11::ID3D11Multithread>()
                    {
                        let _ = mt.SetMultithreadProtected(true);
                    }
                    Ok((dev, ctx))
                };

                let interop = windows::core::factory::<
                    GraphicsCaptureItem,
                    IGraphicsCaptureItemInterop,
                >()?;
                let item: GraphicsCaptureItem = match target {
                    WgcTarget::Window(raw_hwnd) => interop.CreateForWindow(HWND(raw_hwnd as *mut _))?,
                    WgcTarget::Monitor(_) => interop.CreateForMonitor(target_hmon)?,
                };

                // Detect real Windows 11 DXGI HDR state for this monitor using the same factory
                let hdr_info = match dxgi_factory.as_ref() {
                    Some(f) => detect_monitor_hdr_with_factory(f, target_hmon),
                    None => crate::hdr::win_hdr::HdrDisplayInfo::default(),
                };
                let src_size = item.Size()?;
                let src_w = (src_size.Width.max(2) as u32) & !1;
                let src_h = (src_size.Height.max(2) as u32) & !1;

                let (out_w, out_h) = match settings.resolution.dimensions() {
                    Some((w, h)) => (w & !1, h & !1),
                    None => (src_w, src_h),
                };

                let enc_cfg = EncoderConfig {
                    width: out_w,
                    height: out_h,
                    fps: settings.fps,
                    bitrate_kbps: settings.bitrate_kbps,
                    codec: settings.codec,
                };

                // Try the monitor-owning adapter first, then every other hardware GPU if it lacks
                // a working hardware encoder (e.g. display wired to an iGPU without codec support).
                let mut selected: Option<(ID3D11Device, ID3D11DeviceContext, MfHardwareEncoder, String)> =
                    None;
                let mut last_init_err: Option<anyhow::Error> = None;
                for (owns_mon, adapter, name) in &adapter_candidates {
                    match create_d3d(Some(adapter)) {
                        Ok((dev, ctx)) => match MfHardwareEncoder::new(&dev, &enc_cfg) {
                            Ok(enc) => {
                                selected = Some((dev, ctx, enc, name.clone()));
                                break;
                            }
                            Err(e) => {
                                warn!(
                                    "adapter '{name}' (owns_monitor={owns_mon}) encoder init failed ({e}); trying next GPU"
                                );
                                last_init_err = Some(e);
                            }
                        },
                        Err(e) => {
                            warn!("adapter '{name}' D3D11CreateDevice failed ({e}); trying next GPU");
                            last_init_err = Some(e);
                        }
                    }
                }
                let (device, context, encoder, adapter_name) = match selected {
                    Some(v) => v,
                    None => {
                        if adapter_candidates.is_empty() {
                            let (dev, ctx) = create_d3d(None)?;
                            let enc = MfHardwareEncoder::new(&dev, &enc_cfg)?;
                            (dev, ctx, enc, "Default GPU".to_string())
                        } else {
                            return Err(last_init_err
                                .unwrap_or_else(|| anyhow!("no hardware GPU encoder available")));
                        }
                    }
                };

                let dxgi_device: IDXGIDevice = device.cast()?;
                let inspectable: IInspectable =
                    CreateDirect3D11DeviceFromDXGIDevice(&dxgi_device)?;
                let winrt_device: IDirect3DDevice = inspectable.cast()?;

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

                let frame_pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
                    &winrt_device,
                    pixel_format,
                    3,
                    src_size,
                )?;
                let wake_ev_cb = wake_event.clone();
                let _ = frame_pool.FrameArrived(&TypedEventHandler::new(move |_, _| {
                    // Only wake the capture thread early on the very first frame or when
                    // emerging from static-screen idle pacing; during active 60fps capture
                    // the high-res timer paces ticks directly without early-wake churn.
                    if wake_on_frame_cb.load(Ordering::Relaxed) {
                        if let Some(ref ev) = wake_ev_cb {
                            ev.signal();
                        }
                    }
                    Ok(())
                }));
                let session = frame_pool.CreateCaptureSession(&item)?;
                let _ = session.SetIsBorderRequired(false);
                let _ = session.SetIsCursorCaptureEnabled(settings.capture_cursor);
                // Cap WGC compositor copies near target capture FPS (Win11 24H2 / build 26100+, best-effort)
                let min_update_100ns = (10_000_000i64 / settings.fps.max(1) as i64) * 85 / 100;
                let min_interval_ok = session
                    .SetMinUpdateInterval(TimeSpan {
                        Duration: min_update_100ns.max(10_000),
                    })
                    .is_ok();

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
                let mut nv12_textures = Vec::with_capacity(NV12_POOL_INITIAL);
                for _ in 0..NV12_POOL_INITIAL {
                    let mut nv12_tex_opt: Option<ID3D11Texture2D> = None;
                    device.CreateTexture2D(&nv12_desc, None, Some(&mut nv12_tex_opt))?;
                    nv12_textures.push(
                        nv12_tex_opt.ok_or_else(|| anyhow!("CreateTexture2D NV12 failed"))?,
                    );
                }

                let (vp_enum, vp, out_views) = create_video_processor(
                    &video_device,
                    &video_context,
                    &nv12_textures,
                    src_w,
                    src_h,
                    out_w,
                    out_h,
                )?;

                session.StartCapture()?;

                let target_kind = match target {
                    WgcTarget::Window(_) => "window",
                    WgcTarget::Monitor(_) => "monitor",
                };
                info!(
                    "WGC capture active ({target_kind}): {}x{} -> {}x{} @ {}fps (adapter='{}', encoder='{}', hdr_tonemap={}, min_interval={})",
                    src_w,
                    src_h,
                    out_w,
                    out_h,
                    settings.fps,
                    adapter_name,
                    encoder.name(),
                    tone_mapper.is_some(),
                    min_interval_ok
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
                    nv12_textures,
                    out_views,
                    encoder,
                    tone_mapper,
                    pixel_format,
                    target_hmon,
                    dxgi_factory,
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
            mut nv12_textures,
            mut out_views,
            mut encoder,
            mut tone_mapper,
            pixel_format,
            target_hmon,
            mut hdr_factory,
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
                            tuple.20,
                            tuple.21,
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

        let timer = HighResTimer::new();
        let session_started = Instant::now();
        let frame_interval = Duration::from_secs_f64(1.0 / settings.fps.max(1) as f64);
        let duration_100ns = (10_000_000i64) / (settings.fps.max(1) as i64);

        // Owned GPU copy of the latest captured frame (used for screenshots & static-frame fallback)
        let mut owned_copy_tex: Option<(ID3D11Texture2D, u32, u32, u32)> = None;
        let mut last_tex: Option<(ID3D11Texture2D, i32, i32)> = None;
        let mut last_tex_dirty = false;
        let mut cached_in_view: Option<(ID3D11Texture2D, ID3D11VideoProcessorInputView)> = None;
        let mut last_vp_src_dims: Option<(i32, i32)> = None;
        let mut last_encoded_slot: Option<usize> = None;
        let mut nv12_idx: usize = 0;
        let mut wgc_time_anchor: Option<(i64, i64)> = None;
        let mut latest_arrived_pts_100ns: Option<i64> = None;
        let mut last_frame_pts_100ns: Option<i64> = None;
        let mut ever_received_frame = false;
        let mut last_valid_frame_at = Instant::now();
        let mut last_minimized_at: Option<Instant> = None;
        let mut restored_at: Option<Instant> = None;
        let mut consecutive_errors = 0u32;
        let mut ring_full_since: Option<Instant> = None;
        let mut last_hdr_check = Instant::now();
        let mut target_hmon = target_hmon;
        let mut last_hdr_hmon = target_hmon;
        let mut next_tick = Instant::now();

        while !stop_clone.load(Ordering::Relaxed) {
            let is_paused = paused.load(Ordering::Relaxed);
            if is_paused {
                // Drain and release WGC frames without any GPU copy/blit/encode while paused.
                while let Ok(frame) = frame_pool.TryGetNextFrame() {
                    let _ = frame.Close();
                }
                while let Ok(reply_tx) = screenshot_req_rx.try_recv() {
                    let _ = reply_tx.send(Err(anyhow!("capture is paused")));
                }
                wake_on_frame.store(false, Ordering::Relaxed);
                next_tick = Instant::now() + frame_interval;
                if let (Some(ref t), Some(ref ev)) = (&timer, &wake_event) {
                    t.wait_or_event(ev, Duration::from_millis(100));
                } else {
                    std::thread::sleep(Duration::from_millis(100));
                }
                continue;
            }

            let mut resized_this_tick = false;
            let mut latest_frame: Option<windows::Graphics::Capture::Direct3D11CaptureFrame> =
                None;

            while let Ok(frame) = frame_pool.TryGetNextFrame() {
                ever_received_frame = true;
                if let Ok(content_size) = frame.ContentSize() {
                    if content_size.Width < 64 || content_size.Height < 64 {
                        let _ = frame.Close();
                        continue;
                    }
                    last_valid_frame_at = Instant::now();

                    if content_size.Width != pool_w || content_size.Height != pool_h {
                        if let Some(prev) = latest_frame.take() {
                            let _ = prev.Close();
                        }
                        let old_area = (pool_w as i64) * (pool_h as i64);
                        let new_area = (content_size.Width as i64) * (content_size.Height as i64);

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
                            if let Ok((new_enum, new_vp, new_outs)) = create_video_processor(
                                &video_device,
                                &video_context,
                                &nv12_textures,
                                (content_size.Width.max(2) as u32) & !1,
                                (content_size.Height.max(2) as u32) & !1,
                                out_w,
                                out_h,
                            ) {
                                vp_enum = new_enum;
                                vp = new_vp;
                                out_views = new_outs;
                                pool_w = content_size.Width;
                                pool_h = content_size.Height;
                                owned_copy_tex = None;
                                last_tex = None;
                                last_tex_dirty = false;
                                cached_in_view = None;
                                last_vp_src_dims = None;
                                last_encoded_slot = None;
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
                        if let Some(prev) = latest_frame.replace(frame) {
                            let _ = prev.Close();
                        }
                        continue;
                    }
                }
                let _ = frame.Close();
            }

            // Keep `latest_frame` alive until after GPU work + single Flush() so DWM never races
            // with CopyResource while avoiding a redundant extra context.Flush() per frame.
            let mut has_new_frame = false;
            if let Some(ref frame) = latest_frame {
                if let Ok(content_size) = frame.ContentSize() {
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
                            if let Ok(tex) = unsafe { access.GetInterface::<ID3D11Texture2D>() } {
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
                                                cached_in_view = None;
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
                                        has_new_frame = true;
                                        last_tex_dirty = true;
                                    }
                                }
                            }
                        }
                    }
                }
            }

            if telemetry_clone.needs_restart.load(Ordering::Relaxed) {
                if let Some(frame) = latest_frame.take() {
                    let _ = frame.Close();
                }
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

            // Detect WGC window capture stalling after a game minimizes & restores (e.g. Exclusive Fullscreen Alt-Tab).
            if let WgcTarget::Window(raw_hwnd) = target {
                let hwnd = HWND(raw_hwnd as *mut _);
                let is_min = unsafe {
                    windows::Win32::UI::WindowsAndMessaging::IsIconic(hwnd).as_bool()
                };
                if is_min {
                    last_minimized_at = Some(Instant::now());
                    restored_at = None;
                } else if let Some(min_at) = last_minimized_at {
                    if last_valid_frame_at > min_at {
                        last_minimized_at = None;
                        restored_at = None;
                    } else {
                        let is_fg = unsafe {
                            windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() == hwnd
                        };
                        if is_fg {
                            let since = *restored_at.get_or_insert_with(Instant::now);
                            if since.elapsed() >= Duration::from_secs(3) {
                                warn!("WGC window capture stalled after restore from minimized — triggering restart");
                                telemetry_clone.needs_restart.store(true, Ordering::Relaxed);
                                if let Some(frame) = latest_frame.take() {
                                    let _ = frame.Close();
                                }
                                break;
                            }
                        } else {
                            restored_at = None;
                        }
                    }
                }
            }

            // Detect mid-session HDR / Auto HDR toggles cheaply via IDXGIFactory1::IsCurrent()
            // instead of recreating DXGI factories and enumerating every output every 4 seconds.
            if settings.hdr_tone_mapping && last_hdr_check.elapsed() >= Duration::from_secs(4) {
                last_hdr_check = Instant::now();
                if let WgcTarget::Window(raw_hwnd) = target {
                    target_hmon = unsafe {
                        windows::Win32::Graphics::Gdi::MonitorFromWindow(
                            HWND(raw_hwnd as *mut _),
                            windows::Win32::Graphics::Gdi::MONITOR_DEFAULTTOPRIMARY,
                        )
                    };
                }
                let monitor_changed = target_hmon != last_hdr_hmon;
                let factory_stale = hdr_factory
                    .as_ref()
                    .is_none_or(|f| unsafe { !f.IsCurrent().as_bool() });
                if monitor_changed || factory_stale {
                    if factory_stale {
                        hdr_factory = unsafe { CreateDXGIFactory1::<IDXGIFactory1>().ok() };
                    }
                    last_hdr_hmon = target_hmon;
                    if let Some(ref f) = hdr_factory {
                        let cur_hdr = detect_monitor_hdr_with_factory(f, target_hmon).is_hdr;
                        if cur_hdr != initial_hdr {
                            info!(
                                "display HDR state changed ({} -> {}), triggering capture restart",
                                initial_hdr, cur_hdr
                            );
                            telemetry_clone.needs_restart.store(true, Ordering::Relaxed);
                            if let Some(frame) = latest_frame.take() {
                                let _ = frame.Close();
                            }
                            break;
                        }
                    }
                }
            }

            if resized_this_tick || last_tex.is_none() {
                while let Ok(reply_tx) = screenshot_req_rx.try_recv() {
                    let _ = reply_tx.send(Err(anyhow!("no frame is ready yet")));
                }
            }

            let now_tick = Instant::now();
            let due_for_encode = now_tick >= next_tick || has_new_frame && wake_on_frame.load(Ordering::Relaxed);
            let want_screenshot = !screenshot_req_rx.is_empty();
            let mut gpu_flushed = false;

            if !resized_this_tick && (due_for_encode || want_screenshot) {
                if let Some((raw_tex, cw, ch)) = &last_tex {
                    // Only run HDR tone-map / VideoProcessorBlt when a new frame arrived, a screenshot
                    // was requested, or we don't yet have a valid NV12 slot for static reuse.
                    let need_vp_blt = last_tex_dirty || last_encoded_slot.is_none();

                    let src_tex_opt: Option<ID3D11Texture2D> = if need_vp_blt || want_screenshot {
                        if let Some(ref mut tm) = tone_mapper {
                            let mut rdesc = D3D11_TEXTURE2D_DESC::default();
                            unsafe { raw_tex.GetDesc(&mut rdesc) };
                            match tm.tone_map(&device, &context, raw_tex, rdesc.Width, rdesc.Height) {
                                Ok(mapped) => Some(mapped.clone()),
                                Err(e) => {
                                    warn!("HDR tone-map frame error: {e}");
                                    Some(raw_tex.clone())
                                }
                            }
                        } else {
                            Some(raw_tex.clone())
                        }
                    } else {
                        None
                    };

                    if want_screenshot {
                        if let Some(ref src_tex) = src_tex_opt {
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
                        }
                    }

                    if due_for_encode {
                        unsafe {
                            let wall_100ns = (epoch.elapsed().as_nanos() / 100) as i64;
                            let mut slot_ready = true;
                            if encoder.in_flight_frames() >= (nv12_textures.len() - 1) as u64 {
                                let mut stop_now = false;
                                encoder.drain_outputs_with(
                                    wall_100ns,
                                    &mut |pts_us, is_kf, bytes| {
                                        if !stop_now
                                            && !buffer.push_video_slice_for_generation(
                                                video_gen, pts_us, is_kf, bytes,
                                            )
                                        {
                                            stop_now = true;
                                        }
                                    },
                                );
                                if stop_now {
                                    stop_clone.store(true, Ordering::Relaxed);
                                }
                                if encoder.in_flight_frames() >= (nv12_textures.len() - 1) as u64 {
                                    if nv12_textures.len() < NV12_POOL_MAX {
                                        match create_nv12_slot(
                                            &device,
                                            &video_device,
                                            &vp_enum,
                                            out_w,
                                            out_h,
                                        ) {
                                            Ok((new_tex, new_view)) => {
                                                nv12_textures.insert(nv12_idx, new_tex);
                                                out_views.insert(nv12_idx, new_view);
                                                if let Some(prev) = last_encoded_slot.as_mut() {
                                                    if nv12_idx <= *prev {
                                                        *prev += 1;
                                                    }
                                                }
                                            }
                                            Err(e) => {
                                                if ring_full_since.is_none() {
                                                    warn!(
                                                        "failed to grow NV12 surface pool (len={}): {e}",
                                                        nv12_textures.len()
                                                    );
                                                }
                                                slot_ready = false;
                                            }
                                        }
                                    } else {
                                        slot_ready = false;
                                    }
                                }
                            }

                            if !slot_ready {
                                telemetry_clone
                                    .dropped_frames
                                    .fetch_add(1, Ordering::Relaxed);
                                let stalled_since =
                                    *ring_full_since.get_or_insert_with(Instant::now);
                                if stalled_since.elapsed() >= Duration::from_secs(2)
                                    || device.GetDeviceRemovedReason().is_err()
                                {
                                    warn!(
                                        "NV12 surface ring remained full for >=2s (in_flight={}, pool={}) — requesting restart",
                                        encoder.in_flight_frames(),
                                        nv12_textures.len()
                                    );
                                    *telemetry_clone.warning.lock() = Some(
                                        "GPU capture interrupted — restarting automatically..."
                                            .to_string(),
                                    );
                                    telemetry_clone
                                        .needs_restart
                                        .store(true, Ordering::Relaxed);
                                }
                            } else {
                                ring_full_since = None;
                                let encode_slot: Option<(usize, bool)> = if need_vp_blt {
                                    if let Some(ref src_tex) = src_tex_opt {
                                        let in_view_res = match &cached_in_view {
                                            Some((existing_tex, existing_view))
                                                if existing_tex.as_raw() == src_tex.as_raw() =>
                                            {
                                                Ok(existing_view.clone())
                                            }
                                            _ => {
                                                let in_view_desc =
                                                    D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
                                                        FourCC: 0,
                                                        ViewDimension:
                                                            D3D11_VPIV_DIMENSION_TEXTURE2D,
                                                        Anonymous:
                                                            D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0 {
                                                                Texture2D: D3D11_TEX2D_VPIV {
                                                                    MipSlice: 0,
                                                                    ArraySlice: 0,
                                                                },
                                                            },
                                                    };
                                                let mut in_view_opt: Option<
                                                    ID3D11VideoProcessorInputView,
                                                > = None;
                                                video_device
                                                    .CreateVideoProcessorInputView(
                                                        src_tex,
                                                        &vp_enum,
                                                        &in_view_desc,
                                                        Some(&mut in_view_opt),
                                                    )
                                                    .ok()
                                                    .and_then(|()| in_view_opt)
                                                    .ok_or(())
                                                    .map(|v| {
                                                        cached_in_view =
                                                            Some((src_tex.clone(), v.clone()));
                                                        v
                                                    })
                                            }
                                        };

                                        if let Ok(in_view) = in_view_res {
                                            let mut desc = D3D11_TEXTURE2D_DESC::default();
                                            src_tex.GetDesc(&mut desc);
                                            let actual_w =
                                                ((*cw).min(desc.Width as i32).max(2)) & !1;
                                            let actual_h =
                                                ((*ch).min(desc.Height as i32).max(2)) & !1;

                                            if last_vp_src_dims != Some((actual_w, actual_h)) {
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
                                                last_vp_src_dims = Some((actual_w, actual_h));
                                            }

                                            let [mut stream] = [D3D11_VIDEO_PROCESSOR_STREAM {
                                                Enable: true.into(),
                                                pInputSurface: std::mem::ManuallyDrop::new(Some(
                                                    in_view,
                                                )),
                                                ..Default::default()
                                            }];
                                            let slot = nv12_idx;
                                            let blt_res = video_context.VideoProcessorBlt(
                                                &vp,
                                                &out_views[slot],
                                                0,
                                                std::slice::from_ref(&stream),
                                            );
                                            std::mem::ManuallyDrop::drop(&mut stream.pInputSurface);

                                            if blt_res.is_ok() {
                                                // Single flush submits CopyResource + tone-map + VideoProcessorBlt together.
                                                context.Flush();
                                                gpu_flushed = true;
                                                last_tex_dirty = false;
                                                Some((slot, true))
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
                                                None
                                            }
                                        } else {
                                            consecutive_errors += 1;
                                            telemetry_clone
                                                .dropped_frames
                                                .fetch_add(1, Ordering::Relaxed);
                                            if consecutive_errors >= 5
                                                || device.GetDeviceRemovedReason().is_err()
                                            {
                                                warn!("CreateVideoProcessorInputView failed repeatedly — requesting restart");
                                                telemetry_clone
                                                    .needs_restart
                                                    .store(true, Ordering::Relaxed);
                                            }
                                            None
                                        }
                                    } else {
                                        None
                                    }
                                } else {
                                    // Static frame: reuse the already-converted NV12 surface directly when
                                    // the encoder queue is empty; if a previous frame is still in flight,
                                    // copy NV12->NV12 into the next free slot so AMD/Intel MFTs never see
                                    // the same DXGI surface submitted twice concurrently.
                                    last_encoded_slot.map(|prev| {
                                        if encoder.in_flight_frames() == 0 {
                                            (prev, false)
                                        } else {
                                            let slot = nv12_idx;
                                            context.CopyResource(
                                                &nv12_textures[slot],
                                                &nv12_textures[prev],
                                            );
                                            context.Flush();
                                            gpu_flushed = true;
                                            (slot, true)
                                        }
                                    })
                                };

                                // Release the WGC pooled frame right after the single GPU flush (before NVENC wait).
                                if let Some(frame) = latest_frame.take() {
                                    if has_new_frame && !gpu_flushed {
                                        context.Flush();
                                        gpu_flushed = true;
                                    }
                                    let _ = frame.Close();
                                }

                                if let Some((slot, advance_ring)) = encode_slot {
                                    let candidate_pts =
                                        latest_arrived_pts_100ns.take().unwrap_or(wall_100ns);
                                    let pts_100ns = match last_frame_pts_100ns {
                                        Some(prev) => candidate_pts.max(prev + 1_000),
                                        None => candidate_pts,
                                    };
                                    last_frame_pts_100ns = Some(pts_100ns);

                                    let enc_start = Instant::now();
                                    let mut stop_now = false;
                                    let enc_res = encoder.encode_nv12_texture_with(
                                        &nv12_textures[slot],
                                        pts_100ns,
                                        duration_100ns,
                                        &mut |pts_us, is_kf, bytes| {
                                            if !stop_now
                                                && !buffer.push_video_slice_for_generation(
                                                    video_gen, pts_us, is_kf, bytes,
                                                )
                                            {
                                                stop_now = true;
                                            }
                                        },
                                    );
                                    if stop_now {
                                        stop_clone.store(true, Ordering::Relaxed);
                                    }
                                    match enc_res {
                                        Ok(()) => {
                                            if advance_ring {
                                                last_encoded_slot = Some(slot);
                                                nv12_idx = (nv12_idx + 1) % nv12_textures.len();
                                            }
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
                                }
                            }
                        }
                    }
                }
            }

            // Ensure any unclosed WGC frame (e.g. screenshot-only wake or early continue) is flushed and closed.
            if let Some(frame) = latest_frame.take() {
                if has_new_frame && !gpu_flushed {
                    unsafe { context.Flush() };
                }
                let _ = frame.Close();
            }

            if telemetry_clone.needs_restart.load(Ordering::Relaxed) {
                break;
            }

            // Strict CFR pacing at target FPS (editor-safe for Premiere/Resolve/ClippyCut);
            // static screens still skip CopyResource, HDR tone-map, VideoProcessorBlt, and Flush.
            wake_on_frame.store(!ever_received_frame, Ordering::Relaxed);
            let now = Instant::now();
            if due_for_encode {
                if now > next_tick && now.duration_since(next_tick) > frame_interval {
                    telemetry_clone
                        .dropped_frames
                        .fetch_add(1, Ordering::Relaxed);
                    next_tick = now + frame_interval;
                } else {
                    next_tick = (next_tick + frame_interval).min(now + frame_interval);
                }
            }

            if next_tick > now {
                let wait = (next_tick - now).min(Duration::from_millis(100));
                if let (Some(ref t), Some(ref ev)) = (&timer, &wake_event) {
                    t.wait_or_event(ev, wait);
                } else {
                    std::thread::sleep(wait);
                }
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
        .recv_timeout(Duration::from_secs(10))
        .map_err(|_| anyhow!("WGC capture initialization timed out"))
        .and_then(|res| res);
    let (encoder_name, actual_codec, hdr_active, output_width, output_height) = match init_ok {
        Ok(v) => v,
        Err(e) => {
            stop.store(true, Ordering::Relaxed);
            if let Some(ref ev) = wake_event_handle {
                ev.signal();
            }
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
        wake_event: wake_event_handle,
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
