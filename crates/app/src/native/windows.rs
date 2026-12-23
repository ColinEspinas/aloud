//! On Windows.

use super::{Key, Screen};
use gpui::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use screen::machine::{Area, Point};
use std::{
    ffi::c_void,
    sync::{
        Arc, Mutex, Once, PoisonError, Weak,
        atomic::{AtomicBool, AtomicIsize, Ordering},
    },
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::{
            Dwm::{
                DWMNCRP_DISABLED, DWMWA_NCRENDERING_POLICY, DWMWA_WINDOW_CORNER_PREFERENCE,
                DWMWCP_DONOTROUND, DwmFlush, DwmSetWindowAttribute,
            },
            Gdi::{
                EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO, ValidateRect,
            },
        },
        UI::{
            HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
            Input::KeyboardAndMouse::{
                GetAsyncKeyState, VK_DOWN, VK_ESCAPE, VK_LBUTTON, VK_RBUTTON,
            },
            Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
            WindowsAndMessaging::{
                GWL_EXSTYLE, GWL_STYLE, GetCursorPos, GetForegroundWindow, GetSystemMetrics,
                GetWindowLongPtrW, GetWindowRect, HWND_TOPMOST, IsWindow, IsWindowVisible,
                MA_NOACTIVATE, MONITORINFOF_PRIMARY, PostMessageW, SM_SWAPBUTTON, SW_HIDE,
                SW_SHOWNOACTIVATE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
                SWP_NOZORDER, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, ShowWindow,
                WM_APP, WM_MOUSEACTIVATE, WM_NCDESTROY, WM_PAINT, WS_EX_LAYERED,
                WS_EX_NOACTIVATE, WS_EX_TRANSPARENT, WS_POPUP, WS_VISIBLE,
            },
        },
    },
    core::BOOL,
};

/// A window of the application's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Native(isize);

/// The window that had the keyboard before one of these took it.
static BEFORE: AtomicIsize = AtomicIsize::new(0);

/// The windows that are told of each frame of the screen, by `beat`.
static BEATING: Mutex<Vec<Weak<Beat>>> = Mutex::new(Vec::new());
/// What tells a window that it is time to draw: GPUI's own messages for a
/// window are far under it.
const FRAME: u32 = WM_APP + 0x2A10;

/// A window's frames.
///
/// The system asks a window the pointer goes through to draw itself only
/// once no other window of the application under it waits to be drawn. GPUI
/// has them all wait at every frame of the screen: with one that takes longer
/// than a frame to draw, such as the settings, the pill would stay as it is
/// until the pointer came over it. So these windows are told of the frames
/// here, and no longer by the system.
struct Beat {
    window: isize,
    /// It was told of a frame, and has yet to draw it.
    waits: AtomicBool,
    /// When it was told of it.
    told: Mutex<Option<Instant>>,
}

/// How long the windows are left as they are before the log tells of it: the
/// user sees it by then.
const HELD_UP: Duration = Duration::from_millis(500);

/// Tells the windows of each frame of the screen, from its own thread.
fn beat() {
    static STARTED: Once = Once::new();
    STARTED.call_once(|| {
        let started = std::thread::Builder::new().name("frames".into()).spawn(|| {
            loop {
                let before = Instant::now();
                // SAFETY: it only waits for the next frame.
                let waited = unsafe { DwmFlush() }.is_ok();
                // With the screen off, there is nothing to wait for.
                if !waited || before.elapsed() < Duration::from_millis(1) {
                    std::thread::sleep(Duration::from_millis(16));
                }
                let mut beating = BEATING.lock().unwrap_or_else(PoisonError::into_inner);
                beating.retain(|beat| {
                    let Some(beat) = beat.upgrade() else { return false };
                    let window = HWND(beat.window as *mut c_void);
                    let mut told = beat.told.lock().unwrap_or_else(PoisonError::into_inner);
                    // SAFETY: a window that is gone is refused by the system.
                    if !unsafe { IsWindowVisible(window) }.as_bool() {
                        *told = None;
                        return true;
                    }
                    if beat.waits.swap(true, Ordering::AcqRel) {
                        return true;
                    }
                    // The frame before is drawn.
                    if let Some(long) = told.map(|told| told.elapsed())
                        && long >= HELD_UP
                    {
                        log::warn!("windows: one was held up for {} ms", long.as_millis());
                    }
                    *told = Some(Instant::now());
                    // SAFETY: a window that is gone is refused by the system.
                    if unsafe { PostMessageW(Some(window), FRAME, WPARAM(0), LPARAM(0)) }.is_err() {
                        beat.waits.store(false, Ordering::Release);
                    }
                    true
                });
            }
        });
        if let Err(error) = started {
            log::error!("the frames of the screen can't be followed: {error}");
        }
    });
}

impl Native {
    pub fn of(window: &Window) -> Option<Self> {
        // GPUI has a method of that name for its own number of the window.
        match HasWindowHandle::window_handle(window).ok()?.as_raw() {
            RawWindowHandle::Win32(handle) => Some(Self(handle.hwnd.get())),
            _ => None,
        }
    }

    fn handle(self) -> HWND {
        HWND(self.0 as *mut c_void)
    }

    /// Nothing but what it draws: no frame nor shadow of the system's, which
    /// would show the edges of a window that is mostly clear.
    pub fn float(self) {
        let window = self.handle();
        // SAFETY: the window is this thread's own; the values given are read
        // during the calls.
        unsafe {
            let visible = GetWindowLongPtrW(window, GWL_STYLE) & WS_VISIBLE.0 as isize;
            SetWindowLongPtrW(window, GWL_STYLE, WS_POPUP.0 as i32 as isize | visible);
            for (what, value) in [
                (DWMWA_NCRENDERING_POLICY, DWMNCRP_DISABLED.0),
                (DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND.0),
            ] {
                let _ = DwmSetWindowAttribute(
                    window,
                    what,
                    (&raw const value).cast(),
                    size_of_val(&value) as u32,
                );
            }
            let frames = Arc::new(Beat {
                window: self.0,
                waits: AtomicBool::new(false),
                told: Mutex::default(),
            });
            let kept = Arc::downgrade(&frames);
            // Given back as the window goes.
            let given = Arc::into_raw(frames);
            if SetWindowSubclass(window, Some(told), 1, given as usize).as_bool() {
                BEATING.lock().unwrap_or_else(PoisonError::into_inner).push(kept);
                beat();
            } else {
                drop(Arc::from_raw(given));
            }
        }
        self.styled(WS_EX_NOACTIVATE.0, 0);
    }

    fn styled(self, with: u32, without: u32) {
        let window = self.handle();
        // SAFETY: the window is this thread's own.
        unsafe {
            let was = GetWindowLongPtrW(window, GWL_EXSTYLE) as u32;
            let is = (was | with) & !without;
            if is != was {
                SetWindowLongPtrW(window, GWL_EXSTYLE, is as i32 as isize);
            }
            let _ = SetWindowPos(
                window,
                None,
                0,
                0,
                0,
                0,
                SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }

    /// Whether the pointer goes through it, to what is under.
    pub fn passes(self, passes: bool) {
        let through = (WS_EX_TRANSPARENT | WS_EX_LAYERED).0;
        if passes {
            self.styled(through, 0);
        } else {
            self.styled(0, through);
        }
    }

    /// Takes the keyboard, or gives it back to the window that had it.
    pub fn takes_keyboard(self, takes: bool) {
        // SAFETY: a window that is gone is refused by the system.
        unsafe {
            if takes {
                let before = GetForegroundWindow();
                if before != self.handle() {
                    BEFORE.store(before.0 as isize, Ordering::Relaxed);
                }
                self.styled(0, WS_EX_NOACTIVATE.0);
                let _ = SetForegroundWindow(self.handle());
            } else {
                let had = GetForegroundWindow() == self.handle();
                self.styled(WS_EX_NOACTIVATE.0, 0);
                let before = HWND(BEFORE.swap(0, Ordering::Relaxed) as *mut c_void);
                if had && !before.is_invalid() && IsWindow(Some(before)).as_bool() {
                    let _ = SetForegroundWindow(before);
                }
            }
        }
    }

    pub fn show(self, shown: bool) {
        // SAFETY: the window is this thread's own.
        unsafe {
            let _ = ShowWindow(self.handle(), if shown { SW_SHOWNOACTIVATE } else { SW_HIDE });
        }
    }

    /// Puts it there, over the others.
    pub fn place(self, area: Area) {
        // SAFETY: the window is this thread's own.
        unsafe {
            let _ = SetWindowPos(
                self.handle(),
                Some(HWND_TOPMOST),
                area.x,
                area.y,
                area.width,
                area.height,
                SWP_NOACTIVATE,
            );
        }
    }

    pub fn area(self) -> Option<Area> {
        let mut rect = RECT::default();
        // SAFETY: `rect` is written to during the call only.
        unsafe { GetWindowRect(self.handle(), &mut rect) }.ok()?;
        Some(area(rect))
    }
}

/// The window draws when it is told of a frame, and only then. A click on a
/// window that takes no keyboard leaves it where it is: GPUI would take it.
unsafe extern "system" fn told(
    window: HWND,
    message: u32,
    what: WPARAM,
    about: LPARAM,
    _: usize,
    frames: usize,
) -> LRESULT {
    let frames = frames as *const Beat;
    // SAFETY: the window is the one told of the message, which is passed on.
    // Its frames are there until it goes, told of by its last message.
    unsafe {
        match message {
            FRAME => {
                (*frames).waits.store(false, Ordering::Release);
                DefSubclassProc(window, WM_PAINT, WPARAM(0), LPARAM(0))
            }
            WM_PAINT => {
                let _ = ValidateRect(Some(window), None);
                LRESULT(0)
            }
            WM_MOUSEACTIVATE
                if GetWindowLongPtrW(window, GWL_EXSTYLE) as u32 & WS_EX_NOACTIVATE.0 != 0 =>
            {
                LRESULT(MA_NOACTIVATE as isize)
            }
            WM_NCDESTROY => {
                let _ = RemoveWindowSubclass(window, Some(told), 1);
                drop(Arc::from_raw(frames));
                DefSubclassProc(window, message, what, about)
            }
            _ => DefSubclassProc(window, message, what, about),
        }
    }
}

fn area(rect: RECT) -> Area {
    Area {
        x: rect.left,
        y: rect.top,
        width: rect.right - rect.left,
        height: rect.bottom - rect.top,
    }
}

pub fn pointer() -> Option<Point> {
    let mut at = POINT::default();
    // SAFETY: `at` is written to during the call only.
    unsafe { GetCursorPos(&mut at) }.ok()?;
    Some(Point { x: at.x, y: at.y })
}

/// Whether the main button of the mouse is down.
pub fn pressing() -> bool {
    // SAFETY: neither call takes anything of this program's.
    unsafe {
        let main = if GetSystemMetrics(SM_SWAPBUTTON) != 0 {
            VK_RBUTTON
        } else {
            VK_LBUTTON
        };
        GetAsyncKeyState(i32::from(main.0)) < 0
    }
}

/// Whether `key` is down now.
pub fn is_down(key: Key) -> bool {
    let key = match key {
        Key::Escape => VK_ESCAPE,
        Key::Down => VK_DOWN,
    };
    // SAFETY: it takes nothing of this program's.
    unsafe { GetAsyncKeyState(i32::from(key.0)) < 0 }
}

/// The screens, the main one first.
pub fn screens() -> Vec<Screen> {
    unsafe extern "system" fn one(
        monitor: HMONITOR,
        _: HDC,
        _: *mut RECT,
        found: LPARAM,
    ) -> BOOL {
        // SAFETY: `found` is the list given below, for the time of the call.
        let found = unsafe { &mut *(found.0 as *mut Vec<(bool, Screen)>) };
        let mut told = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let (mut across, mut down) = (96, 96);
        // SAFETY: each value is written to during its call only.
        unsafe {
            if GetMonitorInfoW(monitor, &mut told).as_bool() {
                let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut across, &mut down);
                found.push((
                    told.dwFlags & MONITORINFOF_PRIMARY != 0,
                    Screen {
                        whole: area(told.rcMonitor),
                        free: area(told.rcWork),
                        scale: across as f32 / 96.,
                    },
                ));
            }
        }
        true.into()
    }
    let mut found: Vec<(bool, Screen)> = Vec::new();
    // SAFETY: the list outlives the call, which alone writes to it.
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(one), LPARAM(&raw mut found as isize));
    }
    found.sort_by_key(|(main, _)| !main);
    found.into_iter().map(|(_, screen)| screen).collect()
}
