//! Whether something changed on the screen, and whether it is still again.
//!
//! What is large is told from a few of the pixels, as it always was. What is
//! small, a word that was typed or a box that was ticked, is told square by
//! square, and only in the window in front: the clock is elsewhere. A caret
//! that blinks is no change, nor what never stops moving.

use crate::{
    given::Print,
    machine::{Area, Pixels},
};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

/// One pixel in this many, each way, tells a large change.
const SPARSE: usize = 8;
/// The share of them that differ in two pictures of the same thing.
const STILL: f32 = 0.0006;
/// The widest caret, in pixels.
pub const CARET: i32 = 4;
/// The caret of a terminal is as wide as a letter.
pub const BLOCK: i32 = 14;
/// What a square gets each time it isn't as it was a moment before, up to
/// the most, and loses each time it is: one that has the least never stops.
const STIRS: u8 = 2;
const MOST: u8 = 6;
const RESTLESS: u8 = 3;

/// What is kept of a picture of the screen, to tell a change from it.
#[derive(Clone, Debug)]
pub struct Trace {
    pub print: Arc<Print>,
    sample: Arc<[u8]>,
}

impl Trace {
    pub fn of(area: Area, pixels: &Pixels) -> Self {
        let line = (pixels.width as usize * 4).max(1);
        let mut sample = Vec::with_capacity(pixels.bytes.len() / (SPARSE * SPARSE));
        for row in pixels.bytes.chunks_exact(line).step_by(SPARSE) {
            for pixel in row.as_chunks::<4>().0.iter().step_by(SPARSE) {
                sample.extend_from_slice(&pixel[..3]);
            }
        }
        Self {
            print: Arc::new(Print::of(area, pixels)),
            sample: sample.into(),
        }
    }

    /// Whether much of it isn't as in `other`.
    pub fn differs(&self, other: &Self) -> bool {
        let (one, other) = (&self.sample, &other.sample);
        if one.len() != other.len() || one.is_empty() {
            return true;
        }
        let differing = one
            .as_chunks::<3>()
            .0
            .iter()
            .zip(other.as_chunks::<3>().0)
            .filter(|(a, b)| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > 12))
            .count();
        differing as f32 / (one.len() / 3) as f32 > STILL
    }
}

/// How much changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Large,
    /// In this part only.
    Small(Area),
}

/// Pictures taken one after the other, until what is expected has come.
pub struct Watching {
    /// What there was before.
    before: Trace,
    last: Trace,
    /// Where something small counts.
    within: Area,
    caret: i32,
    /// How restless each square is, and when it last moved.
    stirs: Vec<(u8, Instant)>,
    /// Since when nothing at all does.
    dead: Instant,
    /// Whether the last two were the same, but for what is small.
    steady: bool,
}

impl Watching {
    pub fn new(before: Trace, now: Trace, within: Area, caret: i32) -> Self {
        let when = Instant::now();
        Self {
            stirs: vec![(0, when); now.print.squares()],
            before,
            last: now,
            within,
            caret,
            dead: when,
            steady: false,
        }
    }

    /// Takes in the next picture.
    pub fn sees(&mut self, now: Trace) {
        let when = Instant::now();
        self.steady = !now.differs(&self.last);
        let others = now.print.others(&self.last.print);
        self.stirs.resize(others.len(), (0, when));
        for ((stirs, moved), other) in self.stirs.iter_mut().zip(others) {
            if other {
                (*stirs, *moved) = ((*stirs + STIRS).min(MOST), when);
            } else {
                *stirs = stirs.saturating_sub(1);
            }
        }
        if now.print.change(&self.last.print, self.within, self.caret, |_| true).is_some() {
            self.dead = when;
        }
        self.last = now;
    }

    /// What isn't as it was before.
    pub fn change(&self) -> Option<Change> {
        if self.last.differs(&self.before) {
            return Some(Change::Large);
        }
        let calm = |square: usize| self.is_calm(square);
        let print = &self.last.print;
        print.change(&self.before.print, self.within, self.caret, calm).map(Change::Small)
    }

    fn is_calm(&self, square: usize) -> bool {
        self.stirs.get(square).is_none_or(|(stirs, _)| *stirs < RESTLESS)
    }

    /// Whether the last two were the same, but for what is small.
    pub fn is_steady(&self) -> bool {
        self.steady
    }

    /// How long nothing has moved for, but what never stops.
    pub fn still(&self) -> Duration {
        let print = &self.last.print;
        let moved = self.stirs.iter().enumerate().filter(|(square, _)| {
            self.is_calm(*square) && print.square(*square).within(self.within).is_some()
        });
        // The clock is read once: there are thousands of squares.
        moved.map(|(_, (_, moved))| *moved).max().map(|moved| moved.elapsed()).unwrap_or_default()
    }

    /// How long nothing at all has moved for: what turns while a page loads
    /// says that it isn't there yet.
    pub fn dead(&self) -> Duration {
        self.dead.elapsed()
    }

    /// Whether next to nothing is shown in the window, under its title and its
    /// bars: what it opens is still to come.
    pub fn is_blank(&self) -> bool {
        /// How high the bars at the top of a window are, at most, in pixels.
        const BARS: i32 = 160;
        /// The least of it that a page, however bare, fills.
        const FILLED: f32 = 0.01;
        let window = self.within;
        let bars = BARS.min(window.height / 4);
        let under = Area { y: window.y + bars, height: window.height - bars, ..window };
        self.last.print.filled(under) < FILLED
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Area = Area { x: 0, y: 0, width: 1920, height: 1080 };
    const WINDOW: Area = Area { x: 100, y: 100, width: 1200, height: 800 };

    /// The screen with these on it.
    fn with(blots: &[Area]) -> Trace {
        let mut bytes = vec![255; 1920 * 1080 * 4];
        for blot in blots {
            for y in blot.y..blot.y + blot.height {
                for x in blot.x..blot.x + blot.width {
                    if (x + 2 * y) % 3 == 0 {
                        bytes[(y * SCREEN.width + x) as usize * 4 + 1] = 0;
                    }
                }
            }
        }
        Trace::of(SCREEN, &Pixels { width: 1920, height: 1080, bytes })
    }

    fn at(x: i32, y: i32, width: i32, height: i32) -> Area {
        Area { x, y, width, height }
    }

    fn change(blots: &[Area]) -> Option<Change> {
        let blank = with(&[]);
        let mut watching = Watching::new(blank.clone(), blank, WINDOW, CARET);
        watching.sees(with(blots));
        watching.change()
    }

    #[test]
    fn a_word_or_a_tick_is_a_change_and_a_caret_or_the_clock_isn_t() {
        for small in [at(400, 300, 36, 11), at(400, 300, 18, 18), at(407, 309, 40, 20)] {
            let Some(Change::Small(area)) = change(&[small]) else { panic!("{small:?}") };
            assert!(area.within(small) == Some(small), "{area:?} for {small:?}");
        }
        assert_eq!(change(&[at(200, 200, 240, 300)]), Some(Change::Large));
        assert_eq!(change(&[at(400, 300, 2, 30)]), None);
        // The clock, under the window.
        assert_eq!(change(&[at(1800, 1050, 60, 20)]), None);
        // A caret, and a word further.
        assert!(change(&[at(400, 300, 2, 30), at(600, 300, 36, 11)]).is_some());
    }

    #[test]
    fn what_never_stops_is_no_change_and_isn_t_waited_for() {
        let blank = with(&[]);
        let mut watching = Watching::new(blank.clone(), blank, WINDOW, CARET);
        // What turns, and is another each time.
        let turns = |turn: i32| at(706, 500, 5 + 4 * (turn % 3), 10);
        for turn in 0..4 {
            watching.sees(with(&[turns(turn)]));
        }
        assert_eq!(watching.change(), None);
        std::thread::sleep(Duration::from_millis(30));
        // By more than a caret is wide.
        watching.sees(with(&[turns(5)]));
        let dead = watching.dead();
        assert!(watching.still() >= Duration::from_millis(30) + dead);
        // Beside it, what was expected.
        watching.sees(with(&[turns(6), at(300, 300, 18, 18)]));
        assert!(matches!(watching.change(), Some(Change::Small(_))));
    }

    #[test]
    fn a_page_with_nothing_on_it_yet_is_blank() {
        let is_blank = |blots: &[Area]| {
            let now = with(blots);
            Watching::new(now.clone(), now, WINDOW, CARET).is_blank()
        };
        let bars = at(120, 110, 1100, 80);
        assert!(is_blank(&[bars]));
        // A word that says it loads.
        assert!(is_blank(&[bars, at(650, 500, 60, 14)]));
        assert!(!is_blank(&[bars, at(500, 350, 280, 92), at(400, 480, 600, 44)]));
    }
}
