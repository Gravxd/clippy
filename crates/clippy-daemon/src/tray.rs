use crossbeam_channel::Sender;
use std::process::Command;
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
            let cx = x as f32 - 15.5;
            let cy = y as f32 - 15.5;
            let dist = (cx * cx + cy * cy).sqrt();
            if dist <= 14.0 {
                // Accent purple circle (#7c5cff) with white play glyph
                let in_play = x >= 12 && x <= 22 && (y as i32 - 16).abs() <= ((22 - x as i32) * 6 / 10);
                if in_play {
                    rgba[idx] = 255;
                    rgba[idx + 1] = 255;
                    rgba[idx + 2] = 255;
                    rgba[idx + 3] = 255;
                } else {
                    rgba[idx] = 124;
                    rgba[idx + 1] = 92;
                    rgba[idx + 2] = 255;
                    rgba[idx + 3] = 255;
                }
            }
        }
    }
    Icon::from_rgba(rgba, size, size).expect("valid tray RGBA icon")
}

pub struct TrayHandle {
    _tray: TrayIcon,
}

pub fn create_tray(tx: Sender<TrayAction>) -> Option<TrayHandle> {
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
