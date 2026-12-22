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
#[cfg(not(windows))]
#[path = "native/other.rs"]
mod system;

use screen::machine::Area;
pub use system::{Native, pointer, pressing, screens};

/// A screen, in its own pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Screen {
    pub whole: Area,
    /// What the system's own bars leave.
    pub free: Area,
    pub scale: f32,
}
