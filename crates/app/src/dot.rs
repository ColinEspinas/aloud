//! The one dot on the ball: something goes on beside the conversation. It is
//! red while what others say is written down, and seen for as long as that is,
//! wherever the ball is: whichever window draws the ball draws it too.

use crate::{
    motion::{How, Value},
    orb::Cast,
};
use fndn::ActiveTheme as _;
use gpui::{App, Bounds, Hsla, Pixels, Window, fill, point, px, size};
use std::time::{Duration, Instant};

/// What it says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dot {
    /// Something is under way.
    Goes,
    /// Notes are taken.
    Notes,
}

/// How wide it is, with what sets it off from what is under, its line, and how
/// far from the middle of a ball of its size at rest.
const DOT: f32 = 9.;
const AROUND: f32 = 17.;
const LINE: f32 = 1.;
const OUT: f32 = 13.5;
const BALL: f32 = 28.;
/// It comes once the ball is alone.
const WAITS: Duration = Duration::from_millis(220);

/// It as it comes and goes.
#[derive(Clone, Copy, Debug)]
pub struct Dotted {
    is: Dot,
    shown: Value,
    grown: Value,
}

impl Default for Dotted {
    fn default() -> Self {
        Self { is: Dot::Goes, shown: Value::new(0.), grown: Value::new(0.4) }
    }
}

impl Dotted {
    pub fn is(&mut self, dot: Option<Dot>, still: bool, now: Instant) {
        let Some(is) = dot else {
            self.shown.go(0., How::HIDE, now);
            self.grown.go(if still { 1. } else { 0.4 }, How::HIDE, now);
            return;
        };
        self.is = is;
        // What is said around the user is being written down: that waits for
        // nothing.
        let waits = if is == Dot::Goes { WAITS } else { Duration::ZERO };
        self.shown.go_after(waits, 1., How::SHOW, now);
        if still {
            self.grown.set(1.);
        } else {
            self.grown.go_after(waits, 1., How::POP, now);
        }
    }

    pub fn moves(&self) -> bool {
        self.shown.moves() || self.grown.moves()
    }

    /// Whether it is there, or on its way.
    #[cfg(test)]
    pub fn target(&self) -> Option<Dot> {
        (self.shown.target() > 0.5).then_some(self.is)
    }

    /// Draws it on the ball that is drawn there, or the same share of it.
    pub fn paint(&mut self, cast: Cast, share: f32, now: Instant, window: &mut Window, cx: &App) {
        let shown = self.shown.value(now) * cast.opacity.min(1.) * share.min(1.);
        if shown <= 0.01 || cast.across <= 0. {
            return;
        }
        let colors = cx.theme().colors();
        let scale = cast.across / BALL;
        let middle = cast.middle + point(px(OUT * scale), px(OUT * scale));
        let mut disc = |across: f32, color: Hsla| {
            let across = px(across * scale * self.grown.value(now));
            let place: Bounds<Pixels> = Bounds::centered_at(middle, size(across, across));
            window.paint_quad(fill(place, color.opacity(color.a * shown)).corner_radii(across / 2.));
        };
        disc(AROUND + 2. * LINE, colors.line_strong.into());
        disc(AROUND, colors.surface.into());
        disc(DOT, if self.is == Dot::Notes { colors.red } else { colors.ink }.into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_comes_once_the_ball_is_alone_and_at_once_when_it_is_red() {
        let start = Instant::now();
        let later = |millis| start + Duration::from_millis(millis);
        let mut dot = Dotted::default();
        dot.is(Some(Dot::Goes), false, start);
        assert_eq!(dot.shown.value(later(200)), 0.);
        assert_eq!(dot.shown.value(later(500)), 1.);
        assert_eq!(dot.target(), Some(Dot::Goes));
        dot.is(None, false, later(500));
        assert_eq!((dot.shown.value(later(700)), dot.target()), (0., None));
        dot.is(Some(Dot::Notes), false, later(700));
        assert!(dot.shown.value(later(760)) > 0.);
    }
}
