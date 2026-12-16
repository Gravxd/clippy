use clippy_core::config::{HotkeySettings, HotkeyTriggerMode};
use crossbeam_channel::Sender;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tracing::{info, warn};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyAction {
    SaveClip,
    TakeScreenshot,
    ToggleLongRecording,
    BookmarkMoment,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ParsedBinding {
    ctrl: bool,
    alt: bool,
    shift: bool,
    win: bool,
    vk: u16,
    mode: HotkeyTriggerMode,
    action: HotkeyAction,
}

#[cfg(windows)]
fn parse_hotkey(spec: &str, mode: HotkeyTriggerMode, action: HotkeyAction) -> Option<ParsedBinding> {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        VK_BACK, VK_DELETE, VK_END, VK_F1, VK_F10, VK_F11, VK_F12, VK_F2, VK_F3, VK_F4, VK_F5,
        VK_F6, VK_F7, VK_F8, VK_F9, VK_HOME, VK_INSERT, VK_LBUTTON, VK_MBUTTON, VK_NEXT,
        VK_NUMPAD0, VK_NUMPAD1, VK_NUMPAD2, VK_NUMPAD3, VK_NUMPAD4, VK_NUMPAD5, VK_NUMPAD6,
        VK_NUMPAD7, VK_NUMPAD8, VK_NUMPAD9, VK_OEM_1, VK_OEM_2, VK_OEM_3, VK_OEM_4, VK_OEM_5,
        VK_OEM_6, VK_OEM_7, VK_OEM_COMMA, VK_OEM_MINUS, VK_OEM_PERIOD, VK_OEM_PLUS, VK_PAUSE,
        VK_PRIOR, VK_RBUTTON, VK_RETURN, VK_SNAPSHOT, VK_SPACE, VK_TAB, VK_XBUTTON1, VK_XBUTTON2,
    };

    let mut ctrl = false;
    let mut alt = false;
    let mut shift = false;
    let mut win = false;
    let mut vk: Option<u16> = None;

    for raw in spec.split('+') {
        let token = raw.trim().to_uppercase();
        match token.as_str() {
            "CTRL" | "CONTROL" => ctrl = true,
            "ALT" => alt = true,
            "SHIFT" => shift = true,
            "WIN" | "SUPER" | "META" => win = true,
            "F1" => vk = Some(VK_F1.0),
            "F2" => vk = Some(VK_F2.0),
            "F3" => vk = Some(VK_F3.0),
            "F4" => vk = Some(VK_F4.0),
            "F5" => vk = Some(VK_F5.0),
            "F6" => vk = Some(VK_F6.0),
            "F7" => vk = Some(VK_F7.0),
            "F8" => vk = Some(VK_F8.0),
            "F9" => vk = Some(VK_F9.0),
            "F10" => vk = Some(VK_F10.0),
            "F11" => vk = Some(VK_F11.0),
            "F12" => vk = Some(VK_F12.0),
            "INSERT" | "INS" => vk = Some(VK_INSERT.0),
            "DELETE" | "DEL" => vk = Some(VK_DELETE.0),
            "HOME" => vk = Some(VK_HOME.0),
            "END" => vk = Some(VK_END.0),
            "PAGEUP" => vk = Some(VK_PRIOR.0),
            "PAGEDOWN" => vk = Some(VK_NEXT.0),
            "PAUSE" => vk = Some(VK_PAUSE.0),
            "PRINTSCREEN" | "PRTSC" => vk = Some(VK_SNAPSHOT.0),
            "SPACE" => vk = Some(VK_SPACE.0),
            "TAB" => vk = Some(VK_TAB.0),
            "ENTER" => vk = Some(VK_RETURN.0),
            "BACKSPACE" => vk = Some(VK_BACK.0),
            "`" | "~" | "BACKQUOTE" => vk = Some(VK_OEM_3.0),
            "-" | "MINUS" => vk = Some(VK_OEM_MINUS.0),
            "=" | "EQUAL" => vk = Some(VK_OEM_PLUS.0),
            "[" | "BRACKETLEFT" => vk = Some(VK_OEM_4.0),
            "]" | "BRACKETRIGHT" => vk = Some(VK_OEM_6.0),
            "\\" | "BACKSLASH" => vk = Some(VK_OEM_5.0),
            ";" | "SEMICOLON" => vk = Some(VK_OEM_1.0),
            "'" | "QUOTE" => vk = Some(VK_OEM_7.0),
            "," | "COMMA" => vk = Some(VK_OEM_COMMA.0),
            "." | "PERIOD" => vk = Some(VK_OEM_PERIOD.0),
            "/" | "SLASH" => vk = Some(VK_OEM_2.0),
            "NUMPAD0" => vk = Some(VK_NUMPAD0.0),
            "NUMPAD1" => vk = Some(VK_NUMPAD1.0),
            "NUMPAD2" => vk = Some(VK_NUMPAD2.0),
            "NUMPAD3" => vk = Some(VK_NUMPAD3.0),
            "NUMPAD4" => vk = Some(VK_NUMPAD4.0),
            "NUMPAD5" => vk = Some(VK_NUMPAD5.0),
            "NUMPAD6" => vk = Some(VK_NUMPAD6.0),
            "NUMPAD7" => vk = Some(VK_NUMPAD7.0),
            "NUMPAD8" => vk = Some(VK_NUMPAD8.0),
            "NUMPAD9" => vk = Some(VK_NUMPAD9.0),
            "MOUSE1" | "LMB" | "LEFTCLICK" => vk = Some(VK_LBUTTON.0),
            "MOUSE2" | "RMB" | "RIGHTCLICK" => vk = Some(VK_RBUTTON.0),
            "MOUSE3" | "MMB" | "MIDDLECLICK" => vk = Some(VK_MBUTTON.0),
            "MOUSE4" | "XBUTTON1" | "MOUSEBACK" => vk = Some(VK_XBUTTON1.0),
            "MOUSE5" | "XBUTTON2" | "MOUSEFORWARD" => vk = Some(VK_XBUTTON2.0),
            s if s.len() == 1 => {
                let ch = s.chars().next().unwrap();
                if ch.is_ascii_alphanumeric() {
                    vk = Some(ch as u16);
                }
            }
            _ => {}
        }
    }

    vk.map(|vk| ParsedBinding {
        ctrl,
        alt,
        shift,
        win,
        vk,
        mode,
        action,
    })
}

/// Global keyboard listener using Win32 Raw Input (`RIDEV_INPUTSINK`).
/// Unlike `RegisterHotKey`, Raw Input works for ALL keys (including F12!),
/// never collides with Steam/Windows/other apps, never uses hooks, and works in fullscreen games.
#[cfg(windows)]
pub fn spawn_hotkey_thread(
    hotkeys: HotkeySettings,
    tx: Sender<HotkeyAction>,
    stop_flag: Arc<AtomicBool>,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        use std::collections::{HashMap, HashSet};
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
        use windows::Win32::System::LibraryLoader::GetModuleHandleW;
        use windows::Win32::UI::Input::KeyboardAndMouse::{
            GetAsyncKeyState, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
        };
        use windows::Win32::UI::Input::{
            GetRawInputData, RegisterRawInputDevices, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE,
            RAWINPUTHEADER, RIDEV_INPUTSINK, RID_INPUT, RIM_TYPEKEYBOARD, RIM_TYPEMOUSE,
        };
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetWindowLongPtrW,
            PeekMessageW, RegisterClassW, SetWindowLongPtrW, GWLP_USERDATA, HWND_MESSAGE, MSG,
            PM_REMOVE, RI_KEY_BREAK, RI_MOUSE_BUTTON_4_DOWN, RI_MOUSE_BUTTON_4_UP,
            RI_MOUSE_BUTTON_5_DOWN, RI_MOUSE_BUTTON_5_UP, RI_MOUSE_LEFT_BUTTON_DOWN,
            RI_MOUSE_LEFT_BUTTON_UP, RI_MOUSE_MIDDLE_BUTTON_DOWN, RI_MOUSE_MIDDLE_BUTTON_UP,
            RI_MOUSE_RIGHT_BUTTON_DOWN, RI_MOUSE_RIGHT_BUTTON_UP, WM_INPUT, WNDCLASSW,
        };

        struct HookState {
            bindings: Vec<ParsedBinding>,
            pressed_vks: HashSet<u16>,
            /// Tracks held keys waiting to cross the hold threshold (~450ms)
            hold_pending: HashMap<u16, (Instant, HotkeyAction)>,
            tx: Sender<HotkeyAction>,
        }

        let mut bindings = Vec::new();
        let mut push_unique = |b: ParsedBinding| {
            let dup = bindings.iter().any(|existing: &ParsedBinding| {
                existing.action == b.action
                    && existing.vk == b.vk
                    && existing.ctrl == b.ctrl
                    && existing.alt == b.alt
                    && existing.shift == b.shift
                    && existing.win == b.win
            });
            if !dup {
                bindings.push(b);
            }
        };

        if let Some(b) = parse_hotkey(
            &hotkeys.save_clip,
            HotkeyTriggerMode::Tap,
            HotkeyAction::SaveClip,
        ) {
            info!("listening for global keybind [save_clip] = {}", hotkeys.save_clip);
            push_unique(b);
        }
        for extra in &hotkeys.save_clip_extra {
            if let Some(b) = parse_hotkey(extra, HotkeyTriggerMode::Tap, HotkeyAction::SaveClip) {
                info!("listening for global keybind [save_clip_extra] = {}", extra);
                push_unique(b);
            }
        }
        if let Some(b) = parse_hotkey(
            &hotkeys.long_recording,
            hotkeys.long_recording_mode,
            HotkeyAction::ToggleLongRecording,
        ) {
            info!(
                "listening for global keybind [long_recording] = {} ({:?})",
                hotkeys.long_recording, hotkeys.long_recording_mode
            );
            push_unique(b);
        }
        if let Some(b) = parse_hotkey(
            &hotkeys.take_screenshot,
            HotkeyTriggerMode::Tap,
            HotkeyAction::TakeScreenshot,
        ) {
            info!(
                "listening for global keybind [take_screenshot] = {}",
                hotkeys.take_screenshot
            );
            push_unique(b);
        }
        if let Some(b) = parse_hotkey(
            &hotkeys.bookmark_moment,
            HotkeyTriggerMode::Tap,
            HotkeyAction::BookmarkMoment,
        ) {
            info!(
                "listening for global keybind [bookmark_moment] = {}",
                hotkeys.bookmark_moment
            );
            push_unique(b);
        }

        let has_mouse_binding = bindings.iter().any(|b| matches!(b.vk, 0x01 | 0x02 | 0x04 | 0x05 | 0x06));

        let mut state = Box::new(HookState {
            bindings,
            pressed_vks: HashSet::new(),
            hold_pending: HashMap::new(),
            tx,
        });

        unsafe fn handle_vk_event(st: &mut HookState, vk: u16, is_up: bool) {
            if is_up {
                st.pressed_vks.remove(&vk);
                st.hold_pending.remove(&vk);
            } else if st.pressed_vks.insert(vk) {
                let ctrl = (GetAsyncKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0;
                let alt = (GetAsyncKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0;
                let shift = (GetAsyncKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0;
                let win = ((GetAsyncKeyState(VK_LWIN.0 as i32) as u16
                    | GetAsyncKeyState(VK_RWIN.0 as i32) as u16)
                    & 0x8000)
                    != 0;

                for b in &st.bindings {
                    if b.vk == vk
                        && b.ctrl == ctrl
                        && b.alt == alt
                        && b.shift == shift
                        && b.win == win
                    {
                        match b.mode {
                            HotkeyTriggerMode::Tap => {
                                let _ = st.tx.send(b.action);
                            }
                            HotkeyTriggerMode::Hold => {
                                st.hold_pending.insert(vk, (Instant::now(), b.action));
                            }
                        }
                    }
                }
            }
        }

        unsafe extern "system" fn wnd_proc(
            hwnd: HWND,
            msg: u32,
            wparam: WPARAM,
            lparam: LPARAM,
        ) -> LRESULT {
            if msg == WM_INPUT {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut HookState;
                if !ptr.is_null() {
                    let st = &mut *ptr;
                    let mut size = 0u32;
                    let header_size = std::mem::size_of::<RAWINPUTHEADER>() as u32;
                    let _ = GetRawInputData(
                        HRAWINPUT(lparam.0 as *mut _),
                        RID_INPUT,
                        None,
                        &mut size,
                        header_size,
                    );
                    if size as usize >= std::mem::size_of::<RAWINPUTHEADER>() && size <= 1024 {
                        let mut buf = vec![0u8; size as usize];
                        let read = GetRawInputData(
                            HRAWINPUT(lparam.0 as *mut _),
                            RID_INPUT,
                            Some(buf.as_mut_ptr() as *mut _),
                            &mut size,
                            header_size,
                        );
                        if read != u32::MAX {
                            let raw = &*(buf.as_ptr() as *const RAWINPUT);
                            if raw.header.dwType == RIM_TYPEKEYBOARD.0 {
                                let kb = raw.data.keyboard;
                                let vk = kb.VKey;
                                let is_up = (kb.Flags as u32 & RI_KEY_BREAK) != 0;
                                handle_vk_event(st, vk, is_up);
                            } else if raw.header.dwType == RIM_TYPEMOUSE.0 {
                                let btn_flags = raw.data.mouse.Anonymous.Anonymous.usButtonFlags as u32;
                                if btn_flags != 0 {
                                    const MAP: [(u32, u32, u16); 5] = [
                                        (RI_MOUSE_LEFT_BUTTON_DOWN, RI_MOUSE_LEFT_BUTTON_UP, 0x01),
                                        (RI_MOUSE_RIGHT_BUTTON_DOWN, RI_MOUSE_RIGHT_BUTTON_UP, 0x02),
                                        (RI_MOUSE_MIDDLE_BUTTON_DOWN, RI_MOUSE_MIDDLE_BUTTON_UP, 0x04),
                                        (RI_MOUSE_BUTTON_4_DOWN, RI_MOUSE_BUTTON_4_UP, 0x05),
                                        (RI_MOUSE_BUTTON_5_DOWN, RI_MOUSE_BUTTON_5_UP, 0x06),
                                    ];
                                    for (down, up, vk) in MAP {
                                        if (btn_flags & down) != 0 {
                                            handle_vk_event(st, vk, false);
                                        }
                                        if (btn_flags & up) != 0 {
                                            handle_vk_event(st, vk, true);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }

        unsafe {
            let hinst = GetModuleHandleW(None).unwrap_or_default();
            let class_name: Vec<u16> = OsStr::new("ClippyRawInputSink")
                .encode_wide()
                .chain(Some(0))
                .collect();
            let wc = WNDCLASSW {
                lpfnWndProc: Some(wnd_proc),
                hInstance: hinst.into(),
                lpszClassName: PCWSTR(class_name.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);

            let Ok(hwnd) = CreateWindowExW(
                Default::default(),
                PCWSTR(class_name.as_ptr()),
                PCWSTR(class_name.as_ptr()),
                Default::default(),
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                None,
                hinst,
                None,
            ) else {
                warn!("failed creating Raw Input message window for hotkeys");
                return;
            };

            SetWindowLongPtrW(
                hwnd,
                GWLP_USERDATA,
                &mut *state as *mut HookState as isize,
            );

            let mut rids = vec![RAWINPUTDEVICE {
                usUsagePage: 0x01, // Generic Desktop Controls
                usUsage: 0x06,     // Keyboard
                dwFlags: RIDEV_INPUTSINK,
                hwndTarget: hwnd,
            }];
            if has_mouse_binding {
                rids.push(RAWINPUTDEVICE {
                    usUsagePage: 0x01, // Generic Desktop Controls
                    usUsage: 0x02,     // Mouse
                    dwFlags: RIDEV_INPUTSINK,
                    hwndTarget: hwnd,
                });
            }
            if let Err(e) = RegisterRawInputDevices(&rids, std::mem::size_of::<RAWINPUTDEVICE>() as u32)
            {
                warn!("RegisterRawInputDevices failed: {e}");
                let _ = DestroyWindow(hwnd);
                return;
            }

            let mut msg = MSG::default();
            const HOLD_THRESHOLD: Duration = Duration::from_millis(450);
            while !stop_flag.load(Ordering::Relaxed) {
                while PeekMessageW(&mut msg, hwnd, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&msg);
                }
                // Fire any held keybinds that crossed the hold threshold
                let fired: Vec<u16> = state
                    .hold_pending
                    .iter()
                    .filter(|(_, (started, _))| started.elapsed() >= HOLD_THRESHOLD)
                    .map(|(&vk, _)| vk)
                    .collect();
                for vk in fired {
                    if let Some((_, action)) = state.hold_pending.remove(&vk) {
                        let _ = state.tx.send(action);
                    }
                }
                std::thread::sleep(Duration::from_millis(12));
            }

            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            let _ = DestroyWindow(hwnd);
        }
    })
}

#[cfg(not(windows))]
pub fn spawn_hotkey_thread(
    _hotkeys: HotkeySettings,
    _tx: Sender<HotkeyAction>,
    _stop_flag: Arc<AtomicBool>,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(|| {})
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn parses_win_alt_s_and_standard_hotkeys() {
        let b = parse_hotkey("Win+Alt+S", HotkeyTriggerMode::Tap, HotkeyAction::TakeScreenshot)
            .expect("Win+Alt+S should parse");
        assert!(b.win);
        assert!(b.alt);
        assert!(!b.ctrl);
        assert!(!b.shift);
        assert_eq!(b.vk, b'S' as u16);

        let f12 = parse_hotkey("F12", HotkeyTriggerMode::Tap, HotkeyAction::SaveClip)
            .expect("F12 should parse");
        assert!(!f12.win && !f12.ctrl && !f12.alt && !f12.shift);

        let combo = parse_hotkey(
            "Ctrl+Shift+1",
            HotkeyTriggerMode::Hold,
            HotkeyAction::ToggleLongRecording,
        )
        .expect("Ctrl+Shift+1 should parse");
        assert!(combo.ctrl && combo.shift && !combo.alt && !combo.win);
        assert_eq!(combo.vk, b'1' as u16);

        assert!(parse_hotkey("", HotkeyTriggerMode::Tap, HotkeyAction::BookmarkMoment).is_none());

        let m4 = parse_hotkey("Mouse4", HotkeyTriggerMode::Tap, HotkeyAction::SaveClip)
            .expect("Mouse4 should parse");
        assert_eq!(m4.vk, 0x05);
        assert!(!m4.ctrl && !m4.alt && !m4.shift && !m4.win);

        let cm5 = parse_hotkey("Ctrl+Mouse5", HotkeyTriggerMode::Hold, HotkeyAction::ToggleLongRecording)
            .expect("Ctrl+Mouse5 should parse");
        assert!(cm5.ctrl);
        assert_eq!(cm5.vk, 0x06);
    }
}
