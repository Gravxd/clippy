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
    let parsed = clippy_core::hotkeys::parse_keybind_spec(spec)?;
    Some(ParsedBinding {
        ctrl: parsed.ctrl,
        alt: parsed.alt,
        shift: parsed.shift,
        win: parsed.win,
        vk: parsed.vk,
        mode,
        action,
    })
}

#[cfg(windows)]
use crate::win_sync::WinEvent;

pub struct HotkeyHandle {
    stop_flag: Arc<AtomicBool>,
    #[cfg(windows)]
    stop_event: Option<Arc<WinEvent>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl HotkeyHandle {
    pub fn stop(mut self) {
        self.stop_inner();
    }

    fn stop_inner(&mut self) {
        self.stop_flag.store(true, Ordering::Relaxed);
        #[cfg(windows)]
        if let Some(ref ev) = self.stop_event {
            ev.signal();
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for HotkeyHandle {
    fn drop(&mut self) {
        self.stop_inner();
    }
}

/// Global keyboard listener using Win32 Raw Input (`RIDEV_INPUTSINK`).
/// Unlike `RegisterHotKey`, Raw Input works for ALL keys (including F12!),
/// never collides with Steam/Windows/other apps, never uses hooks, and works in fullscreen games.
#[cfg(windows)]
pub fn spawn_hotkey_thread(
    hotkeys: HotkeySettings,
    tx: Sender<HotkeyAction>,
    stop_flag: Arc<AtomicBool>,
    on_wake: Arc<dyn Fn() + Send + Sync>,
) -> HotkeyHandle {
    let stop_event = WinEvent::new_manual().map(Arc::new);
    let thread_stop_event = stop_event.clone();
    let thread_stop_flag = stop_flag.clone();
    let thread = std::thread::spawn(move || {
        use std::collections::{HashMap, HashSet};
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
        use windows::Win32::System::LibraryLoader::GetModuleHandleW;
        use windows::Win32::System::Threading::INFINITE;
        use windows::Win32::UI::Input::KeyboardAndMouse::{
            GetAsyncKeyState, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
        };
        use windows::Win32::UI::Input::{
            GetRawInputData, RegisterRawInputDevices, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE,
            RAWINPUTHEADER, RIDEV_INPUTSINK, RID_INPUT, RIM_TYPEKEYBOARD,
        };
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetWindowLongPtrW,
            MsgWaitForMultipleObjects, PeekMessageW, RegisterClassW, SetWindowLongPtrW,
            GWLP_USERDATA, HWND_MESSAGE, MSG, PM_REMOVE, QS_ALLINPUT, RI_KEY_BREAK, WM_INPUT,
            WNDCLASSW,
        };

        struct HookState {
            bindings: Vec<ParsedBinding>,
            pressed_vks: HashSet<u16>,
            /// Tracks held keys waiting to cross the hold threshold (~450ms)
            hold_pending: HashMap<u16, (Instant, HotkeyAction)>,
            tx: Sender<HotkeyAction>,
            on_wake: Arc<dyn Fn() + Send + Sync>,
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

        let mouse_vks: Vec<u16> = bindings
            .iter()
            .map(|b| b.vk)
            .filter(|vk| matches!(vk, 0x01 | 0x02 | 0x04 | 0x05 | 0x06))
            .collect();

        let mut state = Box::new(HookState {
            bindings,
            pressed_vks: HashSet::new(),
            hold_pending: HashMap::new(),
            tx,
            on_wake,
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

                // Prefer exact modifier matches first (e.g. Ctrl+F8 over plain F8),
                // otherwise allow unmodified hotkeys (like F8) to trigger even while
                // Shift/Ctrl/Alt are held for sprinting or crouching in-game.
                let has_exact_modified = st.bindings.iter().any(|b| {
                    b.vk == vk
                        && (b.ctrl || b.alt || b.shift || b.win)
                        && b.ctrl == ctrl
                        && b.alt == alt
                        && b.shift == shift
                        && b.win == win
                });

                for b in &st.bindings {
                    if b.vk != vk {
                        continue;
                    }
                    let is_unmodified = !b.ctrl && !b.alt && !b.shift && !b.win;
                    let matched = if has_exact_modified {
                        b.ctrl == ctrl && b.alt == alt && b.shift == shift && b.win == win
                    } else if is_unmodified {
                        true
                    } else {
                        b.ctrl == ctrl && b.alt == alt && b.shift == shift && b.win == win
                    };
                    if matched {
                        match b.mode {
                            HotkeyTriggerMode::Tap => {
                                let _ = st.tx.send(b.action);
                                (st.on_wake)();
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
                            if raw.header.dwType == RIM_TYPEKEYBOARD.0 {
                                let kb = raw.data.keyboard;
                                let vk = kb.VKey;
                                let is_up = (kb.Flags as u32 & RI_KEY_BREAK) != 0;
                                handle_vk_event(st, vk, is_up);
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

            // Register keyboard Raw Input only — mouse buttons are polled cheaply below so
            // 4kHz–8kHz esports mice never flood WM_INPUT with thousands of movement packets/sec.
            let rids = [RAWINPUTDEVICE {
                usUsagePage: 0x01, // Generic Desktop Controls
                usUsage: 0x06,     // Keyboard
                dwFlags: RIDEV_INPUTSINK,
                hwndTarget: hwnd,
            }];
            if let Err(e) = RegisterRawInputDevices(&rids, std::mem::size_of::<RAWINPUTDEVICE>() as u32)
            {
                warn!("RegisterRawInputDevices failed: {e}");
                let _ = DestroyWindow(hwnd);
                return;
            }

            let mut msg = MSG::default();
            const HOLD_THRESHOLD: Duration = Duration::from_millis(450);
            while !thread_stop_flag.load(Ordering::Relaxed) {
                while PeekMessageW(&mut msg, hwnd, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&msg);
                }
                for &vk in &mouse_vks {
                    let down = (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0;
                    handle_vk_event(&mut state, vk, !down);
                }
                // Fire any held keybinds that crossed the hold threshold
                let mut next_hold_ms: Option<u32> = None;
                if !state.hold_pending.is_empty() {
                    let mut fired = Vec::new();
                    for (&vk, (started, _)) in &state.hold_pending {
                        let elapsed = started.elapsed();
                        if elapsed >= HOLD_THRESHOLD {
                            fired.push(vk);
                        } else {
                            let rem = (HOLD_THRESHOLD - elapsed).as_millis().max(1) as u32;
                            next_hold_ms = Some(next_hold_ms.map_or(rem, |m| m.min(rem)));
                        }
                    }
                    for vk in fired {
                        if let Some((_, action)) = state.hold_pending.remove(&vk) {
                            let _ = state.tx.send(action);
                            (state.on_wake)();
                        }
                    }
                }
                if thread_stop_flag.load(Ordering::Relaxed) {
                    break;
                }
                // 100% event-driven when idle (INFINITE wait = 0 wakeups/sec); only poll at 12ms when mouse hotkeys are bound.
                let timeout_ms = if !mouse_vks.is_empty() {
                    12u32
                } else if let Some(rem) = next_hold_ms {
                    rem
                } else if thread_stop_event.is_some() {
                    INFINITE
                } else {
                    100u32
                };
                if let Some(ref ev) = thread_stop_event {
                    ev.wait_for_messages(timeout_ms);
                } else {
                    MsgWaitForMultipleObjects(None, false, timeout_ms, QS_ALLINPUT);
                }
            }

            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            let _ = DestroyWindow(hwnd);
        }
    });

    HotkeyHandle {
        stop_flag,
        stop_event,
        thread: Some(thread),
    }
}

#[cfg(not(windows))]
pub fn spawn_hotkey_thread(
    _hotkeys: HotkeySettings,
    _tx: Sender<HotkeyAction>,
    stop_flag: Arc<AtomicBool>,
    _on_wake: Arc<dyn Fn() + Send + Sync>,
) -> HotkeyHandle {
    HotkeyHandle {
        stop_flag,
        thread: Some(std::thread::spawn(|| {})),
    }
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
