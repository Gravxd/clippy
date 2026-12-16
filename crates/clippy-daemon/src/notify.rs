use clippy_core::config::ToastPosition;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

/// Synthesizes a subtle, warm, studio-style double-tap confirmation chime (no harsh beep).
fn build_success_chime_wav(volume: f32) -> Vec<u8> {
    const SAMPLE_RATE: u32 = 44_100;
    const DURATION_SECS: f32 = 0.24;
    let vol = volume.clamp(0.0, 1.0);
    let total_samples = (SAMPLE_RATE as f32 * DURATION_SECS) as usize;
    let mut pcm: Vec<i16> = Vec::with_capacity(total_samples);

    for i in 0..total_samples {
        let t = i as f32 / SAMPLE_RATE as f32;
        let mut s = 0.0f32;

        if t < 0.11 {
            let attack = (t / 0.012).min(1.0);
            let decay = (-t * 28.0).exp();
            let tone = (2.0 * std::f32::consts::PI * 392.0 * t).sin();
            s += tone * attack * decay * 0.22;
        }

        if t >= 0.055 {
            let t2 = t - 0.055;
            let attack = (t2 / 0.014).min(1.0);
            let decay = (-t2 * 18.0).exp();
            let tone = (2.0 * std::f32::consts::PI * 587.33 * t2).sin();
            let warmth = 0.12 * (2.0 * std::f32::consts::PI * 293.66 * t2).sin();
            s += (tone + warmth) * attack * decay * 0.24;
        }

        pcm.push(((s * vol).clamp(-1.0, 1.0) * 32767.0) as i16);
    }

    let data_bytes = (pcm.len() * 2) as u32;
    let mut wav = Vec::with_capacity(44 + data_bytes as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    wav.extend_from_slice(b"WAVE");
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    wav.extend_from_slice(&(SAMPLE_RATE * 2).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_bytes.to_le_bytes());
    for sample in pcm {
        wav.extend_from_slice(&sample.to_le_bytes());
    }
    wav
}

// Keeps the latest synthesized WAV buffer alive across SND_ASYNC playback
static ACTIVE_CHIME_WAV: OnceLock<Mutex<Vec<u8>>> = OnceLock::new();

#[cfg(windows)]
pub fn play_clip_saved_chime(volume: f32) {
    if volume <= 0.01 {
        return;
    }
    use windows::core::PCWSTR;
    use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};

    let cell = ACTIVE_CHIME_WAV.get_or_init(|| Mutex::new(Vec::new()));
    let mut guard = cell.lock().unwrap();
    // Stop any previous async sound before replacing buffer memory
    unsafe {
        let _ = PlaySoundW(PCWSTR::null(), None, SND_ASYNC);
    }
    *guard = build_success_chime_wav(volume);
    unsafe {
        let _ = PlaySoundW(
            PCWSTR(guard.as_ptr() as *const u16),
            None,
            SND_MEMORY | SND_ASYNC | SND_NODEFAULT,
        );
    }
}

#[cfg(not(windows))]
pub fn play_clip_saved_chime(_volume: f32) {}

/// Signed distance function for a rounded rectangle centered at `(cx, cy)` with half-size `(hx, hy)`.
fn sdf_round_rect(px: f32, py: f32, cx: f32, cy: f32, hx: f32, hy: f32, r: f32) -> f32 {
    let qx = (px - cx).abs() - (hx - r);
    let qy = (py - cy).abs() - (hy - r);
    let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    let inside = qx.max(qy).min(0.0);
    outside + inside - r
}

fn point_in_triangle(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32, cx: f32, cy: f32) -> bool {
    let d1 = (px - bx) * (ay - by) - (ax - bx) * (py - by);
    let d2 = (px - cx) * (by - cy) - (bx - cx) * (py - cy);
    let d3 = (px - ax) * (cy - ay) - (cx - ax) * (py - ay);
    let has_neg = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
    let has_pos = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
    !(has_neg && has_pos)
}

fn blend_premul(dst: &mut [u8], r: f32, g: f32, b: f32, a: f32) {
    let a = a.clamp(0.0, 1.0);
    if a <= 0.001 {
        return;
    }
    let inv = 1.0 - a;
    let db = dst[0] as f32;
    let dg = dst[1] as f32;
    let dr = dst[2] as f32;
    let da = dst[3] as f32 / 255.0;

    let out_b = b * a + db * inv;
    let out_g = g * a + dg * inv;
    let out_r = r * a + dr * inv;
    let out_a = (a + da * inv).clamp(0.0, 1.0);

    dst[0] = out_b.clamp(0.0, 255.0) as u8;
    dst[1] = out_g.clamp(0.0, 255.0) as u8;
    dst[2] = out_r.clamp(0.0, 255.0) as u8;
    dst[3] = (out_a * 255.0).clamp(0.0, 255.0) as u8;
}

/// Renders a sleek, antialiased dark-glass rounded pill toast with our Clippy logo mark
/// and soft drop shadow into a 32-bit premultiplied BGRA buffer (top-down).
fn render_pill_backdrop(buf: &mut [u8], w: usize, h: usize, pad: f32) {
    let pill_w = w as f32 - pad * 2.0;
    let pill_h = h as f32 - pad * 2.0;
    let cx = w as f32 * 0.5;
    let cy = h as f32 * 0.5;
    let hx = pill_w * 0.5;
    let hy = pill_h * 0.5;
    let r = hy; // true full pill

    // Logo badge center & size inside pill left side
    let logo_cx = pad + 26.0;
    let logo_cy = cy;
    let logo_half = 15.0;
    let logo_r = 8.0;

    for y in 0..h {
        for x in 0..w {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            let idx = (y * w + x) * 4;
            let pixel = &mut buf[idx..idx + 4];
            pixel.fill(0);

            // 1. Soft drop shadow (offset down by 3px)
            let shadow_d = sdf_round_rect(px, py - 3.0, cx, cy, hx, hy, r);
            if shadow_d < 12.0 {
                let t = (1.0 - (shadow_d.max(0.0) / 12.0)).powi(2);
                blend_premul(pixel, 0.0, 0.0, 0.0, t * 0.42);
            }

            // 2. Pill body + subtle glass rim border
            let d = sdf_round_rect(px, py, cx, cy, hx, hy, r);
            if d < 1.0 {
                let cov = (0.5 - d).clamp(0.0, 1.0);
                // Deep dark glass (#101016 -> #161620 subtle vertical sheen)
                let grad = ((py - pad) / pill_h).clamp(0.0, 1.0);
                let bg_r = 22.0 - grad * 6.0;
                let bg_g = 22.0 - grad * 6.0;
                let bg_b = 30.0 - grad * 7.0;
                blend_premul(pixel, bg_r, bg_g, bg_b, cov * 0.94);

                // Crisp 1px inner border with soft top specular highlight
                if d > -1.35 {
                    let border_cov = cov * (1.0 - ((-d - 0.1).max(0.0) / 1.25).clamp(0.0, 1.0));
                    let rim = 0.18 - grad * 0.10;
                    blend_premul(pixel, 255.0, 255.0, 255.0, border_cov * rim.max(0.06));
                }
            }

            // 3. Clippy violet squircle logo (Option B: bold white "C" ring + emerald nested play mark)
            let ld = sdf_round_rect(px, py, logo_cx, logo_cy, logo_half, logo_half, logo_r);
            if ld < 1.0 {
                let lcov = (0.5 - ld).clamp(0.0, 1.0);
                let lt = (((px - (logo_cx - logo_half)) + (py - (logo_cy - logo_half)))
                    / (logo_half * 4.0))
                    .clamp(0.0, 1.0);
                let lr = 155.0 + (74.0 - 155.0) * lt;
                let lg = 123.0 + (44.0 - 123.0) * lt;
                let lb = 255.0 + (224.0 - 255.0) * lt;
                blend_premul(pixel, lr, lg, lb, lcov);

                // Bold white "C" arc (radius ~7.8, stroke ~2.9, opening to the right +/- 48 deg)
                let dx = px - logo_cx;
                let dy = py - logo_cy;
                let dist = (dx * dx + dy * dy).sqrt();
                let ang = dy.atan2(dx).abs(); // 0 = right, pi = left
                if ang > 0.80 {
                    let ring_d = (dist - 7.6).abs() - 1.55;
                    if ring_d < 1.0 {
                        let rcov = (0.5 - ring_d).clamp(0.0, 1.0) * lcov;
                        blend_premul(pixel, 255.0, 255.0, 255.0, rcov);
                    }
                } else {
                    // Round caps at +/- 0.80 rad
                    let cap_x = logo_cx + 7.6 * 0.80f32.cos();
                    let cap_y1 = logo_cy - 7.6 * 0.80f32.sin();
                    let cap_y2 = logo_cy + 7.6 * 0.80f32.sin();
                    let cd = ((px - cap_x).powi(2) + (py - cap_y1).powi(2))
                        .sqrt()
                        .min(((px - cap_x).powi(2) + (py - cap_y2).powi(2)).sqrt())
                        - 1.55;
                    if cd < 1.0 {
                        let ccov = (0.5 - cd).clamp(0.0, 1.0) * lcov;
                        blend_premul(pixel, 255.0, 255.0, 255.0, ccov);
                    }
                }

                // Supersampled crisp emerald play triangle neatly nestled inside the C
                let mut hits = 0;
                for sy in 0..2 {
                    for sx in 0..2 {
                        let spx = x as f32 + (sx as f32 + 0.5) * 0.5;
                        let spy = y as f32 + (sy as f32 + 0.5) * 0.5;
                        if point_in_triangle(
                            spx,
                            spy,
                            logo_cx - 1.6,
                            logo_cy - 3.6,
                            logo_cx + 4.4,
                            logo_cy,
                            logo_cx - 1.6,
                            logo_cy + 3.6,
                        ) {
                            hits += 1;
                        }
                    }
                }
                if hits > 0 {
                    blend_premul(pixel, 52.0, 211.0, 153.0, (hits as f32 / 4.0) * lcov);
                }
            }
        }
    }
}

/// Shows a sleek, non-distracting, antialiased dark-glass pill overlay with our Clippy logo
/// that glides smoothly into the top-right corner over games and fades out gently.
#[cfg(windows)]
pub fn show_clip_saved_toast(game_name: String, duration_secs: u32, position: ToastPosition) {
    let dur_label = if duration_secs >= 60 && duration_secs % 60 == 0 {
        format!("{}m", duration_secs / 60)
    } else {
        format!("{duration_secs}s")
    };
    show_overlay_toast(
        "Clip Saved".to_string(),
        format!("{game_name} · {dur_label}"),
        position,
    );
}

#[cfg(not(windows))]
pub fn show_clip_saved_toast(_game_name: String, _duration_secs: u32, _position: ToastPosition) {}

#[cfg(windows)]
pub fn show_overlay_toast(heading: String, subtitle: String, position: ToastPosition) {
    std::thread::spawn(move || {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
        use windows::Win32::Graphics::Gdi::{
            CreateCompatibleDC, CreateDIBSection, CreateFontW, DeleteDC, DeleteObject, DrawTextW,
            GetDC, ReleaseDC, SelectObject, SetBkMode, SetTextColor, AC_SRC_ALPHA, AC_SRC_OVER,
            ANTIALIASED_QUALITY, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION,
            DEFAULT_CHARSET, DEFAULT_PITCH, DIB_RGB_COLORS, DT_END_ELLIPSIS, DT_LEFT,
            DT_SINGLELINE, DT_VCENTER, FW_MEDIUM, FW_SEMIBOLD, OUT_DEFAULT_PRECIS, TRANSPARENT,
        };
        use windows::Win32::System::LibraryLoader::GetModuleHandleW;
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetSystemMetrics,
            PeekMessageW, RegisterClassW, ShowWindow, TranslateMessage, UpdateLayeredWindow, MSG,
            PM_REMOVE, SM_CXSCREEN, SM_CYSCREEN, SW_SHOWNOACTIVATE, ULW_ALPHA, WNDCLASSW,
            WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
            WS_POPUP,
        };

        fn to_wide(s: &str) -> Vec<u16> {
            OsStr::new(s).encode_wide().chain(Some(0)).collect()
        }

        const PAD: i32 = 14;
        const PILL_W: i32 = 252;
        const PILL_H: i32 = 52;
        const WIN_W: i32 = PILL_W + PAD * 2;
        const WIN_H: i32 = PILL_H + PAD * 2;
        const MARGIN_X: i32 = 16;
        const MARGIN_Y: i32 = 14;

        unsafe extern "system" fn wnd_proc(
            hwnd: HWND,
            msg: u32,
            wparam: WPARAM,
            lparam: LPARAM,
        ) -> LRESULT {
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }

        unsafe {
            let hinst = GetModuleHandleW(None).unwrap_or_default();
            let class_name = to_wide("ClippyPillToastOverlay");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(wnd_proc),
                hInstance: hinst.into(),
                lpszClassName: PCWSTR(class_name.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);

            let screen_w = GetSystemMetrics(SM_CXSCREEN);
            let screen_h = GetSystemMetrics(SM_CYSCREEN);
            let (base_x, base_y, slide_sign) = match position {
                ToastPosition::TopRight => ((screen_w - WIN_W - MARGIN_X).max(8), MARGIN_Y, -1.0f32),
                ToastPosition::TopLeft => (MARGIN_X, MARGIN_Y, -1.0f32),
                ToastPosition::BottomRight => (
                    (screen_w - WIN_W - MARGIN_X).max(8),
                    (screen_h - WIN_H - MARGIN_Y - 48).max(8),
                    1.0f32,
                ),
                ToastPosition::BottomLeft => (
                    MARGIN_X,
                    (screen_h - WIN_H - MARGIN_Y - 48).max(8),
                    1.0f32,
                ),
            };

            let Ok(hwnd) = CreateWindowExW(
                WS_EX_TOPMOST
                    | WS_EX_TOOLWINDOW
                    | WS_EX_NOACTIVATE
                    | WS_EX_TRANSPARENT
                    | WS_EX_LAYERED,
                PCWSTR(class_name.as_ptr()),
                PCWSTR(to_wide("Clippy").as_ptr()),
                WS_POPUP,
                base_x,
                base_y - 12,
                WIN_W,
                WIN_H,
                None,
                None,
                hinst,
                None,
            ) else {
                return;
            };

            // Build top-down 32-bit premultiplied BGRA DIBSection
            let screen_dc = GetDC(None);
            let mem_dc = CreateCompatibleDC(screen_dc);
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: WIN_W,
                    biHeight: -WIN_H, // top-down
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };

            let mut bits_ptr: *mut std::ffi::c_void = std::ptr::null_mut();
            let Ok(hbmp) = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits_ptr, None, 0)
            else {
                let _ = DeleteDC(mem_dc);
                ReleaseDC(None, screen_dc);
                let _ = DestroyWindow(hwnd);
                return;
            };
            let old_bmp = SelectObject(mem_dc, hbmp);

            let pixel_slice =
                std::slice::from_raw_parts_mut(bits_ptr as *mut u8, (WIN_W * WIN_H * 4) as usize);
            render_pill_backdrop(pixel_slice, WIN_W as usize, WIN_H as usize, PAD as f32);

            // Render crisp text onto a separate temporary DIB so we preserve per-pixel alpha cleanly
            let text_dc = CreateCompatibleDC(screen_dc);
            let mut text_bits: *mut std::ffi::c_void = std::ptr::null_mut();
            if let Ok(text_bmp) =
                CreateDIBSection(text_dc, &bmi, DIB_RGB_COLORS, &mut text_bits, None, 0)
            {
                let old_tbmp = SelectObject(text_dc, text_bmp);
                let text_slice = std::slice::from_raw_parts_mut(
                    text_bits as *mut u8,
                    (WIN_W * WIN_H * 4) as usize,
                );
                text_slice.fill(0);

                SetBkMode(text_dc, TRANSPARENT);
                let font_name = to_wide("Segoe UI Variable Text");
                let title_font = CreateFontW(
                    -14,
                    0,
                    0,
                    0,
                    FW_SEMIBOLD.0 as i32,
                    0,
                    0,
                    0,
                    DEFAULT_CHARSET.0 as u32,
                    OUT_DEFAULT_PRECIS.0 as u32,
                    0,
                    ANTIALIASED_QUALITY.0 as u32,
                    DEFAULT_PITCH.0 as u32,
                    PCWSTR(font_name.as_ptr()),
                );
                let sub_font = CreateFontW(
                    -12,
                    0,
                    0,
                    0,
                    FW_MEDIUM.0 as i32,
                    0,
                    0,
                    0,
                    DEFAULT_CHARSET.0 as u32,
                    OUT_DEFAULT_PRECIS.0 as u32,
                    0,
                    ANTIALIASED_QUALITY.0 as u32,
                    DEFAULT_PITCH.0 as u32,
                    PCWSTR(font_name.as_ptr()),
                );

                // Draw text in pure white on black so luminance = coverage alpha
                SetTextColor(text_dc, COLORREF(0x00FF_FFFF));
                let old_f = SelectObject(text_dc, title_font);

                let mut r1 = RECT {
                    left: PAD + 52,
                    top: PAD + 9,
                    right: PAD + PILL_W - 18,
                    bottom: PAD + 27,
                };
                let mut t1: Vec<u16> = OsStr::new(&heading).encode_wide().collect();
                DrawTextW(
                    text_dc,
                    &mut t1,
                    &mut r1,
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                );

                // Composite title pixels (crisp white)
                for y in (r1.top.max(0))..(r1.bottom.min(WIN_H)) {
                    for x in (r1.left.max(0))..(r1.right.min(WIN_W)) {
                        let idx = ((y * WIN_W + x) * 4) as usize;
                        let cov = text_slice[idx + 1] as f32 / 255.0;
                        if cov > 0.01 {
                            blend_premul(&mut pixel_slice[idx..idx + 4], 255.0, 255.0, 255.0, cov);
                        }
                    }
                }

                text_slice.fill(0);
                SelectObject(text_dc, sub_font);
                let mut r2 = RECT {
                    left: PAD + 52,
                    top: PAD + 27,
                    right: PAD + PILL_W - 18,
                    bottom: PAD + 44,
                };
                let mut t2: Vec<u16> = OsStr::new(&subtitle).encode_wide().collect();
                DrawTextW(
                    text_dc,
                    &mut t2,
                    &mut r2,
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                );

                // Composite subtitle pixels (soft silver-grey #A8A8B8)
                for y in (r2.top.max(0))..(r2.bottom.min(WIN_H)) {
                    for x in (r2.left.max(0))..(r2.right.min(WIN_W)) {
                        let idx = ((y * WIN_W + x) * 4) as usize;
                        let cov = text_slice[idx + 1] as f32 / 255.0;
                        if cov > 0.01 {
                            blend_premul(&mut pixel_slice[idx..idx + 4], 168.0, 168.0, 184.0, cov);
                        }
                    }
                }

                SelectObject(text_dc, old_f);
                let _ = DeleteObject(title_font);
                let _ = DeleteObject(sub_font);
                SelectObject(text_dc, old_tbmp);
                let _ = DeleteObject(text_bmp);
            }
            let _ = DeleteDC(text_dc);

            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);

            let size = SIZE {
                cx: WIN_W,
                cy: WIN_H,
            };
            let src_pt = POINT { x: 0, y: 0 };

            let start = std::time::Instant::now();
            let mut msg = MSG::default();
            const TOTAL_MS: f32 = 4800.0;
            const IN_MS: f32 = 240.0;
            const OUT_START_MS: f32 = 4350.0;

            while (start.elapsed().as_millis() as f32) < TOTAL_MS {
                while PeekMessageW(&mut msg, hwnd, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }

                let t = start.elapsed().as_millis() as f32;
                let (alpha, dy) = if t < IN_MS {
                    let p = (t / IN_MS).clamp(0.0, 1.0);
                    let ease = 1.0 - (1.0 - p).powi(3);
                    ((ease * 255.0) as u8, ((1.0 - ease) * 12.0 * slide_sign) as i32)
                } else if t > OUT_START_MS {
                    let p = ((t - OUT_START_MS) / (TOTAL_MS - OUT_START_MS)).clamp(0.0, 1.0);
                    let ease = p * p;
                    (((1.0 - ease) * 255.0) as u8, (ease * 10.0 * slide_sign) as i32)
                } else {
                    (255u8, 0i32)
                };

                let dst_pt = POINT {
                    x: base_x,
                    y: base_y + dy,
                };
                let blend = BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    BlendFlags: 0,
                    SourceConstantAlpha: alpha,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                };
                let _ = UpdateLayeredWindow(
                    hwnd,
                    screen_dc,
                    Some(&dst_pt),
                    Some(&size),
                    mem_dc,
                    Some(&src_pt),
                    COLORREF(0),
                    Some(&blend),
                    ULW_ALPHA,
                );
                std::thread::sleep(std::time::Duration::from_millis(12));
            }

            SelectObject(mem_dc, old_bmp);
            let _ = DeleteObject(hbmp);
            let _ = DeleteDC(mem_dc);
            ReleaseDC(None, screen_dc);
            let _ = DestroyWindow(hwnd);
        }
    });
}

#[cfg(not(windows))]
pub fn show_overlay_toast(_heading: String, _subtitle: String, _position: ToastPosition) {}

pub struct RecordingIndicatorHandle {
    stop: Arc<AtomicBool>,
}

impl RecordingIndicatorHandle {
    pub fn stop(self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Optional minimal click-through corner pill (`● REC 00:00`) shown only while Long Recording
/// is active and the user opted in.
#[cfg(windows)]
pub fn spawn_recording_indicator(position: ToastPosition) -> RecordingIndicatorHandle {
    let stop = Arc::new(AtomicBool::new(false));
    let stop_c = stop.clone();

    std::thread::spawn(move || {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
        use windows::Win32::Graphics::Gdi::{
            CreateCompatibleDC, CreateDIBSection, CreateFontW, DeleteDC, DeleteObject, DrawTextW,
            GetDC, ReleaseDC, SelectObject, SetBkMode, SetTextColor, AC_SRC_ALPHA, AC_SRC_OVER,
            ANTIALIASED_QUALITY, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION,
            DEFAULT_CHARSET, DEFAULT_PITCH, DIB_RGB_COLORS, DT_LEFT, DT_SINGLELINE, DT_VCENTER,
            FW_SEMIBOLD, OUT_DEFAULT_PRECIS, TRANSPARENT,
        };
        use windows::Win32::System::LibraryLoader::GetModuleHandleW;
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetSystemMetrics,
            PeekMessageW, RegisterClassW, ShowWindow, TranslateMessage, UpdateLayeredWindow, MSG,
            PM_REMOVE, SM_CXSCREEN, SM_CYSCREEN, SW_SHOWNOACTIVATE, ULW_ALPHA, WNDCLASSW,
            WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
            WS_POPUP,
        };

        fn to_wide(s: &str) -> Vec<u16> {
            OsStr::new(s).encode_wide().chain(Some(0)).collect()
        }

        const PAD: i32 = 8;
        const PILL_W: i32 = 114;
        const PILL_H: i32 = 30;
        const WIN_W: i32 = PILL_W + PAD * 2;
        const WIN_H: i32 = PILL_H + PAD * 2;

        unsafe extern "system" fn wnd_proc(
            hwnd: HWND,
            msg: u32,
            wparam: WPARAM,
            lparam: LPARAM,
        ) -> LRESULT {
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }

        unsafe {
            let hinst = GetModuleHandleW(None).unwrap_or_default();
            let class_name = to_wide("ClippyRecIndicatorOverlay");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(wnd_proc),
                hInstance: hinst.into(),
                lpszClassName: PCWSTR(class_name.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);

            let screen_w = GetSystemMetrics(SM_CXSCREEN);
            let screen_h = GetSystemMetrics(SM_CYSCREEN);
            let (base_x, base_y) = match position {
                ToastPosition::TopRight => ((screen_w - WIN_W - 18).max(8), 16),
                ToastPosition::TopLeft => (18, 16),
                ToastPosition::BottomRight => (
                    (screen_w - WIN_W - 18).max(8),
                    (screen_h - WIN_H - 64).max(8),
                ),
                ToastPosition::BottomLeft => (18, (screen_h - WIN_H - 64).max(8)),
            };

            let Ok(hwnd) = CreateWindowExW(
                WS_EX_TOPMOST
                    | WS_EX_TOOLWINDOW
                    | WS_EX_NOACTIVATE
                    | WS_EX_TRANSPARENT
                    | WS_EX_LAYERED,
                PCWSTR(class_name.as_ptr()),
                PCWSTR(to_wide("Clippy REC").as_ptr()),
                WS_POPUP,
                base_x,
                base_y,
                WIN_W,
                WIN_H,
                None,
                None,
                hinst,
                None,
            ) else {
                return;
            };

            let screen_dc = GetDC(None);
            let mem_dc = CreateCompatibleDC(screen_dc);
            let text_dc = CreateCompatibleDC(screen_dc);
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: WIN_W,
                    biHeight: -WIN_H,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };

            let mut bits_ptr: *mut std::ffi::c_void = std::ptr::null_mut();
            let mut text_bits: *mut std::ffi::c_void = std::ptr::null_mut();
            let Ok(hbmp) = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits_ptr, None, 0)
            else {
                let _ = DeleteDC(text_dc);
                let _ = DeleteDC(mem_dc);
                ReleaseDC(None, screen_dc);
                let _ = DestroyWindow(hwnd);
                return;
            };
            let Ok(tbmp) = CreateDIBSection(text_dc, &bmi, DIB_RGB_COLORS, &mut text_bits, None, 0)
            else {
                let _ = DeleteObject(hbmp);
                let _ = DeleteDC(text_dc);
                let _ = DeleteDC(mem_dc);
                ReleaseDC(None, screen_dc);
                let _ = DestroyWindow(hwnd);
                return;
            };
            let old_bmp = SelectObject(mem_dc, hbmp);
            let old_tbmp = SelectObject(text_dc, tbmp);

            let font_name = to_wide("Segoe UI Variable Text");
            let font = CreateFontW(
                -13,
                0,
                0,
                0,
                FW_SEMIBOLD.0 as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET.0 as u32,
                OUT_DEFAULT_PRECIS.0 as u32,
                0,
                ANTIALIASED_QUALITY.0 as u32,
                DEFAULT_PITCH.0 as u32,
                PCWSTR(font_name.as_ptr()),
            );
            SetBkMode(text_dc, TRANSPARENT);
            SetTextColor(text_dc, COLORREF(0x00FF_FFFF));
            let old_font = SelectObject(text_dc, font);

            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);

            let start = std::time::Instant::now();
            let mut msg = MSG::default();
            let size = SIZE { cx: WIN_W, cy: WIN_H };
            let src_pt = POINT { x: 0, y: 0 };
            let dst_pt = POINT { x: base_x, y: base_y };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 245,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };

            while !stop_c.load(Ordering::Relaxed) {
                while PeekMessageW(&mut msg, hwnd, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }

                let elapsed = start.elapsed().as_secs();
                let pulse = (0.55 + 0.45 * (start.elapsed().as_secs_f32() * 3.5).sin()).clamp(0.2, 1.0);
                let label = format!("REC {:02}:{:02}", elapsed / 60, elapsed % 60);

                let pixel_slice = std::slice::from_raw_parts_mut(
                    bits_ptr as *mut u8,
                    (WIN_W * WIN_H * 4) as usize,
                );
                let text_slice = std::slice::from_raw_parts_mut(
                    text_bits as *mut u8,
                    (WIN_W * WIN_H * 4) as usize,
                );

                // Render dark glass pill + pulsing red recording dot
                let cx = WIN_W as f32 * 0.5;
                let cy = WIN_H as f32 * 0.5;
                let hx = PILL_W as f32 * 0.5;
                let hy = PILL_H as f32 * 0.5;
                let dot_cx = PAD as f32 + 16.0;
                let dot_cy = cy;

                for y in 0..WIN_H as usize {
                    for x in 0..WIN_W as usize {
                        let px = x as f32 + 0.5;
                        let py = y as f32 + 0.5;
                        let idx = (y * WIN_W as usize + x) * 4;
                        let px_out = &mut pixel_slice[idx..idx + 4];
                        px_out.fill(0);

                        let d = sdf_round_rect(px, py, cx, cy, hx, hy, hy);
                        if d < 1.0 {
                            let cov = (0.5 - d).clamp(0.0, 1.0);
                            blend_premul(px_out, 18.0, 18.0, 24.0, cov * 0.9);
                            if d > -1.2 {
                                blend_premul(px_out, 244.0, 63.0, 94.0, cov * 0.45);
                            }
                        }

                        let dd = ((px - dot_cx).powi(2) + (py - dot_cy).powi(2)).sqrt() - 4.2;
                        if dd < 1.0 {
                            let dcov = (0.5 - dd).clamp(0.0, 1.0);
                            blend_premul(px_out, 244.0, 63.0, 94.0, dcov * pulse);
                        }
                    }
                }

                text_slice.fill(0);
                let mut r = RECT {
                    left: PAD + 28,
                    top: PAD,
                    right: PAD + PILL_W - 8,
                    bottom: PAD + PILL_H,
                };
                let mut wide_lbl: Vec<u16> = OsStr::new(&label).encode_wide().collect();
                DrawTextW(
                    text_dc,
                    &mut wide_lbl,
                    &mut r,
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                );
                for y in (r.top.max(0))..(r.bottom.min(WIN_H)) {
                    for x in (r.left.max(0))..(r.right.min(WIN_W)) {
                        let idx = ((y * WIN_W + x) * 4) as usize;
                        let cov = text_slice[idx + 1] as f32 / 255.0;
                        if cov > 0.01 {
                            blend_premul(&mut pixel_slice[idx..idx + 4], 255.0, 255.0, 255.0, cov);
                        }
                    }
                }

                let _ = UpdateLayeredWindow(
                    hwnd,
                    screen_dc,
                    Some(&dst_pt),
                    Some(&size),
                    mem_dc,
                    Some(&src_pt),
                    COLORREF(0),
                    Some(&blend),
                    ULW_ALPHA,
                );
                std::thread::sleep(std::time::Duration::from_millis(120));
            }

            SelectObject(text_dc, old_font);
            let _ = DeleteObject(font);
            SelectObject(text_dc, old_tbmp);
            let _ = DeleteObject(tbmp);
            SelectObject(mem_dc, old_bmp);
            let _ = DeleteObject(hbmp);
            let _ = DeleteDC(text_dc);
            let _ = DeleteDC(mem_dc);
            ReleaseDC(None, screen_dc);
            let _ = DestroyWindow(hwnd);
        }
    });

    RecordingIndicatorHandle { stop }
}

#[cfg(not(windows))]
pub fn spawn_recording_indicator(_position: ToastPosition) -> RecordingIndicatorHandle {
    RecordingIndicatorHandle {
        stop: Arc::new(AtomicBool::new(true)),
    }
}
