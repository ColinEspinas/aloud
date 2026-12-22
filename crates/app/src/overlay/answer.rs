//! What the agent answers in writing, on the screen itself: large words that
//! come out of the ball, where there is room.

use crate::{
    ball::Spot,
    home::Home,
    native::Screen,
};
use gpui::{AnyElement, Context, Entity, Window};
use std::time::Instant;

/// What the answer asks of the sheet it is on.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Wants {
    /// There is something to show on this screen.
    pub shows: bool,
    /// The user's pointer is on it: it can be pressed.
    pub held: bool,
    /// It changed: the sheet is to be drawn again.
    pub changed: bool,
    /// Where it wants the ball, and how wide, in the pixels of the desktop.
    pub ball: Option<(Spot, f32)>,
}

/// The written answer, on one screen.
pub struct Answer {
    _screen: Screen,
}

impl Answer {
    pub fn new(screen: Screen) -> Self {
        Self { _screen: screen }
    }

    /// Takes in what is written, and where the user's pointer is, in the
    /// pixels of the desktop.
    pub fn look(&mut self, _home: &Home, _pointer: Option<Spot>, _now: Instant) -> Wants {
        Wants::default()
    }

    /// `V` is the sheet: what is pressed is told to it.
    pub fn render<V: 'static>(
        &mut self,
        _home: &Entity<Home>,
        _now: Instant,
        _window: &mut Window,
        _cx: &mut Context<V>,
    ) -> Option<AnyElement> {
        None
    }
}
