//! The one key of the application: held, the user talks to it; pressed once,
//! it is quiet, or listens again.
//!
//! It works from any program and goes on doing what it did there: it is
//! looked at as it goes by, never taken. With another key it is a shortcut of
//! the user's, which means nothing here.

use std::sync::{Mutex, PoisonError};
#[cfg(any(windows, target_os = "macos"))]
use std::sync::mpsc;

#[cfg(windows)]
#[path = "windows/key.rs"]
mod system;
#[cfg(target_os = "macos")]
#[path = "macos/key.rs"]
mod system;

/// A key that can be the one. Each says when it is let go, writes nothing by
/// itself, and is on most keyboards of its system.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    RightCtrl,
    LeftCtrl,
    RightOption,
    RightCommand,
    ScrollLock,
    F13,
}

impl Key {
    /// Those of this system. The Alt at the right of a French keyboard
    /// writes, Shift held turns the slow keys on, and Pause doesn't say when
    /// it is let go: none of them is here.
    pub fn offered() -> &'static [Key] {
        if cfg!(target_os = "macos") {
            &[Key::RightOption, Key::RightCommand, Key::RightCtrl, Key::F13]
        } else {
            &[Key::RightCtrl, Key::LeftCtrl, Key::ScrollLock, Key::F13]
        }
    }

    /// As it is kept in the settings.
    pub fn name(self) -> &'static str {
        match self {
            Key::RightCtrl => "right-ctrl",
            Key::LeftCtrl => "left-ctrl",
            Key::RightOption => "right-option",
            Key::RightCommand => "right-command",
            Key::ScrollLock => "scroll-lock",
            Key::F13 => "f13",
        }
    }

    /// The one of that name, when this system has it.
    pub fn named(name: &str) -> Option<Key> {
        Self::offered().iter().copied().find(|key| key.name() == name)
    }
}

/// The one of now, for the user's hands to be told from it.
static ONE: Mutex<Option<Key>> = Mutex::new(None);

/// Whether the system's key of that number is the one: the user pressing it
/// changes nothing of what the agent does.
#[cfg(any(windows, target_os = "macos"))]
pub(crate) fn is_the_one(number: i64) -> bool {
    let one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    one.is_some_and(|key| system::number(key) == number)
}

/// What the user does with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    /// It is down: whether it is held isn't known yet, and what is said
    /// already counts.
    Down,
    /// It is held.
    Held,
    /// It was held, and isn't any more.
    LetGo,
    /// It was pressed once, alone.
    Pressed,
    /// It was down for something else: it means nothing.
    Dropped,
}

/// How long it is down before it is held, in milliseconds. A press is most
/// often shorter than 150.
const HOLD: u32 = 300;
/// How often it is looked at while it is down, in milliseconds: the system
/// doesn't always say when it is let go.
const LOOKED_AT: u32 = 200;

/// What the keyboard and the mouse do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Happens {
    /// The key goes down: `alone` when no other is held that changes what it
    /// does. The system says so again and again while it is held.
    Down { alone: bool },
    Up,
    /// Another key goes down.
    Other,
    /// The mouse is pressed, or its wheel turned.
    Click,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Is {
    #[default]
    Up,
    Down {
        since: u32,
        clicked: bool,
    },
    Held,
    /// It is down for something else, until it is let go.
    Taken,
}

/// Tells what the user means from what the keyboard does. The times are in
/// milliseconds, of any clock that goes round.
#[derive(Debug, Default)]
pub(crate) struct Presses(Is);

impl Presses {
    pub fn on(&mut self, happens: Happens, at: u32, told: &mut dyn FnMut(Press)) {
        // The thread may be late: what was due before comes before.
        self.late(at, told);
        match (self.0, happens) {
            (Is::Up, Happens::Down { alone: true }) => {
                self.0 = Is::Down { since: at, clicked: false };
                told(Press::Down);
            }
            (Is::Up, Happens::Down { alone: false }) => self.0 = Is::Taken,
            (Is::Down { clicked, .. }, Happens::Up) => {
                self.0 = Is::Up;
                told(if clicked { Press::Dropped } else { Press::Pressed });
            }
            // Who points at what they talk of still talks.
            (Is::Down { since, .. }, Happens::Click) => {
                self.0 = Is::Down { since, clicked: true };
            }
            (Is::Down { .. } | Is::Held, Happens::Other) => {
                self.0 = Is::Taken;
                told(Press::Dropped);
            }
            (Is::Held, Happens::Up) => {
                self.0 = Is::Up;
                told(Press::LetGo);
            }
            (Is::Taken, Happens::Up) => self.0 = Is::Up,
            _ => {}
        }
    }

    /// What time alone decides.
    pub fn late(&mut self, at: u32, told: &mut dyn FnMut(Press)) {
        if let Is::Down { since, .. } = self.0
            && at.wrapping_sub(since) >= HOLD
            // An event from before this one, told of after.
            && at.wrapping_sub(since) < u32::MAX / 2
        {
            self.0 = Is::Held;
            told(Press::Held);
        }
    }

    /// The key is found up, and nothing said so: a window that keeps the
    /// keyboard to itself came in front.
    pub fn lost(&mut self, told: &mut dyn FnMut(Press)) {
        match std::mem::take(&mut self.0) {
            Is::Down { .. } => told(Press::Dropped),
            Is::Held => told(Press::LetGo),
            Is::Up | Is::Taken => {}
        }
    }

    /// In how long to look at the key again: never while it is up.
    pub fn next(&self, at: u32) -> Option<u32> {
        match self.0 {
            Is::Up => None,
            Is::Down { since, .. } => Some(HOLD.saturating_sub(at.wrapping_sub(since)).max(1)),
            Is::Held | Is::Taken => Some(LOOKED_AT),
        }
    }

    /// Whether what the mouse does matters.
    #[cfg(windows)]
    pub fn sees_clicks(&self) -> bool {
        matches!(self.0, Is::Down { .. })
    }
}

/// Watches the key for as long as it is kept.
pub struct Watching {
    #[cfg(any(windows, target_os = "macos"))]
    thread: Mutex<Option<system::Thread>>,
}

/// Watches for the key: `told` of what the user does with it, from another
/// thread. There is none until [`Watching::set`].
pub fn watch(told: impl Fn(Press) + Send + 'static) -> Watching {
    #[cfg(any(windows, target_os = "macos"))]
    {
        let (started, starting) = mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("key".into())
            .spawn(move || system::follow(&told, &started));
        if let Err(error) = spawned {
            log::warn!("key: it can't be watched: {error}");
        }
        Watching { thread: Mutex::new(starting.recv().ok()) }
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        drop(told);
        log::warn!("key: this system has none");
        Watching {}
    }
}

impl Watching {
    /// Watches for this one from now on, or for none.
    pub fn set(&self, key: Option<Key>) {
        *ONE.lock().unwrap_or_else(PoisonError::into_inner) = key;
        #[cfg(any(windows, target_os = "macos"))]
        if let Some(thread) = &*self.thread.lock().unwrap_or_else(PoisonError::into_inner) {
            thread.set(key);
        }
    }
}

#[cfg(any(windows, target_os = "macos"))]
impl Drop for Watching {
    fn drop(&mut self) {
        if let Some(thread) = self.thread.lock().unwrap_or_else(PoisonError::into_inner).take() {
            thread.end();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOWN: Happens = Happens::Down { alone: true };

    /// What is told of these, each at its time.
    fn told(all: &[(u32, Happens)]) -> Vec<Press> {
        let (mut presses, mut told) = (Presses::default(), Vec::new());
        for &(at, happens) in all {
            presses.on(happens, at, &mut |press| told.push(press));
        }
        told
    }

    #[test]
    fn it_is_pressed_once_when_let_go_at_once() {
        assert_eq!(told(&[(0, DOWN), (120, Happens::Up)]), [Press::Down, Press::Pressed]);
    }

    #[test]
    fn it_is_held_once_it_stays_down() {
        let (mut presses, mut told) = (Presses::default(), Vec::new());
        presses.on(DOWN, 1000, &mut |press| told.push(press));
        assert_eq!(presses.next(1000), Some(HOLD));
        presses.late(1000 + HOLD - 1, &mut |press| told.push(press));
        assert_eq!(told, [Press::Down]);
        presses.late(1000 + HOLD, &mut |press| told.push(press));
        assert_eq!(told, [Press::Down, Press::Held]);
        presses.on(Happens::Up, 5000, &mut |press| told.push(press));
        assert_eq!(told, [Press::Down, Press::Held, Press::LetGo]);
        assert_eq!(presses.next(5000), None, "nothing is looked at while it is up");
    }

    #[test]
    fn a_thread_that_comes_late_still_tells_that_it_was_held() {
        assert_eq!(
            told(&[(0, DOWN), (2000, Happens::Up)]),
            [Press::Down, Press::Held, Press::LetGo]
        );
    }

    #[test]
    fn the_clock_may_go_round() {
        let at = u32::MAX - 20;
        assert_eq!(told(&[(at, DOWN), (at.wrapping_add(80), Happens::Up)]).last(), Some(&Press::Pressed));
        assert_eq!(told(&[(at, DOWN), (at.wrapping_add(800), Happens::Up)]).last(), Some(&Press::LetGo));
    }

    #[test]
    fn with_another_key_it_is_a_shortcut_of_the_user() {
        // Ctrl + C, then Ctrl + V without letting it go.
        assert_eq!(
            told(&[(0, DOWN), (90, Happens::Other), (400, Happens::Other), (500, Happens::Up)]),
            [Press::Down, Press::Dropped]
        );
        // Slowly.
        assert_eq!(
            told(&[(0, DOWN), (900, Happens::Other), (1000, Happens::Up)]),
            [Press::Down, Press::Held, Press::Dropped]
        );
        // Shift was there first.
        assert_eq!(told(&[(0, Happens::Down { alone: false }), (90, Happens::Up)]), []);
        // It works again after.
        assert_eq!(
            told(&[(0, DOWN), (9, Happens::Other), (50, Happens::Up), (90, DOWN), (150, Happens::Up)]),
            [Press::Down, Press::Dropped, Press::Down, Press::Pressed]
        );
    }

    #[test]
    fn it_repeats_itself_while_it_is_down() {
        assert_eq!(
            told(&[(0, DOWN), (250, DOWN), (290, DOWN), (330, DOWN), (400, Happens::Up)]),
            [Press::Down, Press::Held, Press::LetGo]
        );
        // The Ctrl that comes with AltGr, then AltGr, again and again.
        let mut all = Vec::new();
        for at in 0..30 {
            all.extend([(at * 40, DOWN), (at * 40, Happens::Other)]);
        }
        all.push((1300, Happens::Up));
        assert_eq!(told(&all), [Press::Down, Press::Dropped]);
    }

    #[test]
    fn a_click_with_it_is_no_press_but_who_talks_may_click() {
        assert_eq!(
            told(&[(0, DOWN), (100, Happens::Click), (200, Happens::Up)]),
            [Press::Down, Press::Dropped]
        );
        assert_eq!(
            told(&[(0, DOWN), (100, Happens::Click), (800, Happens::Click), (2000, Happens::Up)]),
            [Press::Down, Press::Held, Press::LetGo]
        );
    }

    #[test]
    fn a_key_let_go_unseen_does_not_stay_down() {
        let lost = |all: &[(u32, Happens)]| {
            let (mut presses, mut told) = (Presses::default(), Vec::new());
            for &(at, happens) in all {
                presses.on(happens, at, &mut |_| {});
            }
            presses.lost(&mut |press| told.push(press));
            assert_eq!(presses.next(0), None);
            told
        };
        assert_eq!(lost(&[]), []);
        assert_eq!(lost(&[(0, DOWN)]), [Press::Dropped]);
        assert_eq!(lost(&[(0, DOWN), (900, DOWN)]), [Press::LetGo]);
        assert_eq!(lost(&[(0, DOWN), (10, Happens::Other)]), []);
    }

    #[test]
    fn each_key_is_found_by_its_name() {
        for &key in Key::offered() {
            assert_eq!(Key::named(key.name()), Some(key));
        }
        assert_eq!(Key::named(""), None);
        assert_eq!(Key::named("Ctrl+Shift+Space"), None);
    }

    /// It watches this computer's keyboard for an instant, and presses
    /// nothing.
    #[test]
    fn it_can_be_changed_and_left() {
        let watching = watch(|_| {});
        for &key in Key::offered() {
            watching.set(Some(key));
            #[cfg(any(windows, target_os = "macos"))]
            assert!(Key::offered().iter().all(|other| {
                is_the_one(system::number(*other)) == (*other == key)
            }));
        }
        watching.set(None);
    }
}
