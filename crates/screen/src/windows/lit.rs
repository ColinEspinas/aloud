//! Whether the screen is on, and what keeps it on: a page sleeps with it.

use std::{
    ffi::c_void,
    sync::{
        OnceLock,
        atomic::{AtomicU32, Ordering},
    },
    thread::sleep,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::HANDLE,
        System::Power::{
            DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS, ES_CONTINUOUS, ES_DISPLAY_REQUIRED,
            ES_SYSTEM_REQUIRED, POWERBROADCAST_SETTING, PowerSettingRegisterNotification,
            SetThreadExecutionState,
        },
        UI::WindowsAndMessaging::DEVICE_NOTIFY_CALLBACK,
    },
    core::GUID,
};

/// `GUID_CONSOLE_DISPLAY_STATE`: 0 when the screen is off, 1 when it is on, and
/// 2 when it is dimmed.
const DISPLAY: GUID = GUID::from_u128(0x6fe69556_704a_47a0_8f24_c28d936fda47);

const UNKNOWN: u32 = u32::MAX;
static STATE: AtomicU32 = AtomicU32::new(UNKNOWN);
/// How long Windows is given to tell it for the first time, from a thread of
/// its own.
const TOLD: Duration = Duration::from_millis(300);

unsafe extern "system" fn told(_: *const c_void, _: u32, setting: *const c_void) -> u32 {
    let setting = setting.cast::<POWERBROADCAST_SETTING>();
    // SAFETY: Windows gives one that lives for the time of the call, and as
    // many bytes after it as it says.
    unsafe {
        if !setting.is_null() && (*setting).DataLength >= 4 {
            let state = (&raw const (*setting).Data).cast::<u32>().read_unaligned();
            STATE.store(state, Ordering::SeqCst);
        }
    }
    0
}

fn state() -> u32 {
    static ASKED: OnceLock<()> = OnceLock::new();
    // Told each time it changes, for as long as this runs.
    ASKED.get_or_init(|| {
        let asked = DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS {
            Callback: Some(told),
            Context: std::ptr::null_mut(),
        };
        let mut handle = std::ptr::null_mut();
        // SAFETY: what is given is read during the call only.
        let error = unsafe {
            PowerSettingRegisterNotification(
                &DISPLAY,
                DEVICE_NOTIFY_CALLBACK,
                HANDLE((&raw const asked).cast_mut().cast()),
                &mut handle,
            )
        };
        let until = Instant::now() + TOLD;
        while error.is_ok() && STATE.load(Ordering::SeqCst) == UNKNOWN && Instant::now() < until {
            sleep(Duration::from_millis(2));
        }
        if STATE.load(Ordering::SeqCst) == UNKNOWN {
            log::warn!("screen: it isn't known whether the screen is on: {error:?}");
        }
    });
    STATE.load(Ordering::SeqCst)
}

/// It is taken to be on when that isn't known.
pub fn is_lit() -> bool {
    state() != 0
}

/// The screen stays on, and the computer awake, for as long as this lives. It
/// is of the thread that made it.
pub struct Kept(std::marker::PhantomData<*const ()>);

/// `None` unless the screen is known to be on: it isn't lit for that.
pub fn keep() -> Option<Kept> {
    kept(state())
}

fn kept(state: u32) -> Option<Kept> {
    if matches!(state, 0 | UNKNOWN) {
        return None;
    }
    // SAFETY: it only says what this thread needs.
    unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED) };
    Some(Kept(std::marker::PhantomData))
}

impl Drop for Kept {
    fn drop(&mut self) {
        // SAFETY: as above.
        unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_screen_is_never_lit_for_it() {
        assert!(kept(0).is_none() && kept(UNKNOWN).is_none());
    }

    #[test]
    #[ignore = "asks this computer about its screen"]
    fn windows_tells_whether_it_is_on() {
        assert_ne!(state(), UNKNOWN);
    }
}
