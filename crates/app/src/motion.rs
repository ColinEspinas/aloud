//! What moves in the pill and over the screen: values that go where they are
//! sent, by a spring or over a time.
//!
//! fndn's own timings only slow down as they arrive. Here things have some
//! weight: they go a little past their place, and one sent elsewhere on its
//! way keeps its speed. A value is worked out from the time alone, so that it
//! goes the same way at any number of frames a second.

use fndn::motion::CubicBezier;
use std::time::{Duration, Instant};

/// How a value goes to where it is sent.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum How {
    /// `swing` is how long one swing takes, in seconds; `hold` how much it is
    /// held back, up to 1 for one that never goes past its place.
    Spring { swing: f32, hold: f32 },
    Over(Duration, CubicBezier),
}

const fn spring(swing: f32, hold: f32) -> How {
    How::Spring { swing, hold }
}

const fn over(millis: u64, x1: f32, y1: f32, x2: f32, y2: f32) -> How {
    How::Over(Duration::from_millis(millis), CubicBezier { x1, y1, x2, y2 })
}

impl How {
    /// The words of a text: those that come, that show, that go, that stay.
    pub const WORD_IN: Self = spring(0.36, 0.78);
    pub const WORD_SHOW: Self = over(180, 0.25, 0.1, 0.25, 1.);
    pub const WORD_OUT: Self = over(130, 0.3, 0.3, 0.6, 1.);
    pub const WORD_MOVE: Self = spring(0.27, 0.86);
    /// A surface that grows, that makes room ahead of words that come one by
    /// one, that shrinks, that opens as a card and folds back.
    pub const GROW: Self = spring(0.38, 0.74);
    pub const LEAD: Self = spring(0.24, 0.84);
    pub const SHRINK: Self = spring(0.32, 0.92);
    pub const CARD: Self = spring(0.46, 0.72);
    pub const FOLD: Self = spring(0.34, 0.9);
    /// The one card as it opens, then what it holds as lines come and go: the
    /// card and each of them by the same spring, so that they stay together.
    pub const OPEN: Self = spring(0.39, 0.84);
    pub const ROOM: Self = spring(0.34, 0.92);
    /// What the hand let go of, on its way to its place.
    pub const LAND: Self = spring(0.42, 0.82);
    /// What comes and goes.
    pub const POP: Self = spring(0.4, 0.58);
    pub const SHOW: Self = over(150, 0.25, 0.1, 0.25, 1.);
    pub const HIDE: Self = over(110, 0.23, 1., 0.32, 1.);
    pub const LEAVE: Self = over(160, 0.23, 1., 0.32, 1.);
    /// The ball, when it leaves, when it comes home.
    pub const AWAY: Self = over(460, 0.77, 0., 0.175, 1.);
    pub const BACK: Self = over(400, 0.77, 0., 0.175, 1.);
}

/// Between two words, two buttons, two parts of a card.
pub const APART: Duration = Duration::from_millis(28);

#[derive(Clone, Copy, Debug)]
struct Way {
    from: f32,
    /// How fast it went as it set off, a second.
    speed: f32,
    to: f32,
    how: How,
    since: Instant,
}

impl Way {
    /// Where it is at `now`, and how fast it goes.
    fn at(&self, now: Instant) -> (f32, f32) {
        let gone = now.saturating_duration_since(self.since).as_secs_f32();
        match self.how {
            How::Spring { swing, hold } => {
                let turn = std::f32::consts::TAU / swing.max(1e-3);
                let hold = hold.clamp(0., 0.999);
                let (held, round) = (hold * turn, turn * (1. - hold * hold).sqrt());
                let far = self.from - self.to;
                let left = (-held * gone).exp();
                let (sin, cos) = (round * gone).sin_cos();
                let at = left * (far * cos + (self.speed + held * far) / round * sin);
                let speed = left
                    * (self.speed * cos - (held * self.speed + turn * turn * far) / round * sin);
                (self.to + at, speed)
            }
            How::Over(time, curve) => {
                let time = time.as_secs_f32();
                if gone >= time {
                    return (self.to, 0.);
                }
                let at = |gone: f32| {
                    self.from + (self.to - self.from) * curve.ease((gone / time).clamp(0., 1.))
                };
                const STEP: f32 = 1e-3;
                (at(gone), (at(gone + STEP) - at(gone - STEP)) / (2. * STEP))
            }
        }
    }

    fn is_over(&self, now: Instant) -> bool {
        match self.how {
            How::Spring { .. } => {
                let (at, speed) = self.at(now);
                let small = 1e-3 * (self.to - self.from).abs().max(1.);
                (at - self.to).abs() < small && speed.abs() < 20. * small
            }
            How::Over(time, _) => now.saturating_duration_since(self.since) >= time,
        }
    }
}

/// A value on its way.
#[derive(Clone, Copy, Debug)]
pub struct Value {
    way: Option<Way>,
    /// Where it is once there is no way left.
    at: f32,
    /// Where it is sent next, and when it sets off.
    next: Option<(f32, How, Instant)>,
}

impl Value {
    pub const fn new(at: f32) -> Self {
        Self { way: None, at, next: None }
    }

    /// It is there at once.
    pub fn set(&mut self, to: f32) {
        *self = Self::new(to);
    }

    /// Where it goes, or is.
    pub fn target(&self) -> f32 {
        self.next
            .map(|(to, ..)| to)
            .or(self.way.map(|way| way.to))
            .unwrap_or(self.at)
    }

    /// Sends it there. Nothing changes for one that goes there already.
    pub fn go(&mut self, to: f32, how: How, now: Instant) {
        self.go_after(Duration::ZERO, to, how, now);
    }

    pub fn go_after(&mut self, wait: Duration, to: f32, how: How, now: Instant) {
        if (self.target() - to).abs() > f32::EPSILON {
            self.settle(now);
            self.next = Some((to, how, now + wait));
            self.settle(now);
        }
    }

    /// What it is measured from moved: its whole course is shifted by `by`, and
    /// it goes on as it was.
    pub fn shift(&mut self, by: f32) {
        self.at += by;
        if let Some(way) = &mut self.way {
            way.from += by;
            way.to += by;
        }
        if let Some((to, ..)) = &mut self.next {
            *to += by;
        }
    }

    /// Pushes it, `speed` a second more: it comes back to where it was going.
    pub fn push(&mut self, speed: f32, how: How, now: Instant) {
        self.settle(now);
        let (from, was) = self.now(now);
        let to = self.way.map_or(self.at, |way| way.to);
        self.way = Some(Way { from, speed: was + speed, to, how, since: now });
    }

    fn now(&self, now: Instant) -> (f32, f32) {
        self.way.map_or((self.at, 0.), |way| way.at(now))
    }

    fn settle(&mut self, now: Instant) {
        if let Some((to, how, since)) = self.next
            && now >= since
        {
            let (from, speed) = self.now(since);
            self.next = None;
            self.way = Some(Way { from, speed, to, how, since });
        }
        if let Some(way) = self.way
            && way.is_over(now)
        {
            self.way = None;
            self.at = way.to;
        }
    }

    pub fn value(&mut self, now: Instant) -> f32 {
        self.settle(now);
        self.now(now).0
    }

    /// How fast it goes, a second.
    pub fn speed(&mut self, now: Instant) -> f32 {
        self.settle(now);
        self.now(now).1
    }

    /// Whether it still moves, or will: another frame is needed.
    pub fn moves(&self) -> bool {
        self.way.is_some() || self.next.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: f32 = 1. / 165.;

    fn later(since: Instant, seconds: f32) -> Instant {
        since + Duration::from_secs_f32(seconds)
    }

    #[test]
    fn a_value_arrives_and_stops() {
        for how in [How::POP, How::GROW, How::WORD_OUT, How::AWAY] {
            let start = Instant::now();
            let mut value = Value::new(0.);
            value.go(100., how, start);
            assert!(value.moves());
            assert!(value.value(later(start, 0.05)) > 0.);
            assert!((value.value(later(start, 3.)) - 100.).abs() < f32::EPSILON, "{how:?}");
            assert!(!value.moves(), "{how:?}");
        }
    }

    #[test]
    fn it_never_jumps_even_turned_on_its_way() {
        let start = Instant::now();
        let mut value = Value::new(0.);
        value.go(100., How::POP, start);
        let (mut was, mut speed) = (0f32, 0f32);
        for frame in 1..400u16 {
            let now = later(start, f32::from(frame) * FRAME);
            match frame {
                20 => value.go(-40., How::CARD, now),
                37 => value.push(900., How::POP, now),
                60 => value.go_after(APART, 10., How::WORD_MOVE, now),
                _ => {}
            }
            let at = value.value(now);
            // No further than its speed takes it, before or after.
            let most = speed.max(value.speed(now).abs()) * FRAME * 1.5 + 0.5;
            assert!((at - was).abs() <= most + 900. * FRAME, "frame {frame}: {was} to {at}");
            (was, speed) = (at, value.speed(now).abs());
        }
        assert!((was - 10.).abs() < 0.01);
    }

    #[test]
    fn the_way_is_the_same_at_any_number_of_frames() {
        let start = Instant::now();
        let mut often = Value::new(0.);
        let mut once = Value::new(0.);
        often.go(1., How::POP, start);
        once.go(1., How::POP, start);
        for frame in 0..30u16 {
            often.value(later(start, f32::from(frame) * 0.01));
        }
        let end = later(start, 0.3);
        assert!((often.value(end) - once.value(end)).abs() < 1e-4);
    }
}
