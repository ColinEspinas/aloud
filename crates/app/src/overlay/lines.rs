//! The lines the agent draws, and where its words go beside them.
//!
//! Everything here is in points, from the corner of the screen drawn on.

use gpui::{Bounds, Pixels, Point, Size, point, px};
use std::f32::consts::TAU;

/// How far what surrounds something is from it.
const AWAY: f32 = 11.;
/// How far the words are from what they are about.
const BESIDE: f32 = 10.;
/// The length of an arrow, and its head: how far back its two sides go, and
/// how far apart.
const ARROW: f32 = 112.;
const HEAD: (f32, f32) = (10., 7.5);
/// How much of a corner of a free line is rounded.
const ROUND: f32 = 10.;

pub type Line = Vec<Point<Pixels>>;

pub fn far(from: Point<Pixels>, to: Point<Pixels>) -> f32 {
    f32::from(to.x - from.x).hypot(f32::from(to.y - from.y))
}

/// A line with how long it is up to each of its points, to be followed at an
/// even pace.
#[derive(Clone, Debug)]
pub struct Trace {
    line: Line,
    long: Vec<f32>,
}

impl Trace {
    pub fn new(line: Line) -> Self {
        let mut whole = 0.;
        let long = line
            .iter()
            .enumerate()
            .map(|(at, end)| {
                whole += at.checked_sub(1).map_or(0., |before| far(line[before], *end));
                whole
            })
            .collect();
        Self { line, long }
    }

    pub fn long(&self) -> f32 {
        self.long.last().copied().unwrap_or_default()
    }

    /// Its point at `share` of its length, and which one comes after it.
    fn step(&self, share: f32) -> (Point<Pixels>, usize) {
        let along = self.long() * share.clamp(0., 1.);
        let next = self.long.partition_point(|long| *long <= along);
        let (Some(last), Some(before)) = (self.line.last(), next.checked_sub(1)) else {
            return (self.line.first().copied().unwrap_or_default(), 0);
        };
        let Some(end) = self.line.get(next) else {
            return (*last, next);
        };
        let begin = self.line[before];
        let t = (along - self.long[before]) / (self.long[next] - self.long[before]);
        (begin + (*end - begin) * t, next)
    }

    pub fn at(&self, share: f32) -> Point<Pixels> {
        self.step(share).0
    }

    /// What is between two shares of its length.
    pub fn between(&self, from: f32, to: f32) -> Line {
        let ((begin, first), (end, last)) = (self.step(from), self.step(to.max(from)));
        let mut line = vec![begin];
        line.extend(self.line[first..last.max(first)].iter().filter(|at| **at != begin));
        if line.last() != Some(&end) {
            line.push(end);
        }
        line
    }

    pub fn around(&self) -> Bounds<Pixels> {
        around(&self.line)
    }
}

/// Around `area`, as by hand: a little more than one turn, which ends inside
/// where it began. What is long and low is followed more closely, for its
/// corners to be in it too.
pub fn circle(area: Bounds<Pixels>) -> Line {
    let middle = area.center();
    let across = f32::from(area.size.width) * 0.5 + AWAY;
    let down = f32::from(area.size.height) * 0.5 + AWAY;
    let square = 2. + 1.4 * ((across.max(down) / across.min(down) - 2.) / 3.).clamp(0., 1.);
    const STEPS: usize = 120;
    (0..=STEPS)
        .map(|step| {
            let share = step as f32 / STEPS as f32;
            let turn = share * TAU * 1.07 - 2.35;
            let drift = 1.05 - 0.09 * share + 0.02 * (2. * turn + 1.).sin();
            let bent = |along: f32| along.signum() * along.abs().powf(2. / square);
            point(
                middle.x + px(across * drift * bent(turn.cos())),
                middle.y + px(down * drift * bent(turn.sin())),
            )
        })
        .collect()
}

/// Around `area`, with round corners: it ends a little past where it began.
pub fn frame(area: Bounds<Pixels>) -> Line {
    let area = area.dilate(px(5.));
    let radius = px(8.).min(area.size.width / 2.).min(area.size.height / 2.);
    let (left, top) = (area.left() + radius, area.top() + radius);
    let (right, bottom) = (area.right() - radius, area.bottom() - radius);
    let corners = [
        (point(right, top), -0.25),
        (point(right, bottom), 0.),
        (point(left, bottom), 0.25),
        (point(left, top), 0.5),
    ];
    let begins = left + (right - left) * 0.08;
    let mut line = vec![point(begins, area.top())];
    for (corner, from) in corners {
        for step in 0..=8 {
            let turn = TAU * (from + 0.25 * step as f32 / 8.);
            line.push(point(
                corner.x + radius * turn.cos(),
                corner.y + radius * turn.sin(),
            ));
        }
    }
    line.push(point(begins + px(14.).min((right - left) * 0.3), area.top() - px(1.2)));
    line
}

/// As the agent gave it, its corners a little rounded.
pub fn free(points: Line) -> Line {
    let mut line: Line = points.first().copied().into_iter().collect();
    for three in points.windows(3) {
        let (before, corner, after) = (three[0], three[1], three[2]);
        let cut = |end: Point<Pixels>| {
            let long = far(corner, end);
            corner + (end - corner) * (ROUND.min(long / 2.) / long.max(1e-3))
        };
        line.extend(bent(cut(before), corner, cut(after), 6));
    }
    if points.len() > 1 {
        line.extend(points.last());
    }
    line
}

/// From one point to another, drawn toward a third.
fn bent(from: Point<Pixels>, by: Point<Pixels>, to: Point<Pixels>, steps: usize) -> Line {
    (0..=steps)
        .map(|step| {
            let t = step as f32 / steps as f32;
            let (a, b, c) = ((1. - t) * (1. - t), 2. * t * (1. - t), t * t);
            point(
                from.x * a + by.x * b + to.x * c,
                from.y * a + by.y * b + to.y * c,
            )
        })
        .collect()
}

/// An arrow to `area`: its shaft, from its tail, then the two sides of its
/// head. It comes from where there is room for it.
pub fn arrow(area: Bounds<Pixels>, room: Bounds<Pixels>) -> (Line, Line) {
    let middle = area.center();
    let tail = [(0.75, 1.), (-0.75, 1.), (0.75, -1.), (-0.75, -1.)]
        .map(|(x, y): (f32, f32)| {
            let long = x.hypot(y);
            let tip = point(
                middle.x + (area.size.width * 0.5).min(px(60.)) * x,
                if y > 0. { area.bottom() + px(8.) } else { area.top() - px(8.) },
            );
            (
                tip,
                point(tip.x + px(ARROW * x / long), tip.y + px(ARROW * y / long)),
            )
        })
        .into_iter()
        .find(|(_, tail)| room.contains(tail));
    // It fills the screen: from inside it, to its middle.
    let (tip, tail) = tail.unwrap_or((middle, middle + point(px(ARROW * 0.6), px(ARROW * 0.8))));
    let along = tip - tail;
    // It leaves its words upright, and turns to what it shows.
    let by = point(tail.x + along.x * 0.24, tail.y + along.y * 0.78);
    let shaft = bent(tail, by, tip, 40);
    let head = head(&shaft, 1.);
    (shaft, head)
}

/// The two sides of the head of an arrow, `open` as much as told.
pub fn head(shaft: &[Point<Pixels>], open: f32) -> Line {
    let Some(tip) = shaft.last().copied() else {
        return Line::new();
    };
    let before = shaft[shaft.len().saturating_sub(4)];
    let long = far(before, tip).max(1e-3);
    let (cos, sin) = (
        f32::from(tip.x - before.x) / long,
        f32::from(tip.y - before.y) / long,
    );
    let (back, side) = (HEAD.0 * open, HEAD.1 * open);
    let end = |side: f32| {
        point(
            tip.x + px(-back * cos - side * sin),
            tip.y + px(-back * sin + side * cos),
        )
    };
    vec![end(-side), tip, end(side)]
}

/// The smallest area with all of a line in it.
pub fn around(line: &[Point<Pixels>]) -> Bounds<Pixels> {
    let mut bounds = Bounds::new(line.first().copied().unwrap_or_default(), Size::default());
    for at in line {
        bounds = bounds.union(&Bounds::new(*at, Size::default()));
    }
    bounds
}

/// The side of something its words are first looked a place for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Right,
    Below,
}

/// How much of an area is over another.
pub fn over(a: &Bounds<Pixels>, b: &Bounds<Pixels>) -> f32 {
    let both = a.intersect(b).size;
    f32::from(both.width).max(0.) * f32::from(both.height).max(0.)
}

/// Where words of that size go to be read with what is `about`: near it, in
/// the `room` there is, over as little as can be of it and of what is
/// `taken`.
pub fn beside(
    about: Bounds<Pixels>,
    words: Size<Pixels>,
    room: Bounds<Pixels>,
    taken: &[Bounds<Pixels>],
    first: Side,
) -> Bounds<Pixels> {
    let middle = about.center();
    let (across, down) = (
        middle.x - words.width / 2.,
        middle.y - words.height / 2.,
    );
    let mut best: Option<(f32, Bounds<Pixels>)> = None;
    // Right beside it, then further and further while something is there.
    for ring in 0..7 {
        let gap = px(BESIDE + 26. * ring as f32);
        let mut places = vec![
            (point(about.right() + gap, down), Side::Right),
            (point(about.left() - gap - words.width, down), Side::Right),
            (point(across, about.bottom() + gap), Side::Below),
            (point(across, about.top() - gap - words.height), Side::Below),
        ];
        if ring > 0 {
            // Next to where it would be: above and below what is in the way.
            let slide = px(26. * ring as f32);
            for side in [about.right() + px(BESIDE), about.left() - px(BESIDE) - words.width] {
                places.push((point(side, down + slide), Side::Right));
                places.push((point(side, down - slide), Side::Right));
            }
        }
        for (order, (place, side)) in places.into_iter().enumerate() {
            let kept = kept_in(Bounds::new(place, words), room);
            let moved = f32::from(kept.origin.x - place.x).abs()
                + f32::from(kept.origin.y - place.y).abs();
            let hides = over(&kept, &about)
                + taken.iter().map(|taken| over(&kept, taken)).sum::<f32>();
            let cost = hides * 10.
                + moved
                + order as f32
                + if side == first { 0. } else { 8. }
                + ring as f32 * 40.;
            if best.is_none_or(|(least, _)| cost < least) {
                best = Some((cost, kept));
            }
        }
    }
    best.map_or(Bounds::new(middle, words), |(_, place)| place)
}

/// Moved to be in `room`, by its beginning if it is too large.
pub fn kept_in(area: Bounds<Pixels>, room: Bounds<Pixels>) -> Bounds<Pixels> {
    let x = area.origin.x.min(room.right() - area.size.width).max(room.left());
    let y = area.origin.y.min(room.bottom() - area.size.height).max(room.top());
    Bounds::new(point(x, y), area.size)
}

/// The agent's pointer: its corners from its tip, and how much of each is
/// rounded. The outline of fndn's own.
const POINTER: [(f32, f32, f32); 7] = [
    (-10., -10., 31.),
    (222.7, 66., 45.),
    (130.9, 101.3, 0.),
    (196., 166.3, 12.),
    (166.3, 196., 12.),
    (101.3, 130.9, 0.),
    (66., 222.7, 45.),
];

/// A pointer whose tip is at `tip`, that large.
pub fn pointer(tip: Point<Pixels>, large: f32) -> Line {
    // It is 22 points wide, drawn on a grid of 256.
    let unit = 22. / 256. * large;
    let at = |(x, y, _): (f32, f32, f32)| point(tip.x + px(x * unit), tip.y + px(y * unit));
    let count = POINTER.len();
    let mut line = Line::new();
    for (corner, spot) in POINTER.into_iter().enumerate() {
        let (here, cut) = (at(spot), spot.2 * unit);
        if cut == 0. {
            line.push(here);
            continue;
        }
        let toward = |other: usize| {
            let there = at(POINTER[other % count]);
            here + (there - here) * (cut / far(here, there).max(1e-3))
        };
        line.extend(bent(toward(corner + count - 1), here, toward(corner + 1), 6));
    }
    line
}

/// A ring around `middle`, that far from it.
pub fn circle_at(middle: Point<Pixels>, radius: f32) -> Line {
    const STEPS: usize = 40;
    (0..=STEPS)
        .map(|step| {
            let turn = TAU * step as f32 / STEPS as f32;
            middle + point(px(radius * turn.cos()), px(radius * turn.sin()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::size;

    fn area(x: f32, y: f32, width: f32, height: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(width), px(height)))
    }

    const WORDS: (f32, f32) = (120., 30.);

    fn words(about: Bounds<Pixels>, taken: &[Bounds<Pixels>], first: Side) -> Bounds<Pixels> {
        let room = area(0., 0., 1000., 600.);
        let place = beside(about, size(px(WORDS.0), px(WORDS.1)), room, taken, first);
        assert!(room.contains(&place.origin), "{place:?}");
        assert!(place.right() <= room.right() && place.bottom() <= room.bottom());
        place
    }

    #[test]
    fn words_go_beside_what_they_are_about() {
        let button = area(400., 200., 80., 30.);
        assert_eq!(words(button, &[], Side::Below), area(380., 240., 120., 30.));
        assert_eq!(words(button, &[], Side::Right), area(490., 200., 120., 30.));
        // At the bottom of the screen, above it.
        let low = area(400., 560., 80., 30.);
        assert_eq!(words(low, &[], Side::Below), area(380., 520., 120., 30.));
        // Where there are words already, elsewhere.
        let other = words(button, &[area(380., 240., 120., 30.)], Side::Below);
        assert_eq!(other, area(380., 160., 120., 30.));
        // In a corner, where all of it is read.
        let corner = area(980., 0., 20., 20.);
        assert_eq!(over(&words(corner, &[], Side::Below), &corner), 0.);
        // Nothing is left but over it.
        words(area(0., 0., 1000., 600.), &[], Side::Below);
    }

    #[test]
    fn words_never_cover_a_thing_nor_each_other_while_there_is_room() {
        // The rows of a list, close to each other, each with its words.
        for first in [Side::Right, Side::Below] {
            for wide in [140., 420., 760.] {
                let rows: Vec<_> =
                    (0..6).map(|row| area(60., 120. + 36. * row as f32, wide, 20.)).collect();
                let mut taken = rows.clone();
                for row in &rows {
                    let place = words(*row, &taken, first);
                    for other in &taken {
                        assert_eq!(over(&place, other), 0., "{row:?}: {place:?} over {other:?}");
                    }
                    taken.push(place);
                }
            }
        }
    }

    #[test]
    fn what_surrounds_something_is_around_it() {
        for about in [area(300., 200., 80., 30.), area(100., 100., 600., 12.)] {
            for line in [circle(about), frame(about)] {
                let around = around(&line);
                assert!(around.left() < about.left() && around.right() > about.right());
                assert!(around.top() < about.top() && around.bottom() > about.bottom());
                // And never through its corners.
                let inside = about.dilate(px(-1.));
                assert!(!line.iter().any(|at| inside.contains(at)), "{about:?}");
            }
        }
    }

    #[test]
    fn an_arrow_comes_from_the_screen() {
        let room = area(0., 0., 1000., 600.);
        for about in [
            area(400., 200., 80., 30.),
            area(960., 570., 40., 30.),
            area(0., 0., 30., 30.),
            area(0., 0., 1000., 600.),
        ] {
            let (shaft, head) = arrow(about, room);
            assert!(room.contains(&shaft[0]), "{about:?}: {:?}", shaft[0]);
            assert_eq!(shaft.last(), Some(&head[1]));
        }
    }

    #[test]
    fn a_line_is_begun_by_its_length() {
        let line = vec![point(px(0.), px(0.)), point(px(10.), px(0.)), point(px(10.), px(30.))];
        let trace = Trace::new(line.clone());
        assert_eq!(trace.between(0., 0.5).last(), Some(&point(px(10.), px(10.))));
        assert_eq!(trace.between(0., 1.), line);
        assert_eq!(trace.between(0., 0.).last(), Some(&line[0]));
        // And taken back by its start.
        let end = vec![point(px(10.), px(10.)), point(px(10.), px(30.))];
        assert_eq!(trace.between(0.5, 1.), end);
        assert_eq!(trace.at(0.125), point(px(5.), px(0.)));
        assert_eq!(Trace::new(Line::new()).between(0., 1.), [Point::default()]);
    }
}
