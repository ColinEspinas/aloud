//! Counts, in this very program, each call that would take the front, the
//! pointer, the keyboard or the clipboard from the user.
//!
//! On a desktop nobody sees, Windows refuses all of them and says nothing:
//! who asked is only known where it is asked. Each is replaced by one that
//! says it was called and refuses, as Windows does there: the clipboard,
//! which is the user's own on every desktop, is never opened.

use std::sync::OnceLock;
use windows::{
    Win32::{
        Foundation::HWND,
        System::{
            LibraryLoader::{GetModuleHandleW, GetProcAddress},
            Memory::{PAGE_EXECUTE_READWRITE, PAGE_PROTECTION_FLAGS, VirtualProtect},
        },
    },
    core::{PCSTR, s, w},
};

static SAYS: OnceLock<fn(&str)> = OnceLock::new();

fn say(what: &str) {
    if let Some(says) = SAYS.get() {
        says(what);
    }
}

unsafe extern "system" fn front(_: HWND) -> i32 {
    say("!asks for the front");
    0
}

unsafe extern "system" fn switches(_: HWND, _: i32) {
    say("!switches to a window");
}

unsafe extern "system" fn input(_: u32, _: *const u8, _: i32) -> u32 {
    say("!uses the pointer or the keyboard");
    0
}

unsafe extern "system" fn mouse(_: u32, _: u32, _: u32, _: u32, _: usize) {
    say("!uses the pointer");
}

unsafe extern "system" fn keys(_: u8, _: u8, _: u32, _: usize) {
    say("!uses the keyboard");
}

unsafe extern "system" fn moves(_: i32, _: i32) -> i32 {
    say("!moves the pointer");
    0
}

unsafe extern "system" fn clipboard(_: HWND) -> i32 {
    say("!opens the clipboard");
    0
}

fn replace(name: PCSTR, with: usize) {
    // SAFETY: the function is of this program's own memory, twelve bytes long
    // at least, and called by nothing yet.
    unsafe {
        let user32 = GetModuleHandleW(w!("user32.dll")).expect("user32");
        let at = GetProcAddress(user32, name).expect("the function") as *mut u8;
        let mut before = PAGE_PROTECTION_FLAGS(0);
        VirtualProtect(at.cast(), 12, PAGE_EXECUTE_READWRITE, &mut before).expect("writable");
        // mov rax, with; jmp rax
        let mut code = [0x48, 0xb8, 0, 0, 0, 0, 0, 0, 0, 0, 0xff, 0xe0];
        code[2..10].copy_from_slice(&with.to_le_bytes());
        std::ptr::copy_nonoverlapping(code.as_ptr(), at, code.len());
        let _ = VirtualProtect(at.cast(), 12, before, &mut before);
    }
}

pub fn begin(says: fn(&str)) {
    if SAYS.get().is_none() {
        replace(s!("SetForegroundWindow"), front as *const () as usize);
        but_the_front(says);
    }
}

/// The same, for one that has to bring its own window to the front.
#[allow(dead_code)]
pub fn but_the_front(says: fn(&str)) {
    if SAYS.set(says).is_err() {
        return;
    }
    replace(s!("SwitchToThisWindow"), switches as *const () as usize);
    replace(s!("SendInput"), input as *const () as usize);
    replace(s!("mouse_event"), mouse as *const () as usize);
    replace(s!("keybd_event"), keys as *const () as usize);
    replace(s!("SetCursorPos"), moves as *const () as usize);
    replace(s!("OpenClipboard"), clipboard as *const () as usize);
}
