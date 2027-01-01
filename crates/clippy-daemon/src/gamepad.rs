use crate::hotkeys::HotkeyAction;
use crossbeam_channel::Sender;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tracing::info;

#[derive(Debug, Clone, Default)]
struct GamepadCombo {
    button_mask: u16,
    need_lt: bool,
    need_rt: bool,
}

#[cfg(windows)]
fn parse_gamepad_combo(spec: &str) -> Option<GamepadCombo> {
    use windows::Win32::UI::Input::XboxController::{
        XINPUT_GAMEPAD_A, XINPUT_GAMEPAD_B, XINPUT_GAMEPAD_BACK, XINPUT_GAMEPAD_DPAD_DOWN,
        XINPUT_GAMEPAD_DPAD_LEFT, XINPUT_GAMEPAD_DPAD_RIGHT, XINPUT_GAMEPAD_DPAD_UP,
        XINPUT_GAMEPAD_LEFT_SHOULDER, XINPUT_GAMEPAD_LEFT_THUMB, XINPUT_GAMEPAD_RIGHT_SHOULDER,
        XINPUT_GAMEPAD_RIGHT_THUMB, XINPUT_GAMEPAD_START, XINPUT_GAMEPAD_X, XINPUT_GAMEPAD_Y,
    };

    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return None;
    }

    let mut combo = GamepadCombo::default();
    let mut matched_any = false;

    for raw in trimmed.split('+') {
        let tok = raw.trim().to_uppercase();
        match tok.as_str() {
            "LB" | "L1" => {
                combo.button_mask |= XINPUT_GAMEPAD_LEFT_SHOULDER.0;
                matched_any = true;
            }
            "RB" | "R1" => {
                combo.button_mask |= XINPUT_GAMEPAD_RIGHT_SHOULDER.0;
                matched_any = true;
            }
            "LT" | "L2" => {
                combo.need_lt = true;
                matched_any = true;
            }
            "RT" | "R2" => {
                combo.need_rt = true;
                matched_any = true;
            }
            "BACK" | "VIEW" | "SELECT" => {
                combo.button_mask |= XINPUT_GAMEPAD_BACK.0;
                matched_any = true;
            }
            "START" | "MENU" => {
                combo.button_mask |= XINPUT_GAMEPAD_START.0;
                matched_any = true;
            }
            "LS" | "L3" => {
                combo.button_mask |= XINPUT_GAMEPAD_LEFT_THUMB.0;
                matched_any = true;
            }
            "RS" | "R3" => {
                combo.button_mask |= XINPUT_GAMEPAD_RIGHT_THUMB.0;
                matched_any = true;
            }
            "A" => {
                combo.button_mask |= XINPUT_GAMEPAD_A.0;
                matched_any = true;
            }
            "B" => {
                combo.button_mask |= XINPUT_GAMEPAD_B.0;
                matched_any = true;
            }
            "X" => {
                combo.button_mask |= XINPUT_GAMEPAD_X.0;
                matched_any = true;
            }
            "Y" => {
                combo.button_mask |= XINPUT_GAMEPAD_Y.0;
                matched_any = true;
            }
            "DPADUP" | "UP" => {
                combo.button_mask |= XINPUT_GAMEPAD_DPAD_UP.0;
                matched_any = true;
            }
            "DPADDOWN" | "DOWN" => {
                combo.button_mask |= XINPUT_GAMEPAD_DPAD_DOWN.0;
                matched_any = true;
            }
            "DPADLEFT" | "LEFT" => {
                combo.button_mask |= XINPUT_GAMEPAD_DPAD_LEFT.0;
                matched_any = true;
            }
            "DPADRIGHT" | "RIGHT" => {
                combo.button_mask |= XINPUT_GAMEPAD_DPAD_RIGHT.0;
                matched_any = true;
            }
            _ => {}
        }
    }

    if matched_any {
        Some(combo)
    } else {
        None
    }
}

/// Lightweight XInput controller combo listener (polls connected Xbox/XInput controllers every 25ms).
/// Does nothing when no controller hotkey is bound (default).
#[cfg(windows)]
pub fn spawn_gamepad_thread(
    controller_save_clip: String,
    tx: Sender<HotkeyAction>,
    stop_flag: Arc<AtomicBool>,
    on_wake: Arc<dyn Fn() + Send + Sync>,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        use windows::Win32::UI::Input::XboxController::{XInputGetState, XINPUT_STATE};

        let Some(combo) = parse_gamepad_combo(&controller_save_clip) else {
            return;
        };
        info!("listening for controller clip combo: {controller_save_clip}");

        let mut was_pressed = [false; 4];

        while !stop_flag.load(Ordering::Relaxed) {
            for idx in 0..4u32 {
                let mut state = XINPUT_STATE::default();
                let res = unsafe { XInputGetState(idx, &mut state) };
                if res == 0 {
                    let gp = state.Gamepad;
                    let buttons_ok = (gp.wButtons.0 & combo.button_mask) == combo.button_mask;
                    let lt_ok = !combo.need_lt || gp.bLeftTrigger > 120;
                    let rt_ok = !combo.need_rt || gp.bRightTrigger > 120;
                    let pressed = buttons_ok && lt_ok && rt_ok;

                    if pressed && !was_pressed[idx as usize] {
                        let _ = tx.send(HotkeyAction::SaveClip);
                        on_wake();
                    }
                    was_pressed[idx as usize] = pressed;
                } else {
                    was_pressed[idx as usize] = false;
                }
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    })
}

#[cfg(not(windows))]
pub fn spawn_gamepad_thread(
    _controller_save_clip: String,
    _tx: Sender<HotkeyAction>,
    _stop_flag: Arc<AtomicBool>,
    _on_wake: Arc<dyn Fn() + Send + Sync>,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(|| {})
}
