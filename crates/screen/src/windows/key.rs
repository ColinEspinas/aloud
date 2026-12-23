//! The key, as Windows tells of it.
//!
//! The keyboard is followed by its raw input, which comes on the side of what
//! the programs get: nothing typed waits for this thread, and nothing can be
//! taken from it. The thread sleeps between two keys.

use super::{Happens, Key, Press, Presses};
use crate::windows::{OURS, raised};
use std::sync::mpsc::Sender;
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        System::Threading::GetCurrentThreadId,
        UI::{
            Input::{
                GetRawInputData, HRAWINPUT, KeyboardAndMouse::{
                    GetAsyncKeyState, VIRTUAL_KEY, VK_CONTROL, VK_F13, VK_LCONTROL, VK_LMENU,
                    VK_LSHIFT, VK_LWIN, VK_PACKET, VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_RWIN,
                    VK_SCROLL,
                },
                RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER, RAWKEYBOARD, RID_INPUT,
                RIDEV_INPUTSINK, RIDEV_REMOVE, RIM_TYPEKEYBOARD, RIM_TYPEMOUSE,
                RegisterRawInputDevices,
            },
            WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DestroyWindow, GetMessageW, HWND_MESSAGE,
                KillTimer, MSG, PostThreadMessageW, RI_KEY_BREAK, RI_KEY_E0,
                RI_MOUSE_BUTTON_4_DOWN, RI_MOUSE_BUTTON_5_DOWN, RI_MOUSE_LEFT_BUTTON_DOWN,
                RI_MOUSE_MIDDLE_BUTTON_DOWN, RI_MOUSE_RIGHT_BUTTON_DOWN, RI_MOUSE_WHEEL,
                SetTimer, WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP, WM_INPUT, WM_QUIT, WM_TIMER,
            },
        },
    },
    core::w,
};

/// Another key is the one.
const CHANGED: u32 = WM_APP + 1;
/// What a keyboard and a mouse are, among what can be plugged in.
const KEYBOARD: u16 = 6;
const MOUSE: u16 = 2;

/// The thread that watches, by its number.
pub struct Thread(u32);

impl Thread {
    pub fn set(&self, key: Option<Key>) {
        let key = key.and_then(|key| Key::offered().iter().position(|one| *one == key));
        self.post(CHANGED, key.map_or(0, |at| at + 1));
    }

    pub fn end(self) {
        self.post(WM_QUIT, 0);
    }

    fn post(&self, message: u32, with: usize) {
        // SAFETY: the thread reads its messages, or is gone and refused.
        let _ = unsafe { PostThreadMessageW(self.0, message, WPARAM(with), LPARAM(0)) };
    }
}

/// What Windows calls it.
fn code(key: Key) -> VIRTUAL_KEY {
    match key {
        Key::RightCtrl => VK_RCONTROL,
        Key::LeftCtrl => VK_LCONTROL,
        Key::RightOption => VK_RMENU,
        Key::RightCommand => VK_RWIN,
        Key::ScrollLock => VK_SCROLL,
        Key::F13 => VK_F13,
    }
}

pub fn number(key: Key) -> i64 {
    i64::from(code(key).0)
}

/// Which key `told` is of, its side included. Nothing for what isn't a press
/// of the user's.
fn pressed(told: &RAWKEYBOARD) -> Option<VIRTUAL_KEY> {
    // Half of what some keys send, and the letters a program types.
    if told.VKey >= 0xFF || told.VKey == VK_PACKET.0 || told.ExtraInformation as usize == OURS {
        return None;
    }
    let right = u32::from(told.Flags) & RI_KEY_E0 != 0;
    Some(match VIRTUAL_KEY(told.VKey) {
        VK_CONTROL if right => VK_RCONTROL,
        VK_CONTROL => VK_LCONTROL,
        key => key,
    })
}

fn is_down(key: VIRTUAL_KEY) -> bool {
    // SAFETY: it only looks at a key.
    unsafe { GetAsyncKeyState(i32::from(key.0)) < 0 }
}

/// Whether no other key is held that makes a shortcut with this one.
fn alone(key: VIRTUAL_KEY) -> bool {
    [
        VK_LCONTROL, VK_RCONTROL, VK_LSHIFT, VK_RSHIFT, VK_LMENU, VK_RMENU, VK_LWIN, VK_RWIN,
    ]
    .into_iter()
    .all(|other| other == key || !is_down(other))
}

/// Has Windows tell `window` of what a kind of device does, or no more.
fn hears(window: HWND, usage: u16, hears: bool) -> windows::core::Result<()> {
    let device = RAWINPUTDEVICE {
        usUsagePage: 1,
        usUsage: usage,
        dwFlags: if hears { RIDEV_INPUTSINK } else { RIDEV_REMOVE },
        hwndTarget: if hears { window } else { HWND::default() },
    };
    // SAFETY: the window is this thread's, and there until it ends.
    unsafe { RegisterRawInputDevices(&[device], size_of::<RAWINPUTDEVICE>() as u32) }
}

fn read(message: &MSG) -> Option<RAWINPUT> {
    let mut input = RAWINPUT::default();
    let mut size = size_of::<RAWINPUT>() as u32;
    // SAFETY: Windows writes at most `size` in `input`: what a keyboard or a
    // mouse says fits.
    let read = unsafe {
        GetRawInputData(
            HRAWINPUT(message.lParam.0 as *mut _),
            RID_INPUT,
            Some((&raw mut input).cast()),
            &mut size,
            size_of::<RAWINPUTHEADER>() as u32,
        )
    };
    (read != u32::MAX && read != 0).then_some(input)
}

/// Follows the key until it is told to end.
pub fn follow(told: &dyn Fn(Press), started: &Sender<Thread>) {
    // SAFETY: it is never shown: only its messages are read, here.
    let window = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            w!("STATIC"),
            None,
            WINDOW_STYLE::default(),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            None,
            None,
        )
    };
    let window = match window {
        Ok(window) => window,
        Err(error) => return log::warn!("key: it can't be watched: {error}"),
    };
    // The thread has had its queue since it has a window.
    // SAFETY: it only gives a number.
    let _ = started.send(Thread(unsafe { GetCurrentThreadId() }));
    let mut watched = Watched { window, key: None, presses: Presses::default(), mouse: false };
    let mut message = MSG::default();
    // SAFETY: the messages are this thread's.
    while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
        match message.message {
            CHANGED => watched.set(
                message.wParam.0.checked_sub(1).and_then(|at| Key::offered().get(at)).copied(),
                told,
            ),
            WM_INPUT => {
                if let Some(input) = read(&message) {
                    watched.on(&input, message.time, told);
                }
                // SAFETY: Windows lets go of what it kept for this message.
                unsafe { DefWindowProcW(window, WM_INPUT, message.wParam, message.lParam) };
            }
            WM_TIMER => watched.look(message.time, told),
            _ => {}
        }
        watched.waits(message.time);
    }
    watched.set(None, told);
    // SAFETY: it is this thread's, and nothing uses it any more.
    let _ = unsafe { DestroyWindow(window) };
}

struct Watched {
    window: HWND,
    key: Option<VIRTUAL_KEY>,
    presses: Presses,
    /// The mouse is followed too: only while the key may be pressed with it.
    mouse: bool,
}

impl Watched {
    fn set(&mut self, key: Option<Key>, told: &dyn Fn(Press)) {
        let key = key.map(code);
        if key == self.key {
            return;
        }
        self.presses.lost(&mut |press| told(press));
        if key.is_some() != self.key.is_some()
            && let Err(error) = hears(self.window, KEYBOARD, key.is_some())
        {
            log::warn!("key: it can't be watched: {error}");
        } else if key.is_some() && self.key.is_none() && !raised() {
            log::info!(
                "key: it works from any program but one run as administrator: Windows tells nothing of the keyboard while such a window is in front"
            );
        }
        self.key = key;
    }

    fn on(&mut self, input: &RAWINPUT, at: u32, told: &dyn Fn(Press)) {
        let Some(key) = self.key else { return };
        let happens = if input.header.dwType == RIM_TYPEKEYBOARD.0 {
            // SAFETY: it is what a keyboard says.
            let press = unsafe { input.data.keyboard };
            let up = u32::from(press.Flags) & RI_KEY_BREAK != 0;
            match pressed(&press) {
                Some(this) if this == key && up => Happens::Up,
                Some(this) if this == key => Happens::Down { alone: alone(key) },
                Some(_) if !up => Happens::Other,
                _ => return,
            }
        } else if input.header.dwType == RIM_TYPEMOUSE.0 {
            const PRESSES: u32 = RI_MOUSE_LEFT_BUTTON_DOWN
                | RI_MOUSE_RIGHT_BUTTON_DOWN
                | RI_MOUSE_MIDDLE_BUTTON_DOWN
                | RI_MOUSE_BUTTON_4_DOWN
                | RI_MOUSE_BUTTON_5_DOWN
                | RI_MOUSE_WHEEL;
            // SAFETY: it is what a mouse says, its buttons among it.
            let does = unsafe { input.data.mouse.Anonymous.Anonymous.usButtonFlags };
            if u32::from(does) & PRESSES == 0 {
                return;
            }
            Happens::Click
        } else {
            return;
        };
        self.presses.on(happens, at, &mut |press| told(press));
    }

    fn look(&mut self, at: u32, told: &dyn Fn(Press)) {
        if self.key.is_some_and(is_down) {
            self.presses.late(at, &mut |press| told(press));
        } else if self.presses.next(at).is_some() {
            log::info!("key: let go while Windows said nothing of the keyboard");
            self.presses.lost(&mut |press| told(press));
        }
    }

    /// Has Windows wake the thread when time decides, and only then.
    fn waits(&mut self, at: u32) {
        // SAFETY: the timer is of this window, and has no other.
        unsafe {
            match self.presses.next(at) {
                Some(after) => {
                    SetTimer(Some(self.window), 1, after, None);
                }
                None => {
                    let _ = KillTimer(Some(self.window), 1);
                }
            }
        }
        let mouse = self.presses.sees_clicks();
        if mouse != self.mouse {
            self.mouse = mouse;
            if let Err(error) = hears(self.window, MOUSE, mouse) {
                log::debug!("key: the mouse can't be followed: {error}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told(key: VIRTUAL_KEY, flags: u32) -> RAWKEYBOARD {
        RAWKEYBOARD { VKey: key.0, Flags: flags as u16, ..Default::default() }
    }

    #[test]
    fn the_two_ctrl_are_told_apart() {
        assert_eq!(pressed(&told(VK_CONTROL, RI_KEY_E0)), Some(VK_RCONTROL));
        assert_eq!(pressed(&told(VK_CONTROL, RI_KEY_E0 | RI_KEY_BREAK)), Some(VK_RCONTROL));
        // The one that comes with AltGr too.
        assert_eq!(pressed(&told(VK_CONTROL, 0)), Some(VK_LCONTROL));
        assert_eq!(pressed(&told(VK_SCROLL, 0)), Some(VK_SCROLL));
    }

    #[test]
    fn what_the_agent_types_is_not_the_user() {
        let ours = RAWKEYBOARD { ExtraInformation: OURS as u32, ..told(VK_CONTROL, 0) };
        assert_eq!(pressed(&ours), None);
        assert_eq!(pressed(&told(VK_PACKET, 0)), None);
        assert_eq!(pressed(&told(VIRTUAL_KEY(0xFF), RI_KEY_E0)), None);
    }
}
