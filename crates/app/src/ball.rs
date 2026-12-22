//! Where the ball is: in its bar, beside the agent's pointer while it works,
//! or in front of what it writes on the screen. It is one thing for all the
//! windows, which draw it where this says.

use crate::orb::Orb;
use conversation::settings::Orb as Kind;
use std::time::Instant;

/// A place of the desktop, in its pixels, between two of them too.
pub type Spot = (f32, f32);

/// Where it is wanted.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Seat {
    /// In its place in the bar.
    #[default]
    Bar,
    /// At work, beside the agent's pointer, which is there.
    Pointer(Spot),
    /// In front of what it writes: its middle, and how wide it is.
    Writing(Spot, f32),
}

/// Where it is now, in the pixels of the desktop.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Where {
    pub middle: Spot,
    pub across: f32,
    /// How fast it goes, in its own widths a second.
    pub pull: Spot,
}

pub struct Ball {
    pub orb: Orb,
    /// Its place in the bar and how wide it is there, as the bar is drawn.
    bar: (Spot, f32),
    seat: Seat,
}

impl Ball {
    pub fn new(kind: Kind) -> Self {
        Self {
            orb: Orb::new(kind),
            bar: ((0., 0.), 28.),
            seat: Seat::Bar,
        }
    }

    /// Told by the bar each time it is drawn.
    pub fn bar_is(&mut self, middle: Spot, across: f32) {
        self.bar = (middle, across);
    }

    /// Sends it to `seat`, or lets it follow a seat that moves.
    pub fn goes_to(&mut self, seat: Seat, _now: Instant) {
        self.seat = seat;
    }

    pub fn seat(&self) -> Seat {
        self.seat
    }

    pub fn at(&mut self, _now: Instant) -> Where {
        Where { middle: self.bar.0, across: self.bar.1, pull: (0., 0.) }
    }

    /// Whether the bar draws it. Both the bar and the sheets over the
    /// screens draw it for a few frames, in the same place, as it goes from
    /// one to the others: it is never missing from the screen.
    pub fn is_in_bar(&self) -> bool {
        true
    }

    /// Whether the sheets over the screens draw it.
    pub fn is_out(&self) -> bool {
        false
    }

    /// Whether it is on its way.
    pub fn moves(&self) -> bool {
        false
    }
}
