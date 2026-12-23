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

use screen::machine::{Area, Point};
pub use system::{Native, drawn_for, lets_another_answer, reduces_motion, screens};

/// Whether a window between two screens is seen on both. On macOS, where each
/// has its own spaces, it is on the one that has most of it.
pub fn spans() -> bool {
    #[cfg(all(feature = "pictures", windows))]
    if tried::ON_ONE.load(std::sync::atomic::Ordering::Relaxed) {
        return false;
    }
    cfg!(not(target_os = "macos"))
}

/// Where the user's pointer is.
pub fn pointer() -> Option<Point> {
    #[cfg(all(feature = "pictures", windows))]
    if let Some(hand) = tried::hand() {
        return Some(hand.at);
    }
    system::pointer()
}

/// Whether the main button of the mouse is down.
pub fn pressing() -> bool {
    #[cfg(all(feature = "pictures", windows))]
    if let Some(hand) = tried::hand() {
        return hand.presses;
    }
    system::pressing()
}

/// Whether `key` is down now.
pub fn is_down(key: Key) -> bool {
    #[cfg(all(feature = "pictures", windows))]
    if let Some(hand) = tried::hand() {
        return key == Key::Escape && hand.escapes;
    }
    system::is_down(key)
}

/// A pointer that isn't the user's, for the application to be tried without
/// theirs being touched.
#[cfg(all(feature = "pictures", windows))]
pub mod tried {
    use screen::machine::Point;
    use std::sync::{Mutex, PoisonError, atomic::AtomicBool};

    /// Windows are taken as on one screen at a time, as on macOS.
    pub static ON_ONE: AtomicBool = AtomicBool::new(false);

    #[derive(Clone, Copy, Debug)]
    pub struct Hand {
        pub at: Point,
        pub presses: bool,
        pub escapes: bool,
    }

    static HAND: Mutex<Option<Hand>> = Mutex::new(None);

    pub fn is(hand: Option<Hand>) {
        *HAND.lock().unwrap_or_else(PoisonError::into_inner) = hand;
    }

    pub fn hand() -> Option<Hand> {
        *HAND.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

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
    /// What it is told from the others by, the same the next time it is
    /// there.
    pub known: u64,
}

impl Screen {
    /// What it is called in the settings.
    pub fn name(&self) -> String {
        format!("{:016x}", self.known)
    }
}

/// A number for the name the system gives a screen, the same on any day: what
/// the screen is isn't kept.
#[cfg(any(windows, target_os = "macos", test))]
fn known_by(name: &str) -> u64 {
    name.bytes().fold(0xcbf2_9ce4_8422_2325, |known, byte| {
        (known ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}
