//! What the agent was given of the screen, and still remembers: of the next
//! it is told only what changed. A picture weighs more than all that is said
//! around it, and most often the user speaks twice of the same screen.

use crate::{
    machine::{Area, Pixels},
    view::View,
};
use std::{fmt::Write as _, sync::Arc, time::Instant};

/// The side of the squares compared, in pixels of the screen.
const SQUARE: usize = 16;
/// What is left around what changed, for it to be known by what is near.
const AROUND: i32 = 64;
/// The least size of the picture of a part.
const LEAST: (i32, i32) = (336, 224);
/// A part larger than one in this many of the screen is no part.
const PART: i64 = 4;
/// How many parts are given before all of it is again: it is hard to put
/// together from many.
const MOST_PARTS: usize = 5;

/// The screen at a time, numbers for each of its squares, one for each of the
/// columns of pixels in it: another when any of its pixels is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Print {
    area: Area,
    across: usize,
    squares: Vec<[u32; SQUARE]>,
}

impl Print {
    pub fn of(area: Area, pixels: &Pixels) -> Self {
        let line = (pixels.width as usize * 4).max(1);
        let across = (pixels.width as usize).div_ceil(SQUARE).max(1);
        let mut squares = Vec::with_capacity(across * (pixels.height as usize).div_ceil(SQUARE));
        for rows in pixels.bytes.chunks(line * SQUARE) {
            let from = squares.len();
            squares.resize(from + across, [0_u32; SQUARE]);
            for row in rows.chunks(line) {
                for (square, part) in squares[from..].iter_mut().zip(row.chunks(SQUARE * 4)) {
                    for (column, pixel) in square.iter_mut().zip(part.as_chunks::<4>().0) {
                        // The fourth byte of a pixel says nothing.
                        let pixel = u32::from_le_bytes(*pixel) & 0x00ff_ffff;
                        *column = (column.rotate_left(5) ^ pixel).wrapping_mul(0x9e37_79b1);
                    }
                }
            }
        }
        Self {
            area,
            across,
            squares,
        }
    }

    pub fn area(&self) -> Area {
        self.area
    }

    /// How many squares it has.
    pub fn squares(&self) -> usize {
        self.squares.len()
    }

    /// Where the square `at` is.
    pub fn square(&self, at: usize) -> Area {
        let side = SQUARE as i32;
        Area {
            x: self.area.x + (at % self.across) as i32 * side,
            y: self.area.y + (at / self.across) as i32 * side,
            width: side,
            height: side,
        }
    }

    /// Whether each square isn't as in `before`: none is when they can't be
    /// compared.
    pub fn others(&self, before: &Self) -> Vec<bool> {
        let same = self.area == before.area && self.squares.len() == before.squares.len();
        let was = |at: usize| same.then(|| &before.squares[at]);
        self.squares.iter().enumerate().map(|(at, now)| Some(now) != was(at)).collect()
    }

    /// The part of `within` that isn't as in `before`, looking only at the
    /// squares `counts` keeps: `None` when it is no wider than `caret`.
    pub fn change(
        &self,
        before: &Self,
        within: Area,
        caret: i32,
        counts: impl Fn(usize) -> bool,
    ) -> Option<Area> {
        if self.area != before.area || self.squares.len() != before.squares.len() {
            return Some(within);
        }
        let (mut left, mut right, mut top, mut bottom) = (i32::MAX, i32::MIN, i32::MAX, i32::MIN);
        for (at, (now, was)) in self.squares.iter().zip(&before.squares).enumerate() {
            if now == was || !counts(at) {
                continue;
            }
            let square = self.square(at);
            if square.within(within).is_none() {
                continue;
            }
            let columns = now.iter().zip(was).enumerate().filter(|(_, (now, was))| now != was);
            for (column, _) in columns {
                left = left.min(square.x + column as i32);
                right = right.max(square.x + column as i32 + 1);
            }
            top = top.min(square.y);
            bottom = bottom.max(square.y + square.height);
        }
        (left < right && right - left > caret).then(|| Area {
            x: left,
            y: top,
            width: right - left,
            height: bottom - top,
        })
    }

    /// The share of `within` that isn't of a single color.
    pub fn filled(&self, within: Area) -> f32 {
        let (mut all, mut filled) = (0, 0);
        for (at, columns) in self.squares.iter().enumerate() {
            if self.square(at).within(within).is_some() {
                all += 1;
                filled += usize::from(columns.iter().any(|column| *column != columns[0]));
            }
        }
        filled as f32 / all.max(1) as f32
    }

    /// The part of the screen that isn't as in `before`: `None` when it is
    /// all the same. All of it when they can't be compared.
    fn changed(&self, before: &Self) -> Option<Area> {
        if self.area != before.area || self.squares.len() != before.squares.len() {
            return Some(self.area);
        }
        let (mut left, mut right, mut top, mut bottom) = (usize::MAX, 0, usize::MAX, 0);
        for (at, _) in self
            .squares
            .iter()
            .zip(&before.squares)
            .enumerate()
            .filter(|(_, (now, before))| now != before)
        {
            let (x, y) = (at % self.across, at / self.across);
            (left, right) = (left.min(x), right.max(x + 1));
            (top, bottom) = (top.min(y), bottom.max(y + 1));
        }
        let at = |squares: usize| (squares * SQUARE) as i32;
        (left != usize::MAX).then(|| Area {
            x: self.area.x + at(left),
            y: self.area.y + at(top),
            width: at(right - left),
            height: at(bottom - top),
        })
    }
}

/// What the picture given of a screen is of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum News {
    /// All of it, or what was asked for.
    #[default]
    All,
    /// This part: the rest is as in the picture before.
    Part(Area),
    /// It is as in the picture before, and none is given.
    None,
}

/// What the agent remembers of the screen.
#[derive(Clone, Debug, Default)]
pub struct Given {
    print: Option<Arc<Print>>,
    /// How many parts were given since all of it was.
    parts: usize,
    /// The window it was told the elements of, and how.
    window: Option<isize>,
    lines: Arc<Vec<(u32, String)>>,
    /// What it was told is written in it.
    words: Option<Arc<str>>,
}

impl Given {
    /// What to give it of the screen, which is as in `print` now.
    pub fn news(&self, print: &Print) -> News {
        let Some(before) = &self.print else {
            return News::All;
        };
        let Some(changed) = print.changed(before) else {
            return News::None;
        };
        let part = around(changed, print.area);
        let size = |area: Area| i64::from(area.width) * i64::from(area.height);
        if self.parts >= MOST_PARTS || size(part) * PART > size(print.area) {
            News::All
        } else {
            News::Part(part)
        }
    }

    /// What it remembers once it is given `view`. Its `print` is `None` when
    /// the picture is of what the agent asked to see closer: the rest may
    /// have changed, and it isn't shown that.
    pub fn with(&self, view: &View, print: Option<Arc<Print>>) -> Self {
        let (print, parts) = match (print, view.news) {
            (Some(print), News::All) => (Some(print), 0),
            (Some(print), News::Part(_)) => (Some(print), self.parts + 1),
            (Some(_), News::None) | (None, _) => (self.print.clone(), self.parts),
        };
        Self {
            print,
            parts,
            window: view.front.as_ref().map(|front| front.id),
            lines: Arc::new(view.lines()),
            words: view.words.clone(),
        }
    }

    /// It is given the whole picture next.
    pub fn unseen(&mut self) {
        self.print = None;
    }

    /// Whether it was told that `words` are what is written in `window`.
    pub fn has(&self, window: Option<isize>, words: Option<&Arc<str>>) -> bool {
        window.is_some() && window == self.window && words.is_some() && words == self.words.as_ref()
    }

    /// What it was told is in `window`.
    pub fn lines(&self, window: Option<isize>) -> Option<Arc<Vec<(u32, String)>>> {
        (window.is_some() && window == self.window && !self.lines.is_empty())
            .then(|| self.lines.clone())
    }
}

/// A view that was looked at, and what the agent remembers if it is given
/// it.
#[derive(Clone, Debug)]
pub struct Looked {
    pub taken: Instant,
    pub given: Given,
}

/// `part`, with what is around it, within `area`.
fn around(part: Area, area: Area) -> Area {
    let side = |from: i32, long: i32, least: i32, start: i32, all: i32| {
        let wide = (long + 2 * AROUND).max(least).min(all);
        let from = from + long / 2 - wide / 2;
        (from.clamp(start, start + all - wide), wide)
    };
    let (x, width) = side(part.x, part.width, LEAST.0, area.x, area.width);
    let (y, height) = side(part.y, part.height, LEAST.1, area.y, area.height);
    Area { x, y, width, height }
}

/// What is in the window, `now`, for an agent that was told what was
/// `before`: only what changed, unless that is most of it.
pub fn changes(now: &[(u32, String)], before: &[(u32, String)]) -> Option<String> {
    let mut told = String::new();
    let mut count = 0;
    for line in now.iter().filter(|line| !before.contains(line)) {
        count += 1;
        told.push_str(&line.1);
    }
    let gone: Vec<String> = before
        .iter()
        .filter(|(number, _)| !now.iter().any(|(own, _)| own == number))
        .map(|(number, _)| format!("#{number}"))
        .collect();
    if (count + gone.len()) * 2 > now.len() {
        return None;
    }
    if !gone.is_empty() {
        let _ = writeln!(told, "gone: {}", gone.join(" "));
    }
    Some(if told.is_empty() {
        "What is in it is as you were last told, with the same numbers.\n".into()
    } else {
        format!("What is in it is as you were last told, with the same numbers, but for:\n{told}")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Area = Area {
        x: -100,
        y: 0,
        width: 1920,
        height: 1080,
    };

    fn blank() -> Pixels {
        Pixels {
            width: 1920,
            height: 1080,
            bytes: vec![255; 1920 * 1080 * 4],
        }
    }

    fn dot(pixels: &mut Pixels, x: usize, y: usize) {
        pixels.bytes[(y * 1920 + x) * 4 + 1] = 0;
    }

    fn given(pixels: &Pixels) -> Given {
        Given {
            print: Some(Arc::new(Print::of(SCREEN, pixels))),
            ..Given::default()
        }
    }

    #[test]
    fn a_screen_seen_already_isn_t_given_again() {
        let before = given(&blank());
        assert_eq!(Given::default().news(&Print::of(SCREEN, &blank())), News::All);
        assert_eq!(before.news(&Print::of(SCREEN, &blank())), News::None);
        // What isn't seen isn't a change.
        let mut pixels = blank();
        pixels.bytes[3] = 0;
        assert_eq!(before.news(&Print::of(SCREEN, &pixels)), News::None);
        // Another screen is.
        let other = Area { x: 1820, ..SCREEN };
        assert_eq!(before.news(&Print::of(other, &blank())), News::All);
    }

    #[test]
    fn a_single_pixel_is_a_change_and_the_part_around_it_is_given() {
        let before = given(&blank());
        for (x, y) in [(0, 0), (1000, 500), (1919, 1079)] {
            let mut pixels = blank();
            dot(&mut pixels, x, y);
            let News::Part(part) = before.news(&Print::of(SCREEN, &pixels)) else {
                panic!("a part: {x},{y}");
            };
            assert_eq!((part.width, part.height), LEAST);
            let (x, y) = (SCREEN.x + x as i32, y as i32);
            assert!(part.x <= x && x < part.x + part.width && part.y <= y && y < part.y + part.height);
            assert_eq!(part.within(SCREEN), Some(part));
        }
        // What changed is far apart: all of it.
        let mut pixels = blank();
        dot(&mut pixels, 10, 10);
        dot(&mut pixels, 1900, 1070);
        assert_eq!(before.news(&Print::of(SCREEN, &pixels)), News::All);
    }

    #[test]
    fn it_is_told_only_what_changed_in_the_window() {
        let line = |number: u32, name: &str| (number, format!("#{number} button \"{name}\" @1,1\n"));
        let before: Vec<_> = (1..=8).map(|number| line(number, "One")).collect();
        let same = "What is in it is as you were last told, with the same numbers";
        assert_eq!(changes(&before, &before), Some(format!("{same}.\n")));
        let mut now = before.clone();
        now[2] = line(3, "Two");
        now.remove(5);
        now.push(line(9, "New"));
        assert_eq!(
            changes(&now, &before),
            Some(format!("{same}, but for:\n#3 button \"Two\" @1,1\n#9 button \"New\" @1,1\ngone: #6\n"))
        );
        // Most of it is another: all is told.
        let other: Vec<_> = (4..=12).map(|number| line(number, "Two")).collect();
        assert_eq!(changes(&other, &before), None);
    }
}
