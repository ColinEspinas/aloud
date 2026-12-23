//! The pointer and the keyboard, moved for the agent.
//!
//! The user's pointer is borrowed for the time of a press, and put back.

use super::{
    frames::{self, is_ours, reachable, window},
    hands::OURS,
    pointer,
};
use crate::{
    Borrowed, dragging,
    machine::{Button, Chord, Done, Key, Modifier, Point, Trouble},
};
use std::{
    thread::sleep,
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::{HWND, POINT},
    UI::{
        Input::KeyboardAndMouse::{
            GetKeyboardLayout, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBD_EVENT_FLAGS,
            KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, MAPVK_VK_TO_VSC,
            MOUSE_EVENT_FLAGS, MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN,
            MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MOVE,
            MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_VIRTUALDESK, MOUSEEVENTF_WHEEL,
            MOUSEINPUT, MapVirtualKeyW, SendInput, VIRTUAL_KEY, VK_BACK, VK_CONTROL, VK_DELETE,
            VK_DOWN, VK_END, VK_ESCAPE, VK_F1, VK_HOME, VK_INSERT, VK_LEFT, VK_LWIN, VK_MENU,
            VK_NEXT, VK_NONAME, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
            VkKeyScanExW,
        },
        WindowsAndMessaging::{
            GA_ROOT, GWL_EXSTYLE, GetAncestor, GetForegroundWindow, GetSystemMetrics, GetWindowLongPtrW,
            GetWindowThreadProcessId, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_SWAPBUTTON,
            SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SW_SHOWMINNOACTIVE, SWP_ASYNCWINDOWPOS,
            SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetCursorPos, SetWindowPos, ShowWindowAsync,
            WS_EX_TOPMOST, WindowFromPoint,
        },
    },
};

/// How long a window is given to take in where the pointer is.
const ARRIVED: Duration = Duration::from_millis(12);
/// How long the pointer stays after a press: some open their menu where it
/// is once they have taken the press in.
const PRESSED: Duration = Duration::from_millis(45);
const PRESSED_RIGHT: Duration = Duration::from_millis(140);
/// How long the application's own windows are given to let the pointer
/// through.
const LETS_THROUGH: Duration = Duration::from_millis(200);
const STEPS_BEHIND: Duration = Duration::from_millis(600);
const NOTCH: i32 = 120;
/// The characters written at once: some applications lose those of a longer
/// run.
const RUN: usize = 24;

fn give(inputs: &[INPUT]) -> Done {
    // SAFETY: each input is whole, of the size given.
    let given = unsafe { SendInput(inputs, size_of::<INPUT>() as i32) };
    if given as usize == inputs.len() {
        Ok(())
    } else {
        Err(Trouble(
            "Windows refused it: the screen is locked, or shows a prompt of the system's.".into(),
        ))
    }
}

fn mouse(flags: MOUSE_EVENT_FLAGS, x: i32, y: i32, data: i32) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx: x,
                dy: y,
                mouseData: data as u32,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: OURS,
            },
        },
    }
}

/// `at` as Windows wants it: in 65536ths of the whole desktop.
pub fn share(at: i32, start: i32, whole: i32) -> i32 {
    let whole = i64::from(whole.max(1));
    ((i64::from(at - start) * 65536 + whole - 1) / whole) as i32
}

fn moved(at: Point) -> INPUT {
    // SAFETY: each only gives a number.
    let [x, y, width, height] = [
        SM_XVIRTUALSCREEN,
        SM_YVIRTUALSCREEN,
        SM_CXVIRTUALSCREEN,
        SM_CYVIRTUALSCREEN,
    ]
    .map(|which| unsafe { GetSystemMetrics(which) });
    mouse(
        MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
        share(at.x, x, width),
        share(at.y, y, height),
        0,
    )
}

fn go(at: Point) -> Done {
    give(&[moved(at)])?;
    let now = pointer();
    if (now.x - at.x).abs() > 1 || (now.y - at.y).abs() > 1 {
        // SAFETY: it only moves the pointer.
        let _ = unsafe { SetCursorPos(at.x, at.y) };
    }
    Ok(())
}

/// The user's pointer back where it was, unless they moved it since.
fn back(before: Point, left_at: Point) {
    let now = pointer();
    if (now.x - left_at.x).abs() <= 2 && (now.y - left_at.y).abs() <= 2 {
        let _ = go(before);
    }
}

/// Puts the application's own window `ours` right behind `there`, what the
/// agent saw where that one is: it never sees that one, and couldn't know why
/// nothing is reached. The desktop has nothing behind it.
fn steps_behind(ours: HWND, there: Option<HWND>) {
    // SAFETY: it only moves a window of the application's, that may be gone.
    unsafe {
        match there {
            Some(there) => {
                let stays = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS;
                let _ = SetWindowPos(ours, Some(there), 0, 0, 0, 0, stays);
            }
            None => {
                let _ = ShowWindowAsync(ours, SW_SHOWMINNOACTIVE);
            }
        }
    }
}

/// What is at `at`, once none of the application's own windows is in the way
/// there.
fn cleared(at: Point) -> Done<HWND> {
    let mut until = Instant::now() + LETS_THROUGH;
    let mut stepped = false;
    loop {
        // SAFETY: it only looks for the window there.
        let there = unsafe { WindowFromPoint(POINT { x: at.x, y: at.y }) };
        // SAFETY: the same.
        let whole = unsafe { GetAncestor(there, GA_ROOT) };
        if !is_ours(whole) {
            return Ok(there);
        }
        // What stays over the others lets the pointer through by itself.
        // SAFETY: it only gives a number.
        let over = unsafe { GetWindowLongPtrW(whole, GWL_EXSTYLE) } as u32 & WS_EX_TOPMOST.0 != 0;
        if !over && !stepped {
            log::info!("screen: the application's own window steps behind");
            let seen = frames::all().into_iter().find(|seen| !seen.minimised && seen.area.has(at));
            steps_behind(whole, seen.map(|seen| window(seen.id)));
            (stepped, until) = (true, Instant::now() + STEPS_BEHIND);
        } else if Instant::now() >= until {
            return Err(Trouble(
                "The application's own window is over it. The user has to move it.".into(),
            ));
        }
        sleep(Duration::from_millis(5));
    }
}

/// Borrows the pointer to do something at `at`: once none of the
/// application's own windows is in the way there.
fn borrowed(at: Point) -> Done<Borrowed> {
    let borrowed = Borrowed::new();
    cleared(at).and_then(reachable).map(|()| borrowed)
}

fn flags(button: Button) -> (MOUSE_EVENT_FLAGS, MOUSE_EVENT_FLAGS) {
    // What is given are the buttons as they lie: those of a left hand are
    // the other way round.
    // SAFETY: it only gives a number.
    let swapped = unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0;
    match (button, swapped) {
        (Button::Left, false) | (Button::Right, true) => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
        (Button::Right, false) | (Button::Left, true) => {
            (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP)
        }
        (Button::Middle, _) => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
    }
}

pub fn press(at: Point, button: Button, times: u8, held: &[Modifier]) -> Done {
    let _borrowed = borrowed(at)?;
    let before = pointer();
    go(at)?;
    sleep(ARRIVED);
    let (down, up) = flags(button);
    let mut inputs: Vec<INPUT> = held.iter().map(|held| pressed(modifier(*held), true)).collect();
    for _ in 0..times.clamp(1, 3) {
        inputs.push(mouse(down, 0, 0, 0));
        inputs.push(mouse(up, 0, 0, 0));
    }
    inputs.extend(held.iter().rev().map(|held| pressed(modifier(*held), false)));
    // Given at once: nothing of the user's comes between them.
    let given = give(&inputs);
    sleep(if button == Button::Right {
        PRESSED_RIGHT
    } else {
        PRESSED
    });
    back(before, at);
    given
}

pub fn hover(at: Point) -> Done {
    let _borrowed = borrowed(at)?;
    go(at)
}

pub fn drag(from: Point, to: Point, goes: &dyn Fn() -> bool) -> Done {
    let _borrowed = Borrowed::new();
    cleared(to)?;
    let _borrowed = borrowed(from)?;
    let before = pointer();
    let (down, up) = flags(Button::Left);
    go(from)?;
    sleep(ARRIVED);
    give(&[mouse(down, 0, 0, 0)])?;
    sleep(dragging::TAKES);
    let mut dragged = Ok(());
    let mut goes_on = true;
    for (at, stays) in dragging::path(from, to) {
        goes_on = goes();
        if !goes_on {
            break;
        }
        dragged = go(at);
        if dragged.is_err() {
            break;
        }
        sleep(stays);
    }
    let until = Instant::now() + dragging::STAYS;
    while goes_on && Instant::now() < until {
        sleep(ARRIVED);
        goes_on = goes();
    }
    let end = if goes_on { to } else { from };
    if !goes_on {
        // Let go of where it was, it stays there.
        let _ = go(from);
        sleep(ARRIVED);
    }
    // Whatever happened, the button is let go of.
    let left = give(&[mouse(up, 0, 0, 0)]);
    sleep(PRESSED);
    back(before, end);
    dragged.and(left)
}

pub fn scroll(at: Point, right: i32, down: i32, goes: &dyn Fn() -> bool) -> Done {
    let _borrowed = borrowed(at)?;
    let before = pointer();
    go(at)?;
    sleep(ARRIVED);
    let mut given = Ok(());
    'scrolls: for (notches, flag, way) in [
        (down, MOUSEEVENTF_WHEEL, -1),
        (right, MOUSEEVENTF_HWHEEL, 1),
    ] {
        for _ in 0..notches.abs().min(60) {
            if !goes() {
                break 'scrolls;
            }
            given = given.and(give(&[mouse(flag, 0, 0, way * notches.signum() * NOTCH)]));
            sleep(Duration::from_millis(6));
        }
    }
    sleep(PRESSED);
    back(before, at);
    given
}

fn key_input(key: VIRTUAL_KEY, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: key,
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: OURS,
            },
        },
    }
}

fn pressed(key: VIRTUAL_KEY, down: bool) -> INPUT {
    let extended = matches!(
        key,
        VK_DELETE
            | VK_INSERT
            | VK_HOME
            | VK_END
            | VK_PRIOR
            | VK_NEXT
            | VK_UP
            | VK_DOWN
            | VK_LEFT
            | VK_RIGHT
            | VK_LWIN
    );
    let mut flags = KEYBD_EVENT_FLAGS(0);
    if extended {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    if !down {
        flags |= KEYEVENTF_KEYUP;
    }
    // SAFETY: it only gives a number.
    let scan = unsafe { MapVirtualKeyW(u32::from(key.0), MAPVK_VK_TO_VSC) } as u16;
    key_input(key, scan, flags)
}

/// A key no keyboard has and no application takes.
pub fn nothing() {
    let _ = give(&[pressed(VK_NONAME, true), pressed(VK_NONAME, false)]);
}

fn modifier(held: Modifier) -> VIRTUAL_KEY {
    match held {
        Modifier::Control => VK_CONTROL,
        Modifier::Shift => VK_SHIFT,
        Modifier::Alt => VK_MENU,
        Modifier::System => VK_LWIN,
    }
}

fn front_can_be_reached() -> Done {
    // SAFETY: it only gives the window in front.
    let front = unsafe { GetForegroundWindow() };
    if front.is_invalid() {
        return Err(Trouble("No window has the keyboard: click in one first.".into()));
    }
    reachable(window(front.0 as isize))
}

pub fn write(text: &str) -> Done {
    front_can_be_reached()?;
    let mut inputs = Vec::new();
    for letter in text.replace("\r\n", "\n").chars() {
        match letter {
            '\n' | '\r' => {
                inputs.push([pressed(VK_RETURN, true), pressed(VK_RETURN, false)]);
            }
            '\t' => inputs.push([pressed(VK_TAB, true), pressed(VK_TAB, false)]),
            letter => {
                let mut units = [0; 2];
                for unit in letter.encode_utf16(&mut units) {
                    inputs.push([
                        key_input(VIRTUAL_KEY(0), *unit, KEYEVENTF_UNICODE),
                        key_input(VIRTUAL_KEY(0), *unit, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP),
                    ]);
                }
            }
        }
    }
    for run in inputs.chunks(RUN) {
        give(&run.concat())?;
        sleep(Duration::from_millis(4));
    }
    Ok(())
}

/// The key that writes `letter` on the keyboard of the window in front, and
/// what is held with it.
fn writing(letter: char) -> Option<(VIRTUAL_KEY, Vec<Modifier>)> {
    // The keys of the digits are theirs whatever they write alone.
    if letter.is_ascii_digit() {
        return Some((VIRTUAL_KEY(letter as u16), Vec::new()));
    }
    let mut unit = [0; 2];
    let [unit] = letter.encode_utf16(&mut unit) else {
        return None;
    };
    // SAFETY: each only gives a number.
    let found = unsafe {
        let thread = GetWindowThreadProcessId(GetForegroundWindow(), None);
        VkKeyScanExW(*unit, GetKeyboardLayout(thread))
    };
    if found == -1 {
        return None;
    }
    let [key, with] = found.to_le_bytes();
    let held = [
        (1, Modifier::Shift),
        (2, Modifier::Control),
        (4, Modifier::Alt),
    ]
    .into_iter()
    .filter_map(|(bit, held)| (with & bit != 0).then_some(held))
    .collect();
    Some((VIRTUAL_KEY(u16::from(key)), held))
}

/// The key of this name. The one of a letter or a digit is told by what it
/// writes when nothing else is held.
pub fn key_of(key: &Key) -> Option<VIRTUAL_KEY> {
    Some(match key {
        Key::Writes(letter) if letter.is_ascii_alphanumeric() => {
            VIRTUAL_KEY(letter.to_ascii_uppercase() as u16)
        }
        Key::Writes(_) => return None,
        Key::Function(number) => VIRTUAL_KEY(VK_F1.0 + u16::from(*number) - 1),
        Key::Enter => VK_RETURN,
        Key::Tab => VK_TAB,
        Key::Escape => VK_ESCAPE,
        Key::Backspace => VK_BACK,
        Key::Delete => VK_DELETE,
        Key::Insert => VK_INSERT,
        Key::Space => VK_SPACE,
        Key::Up => VK_UP,
        Key::Down => VK_DOWN,
        Key::Left => VK_LEFT,
        Key::Right => VK_RIGHT,
        Key::Home => VK_HOME,
        Key::End => VK_END,
        Key::PageUp => VK_PRIOR,
        Key::PageDown => VK_NEXT,
        Key::System => VK_LWIN,
    })
}

pub fn key(chord: &Chord) -> Done {
    front_can_be_reached()?;
    let mut held = chord.held.clone();
    let key = match &chord.key {
        Key::Writes(letter) => {
            if held.is_empty() {
                return write(&letter.to_string());
            }
            let (key, with) = writing(*letter).ok_or_else(|| {
                Trouble(format!("This keyboard has no key for “{letter}”."))
            })?;
            for with in with {
                if !held.contains(&with) {
                    held.push(with);
                }
            }
            key
        }
        key => key_of(key).ok_or_else(|| Trouble("This keyboard has no such key.".into()))?,
    };
    let mut inputs: Vec<INPUT> = held.iter().map(|held| pressed(modifier(*held), true)).collect();
    inputs.push(pressed(key, true));
    inputs.push(pressed(key, false));
    inputs.extend(held.iter().rev().map(|held| pressed(modifier(*held), false)));
    give(&inputs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_is_the_pixel_windows_makes_of_it() {
        // Windows multiplies back and drops what is left.
        for (start, whole) in [(0, 1920), (-1920, 5360), (0, 3440), (-206, 1646)] {
            for at in start..start + whole {
                let given = i64::from(share(at, start, whole));
                assert_eq!(given * i64::from(whole) / 65536 + i64::from(start), i64::from(at));
            }
        }
    }

    /// On a desktop of its own, that nobody sees.
    #[test]
    fn its_own_window_steps_right_behind_what_the_agent_saw() {
        use windows::{
            Win32::{
                System::StationsAndDesktops::{CreateDesktopW, DESKTOP_CONTROL_FLAGS, SetThreadDesktop},
                UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, WINDOW_EX_STYLE, WS_POPUP, WS_VISIBLE},
            },
            core::{HSTRING, PCWSTR, w},
        };
        // SAFETY: the windows are made, looked at and destroyed on this thread.
        let tried = std::thread::spawn(|| unsafe {
            let name = HSTRING::from(format!("aloud-steps-{}", std::process::id()));
            let desktop = CreateDesktopW(&name, PCWSTR::null(), None, DESKTOP_CONTROL_FLAGS(0), 0x1000_0000, None)
                .expect("a hidden desktop");
            SetThreadDesktop(desktop).expect("this thread there");
            let made = |title: PCWSTR| {
                CreateWindowExW(
                    WINDOW_EX_STYLE(0), w!("BUTTON"), title, WS_POPUP | WS_VISIBLE, 40, 40, 300, 200, None, None, None, None,
                )
                .expect("a window")
            };
            let there = || GetAncestor(WindowFromPoint(POINT { x: 100, y: 100 }), GA_ROOT);
            let (furthest, seen, ours) = (made(w!("Furthest")), made(w!("Seen")), made(w!("Ours")));
            let over = there() == ours;
            steps_behind(ours, Some(seen));
            let first = there() == seen;
            let _ = DestroyWindow(seen);
            let next = there() == ours;
            for window in [ours, furthest] {
                let _ = DestroyWindow(window);
            }
            (over, first, next)
        });
        assert_eq!(tried.join().expect("the trial"), (true, true, true));
    }
}
