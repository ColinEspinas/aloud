//! Where the bar is on the screens: the places it rests at, how it goes with
//! the hand that holds it, and how it lands once let go of.
//!
//! Its window and the bar in it are always worked out together: a window that
//! moves with the bar standing still in it, and a bar that moves in its
//! window, are seen as one movement.

use super::bar::Room;
use crate::{
    ball::Spot,
    motion::{How, Value},
    native::Screen,
};
use conversation::{Settings, settings::Place};
use screen::machine::{Area, Point as Pixel};
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

/// The window: room for the bar to step aside, and for a card and its shadow.
pub const WIDTH: f32 = 1040.;
pub const TALL: f32 = 620.;
pub const AROUND: f32 = 24.;
/// From the edges of the screen.
const EDGE: f32 = 12.;
/// How far the pointer goes before it isn't a click any more, in points.
const HELD: f32 = 4.;
/// How far ahead of the hand the place it is thrown to is looked for.
const AHEAD: f32 = 0.12;
/// How much nearer than the place it was going to another has to be: it
/// doesn't hesitate between two of them.
const NEARER: f32 = 0.92;
/// Over how long the speed of the hand is measured.
const LATELY: Duration = Duration::from_millis(60);
/// How fast it may go for each point it still has to go, a second, and the
/// other way: it would go out of the screen.
const PACE: f32 = 13.;
const AWAY: f32 = 1800.;

/// Which part of the bar is on the edge there: from 0, its left or its top,
/// to 1.
pub fn part(place: Place) -> Spot {
    match place {
        Place::TopLeft => (0., 0.),
        Place::Top => (0.5, 0.),
        Place::TopRight => (1., 0.),
        Place::Left => (0., 0.5),
        Place::Right => (1., 0.5),
        Place::BottomLeft => (0., 1.),
        Place::Bottom => (0.5, 1.),
        Place::BottomRight => (1., 1.),
    }
}

/// The way out of the screen from there: where it comes from, and leaves to.
pub fn out(place: Place) -> Spot {
    match place {
        Place::TopLeft | Place::Top | Place::TopRight => (0., -1.),
        Place::Left => (-1., 0.),
        Place::Right => (1., 0.),
        Place::BottomLeft | Place::Bottom | Place::BottomRight => (0., 1.),
    }
}

/// The screen it rests on, by its order, and where on it: the one it was put
/// on, or the main one when that one isn't there.
pub fn rests(settings: &Settings, screens: &[Screen]) -> Option<(usize, Place)> {
    let chosen = settings.screen.as_deref();
    let on = screens.iter().position(|screen| Some(screen.name().as_str()) == chosen);
    let on = on.unwrap_or_default();
    Some((on, settings.place_on(&screens.get(on)?.name())))
}

/// The window, and the bar in it: the point of the window it is at, in points,
/// and which part of the bar is there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stand {
    pub window: Area,
    pub at: Spot,
    pub part: Spot,
}

impl Stand {
    /// At rest at `place` of `screen`, in a window as large as `long`, in
    /// points.
    pub fn rests(place: Place, screen: &Screen, long: Spot) -> Self {
        let pixels = |points: f32| (points * screen.scale).round() as i32;
        let free = screen.free;
        let (width, height) = (pixels(long.0).min(free.width), pixels(long.1).min(free.height));
        // What it shows is this far inside its window.
        let past = pixels(EDGE - AROUND);
        let part = part(place);
        let along = |from: i32, room: i32, long: i32, part: f32| {
            from + past + ((room - 2 * past - long) as f32 * part).round() as i32
        };
        let window = Area {
            x: along(free.x, free.width, width, part.0),
            y: along(free.y, free.height, height, part.1),
            width,
            height,
        };
        Self::within(window, screen.scale, place)
    }

    /// At `place` of a window that is there whatever is wanted.
    pub fn within(window: Area, scale: f32, place: Place) -> Self {
        let part = part(place);
        let at = |long: i32, part: f32| AROUND + (long as f32 / scale - 2. * AROUND) * part;
        Self { window, at: (at(window.width, part.0), at(window.height, part.1)), part }
    }

    /// For the bar to be drawn there.
    pub fn room(&self, scale: f32, place: Place) -> Room {
        Room {
            wide: self.window.width as f32 / scale,
            tall: self.window.height as f32 / scale,
            around: AROUND,
            at: self.at,
            part: self.part,
            out: out(place),
        }
    }
}

/// Where the hand went lately.
#[derive(Clone, Debug, Default)]
struct Trail(VecDeque<(Instant, Pixel)>);

impl Trail {
    fn goes(&mut self, at: Pixel, now: Instant) {
        self.0.push_back((now, at));
        while self.0.front().is_some_and(|(then, _)| now - *then > LATELY) {
            self.0.pop_front();
        }
    }

    /// How fast it goes, in pixels a second.
    fn speed(&self) -> Spot {
        let (Some((then, from)), Some((now, to))) = (self.0.front(), self.0.back()) else {
            return (0., 0.);
        };
        let over = (*now - *then).as_secs_f32();
        if over < 0.004 {
            return (0., 0.);
        }
        ((to.x - from.x) as f32 / over, (to.y - from.y) as f32 / over)
    }
}

/// The bar, held by the pointer.
#[derive(Clone, Debug)]
pub struct Hold {
    /// Where the pointer took it, and how the window was then.
    from: Pixel,
    stand: Stand,
    trail: Trail,
    /// It went too far to be a click.
    pub moved: bool,
    /// Nothing there was to be pressed: a click opens the field.
    pub opens: bool,
}

impl Hold {
    /// Taken by the pointer at `from`: `stand` has it there.
    pub fn new(from: Pixel, stand: Stand, now: Instant) -> Self {
        let mut trail = Trail::default();
        trail.goes(from, now);
        Self { from, stand, trail, moved: false, opens: false }
    }

    /// Whether the pointer, there, has gone too far for a click.
    pub fn is_far(&self, at: Pixel, scale: f32) -> bool {
        let (x, y) = ((at.x - self.from.x) as f32, (at.y - self.from.y) as f32);
        x.hypot(y) >= HELD * scale
    }

    /// Goes with the pointer: the window is as far from it as it was when it
    /// was taken. From the first pixel, for it to have nothing to catch up
    /// once it is no longer a click.
    pub fn follows(&mut self, at: Pixel, scale: f32, now: Instant) -> Stand {
        self.moved |= self.is_far(at, scale);
        self.trail.goes(at, now);
        self.stand()
    }

    pub fn stand(&self) -> Stand {
        let at = self.trail.0.back().map_or(self.from, |(_, at)| *at);
        let window = self.stand.window;
        Stand {
            window: Area {
                x: window.x + at.x - self.from.x,
                y: window.y + at.y - self.from.y,
                ..window
            },
            ..self.stand
        }
    }

    pub fn speed(&self) -> Spot {
        self.trail.speed()
    }

    /// Its window becomes that part of what it was, in points: the bar stays
    /// where it is.
    pub fn cuts(&mut self, to: [f32; 4], scale: f32) {
        self.stand = cut(self.stand, to, scale);
    }
}

/// `stand` in the part of its window from the left and the top to the right
/// and the bottom given, in points.
pub fn cut(stand: Stand, [left, top, right, bottom]: [f32; 4], scale: f32) -> Stand {
    let pixels = |points: f32| (points * scale).round() as i32;
    let (x, y) = (pixels(left), pixels(top));
    let window = stand.window;
    Stand {
        window: Area {
            x: window.x + x,
            y: window.y + y,
            width: pixels(right) - x,
            height: pixels(bottom) - y,
        },
        at: (stand.at.0 - x as f32 / scale, stand.at.1 - y as f32 / scale),
        ..stand
    }
}

/// On its way to where it rests: the window goes there, and the bar to its
/// place in it, together.
#[derive(Clone, Copy, Debug)]
pub struct Lands {
    window: [Value; 2],
    at: [Value; 2],
    part: [Value; 2],
    pub to: Stand,
}

impl Lands {
    /// From where it is, at the speed of the hand that let go of it, in
    /// pixels a second. Both windows are as large as the other.
    pub fn new(from: &Stand, to: Stand, speed: Spot, scale: f32, now: Instant) -> Self {
        let goes = |from: f32, to: f32, speed: f32| {
            let mut value = Value::new(from);
            if speed != 0. {
                value.push(speed, How::LAND, now);
            }
            value.go(to, How::LAND, now);
            value
        };
        // The bar goes as its window does, and by as much as it moves in it.
        let far = |from: i32, to: i32, at: f32, to_at: f32| (to - from) as f32 + (to_at - at) * scale;
        let held = |speed: f32, far: f32| {
            let most = if speed * far > 0. { PACE * far.abs() } else { AWAY * scale };
            speed.clamp(-most, most)
        };
        let x = far(from.window.x, to.window.x, from.at.0, to.at.0);
        let y = far(from.window.y, to.window.y, from.at.1, to.at.1);
        Self {
            window: [
                goes(from.window.x as f32, to.window.x as f32, held(speed.0, x)),
                goes(from.window.y as f32, to.window.y as f32, held(speed.1, y)),
            ],
            at: [goes(from.at.0, to.at.0, 0.), goes(from.at.1, to.at.1, 0.)],
            part: [goes(from.part.0, to.part.0, 0.), goes(from.part.1, to.part.1, 0.)],
            to,
        }
    }

    pub fn stand(&mut self, now: Instant) -> Stand {
        let of = |values: &mut [Value; 2]| (values[0].value(now), values[1].value(now));
        let (x, y) = of(&mut self.window);
        Stand {
            window: Area { x: x.round() as i32, y: y.round() as i32, ..self.to.window },
            at: of(&mut self.at),
            part: of(&mut self.part),
        }
    }

    /// Whether it is still on its way, as it was last asked.
    pub fn moves(&self) -> bool {
        self.window.iter().chain(&self.at).chain(&self.part).any(Value::moves)
    }
}

/// What it does now.
#[derive(Clone, Debug, Default)]
pub enum Way {
    #[default]
    Rests,
    Held(Hold),
    Lands(Box<Lands>),
}

/// How long what is at `middle` and goes at `speed` is still on one of the
/// screens, `AHEAD` at most: thrown fast, it would be far out of them, and what
/// little it goes down would send it to the lower corner.
fn on_screen_for(middle: Spot, speed: Spot, screens: &[Screen]) -> f32 {
    let within = |screen: &Screen| {
        let whole = screen.whole;
        let (mut enters, mut leaves) = (0f32, AHEAD);
        for (at, goes, from, long) in
            [(middle.0, speed.0, whole.x, whole.width), (middle.1, speed.1, whole.y, whole.height)]
        {
            let (from, to) = (from as f32, (from + long) as f32);
            if goes == 0. {
                if at < from || at > to {
                    return None;
                }
                continue;
            }
            let (one, other) = ((from - at) / goes, (to - at) / goes);
            enters = enters.max(one.min(other));
            leaves = leaves.min(one.max(other));
        }
        (enters <= leaves).then_some(leaves)
    };
    screens.iter().filter_map(within).fold(0., f32::max)
}

/// Where the bar goes when it is let go of, of all the places of all the
/// screens: its middle is at `middle` and goes at `speed`, in the pixels of
/// the desktop. It is as large as `long`, in points, and would have gone to
/// `was` a moment ago.
pub fn nearest(
    middle: Spot,
    speed: Spot,
    long: Spot,
    screens: &[Screen],
    was: Option<(usize, Place)>,
) -> Option<(usize, Place)> {
    let ahead = on_screen_for(middle, speed, screens);
    let thrown = (middle.0 + speed.0 * ahead, middle.1 + speed.1 * ahead);
    let far = |(on, place): (usize, Place)| {
        let Screen { free, scale, .. } = screens[on];
        let part = part(place);
        let along = |from: i32, room: i32, long: f32, part: f32| {
            let (edge, long) = (EDGE * scale, long * scale);
            from as f32 + edge + long / 2. + (room as f32 - 2. * edge - long) * part
        };
        let x = along(free.x, free.width, long.0, part.0);
        let y = along(free.y, free.height, long.1, part.1);
        let far = (thrown.0 - x).hypot(thrown.1 - y);
        if was == Some((on, place)) { far * NEARER } else { far }
    };
    (0..screens.len())
        .flat_map(|on| Place::ALL.map(|place| (on, place)))
        .min_by(|one, other| far(*one).total_cmp(&far(*other)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two screens side by side, of another scale, each with a bar of the
    /// system's at its bottom.
    fn screens() -> [Screen; 2] {
        let screen = |x, y, width, height, bar, scale, known| Screen {
            whole: Area { x, y, width, height },
            free: Area { x, y, width, height: height - bar },
            scale,
            known,
        };
        [screen(0, 0, 3440, 1440, 60, 1.25, 1), screen(3440, -206, 1920, 1080, 48, 1., 2)]
    }

    const LONG: Spot = (WIDTH, TALL);
    const BALL: Spot = (36., 36.);

    /// What the bar covers, as large as `long`: its left, its top, its right
    /// and its bottom, in pixels.
    fn seen(stand: &Stand, long: Spot, scale: f32) -> [f32; 4] {
        let room = stand.room(scale, Place::Top);
        let (left, top) = (room.left(long.0), room.top(long.1));
        let (x, y) = (stand.window.x as f32, stand.window.y as f32);
        [x + left * scale, y + top * scale, x + (left + long.0) * scale, y + (top + long.1) * scale]
    }

    fn near(one: f32, other: f32, by: f32) -> bool {
        (one - other).abs() <= by
    }

    fn later(since: Instant, millis: f32) -> Instant {
        since + Duration::from_secs_f32(millis / 1000.)
    }

    #[test]
    fn it_is_on_its_edge_whatever_it_holds() {
        for screen in screens() {
            let (free, scale) = (screen.free, screen.scale);
            let (right, bottom) = ((free.x + free.width) as f32, (free.y + free.height) as f32);
            let edge = EDGE * scale;
            for place in Place::ALL {
                let stand = Stand::rests(place, &screen, LONG);
                // The ball alone, a card, a long line.
                for long in [BALL, (356., 280.), (430., 36.)] {
                    let [left, top, to, under] = seen(&stand, long, scale);
                    let (across, down) = part(place);
                    let x = match across {
                        0. => (left, free.x as f32 + edge),
                        1. => (to, right - edge),
                        _ => ((left + to) / 2., (free.x as f32 + right) / 2.),
                    };
                    let y = match down {
                        0. => (top, free.y as f32 + edge),
                        1. => (under, bottom - edge),
                        _ => ((top + under) / 2., (free.y as f32 + bottom) / 2.),
                    };
                    assert!(near(x.0, x.1, 1.) && near(y.0, y.1, 1.), "{place:?}, {long:?}: {x:?} {y:?}");
                    // All of it is seen, away from the system's own bar.
                    assert!(left >= free.x as f32 && to <= right, "{place:?}");
                    assert!(top >= free.y as f32 && under <= bottom, "{place:?}");
                }
            }
        }
    }

    #[test]
    fn its_window_is_never_larger_than_a_small_screen() {
        let [_, screen] = screens();
        let small = Screen { free: Area { width: 900, height: 500, ..screen.free }, ..screen };
        for place in Place::ALL {
            let stand = Stand::rests(place, &small, LONG);
            assert_eq!((stand.window.width, stand.window.height), (900, 500));
            let [left, top, right, bottom] = seen(&stand, (356., 280.), 1.);
            assert!(left >= 3440. && right <= 4340. && top >= -206. && bottom <= 294., "{place:?}");
        }
    }

    #[test]
    fn it_rests_where_it_was_put_on_a_screen_that_is_there() {
        let both = screens();
        let mut settings = Settings::default();
        assert_eq!(rests(&settings, &both), Some((0, Place::Top)));
        settings.puts(Place::BottomLeft, &both[0].name());
        settings.puts(Place::Right, &both[1].name());
        assert_eq!(rests(&settings, &both), Some((1, Place::Right)));
        // The other one is unplugged: where it was on the one that stays.
        assert_eq!(rests(&settings, &both[..1]), Some((0, Place::BottomLeft)));
        // It is back, and is the main one now.
        assert_eq!(rests(&settings, &[both[1], both[0]]), Some((0, Place::Right)));
        // On one it was never on, as on the last.
        let new = Screen { known: 3, ..both[0] };
        assert_eq!(rests(&settings, &[new]), Some((0, Place::Right)));
        assert_eq!(rests(&settings, &[]), None);
    }

    #[test]
    fn it_goes_to_the_nearest_place_of_any_screen() {
        let both = screens();
        let goes = |middle, speed| nearest(middle, speed, BALL, &both, None).expect("a place");
        let still = (0., 0.);
        assert_eq!(goes((1700., 200.), still), (0, Place::Top));
        assert_eq!(goes((1700., 1200.), still), (0, Place::Bottom));
        assert_eq!(goes((200., 700.), still), (0, Place::Left));
        assert_eq!(goes((3300., 1300.), still), (0, Place::BottomRight));
        assert_eq!(goes((4400., 700.), still), (1, Place::Bottom));
        assert_eq!(goes((5200., 350.), still), (1, Place::Right));
        assert_eq!(goes((3500., -150.), still), (1, Place::TopLeft));
        // Thrown, it is where the hand sent it.
        assert_eq!(goes((1700., 600.), (0., 4000.)), (0, Place::Bottom));
        assert_eq!(goes((3200., 300.), (5000., 0.)), (1, Place::Left));
        // Fast, it stops where it leaves the screens: what little it goes
        // down doesn't send it to the lower corner.
        let flick = (52_000., 10_000.);
        assert_eq!(nearest((3280., 450.), flick, BALL, &both[..1], None), Some((0, Place::Right)));
        assert_eq!(goes((3280., 450.), flick).0, 1);
        assert_eq!(goes((1700., 600.), (-60_000., -60_000.)), (0, Place::Top));
        // Between two, it stays with the one it had.
        let half = (1720., 690.);
        for was in [Place::Top, Place::Bottom] {
            assert_eq!(nearest(half, still, BALL, &both, Some((0, was))), Some((0, was)));
        }
        assert_eq!(nearest(half, still, BALL, &[], None), None);
        // Each place is the nearest to itself.
        for (on, screen) in both.iter().enumerate() {
            for place in Place::ALL {
                let [left, top, right, bottom] =
                    seen(&Stand::rests(place, screen, LONG), BALL, screen.scale);
                assert_eq!(goes(((left + right) / 2., (top + bottom) / 2.), still), (on, place));
            }
        }
    }

    #[test]
    fn it_stays_under_the_pointer_where_it_was_taken() {
        let now = Instant::now();
        let [screen, _] = screens();
        let mut stand = Stand::rests(Place::Top, &screen, LONG);
        let (from, long) = (Pixel { x: 1790, y: 31 }, (230., 36.));
        let [left, top, ..] = seen(&stand, long, 1.25);
        // Taken by this part of it.
        let within = ((from.x as f32 - left) / 1.25, (from.y as f32 - top) / 1.25);
        stand.at = (
            (from.x - stand.window.x) as f32 / 1.25,
            (from.y - stand.window.y) as f32 / 1.25,
        );
        stand.part = (within.0 / long.0, within.1 / long.1);
        let mut hold = Hold::new(from, stand, now);
        assert_eq!(seen(&hold.stand(), long, 1.25), seen(&stand, long, 1.25));
        // Within reach of a click, it follows already.
        let near_by = Pixel { x: 1792, y: 33 };
        let stand = hold.follows(near_by, 1.25, now);
        assert!(!hold.moved);
        assert_eq!((stand.window.x, stand.window.y), (hold.stand.window.x + 2, hold.stand.window.y + 2));
        // Anywhere, from one screen to the other.
        for at in [(1800, 40), (2600, 900), (3439, 500), (3441, 500), (5200, 860), (4000, -200)] {
            let at = Pixel { x: at.0, y: at.1 };
            let stand = hold.follows(at, 1.25, now);
            assert!(hold.moved);
            let [left, top, right, bottom] = seen(&stand, long, 1.25);
            assert!(near(at.x as f32 - left, within.0 * 1.25, 0.6), "{at:?}");
            assert!(near(at.y as f32 - top, within.1 * 1.25, 0.6), "{at:?}");
            // It is as large there, whatever the screen.
            assert!(near(right - left, 230. * 1.25, 0.1) && near(bottom - top, 45., 0.1));
            // What it says gets longer or shorter: the pointer is still on
            // the same part of it.
            for wide in [36., 120., 420.] {
                let [left, _, right, _] = seen(&stand, (wide, 36.), 1.25);
                let part = (at.x as f32 - left) / (right - left);
                assert!(near(part, within.0 / 230., 0.02), "{wide}: {part}");
            }
        }
        // A click that ends where it began isn't one that moved, but this one
        // did.
        hold.follows(from, 1.25, now);
        assert!(hold.moved);
    }

    #[test]
    fn its_window_can_be_cut_around_it() {
        let [screen, _] = screens();
        for place in Place::ALL {
            let stand = Stand::rests(place, &screen, LONG);
            let was = seen(&stand, BALL, 1.25);
            let room = stand.room(1.25, place);
            let (left, top) = (room.left(36.) - 120., room.top(36.) - 120.);
            let cut = cut(stand, [left, top, left + 276., top + 276.], 1.25);
            assert!((cut.window.width - 345).abs() <= 1 && (cut.window.height - 345).abs() <= 1);
            for (one, other) in seen(&cut, BALL, 1.25).into_iter().zip(was) {
                assert!(near(one, other, 0.1), "{place:?}: {one} {other}");
            }
            // At rest in a window as small as that, it is at the same place.
            let small = Stand::rests(place, &screen, (84., 84.));
            for (one, other) in seen(&small, BALL, 1.25).into_iter().zip(was) {
                assert!(near(one, other, 1.), "{place:?}: {one} {other}");
            }
        }
    }

    #[test]
    fn it_lands_at_the_speed_of_the_hand_without_a_jump() {
        let start = Instant::now();
        let [screen, _] = screens();
        for (place, speed) in [
            (Place::Bottom, (900., 2600.)),
            (Place::Left, (-3000., 0.)),
            (Place::TopRight, (0., 0.)),
            (Place::Right, (-1500., 9000.)),
        ] {
            let mut from = Stand::rests(Place::Top, &screen, LONG);
            (from.window.x, from.window.y) = (900, 420);
            (from.at, from.part) = ((500., 40.), (0.3, 0.4));
            let to = Stand::rests(place, &screen, LONG);
            let mut lands = Lands::new(&from, to, speed, 1.25, start);
            let long = (230., 36.);
            let mut was = seen(&from, long, 1.25);
            let first = seen(&lands.stand(later(start, 0.)), long, 1.25);
            assert!(near(first[0], was[0], 1.) && near(first[1], was[1], 1.));
            let goal = seen(&to, long, 1.25);
            let mut ends = None;
            for frame in 1..200u16 {
                let time = f32::from(frame) * 1000. / 164.;
                let is = seen(&lands.stand(later(start, time)), long, 1.25);
                let step = (is[0] - was[0]).hypot(is[1] - was[1]);
                assert!(step < 120., "{place:?}: {step} in a frame");
                if frame == 1 && speed != (0., 0.) {
                    // It sets off as the hand went, or as fast as it can stop.
                    let along = (is[0] - was[0]) * speed.0 + (is[1] - was[1]) * speed.1;
                    assert!(along > 0., "{place:?}");
                }
                // Never far out of the screen, however it is thrown.
                assert!(is[1] < 1380. + 60. && is[0] > -120. && is[2] < 3440. + 120., "{place:?}: {is:?}");
                let left = (is[0] - goal[0]).hypot(is[1] - goal[1]);
                if left > 1.5 {
                    ends = None;
                } else if ends.is_none() {
                    ends = Some(time);
                }
                was = is;
            }
            assert!(ends.is_some_and(|ends| ends < 700.), "{place:?}: {ends:?}");
            assert!(!lands.moves());
            assert_eq!(lands.stand(later(start, 2000.)), to);
        }
    }

    #[test]
    fn the_hand_that_stops_throws_nothing() {
        let start = Instant::now();
        let stand = Stand::rests(Place::Top, &screens()[0], LONG);
        let mut hold = Hold::new(Pixel { x: 1720, y: 30 }, stand, start);
        for step in 1..20 {
            let at = Pixel { x: 1720 + 12 * step, y: 30 };
            hold.follows(at, 1.25, later(start, 6. * step as f32));
        }
        let (across, down) = hold.speed();
        assert!(near(across, 2000., 20.) && down == 0., "{across}");
        for step in 20..34 {
            hold.follows(Pixel { x: 1948, y: 30 }, 1.25, later(start, 6. * step as f32));
        }
        assert_eq!(hold.speed(), (0., 0.));
    }
}
