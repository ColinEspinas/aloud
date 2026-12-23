//! The pointer and the keyboard, moved for the agent.
//!
//! The user's pointer is borrowed for the time of a press, and put back.

use super::{elements::allowed, frames, hands::OURS, on_main, place, pointer};
use crate::{
    Borrowed, dragging,
    machine::{Button, Chord, Done, Key, Modifier, Point, Trouble},
};
use objc2_app_kit::{NSApplication, NSNormalWindowLevel, NSWindow, NSWindowOrderingMode};
use objc2_core_foundation::{CFData, CFRetained};
use objc2_core_graphics::{
    CGEvent, CGEventField, CGEventFlags, CGEventSource, CGEventSourceStateID, CGEventTapLocation,
    CGEventType, CGMouseButton, CGScrollEventUnit, CGWarpMouseCursorPosition,
};
use objc2_foundation::NSPoint;
use std::{
    ffi::c_void,
    thread::sleep,
    time::{Duration, Instant},
};

/// How long a window is given to take in where the pointer is.
const ARRIVED: Duration = Duration::from_millis(25);
/// How long a button is held down, and let go of before the next press.
const HELD: Duration = Duration::from_millis(12);
/// How long the pointer stays after a press: some open their menu where it
/// is once they have taken the press in.
const PRESSED: Duration = Duration::from_millis(60);
const PRESSED_RIGHT: Duration = Duration::from_millis(160);
/// How long the application's own windows are given to let the pointer
/// through.
const LETS_THROUGH: Duration = Duration::from_millis(250);
const STEPS_BEHIND: Duration = Duration::from_millis(900);
/// The lines a notch of a wheel goes by.
const NOTCH: i32 = 3;
/// How long a letter is given before the next. Each is a key of its own:
/// several at once can be, and those who only read the first, as many do of
/// one that begins with a space, lose the others.
const LETTER: Duration = Duration::from_millis(2);

/// What the presses come from: they are marked, and don't mix with what the
/// user holds down.
fn source() -> Done<CFRetained<CGEventSource>> {
    let source = CGEventSource::new(CGEventSourceStateID::Private)
        .ok_or_else(|| Trouble("macOS refused it: the screen may be locked.".into()))?;
    CGEventSource::set_user_data(Some(&source), OURS);
    // Else the user's own hands would be ignored for a while after each.
    CGEventSource::set_local_events_suppression_interval(Some(&source), 0.);
    Ok(source)
}

fn give(event: Option<CFRetained<CGEvent>>) -> Done {
    let event = event.ok_or_else(|| Trouble("macOS refused it.".into()))?;
    CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&event));
    Ok(())
}

fn mouse(
    source: &CGEventSource,
    kind: CGEventType,
    at: Point,
    button: CGMouseButton,
    nth: i64,
    held: CGEventFlags,
) -> Done {
    let event = CGEvent::new_mouse_event(Some(source), kind, place(at), button);
    if let Some(event) = &event {
        CGEvent::set_integer_value_field(Some(event), CGEventField::MouseEventClickState, nth);
        CGEvent::set_flags(Some(event), held);
    }
    give(event)
}

fn go(source: &CGEventSource, at: Point) -> Done {
    let none = CGEventFlags::empty();
    mouse(source, CGEventType::MouseMoved, at, CGMouseButton::Left, 0, none)?;
    sleep(Duration::from_millis(3));
    let now = pointer();
    if (now.x - at.x).abs() > 1 || (now.y - at.y).abs() > 1 {
        CGWarpMouseCursorPosition(place(at));
    }
    Ok(())
}

/// The user's pointer back where it was, unless they moved it since.
fn back(source: &CGEventSource, before: Point, left_at: Point) {
    // Over the names of the menus, it would open another than the one just
    // opened.
    if is_menu_bar(before) && is_menu_bar(left_at) {
        return;
    }
    let now = pointer();
    if (now.x - left_at.x).abs() <= 2 && (now.y - left_at.y).abs() <= 2 {
        let _ = go(source, before);
    }
}

/// Whether `at` is where macOS has the names of the menus.
fn is_menu_bar(at: Point) -> bool {
    /// With a notch, it is taller.
    const TALL: i32 = 40;
    super::capture::displays()
        .iter()
        .any(|screen| screen.area.has(at) && at.y < screen.area.y + TALL)
}

/// What of the application's own would take a press at `at`.
#[derive(Clone, Copy, PartialEq)]
enum Ours {
    /// What stays over the others: it lets the pointer through once that is
    /// borrowed.
    Over,
    /// A window like those of any other, by its number.
    Window(isize),
}

/// `None` when nothing says that one of its own is in the way.
fn in_the_way(at: Point) -> Option<Ours> {
    on_main(move |main| {
        let tall = objc2_app_kit::NSScreen::screens(main).iter().next()?.frame().size.height;
        let there = NSWindow::windowNumberAtPoint_belowWindowWithWindowNumber(
            // Counted from the bottom of the main screen.
            NSPoint::new(f64::from(at.x), tall - f64::from(at.y)),
            0,
            main,
        );
        let window = NSApplication::sharedApplication(main).windowWithWindowNumber(there)?;
        Some(if window.level() == NSNormalWindowLevel { Ours::Window(there) } else { Ours::Over })
    })
    .flatten()
}

/// Puts the application's own window `ours` right behind what the agent saw at
/// `at`: it never sees that one, and couldn't know why nothing is reached.
fn steps_behind(ours: isize, at: Point) {
    let there = frames::under(at).filter(|there| there.layer == 0).map(|there| there.id as isize);
    log::info!("screen: the application's own window steps behind");
    on_main(move |main| {
        let window = NSApplication::sharedApplication(main).windowWithWindowNumber(ours)?;
        match there {
            Some(there) => window.orderWindow_relativeTo(NSWindowOrderingMode::Below, there),
            // Nothing is behind what is on the desktop.
            None => window.miniaturize(None),
        }
        Some(())
    });
}

/// Waits for none of the application's own windows to be in the way at `at`.
fn clears(at: Point) -> Done {
    let mut until = Instant::now() + LETS_THROUGH;
    let mut stepped = false;
    while let Some(ours) = in_the_way(at) {
        if let Ours::Window(ours) = ours
            && !stepped
        {
            steps_behind(ours, at);
            // It may have to go to the Dock.
            (stepped, until) = (true, Instant::now() + STEPS_BEHIND);
        } else if Instant::now() >= until {
            return Err(Trouble(
                "The application's own window is over it. The user has to move it.".into(),
            ));
        }
        sleep(Duration::from_millis(8));
    }
    Ok(())
}

/// Borrows the pointer to do something at `at`: once none of the
/// application's own windows is in the way there, and what is there is in
/// front. A first press on what is behind would only bring it.
fn borrowed(at: Point) -> Done<Borrowed> {
    allowed()?;
    let borrowed = Borrowed::new();
    clears(at)?;
    if let Some(there) = frames::under(at)
        && there.layer == 0
    {
        frames::bring(there.process, Some(there.id as isize));
    }
    Ok(borrowed)
}

fn kinds(button: Button) -> (CGEventType, CGEventType, CGMouseButton) {
    match button {
        Button::Left => (
            CGEventType::LeftMouseDown,
            CGEventType::LeftMouseUp,
            CGMouseButton::Left,
        ),
        Button::Right => (
            CGEventType::RightMouseDown,
            CGEventType::RightMouseUp,
            CGMouseButton::Right,
        ),
        Button::Middle => (
            CGEventType::OtherMouseDown,
            CGEventType::OtherMouseUp,
            CGMouseButton::Center,
        ),
    }
}

fn flags(held: &[Modifier]) -> CGEventFlags {
    held.iter().fold(CGEventFlags::empty(), |flags, held| {
        flags
            | match held {
                Modifier::Control => CGEventFlags::MaskControl,
                Modifier::Shift => CGEventFlags::MaskShift,
                Modifier::Alt => CGEventFlags::MaskAlternate,
                Modifier::System => CGEventFlags::MaskCommand,
            }
    })
}

pub fn press(at: Point, button: Button, times: u8, held: &[Modifier]) -> Done {
    let _borrowed = borrowed(at)?;
    let source = source()?;
    let before = pointer();
    go(&source, at)?;
    sleep(ARRIVED);
    let (down, up, which) = kinds(button);
    let mut given = Ok(());
    for nth in 1..=i64::from(times.clamp(1, 3)) {
        given = given.and(mouse(&source, down, at, which, nth, flags(held)));
        sleep(HELD);
        // Whatever happened, the button is let go of.
        given = given.and(mouse(&source, up, at, which, nth, flags(held)));
        sleep(HELD);
    }
    sleep(if button == Button::Right {
        PRESSED_RIGHT
    } else {
        PRESSED
    });
    back(&source, before, at);
    given
}

pub fn hover(at: Point) -> Done {
    let _borrowed = borrowed(at)?;
    let source = source()?;
    go(&source, at)
}

pub fn drag(from: Point, to: Point, goes: &dyn Fn() -> bool) -> Done {
    let _borrowed = Borrowed::new();
    allowed()?;
    // Before what is dragged is brought in front, that is over all then.
    clears(to)?;
    let _borrowed = borrowed(from)?;
    let source = source()?;
    let before = pointer();
    let none = CGEventFlags::empty();
    go(&source, from)?;
    sleep(ARRIVED);
    mouse(&source, CGEventType::LeftMouseDown, from, CGMouseButton::Left, 1, none)?;
    sleep(dragging::TAKES);
    let mut dragged = Ok(());
    let mut goes_on = true;
    let kind = CGEventType::LeftMouseDragged;
    for (at, stays) in dragging::path(from, to) {
        goes_on = goes();
        if !goes_on {
            break;
        }
        dragged = dragged.and(mouse(&source, kind, at, CGMouseButton::Left, 1, none));
        sleep(stays);
    }
    let until = Instant::now() + dragging::STAYS;
    while goes_on && Instant::now() < until {
        sleep(HELD);
        goes_on = goes();
    }
    let end = if goes_on { to } else { from };
    if !goes_on {
        // Let go of where it was, it stays there.
        let _ = mouse(&source, kind, from, CGMouseButton::Left, 1, none);
        sleep(ARRIVED);
    }
    // Whatever happened, the button is let go of.
    let left = mouse(&source, CGEventType::LeftMouseUp, end, CGMouseButton::Left, 1, none);
    sleep(PRESSED);
    back(&source, before, end);
    dragged.and(left)
}

pub fn scroll(at: Point, right: i32, down: i32, goes: &dyn Fn() -> bool) -> Done {
    let _borrowed = borrowed(at)?;
    let source = source()?;
    let before = pointer();
    go(&source, at)?;
    sleep(ARRIVED);
    let mut given = Ok(());
    'scrolls: for (notches, across) in [(down, false), (right, true)] {
        for _ in 0..notches.abs().min(60) {
            if !goes() {
                break 'scrolls;
            }
            // Up and left are positive.
            let lines = -notches.signum() * NOTCH;
            let (one, other) = if across { (0, lines) } else { (lines, 0) };
            let event = CGEvent::new_scroll_wheel_event2(
                Some(&source),
                CGScrollEventUnit::Line,
                2,
                one,
                other,
                0,
            );
            if let Some(event) = &event {
                CGEvent::set_location(Some(event), place(at));
            }
            given = given.and(give(event));
            sleep(Duration::from_millis(8));
        }
    }
    sleep(PRESSED);
    back(&source, before, at);
    given
}

const RETURN: u16 = 36;
const TAB: u16 = 48;
const SPACE: u16 = 49;
const COMMAND: u16 = 55;

/// Presses the key of this number, or lets go of it.
fn tap(source: &CGEventSource, key: u16, down: bool, held: CGEventFlags) -> Done {
    let event = CGEvent::new_keyboard_event(Some(source), key, down);
    if let Some(event) = &event {
        // Those of the arrows and the like are kept.
        let own = CGEvent::flags(Some(event))
            & (CGEventFlags::MaskSecondaryFn | CGEventFlags::MaskNumericPad);
        CGEvent::set_flags(Some(event), own | held);
    }
    give(event)
}

/// The key `letter` is written with, and whether with Shift: its own where the
/// user's `keyboard` has it, for the programs that go by the keys. One that
/// may be the accent of the next is only told as what it writes.
fn typed(letter: char, keyboard: &[(String, u16, Vec<Modifier>)]) -> (u16, bool) {
    if letter == ' ' {
        return (SPACE, false);
    }
    if !letter.is_ascii_alphanumeric() {
        return (0, false);
    }
    let mut units = [0; 4];
    let letter = &*letter.encode_utf8(&mut units);
    let with = |held: &[Modifier]| keyboard.iter().find(|(text, _, with)| text == letter && with == held);
    match (with(&[]), with(&[Modifier::Shift])) {
        (Some((_, key, _)), _) => (*key, false),
        (_, Some((_, key, _))) => (*key, true),
        _ => (0, false),
    }
}

pub fn write(text: &str) -> Done {
    allowed()?;
    let source = source()?;
    let none = CGEventFlags::empty();
    let keyboard = keyboard();
    for letter in text.replace("\r\n", "\n").chars() {
        let lone = match letter {
            '\n' | '\r' => Some(RETURN),
            '\t' => Some(TAB),
            _ => None,
        };
        if let Some(key) = lone {
            tap(&source, key, true, none)?;
            tap(&source, key, false, none)?;
            sleep(Duration::from_millis(8));
            continue;
        }
        let (key, shift) = typed(letter, &keyboard);
        let held = if shift { CGEventFlags::MaskShift } else { none };
        let mut units = [0; 2];
        let units = letter.encode_utf16(&mut units);
        for down in [true, false] {
            let event = CGEvent::new_keyboard_event(Some(&source), key, down);
            if let Some(event) = &event {
                CGEvent::set_flags(Some(event), held);
                // SAFETY: the letter is read during the call.
                unsafe {
                    CGEvent::keyboard_set_unicode_string(Some(event), units.len() as _, units.as_ptr());
                }
            }
            give(event)?;
        }
        sleep(LETTER);
    }
    Ok(())
}

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    static kTISPropertyUnicodeKeyLayoutData: *const c_void;
    fn TISCopyCurrentKeyboardLayoutInputSource() -> *const c_void;
    fn TISGetInputSourceProperty(source: *const c_void, name: *const c_void) -> *const c_void;
    fn LMGetKbdType() -> u8;
    fn UCKeyTranslate(
        layout: *const c_void,
        key: u16,
        action: u16,
        held: u32,
        keyboard: u32,
        options: u32,
        dead: *mut u32,
        room: usize,
        length: *mut usize,
        text: *mut u16,
    ) -> i32;
    fn CFRelease(what: *const c_void);
}

/// What each key of the user's keyboard writes: alone, with Shift and with
/// Option.
fn keyboard() -> Vec<(String, u16, Vec<Modifier>)> {
    on_main(|_| {
        let mut found = Vec::new();
        // SAFETY: it is asked on the thread macOS wants it asked on; what was
        // copied is given back once its layout, which it holds, was read.
        unsafe {
            let source = TISCopyCurrentKeyboardLayoutInputSource();
            if source.is_null() {
                return found;
            }
            let layout = TISGetInputSourceProperty(source, kTISPropertyUnicodeKeyLayoutData);
            if let Some(layout) = layout.cast::<CFData>().as_ref() {
                let layout = layout.byte_ptr().cast::<c_void>();
                let kind = u32::from(LMGetKbdType());
                for (held, with) in [
                    (0, vec![]),
                    (2, vec![Modifier::Shift]),
                    (8, vec![Modifier::Alt]),
                    (10, vec![Modifier::Shift, Modifier::Alt]),
                ] {
                    for key in 0..=50_u16 {
                        let (mut dead, mut length, mut text) = (0, 0, [0_u16; 4]);
                        // Its press, without waiting for the letter an accent
                        // goes on.
                        let told = UCKeyTranslate(
                            layout, key, 0, held, kind, 1, &mut dead, text.len(), &mut length,
                            text.as_mut_ptr(),
                        );
                        if told == 0 && length > 0 {
                            let text = String::from_utf16_lossy(&text[..length.min(4)]);
                            found.push((text, key, with.clone()));
                        }
                    }
                }
            }
            CFRelease(source);
        }
        found
    })
    .unwrap_or_default()
}

/// The keys of the digits, from 0.
const DIGITS: [u16; 10] = [29, 18, 19, 20, 21, 23, 22, 26, 28, 25];
/// The keys of the letters from a, where a keyboard of the United States has
/// them, for one that can't be asked.
const LETTERS: [u16; 26] = [
    0, 11, 8, 2, 14, 3, 5, 4, 34, 38, 40, 37, 46, 45, 31, 35, 12, 15, 1, 17, 32, 9, 13, 7, 16, 6,
];

/// The key that writes `letter`, and what is held with it.
fn writing(letter: char) -> Option<(u16, Vec<Modifier>)> {
    // The keys of the digits are theirs whatever they write alone.
    if let Some(digit) = letter.to_digit(10) {
        return Some((DIGITS[digit as usize], Vec::new()));
    }
    let keyboard = keyboard();
    if keyboard.is_empty() {
        let at = letter.to_ascii_lowercase() as usize;
        return LETTERS.get(at.checked_sub('a' as usize)?).map(|key| (*key, Vec::new()));
    }
    let wanted = letter.to_string();
    keyboard
        .into_iter()
        .find(|(text, ..)| *text == wanted)
        .map(|(_, key, with)| (key, with))
}

fn function(number: u8) -> Option<u16> {
    [
        122, 120, 99, 118, 96, 97, 98, 100, 101, 109, 103, 111, 105, 107, 113, 106, 64, 79, 80, 90,
    ]
    .get(usize::from(number).checked_sub(1)?)
    .copied()
}

pub fn key(chord: &Chord) -> Done {
    allowed()?;
    let mut held = chord.held.clone();
    let key = match &chord.key {
        Key::Writes(letter) => {
            if held.is_empty() {
                return write(&letter.to_string());
            }
            let (key, with) = writing(*letter)
                .ok_or_else(|| Trouble(format!("This keyboard has no key for “{letter}”.")))?;
            for with in with {
                if !held.contains(&with) {
                    held.push(with);
                }
            }
            key
        }
        Key::Function(number) => function(*number)
            .ok_or_else(|| Trouble(format!("A Mac has no key F{number}.")))?,
        Key::Enter => RETURN,
        Key::Tab => TAB,
        Key::Escape => 53,
        Key::Backspace => 51,
        Key::Delete => 117,
        Key::Insert => return Err(Trouble("A Mac has no Insert key.".into())),
        Key::Space => SPACE,
        Key::Up => 126,
        Key::Down => 125,
        Key::Left => 123,
        Key::Right => 124,
        Key::Home => 115,
        Key::End => 119,
        Key::PageUp => 116,
        Key::PageDown => 121,
        Key::System => {
            return Err(Trouble(
                "Command alone does nothing on a Mac: cmd+space looks for something to open.".into(),
            ));
        }
    };
    let source = source()?;
    let number = |held: Modifier| match held {
        Modifier::Control => 59,
        Modifier::Shift => 56,
        Modifier::Alt => 58,
        Modifier::System => COMMAND,
    };
    let mut given = Ok(());
    for at in 0..held.len() {
        given = given.and(tap(&source, number(held[at]), true, flags(&held[..=at])));
    }
    sleep(Duration::from_millis(4));
    for down in [true, false] {
        given = given.and(tap(&source, key, down, flags(&held)));
        sleep(HELD);
    }
    // Whatever happened, all are let go of.
    for at in (0..held.len()).rev() {
        given = given.and(tap(&source, number(held[at]), false, flags(&held[..at])));
    }
    given
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_have_the_numbers_of_a_mac() {
        assert_eq!(function(1), Some(122));
        assert_eq!(function(20), Some(90));
        assert_eq!(function(21), None);
        assert_eq!(writing('1'), Some((18, Vec::new())));
        assert_eq!(LETTERS[(b'q' - b'a') as usize], 12);
        assert_eq!(LETTERS[(b'v' - b'a') as usize], 9);
    }

    #[test]
    fn each_letter_is_written_with_its_own_key() {
        // Of a French keyboard, where the digits are held for.
        let keyboard = [
            ("a", 12, vec![]),
            ("A", 12, vec![Modifier::Shift]),
            ("&", 18, vec![]),
            ("1", 18, vec![Modifier::Shift]),
            ("^", 33, vec![]),
        ]
        .map(|(text, key, held)| (text.to_string(), key, held));
        let typed = |letter| typed(letter, &keyboard);
        assert_eq!([typed('a'), typed('A'), typed('1')], [(12, false), (12, true), (18, true)]);
        // One that is only a space, for those who read nothing after it.
        assert_eq!(typed(' '), (SPACE, false));
        assert_eq!([typed('^'), typed('é'), typed('z')], [(0, false); 3]);
    }

    #[test]
    fn what_is_held_is_told_with_the_press() {
        let held = flags(&[Modifier::System, Modifier::Shift]);
        assert!(held.contains(CGEventFlags::MaskCommand | CGEventFlags::MaskShift));
        assert!(!held.contains(CGEventFlags::MaskControl));
    }
}
