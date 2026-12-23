//! The key, as macOS tells of it: once the user lets the application act on
//! the computer, which it asks for already. The thread sleeps between two
//! keys.

use super::{Happens, Key, Press, Presses};
use crate::{
    access::{self, Need},
    macos::OURS,
};
use objc2_core_foundation::{
    CFMachPort, CFRetained, CFRunLoop, CFRunLoopSource, kCFRunLoopCommonModes,
    kCFRunLoopDefaultMode,
};
use objc2_core_graphics::{
    CGEvent, CGEventField, CGEventSource, CGEventSourceStateID, CGEventTapLocation,
    CGEventTapOptions, CGEventTapPlacement, CGEventTapProxy, CGEventType,
};
use std::{
    cell::RefCell,
    ffi::c_void,
    ptr::NonNull,
    sync::{
        LazyLock,
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    time::{Duration, Instant},
};

/// How often it is tried again while the user hasn't allowed it.
const AGAIN: Duration = Duration::from_secs(5);
/// The longest it sleeps for, were a word of the application missed.
const SLEEPS: f64 = 60.;

static START: LazyLock<Instant> = LazyLock::new(Instant::now);

fn now() -> u32 {
    START.elapsed().as_millis() as u32
}

/// What the thread is told.
enum Wants {
    Key(Option<Key>),
    Over,
}

/// The loop of the thread that watches.
struct Loop(CFRetained<CFRunLoop>);

// SAFETY: it is only stopped from elsewhere, which macOS lets any thread do.
unsafe impl Send for Loop {}

/// The thread that watches.
pub struct Thread {
    wants: Sender<Wants>,
    runs: Loop,
}

impl Thread {
    pub fn set(&self, key: Option<Key>) {
        self.tell(Wants::Key(key));
    }

    pub fn end(self) {
        self.tell(Wants::Over);
    }

    fn tell(&self, wants: Wants) {
        let _ = self.wants.send(wants);
        self.runs.0.stop();
    }
}

/// Its number, and the bit that says it is down among those of the keys held
/// with others.
fn code(key: Key) -> (i64, u64) {
    match key {
        Key::LeftCtrl => (59, 0x1),
        Key::RightCtrl => (62, 0x2000),
        Key::RightOption => (61, 0x40),
        Key::RightCommand => (54, 0x10),
        Key::F13 => (105, 0),
        // A keyboard of a Mac has none.
        Key::ScrollLock => (-1, 0),
    }
}

pub fn number(key: Key) -> i64 {
    code(key).0
}

/// The keys held with others, by their number and their bit: Ctrl, Shift,
/// Command and Option, at the left and at the right.
const WITH_OTHERS: [(i64, u64); 8] = [
    (59, 0x1),
    (56, 0x2),
    (60, 0x4),
    (55, 0x8),
    (54, 0x10),
    (58, 0x20),
    (61, 0x40),
    (62, 0x2000),
];

struct Watched<'a> {
    key: Option<Key>,
    presses: Presses,
    told: &'a dyn Fn(Press),
    /// macOS stopped telling: it does when it was kept waiting.
    silenced: bool,
}

impl Watched<'_> {
    fn on(&mut self, kind: CGEventType, code_of: i64, flags: u64) {
        let Some(key) = self.key else { return };
        let (code, bit) = code(key);
        let others = WITH_OTHERS.iter().fold(0, |all, (_, bit)| all | bit) & !bit;
        let down = Happens::Down { alone: flags & others == 0 };
        let happens = match kind {
            CGEventType::FlagsChanged if code_of == code => {
                if flags & bit != 0 { down } else { Happens::Up }
            }
            CGEventType::FlagsChanged => {
                let other = WITH_OTHERS.iter().find(|(other, _)| *other == code_of);
                if other.is_none_or(|(_, bit)| flags & bit == 0) {
                    return;
                }
                Happens::Other
            }
            CGEventType::KeyDown if code_of == code => down,
            CGEventType::KeyDown => Happens::Other,
            CGEventType::KeyUp if code_of == code => Happens::Up,
            CGEventType::KeyUp => return,
            _ => Happens::Click,
        };
        let told = self.told;
        self.presses.on(happens, now(), &mut |press| told(press));
    }

    fn look(&mut self) {
        let told = self.told;
        let is_down = self.key.is_some_and(|key| {
            u16::try_from(code(key).0).is_ok_and(|code| {
                CGEventSource::key_state(CGEventSourceStateID::CombinedSessionState, code)
            })
        });
        if is_down {
            self.presses.late(now(), &mut |press| told(press));
        } else if self.presses.next(now()).is_some() {
            log::info!("key: let go while macOS said nothing of the keyboard");
            self.presses.lost(&mut |press| told(press));
        }
    }
}

unsafe extern "C-unwind" fn each(
    _: CGEventTapProxy,
    kind: CGEventType,
    event: NonNull<CGEvent>,
    watched: *mut c_void,
) -> *mut CGEvent {
    // SAFETY: it was given with the tap, which doesn't outlive it, and only
    // this thread has it.
    let watched = unsafe { &*watched.cast::<RefCell<Watched>>() };
    let Ok(mut watched) = watched.try_borrow_mut() else {
        return event.as_ptr();
    };
    if matches!(
        kind,
        CGEventType::TapDisabledByTimeout | CGEventType::TapDisabledByUserInput
    ) {
        watched.silenced = true;
        return event.as_ptr();
    }
    // SAFETY: the event lives for the time of the call.
    let told = Some(unsafe { event.as_ref() });
    if CGEvent::integer_value_field(told, CGEventField::EventSourceUserData) != OURS {
        let code = CGEvent::integer_value_field(told, CGEventField::KeyboardEventKeycode);
        watched.on(kind, code, CGEvent::flags(told).0);
    }
    event.as_ptr()
}

/// What macOS tells of the keyboard, until it is dropped.
struct Tap {
    port: CFRetained<CFMachPort>,
    source: CFRetained<CFRunLoopSource>,
    here: CFRetained<CFRunLoop>,
}

impl Tap {
    fn new(here: &CFRetained<CFRunLoop>, watched: &RefCell<Watched>) -> Option<Self> {
        // macOS would ask the user by itself, before they know what for.
        if !access::has(Need::Acting) {
            return None;
        }
        let wanted = [
            CGEventType::FlagsChanged,
            CGEventType::KeyDown,
            CGEventType::KeyUp,
            CGEventType::LeftMouseDown,
            CGEventType::RightMouseDown,
            CGEventType::OtherMouseDown,
        ]
        .into_iter()
        .fold(0_u64, |mask, kind| mask | 1 << kind.0);
        // As the user's hands are watched: one that only looks would take
        // another leave than the one to act. It changes nothing.
        // SAFETY: what is called lives as long as the program, and what it is
        // given outlives the tap.
        let port = unsafe {
            CGEvent::tap_create(
                CGEventTapLocation::SessionEventTap,
                CGEventTapPlacement::HeadInsertEventTap,
                CGEventTapOptions::Default,
                wanted,
                Some(each),
                std::ptr::from_ref(watched).cast_mut().cast(),
            )
        }?;
        let source = CFMachPort::new_run_loop_source(None, Some(&port), 0)?;
        // SAFETY: the name of the mode is macOS's own.
        here.add_source(Some(&source), unsafe { kCFRunLoopCommonModes });
        CGEvent::tap_enable(&port, true);
        Some(Self { port, source, here: here.clone() })
    }
}

impl Drop for Tap {
    fn drop(&mut self) {
        CGEvent::tap_enable(&self.port, false);
        // SAFETY: the name of the mode is macOS's own.
        self.here.remove_source(Some(&self.source), unsafe { kCFRunLoopCommonModes });
        self.port.invalidate();
    }
}

/// Follows the key until it is told to end.
pub fn follow(told: &dyn Fn(Press), started: &Sender<Thread>) {
    let Some(here) = CFRunLoop::current() else {
        return log::warn!("key: it can't be watched");
    };
    let (wants, wanted) = channel();
    let _ = started.send(Thread { wants, runs: Loop(here.clone()) });
    let watched =
        RefCell::new(Watched { key: None, presses: Presses::default(), told, silenced: false });
    let mut tap: Option<Tap> = None;
    let mut refused = false;
    while let Some(next) = waits(&wanted, &watched, tap.as_ref()) {
        if let Some(key) = next {
            let mut watched = watched.borrow_mut();
            watched.presses.lost(&mut |press| told(press));
            watched.key = key;
            if key.is_none() {
                tap = None;
            }
        }
        if watched.borrow().key.is_some() && tap.is_none() {
            tap = Tap::new(&here, &watched);
            match (&tap, refused) {
                (None, false) => log::warn!(
                    "key: it does nothing yet: macOS tells nothing of the keyboard until the user allows it, under Accessibility"
                ),
                (Some(_), true) => log::info!("key: macOS allows it now"),
                _ => {}
            }
            refused = tap.is_none();
        }
    }
    watched.borrow_mut().presses.lost(&mut |press| told(press));
}

/// Sleeps until something is to be done: the key that is the one from now on,
/// if it was told, or nothing at all when it is over.
fn waits(
    wanted: &Receiver<Wants>,
    watched: &RefCell<Watched>,
    tap: Option<&Tap>,
) -> Option<Option<Option<Key>>> {
    let told = match tap {
        // A loop with nothing to hear of comes back at once.
        None if watched.borrow().key.is_none() => wanted.recv().map_err(RecvTimeoutError::from),
        None => wanted.recv_timeout(AGAIN),
        Some(tap) => {
            let next = watched.borrow().presses.next(now());
            let seconds = next.map_or(SLEEPS, |after| f64::from(after) / 1000.);
            // SAFETY: the name of the mode is macOS's own.
            CFRunLoop::run_in_mode(unsafe { kCFRunLoopDefaultMode }, seconds, true);
            let mut watched = watched.borrow_mut();
            if std::mem::take(&mut watched.silenced) {
                CGEvent::tap_enable(&tap.port, true);
            }
            if next.is_some() {
                watched.look();
            }
            wanted.recv_timeout(Duration::ZERO)
        }
    };
    match told {
        Ok(Wants::Key(key)) => Some(Some(key)),
        Ok(Wants::Over) | Err(RecvTimeoutError::Disconnected) => None,
        Err(RecvTimeoutError::Timeout) => Some(None),
    }
}
