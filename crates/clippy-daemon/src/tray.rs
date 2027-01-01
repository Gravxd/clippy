use crossbeam_channel::Sender;
use std::process::Command;
use std::sync::Arc;
use tracing::{info, warn};
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

#[derive(Debug, Clone, Copy)]
pub enum TrayAction {
    OpenUi,
    SaveClip,
    TogglePause,
    Quit,
}

fn build_tray_rgba_icon() -> Icon {
    let size = 32u32;
    let mut rgba = vec![0u8; (size * size * 4) as usize];
    for y in 0..size {
        for x in 0..size {
            let idx = ((y * size + x) * 4) as usize;
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            let cx = 16.0f32;
            let cy = 16.0f32;

            // Squircle SDF (half-size 14.5, corner radius 6.5)
            let qx = (px - cx).abs() - 8.0;
            let qy = (py - cy).abs() - 8.0;
            let sd = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - 6.5;
            if sd > 0.6 {
                continue;
            }
            let bg_a = ((0.5 - sd).clamp(0.0, 1.0) * 255.0) as u8;
            let t = ((px + py) / 64.0).clamp(0.0, 1.0);
            let mut r = (155.0 + (74.0 - 155.0) * t) as u8;
            let mut g = (123.0 + (44.0 - 123.0) * t) as u8;
            let mut b = (255.0 + (224.0 - 255.0) * t) as u8;

            // Option B bold white "C" ring + emerald nested play mark
            let dx = px - cx;
            let dy = py - cy;
            let dist = (dx * dx + dy * dy).sqrt();
            let ang = dy.atan2(dx).abs();
            let on_c = if ang > 0.80 {
                (dist - 7.5).abs() <= 1.75
            } else {
                let cap_x = cx + 7.5 * 0.80f32.cos();
                let cap_y1 = cy - 7.5 * 0.80f32.sin();
                let cap_y2 = cy + 7.5 * 0.80f32.sin();
                ((px - cap_x).powi(2) + (py - cap_y1).powi(2)).sqrt() <= 1.75
                    || ((px - cap_x).powi(2) + (py - cap_y2).powi(2)).sqrt() <= 1.75
            };

            let in_play = px >= 14.2
                && px <= 20.6
                && (py - cy).abs() <= ((20.6 - px) * 0.62);

            if on_c {
                r = 255;
                g = 255;
                b = 255;
            } else if in_play {
                r = 52;
                g = 211;
                b = 153;
            }

            rgba[idx] = r;
            rgba[idx + 1] = g;
            rgba[idx + 2] = b;
            rgba[idx + 3] = bg_a;
        }
    }
    Icon::from_rgba(rgba, size, size).expect("valid tray RGBA icon")
}

pub struct TrayHandle {
    _tray: TrayIcon,
}

pub fn create_tray(
    tx: Sender<TrayAction>,
    on_wake: Arc<dyn Fn() + Send + Sync>,
) -> Option<TrayHandle> {
    let menu = Menu::new();
    let open_item = MenuItem::new("Open Clippy", true, None);
    let save_item = MenuItem::new("Save Clip Now", true, None);
    let pause_item = MenuItem::new("Pause / Resume", true, None);
    let quit_item = MenuItem::new("Quit Clippy", true, None);

    let open_id = open_item.id().clone();
    let save_id = save_item.id().clone();
    let pause_id = pause_item.id().clone();
    let quit_id = quit_item.id().clone();

    let _ = menu.append(&open_item);
    let _ = menu.append(&save_item);
    let _ = menu.append(&PredefinedMenuItem::separator());
    let _ = menu.append(&pause_item);
    let _ = menu.append(&PredefinedMenuItem::separator());
    let _ = menu.append(&quit_item);

    let tray = match TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip("Clippy — Ready to Clip")
        .with_icon(build_tray_rgba_icon())
        .build()
    {
        Ok(t) => t,
        Err(e) => {
            warn!("could not create system tray icon: {e}");
            return None;
        }
    };

    std::thread::spawn(move || {
        let rx = MenuEvent::receiver();
        while let Ok(ev) = rx.recv() {
            let action = if ev.id == open_id {
                Some(TrayAction::OpenUi)
            } else if ev.id == save_id {
                Some(TrayAction::SaveClip)
            } else if ev.id == pause_id {
                Some(TrayAction::TogglePause)
            } else if ev.id == quit_id {
                Some(TrayAction::Quit)
            } else {
                None
            };
            if let Some(a) = action {
                if tx.send(a).is_err() {
                    break;
                }
                on_wake();
            }
        }
    });

    info!("system tray initialized");
    Some(TrayHandle { _tray: tray })
}

pub fn launch_ui_executable() {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let ui_exe = dir.join("clippy-ui.exe");
            if ui_exe.exists() {
                let _ = Command::new(ui_exe).spawn();
                return;
            }
        }
    }
    warn!("clippy-ui.exe not found next to daemon binary");
}
