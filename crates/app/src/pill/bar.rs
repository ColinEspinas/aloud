//! The bar's shape: as wide as what it holds, it becomes a card and folds
//! back, and steps aside from what a question is about. Everything it does
//! is a value on its way: it is never of another size from one frame to the
//! next.

use crate::motion::{How, Value};
use std::time::{Duration, Instant};

/// How high it is around its line, and the ball in it.
pub const HIGH: f32 = 36.;
pub const BALL: f32 = 28.;
const IN: f32 = 4.;
/// The ball in a card.
const IN_CARD: (f32, f32) = (10., 8.);
/// How far the words are from the ball, and the most room they take.
pub const TO_WORDS: f32 = 42.;
pub const MOST: f32 = 380.;
/// The mark beside the ball, with the room after it.
pub const MARK: f32 = 16.;
const AFTER_MARK: f32 = 8.;
/// A card, and its corners.
pub const CARD: f32 = 356.;
const CORNER: f32 = 14.;
/// The room it leaves beside what a question is about.
const BESIDE: f32 = 24.;

/// What it holds, in points.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Holds {
    /// The ball is in it, or about to be.
    pub ball: bool,
    pub words: f32,
    /// The words come one by one.
    pub leads: bool,
    pub since: f32,
    pub mark: bool,
    /// The buttons, and whether the first has a surface of its own.
    pub ends: f32,
    pub apart: bool,
    pub card: Option<f32>,
    /// The field to write in, as high as it says: the ball stays where it is.
    pub field: Option<f32>,
    /// Where what a question is about is, in the window: its left, its
    /// right and its top.
    pub about: Option<(f32, f32, f32)>,
}

/// Where it is in its window: how wide that is, how far down the bar is, and
/// the room kept at the sides.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Room {
    pub wide: f32,
    pub top: f32,
    pub around: f32,
    /// On which side it is, from 0 on the left to 1.
    pub side: f32,
}

/// As it is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Shape {
    pub left: f32,
    pub top: f32,
    pub wide: f32,
    pub high: f32,
    pub radius: f32,
    pub opacity: f32,
    /// How much of its line is there, and how far its words are from its
    /// left.
    pub line: f32,
    pub words: f32,
    /// How far a long text went to the left, for its end to be seen.
    pub gone: f32,
    /// The mark: its middle in the window, how large and how much of it is
    /// there.
    pub mark: ((f32, f32), f32, f32),
    /// The ball: its middle in the window, and how wide it is.
    pub ball: (f32, f32, f32),
}

#[derive(Clone)]
pub struct Bar {
    wide: Value,
    high: Value,
    radius: Value,
    aside: Value,
    down: Value,
    grown: Value,
    shown: Value,
    line: Value,
    ball: [Value; 2],
    gone: Value,
    marked: Value,
    mark: Value,
    mark_at: Value,
    here: bool,
    still: bool,
}

impl Default for Bar {
    fn default() -> Self {
        Self {
            wide: Value::new(HIGH),
            high: Value::new(HIGH),
            radius: Value::new(HIGH / 2.),
            aside: Value::new(0.),
            down: Value::new(-30.),
            grown: Value::new(0.7),
            shown: Value::new(0.),
            line: Value::new(1.),
            ball: [Value::new(IN); 2],
            gone: Value::new(0.),
            marked: Value::new(0.),
            mark: Value::new(0.6),
            mark_at: Value::new(0.),
            here: false,
            still: false,
        }
    }
}

/// How wide it is around its line.
fn around(holds: &Holds) -> f32 {
    let words = holds.words.min(MOST);
    let ends = holds.ends > 0.;
    let mut wide = if holds.ball { HIGH } else { 2. * IN };
    if holds.mark {
        wide += match (holds.ball, words > 0.) {
            (true, true) => TO_WORDS - HIGH + MARK,
            (true, false) => TO_WORDS - HIGH + MARK + AFTER_MARK,
            _ => BALL,
        };
    }
    if words > 0. {
        wide += 6. + words + if ends || holds.since > 0. { 0. } else { 10. };
    }
    if holds.since > 0. {
        wide += 10. + holds.since + if ends { 0. } else { 8. };
    }
    if ends {
        wide += holds.ends
            + match (words > 0., holds.ball, holds.apart) {
                (true, _, true) => 16.,
                (true, ..) => 8.,
                (false, true, _) => 2.,
                _ => 0.,
            };
    }
    wide.max(HIGH)
}

impl Room {
    fn left(&self, wide: f32) -> f32 {
        self.around + (self.wide - 2. * self.around - wide) * self.side
    }

    /// How far it steps aside for a card of that size to leave what it is
    /// about in sight.
    fn aside(&self, wide: f32, high: f32, about: Option<(f32, f32, f32)>) -> f32 {
        let rests = self.left(wide);
        let Some((left, right, top)) = about else {
            return 0.;
        };
        let clear =
            top >= self.top + high + 16. || right <= rests - 20. || left >= rests + wide + 20.;
        if clear {
            return 0.;
        }
        let before = left - BESIDE - wide;
        let after = right + BESIDE;
        let fits_before = before >= self.around;
        let fits_after = after + wide <= self.wide - self.around;
        let is_after = (left + right) / 2. < rests + wide / 2.;
        // On the side it is the least in the way of; nowhere when what it is
        // about takes all the room.
        match (fits_before, fits_after) {
            (true, true) if is_after => after - rests,
            (true, _) => before - rests,
            (false, true) => after - rests,
            (false, false) => 0.,
        }
    }
}

impl Bar {
    pub fn keeps_still(&mut self, still: bool) {
        self.still = still;
    }

    /// It is called, or put away.
    pub fn is_here(&mut self, here: bool, now: Instant) {
        if self.here == here {
            return;
        }
        self.here = here;
        let still = self.still;
        let go = |value: &mut Value, to: f32, how: How| {
            if still {
                value.set(0.);
            } else {
                value.go(to, how, now);
            }
        };
        if here {
            go(&mut self.down, 0., How::POP);
            self.grown.go(1., How::POP, now);
            self.shown.go(1., How::SHOW, now);
        } else {
            go(&mut self.down, -22., How::LEAVE);
            self.grown.go(0.8, How::LEAVE, now);
            self.shown.go(0., How::LEAVE, now);
        }
        if still {
            self.grown.set(1.);
        }
    }

    /// Whether some of it can still be seen.
    pub fn is_seen(&mut self, now: Instant) -> bool {
        self.here || self.shown.value(now) > 0.01
    }

    /// Goes for what it holds now.
    pub fn holds(&mut self, holds: &Holds, room: &Room, now: Instant) {
        let still = self.still;
        let go = |value: &mut Value, wait: u64, to: f32, how: How| {
            if still {
                value.set(to);
            } else {
                value.go_after(Duration::from_millis(wait), to, how, now);
            }
        };
        let (wide, high, radius) = match (holds.card, holds.field) {
            (Some(high), _) => (CARD, high.max(HIGH), CORNER),
            (_, Some(high)) => (CARD, high.max(HIGH), HIGH / 2.),
            _ => (around(holds), HIGH, HIGH / 2.),
        };
        let opens = high > self.high.target() + 0.5;
        let folds = high < self.high.target() - 0.5;
        let is_card = holds.card.is_some();
        // It gathers itself before it opens: a push the other way.
        let gathers = opens && is_card && !still && self.high.target() <= HIGH;
        let widens = match wide > self.wide.target() {
            _ if opens => How::CARD,
            _ if folds => How::FOLD,
            true if holds.leads => How::LEAD,
            true => How::GROW,
            false => How::SHRINK,
        };
        // What a card held has faded before its edges are on it.
        let empties = if folds && self.radius.target() < HIGH / 2. {
            40
        } else {
            0
        };
        go(&mut self.wide, empties, wide, widens);
        go(
            &mut self.high,
            if gathers { 30 } else { empties },
            high,
            if opens { How::CARD } else { How::FOLD },
        );
        if gathers {
            self.wide.push(-260., How::CARD, now);
        }
        let card = if is_card { How::CARD } else { How::FOLD };
        go(&mut self.radius, if folds { 40 } else { 0 }, radius, card);
        go(
            &mut self.aside,
            0,
            if is_card {
                room.aside(wide, high, holds.about)
            } else {
                0.
            },
            card,
        );
        let (x, y) = if is_card { IN_CARD } else { (IN, IN) };
        go(&mut self.ball[0], 0, x, card);
        go(&mut self.ball[1], 0, y, card);
        let (line, wait, how) = if is_card || holds.field.is_some() {
            (0., 0, How::HIDE)
        } else {
            (1., 90, How::SHOW)
        };
        self.line
            .go_after(Duration::from_millis(wait), line, how, now);
        go(
            &mut self.gone,
            0,
            (holds.words - MOST).max(0.),
            How::WORD_MOVE,
        );

        let marked = if holds.mark { 1. } else { 0. };
        // It comes where it is to be, and goes from where it is.
        if holds.mark {
            let at = if holds.ball {
                TO_WORDS
            } else {
                (HIGH - MARK) / 2.
            };
            if self.marked.value(now) < 0.05 {
                self.mark_at.set(at);
            } else {
                go(&mut self.mark_at, 0, at, How::GROW);
            }
        }
        self.marked
            .go(marked, if holds.mark { How::SHOW } else { How::HIDE }, now);
        if still {
            self.mark.set(1.);
        } else if holds.mark {
            self.mark.go(1., How::POP, now);
        } else {
            self.mark.go(0.6, How::HIDE, now);
        }
    }

    /// How high it is now.
    pub fn high(&mut self, now: Instant) -> f32 {
        self.high.value(now)
    }

    /// How much of its line is there.
    pub fn line(&mut self, now: Instant) -> f32 {
        self.line.value(now) * self.shown.value(now)
    }

    pub fn moves(&self) -> bool {
        [
            &self.wide,
            &self.high,
            &self.radius,
            &self.aside,
            &self.down,
            &self.grown,
            &self.shown,
            &self.line,
            &self.ball[0],
            &self.ball[1],
            &self.gone,
            &self.marked,
            &self.mark,
            &self.mark_at,
        ]
        .into_iter()
        .any(Value::moves)
    }

    pub fn shape(&mut self, room: &Room, now: Instant) -> Shape {
        let (wide, high) = (
            self.wide.value(now).max(HIGH * 0.8),
            self.high.value(now).max(HIGH * 0.8),
        );
        let (grown, shown) = (self.grown.value(now), self.shown.value(now));
        let left = room.left(wide) + self.aside.value(now);
        let top = room.top + self.down.value(now);
        let middle = (left + wide / 2., top + high / 2.);
        let within = |at: f32, long: f32| (at + BALL / 2. - long / 2.) * grown;
        let (x, y) = (self.ball[0].value(now), self.ball[1].value(now));
        let marked = self.marked.value(now);
        let mark_at = self.mark_at.value(now);
        Shape {
            left: middle.0 - wide * grown / 2.,
            top: middle.1 - high * grown / 2.,
            wide: wide * grown,
            high: high * grown,
            radius: self.radius.value(now).min(high / 2.) * grown,
            opacity: shown,
            line: self.line.value(now),
            words: TO_WORDS
                + if mark_at > HIGH {
                    (MARK + 6.) * marked
                } else {
                    0.
                },
            gone: self.gone.value(now),
            mark: (
                (
                    middle.0 + (mark_at + (MARK - wide) / 2.) * grown,
                    middle.1 + (HIGH - high) / 2. * grown,
                ),
                self.mark.value(now) * grown,
                marked,
            ),
            ball: (
                middle.0 + within(x, wide),
                middle.1 + within(y, high),
                BALL * grown * (shown * 1.6).min(1.),
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOM: Room = Room {
        wide: 1000.,
        top: 24.,
        around: 24.,
        side: 0.5,
    };

    fn later(since: Instant, millis: f32) -> Instant {
        since + Duration::from_secs_f32(millis / 1000.)
    }

    fn bar(now: Instant) -> Bar {
        let mut bar = Bar::default();
        bar.is_here(true, now);
        bar
    }

    #[test]
    fn it_is_as_wide_as_what_it_holds() {
        let ball = Holds {
            ball: true,
            ..Holds::default()
        };
        assert_eq!(around(&ball), HIGH);
        // As in the mockup: words alone, then with stop, then stop alone.
        assert_eq!(
            around(&Holds {
                words: 100.,
                ..ball
            }),
            152.
        );
        assert_eq!(
            around(&Holds {
                words: 100.,
                ends: 28.,
                ..ball
            }),
            178.
        );
        assert_eq!(
            around(&Holds {
                ends: 28.,
                ..Holds::default()
            }),
            HIGH
        );
        // A text without end takes no more than the most.
        assert_eq!(
            around(&Holds {
                words: 900.,
                ..ball
            }),
            52. + MOST
        );
    }

    #[test]
    fn nothing_jumps_whatever_it_is_given() {
        let mut dice = 7u32;
        let mut roll = |sides: u32| {
            dice ^= dice << 13;
            dice ^= dice >> 17;
            dice ^= dice << 5;
            dice % sides
        };
        for frame in [1000. / 165., 1000. / 60., 0.] {
            let start = Instant::now();
            let mut bar = bar(start);
            let mut holds = Holds {
                ball: true,
                ..Holds::default()
            };
            let mut time = 400.;
            bar.holds(&holds, &ROOM, later(start, time));
            let mut was = bar.shape(&ROOM, later(start, time));
            for _ in 0..4000 {
                let gone = if frame > 0. {
                    frame
                } else {
                    1. + roll(24) as f32
                };
                time += gone;
                let now = later(start, time);
                if roll(20) == 0 {
                    holds = Holds {
                        ball: roll(4) > 0,
                        words: (roll(5) * roll(120)) as f32,
                        leads: roll(2) == 0,
                        since: (roll(2) * 26) as f32,
                        mark: roll(4) == 0,
                        ends: (roll(3) * 40) as f32,
                        apart: roll(5) == 0,
                        card: (roll(3) == 0).then(|| 80. + roll(300) as f32),
                        field: (roll(9) == 0).then_some(54.),
                        about: (roll(2) == 0).then(|| {
                            let left = roll(900) as f32;
                            (left, left + 80., 60. + roll(300) as f32)
                        }),
                    };
                }
                bar.holds(&holds, &ROOM, now);
                let is = bar.shape(&ROOM, now);
                // The fastest it goes is some thousand points a second.
                let most = 7000. * gone / 1000. + 0.5;
                for (name, from, to) in [
                    ("wide", was.wide, is.wide),
                    ("high", was.high, is.high),
                    ("left", was.left, is.left),
                    ("ball", was.ball.0, is.ball.0),
                    ("down", was.ball.1, is.ball.1),
                    ("words", was.words, is.words),
                ] {
                    assert!(
                        (to - from).abs() <= most,
                        "{name}: {from} to {to} in {gone} ms"
                    );
                }
                was = is;
            }
        }
    }

    #[test]
    fn a_question_leaves_what_it_is_about_in_sight() {
        let of = |side: f32, about: (f32, f32, f32)| {
            let room = Room { side, ..ROOM };
            let left = room.left(CARD) + room.aside(CARD, 140., Some(about));
            (left, left + CARD)
        };
        // Right of the middle: the card goes to its left.
        assert_eq!(of(0.5, (520., 600., 80.)), (520. - 24. - CARD, 496.));
        assert_eq!(of(0.5, (400., 480., 80.)), (504., 504. + CARD));
        // Far under it, or beside it, it stays where it is.
        assert_eq!(of(0.5, (520., 600., 300.)).0, (1000. - CARD) / 2.);
        assert_eq!(of(0.5, (20., 90., 60.)).0, (1000. - CARD) / 2.);
        // It has only one way to go from a corner.
        assert_eq!(of(0., (250., 330., 80.)).0, 354.);
        assert_eq!(of(1., (700., 760., 80.)).1, 676.);
        // Nothing to do about what is as wide as the room.
        assert_eq!(of(0.5, (10., 990., 80.)).0, (1000. - CARD) / 2.);
    }

    #[test]
    fn with_no_motion_it_is_there_at_once() {
        let now = Instant::now();
        let mut bar = Bar::default();
        bar.keeps_still(true);
        bar.is_here(true, now);
        let holds = Holds {
            ball: true,
            card: Some(140.),
            ..Holds::default()
        };
        bar.holds(&holds, &ROOM, now);
        let shape = bar.shape(&ROOM, now);
        assert_eq!((shape.wide, shape.high, shape.top), (CARD, 140., 24.));
        // What only fades still does.
        assert!(shape.opacity < 0.1);
    }
}
