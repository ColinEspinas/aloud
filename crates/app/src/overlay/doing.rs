//! What the agent does, in a few words, beside its pointer: a small surface
//! the ball is on, that goes along with it.

use super::{
    lines,
    surface::{Surface, Turn},
};
use crate::{
    ball::Says,
    motion::{How, Value},
    saying::{Ink, Saying, Seen},
};
use fndn::{ActiveTheme as _, tokens};
use gpui::{App, Bounds, FontWeight, Pixels, Point, Window, point, px, size};
use std::time::Instant;

/// How high it is: the ball is in the middle of its end.
const HIGH: f32 = 28.;
const LINE: f32 = 20.;
/// Between the ball and the words, and after them.
const GAP: f32 = 4.;
const END: f32 = 10.;
const WIDEST: f32 = 300.;
/// How small the surface comes.
const SMALL: f32 = 0.7;
/// How much less they have to hide to change side, in square points.
const ENOUGH: f32 = 200.;

fn line() -> Saying {
    Saying::new(tokens::TEXT_SM, LINE, FontWeight::MEDIUM)
}

pub struct Doing {
    words: Saying,
    says: (Option<String>, String),
    /// Where the ball is, in points.
    at: Point<Pixels>,
    here: Value,
    grows: Value,
    wide: Value,
    /// Which side of the ball the words are on: 0 on its right, 1 on its left.
    side: Value,
    /// It stays where it is: its words can be on whole pixels.
    rests: Value,
}

impl Doing {
    pub fn new() -> Self {
        Self {
            words: line(),
            says: Default::default(),
            at: Point::default(),
            here: Value::new(0.),
            grows: Value::new(SMALL),
            wide: Value::new(HIGH),
            side: Value::new(0.),
            rests: Value::new(1.),
        }
    }

    /// Says that, or goes. Whether something changed.
    pub fn says(&mut self, says: Option<&Says>, now: Instant, window: &Window, cx: &App) -> bool {
        let Some(says) = says.filter(|says| !says.text.trim().is_empty()) else {
            let goes = self.here.target() > 0.5;
            self.here.go(0., How::HIDE, now);
            return goes;
        };
        let still = cx.theme().reduced_motion();
        let gone = self.here.value(now) < 0.02;
        if gone {
            self.words = line();
            self.grows.set(if still { 1. } else { SMALL });
        }
        self.words.keeps_still(still);
        self.words.says_of(says.who.as_deref(), &says.text, says.unsure, now, window, cx);
        self.words.shimmers(says.shimmers && !still, now);
        let now_says = (says.who.clone(), says.text.clone());
        let changed = self.here.target() < 0.5 || self.says != now_says;
        self.says = now_says;
        self.here.go(1., How::SHOW, now);
        self.grows.go(1., How::POP, now);
        let wide = HIGH + GAP + self.words.width().min(WIDEST) + END;
        let how = if wide > self.wide.target() { How::GROW } else { How::SHRINK };
        self.wide.go(wide, how, now);
        if gone || still {
            self.wide.set(wide);
        }
        changed
    }

    fn area(&mut self, side: f32, now: Instant) -> Bounds<Pixels> {
        let wide = self.wide.value(now).max(HIGH);
        let left = self.at.x - px(HIGH / 2. + side * (wide - HIGH));
        Bounds::new(point(left, self.at.y - px(HIGH / 2.)), size(px(wide), px(HIGH)))
    }

    /// Goes along with the ball, that will stop at `stops`: its words are on
    /// the side where they are in the way of the least there.
    pub fn follows(
        &mut self,
        ball: Point<Pixels>,
        stops: Point<Pixels>,
        room: Bounds<Pixels>,
        avoids: &[Bounds<Pixels>],
        now: Instant,
    ) {
        let moved = lines::far(self.at, ball) > 0.02;
        self.at = ball;
        self.rests.go(if moved { 0. } else { 1. }, How::SHOW, now);
        // Where it will be once its words are there.
        let wide = px(self.wide.target());
        let left = stops.x - px(HIGH / 2.);
        let cost = |side: f32| {
            let left = left - (wide - px(HIGH)) * side;
            let area = Bounds::new(point(left, stops.y - px(HIGH / 2.)), size(wide, px(HIGH)));
            let out = (room.left() - area.left()).max(area.right() - room.right()).max(px(0.));
            avoids.iter().map(|it| lines::over(&area, it)).sum::<f32>() + f32::from(out) * HIGH * 2.
        };
        let is = self.side.target();
        let other = 1. - is;
        // It doesn't go from one to the other for nothing, nor back.
        if cost(other) + ENOUGH < cost(is) {
            self.side.go(other, How::FOLD, now);
            if self.here.value(now) < 0.05 {
                self.side.set(other);
            }
        }
    }

    pub fn moves(&self) -> bool {
        let values = [&self.here, &self.grows, &self.wide, &self.side, &self.rests];
        values.iter().any(|value| value.moves()) || self.is_seen() && self.words.moves()
    }

    pub fn is_seen(&self) -> bool {
        self.here.target() > 0.5 || self.here.moves()
    }

    pub fn paint(&mut self, now: Instant, window: &mut Window, cx: &App) {
        let opacity = self.here.value(now);
        if opacity < 0.004 {
            return;
        }
        let side = self.side.value(now);
        let area = self.area(side, now);
        let turn = Turn { around: self.at, size: self.grows.value(now), tilt: 0. };
        let theme = cx.theme();
        let colors = theme.colors();
        let ink = Ink { color: colors.ink.into(), unsure: colors.ink_3.into(), name: colors.ink_2.into() };
        let (ground, shadows) = (colors.surface.into(), theme.shadows().overlay);
        Surface { area, radius: HIGH / 2., turn, color: ground, shadows, opacity }.paint(window);

        let begins = (HIGH + GAP) * (1. - side) + END * side;
        let mut at = turn.at(area.origin + point(px(begins), px((HIGH - LINE) / 2.)));
        // Once it rests, the feet of its letters are on a whole pixel.
        let scale = window.scale_factor();
        let feet = (f32::from(at.y) + self.words.feet()) * scale;
        at.y += px((feet.round() - feet) / scale * self.rests.value(now));
        // The ball goes over them as they change side: they let it pass.
        let clear = ((side - 0.5).abs() * 3. - 0.5).clamp(0., 1.);
        let room = f32::from(area.size.width) - HIGH - GAP - END / 2.;
        let short = self.words.reach(now) > room + 0.5;
        let seen = Seen { gone: 0., room: short.then_some(room) };
        self.words.paint(at, ink, seen, opacity * clear, now, window);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn its_words_step_aside() {
        let start = Instant::now();
        let room = Bounds::new(point(px(0.), px(0.)), size(px(1000.), px(600.)));
        let mut doing = Doing::new();
        doing.wide.set(180.);
        let mut goes = |x: f32, avoids: &[Bounds<Pixels>], after: u64| {
            let now = start + Duration::from_millis(after);
            // It is on its way: where it stops is what counts.
            let (is, stops) = (point(px(x - 60.), px(280.)), point(px(x), px(300.)));
            doing.follows(is, stops, room, avoids, now);
            doing.side.target()
        };
        assert_eq!(goes(400., &[], 0), 0.);
        // Something to press is on its right.
        let button = Bounds::new(point(px(420.), px(290.)), size(px(80.), px(30.)));
        assert_eq!(goes(400., &[button], 10), 1.);
        // It isn't any more: they stay where they are.
        assert_eq!(goes(400., &[], 20), 1.);
        // The edge of the screen is near.
        assert_eq!(goes(100., &[], 30), 0.);
        assert_eq!(goes(400., &[], 40), 0.);
        assert_eq!(goes(960., &[], 50), 1.);
    }
}
