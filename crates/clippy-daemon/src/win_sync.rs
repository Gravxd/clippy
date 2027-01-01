//! Shared RAII wrappers for Windows synchronization primitives (Events and high-resolution
//! Waitable Timers) used to keep daemon threads event-driven with zero handle leaks.

#[cfg(windows)]
use std::time::Duration;
#[cfg(windows)]
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
#[cfg(windows)]
use windows::Win32::System::Threading::{
    CreateEventW, CreateWaitableTimerExW, CreateWaitableTimerW, SetEvent, SetWaitableTimer,
    WaitForMultipleObjects, WaitForSingleObject, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
    TIMER_ALL_ACCESS,
};
#[cfg(windows)]
use windows::Win32::UI::WindowsAndMessaging::{MsgWaitForMultipleObjects, QS_ALLINPUT};

#[cfg(windows)]
pub struct WinEvent(isize);

#[cfg(windows)]
impl WinEvent {
    pub fn new_auto() -> Option<Self> {
        unsafe { CreateEventW(None, false, false, None).ok().map(|h| Self(h.0 as isize)) }
    }

    pub fn new_manual() -> Option<Self> {
        unsafe { CreateEventW(None, true, false, None).ok().map(|h| Self(h.0 as isize)) }
    }

    #[inline]
    pub fn signal(&self) {
        unsafe {
            let _ = SetEvent(self.raw());
        }
    }

    #[inline]
    pub fn raw(&self) -> HANDLE {
        HANDLE(self.0 as *mut _)
    }

    #[inline]
    pub fn wait_timeout(&self, timeout_ms: u32) {
        unsafe {
            WaitForSingleObject(self.raw(), timeout_ms);
        }
    }

    #[inline]
    pub fn wait_for_messages(&self, timeout_ms: u32) {
        let handles = [self.raw()];
        unsafe {
            MsgWaitForMultipleObjects(Some(&handles), false, timeout_ms, QS_ALLINPUT);
        }
    }
}

#[cfg(windows)]
impl Drop for WinEvent {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.raw());
        }
    }
}

#[cfg(windows)]
pub struct HighResTimer(isize);

#[cfg(windows)]
impl HighResTimer {
    pub fn new() -> Option<Self> {
        unsafe {
            CreateWaitableTimerExW(
                None,
                None,
                CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
                TIMER_ALL_ACCESS.0,
            )
            .or_else(|_| CreateWaitableTimerW(None, false, None))
            .ok()
            .map(|h| Self(h.0 as isize))
        }
    }

    /// Waits accurately for `dur` without raising the global OS timer tick, waking early if `event` fires.
    /// Returns `true` if woken early by `event`.
    pub fn wait_or_event(&self, event: &WinEvent, dur: Duration) -> bool {
        let due_100ns = -((dur.as_nanos() / 100).max(1) as i64);
        let timer_h = HANDLE(self.0 as *mut _);
        unsafe {
            let _ = SetWaitableTimer(timer_h, &due_100ns, 0, None, None, false);
            let handles = [event.raw(), timer_h];
            let timeout_ms = (dur.as_millis() as u32).saturating_add(50);
            WaitForMultipleObjects(&handles, false, timeout_ms) == WAIT_OBJECT_0
        }
    }
}

#[cfg(windows)]
impl Drop for HighResTimer {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(HANDLE(self.0 as *mut _));
        }
    }
}
