//! The user's screen, given to an agent: it looks at it, acts in it and
//! draws over it.
//!
//! The agent writes what it does among its words, a line for each step, and
//! each is done as soon as its line is written: nothing waits for the end of
//! what it says, and an agent that only writes text can do it.
//!
//! - [`machine`] is what a computer can do, and each system does it its own
//!   way ([`this_computer`]);
//! - [`script`] tells the steps from the words;
//! - [`view`] is what the agent is given to see;
//! - [`quiet`] finds where there is room to write on it;
//! - [`doer`] does the steps, one after the other: the user's own hands come
//!   first, and what can't be undone waits for their yes ([`risk`]), unless
//!   it is what they asked for ([`leave`]).

pub mod access;
pub mod command;
pub mod doer;
pub mod given;
mod dragging;
pub mod leave;
pub mod machine;
pub mod marks;
pub mod picture;
pub mod quiet;
pub mod reading;
pub mod risk;
pub mod script;
pub mod view;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(any(windows, target_os = "macos"))]
mod names;
#[cfg(windows)]
mod windows;

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

/// The user's pointer is borrowed for the agent.
static BORROWED: AtomicBool = AtomicBool::new(false);

/// Whether the user's pointer is borrowed, to press something for the agent.
/// The application's own windows must let it through while it is: the agent
/// would press their buttons, and allow itself what it asks for.
pub fn borrows_pointer() -> bool {
    BORROWED.load(Ordering::SeqCst)
}

/// Borrows the user's pointer for as long as it is held.
#[cfg(any(windows, target_os = "macos", test))]
struct Borrowed;

#[cfg(any(windows, target_os = "macos", test))]
impl Borrowed {
    fn new() -> Self {
        BORROWED.store(true, Ordering::SeqCst);
        Self
    }
}

#[cfg(any(windows, target_os = "macos", test))]
impl Drop for Borrowed {
    fn drop(&mut self) {
        BORROWED.store(false, Ordering::SeqCst);
    }
}

/// The computer the application runs on, when an agent can act on it.
pub fn this_computer() -> Option<Arc<dyn machine::Machine>> {
    #[cfg(windows)]
    {
        Some(Arc::new(windows::Computer::new()))
    }
    #[cfg(target_os = "macos")]
    {
        Some(Arc::new(macos::Computer::new()))
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        None
    }
}
