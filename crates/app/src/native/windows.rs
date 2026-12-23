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
                DISPLAY_DEVICEW, EnumDisplayDevicesW, EnumDisplayMonitors, GetMonitorInfoW, HDC,
                HMONITOR, MONITORINFO, MONITORINFOEXW, ValidateRect,
            },
        },
        UI::{
            HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
            Input::KeyboardAndMouse::{
                GetAsyncKeyState, VK_DOWN, VK_ESCAPE, VK_LBUTTON, VK_RBUTTON,
            },
            Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
            WindowsAndMessaging::{
                ASFW_ANY, AllowSetForegroundWindow, GWL_EXSTYLE, GWL_STYLE, GetCursorPos, GetForegroundWindow, GetSystemMetrics,
                GetWindowLongPtrW, GetWindowRect, HWND_TOPMOST, IsWindow, IsWindowVisible,
                MA_NOACTIVATE, MONITORINFOF_PRIMARY, PostMessageW, SM_SWAPBUTTON, SW_HIDE,
                SW_SHOWNOACTIVATE, SWP_FRAMECHANGED, SWP_SHOWWINDOW, SendMessageW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
                SWP_NOZORDER, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, ShowWindow,
                SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
                WM_APP, WM_DPICHANGED, WM_MOUSEACTIVATE, WM_NCDESTROY, WM_PAINT, WS_EX_LAYERED,
                WS_EX_NOACTIVATE, WS_EX_TRANSPARENT, WS_POPUP, WS_VISIBLE,
            },
        },
    },
    core::{BOOL, PCWSTR},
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
/// What tells a window that it is drawn for the scale it is told, and which
/// one.
const KEEPS: u32 = WM_APP + 0x2A11;
const SCALE: u32 = WM_APP + 0x2A12;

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
    /// It isn't drawn for the scale of the screen it comes to until it is told
    /// to be.
    keeps: AtomicBool,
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
                keeps: AtomicBool::new(false),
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

    /// Moves it, as large as it is.
    pub fn moves(self, x: i32, y: i32) {
        // SAFETY: the window is this thread's own.
        unsafe {
            let _ = SetWindowPos(
                self.handle(),
                None,
                x,
                y,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }

    /// Shows it where it is, right under `over`.
    pub fn shows_under(self, over: Self) {
        let stays = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW;
        // SAFETY: both windows are this thread's own.
        let _ = unsafe { SetWindowPos(self.handle(), Some(over.handle()), 0, 0, 0, 0, stays) };
    }

    /// The system has a window change size as most of it comes to a screen of
    /// another scale, wherever the pointer that moves it is. This one only
    /// does when `draws_for` says so.
    pub fn keeps_its_scale(self) {
        // SAFETY: the window is this thread's own, and takes nothing with it.
        unsafe { SendMessageW(self.handle(), KEEPS, None, None) };
    }

    /// Puts it there, drawn for that scale from now on, at once.
    pub fn draws_for(self, scale: f32, area: Area) {
        let dots = (scale * 96.).round() as usize;
        let rect = RECT {
            left: area.x,
            top: area.y,
            right: area.x + area.width,
            bottom: area.y + area.height,
        };
        // SAFETY: the window is this thread's own: `rect` is read during the
        // call.
        unsafe {
            let there = LPARAM(&raw const rect as isize);
            SendMessageW(self.handle(), SCALE, Some(WPARAM(dots | dots << 16)), Some(there));
        }
        self.place(area);
        // SAFETY: as above.
        unsafe { SendMessageW(self.handle(), FRAME, None, None) };
    }

    /// As `draws_for`, for a window that isn't told of its frames: a picture's.
    #[cfg(feature = "pictures")]
    pub fn is_drawn_for(self, scale: f32, area: Area) {
        let dots = (scale * 96.).round() as usize;
        let rect =
            RECT { left: area.x, top: area.y, right: area.x + area.width, bottom: area.y + area.height };
        // SAFETY: the window is this thread's own: `rect` is read during the
        // call.
        unsafe {
            let there = LPARAM(&raw const rect as isize);
            SendMessageW(self.handle(), WM_DPICHANGED, Some(WPARAM(dots | dots << 16)), Some(there));
        }
        self.place(area);
    }

    /// Has the window, and nothing else, take the main button as down, up, or
    /// the pointer as there: `at` is counted in the pixels of the desktop.
    #[cfg(feature = "pictures")]
    pub fn is_told(self, down: Option<bool>, at: Point) {
        use windows::Win32::UI::WindowsAndMessaging::{WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE};
        let Some(area) = self.area() else { return };
        let (x, y) = ((at.x - area.x) as u16, (at.y - area.y) as u16);
        let there = LPARAM((u32::from(x) | u32::from(y) << 16) as isize);
        let message = match down {
            Some(true) => WM_LBUTTONDOWN,
            Some(false) => WM_LBUTTONUP,
            None => WM_MOUSEMOVE,
        };
        // SAFETY: a window that is gone is refused by the system.
        let _ = unsafe { PostMessageW(Some(self.handle()), message, WPARAM(0), there) };
    }

    /// Has the window take the pointer as there, at once, in its own pixels:
    /// it is under it until the system says it isn't, which is right after.
    #[cfg(feature = "pictures")]
    pub fn is_pointed_at(self, x: u16, y: u16) {
        use windows::Win32::UI::WindowsAndMessaging::WM_MOUSEMOVE;
        let there = LPARAM((u32::from(x) | u32::from(y) << 16) as isize);
        // SAFETY: the window is this thread's own.
        unsafe { SendMessageW(self.handle(), WM_MOUSEMOVE, None, Some(there)) };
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
            KEEPS => {
                (*frames).keeps.store(true, Ordering::Release);
                LRESULT(0)
            }
            SCALE => DefSubclassProc(window, WM_DPICHANGED, what, about),
            WM_DPICHANGED if (*frames).keeps.load(Ordering::Acquire) => LRESULT(0),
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

/// The pixels of the desktop in one of the points it is drawn in.
pub fn drawn_for(window: &Window) -> f32 {
    window.scale_factor()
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

/// Has Windows let the copy that runs already take the keyboard, as this one,
/// which the user just started, could.
pub fn lets_another_answer() {
    // SAFETY: it takes nothing of this program's.
    let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
}

/// Whether the user turned off the animations of Windows.
pub fn reduces_motion() -> bool {
    let mut moves = BOOL::from(true);
    // SAFETY: `moves` is what this one writes to, during the call only.
    let told = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&raw mut moves).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS::default(),
        )
    };
    told.is_ok() && !moves.as_bool()
}

/// What the screen on that output is known by, looked up again now and then:
/// the system takes its time to say it, and the screens are looked at often.
fn known(output: [u16; 32], whole: Area) -> u64 {
    const FRESH: Duration = Duration::from_secs(3);
    type Known = ([u16; 32], Area, u64, Instant);
    static KNOWN: Mutex<Vec<Known>> = Mutex::new(Vec::new());
    let mut all = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    all.retain(|(.., since)| since.elapsed() < FRESH);
    if let Some((.., known, _)) = all.iter().find(|(is, at, ..)| *is == output && *at == whole) {
        return *known;
    }
    /// The name of the screen itself, and not of its place among the others.
    const ITSELF: u32 = 1;
    let mut told = DISPLAY_DEVICEW {
        cb: size_of::<DISPLAY_DEVICEW>() as u32,
        ..Default::default()
    };
    // SAFETY: the name ends with a zero, as the system gave it; `told` is
    // written to during the call only.
    let found = unsafe { EnumDisplayDevicesW(PCWSTR(output.as_ptr()), 0, &mut told, ITSELF) };
    let named = found.as_bool() && told.DeviceID[0] != 0;
    let name: &[u16] = if named { &told.DeviceID } else { &output };
    let end = name.iter().position(|letter| *letter == 0).unwrap_or(name.len());
    let known = super::known_by(&String::from_utf16_lossy(&name[..end]));
    all.push((output, whole, known, Instant::now()));
    known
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
        let mut told = MONITORINFOEXW::default();
        told.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        let (mut across, mut down) = (96, 96);
        // SAFETY: each value is written to during its call only. The longer
        // form of what is told begins as the other, and says how long it is.
        unsafe {
            if GetMonitorInfoW(monitor, (&raw mut told).cast::<MONITORINFO>()).as_bool() {
                let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut across, &mut down);
                let whole = area(told.monitorInfo.rcMonitor);
                found.push((
                    told.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
                    Screen {
                        whole,
                        free: area(told.monitorInfo.rcWork),
                        scale: across as f32 / 96.,
                        known: known(told.szDevice, whole),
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
