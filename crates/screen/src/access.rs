//! What the user has to let the application do, on the systems that ask
//! them: hear, see the screen, and act on the computer.

use std::{
    process::Command,
    sync::{Mutex, PoisonError},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Need {
    Microphone,
    /// Seeing the screen.
    Screen,
    /// Pressing and typing, and reading what is in the windows.
    Acting,
}

impl Need {
    /// In the order they are asked for. Once the screen is allowed, macOS
    /// offers to quit the application: nothing is to be left after it.
    pub const ALL: [Need; 3] = [Need::Microphone, Need::Acting, Need::Screen];
}

/// What the user lets the application do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lets {
    #[default]
    Yes,
    /// They weren't asked, or haven't answered.
    NotYet,
    No,
}

/// What of it an agent needs, on the screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Allowed {
    pub acting: Lets,
    pub screen: Lets,
}

/// How a run of the application asks another whether the screen can be seen:
/// macOS doesn't change what it answers to one that runs.
pub const SEES: &str = "--sees";

/// Whether the system asks the user at all.
pub const ASKED: bool = cfg!(target_os = "macos");

#[cfg(not(target_os = "macos"))]
mod system {
    use super::Need;

    pub fn has(_: Need) -> bool {
        true
    }
    pub fn refused(_: Need) -> bool {
        false
    }
    pub fn denied(_: Need) -> bool {
        false
    }
    pub fn ask(_: Need) {}
    pub fn show(_: Need) {}
}

#[cfg(target_os = "macos")]
#[path = "macos/access.rs"]
mod system;

/// Whether the user lets the application do it, as this run of it knows.
/// macOS only lets one see the screen from its next start.
pub fn has(need: Need) -> bool {
    system::has(need)
}

/// Whether the system won't ask the user, whatever is done: someone else
/// decides for this computer.
pub fn refused(need: Need) -> bool {
    system::refused(need)
}

/// The same, with what they answered when the system tells it.
pub fn lets(need: Need) -> Lets {
    if has(need) {
        Lets::Yes
    } else if refused(need) || system::denied(need) {
        Lets::No
    } else {
        Lets::NotYet
    }
}

/// Whether the user allowed it since the application started, which counts from
/// its next start. It takes a moment: another run of it is asked.
pub fn will(need: Need) -> bool {
    if need != Need::Screen || !ASKED {
        return false;
    }
    let answer = std::env::current_exe().and_then(|own| Command::new(own).arg(SEES).output());
    answer.is_ok_and(|answer| answer.status.success())
}

/// Has the system ask the user.
pub fn ask(need: Need) {
    system::ask(need);
}

/// The same, or opens its settings when it asked them already since the
/// application started: it says nothing the second time.
pub fn bring(need: Need) {
    static ASKED_FOR: Mutex<Vec<Need>> = Mutex::new(Vec::new());
    let mut asked = ASKED_FOR.lock().unwrap_or_else(PoisonError::into_inner);
    if asked.contains(&need) || refused(need) {
        log::info!("permissions: {need:?}, the settings are opened");
        show(need);
    } else {
        log::info!("permissions: {need:?}, the system is asked");
        asked.push(need);
        ask(need);
    }
}

/// Opens the system's settings where the user allows it.
pub fn show(need: Need) {
    system::show(need);
}
