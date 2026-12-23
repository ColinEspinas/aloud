//! The user's own hands, watched while the agent works: they come first.
//!
//! Only when, never what: the keys are looked at for Escape, and nothing of
//! them is kept.

use super::frames::is_ours;
use crate::{
    is_watched, key,
    machine::{Hands, Point},
};
use std::sync::{
    Mutex,
    atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering},
    mpsc,
};
use windows::Win32::{
    Foundation::{LPARAM, LRESULT, WPARAM},
    System::{
        LibraryLoader::GetModuleHandleW, SystemInformation::GetTickCount64,
        Threading::GetCurrentThreadId,
    },
    UI::{
        Input::KeyboardAndMouse::{
            VIRTUAL_KEY, VK_CONTROL, VK_ESCAPE, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_MENU,
            VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_SHIFT,
        },
        WindowsAndMessaging::{
            CallNextHookEx, GA_ROOT, GetAncestor, GetMessageW, KBDLLHOOKSTRUCT, MSG, MSLLHOOKSTRUCT, PostThreadMessageW,
            SetWindowsHookExW, UnhookWindowsHookEx, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYDOWN,
            WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEMOVE, WM_QUIT, WM_RBUTTONDOWN,
            WM_RBUTTONUP, WM_SYSKEYDOWN, WindowFromPoint,
        },
    },
};

/// What marks the presses made for the agent, for them not to be taken for
/// the user's.
pub const OURS: usize = 0x0A10_0D01;
/// A pointer moved less than this is a table that shook.
const MOVED: i32 = 6;
/// Two presses of Escape are one ask within this long, in milliseconds.
const TWICE: u64 = 1000;

static LAST: AtomicU64 = AtomicU64::new(0);
static PRESSES: AtomicU64 = AtomicU64::new(0);
/// How often a button of the pointer was, and where the last time.
static CLICKED: Mutex<(u64, Point)> = Mutex::new((0, Point { x: 0, y: 0 }));
static ESCAPED: AtomicU64 = AtomicU64::new(0);
static STOPPED: AtomicBool = AtomicBool::new(false);
static X: AtomicI32 = AtomicI32::new(i32::MIN);
static Y: AtomicI32 = AtomicI32::new(i32::MIN);
/// The thread that watches, by its number.
static WATCHING: Mutex<Option<u32>> = Mutex::new(None);

fn now() -> u64 {
    // SAFETY: it only gives a number.
    unsafe { GetTickCount64() }
}

fn moved() {
    LAST.store(now(), Ordering::Relaxed);
}

fn pressed() {
    moved();
    PRESSES.fetch_add(1, Ordering::Relaxed);
}

/// Whether `key` is only held for another: alone, it does nothing.
fn is_held(key: VIRTUAL_KEY) -> bool {
    matches!(
        key,
        VK_CONTROL | VK_LCONTROL | VK_RCONTROL | VK_SHIFT | VK_LSHIFT | VK_RSHIFT | VK_MENU
            | VK_LMENU | VK_RMENU
    )
}

unsafe extern "system" fn mouse(code: i32, what: WPARAM, about: LPARAM) -> LRESULT {
    if code >= 0 {
        // SAFETY: the system gives this structure with that hook.
        let about = unsafe { &*(about.0 as *const MSLLHOOKSTRUCT) };
        if about.dwExtraInfo != OURS {
            if what.0 as u32 == WM_MOUSEMOVE {
                let (x, y) = (X.load(Ordering::Relaxed), Y.load(Ordering::Relaxed));
                let far = x == i32::MIN
                    || (about.pt.x - x).abs() >= MOVED
                    || (about.pt.y - y).abs() >= MOVED;
                if far {
                    X.store(about.pt.x, Ordering::Relaxed);
                    Y.store(about.pt.y, Ordering::Relaxed);
                    if x != i32::MIN {
                        moved();
                    }
                }
            } else if !matches!(what.0 as u32, WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP) {
                // One on the application's own windows, a yes above all, changes
                // nothing of what the agent sees.
                // SAFETY: each only looks for a window.
                let on = unsafe { GetAncestor(WindowFromPoint(about.pt), GA_ROOT) };
                if is_ours(on) {
                    moved();
                } else {
                    // The wheel presses nothing.
                    if matches!(what.0 as u32, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN) {
                        let mut clicked = CLICKED.lock().unwrap_or_else(|error| error.into_inner());
                        *clicked = (clicked.0 + 1, Point { x: about.pt.x, y: about.pt.y });
                    }
                    pressed();
                }
            }
        }
    }
    // SAFETY: what was given is passed on.
    unsafe { CallNextHookEx(None, code, what, about) }
}

unsafe extern "system" fn keyboard(code: i32, what: WPARAM, about: LPARAM) -> LRESULT {
    if code >= 0 && matches!(what.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN) {
        // SAFETY: the system gives this structure with that hook.
        let about = unsafe { &*(about.0 as *const KBDLLHOOKSTRUCT) };
        if about.dwExtraInfo != OURS {
            if about.vkCode == u32::from(VK_ESCAPE.0) {
                let before = ESCAPED.swap(now(), Ordering::Relaxed);
                if before != 0 && now().saturating_sub(before) <= TWICE {
                    ESCAPED.store(0, Ordering::Relaxed);
                    STOPPED.store(true, Ordering::Relaxed);
                }
            } else {
                let key = VIRTUAL_KEY(about.vkCode as u16);
                // The application's own changes nothing of what the agent does.
                if key::is_the_one(i64::from(key.0)) {
                } else if is_held(key) {
                    moved();
                } else {
                    pressed();
                }
            }
        }
    }
    // SAFETY: what was given is passed on.
    unsafe { CallNextHookEx(None, code, what, about) }
}

pub fn watch(watching: bool) {
    let mut thread = WATCHING.lock().unwrap_or_else(|error| error.into_inner());
    let watching = is_watched(watching);
    if watching == thread.is_some() {
        return;
    }
    if let Some(thread) = thread.take() {
        // SAFETY: the thread ends at this message, or is gone and refused.
        let _ = unsafe { PostThreadMessageW(thread, WM_QUIT, WPARAM(0), LPARAM(0)) };
        return;
    }
    LAST.store(0, Ordering::Relaxed);
    ESCAPED.store(0, Ordering::Relaxed);
    STOPPED.store(false, Ordering::Relaxed);
    X.store(i32::MIN, Ordering::Relaxed);
    let (started, starting) = mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("hands".into())
        .spawn(move || {
            super::aware();
            // SAFETY: the hooks are this module's, taken off before the
            // thread ends, which reads its messages for them to be called.
            unsafe {
                let module = GetModuleHandleW(None).ok().map(Into::into);
                let hooks = [
                    SetWindowsHookExW(WH_MOUSE_LL, Some(mouse), module, 0),
                    SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard), module, 0),
                ];
                for hook in &hooks {
                    if let Err(error) = hook {
                        log::warn!("screen: the user's hands can't be watched: {error}");
                    }
                }
                let mut message = MSG::default();
                // The thread has its queue from its first look at it.
                let _ = windows::Win32::UI::WindowsAndMessaging::PeekMessageW(
                    &mut message,
                    None,
                    0,
                    0,
                    windows::Win32::UI::WindowsAndMessaging::PM_NOREMOVE,
                );
                let _ = started.send(GetCurrentThreadId());
                while GetMessageW(&mut message, None, 0, 0).0 > 0 {}
                for hook in hooks.into_iter().flatten() {
                    let _ = UnhookWindowsHookEx(hook);
                }
            }
        });
    if spawned.is_ok() {
        *thread = starting.recv().ok();
    }
}

pub fn hands() -> Hands {
    let last = LAST.load(Ordering::Relaxed);
    Hands {
        since: (last != 0).then(|| now().saturating_sub(last)),
        presses: PRESSES.load(Ordering::Relaxed),
    }
}

pub fn clicked() -> (u64, Point) {
    *CLICKED.lock().unwrap_or_else(|error| error.into_inner())
}

pub fn stopped() -> bool {
    STOPPED.swap(false, Ordering::Relaxed)
}
