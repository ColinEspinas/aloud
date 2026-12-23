//! Two windows made with nothing but Windows itself: the one the user is in,
//! and one with a control of each kind, to be acted in from behind.
//!
//! Each writes down what happens to it, as every window of the trial does,
//! in the same words: `save`, `corners on`, `name=…`, `activated`.

use super::counted;
use std::{fs::File, io::Write as _, path::Path, sync::Mutex};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::Gdi::{
            BeginPaint, COLOR_BTNFACE, CreateSolidBrush, EndPaint, FillRect, GetSysColorBrush,
            PAINTSTRUCT, TextOutW,
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Controls::{BST_CHECKED, ICC_BAR_CLASSES, INITCOMMONCONTROLSEX, InitCommonControlsEx},
            HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext},
            Input::KeyboardAndMouse::{SetFocus, VK_CONTROL, VK_F5},
            WindowsAndMessaging::*,
        },
    },
    core::{HSTRING, PCWSTR, w},
};

static BOOK: Mutex<Option<File>> = Mutex::new(None);

fn note(what: impl AsRef<str>) {
    if let Ok(mut book) = BOOK.lock()
        && let Some(book) = book.as_mut()
    {
        let _ = writeln!(book, "{}", what.as_ref());
    }
}

fn text_of(window: HWND) -> String {
    let mut text = [0; 4096];
    // SAFETY: the text is written within the buffer given.
    let length = unsafe { GetWindowTextW(window, &mut text) };
    String::from_utf16_lossy(&text[..length.max(0) as usize]).replace("\r\n", "⏎")
}

const SAVE: i32 = 1;
const CORNERS: i32 = 101;
const RED: i32 = 102;
const BLUE: i32 = 103;
const NAME: i32 = 104;
const NOTES: i32 = 105;
const SIZE: i32 = 106;
const LINES: i32 = 107;
const ASK: i32 = 108;
const OFF: i32 = 109;
const EXPORT: i32 = 201;
const GRID: i32 = 202;
const KEEP: i32 = 203;

fn low(value: usize) -> i32 {
    (value & 0xffff) as i32
}

fn high(value: usize) -> i32 {
    ((value >> 16) & 0xffff) as i32
}

/// What both windows write down of the keyboard and the front.
fn note_front(message: u32, wide: WPARAM) {
    match message {
        WM_ACTIVATE => note(if low(wide.0) == 0 { "deactivated" } else { "activated" }),
        WM_ACTIVATEAPP => note(if wide.0 == 0 { "app left" } else { "app entered" }),
        _ => {}
    }
}

unsafe extern "system" fn user(window: HWND, message: u32, wide: WPARAM, long: LPARAM) -> LRESULT {
    note_front(message, wide);
    match message {
        WM_SETFOCUS => note("keyboard here"),
        WM_KILLFOCUS => note("keyboard gone"),
        WM_KEYDOWN => note(format!("key {}", wide.0)),
        WM_CHAR => note(format!("wrote {}", wide.0)),
        WM_DESTROY => {
            // SAFETY: it ends this thread's own loop.
            unsafe { PostQuitMessage(0) };
            return LRESULT(0);
        }
        _ => {}
    }
    // SAFETY: what it was called with is given on.
    unsafe { DefWindowProcW(window, message, wide, long) }
}

/// A surface the application draws itself: nothing says what is in it.
unsafe extern "system" fn paper(window: HWND, message: u32, wide: WPARAM, long: LPARAM) -> LRESULT {
    let (x, y) = (low(long.0 as usize) as i16, high(long.0 as usize) as i16);
    match message {
        WM_LBUTTONDOWN => note(format!("paper down {x},{y}")),
        WM_LBUTTONUP => note(format!("paper up {x},{y}")),
        WM_RBUTTONUP => note(format!("paper right {x},{y}")),
        WM_MOUSEWHEEL => note(format!("paper wheel {}", high(wide.0) as i16)),
        WM_PAINT => {
            let mut told = PAINTSTRUCT::default();
            // SAFETY: what is begun is ended, with the same.
            unsafe {
                let screen = BeginPaint(window, &mut told);
                let brush = CreateSolidBrush(windows::Win32::Foundation::COLORREF(0x30_90_f0));
                FillRect(screen, &told.rcPaint, brush);
                let words: Vec<u16> = "Paper".encode_utf16().collect();
                let _ = TextOutW(screen, 8, 8, &words);
                let _ = EndPaint(window, &told);
            }
            return LRESULT(0);
        }
        _ => {}
    }
    // SAFETY: what it was called with is given on.
    unsafe { DefWindowProcW(window, message, wide, long) }
}

/// A dialog that waits for its button, as a question of an application's.
fn asks(over: HWND) {
    // SAFETY: the windows are this thread's own, and what is modal ends.
    unsafe {
        let instance = GetModuleHandleW(None).expect("this program");
        let dialog = CreateWindowExW(
            WS_EX_DLGMODALFRAME,
            w!("AloudTrialDialog"),
            w!("Keep the changes?"),
            WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_VISIBLE,
            260,
            260,
            360,
            160,
            Some(over),
            None,
            Some(instance.into()),
            None,
        )
        .expect("a dialog");
        let button = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("BUTTON"),
            w!("Keep"),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP,
            20,
            60,
            120,
            32,
            Some(dialog),
            Some(HMENU(1 as _)),
            Some(instance.into()),
            None,
        )
        .expect("its button");
        note("dialog open");
        let _ = windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow(over, false);
        let _ = SetFocus(Some(button));
        let mut message = MSG::default();
        while IsWindow(Some(dialog)).as_bool() && GetMessageW(&mut message, None, 0, 0).as_bool() {
            if !IsDialogMessageW(dialog, &message).as_bool() {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        note("dialog gone");
    }
}

unsafe extern "system" fn dialog(window: HWND, message: u32, wide: WPARAM, long: LPARAM) -> LRESULT {
    match message {
        WM_COMMAND if low(wide.0) == 1 => {
            note("keep");
            // SAFETY: both are this thread's own.
            unsafe {
                if let Ok(over) = GetWindow(window, GW_OWNER) {
                    let _ = windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow(over, true);
                }
                let _ = DestroyWindow(window);
            }
            return LRESULT(0);
        }
        WM_ACTIVATE => note(if low(wide.0) == 0 { "dialog deactivated" } else { "dialog activated" }),
        _ => {}
    }
    // SAFETY: what it was called with is given on.
    unsafe { DefWindowProcW(window, message, wide, long) }
}

unsafe extern "system" fn plain(window: HWND, message: u32, wide: WPARAM, long: LPARAM) -> LRESULT {
    note_front(message, wide);
    let part = || HWND(long.0 as *mut _);
    match message {
        WM_COMMAND => {
            let (which, told) = (low(wide.0), high(wide.0) as u32);
            match (which, told) {
                (SAVE, BN_CLICKED) => note("save"),
                (CORNERS, BN_CLICKED) => {
                    // SAFETY: the control is this window's own.
                    let on = unsafe { SendMessageW(part(), BM_GETCHECK, None, None) }.0;
                    note(if on == BST_CHECKED.0 as isize { "corners on" } else { "corners off" });
                }
                (RED, BN_CLICKED) => note("colour red"),
                (BLUE, BN_CLICKED) => note("colour blue"),
                (NAME, EN_CHANGE) => note(format!("name={}", text_of(part()))),
                (NOTES, EN_CHANGE) => note(format!("notes={}", text_of(part()))),
                (NAME, EN_SETFOCUS) => note("focus name"),
                (SIZE, CBN_SELCHANGE) => {
                    // SAFETY: the control is this window's own.
                    let at = unsafe { SendMessageW(part(), CB_GETCURSEL, None, None) }.0;
                    note(format!("size={}", ["Small", "Medium", "Large"][at.clamp(0, 2) as usize]));
                }
                (LINES, LBN_SELCHANGE) => {
                    // SAFETY: the control is this window's own.
                    let at = unsafe { SendMessageW(part(), LB_GETCURSEL, None, None) }.0;
                    note(format!("line={}", at + 1));
                }
                (ASK, BN_CLICKED) => asks(window),
                (EXPORT, _) => note("export"),
                (GRID, _) => note("grid"),
                (KEEP, _) => note("shortcut save"),
                _ => {}
            }
            return LRESULT(0);
        }
        WM_INITMENUPOPUP => note("menu open"),
        WM_DESTROY => {
            // SAFETY: it ends this thread's own loop.
            unsafe { PostQuitMessage(0) };
            return LRESULT(0);
        }
        _ => {}
    }
    // SAFETY: what it was called with is given on.
    unsafe { DefWindowProcW(window, message, wide, long) }
}

fn class(name: PCWSTR, does: WNDPROC) {
    // SAFETY: the class is of this program's own.
    unsafe {
        let class = WNDCLASSW {
            lpfnWndProc: does,
            hInstance: GetModuleHandleW(None).expect("this program").into(),
            lpszClassName: name,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hbrBackground: GetSysColorBrush(COLOR_BTNFACE),
            ..Default::default()
        };
        assert_ne!(RegisterClassW(&class), 0);
    }
}

fn begin(book: &Path) {
    if let Ok(mut kept) = BOOK.lock() {
        *kept = Some(File::create(book).expect("a file to write in"));
    }
    counted::begin(|what| note(what));
    // SAFETY: it says how this program counts.
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
}

/// The window the user is in while the rest goes on.
pub fn the_user(book: &Path) {
    begin(book);
    class(w!("AloudTrialUser"), Some(user));
    // SAFETY: the window and its loop are this thread's own.
    unsafe {
        let window = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("AloudTrialUser"),
            w!("The user is here"),
            WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            900,
            40,
            700,
            500,
            None,
            None,
            Some(GetModuleHandleW(None).expect("this program").into()),
            None,
        )
        .expect("a window");
        let _ = SetForegroundWindow(window);
        let _ = SetFocus(Some(window));
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}

/// The window that is acted in.
pub fn the_window(book: &Path) {
    begin(book);
    // SAFETY: every window is this thread's own, and so is the loop.
    unsafe {
        let _ = InitCommonControlsEx(&INITCOMMONCONTROLSEX {
            dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_BAR_CLASSES,
        });
        class(w!("AloudTrialPlain"), Some(plain));
        class(w!("AloudTrialPaper"), Some(paper));
        class(w!("AloudTrialDialog"), Some(dialog));
        let instance = GetModuleHandleW(None).expect("this program");
        let file = CreatePopupMenu().expect("a menu");
        let _ = AppendMenuW(file, MF_STRING, EXPORT as usize, w!("Export"));
        let _ = AppendMenuW(file, MF_STRING, GRID as usize, w!("Grid"));
        let bar = CreateMenu().expect("a bar");
        let _ = AppendMenuW(bar, MF_POPUP, file.0 as usize, w!("File"));
        let window = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("AloudTrialPlain"),
            w!("Trial plain"),
            WS_OVERLAPPEDWINDOW | WS_VISIBLE | WS_CLIPCHILDREN,
            40,
            40,
            760,
            620,
            None,
            Some(bar),
            Some(instance.into()),
            None,
        )
        .expect("a window");
        let put = |kind: PCWSTR, name: &str, style: u32, at: RECT, id: i32| {
            CreateWindowExW(
                if kind == w!("EDIT") || kind == w!("LISTBOX") {
                    WS_EX_CLIENTEDGE
                } else {
                    WINDOW_EX_STYLE(0)
                },
                kind,
                &HSTRING::from(name),
                WS_CHILD | WS_VISIBLE | WINDOW_STYLE(style),
                at.left,
                at.top,
                at.right,
                at.bottom,
                Some(window),
                Some(HMENU(id as isize as *mut _)),
                Some(instance.into()),
                None,
            )
            .expect("a control")
        };
        let at = |left, top, right, bottom| RECT { left, top, right, bottom };
        let tab = WS_TABSTOP.0;
        put(w!("BUTTON"), "Save", tab | BS_DEFPUSHBUTTON as u32, at(20, 20, 120, 32), SAVE);
        put(w!("BUTTON"), "Ask", tab, at(160, 20, 120, 32), ASK);
        let off = put(w!("BUTTON"), "Off", tab, at(300, 20, 120, 32), OFF);
        let _ = windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow(off, false);
        put(
            w!("BUTTON"),
            "Round corners",
            tab | BS_AUTOCHECKBOX as u32,
            at(20, 70, 200, 28),
            CORNERS,
        );
        put(
            w!("BUTTON"),
            "Red",
            tab | WS_GROUP.0 | BS_AUTORADIOBUTTON as u32,
            at(240, 70, 100, 28),
            RED,
        );
        put(w!("BUTTON"), "Blue", BS_AUTORADIOBUTTON as u32, at(350, 70, 100, 28), BLUE);
        put(w!("STATIC"), "Name", WS_GROUP.0, at(20, 116, 80, 24), 0);
        put(w!("EDIT"), "", tab | ES_AUTOHSCROLL as u32, at(110, 112, 300, 28), NAME);
        put(w!("STATIC"), "Notes", 0, at(20, 156, 80, 24), 0);
        put(
            w!("EDIT"),
            "",
            tab | WS_VSCROLL.0 | (ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN) as u32,
            at(110, 152, 300, 90),
            NOTES,
        );
        put(w!("STATIC"), "Size", 0, at(20, 262, 80, 24), 0);
        let size =
            put(w!("COMBOBOX"), "", tab | CBS_DROPDOWNLIST as u32, at(110, 258, 200, 200), SIZE);
        for one in ["Small", "Medium", "Large"] {
            let one = HSTRING::from(one);
            SendMessageW(size, CB_ADDSTRING, None, Some(LPARAM(one.as_ptr() as isize)));
        }
        SendMessageW(size, CB_SETCURSEL, Some(WPARAM(0)), None);
        put(w!("STATIC"), "Lines", 0, at(20, 286, 80, 20), 0);
        let lines = put(
            w!("LISTBOX"),
            "Lines",
            tab | WS_VSCROLL.0 | LBS_NOTIFY as u32,
            at(20, 310, 390, 200),
            LINES,
        );
        for one in 1..=200 {
            let one = HSTRING::from(format!("Line {one}"));
            SendMessageW(lines, LB_ADDSTRING, None, Some(LPARAM(one.as_ptr() as isize)));
        }
        put(w!("AloudTrialPaper"), "", 0, at(440, 120, 280, 390), 0);
        let keys = CreateAcceleratorTableW(&[
            ACCEL {
                fVirt: FCONTROL | FVIRTKEY,
                key: u16::from(b'S'),
                cmd: KEEP as u16,
            },
            ACCEL {
                fVirt: FVIRTKEY,
                key: VK_F5.0,
                cmd: GRID as u16,
            },
        ])
        .expect("shortcuts");
        debug_assert_eq!(VK_CONTROL.0, 0x11);
        note("ready");
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            if TranslateAcceleratorW(window, keys, &message) != 0
                || IsDialogMessageW(window, &message).as_bool()
            {
                continue;
            }
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
        let _ = POINT::default();
    }
}
