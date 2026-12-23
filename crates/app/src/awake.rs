//! What the system would do to an application it takes for one nobody uses:
//! no window of it is ever in front.

use gpui::{ActivityGuard, App, Global};
use std::{
    cell::Cell,
    time::{Duration, Instant},
};

/// Held for as long as it runs.
struct Awake {
    _held: ActivityGuard,
}

impl Global for Awake {}

/// Has the system leave its timers alone. macOS lets those of an application
/// that is behind the others come seconds late, to spare the battery: the
/// pill would freeze, and the agent's pointer with it. The computer still
/// goes to sleep when it is left alone.
pub fn stay(cx: &mut App) {
    let held = cx.background_executor().prevent_app_nap("It listens, and shows what the agent does");
    cx.set_global(Awake { _held: held });
}

/// Counts the frames of a window, told once a second while it draws: for
/// what isn't smooth to be found in the log.
pub struct Frames {
    name: &'static str,
    since: Cell<Option<Instant>>,
    last: Cell<Option<Instant>>,
    drawn: Cell<u32>,
    longest: Cell<Duration>,
}

impl Frames {
    /// Two frames further apart aren't of the same movement.
    const APART: Duration = Duration::from_millis(250);

    pub fn of(name: &'static str) -> Self {
        Self {
            name,
            since: Cell::default(),
            last: Cell::default(),
            drawn: Cell::default(),
            longest: Cell::default(),
        }
    }

    /// One is drawn at `now`.
    pub fn drawn(&self, now: Instant) {
        if !log::log_enabled!(log::Level::Debug) {
            return;
        }
        let gap = self.last.replace(Some(now)).map(|last| now.saturating_duration_since(last));
        let since = match (self.since.get(), gap) {
            (Some(since), Some(gap)) if gap < Self::APART => {
                self.longest.set(self.longest.get().max(gap));
                since
            }
            _ => {
                self.drawn.set(0);
                self.longest.set(Duration::ZERO);
                self.since.set(Some(now));
                now
            }
        };
        self.drawn.set(self.drawn.get() + 1);
        let lasted = now.saturating_duration_since(since);
        if lasted >= Duration::from_secs(1) {
            log::debug!(
                "{}: {:.0} frames a second, {} ms between two at the most",
                self.name,
                f64::from(self.drawn.get() - 1) / lasted.as_secs_f64(),
                self.longest.get().as_millis()
            );
            self.drawn.set(1);
            self.longest.set(Duration::ZERO);
            self.since.set(Some(now));
        }
    }
}
