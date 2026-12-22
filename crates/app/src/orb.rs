//! The ball: a small living thing of light with two eyes, that shows what
//! goes on by how it looks and moves.
//!
//! There is one, whichever window draws it: it goes from one to the other
//! without a break. It is drawn into a small picture for each frame, at the
//! very place it is, between two pixels too: GPUI puts pictures on whole
//! pixels, and a ball that goes slowly would tremble.

use conversation::settings::Orb as Kind;
use gpui::{App, Bounds, Pixels, Point, Window, fill, px, rgb, size};
use std::time::Instant;

/// What it does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Mood {
    /// It isn't there: it leaves, and comes back from there.
    Away,
    #[default]
    Waits,
    Listens,
    Thinks,
    /// It acts on the computer.
    Works,
    Speaks,
    /// It waits for a yes or a no.
    Asks,
    /// What was asked is done.
    Pleased,
    /// It tidies up its memory.
    Tidies,
    /// Something is wrong.
    Wrong,
    /// The microphone is off.
    Sleeps,
}

/// Where and how it is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cast {
    /// Its middle, in the points of the window.
    pub middle: Point<Pixels>,
    /// How wide its body is at rest. Its light goes further.
    pub across: f32,
    /// How fast it goes, in its own widths a second: it stretches that way.
    pub pull: (f32, f32),
    pub opacity: f32,
}

pub struct Orb {
    kind: Kind,
    mood: Mood,
    still: bool,
}

impl Orb {
    pub fn new(kind: Kind) -> Self {
        Self { kind, mood: Mood::Away, still: false }
    }

    pub fn is_made_of(&mut self, kind: Kind) {
        self.kind = kind;
    }

    pub fn feels(&mut self, mood: Mood) {
        self.mood = mood;
    }

    /// How loud the user and the voice are now, from 0 to 1.
    pub fn hears(&mut self, _user: f32, _voice: f32) {}

    /// Where what it looks at is, from its middle, in its own widths; nothing
    /// for it to look where it likes.
    pub fn looks_at(&mut self, _toward: Option<(f32, f32)>) {}

    /// It was pressed, or gave something out.
    pub fn is_pushed(&mut self) {}

    /// Under reduced motion it neither wanders nor hops.
    pub fn keeps_still(&mut self, still: bool) {
        self.still = still;
    }

    /// Lives until `now`. Asked twice for the same instant, by two windows,
    /// it is the same.
    pub fn lives(&mut self, _now: Instant) {}

    /// Draws it, while a window is painted.
    pub fn paint(&mut self, cast: Cast, window: &mut Window, _cx: &mut App) {
        let across = px(cast.across);
        let place = Bounds::centered_at(cast.middle, size(across, across));
        let color = gpui::Hsla::from(rgb(0xff_3d_77)).opacity(cast.opacity);
        window.paint_quad(fill(place, color).corner_radii(across / 2.));
    }
}
