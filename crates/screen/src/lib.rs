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
//!   it is what they asked for ([`leave`]);
//! - [`key`] is the one the user talks with, from any program.

// The systems whose turn comes later don't use all of it.
#![cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]

pub mod access;
pub mod behind;
mod change;
pub mod command;
pub mod doer;
mod follow;
pub mod given;
mod dragging;
pub mod key;
pub mod leave;
pub mod machine;
pub mod marks;
pub mod picture;
pub mod private;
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
    atomic::{AtomicBool, AtomicUsize, Ordering},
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

/// How many agents have the user's hands watched: one may work in a window
/// behind while another has the computer.
static WATCHERS: AtomicUsize = AtomicUsize::new(0);

/// Counts one more of them, or one less: whether any is left.
#[cfg(any(windows, target_os = "macos", test))]
fn is_watched(one_more: bool) -> bool {
    let count = |count: usize| Some(if one_more { count + 1 } else { count.saturating_sub(1) });
    let before = WATCHERS.try_update(Ordering::SeqCst, Ordering::SeqCst, count);
    before.ok().and_then(count).is_some_and(|left| left > 0)
}

/// The computer the application runs on, when an agent can act on it, without
/// what the user keeps to themselves.
pub fn this_computer() -> Option<Arc<dyn machine::Machine>> {
    #[cfg(windows)]
    let computer: Arc<dyn machine::Machine> = Arc::new(windows::Computer::new());
    #[cfg(target_os = "macos")]
    let computer: Arc<dyn machine::Machine> = Arc::new(macos::Computer::new());
    #[cfg(any(windows, target_os = "macos"))]
    {
        Some(Arc::new(private::Discreet::new(computer.clone(), computer)))
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        None
    }
}

/// The computer as if it were only the window of this number, worked in from
/// behind while the user goes on in theirs. `None` when there is no such
/// window, or when it is the application's own.
pub fn only(window: isize) -> Option<Arc<dyn machine::Machine>> {
    let computer = this_computer()?;
    #[cfg(windows)]
    let own = windows::behind::Only::new(window)?;
    #[cfg(target_os = "macos")]
    let own = macos::behind::Only::new(window)?;
    #[cfg(any(windows, target_os = "macos"))]
    {
        let behind = Arc::new(behind::Behind::new(Box::new(own), computer.clone()));
        // What the user keeps private is so in there too.
        Some(Arc::new(private::Discreet::new(behind, computer)))
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = (window, computer);
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hands_are_watched_until_the_last_agent_is_done() {
        assert!(is_watched(true) && is_watched(true) && is_watched(false));
        assert!(!is_watched(false) && !is_watched(false) && is_watched(true));
        is_watched(false);
    }
}
