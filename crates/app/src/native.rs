//! What GPUI doesn't do with a window that floats over the others: letting
//! the clicks beside what it shows go through, taking no keyboard, going
//! where it is told in the screens' own pixels.
//!
//! The system tells GPUI of each of these changes as it is made: none can
//! be made while GPUI is at work, in an update. They are made from a task,
//! between two of them.

#[cfg(windows)]
#[path = "native/windows.rs"]
mod system;
#[cfg(target_os = "macos")]
#[path = "native/macos.rs"]
mod system;
#[cfg(not(any(windows, target_os = "macos")))]
#[path = "native/other.rs"]
mod system;

use screen::machine::Area;
pub use system::{Native, is_down, pointer, pressing, screens};

/// Whether something can be written over the screen here. Where it can't,
/// what is answered in writing is under the pill.
pub const WRITES_ON_SCREEN: bool = cfg!(any(windows, target_os = "macos"));

/// A key looked at while something written is shown, and only then. It isn't
/// taken from the program the user is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Escape,
    Down,
}

/// The system it runs on, and its version when it says it.
pub fn system() -> String {
    #[cfg(target_os = "macos")]
    {
        let told = objc2_foundation::NSProcessInfo::processInfo().operatingSystemVersionString();
        format!("macOS, {told}")
    }
    #[cfg(not(target_os = "macos"))]
    {
        std::env::consts::OS.into()
    }
}

/// A screen, in its own pixels, or in its points on macOS, which counts
/// everything so: there, its scale is one, and isn't how sharp it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Screen {
    pub whole: Area,
    /// What the system's own bars leave.
    pub free: Area,
    pub scale: f32,
}
