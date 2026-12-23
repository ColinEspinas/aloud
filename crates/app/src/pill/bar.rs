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
/// How far the words are from the ball, and the most room they take.
pub const TO_WORDS: f32 = 42.;
pub const MOST: f32 = 380.;
/// How wide the mark beside the ball is, an icon or the red dot of what is
/// written down, with the room after it.
pub const MARK: f32 = 16.;
pub const RED: f32 = 8.;
const AFTER_MARK: f32 = 8.;
/// A card, and its corners.
pub const CARD: f32 = 356.;
pub const CORNER: f32 = 14.;
/// The one card and what is asked, whose corners are those of the bar: they are
/// the bar, opened.
pub const ONE: f32 = 372.;
/// The room it leaves beside what a question is about, and over or under it.
const BESIDE: f32 = 24.;
const CLEAR: f32 = 16.;
/// How much larger on each side it is while it is held.
const LIFTED: f32 = 1.5;
/// From how far outside its place it comes, and how far it goes as it leaves.
const COMES: f32 = 30.;
const LEAVES: f32 = 22.;

/// What it holds, in points.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Holds {
    /// The ball is in it, or about to be.
    pub ball: bool,
    pub words: f32,
    /// The words come one by one.
    pub leads: bool,
    pub since: f32,
    /// How wide the mark is, or nothing.
    pub mark: f32,
    /// The buttons.
    pub ends: f32,
    pub card: Option<f32>,
    /// The one card or what is asked, as high as it says.
    pub one: Option<f32>,
    /// Where what a question is about is, in the window: its left, its top,
    /// its right and its bottom.
    pub about: Option<[f32; 4]>,
    /// It is in the user's hand: it stays as it is in it.
    pub held: bool,
}

/// Where it is in its window: how large that is, and the room kept around.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Room {
    pub wide: f32,
    pub tall: f32,
    pub around: f32,
    /// The point it is at, and which part of it is there, from 0, its left or
    /// its top, to 1: whatever size it takes, it grows from there.
    pub at: (f32, f32),
    pub part: (f32, f32),
    /// The way out of the screen: where it comes from.
    pub out: (f32, f32),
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
    /// How far it is lifted, from 0 to 1.
    pub lift: f32,
}

#[derive(Clone)]
pub struct Bar {
    wide: Value,
    high: Value,
    radius: Value,
    aside: Value,
    away: Value,
    grown: Value,
    /// It is held, and how much larger it still is than it is to be: it came
    /// from a screen of another scale.
    lift: Value,
    zoom: Value,
    shown: Value,
    line: Value,
    gone: Value,
    marked: Value,
    mark: Value,
    mark_at: Value,
    mark_wide: f32,
    /// It is the one card: what it holds comes and goes in it.
    one: bool,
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
            away: Value::new(COMES),
            grown: Value::new(0.7),
            lift: Value::new(0.),
            zoom: Value::new(1.),
            shown: Value::new(0.),
            line: Value::new(1.),
            gone: Value::new(0.),
            marked: Value::new(0.),
            mark: Value::new(0.6),
            mark_at: Value::new(0.),
            mark_wide: MARK,
            one: false,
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
    if holds.mark > 0. {
        wide += match (holds.ball, words > 0.) {
            (true, true) => TO_WORDS - HIGH + holds.mark,
            (true, false) => TO_WORDS - HIGH + holds.mark + AFTER_MARK,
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
            + match (words > 0., holds.ball) {
                (true, _) => 8.,
                (false, true) => 2.,
                _ => 0.,
            };
    }
    wide.max(HIGH)
}

impl Room {
    /// Where it begins, as wide as that: it never leaves its window, even held
    /// by one end.
    pub fn left(&self, wide: f32) -> f32 {
        let most = self.wide - self.around - wide;
        (self.at.0 - self.part.0 * wide).min(most).max(self.around)
    }

    pub fn top(&self, high: f32) -> f32 {
        let most = self.tall - self.around - high;
        (self.at.1 - self.part.1 * high).min(most).max(self.around)
    }

    /// How far it steps aside for a card of that size to leave what it is
    /// about in sight.
    fn aside(&self, wide: f32, high: f32, about: Option<[f32; 4]>) -> f32 {
        let rests = self.left(wide);
        let Some([left, top, right, bottom]) = about else {
            return 0.;
        };
        let from = self.top(high);
        let clear = top >= from + high + CLEAR
            || bottom <= from - CLEAR
            || right <= rests - 20.
            || left >= rests + wide + 20.;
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
            go(&mut self.away, 0., How::POP);
            self.grown.go(1., How::POP, now);
            self.shown.go(1., How::SHOW, now);
        } else {
            go(&mut self.away, LEAVES, How::LEAVE);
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

    /// It is taken in hand, or let go of.
    pub fn is_lifted(&mut self, lifted: bool, now: Instant) {
        let to = if lifted { 1. } else { 0. };
        if self.still {
            self.lift.set(to);
        } else {
            self.lift.go(to, if lifted { How::GROW } else { How::LAND }, now);
        }
    }

    /// It is drawn for another screen from now on: what is on the screen was
    /// `larger` than it now is, and gets to its size on its way.
    pub fn was_larger(&mut self, larger: f32, now: Instant) {
        if self.still {
            return;
        }
        let zoom = self.zoom.value(now) * larger;
        self.zoom.set(zoom);
        self.zoom.go(1., How::LAND, now);
        // Letters are of one size or the other: they come back at the new
        // one.
        let line = self.line.target();
        self.line.set(0.);
        self.line.go_after(Duration::from_millis(60), line, How::SHOW, now);
    }

    /// Taken at `point` of its window: the room for it to be held by that part
    /// of it, and to stay where it is.
    pub fn is_taken(&mut self, point: (f32, f32), room: &Room, now: Instant) -> Room {
        let shape = self.shape(room, now);
        let out = LIFTED * shape.lift;
        let part = |at: f32, from: f32, long: f32| {
            ((at - from - out) / (long - 2. * out).max(1.)).clamp(0., 1.)
        };
        // It no longer steps aside from anything.
        let aside = self.aside.value(now);
        self.aside.set(aside);
        Room {
            at: (point.0 - aside, point.1),
            part: (
                part(point.0, shape.left, shape.wide),
                part(point.1, shape.top, shape.high),
            ),
            ..*room
        }
    }

    /// Goes for what it holds now, in the room it has where it rests.
    pub fn holds(&mut self, holds: &Holds, room: &Room, now: Instant) {
        let still = self.still;
        let go = |value: &mut Value, wait: u64, to: f32, how: How| {
            if still {
                value.set(to);
            } else {
                value.go_after(Duration::from_millis(wait), to, how, now);
            }
        };
        let (wide, high, radius) = match (holds.card, holds.one) {
            (Some(high), _) => (CARD, high.max(HIGH), CORNER),
            (_, Some(high)) => (ONE, high.max(HIGH), HIGH / 2.),
            _ => (around(holds), HIGH, HIGH / 2.),
        };
        let was_one = std::mem::replace(&mut self.one, holds.one.is_some());
        let opening = if self.one { How::OPEN } else { How::CARD };
        let opens = high > self.high.target() + 0.5;
        let folds = high < self.high.target() - 0.5;
        let is_card = holds.card.is_some();
        // It gathers itself before it opens: a push the other way.
        let gathers = opens && is_card && !still && self.high.target() <= HIGH;
        let widens = match wide > self.wide.target() {
            _ if opens => opening,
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
            match (was_one && self.one, opens) {
                (true, _) => How::ROOM,
                (_, true) => opening,
                _ => How::FOLD,
            },
        );
        if gathers {
            self.wide.push(-260., How::CARD, now);
        }
        let card = if is_card { How::CARD } else { How::FOLD };
        go(&mut self.radius, if folds { 40 } else { 0 }, radius, card);
        if !holds.held {
            let aside = if is_card || self.one { room.aside(wide, high, holds.about) } else { 0. };
            go(&mut self.aside, 0, aside, card);
        }
        let (line, wait, how) = if is_card || self.one {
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

        let has_mark = holds.mark > 0.;
        let marked = if has_mark { 1. } else { 0. };
        // It comes where it is to be, and goes from where it is.
        if has_mark {
            self.mark_wide = holds.mark;
            let at = if holds.ball {
                TO_WORDS
            } else {
                (HIGH - holds.mark) / 2.
            };
            if self.marked.value(now) < 0.05 {
                self.mark_at.set(at);
            } else {
                go(&mut self.mark_at, 0, at, How::GROW);
            }
        }
        self.marked
            .go(marked, if has_mark { How::SHOW } else { How::HIDE }, now);
        if still {
            self.mark.set(1.);
        } else if has_mark {
            self.mark.go(1., How::POP, now);
        } else {
            self.mark.go(0.6, How::HIDE, now);
        }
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
            &self.away,
            &self.grown,
            &self.lift,
            &self.zoom,
            &self.shown,
            &self.line,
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
        let (aside, away) = (self.aside.value(now), self.away.value(now));
        let left = room.left(wide) + aside + room.out.0 * away;
        let top = room.top(high) + room.out.1 * away;
        let middle = (left + wide / 2., top + high / 2.);
        let within = |at: f32, long: f32| (at + BALL / 2. - long / 2.) * grown;
        let marked = self.marked.value(now);
        let mark_at = self.mark_at.value(now);
        let shape = Shape {
            left: middle.0 - wide * grown / 2.,
            top: middle.1 - high * grown / 2.,
            wide: wide * grown,
            high: high * grown,
            radius: self.radius.value(now).min(high / 2.) * grown,
            opacity: shown,
            lift: 0.,
            line: self.line.value(now),
            words: TO_WORDS
                + if mark_at > HIGH {
                    (self.mark_wide + 6.) * marked
                } else {
                    0.
                },
            gone: self.gone.value(now),
            mark: (
                (
                    middle.0 + (mark_at + (self.mark_wide - wide) / 2.) * grown,
                    middle.1 + (HIGH - high) / 2. * grown,
                ),
                self.mark.value(now) * grown,
                marked,
            ),
            ball: (
                middle.0 + within(IN, wide),
                middle.1 + within(IN, high),
                BALL * grown * (shown * 1.6).min(1.),
            ),
        };
        let zoom = self.zoom.value(now);
        let shape = shape.zoomed(zoom, (room.at.0 + aside, room.at.1));
        shape.lifted(self.lift.value(now))
    }
}

impl Shape {
    /// As much larger as that around `point`, which stays where it is.
    fn zoomed(self, by: f32, point: (f32, f32)) -> Self {
        if by == 1. {
            return self;
        }
        let x = |at: f32| point.0 + (at - point.0) * by;
        let y = |at: f32| point.1 + (at - point.1) * by;
        let ((mark_x, mark_y), mark, marked) = self.mark;
        Self {
            left: x(self.left),
            top: y(self.top),
            wide: self.wide * by,
            high: self.high * by,
            radius: self.radius * by,
            words: self.words * by,
            mark: ((x(mark_x), y(mark_y)), mark * by, marked),
            ball: (x(self.ball.0), y(self.ball.1), self.ball.2 * by),
            ..self
        }
    }

    /// A little larger all around, what it holds being as it was.
    fn lifted(self, lift: f32) -> Self {
        let out = LIFTED * lift;
        Self {
            left: self.left - out,
            top: self.top - out,
            wide: self.wide + 2. * out,
            high: self.high + 2. * out,
            radius: self.radius + out,
            lift,
            ..self
        }
    }

    /// Where what it holds begins, which doesn't grow with it: from its left
    /// and its top, to its right.
    pub fn inside(&self) -> (f32, f32, f32) {
        let out = LIFTED * self.lift;
        (self.left + out, self.top + out, self.left + self.wide - out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOM: Room = Room {
        wide: 1000.,
        tall: 620.,
        around: 24.,
        at: (500., 24.),
        part: (0.5, 0.),
        out: (0., -1.),
    };

    /// The same, at another place of its window.
    fn room(part: (f32, f32)) -> Room {
        Room { at: (24. + 952. * part.0, 24. + 572. * part.1), part, ..ROOM }
    }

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
        // As on the boards: words alone, then with stop, then stop alone.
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
                        mark: [0., 0., MARK, RED][roll(4) as usize],
                        ends: (roll(3) * 40) as f32,
                        card: (roll(3) == 0).then(|| 80. + roll(300) as f32),
                        one: (roll(4) == 0).then(|| 80. + roll(300) as f32),
                        about: (roll(2) == 0).then(|| {
                            let (left, top) = (roll(900) as f32, 60. + roll(300) as f32);
                            [left, top, left + 80., top + 30.]
                        }),
                        held: roll(6) == 0,
                    };
                    bar.is_lifted(holds.held, now);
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
        let at = |part: (f32, f32), (left, right, top): (f32, f32, f32)| {
            let room = room(part);
            let left = room.left(ONE) + room.aside(ONE, 140., Some([left, top, right, top + 30.]));
            (left, left + ONE)
        };
        let of = |side: f32, about| at((side, 0.), about);
        // Right of the middle: the card goes to its left.
        assert_eq!(of(0.5, (520., 600., 80.)), (520. - 24. - ONE, 496.));
        assert_eq!(of(0.5, (400., 480., 80.)), (504., 504. + ONE));
        // Far under it, or beside it, it stays where it is.
        assert_eq!(of(0.5, (520., 600., 300.)).0, (1000. - ONE) / 2.);
        assert_eq!(of(0.5, (20., 90., 60.)).0, (1000. - ONE) / 2.);
        // It has only one way to go from a corner.
        assert_eq!(of(0., (250., 330., 80.)).0, 354.);
        assert_eq!(of(1., (700., 760., 80.)).1, 676.);
        // Nothing to do about what is as wide as the room.
        assert_eq!(of(0.5, (10., 990., 80.)).0, (1000. - ONE) / 2.);
        // At the bottom, it is what is over it that is out of its way.
        assert_eq!(at((0.5, 1.), (520., 600., 300.)).0, (1000. - ONE) / 2.);
        assert_eq!(at((0.5, 1.), (520., 600., 480.)), (520. - 24. - ONE, 496.));
        assert_eq!(at((0., 0.5), (250., 330., 300.)).0, 354.);
    }

    #[test]
    fn a_question_is_as_wide_whatever_there_is_to_read_and_its_line_stays() {
        let start = Instant::now();
        let mut bar = bar(start);
        let mut holds = Holds { ball: true, one: Some(HIGH), ..Holds::default() };
        bar.holds(&holds, &ROOM, start);
        let line = bar.shape(&ROOM, later(start, 1500.));
        assert_eq!((line.wide, line.high, line.radius), (ONE, HIGH, HIGH / 2.));
        holds.one = Some(220.);
        bar.holds(&holds, &ROOM, later(start, 1500.));
        for frame in 0..200u16 {
            let is = bar.shape(&ROOM, later(start, 1500. + f32::from(frame) * 6.));
            for (is, was) in [(is.left, line.left), (is.top, line.top), (is.wide, ONE), (is.ball.0, line.ball.0), (is.ball.1, line.ball.1)] {
                assert!((is - was).abs() < 0.01, "{frame}: {is} {was}");
            }
        }
        // It steps aside from what it is about, as the field doesn't.
        holds.about = Some([520., 80., 600., 110.]);
        bar.holds(&holds, &ROOM, later(start, 3000.));
        assert!((bar.shape(&ROOM, later(start, 4500.)).left - (520. - 24. - ONE)).abs() < 0.1);
    }

    #[test]
    fn it_grows_from_the_edge_it_is_on() {
        let now = Instant::now();
        for part in [(0., 0.), (0.5, 0.), (1., 0.5), (0., 0.5), (0.5, 1.), (1., 1.)] {
            let room = room(part);
            let mut bar = bar(now);
            let mut holds = Holds { ball: true, ..Holds::default() };
            bar.holds(&holds, &room, now);
            let was = bar.shape(&room, later(now, 1500.));
            holds.card = Some(240.);
            bar.holds(&holds, &room, later(now, 1500.));
            // At each frame, and not only once it is there.
            for frame in 0..150u16 {
                let is = bar.shape(&room, later(now, 1500. + f32::from(frame) * 6.));
                let at = |from: f32, long: f32, part: f32| from + long * part;
                let x = (at(is.left, is.wide, part.0), at(was.left, was.wide, part.0));
                let y = (at(is.top, is.high, part.1), at(was.top, was.high, part.1));
                assert!((x.0 - x.1).abs() < 0.1 && (y.0 - y.1).abs() < 0.1, "{part:?}: {x:?} {y:?}");
            }
            let is = bar.shape(&room, later(now, 4000.));
            assert_eq!((is.wide, is.high), (CARD, 240.));
        }
    }

    #[test]
    fn the_one_card_is_the_bar_opened_and_the_ball_stays_in_its_place() {
        let start = Instant::now();
        let mut bar = bar(start);
        let mut holds = Holds { ball: true, words: 90., ..Holds::default() };
        bar.holds(&holds, &ROOM, start);
        let was = bar.shape(&ROOM, later(start, 1500.));
        holds = Holds { one: Some(300.), ..holds };
        bar.holds(&holds, &ROOM, later(start, 1500.));
        for frame in 0..200u16 {
            let is = bar.shape(&ROOM, later(start, 1500. + f32::from(frame) * 6.));
            assert_eq!(is.radius, was.radius);
            let ball = |shape: &Shape| (shape.ball.0 - shape.left, shape.ball.1 - shape.top);
            assert!((ball(&is).0 - ball(&was).0).abs() < 0.01 && (ball(&is).1 - ball(&was).1).abs() < 0.01);
        }
        let is = bar.shape(&ROOM, later(start, 4000.));
        assert_eq!((is.wide, is.high, is.line), (ONE, 300., 0.));
    }

    #[test]
    fn taken_by_any_part_of_it_nothing_moves() {
        let start = Instant::now();
        let mut bar = bar(start);
        let mut holds = Holds { ball: true, words: 90., ends: 120., ..Holds::default() };
        bar.holds(&holds, &ROOM, start);
        let now = later(start, 1500.);
        let was = bar.shape(&ROOM, now);
        for (x, y) in [(was.left + 5., 30.), (500., 40.), (was.left + was.wide - 3., 58.)] {
            let mut taken = bar.clone();
            let held = taken.is_taken((x, y), &ROOM, now);
            assert_eq!(held.at, (x, y));
            let is = taken.shape(&held, now);
            assert!((is.left - was.left).abs() < 0.01 && (is.top - was.top).abs() < 0.01);
            // Lifted, it grows all around, and the ball stays.
            taken.is_lifted(true, now);
            let up = taken.shape(&held, later(now, 900.));
            assert!((up.left - was.left + LIFTED).abs() < 0.01 && (up.wide - was.wide - 2. * LIFTED).abs() < 0.01);
            assert!((up.ball.0 - was.ball.0).abs() < 0.01 && up.inside().0 - was.left < 0.01);
        }
        // Taken while it steps aside, it stays there, and goes back to its
        // place once let go of.
        holds = Holds { one: Some(140.), about: Some([520., 80., 600., 110.]), ..holds };
        bar.holds(&holds, &ROOM, now);
        let now = later(now, 1500.);
        let was = bar.shape(&ROOM, now);
        assert!((was.left - 124.).abs() < 0.1);
        let held = bar.is_taken((200., 60.), &ROOM, now);
        holds = Holds { held: true, about: None, ..holds };
        bar.holds(&holds, &ROOM, now);
        for after in [0., 40., 400.] {
            assert!((bar.shape(&held, later(now, after)).left - was.left).abs() < 0.01);
        }
        holds.held = false;
        bar.holds(&holds, &ROOM, now);
        assert!((bar.shape(&ROOM, later(now, 1500.)).left - (1000. - ONE) / 2.).abs() < 0.1);
    }

    #[test]
    fn on_a_screen_of_another_scale_it_gets_to_its_size() {
        let start = Instant::now();
        let mut bar = bar(start);
        let holds = Holds { ball: true, ends: 160., ..Holds::default() };
        bar.holds(&holds, &ROOM, start);
        let now = later(start, 1500.);
        let was = bar.shape(&ROOM, now);
        let held = bar.is_taken((was.left + 40., 40.), &ROOM, now);
        bar.was_larger(1.25, now);
        let is = bar.shape(&held, now);
        assert!((is.wide - was.wide * 1.25).abs() < 0.01 && (is.ball.2 - BALL * 1.25).abs() < 0.01);
        // The point it is held by is where it was.
        assert!((is.left + 40. * 1.25 - (was.left + 40.)).abs() < 0.01);
        let after = bar.shape(&held, later(now, 1500.));
        assert_eq!((after.wide, after.line), (was.wide, 1.));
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
