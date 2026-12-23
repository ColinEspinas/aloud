//! What the user has to let the application do, on the systems that ask
//! them: hear, see the screen, and act on the computer.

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

/// Has the system ask the user.
pub fn ask(need: Need) {
    system::ask(need);
}

/// Opens the system's settings where the user allows it.
pub fn show(need: Need) {
    system::show(need);
}
