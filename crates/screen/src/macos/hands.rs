//! The user's own hands, watched while the agent works: they come first.
//!
//! Only when, never what: the keys are looked at for Escape, and nothing of
//! them is kept.

use super::{frames, is_ours, place, point};
use crate::{
    access::{self, Need},
    is_watched, key,
    machine::{Hands, Point},
};
use objc2_core_foundation::{
    CFMachPort, CFRunLoop, kCFRunLoopCommonModes, kCFRunLoopDefaultMode,
};
use objc2_core_graphics::{
    CGEvent, CGEventField, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement,
    CGEventTapProxy, CGEventType,
};
use std::{
    ffi::c_void,
    ptr::NonNull,
    sync::{
        LazyLock, Mutex, PoisonError,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Instant,
};

/// What marks the presses made for the agent, for them not to be taken for
/// the user's.
pub const OURS: i64 = 0x0A10_0D01;
/// A pointer moved less than this is a table that shook.
const MOVED: f64 = 4.;
/// Two presses of Escape are one ask within this long, in milliseconds.
const TWICE: u64 = 1000;
/// The number of the Escape key.
const ESCAPE: i64 = 53;

static START: LazyLock<Instant> = LazyLock::new(Instant::now);
static LAST: AtomicU64 = AtomicU64::new(0);
static PRESSES: AtomicU64 = AtomicU64::new(0);
static ESCAPED: AtomicU64 = AtomicU64::new(0);
static STOPPED: AtomicBool = AtomicBool::new(false);
/// macOS stopped telling: it does when it was kept waiting.
static SILENCED: AtomicBool = AtomicBool::new(false);
static AT: Mutex<Option<Point>> = Mutex::new(None);
/// How often a button of the pointer was pressed, and where the last time.
static CLICKED: Mutex<(u64, Point)> = Mutex::new((0, Point { x: 0, y: 0 }));
/// Which watch is on: a thread that isn't of this one ends.
static WATCH: AtomicU64 = AtomicU64::new(0);
static WATCHING: Mutex<bool> = Mutex::new(false);

fn now() -> u64 {
    START.elapsed().as_millis() as u64 + 1
}

fn moved() {
    LAST.store(now(), Ordering::Relaxed);
}

fn pressed() {
    moved();
    PRESSES.fetch_add(1, Ordering::Relaxed);
}

fn escaped() {
    let now = now();
    let before = ESCAPED.swap(now, Ordering::Relaxed);
    if before != 0 && now.saturating_sub(before) <= TWICE {
        ESCAPED.store(0, Ordering::Relaxed);
        STOPPED.store(true, Ordering::Relaxed);
    }
}

/// Whether `told` is for one of the application's own windows. macOS says which
/// takes it: some of them let the presses through.
fn is_on_ours(told: Option<&CGEvent>) -> bool {
    let window = CGEvent::integer_value_field(
        told,
        CGEventField::MouseEventWindowUnderMousePointerThatCanHandleThisEvent,
    );
    window != 0 && frames::known(window as isize).is_some_and(|seen| is_ours(seen.process))
}

unsafe extern "C-unwind" fn each(
    _: CGEventTapProxy,
    kind: CGEventType,
    event: NonNull<CGEvent>,
    _: *mut c_void,
) -> *mut CGEvent {
    if matches!(
        kind,
        CGEventType::TapDisabledByTimeout | CGEventType::TapDisabledByUserInput
    ) {
        SILENCED.store(true, Ordering::Relaxed);
        return event.as_ptr();
    }
    // SAFETY: the event lives for the time of the call.
    let told = Some(unsafe { event.as_ref() });
    if CGEvent::integer_value_field(told, CGEventField::EventSourceUserData) != OURS {
        match kind {
            CGEventType::MouseMoved
            | CGEventType::LeftMouseDragged
            | CGEventType::RightMouseDragged
            | CGEventType::OtherMouseDragged => {
                let is = point(CGEvent::location(told));
                let mut at = AT.lock().unwrap_or_else(PoisonError::into_inner);
                let far = at.is_none_or(|at| {
                    let (from, to) = (place(at), place(is));
                    (from.x - to.x).abs() >= MOVED || (from.y - to.y).abs() >= MOVED
                });
                if far && at.replace(is).is_some() {
                    moved();
                }
            }
            CGEventType::KeyDown => {
                let key = CGEvent::integer_value_field(told, CGEventField::KeyboardEventKeycode);
                if key == ESCAPE {
                    escaped();
                } else if !key::is_the_one(key) {
                    pressed();
                }
            }
            // A page that goes on by itself once the fingers are lifted.
            CGEventType::ScrollWheel
                if CGEvent::integer_value_field(
                    told,
                    CGEventField::ScrollWheelEventMomentumPhase,
                ) != 0 => {}
            // One on the application's own windows, a yes above all, changes
            // nothing of what the agent sees.
            _ if is_on_ours(told) => moved(),
            CGEventType::ScrollWheel => pressed(),
            _ => {
                let at = point(CGEvent::location(told));
                let mut clicked = CLICKED.lock().unwrap_or_else(PoisonError::into_inner);
                *clicked = (clicked.0 + 1, at);
                pressed();
            }
        }
    }
    event.as_ptr()
}

pub fn watch(watching: bool) {
    let mut on = WATCHING.lock().unwrap_or_else(PoisonError::into_inner);
    let watching = is_watched(watching);
    if watching == *on {
        return;
    }
    *on = watching;
    let this = WATCH.fetch_add(1, Ordering::SeqCst) + 1;
    if !watching {
        return;
    }
    LAST.store(0, Ordering::Relaxed);
    ESCAPED.store(0, Ordering::Relaxed);
    STOPPED.store(false, Ordering::Relaxed);
    *AT.lock().unwrap_or_else(PoisonError::into_inner) = None;
    let started = std::thread::Builder::new()
        .name("hands".into())
        .spawn(move || follow(this));
    if let Err(error) = started {
        log::warn!("screen: the user's hands can't be watched: {error}");
    }
}

/// Has macOS tell of each press and each move, until another watch starts or
/// this one ends.
fn follow(this: u64) {
    // macOS would ask the user by itself, before they know what for.
    if !access::has(Need::Acting) {
        return;
    }
    let wanted = [
        CGEventType::MouseMoved,
        CGEventType::LeftMouseDragged,
        CGEventType::RightMouseDragged,
        CGEventType::OtherMouseDragged,
        CGEventType::LeftMouseDown,
        CGEventType::RightMouseDown,
        CGEventType::OtherMouseDown,
        CGEventType::ScrollWheel,
        CGEventType::KeyDown,
    ]
    .into_iter()
    .fold(0_u64, |mask, kind| mask | 1 << kind.0);
    // One that may change what goes by takes only the leave to act on the
    // computer; one that only looks would take another. It changes nothing.
    // SAFETY: what is called lives as long as the program, and takes nothing.
    let tap = unsafe {
        CGEvent::tap_create(
            CGEventTapLocation::SessionEventTap,
            CGEventTapPlacement::HeadInsertEventTap,
            CGEventTapOptions::Default,
            wanted,
            Some(each),
            std::ptr::null_mut(),
        )
    };
    let Some(tap) = tap else {
        log::warn!("screen: the user's hands can't be watched: macOS doesn't allow it");
        return;
    };
    let (Some(source), Some(here)) = (
        CFMachPort::new_run_loop_source(None, Some(&tap), 0),
        CFRunLoop::current(),
    ) else {
        log::warn!("screen: the user's hands can't be watched");
        return;
    };
    // SAFETY: the names of the modes are macOS's own.
    unsafe {
        here.add_source(Some(&source), kCFRunLoopCommonModes);
        CGEvent::tap_enable(&tap, true);
        while WATCH.load(Ordering::SeqCst) == this {
            CFRunLoop::run_in_mode(kCFRunLoopDefaultMode, 0.2, false);
            if SILENCED.swap(false, Ordering::Relaxed) {
                CGEvent::tap_enable(&tap, true);
            }
        }
        CGEvent::tap_enable(&tap, false);
        here.remove_source(Some(&source), kCFRunLoopCommonModes);
        tap.invalidate();
    }
}

pub fn hands() -> Hands {
    let last = LAST.load(Ordering::Relaxed);
    Hands {
        since: (last != 0).then(|| now().saturating_sub(last)),
        presses: PRESSES.load(Ordering::Relaxed),
    }
}

pub fn clicked() -> (u64, Point) {
    *CLICKED.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn stopped() -> bool {
    STOPPED.swap(false, Ordering::Relaxed)
}
