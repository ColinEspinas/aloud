//! How something is dragged: as a hand does it.
//!
//! What is dragged only leaves its place once it was pulled a little. What it
//! goes over makes room for it as it passes, or opens when it stays, and
//! takes it where it was last moved over it. So it is pulled, goes there by
//! small steps, slower at both ends, and moves a little over the place before
//! it is let go of.

use crate::machine::Point;
use std::time::Duration;

/// Between the press and the first move, for a list that is dragged by a
/// longer press.
pub const TAKES: Duration = Duration::from_millis(120);
/// Over the place, before it is let go of.
#[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
pub const STAYS: Duration = Duration::from_millis(320);
/// The time of a step.
const STEP: Duration = Duration::from_millis(10);
/// How far it is pulled at first, by single steps.
const PULLED: f64 = 8.;
/// The most between two steps, on average, and how many there are.
const APART: f64 = 14.;
const STEPS: (f64, f64) = (28., 110.);
/// How it moves over the place: a little across, and back to it.
const OVER: [(i32, i32); 5] = [(2, 1), (3, 2), (1, 1), (-1, 0), (0, 0)];

/// How long it takes to get there.
pub fn lasts(from: Point, to: Point) -> Duration {
    TAKES + path(from, to).iter().map(|(_, stays)| *stays).sum::<Duration>()
}

/// Where the pointer goes, from `from` to `to`, and how long it stays at each
/// place.
pub fn path(from: Point, to: Point) -> Vec<(Point, Duration)> {
    let (across, down) = (f64::from(to.x - from.x), f64::from(to.y - from.y));
    let far = across.hypot(down);
    let along = |gone: f64| {
        let share = if far > 0. { gone / far } else { 1. };
        Point {
            x: from.x + (across * share).round() as i32,
            y: from.y + (down * share).round() as i32,
        }
    };
    let pulled = PULLED.min(far);
    let mut path: Vec<(Point, Duration)> = (1..=4)
        .map(|step| (along(pulled * f64::from(step) / 4.), STEP * 2))
        .collect();
    let steps = (far / APART).clamp(STEPS.0, STEPS.1) as u32;
    path.extend((1..=steps).map(|step| {
        let share = f64::from(step) / f64::from(steps);
        let eased = share * share * (3. - 2. * share);
        (along(pulled + (far - pulled) * eased), STEP)
    }));
    path.extend(OVER.map(|(across, down)| {
        let at = Point { x: to.x + across, y: to.y + down };
        (at, STEP * 3)
    }));
    path
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_pulled_first_and_moves_over_the_place_last() {
        let (from, to) = (Point { x: 100, y: 900 }, Point { x: 130, y: 200 });
        let path = path(from, to);
        assert!((path[0].0.y - from.y).abs() <= 3, "{:?}", path[0]);
        assert_eq!(path.last().map(|(at, _)| *at), Some(to));
        let apart = |one: Point, other: Point| {
            f64::from(one.x - other.x).hypot(f64::from(one.y - other.y))
        };
        let widest = path.windows(2).map(|two| apart(two[0].0, two[1].0)).fold(0., f64::max);
        assert!(widest < 30., "a jump of {widest}");
        let near = path.iter().filter(|(at, _)| apart(*at, to) <= 6.).count();
        assert!(near >= 6, "only {near} moves over it");
        let whole: Duration = path.iter().map(|(_, stays)| *stays).sum();
        assert!(whole < Duration::from_millis(1500), "{whole:?}");
    }

    #[test]
    fn a_place_it_is_at_already_is_fine() {
        let at = Point { x: 5, y: 5 };
        assert_eq!(path(at, at).last().map(|(at, _)| *at), Some(at));
    }
}
