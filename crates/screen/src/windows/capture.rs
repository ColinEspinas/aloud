//! The screens and their pixels.

use crate::machine::{Area, Display, Done, Pixels, Trouble};
use std::{
    sync::Mutex,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, RECT},
        Graphics::{
            Dwm::DwmFlush,
            Gdi::{
                BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CAPTUREBLT, CreateCompatibleDC,
                CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, EnumDisplayMonitors,
                GetDC, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO, ROP_CODE, ReleaseDC, SRCCOPY,
                SelectObject,
            },
        },
        Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow},
        UI::{
            HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
            WindowsAndMessaging::{
                EnumWindows, GetWindowDisplayAffinity, GetWindowRect, IsWindowVisible, MONITORINFOF_PRIMARY,
                SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE, WDA_NONE,
            },
        },
    },
    core::BOOL,
};

pub fn displays() -> Vec<Display> {
    unsafe extern "system" fn each(
        monitor: HMONITOR,
        _: HDC,
        _: *mut RECT,
        found: LPARAM,
    ) -> BOOL {
        // SAFETY: `found` is the list given below, for the time of the call.
        let found = unsafe { &mut *(found.0 as *mut Vec<(bool, Display)>) };
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: the monitor is the one the system gives, and `info` is
        // of the size it says.
        if unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool() {
            let (mut across, mut down) = (96, 96);
            // SAFETY: both are written to during the call only.
            let _ = unsafe {
                GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut across, &mut down)
            };
            found.push((
                info.dwFlags & MONITORINFOF_PRIMARY != 0,
                Display {
                    area: area(info.rcMonitor),
                    scale: across as f32 / 96.,
                },
            ));
        }
        true.into()
    }
    let mut found: Vec<(bool, Display)> = Vec::new();
    // SAFETY: the list outlives the call, which alone uses it.
    let _ = unsafe {
        EnumDisplayMonitors(None, None, Some(each), LPARAM(&raw mut found as isize))
    };
    found.sort_by_key(|(first, display)| (!first, display.area.x, display.area.y));
    found.into_iter().map(|(_, display)| display).collect()
}

pub fn area(rect: RECT) -> Area {
    Area {
        x: rect.left,
        y: rect.top,
        width: rect.right - rect.left,
        height: rect.bottom - rect.top,
    }
}

/// The application's own windows that can be seen.
fn ours() -> Vec<HWND> {
    unsafe extern "system" fn each(window: HWND, found: LPARAM) -> BOOL {
        // SAFETY: `found` is the list given below, for the time of the call.
        let found = unsafe { &mut *(found.0 as *mut Vec<HWND>) };
        // SAFETY: the window is the one the system gives.
        if super::frames::is_ours(window) && unsafe { IsWindowVisible(window) }.as_bool() {
            found.push(window);
        }
        true.into()
    }
    let mut found: Vec<HWND> = Vec::new();
    // SAFETY: the list outlives the call, which alone uses it.
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&raw mut found as isize)) };
    found
}

/// Where they are.
pub fn our_areas() -> Vec<Area> {
    let mut areas = Vec::new();
    for window in ours() {
        let mut rect = RECT::default();
        // SAFETY: `rect` is written to during the call only.
        if unsafe { GetWindowRect(window, &mut rect) }.is_ok() {
            areas.push(area(rect));
        }
    }
    areas
}

/// The application's windows, left out of what is captured for as long as
/// this is held. They are seen on the screen all along, and in what the
/// user records or shares the rest of the time.
struct LeftOut(Vec<HWND>);

impl LeftOut {
    fn new() -> Self {
        let mut out = Vec::new();
        for window in ours() {
            let mut now = 0;
            // SAFETY: the window is this process's, and `now` is written to
            // during the call only.
            unsafe {
                if GetWindowDisplayAffinity(window, &mut now).is_ok()
                    && now == WDA_NONE.0
                    && SetWindowDisplayAffinity(window, WDA_EXCLUDEFROMCAPTURE).is_ok()
                {
                    out.push(window);
                }
            }
        }
        if !out.is_empty() {
            // It counts from the next time the desktop is drawn.
            // SAFETY: it only waits.
            let _ = unsafe { DwmFlush().and_then(|()| DwmFlush()) };
        }
        Self(out)
    }
}

impl Drop for LeftOut {
    fn drop(&mut self) {
        for window in &self.0 {
            // SAFETY: the window is this process's, or is gone and refused.
            let _ = unsafe { SetWindowDisplayAffinity(*window, WDA_NONE) };
        }
    }
}

/// Two pictures at once would show each other's windows again.
static TAKING: Mutex<()> = Mutex::new(());

pub fn pixels(wanted: Area) -> Done<Pixels> {
    let _one = TAKING.lock().unwrap_or_else(|error| error.into_inner());
    let start = Instant::now();
    let out = LeftOut::new();
    let taken = copy(wanted);
    drop(out);
    let took = start.elapsed();
    if took > Duration::from_millis(150) {
        log::debug!("screen: a picture took {took:?}");
    }
    taken
}

/// The same, with the application's windows.
pub fn glimpse(wanted: Area) -> Done<Pixels> {
    copy(wanted)
}

fn copy(wanted: Area) -> Done<Pixels> {
    let refused = || {
        Trouble(
            "The screen can't be seen now: it is locked, or shows a prompt of the system's.".into(),
        )
    };
    if wanted.width <= 0 || wanted.height <= 0 {
        return Err(Trouble("There is no such part of the screen.".into()));
    }
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: wanted.width,
            // From the top down.
            biHeight: -wanted.height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: each thing made is given back below, the bitmap once its
    // pixels are copied; the bitmap has four bytes for each pixel.
    unsafe {
        let screen = GetDC(None);
        if screen.is_invalid() {
            return Err(refused());
        }
        let memory = CreateCompatibleDC(Some(screen));
        let mut bits = std::ptr::null_mut();
        let bitmap = CreateDIBSection(Some(memory), &info, DIB_RGB_COLORS, &mut bits, None, 0);
        let taken = match bitmap {
            Ok(bitmap) => {
                let before = SelectObject(memory, bitmap.into());
                let copied = BitBlt(
                    memory,
                    0,
                    0,
                    wanted.width,
                    wanted.height,
                    Some(screen),
                    wanted.x,
                    wanted.y,
                    ROP_CODE(SRCCOPY.0 | CAPTUREBLT.0),
                );
                let taken = copied.is_ok().then(|| {
                    let length = wanted.width as usize * wanted.height as usize * 4;
                    std::slice::from_raw_parts(bits.cast::<u8>(), length).to_vec()
                });
                SelectObject(memory, before);
                let _ = DeleteObject(bitmap.into());
                taken
            }
            Err(_) => None,
        };
        let _ = DeleteDC(memory);
        ReleaseDC(None, screen);
        taken.map_or_else(
            || Err(refused()),
            |bytes| {
                Ok(Pixels {
                    width: wanted.width as u32,
                    height: wanted.height as u32,
                    bytes,
                })
            },
        )
    }
}

/// The picture of `target`, that is at `wanted`, whatever is over it: it is
/// asked to draw itself, with what the graphics card draws in it.
pub fn of_window(target: HWND, wanted: Area) -> Done<Pixels> {
    let refused = || Trouble("The window can't be seen now.".into());
    let mut rect = RECT::default();
    // SAFETY: `rect` is written to during the call only.
    unsafe { GetWindowRect(target, &mut rect) }.map_err(|_| refused())?;
    let whole = area(rect);
    if whole.width <= 0 || whole.height <= 0 {
        return Err(refused());
    }
    let pixels = drawn(whole.width, whole.height, |into| {
        // Two: what is drawn by the graphics card too.
        // SAFETY: what it draws into lasts for the call.
        unsafe { PrintWindow(target, into, PRINT_WINDOW_FLAGS(2)) }.as_bool()
    })
    .ok_or_else(refused)?;
    // Windows counts the shadow of a window in it.
    Ok(match wanted.within(whole) {
        Some(seen) if seen != whole => crate::picture::cut(&pixels, whole, seen),
        _ => pixels,
    })
}

/// What `draws` draws, in a picture of this size.
fn drawn(width: i32, height: i32, draws: impl FnOnce(HDC) -> bool) -> Option<Pixels> {
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            // From the top down.
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: each thing made is given back, the bitmap once its pixels are
    // copied; it has four bytes for each pixel.
    unsafe {
        let memory = CreateCompatibleDC(None);
        let mut bits = std::ptr::null_mut();
        let bitmap = CreateDIBSection(Some(memory), &info, DIB_RGB_COLORS, &mut bits, None, 0);
        let taken = bitmap.ok().and_then(|bitmap| {
            let before = SelectObject(memory, bitmap.into());
            let taken = draws(memory).then(|| {
                let length = width as usize * height as usize * 4;
                std::slice::from_raw_parts(bits.cast::<u8>(), length).to_vec()
            });
            SelectObject(memory, before);
            let _ = DeleteObject(bitmap.into());
            taken
        });
        let _ = DeleteDC(memory);
        taken.map(|bytes| Pixels {
            width: width as u32,
            height: height as u32,
            bytes,
        })
    }
}
