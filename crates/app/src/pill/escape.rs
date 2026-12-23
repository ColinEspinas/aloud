//! Escape pressed twice, which stops what goes on, as the button says.
//!
//! What is done on the screen is stopped by who does it, which tells the
//! user's presses from the agent's. That one is only there from the first step
//! to the end of the turn: the voice that finishes, and an agent that doesn't
//! act, are stopped from here.

use std::time::{Duration, Instant};

/// Two presses are one ask within this long: as many as during a step.
pub const TWICE: Duration = Duration::from_millis(1000);

#[derive(Debug, Default)]
pub struct Twice {
    down: bool,
    before: Option<Instant>,
}

impl Twice {
    /// Whether the key, `down` now or not, was just pressed for the second
    /// time. It isn't for this while it doesn't `count`.
    pub fn sees(&mut self, down: bool, counts: bool, now: Instant) -> bool {
        let was = std::mem::replace(&mut self.down, down);
        let pressed = down && !was;
        if !counts {
            self.before = None;
            return false;
        }
        if !pressed {
            return false;
        }
        let twice = self
            .before
            .is_some_and(|before| now.saturating_duration_since(before) <= TWICE);
        self.before = (!twice).then_some(now);
        twice
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_two_presses_that_follow_each_other_count() {
        let start = Instant::now();
        let mut twice = Twice::default();
        let mut sees = |down, counts, millis| {
            twice.sees(down, counts, start + Duration::from_millis(millis))
        };
        // Held, it is one press.
        assert!(!sees(true, true, 0) && !sees(true, true, 100) && !sees(false, true, 200));
        assert!(sees(true, true, 700));
        // A third isn't the second of another ask.
        assert!(!sees(false, true, 750) && !sees(true, true, 800) && !sees(false, true, 850));
        assert!(!sees(true, true, 2000) && !sees(false, true, 2050));
        // Nor one that was for something else.
        assert!(!sees(true, false, 2100) && !sees(false, true, 2150) && !sees(true, true, 2200));
        assert!(!sees(false, true, 2250) && sees(true, true, 2300));
    }
}
