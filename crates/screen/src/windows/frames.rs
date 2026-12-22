//! The windows of the other applications.

use super::{capture::area, input};
use crate::machine::{Area, Done, Frame, Handling, Trouble};
use std::{path::Path, time::Duration};
use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE, HWND, LPARAM, RECT, WPARAM},
        Graphics::Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute},
        Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation},
        System::Threading::{
            GetCurrentProcessId, OpenProcess, OpenProcessToken, PROCESS_NAME_WIN32,
            PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
        },
        UI::WindowsAndMessaging::{
            EnumWindows, GA_ROOT, GWL_EXSTYLE, GetAncestor, GetClassNameW, GetForegroundWindow,
            GetWindowLongPtrW, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, IsIconic,
            IsWindow, IsWindowVisible, IsZoomed, PostMessageW, SW_MAXIMIZE, SW_MINIMIZE,
            SW_RESTORE, SetForegroundWindow, ShowWindowAsync, WM_CLOSE, WS_EX_NOACTIVATE,
            WS_EX_TOOLWINDOW,
        },
    },
    core::{BOOL, PWSTR},
};

pub fn window(id: isize) -> HWND {
    HWND(id as *mut _)
}

fn process_of(window: HWND) -> u32 {
    let mut process = 0;
    // SAFETY: `process` is written to during the call only.
    unsafe { GetWindowThreadProcessId(window, Some(&mut process)) };
    process
}

pub fn is_ours(window: HWND) -> bool {
    // SAFETY: it only gives a number.
    process_of(window) == unsafe { GetCurrentProcessId() }
}

fn class_of(window: HWND) -> String {
    let mut name = [0; 128];
    // SAFETY: the name is written within the buffer given.
    let length = unsafe { GetClassNameW(window, &mut name) };
    String::from_utf16_lossy(&name[..length.max(0) as usize])
}

fn title_of(window: HWND) -> String {
    let mut title = [0; 512];
    // SAFETY: the title is written within the buffer given.
    let length = unsafe { GetWindowTextW(window, &mut title) };
    String::from_utf16_lossy(&title[..length.max(0) as usize])
        .trim()
        .to_string()
}

fn area_of(window: HWND) -> Area {
    let mut rect = RECT::default();
    // SAFETY: both write a rectangle to `rect`, of the size given.
    unsafe {
        // Without the shadow Windows counts in a window.
        let drawn = DwmGetWindowAttribute(
            window,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&raw mut rect).cast(),
            size_of::<RECT>() as u32,
        );
        if drawn.is_err() {
            let _ = GetWindowRect(window, &mut rect);
        }
    }
    area(rect)
}

/// Whether it is on this desktop: Windows keeps some it doesn't show.
fn shown(window: HWND) -> bool {
    let mut cloaked = 0_u32;
    // SAFETY: a number is written to `cloaked`, of the size given.
    unsafe {
        IsWindowVisible(window).as_bool()
            && (DwmGetWindowAttribute(
                window,
                DWMWA_CLOAKED,
                (&raw mut cloaked).cast(),
                size_of::<u32>() as u32,
            )
            .is_err()
                || cloaked == 0)
    }
}

/// The program a window is of, and whether it is run as administrator.
fn program_of(window: HWND) -> (String, bool) {
    // SAFETY: what is opened is closed, and the name is written within the
    // buffer given.
    unsafe {
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process_of(window))
        else {
            return (String::new(), false);
        };
        let mut path = [0; 1024];
        let mut length = path.len() as u32;
        let named = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(path.as_mut_ptr()),
            &mut length,
        );
        let name = named
            .ok()
            .map(|()| String::from_utf16_lossy(&path[..length as usize]))
            .and_then(|path| Some(Path::new(&path).file_stem()?.to_string_lossy().into_owned()))
            .unwrap_or_default();
        let raised = elevated(process);
        let _ = CloseHandle(process);
        (name, raised)
    }
}

/// Whether `process` is run as administrator. One that doesn't say is
/// above this one, and is.
fn elevated(process: HANDLE) -> bool {
    let mut token = HANDLE::default();
    let mut elevation = TOKEN_ELEVATION::default();
    let mut length = 0;
    // SAFETY: the token is closed, and the answer is written to
    // `elevation`, of the size given.
    unsafe {
        if OpenProcessToken(process, TOKEN_QUERY, &mut token).is_err() {
            return true;
        }
        let told = GetTokenInformation(
            token,
            TokenElevation,
            Some((&raw mut elevation).cast()),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut length,
        );
        let _ = CloseHandle(token);
        told.is_ok() && elevation.TokenIsElevated != 0
    }
}

/// Says no when Windows would let nothing be done in `window`: it is run as
/// administrator, and this isn't.
pub fn reachable(target: HWND) -> Done {
    // SAFETY: it only looks for the window's own.
    let root = unsafe { GetAncestor(target, GA_ROOT) };
    if root.is_invalid() || is_ours(root) || !program_of(root).1 {
        return Ok(());
    }
    // SAFETY: this process's own handle needs no closing.
    if elevated(unsafe { windows::Win32::System::Threading::GetCurrentProcess() }) {
        return Ok(());
    }
    Err(Trouble(format!(
        "“{}” runs as administrator: Windows lets no other application act in it. The user has to do this themselves.",
        title_of(root)
    )))
}

/// The windows of the desktop, from the front to the back.
fn every() -> Vec<HWND> {
    unsafe extern "system" fn each(window: HWND, found: LPARAM) -> BOOL {
        // SAFETY: `found` is the list given below, for the time of the call.
        let found = unsafe { &mut *(found.0 as *mut Vec<HWND>) };
        if shown(window) && !is_ours(window) {
            found.push(window);
        }
        true.into()
    }
    let mut found: Vec<HWND> = Vec::new();
    // SAFETY: the list outlives the call, which alone uses it.
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&raw mut found as isize)) };
    found
}

fn style_of(window: HWND) -> u32 {
    // SAFETY: it only gives a number.
    unsafe { GetWindowLongPtrW(window, GWL_EXSTYLE) as u32 }
}

/// The desktop itself, under every window.
fn is_desktop(window: HWND) -> bool {
    matches!(class_of(window).as_str(), "Progman" | "WorkerW")
}

fn frame(window: HWND) -> Frame {
    let title = if is_desktop(window) {
        "Desktop".into()
    } else {
        title_of(window)
    };
    Frame {
        id: window.0 as isize,
        title,
        program: program_of(window).0,
        area: area_of(window),
        // SAFETY: it only looks at the window.
        minimised: unsafe { IsIconic(window) }.as_bool(),
    }
}

pub fn all() -> Vec<Frame> {
    // SAFETY: it only gives the window in front.
    let front = unsafe { GetForegroundWindow() };
    let mut found: Vec<HWND> = every()
        .into_iter()
        .filter(|&window| {
            let style = style_of(window);
            window == front
                || (style & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) == 0
                    && !is_desktop(window)
                    && !title_of(window).is_empty())
        })
        .collect();
    // The one in front may be below those that stay on top.
    found.sort_by_key(|&window| window != front);
    found
        .into_iter()
        .map(frame)
        .filter(|frame| frame.minimised || (frame.area.width > 1 && frame.area.height > 1))
        .collect()
}

/// The window `id`, after what it opened over itself: menus and lists are
/// windows of their own, without a title.
pub fn with_popups(id: isize) -> Vec<isize> {
    let process = process_of(window(id));
    let mut found: Vec<isize> = every()
        .into_iter()
        .take_while(|above| above.0 as isize != id)
        .filter(|&above| process_of(above) == process && title_of(above).is_empty())
        .map(|above| above.0 as isize)
        .take(4)
        .collect();
    found.push(id);
    found
}

/// Brings `target` to the front, which Windows refuses to a program the
/// user isn't in: a key that does nothing makes it the last one used.
fn bring(target: HWND) -> bool {
    for tried in 0..3 {
        // SAFETY: the window may be gone: it is then refused.
        unsafe {
            if IsIconic(target).as_bool() {
                let _ = ShowWindowAsync(target, SW_RESTORE);
            }
            let _ = SetForegroundWindow(target);
        }
        for _ in 0..10 {
            // SAFETY: it only gives the window in front.
            if unsafe { GetForegroundWindow() } == target {
                return true;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        if tried < 2 {
            input::nothing();
        }
    }
    false
}

pub fn handle(id: isize, handling: Handling) -> Done {
    let target = window(id);
    // SAFETY: a window that is gone is refused by each.
    unsafe {
        if !IsWindow(Some(target)).as_bool() {
            return Err(Trouble("That window is closed already.".into()));
        }
        match handling {
            Handling::Front => {
                return if bring(target) {
                    Ok(())
                } else {
                    Err(Trouble("Windows kept that window behind the others.".into()))
                };
            }
            Handling::Minimise => {
                let _ = ShowWindowAsync(target, SW_MINIMIZE);
            }
            Handling::Maximise => {
                bring(target);
                let _ = ShowWindowAsync(target, SW_MAXIMIZE);
            }
            Handling::Restore => {
                if IsIconic(target).as_bool() || IsZoomed(target).as_bool() {
                    let _ = ShowWindowAsync(target, SW_RESTORE);
                }
            }
            Handling::Close => {
                reachable(target)?;
                PostMessageW(Some(target), WM_CLOSE, WPARAM(0), LPARAM(0))
                    .map_err(|error| Trouble(format!("It couldn't be closed: {error}")))?;
            }
        }
    }
    Ok(())
}

pub fn give_way() {
    // SAFETY: it only gives the window in front.
    let front = unsafe { GetForegroundWindow() };
    if !front.is_invalid() && !is_ours(front) {
        return;
    }
    if let Some(next) = all().into_iter().find(|frame| !frame.minimised) {
        bring(window(next.id));
    }
}
