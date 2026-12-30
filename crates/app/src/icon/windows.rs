//! By the clock of Windows. It has a thread of its own: its menu holds up the
//! one it is opened by for as long as it is.

use super::{Asked, Says};
use futures::channel::mpsc::UnboundedSender;
use std::{
    cell::RefCell,
    ffi::c_void,
    mem::size_of,
    sync::{Arc, Mutex, PoisonError, mpsc::channel},
};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            HiDpi::{GetDpiForSystem, GetDpiForWindow, GetSystemMetricsForDpi},
            Shell::{
                NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
                NIM_SETVERSION, NIN_SELECT, NOTIFYICON_VERSION_4, NOTIFYICONDATAW, Shell_NotifyIconW,
            },
            WindowsAndMessaging::{
                AppendMenuW, CreateIconFromResourceEx, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
                DestroyIcon, DestroyMenu, DestroyWindow, DispatchMessageW, FindWindowW, GetMessageW,
                HICON, KillTimer, LR_DEFAULTCOLOR, MF_SEPARATOR, MF_STRING, MSG, PostMessageW,
                PostQuitMessage, RegisterClassW, RegisterWindowMessageW, SM_CXSMICON, SMTO_NORMAL,
                SendMessageTimeoutW, SetForegroundWindow, SetMenuDefaultItem, SetTimer, TPM_NONOTIFY,
                TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenuEx, WM_APP, WM_CLOSE, WM_CONTEXTMENU,
                WM_DESTROY, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_NULL, WM_SETTINGCHANGE, WM_TIMER,
                WM_USER, WNDCLASSW, WS_EX_TOOLWINDOW, WS_POPUP,
            },
        },
    },
    core::{HSTRING, PCWSTR, w},
};

/// Every size of it, as Windows wants them.
const PICTURES: &[u8] = include_bytes!("../../../../assets/icon.ico");
/// What Windows tells of the mouse and the keys over it.
const OVER: u32 = WM_APP + 1;
/// Chosen with the keyboard, which the bindings don't have.
const BY_KEY: u32 = WM_USER + 1;
const NUMBER: u32 = 1;
/// The taskbar may be too busy to take it, as the user's session begins.
const AGAIN: u32 = 3_000;
const TIMES: u32 = 20;

pub struct Icon {
    window: isize,
    says: Arc<Mutex<Says>>,
}

/// What its thread has.
struct Here {
    says: Arc<Mutex<Says>>,
    asks: UnboundedSender<Asked>,
    /// What tells that the taskbar is there anew.
    begins: u32,
    /// Its picture, and how wide it is.
    picture: Option<(HICON, i32)>,
    tried: u32,
}

thread_local! {
    static HERE: RefCell<Option<Here>> = const { RefCell::new(None) };
}

impl Icon {
    pub fn new(says: Says, asks: UnboundedSender<Asked>) -> Option<Self> {
        let says = Arc::new(Mutex::new(says));
        let given = says.clone();
        let (told, window) = channel();
        let started = std::thread::Builder::new().name("icon".into()).spawn(move || {
            HERE.set(Some(Here { says: given, asks, begins: 0, picture: None, tried: 0 }));
            match opens() {
                Ok(window) => {
                    let _ = told.send(window.0 as isize);
                    follows();
                }
                Err(error) => log::warn!("icon: it can't be shown: {error}"),
            }
        });
        if let Err(error) = started {
            log::warn!("icon: it can't be shown: {error}");
        }
        Some(Self { window: window.recv().ok()?, says })
    }

    /// Its menu is made as it is opened.
    pub fn says(&self, says: Says) {
        *self.says.lock().unwrap_or_else(PoisonError::into_inner) = says;
    }

    pub fn goes(&self) {
        let window = HWND(self.window as *mut c_void);
        // SAFETY: a window that is gone is refused by the system.
        unsafe { SendMessageTimeoutW(window, WM_CLOSE, WPARAM(0), LPARAM(0), SMTO_NORMAL, 500, None) };
    }
}

/// A window that is never shown, to be told of what happens over the icon.
fn opens() -> windows::core::Result<HWND> {
    let name = w!("Aloud::Icon");
    // SAFETY: what is given is read during the calls, and `told` lives as long
    // as the program.
    unsafe {
        let module = GetModuleHandleW(None)?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(told),
            hInstance: module.into(),
            lpszClassName: name,
            ..Default::default()
        };
        RegisterClassW(&raw const class);
        let begins = RegisterWindowMessageW(w!("TaskbarCreated"));
        HERE.with_borrow_mut(|here| {
            if let Some(here) = here {
                here.begins = begins;
            }
        });
        let window = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            name,
            w!("Aloud"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(module.into()),
            None,
        )?;
        puts(window);
        Ok(window)
    }
}

fn follows() {
    let mut message = MSG::default();
    // SAFETY: `message` is written during the call, and read by the next.
    unsafe {
        while GetMessageW(&raw mut message, None, 0, 0).as_bool() {
            DispatchMessageW(&raw const message);
        }
    }
}

/// How wide the taskbar shows an icon.
fn side() -> i32 {
    // SAFETY: they only read what the system says.
    unsafe {
        let dots = match FindWindowW(w!("Shell_TrayWnd"), None) {
            Ok(taskbar) => GetDpiForWindow(taskbar),
            Err(_) => GetDpiForSystem(),
        };
        GetSystemMetricsForDpi(SM_CXSMICON, dots.max(96))
    }
}

/// The picture of the file that is as wide as `side`, or the next larger: the
/// place of its bytes in it.
fn picture_for(file: &[u8], side: i32) -> Option<&[u8]> {
    let number = |at: usize| Some(u32::from_le_bytes(file.get(at..at + 4)?.try_into().ok()?) as usize);
    let many = usize::from(u16::from_le_bytes(file.get(4..6)?.try_into().ok()?));
    let all = (0..many).filter_map(|one| {
        let at = 6 + 16 * one;
        let wide = match *file.get(at)? {
            0 => 256,
            wide => i32::from(wide),
        };
        let (long, from) = (number(at + 8)?, number(at + 12)?);
        Some((wide, file.get(from..from + long)?))
    });
    let mut all: Vec<_> = all.collect();
    all.sort_by_key(|(wide, _)| *wide);
    let next = all.iter().find(|(wide, _)| *wide >= side).or(all.last());
    next.map(|(_, bytes)| *bytes)
}

/// Puts it there, or its picture as large as the taskbar wants it now.
fn puts(window: HWND) {
    HERE.with_borrow_mut(|here| {
        let Some(here) = here else { return };
        let side = side();
        let before = here.picture.take_if(|(_, wide)| *wide != side);
        if here.picture.is_none() {
            // SAFETY: the bytes are read during the call.
            let made = picture_for(PICTURES, side).map(|bytes| unsafe {
                CreateIconFromResourceEx(bytes, true, 0x0003_0000, side, side, LR_DEFAULTCOLOR)
            });
            match made {
                Some(Ok(picture)) => here.picture = Some((picture, side)),
                Some(Err(error)) => log::warn!("icon: its picture can't be made: {error}"),
                None => {}
            }
        }
        let mut icon = about(window);
        icon.uFlags = NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP | NIF_ICON;
        icon.uCallbackMessage = OVER;
        icon.hIcon = here.picture.map(|(picture, _)| picture).unwrap_or_default();
        for (to, letter) in icon.szTip.iter_mut().zip(crate::words::NAME.encode_utf16()) {
            *to = letter;
        }
        // SAFETY: `icon` is read during the calls. The picture before is only
        // let go of once it is no longer shown.
        unsafe {
            let there = Shell_NotifyIconW(NIM_MODIFY, &raw const icon).as_bool();
            let put = there || Shell_NotifyIconW(NIM_ADD, &raw const icon).as_bool();
            if put {
                icon.Anonymous.uVersion = NOTIFYICON_VERSION_4;
                let _ = Shell_NotifyIconW(NIM_SETVERSION, &raw const icon);
                let _ = KillTimer(Some(window), 1);
                if !there {
                    log::info!("icon: it is by the clock, {side} pixels wide");
                }
                here.tried = 0;
            } else if here.tried < TIMES {
                here.tried += 1;
                SetTimer(Some(window), 1, AGAIN, None);
            } else {
                let _ = KillTimer(Some(window), 1);
                log::warn!("icon: there is no taskbar to put it in");
            }
            if let Some((before, _)) = before {
                let _ = DestroyIcon(before);
            }
        }
    });
}

fn about(window: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: window,
        uID: NUMBER,
        ..Default::default()
    }
}

fn asks(asked: Asked) {
    HERE.with_borrow(|here| {
        if let Some(here) = here {
            let _ = here.asks.unbounded_send(asked);
        }
    });
}

/// Opens its menu there, and tells what is chosen in it.
fn chooses(window: HWND, x: i32, y: i32) {
    let says = HERE.with_borrow(|here| {
        here.as_ref().map(|here| *here.says.lock().unwrap_or_else(PoisonError::into_inner))
    });
    let Some(menu) = says.map(Says::menu) else { return };
    // SAFETY: the menu is this thread's own; its words are read as they are
    // added. Nothing is borrowed while it is opened: it tells of other things.
    let chosen = unsafe {
        let Ok(shown) = CreatePopupMenu() else { return };
        for (at, line) in menu.iter().enumerate() {
            let _ = match line {
                Some((_, words)) => AppendMenuW(shown, MF_STRING, at + 1, &HSTRING::from(*words)),
                None => AppendMenuW(shown, MF_SEPARATOR, 0, PCWSTR::null()),
            };
        }
        // What a click on the icon does.
        let _ = SetMenuDefaultItem(shown, 0, 1);
        // Without it, a click elsewhere wouldn't close it.
        let _ = SetForegroundWindow(window);
        let how = TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON;
        let chosen = TrackPopupMenuEx(shown, how.0, x, y, window, None);
        let _ = PostMessageW(Some(window), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(shown);
        chosen.0
    };
    let line = usize::try_from(chosen - 1).ok().and_then(|at| menu.get(at).copied());
    if let Some((asked, _)) = line.flatten() {
        asks(asked);
    }
}

/// What happens to the window, and to the icon.
unsafe extern "system" fn told(window: HWND, message: u32, with: WPARAM, and: LPARAM) -> LRESULT {
    let begins = HERE.with(|here| here.try_borrow().ok().and_then(|here| Some(here.as_ref()?.begins)));
    match message {
        OVER => {
            let low = |number: usize| (number & 0xffff) as u16;
            match u32::from(low(and.0 as usize)) {
                NIN_SELECT | BY_KEY => asks(Asked::Opens),
                WM_CONTEXTMENU => {
                    let (x, y) = (low(with.0) as i16, low(with.0 >> 16) as i16);
                    chooses(window, x.into(), y.into());
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_TIMER | WM_DISPLAYCHANGE | WM_DPICHANGED | WM_SETTINGCHANGE => {
            puts(window);
            LRESULT(0)
        }
        WM_CLOSE => {
            // SAFETY: the window is this thread's own.
            let _ = unsafe { DestroyWindow(window) };
            LRESULT(0)
        }
        WM_DESTROY => {
            let icon = about(window);
            // SAFETY: what is given is read during the call.
            unsafe {
                let _ = Shell_NotifyIconW(NIM_DELETE, &raw const icon);
                PostQuitMessage(0);
            }
            LRESULT(0)
        }
        begun if Some(begun) == begins && begun != 0 => {
            puts(window);
            LRESULT(0)
        }
        // SAFETY: they are what the system gave.
        _ => unsafe { DefWindowProcW(window, message, with, and) },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_taskbar_is_given_a_picture_as_large_as_it_shows_or_larger() {
        // A PNG says how wide it is after its first words.
        let wide = |side| {
            let bytes = picture_for(PICTURES, side).expect("one");
            assert_eq!(&bytes[1..4], b"PNG");
            i32::from_be_bytes(bytes[16..20].try_into().expect("four"))
        };
        for (side, given) in [(16, 16), (17, 20), (24, 24), (32, 32), (36, 40), (64, 64), (65, 128), (900, 256)] {
            assert_eq!(wide(side), given, "{side}");
        }
        assert_eq!(picture_for(&PICTURES[..20], 16), None);
    }

    #[test]
    fn windows_makes_an_icon_of_each_picture() {
        for side in [16, 20, 24, 32, 40, 48, 64, 128, 256] {
            let bytes = picture_for(PICTURES, side).expect("one");
            // SAFETY: the bytes are read during the call, and the icon is let
            // go of once.
            unsafe {
                let made = CreateIconFromResourceEx(bytes, true, 0x0003_0000, side, side, LR_DEFAULTCOLOR);
                DestroyIcon(made.expect("an icon")).expect("let go of");
            }
        }
    }
}
