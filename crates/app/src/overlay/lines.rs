//! The lines the agent draws, and where its words go beside them.
//!
//! Everything here is in points, from the corner of the screen drawn on.

use gpui::{Bounds, Pixels, Point, Size, point, px, size};
use std::f32::consts::TAU;

/// How far what surrounds something is from it.
const AWAY: f32 = 8.;
/// How far the words are from what they are about.
const BESIDE: f32 = 10.;
/// The length of an arrow, and of the two sides of its head.
const ARROW: f32 = 96.;
const HEAD: f32 = 15.;

pub type Line = Vec<Point<Pixels>>;

/// Around `area`, as by hand: a little more than one turn, which doesn't
/// close where it began.
pub fn circle(area: Bounds<Pixels>) -> Line {
    let middle = area.center();
    // Something long and low is surrounded without going far above it.
    let across = area.size.width * 0.5 * 1.12 + px(AWAY);
    let down = area.size.height * 0.5 * 1.25 + px(AWAY);
    const STEPS: usize = 72;
    (0..=STEPS)
        .map(|step| {
            let share = step as f32 / STEPS as f32;
            let turn = TAU * (share * 1.06 - 0.3);
            let drift = 1. + 0.035 * share;
            point(
                middle.x + across * drift * turn.cos(),
                middle.y + down * drift * turn.sin(),
            )
        })
        .collect()
}

/// Around `area`, with round corners.
pub fn frame(area: Bounds<Pixels>) -> Line {
    let area = area.dilate(px(AWAY / 2.));
    let radius = px(8.).min(area.size.width / 2.).min(area.size.height / 2.);
    let (left, top) = (area.left() + radius, area.top() + radius);
    let (right, bottom) = (area.right() - radius, area.bottom() - radius);
    let corners = [
        (point(right, top), -0.25),
        (point(right, bottom), 0.),
        (point(left, bottom), 0.25),
        (point(left, top), 0.5),
    ];
    let mut line = vec![point(left, area.top())];
    for (corner, from) in corners {
        for step in 0..=6 {
            let turn = TAU * (from + 0.25 * step as f32 / 6.);
            line.push(point(
                corner.x + radius * turn.cos(),
                corner.y + radius * turn.sin(),
            ));
        }
    }
    line.push(point(left, area.top()));
    line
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
                if y > 0. { area.bottom() + px(6.) } else { area.top() - px(6.) },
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
    // Bent a little to one side.
    let bend = point(
        tail.x + along.x * 0.5 - along.y * 0.16,
        tail.y + along.y * 0.5 + along.x * 0.16,
    );
    const STEPS: usize = 24;
    let shaft: Line = (0..=STEPS)
        .map(|step| {
            let t = step as f32 / STEPS as f32;
            let (a, b, c) = ((1. - t) * (1. - t), 2. * t * (1. - t), t * t);
            point(
                tail.x * a + bend.x * b + tip.x * c,
                tail.y * a + bend.y * b + tip.y * c,
            )
        })
        .collect();
    let back = bend - tip;
    let turned = f32::from(back.y).atan2(f32::from(back.x));
    let side = |by: f32| {
        point(
            tip.x + px(HEAD * (turned + by).cos()),
            tip.y + px(HEAD * (turned + by).sin()),
        )
    };
    (shaft, vec![side(0.5), tip, side(-0.5)])
}

/// The first `share` of a line.
pub fn begun(line: &[Point<Pixels>], share: f32) -> Line {
    let long = |a: Point<Pixels>, b: Point<Pixels>| {
        f32::from(b.x - a.x).hypot(f32::from(b.y - a.y))
    };
    if share >= 1. || line.len() < 2 {
        return line.to_vec();
    }
    let whole: f32 = line.windows(2).map(|two| long(two[0], two[1])).sum();
    let mut left = whole * share.max(0.);
    let mut begun = vec![line[0]];
    for two in line.windows(2) {
        let this = long(two[0], two[1]);
        if this >= left {
            let t = if this > 0. { left / this } else { 0. };
            begun.push(two[0] + (two[1] - two[0]) * t);
            break;
        }
        left -= this;
        begun.push(two[1]);
    }
    begun
}

/// The smallest area with all of a line in it.
pub fn around(line: &[Point<Pixels>]) -> Bounds<Pixels> {
    let mut bounds = Bounds::new(line.first().copied().unwrap_or_default(), Size::default());
    for at in line {
        bounds = bounds.union(&Bounds::new(*at, Size::default()));
    }
    bounds
}

/// Where words of that size go to be read with what is `about`: near it, in
/// the `room` there is, over as little as can be of it and of what is
/// `taken`.
pub fn beside(
    about: Bounds<Pixels>,
    words: Size<Pixels>,
    room: Bounds<Pixels>,
    taken: &[Bounds<Pixels>],
) -> Bounds<Pixels> {
    let middle = about.center();
    let (centred, level) = (
        middle.x - words.width / 2.,
        middle.y - words.height / 2.,
    );
    let gap = px(BESIDE);
    let places = [
        point(centred, about.bottom() + gap),
        point(centred, about.top() - gap - words.height),
        point(about.right() + gap, level),
        point(about.left() - gap - words.width, level),
    ];
    let over = |a: &Bounds<Pixels>, b: &Bounds<Pixels>| {
        let both = a.intersect(b).size;
        f32::from(both.width).max(0.) * f32::from(both.height).max(0.)
    };
    let mut best: Option<(f32, Bounds<Pixels>)> = None;
    for (order, place) in places.into_iter().enumerate() {
        let kept = kept_in(Bounds::new(place, words), room);
        let moved = f32::from(kept.origin.x - place.x).abs() + f32::from(kept.origin.y - place.y).abs();
        let hides: f32 = over(&kept, &about) + taken.iter().map(|taken| over(&kept, taken)).sum::<f32>();
        let cost = hides * 10. + moved + order as f32;
        if best.is_none_or(|(least, _)| cost < least) {
            best = Some((cost, kept));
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

/// A pointer whose tip is at `tip`.
pub fn pointer(tip: Point<Pixels>) -> Line {
    [(0., 0.), (5.6, 19.), (9.4, 11.2), (17.6, 8.2)]
        .map(|(x, y)| point(tip.x + px(x), tip.y + px(y)))
        .into()
}

pub fn dot(middle: Point<Pixels>, radius: f32) -> Bounds<Pixels> {
    Bounds::centered_at(middle, size(px(radius * 2.), px(radius * 2.)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(x: f32, y: f32, width: f32, height: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(width), px(height)))
    }

    const WORDS: (f32, f32) = (120., 30.);

    fn words(about: Bounds<Pixels>, taken: &[Bounds<Pixels>]) -> Bounds<Pixels> {
        let room = area(0., 0., 1000., 600.);
        let place = beside(about, size(px(WORDS.0), px(WORDS.1)), room, taken);
        assert!(room.contains(&place.origin), "{place:?}");
        assert!(place.right() <= room.right() && place.bottom() <= room.bottom());
        place
    }

    #[test]
    fn words_go_beside_what_they_are_about() {
        let button = area(400., 200., 80., 30.);
        assert_eq!(words(button, &[]), area(380., 240., 120., 30.));
        // At the bottom of the screen, above it.
        let low = area(400., 560., 80., 30.);
        assert_eq!(words(low, &[]), area(380., 520., 120., 30.));
        // Where there are words already, elsewhere.
        let other = words(button, &[area(380., 240., 120., 30.)]);
        assert_eq!(other, area(380., 160., 120., 30.));
        // In a corner, where all of it is read.
        assert_eq!(words(area(980., 0., 20., 20.), &[]), area(850., 0., 120., 30.));
        // Nothing is left but over it.
        words(area(0., 0., 1000., 600.), &[]);
    }

    #[test]
    fn what_surrounds_something_is_around_it() {
        for about in [area(300., 200., 80., 30.), area(100., 100., 600., 12.)] {
            for line in [circle(about), frame(about)] {
                let around = around(&line);
                assert!(around.left() < about.left() && around.right() > about.right());
                assert!(around.top() < about.top() && around.bottom() > about.bottom());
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
        let line = [point(px(0.), px(0.)), point(px(10.), px(0.)), point(px(10.), px(30.))];
        assert_eq!(begun(&line, 0.5).last(), Some(&point(px(10.), px(10.))));
        assert_eq!(begun(&line, 1.), line);
        assert_eq!(begun(&line, 0.).last(), Some(&line[0]));
    }
}
