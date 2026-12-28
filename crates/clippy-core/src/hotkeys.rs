use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParsedKeybind {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    pub vk: u16,
}

#[cfg(windows)]
pub fn parse_key_name(token: &str) -> Option<u16> {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        VK_ADD, VK_APPS, VK_BACK, VK_CAPITAL, VK_DECIMAL, VK_DELETE, VK_DIVIDE, VK_DOWN, VK_END,
        VK_F1, VK_F10, VK_F11, VK_F12, VK_F13, VK_F14, VK_F15, VK_F16, VK_F17, VK_F18, VK_F19,
        VK_F2, VK_F20, VK_F21, VK_F22, VK_F23, VK_F24, VK_F3, VK_F4, VK_F5, VK_F6, VK_F7, VK_F8,
        VK_F9, VK_HOME, VK_INSERT, VK_LBUTTON, VK_LEFT, VK_MBUTTON, VK_MULTIPLY, VK_NEXT,
        VK_NUMLOCK, VK_NUMPAD0, VK_NUMPAD1, VK_NUMPAD2, VK_NUMPAD3, VK_NUMPAD4, VK_NUMPAD5,
        VK_NUMPAD6, VK_NUMPAD7, VK_NUMPAD8, VK_NUMPAD9, VK_OEM_1, VK_OEM_102, VK_OEM_2, VK_OEM_3,
        VK_OEM_4, VK_OEM_5, VK_OEM_6, VK_OEM_7, VK_OEM_8, VK_OEM_COMMA, VK_OEM_MINUS,
        VK_OEM_PERIOD, VK_OEM_PLUS, VK_PAUSE, VK_PRIOR, VK_RBUTTON, VK_RETURN, VK_RIGHT, VK_SCROLL,
        VK_SNAPSHOT, VK_SPACE, VK_SUBTRACT, VK_TAB, VK_UP, VK_XBUTTON1, VK_XBUTTON2,
    };

    let upper = token.trim().to_uppercase();
    match upper.as_str() {
        "F1" => Some(VK_F1.0),
        "F2" => Some(VK_F2.0),
        "F3" => Some(VK_F3.0),
        "F4" => Some(VK_F4.0),
        "F5" => Some(VK_F5.0),
        "F6" => Some(VK_F6.0),
        "F7" => Some(VK_F7.0),
        "F8" => Some(VK_F8.0),
        "F9" => Some(VK_F9.0),
        "F10" => Some(VK_F10.0),
        "F11" => Some(VK_F11.0),
        "F12" => Some(VK_F12.0),
        "F13" => Some(VK_F13.0),
        "F14" => Some(VK_F14.0),
        "F15" => Some(VK_F15.0),
        "F16" => Some(VK_F16.0),
        "F17" => Some(VK_F17.0),
        "F18" => Some(VK_F18.0),
        "F19" => Some(VK_F19.0),
        "F20" => Some(VK_F20.0),
        "F21" => Some(VK_F21.0),
        "F22" => Some(VK_F22.0),
        "F23" => Some(VK_F23.0),
        "F24" => Some(VK_F24.0),
        "INSERT" | "INS" => Some(VK_INSERT.0),
        "DELETE" | "DEL" => Some(VK_DELETE.0),
        "HOME" => Some(VK_HOME.0),
        "END" => Some(VK_END.0),
        "PAGEUP" | "PGUP" => Some(VK_PRIOR.0),
        "PAGEDOWN" | "PGDN" => Some(VK_NEXT.0),
        "PAUSE" => Some(VK_PAUSE.0),
        "PRINTSCREEN" | "PRTSC" => Some(VK_SNAPSHOT.0),
        "SCROLLLOCK" => Some(VK_SCROLL.0),
        "CAPSLOCK" => Some(VK_CAPITAL.0),
        "NUMLOCK" => Some(VK_NUMLOCK.0),
        "ARROWUP" | "UP" => Some(VK_UP.0),
        "ARROWDOWN" | "DOWN" => Some(VK_DOWN.0),
        "ARROWLEFT" | "LEFT" => Some(VK_LEFT.0),
        "ARROWRIGHT" | "RIGHT" => Some(VK_RIGHT.0),
        "SPACE" => Some(VK_SPACE.0),
        "TAB" => Some(VK_TAB.0),
        "ENTER" | "NUMPADENTER" => Some(VK_RETURN.0),
        "BACKSPACE" => Some(VK_BACK.0),
        "`" | "~" | "BACKQUOTE" => Some(VK_OEM_3.0),
        "-" | "MINUS" => Some(VK_OEM_MINUS.0),
        "=" | "EQUAL" => Some(VK_OEM_PLUS.0),
        "[" | "BRACKETLEFT" => Some(VK_OEM_4.0),
        "]" | "BRACKETRIGHT" => Some(VK_OEM_6.0),
        "\\" | "BACKSLASH" => Some(VK_OEM_5.0),
        "INTLBACKSLASH" | "OEM102" => Some(VK_OEM_102.0),
        "OEM8" => Some(VK_OEM_8.0),
        "MENU" | "CONTEXTMENU" => Some(VK_APPS.0),
        ";" | "SEMICOLON" => Some(VK_OEM_1.0),
        "'" | "QUOTE" => Some(VK_OEM_7.0),
        "," | "COMMA" => Some(VK_OEM_COMMA.0),
        "." | "PERIOD" => Some(VK_OEM_PERIOD.0),
        "/" | "SLASH" => Some(VK_OEM_2.0),
        "NUMPAD0" => Some(VK_NUMPAD0.0),
        "NUMPAD1" => Some(VK_NUMPAD1.0),
        "NUMPAD2" => Some(VK_NUMPAD2.0),
        "NUMPAD3" => Some(VK_NUMPAD3.0),
        "NUMPAD4" => Some(VK_NUMPAD4.0),
        "NUMPAD5" => Some(VK_NUMPAD5.0),
        "NUMPAD6" => Some(VK_NUMPAD6.0),
        "NUMPAD7" => Some(VK_NUMPAD7.0),
        "NUMPAD8" => Some(VK_NUMPAD8.0),
        "NUMPAD9" => Some(VK_NUMPAD9.0),
        "NUMPADMULTIPLY" | "NUMPAD*" | "NUMPAD *" | "*" => Some(VK_MULTIPLY.0),
        "NUMPADADD" | "NUMPAD+" | "NUMPAD +" | "+" => Some(VK_ADD.0),
        "NUMPADSUBTRACT" | "NUMPAD-" | "NUMPAD -" => Some(VK_SUBTRACT.0),
        "NUMPADDECIMAL" | "NUMPAD." | "NUMPAD ." => Some(VK_DECIMAL.0),
        "NUMPADDIVIDE" | "NUMPAD/" | "NUMPAD /" => Some(VK_DIVIDE.0),
        "MOUSE1" | "LMB" | "LEFTCLICK" => Some(VK_LBUTTON.0),
        "MOUSE2" | "RMB" | "RIGHTCLICK" => Some(VK_RBUTTON.0),
        "MOUSE3" | "MMB" | "MIDDLECLICK" => Some(VK_MBUTTON.0),
        "MOUSE4" | "XBUTTON1" | "MOUSEBACK" => Some(VK_XBUTTON1.0),
        "MOUSE5" | "XBUTTON2" | "MOUSEFORWARD" => Some(VK_XBUTTON2.0),
        s if s.len() == 1 => {
            let ch = s.chars().next()?;
            if ch.is_ascii_alphanumeric() {
                Some(ch as u16)
            } else {
                None
            }
        }
        _ => None,
    }
}

#[cfg(windows)]
pub fn parse_keybind_spec(spec: &str) -> Option<ParsedKeybind> {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return None;
    }

    let mut ctrl = false;
    let mut alt = false;
    let mut shift = false;
    let mut win = false;
    let mut vk: Option<u16> = None;

    // Normalize legacy "+" / "Numpad+" / "Numpad +" before splitting on '+' (case-insensitive).
    let upper = trimmed.to_uppercase();
    let normalized = if upper == "+" {
        "NUMPADADD".to_string()
    } else if let Some(prefix) = upper.strip_suffix("++") {
        format!("{prefix}+NUMPADADD")
    } else {
        upper
            .replace("NUMPAD +", "NUMPADADD")
            .replace("NUMPAD+", "NUMPADADD")
    };

    for raw in normalized.split('+') {
        let token = raw.trim();
        if token.is_empty() {
            continue;
        }
        match token {
            "CTRL" | "CONTROL" => ctrl = true,
            "ALT" => alt = true,
            "SHIFT" => shift = true,
            "WIN" | "SUPER" | "META" => win = true,
            _ => {
                if let Some(code) = parse_key_name(token) {
                    vk = Some(code);
                }
            }
        }
    }

    vk.map(|vk| ParsedKeybind {
        ctrl,
        alt,
        shift,
        win,
        vk,
    })
}

#[cfg(windows)]
pub fn vk_to_key_name(vk: u16) -> Option<String> {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        VK_ADD, VK_APPS, VK_BACK, VK_CAPITAL, VK_CONTROL, VK_DECIMAL, VK_DELETE, VK_DIVIDE,
        VK_DOWN, VK_END, VK_ESCAPE, VK_F1, VK_F10, VK_F11, VK_F12, VK_F13, VK_F14, VK_F15, VK_F16,
        VK_F17, VK_F18, VK_F19, VK_F2, VK_F20, VK_F21, VK_F22, VK_F23, VK_F24, VK_F3, VK_F4,
        VK_F5, VK_F6, VK_F7, VK_F8, VK_F9, VK_HOME, VK_INSERT, VK_LBUTTON, VK_LCONTROL, VK_LEFT,
        VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MBUTTON, VK_MENU, VK_MULTIPLY, VK_NEXT, VK_NUMLOCK,
        VK_NUMPAD0, VK_NUMPAD1, VK_NUMPAD2, VK_NUMPAD3, VK_NUMPAD4, VK_NUMPAD5, VK_NUMPAD6,
        VK_NUMPAD7, VK_NUMPAD8, VK_NUMPAD9, VK_OEM_1, VK_OEM_102, VK_OEM_2, VK_OEM_3, VK_OEM_4,
        VK_OEM_5, VK_OEM_6, VK_OEM_7, VK_OEM_8, VK_OEM_COMMA, VK_OEM_MINUS, VK_OEM_PERIOD,
        VK_OEM_PLUS, VK_PAUSE, VK_PRIOR, VK_RBUTTON, VK_RCONTROL, VK_RETURN, VK_RIGHT, VK_RMENU,
        VK_RSHIFT, VK_RWIN, VK_SCROLL, VK_SHIFT, VK_SNAPSHOT, VK_SPACE, VK_SUBTRACT, VK_TAB, VK_UP,
        VK_XBUTTON1, VK_XBUTTON2,
    };

    // Never emit modifier keys or Escape as standalone primary keys
    if vk == VK_SHIFT.0
        || vk == VK_LSHIFT.0
        || vk == VK_RSHIFT.0
        || vk == VK_CONTROL.0
        || vk == VK_LCONTROL.0
        || vk == VK_RCONTROL.0
        || vk == VK_MENU.0
        || vk == VK_LMENU.0
        || vk == VK_RMENU.0
        || vk == VK_LWIN.0
        || vk == VK_RWIN.0
        || vk == VK_ESCAPE.0
    {
        return None;
    }

    if (b'A' as u16..=b'Z' as u16).contains(&vk) || (b'0' as u16..=b'9' as u16).contains(&vk) {
        return Some((vk as u8 as char).to_string());
    }

    let name = match vk {
        x if x == VK_F1.0 => "F1",
        x if x == VK_F2.0 => "F2",
        x if x == VK_F3.0 => "F3",
        x if x == VK_F4.0 => "F4",
        x if x == VK_F5.0 => "F5",
        x if x == VK_F6.0 => "F6",
        x if x == VK_F7.0 => "F7",
        x if x == VK_F8.0 => "F8",
        x if x == VK_F9.0 => "F9",
        x if x == VK_F10.0 => "F10",
        x if x == VK_F11.0 => "F11",
        x if x == VK_F12.0 => "F12",
        x if x == VK_F13.0 => "F13",
        x if x == VK_F14.0 => "F14",
        x if x == VK_F15.0 => "F15",
        x if x == VK_F16.0 => "F16",
        x if x == VK_F17.0 => "F17",
        x if x == VK_F18.0 => "F18",
        x if x == VK_F19.0 => "F19",
        x if x == VK_F20.0 => "F20",
        x if x == VK_F21.0 => "F21",
        x if x == VK_F22.0 => "F22",
        x if x == VK_F23.0 => "F23",
        x if x == VK_F24.0 => "F24",
        x if x == VK_NUMPAD0.0 => "Numpad0",
        x if x == VK_NUMPAD1.0 => "Numpad1",
        x if x == VK_NUMPAD2.0 => "Numpad2",
        x if x == VK_NUMPAD3.0 => "Numpad3",
        x if x == VK_NUMPAD4.0 => "Numpad4",
        x if x == VK_NUMPAD5.0 => "Numpad5",
        x if x == VK_NUMPAD6.0 => "Numpad6",
        x if x == VK_NUMPAD7.0 => "Numpad7",
        x if x == VK_NUMPAD8.0 => "Numpad8",
        x if x == VK_NUMPAD9.0 => "Numpad9",
        x if x == VK_MULTIPLY.0 => "NumpadMultiply",
        x if x == VK_ADD.0 => "NumpadAdd",
        x if x == VK_SUBTRACT.0 => "NumpadSubtract",
        x if x == VK_DECIMAL.0 => "NumpadDecimal",
        x if x == VK_DIVIDE.0 => "NumpadDivide",
        x if x == VK_INSERT.0 => "Insert",
        x if x == VK_DELETE.0 => "Delete",
        x if x == VK_HOME.0 => "Home",
        x if x == VK_END.0 => "End",
        x if x == VK_PRIOR.0 => "PageUp",
        x if x == VK_NEXT.0 => "PageDown",
        x if x == VK_PAUSE.0 => "Pause",
        x if x == VK_SNAPSHOT.0 => "PrintScreen",
        x if x == VK_SCROLL.0 => "ScrollLock",
        x if x == VK_CAPITAL.0 => "CapsLock",
        x if x == VK_NUMLOCK.0 => "NumLock",
        x if x == VK_UP.0 => "ArrowUp",
        x if x == VK_DOWN.0 => "ArrowDown",
        x if x == VK_LEFT.0 => "ArrowLeft",
        x if x == VK_RIGHT.0 => "ArrowRight",
        x if x == VK_SPACE.0 => "Space",
        x if x == VK_TAB.0 => "Tab",
        x if x == VK_RETURN.0 => "Enter",
        x if x == VK_BACK.0 => "Backspace",
        x if x == VK_OEM_3.0 => "Backquote",
        x if x == VK_OEM_MINUS.0 => "-",
        x if x == VK_OEM_PLUS.0 => "=",
        x if x == VK_OEM_4.0 => "[",
        x if x == VK_OEM_6.0 => "]",
        x if x == VK_OEM_5.0 => "\\",
        x if x == VK_OEM_102.0 => "IntlBackslash",
        x if x == VK_OEM_8.0 => "Oem8",
        x if x == VK_APPS.0 => "Menu",
        x if x == VK_OEM_1.0 => ";",
        x if x == VK_OEM_7.0 => "'",
        x if x == VK_OEM_COMMA.0 => ",",
        x if x == VK_OEM_PERIOD.0 => ".",
        x if x == VK_OEM_2.0 => "/",
        x if x == VK_LBUTTON.0 => "Mouse1",
        x if x == VK_RBUTTON.0 => "Mouse2",
        x if x == VK_MBUTTON.0 => "Mouse3",
        x if x == VK_XBUTTON1.0 => "Mouse4",
        x if x == VK_XBUTTON2.0 => "Mouse5",
        _ => return None,
    };
    Some(name.to_string())
}

#[cfg(windows)]
fn format_combo(win: bool, ctrl: bool, alt: bool, shift: bool, key: &str) -> String {
    let mut parts: Vec<&str> = Vec::with_capacity(5);
    if win {
        parts.push("Win");
    }
    if ctrl {
        parts.push("Ctrl");
    }
    if alt {
        parts.push("Alt");
    }
    if shift {
        parts.push("Shift");
    }
    parts.push(key);
    parts.join("+")
}

/// Captures the next key or mouse button press directly via Win32 Raw Input (`RIDEV_INPUTSINK`),
/// matching the exact same VK codes that `clippy-background` listens for in-game.
/// Sees keys even when another app/overlay owns a global `RegisterHotKey` (e.g. NVIDIA Overlay,
/// Medal, Steam, or Windows PrintScreen / F12).
/// Returns `Ok(None)` if cancelled or Escape is pressed, `Ok(Some(""))` when unmodified
/// Backspace clears a bind (if `allow_clear`), or `Err` if Win32 Raw Input setup failed
/// (allowing the UI to fall back to browser key events).
#[cfg(windows)]
pub fn capture_next_keybind(cancel: &AtomicBool, allow_clear: bool) -> Result<Option<String>, String> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::sync::OnceLock;
    use std::time::{Duration, Instant};
    use parking_lot::Mutex;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Threading::GetCurrentProcessId;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, VK_BACK, VK_CONTROL, VK_ESCAPE, VK_LBUTTON, VK_LWIN, VK_MBUTTON, VK_MENU,
        VK_RBUTTON, VK_RWIN, VK_SHIFT, VK_XBUTTON1, VK_XBUTTON2,
    };
    use windows::Win32::UI::Input::{
        GetRawInputData, RegisterRawInputDevices, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE,
        RAWINPUTHEADER, RIDEV_INPUTSINK, RIDEV_REMOVE, RID_INPUT, RIM_TYPEKEYBOARD,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetForegroundWindow,
        GetWindowLongPtrW, GetWindowThreadProcessId, PeekMessageW, RegisterClassW,
        SetWindowLongPtrW, GWLP_USERDATA, HWND_MESSAGE, MSG, PM_REMOVE, RI_KEY_BREAK, WM_INPUT,
        WNDCLASSW,
    };

    // Serialize UI Raw Input capture registrations so replacing/cancelling one recorder
    // always unregisters the previous HWND_MESSAGE sink before registering the next.
    static CAPTURE_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    let _capture_guard = CAPTURE_LOCK.get_or_init(|| Mutex::new(())).lock();
    if cancel.load(Ordering::Relaxed) {
        return Ok(None);
    }

    struct CaptureState {
        result: Option<String>,
        cancelled: bool,
        self_pid: u32,
        allow_clear: bool,
    }

    unsafe fn self_is_foreground(self_pid: u32) -> bool {
        let fg = GetForegroundWindow();
        if fg.0.is_null() {
            return false;
        }
        let mut fg_pid = 0u32;
        GetWindowThreadProcessId(fg, Some(&mut fg_pid));
        fg_pid == self_pid
    }

    unsafe fn current_mods() -> (bool, bool, bool, bool) {
        let ctrl = (GetAsyncKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0;
        let alt = (GetAsyncKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0;
        let shift = (GetAsyncKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0;
        let win = ((GetAsyncKeyState(VK_LWIN.0 as i32) as u16
            | GetAsyncKeyState(VK_RWIN.0 as i32) as u16)
            & 0x8000)
            != 0;
        (win, ctrl, alt, shift)
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if msg == WM_INPUT {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut CaptureState;
            if !ptr.is_null() {
                let st = &mut *ptr;
                if st.result.is_none() && !st.cancelled {
                    let mut size = 0u32;
                    let header_size = std::mem::size_of::<RAWINPUTHEADER>() as u32;
                    let _ = GetRawInputData(
                        HRAWINPUT(lparam.0 as *mut _),
                        RID_INPUT,
                        None,
                        &mut size,
                        header_size,
                    );
                    if size as usize >= std::mem::size_of::<RAWINPUTHEADER>()
                        && (size as usize) <= std::mem::size_of::<RAWINPUT>()
                    {
                        let mut raw_buf = std::mem::MaybeUninit::<RAWINPUT>::zeroed();
                        let read = GetRawInputData(
                            HRAWINPUT(lparam.0 as *mut _),
                            RID_INPUT,
                            Some(raw_buf.as_mut_ptr() as *mut _),
                            &mut size,
                            header_size,
                        );
                        if read != u32::MAX {
                            let raw = raw_buf.assume_init();
                            if raw.header.dwType == RIM_TYPEKEYBOARD.0
                                && self_is_foreground(st.self_pid)
                            {
                                let kb = raw.data.keyboard;
                                let is_up = (kb.Flags as u32 & RI_KEY_BREAK) != 0;
                                if !is_up {
                                    if kb.VKey == VK_ESCAPE.0 {
                                        st.cancelled = true;
                                    } else {
                                        let (win, ctrl, alt, shift) = current_mods();
                                        let no_mods = !win && !ctrl && !alt && !shift;
                                        if st.allow_clear && no_mods && kb.VKey == VK_BACK.0 {
                                            st.result = Some(String::new());
                                        } else if let Some(key_name) = vk_to_key_name(kb.VKey) {
                                            st.result = Some(format_combo(
                                                win, ctrl, alt, shift, &key_name,
                                            ));
                                        }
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
        let class_name: Vec<u16> = OsStr::new("ClippyKeybindCaptureSink")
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

        let hwnd = CreateWindowExW(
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
        )
        .map_err(|e| format!("CreateWindowExW failed: {e}"))?;

        let self_pid = GetCurrentProcessId();
        let mut state = Box::new(CaptureState {
            result: None,
            cancelled: false,
            self_pid,
            allow_clear,
        });
        SetWindowLongPtrW(
            hwnd,
            GWLP_USERDATA,
            &mut *state as *mut CaptureState as isize,
        );

        let rid_add = [RAWINPUTDEVICE {
            usUsagePage: 0x01,
            usUsage: 0x06,
            dwFlags: RIDEV_INPUTSINK,
            hwndTarget: hwnd,
        }];
        if let Err(e) =
            RegisterRawInputDevices(&rid_add, std::mem::size_of::<RAWINPUTDEVICE>() as u32)
        {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            let _ = DestroyWindow(hwnd);
            return Err(format!("RegisterRawInputDevices failed: {e}"));
        }

        // Snapshot mouse buttons already held when recording starts so the click that opened
        // the recorder never triggers a mouse binding.
        let mouse_buttons: [(u16, bool); 5] = [
            (VK_LBUTTON.0, true),
            (VK_RBUTTON.0, true),
            (VK_MBUTTON.0, false),
            (VK_XBUTTON1.0, false),
            (VK_XBUTTON2.0, false),
        ];
        let mut prev_mouse_down: [bool; 5] = std::array::from_fn(|i| {
            (GetAsyncKeyState(mouse_buttons[i].0 as i32) as u16 & 0x8000) != 0
        });

        let deadline = Instant::now() + Duration::from_secs(30);
        let mut msg = MSG::default();
        while !cancel.load(Ordering::Relaxed)
            && !state.cancelled
            && state.result.is_none()
            && Instant::now() < deadline
        {
            while PeekMessageW(&mut msg, hwnd, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&msg);
            }
            if state.result.is_some() || state.cancelled {
                break;
            }
            let focused = self_is_foreground(self_pid);
            let (win, ctrl, alt, shift) = current_mods();
            let has_mod = win || ctrl || alt || shift;
            for (i, &(vk, requires_mod)) in mouse_buttons.iter().enumerate() {
                let down = (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0;
                let fresh_edge = down && !prev_mouse_down[i];
                prev_mouse_down[i] = down;
                if focused && fresh_edge && (!requires_mod || has_mod) {
                    if let Some(key_name) = vk_to_key_name(vk) {
                        state.result = Some(format_combo(win, ctrl, alt, shift, &key_name));
                        break;
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }

        let rid_remove = [RAWINPUTDEVICE {
            usUsagePage: 0x01,
            usUsage: 0x06,
            dwFlags: RIDEV_REMOVE,
            hwndTarget: HWND::default(),
        }];
        let _ = RegisterRawInputDevices(&rid_remove, std::mem::size_of::<RAWINPUTDEVICE>() as u32);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        let _ = DestroyWindow(hwnd);

        if cancel.load(Ordering::Relaxed) || state.cancelled {
            Ok(None)
        } else {
            Ok(state.result)
        }
    }
}

#[cfg(not(windows))]
pub fn capture_next_keybind(_cancel: &AtomicBool, _allow_clear: bool) -> Result<Option<String>, String> {
    Err("native keybind capture is Windows-only".to_string())
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn roundtrips_full_size_and_iso_keys() {
        let keys = [
            "F9",
            "F12",
            "F13",
            "F24",
            "PrintScreen",
            "ScrollLock",
            "Pause",
            "Insert",
            "Delete",
            "Numpad0",
            "NumpadMultiply",
            "NumpadAdd",
            "NumpadSubtract",
            "NumpadDecimal",
            "NumpadDivide",
            "IntlBackslash",
            "Oem8",
            "Menu",
            "ArrowUp",
            "Mouse4",
            "Mouse5",
            "Alt+F10",
            "Ctrl+Shift+NumpadAdd",
            "Win+Alt+S",
        ];
        for spec in keys {
            let parsed = parse_keybind_spec(spec)
                .unwrap_or_else(|| panic!("expected keybind `{spec}` to parse"));
            let key_name = vk_to_key_name(parsed.vk)
                .unwrap_or_else(|| panic!("expected vk {} for `{spec}` to format back", parsed.vk));
            let formatted = format_combo(
                parsed.win,
                parsed.ctrl,
                parsed.alt,
                parsed.shift,
                &key_name,
            );
            assert_eq!(formatted, spec);
        }
    }
}
