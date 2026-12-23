//! Whatever comes, whenever it comes, nothing of the ball jumps.

use crate::life::{Fault, Life, Pose};
use crate::matter::{self, Sheet};
use crate::{Kind, Mood};

const KINDS: [Kind; 4] = [Kind::Drop, Kind::Veil, Kind::Mochi, Kind::Nebula];
const MOODS: [Mood; 11] = [
    Mood::Away,
    Mood::Waits,
    Mood::Listens,
    Mood::Thinks,
    Mood::Works,
    Mood::Speaks,
    Mood::Asks,
    Mood::Pleased,
    Mood::Tidies,
    Mood::Wrong,
    Mood::Sleeps,
];

struct Chance(u64);

impl Chance {
    fn next(&mut self) -> f32 {
        self.0 = self
            .0
            .wrapping_mul(0x5851_f42d_4c95_7f2d)
            .wrapping_add(0x1405_7b7e_f767_814f);
        ((self.0 >> 40) as f32) / 16_777_216.
    }

    fn one<T: Copy>(&mut self, of: &[T]) -> T {
        of[(self.next() * of.len() as f32) as usize % of.len()]
    }
}

/// How the frames of a screen come.
#[derive(Clone, Copy, Debug)]
enum Frames {
    /// So many a second.
    Every(f32),
    /// Late, early, and some of them missing.
    Uneven,
}

impl Frames {
    fn next(self, chance: &mut Chance) -> f32 {
        match self {
            Self::Every(rate) => 1. / rate,
            Self::Uneven => match chance.next() {
                x if x < 0.05 => 0.03 + 0.05 * chance.next(),
                x => 0.002 + 0.02 * x,
            },
        }
    }
}

/// A screen of the usual kinds, one that skips, and one so quick that what
/// changes at once has nowhere to hide: no part can go far in a thousandth of
/// a second.
const SCREENS: [Frames; 4] = [
    Frames::Every(60.),
    Frames::Every(165.),
    Frames::Every(1000.),
    Frames::Uneven,
];

/// The furthest a value went in one frame, for what it may.
#[derive(Debug, Default)]
struct Worst(f32, String);

impl Worst {
    fn see(
        &mut self,
        before: &Option<Pose>,
        after: &Option<Pose>,
        passed: f32,
        when: impl Fn() -> String,
    ) {
        let (Some(before), Some(after)) = (before, after) else {
            return;
        };
        let pairs = before.values().into_iter().zip(after.values());
        for ((name, from, fastest), (_, to, _)) in pairs {
            // Clocks are told in `f32` here: they round.
            let round = 1e-4 + to.abs() * 1e-6;
            let much = ((to - from).abs() - round).max(0.) / (fastest * passed);
            assert!(to.is_finite(), "{name} is {to}, {}", when());
            if much > self.0 {
                *self = Self(much, format!("{name} went from {from} to {to}, {}", when()));
            }
        }
    }

    fn is_smooth(&self) {
        assert!(self.0 <= 1., "{} times too fast: {}", self.0, self.1);
    }
}

/// How it stands, when there is something of it to see. Where it stood last
/// is no matter once it is gone: that nothing was left of it by then is for
/// the pictures to tell.
fn seen(life: &Life) -> Option<Pose> {
    (!life.is_away()).then(|| life.pose(1.))
}

/// A voice as it is told: now and then, in steps, any level after any other.
fn speaks(life: &mut Life, chance: &mut Chance) {
    if chance.next() < 0.3 {
        let loud = if chance.next() < 0.2 {
            0.
        } else {
            chance.next()
        };
        life.hears(loud, loud);
    }
}

fn settled(kind: Kind, mood: Mood, fault: Option<Fault>) -> Life {
    let mut life = Life::new(kind);
    life.fault = fault;
    life.feels(mood);
    for _ in 0..180 {
        life.lives(1. / 60.);
    }
    life
}

fn every_pair(kind: Kind, frames: Frames, fault: Option<Fault>) -> Worst {
    let mut worst = Worst::default();
    let mut chance = Chance(7);
    for from in MOODS {
        let start = settled(kind, from, fault);
        for to in MOODS {
            let mut life = start.clone();
            life.feels(to);
            let (mut age, mut before) = (0., seen(&start));
            while age < 1.6 {
                let passed = frames.next(&mut chance);
                speaks(&mut life, &mut chance);
                life.lives(passed);
                age += passed;
                let after = seen(&life);
                worst.see(&before, &after, passed, || {
                    format!("{kind:?}, {frames:?}, {age} s after {from:?} became {to:?}")
                });
                before = after;
            }
        }
    }
    worst
}

/// Told anything at any moment, many times a second, then left alone, and
/// again.
fn storm(kind: Kind, frames: Frames, seconds: f32, fault: Option<Fault>) -> Worst {
    let mut worst = Worst::default();
    let mut chance = Chance(kind as u64 + 11);
    let mut life = Life::new(kind);
    life.fault = fault;
    let (mut age, mut next, mut hurried) = (0., 0., true);
    let mut before = seen(&life);
    let mut said = String::new();
    while age < seconds {
        if age >= next {
            hurried = if chance.next() < 0.1 {
                !hurried
            } else {
                hurried
            };
            next = age + chance.next() * if hurried { 0.25 } else { 2.5 };
            let mood = chance.one(&MOODS);
            life.feels(mood);
            said = format!("{mood:?}");
            match chance.next() {
                x if x < 0.15 => life.is_pushed(),
                x if x < 0.3 => {
                    life.looks_at(Some((40. * x - 9., 9. * chance.next() - 4.)));
                }
                x if x < 0.4 => life.looks_at(None),
                x if x < 0.45 => life.keeps_still(true),
                x if x < 0.6 => life.keeps_still(false),
                x if x < 0.8 => life.is_pulled((60. * x - 42., 30. * chance.next() - 15.)),
                _ => life.is_pulled((0., 0.)),
            }
        }
        let passed = frames.next(&mut chance);
        speaks(&mut life, &mut chance);
        life.lives(passed);
        age += passed;
        let after = seen(&life);
        worst.see(&before, &after, passed, || {
            format!("{kind:?}, {frames:?}, at {age} s, told {said}")
        });
        before = after;
    }
    worst
}

#[test]
fn no_mood_makes_it_jump_whichever_came_before() {
    std::thread::scope(|scope| {
        for kind in KINDS {
            for frames in SCREENS {
                scope.spawn(move || every_pair(kind, frames, None).is_smooth());
            }
        }
    });
}

#[test]
fn nothing_told_at_any_moment_makes_it_jump() {
    std::thread::scope(|scope| {
        for kind in KINDS {
            for frames in SCREENS {
                scope.spawn(move || storm(kind, frames, 90., None).is_smooth());
            }
        }
    });
}

/// The faults of the mockup, put back one at a time: the tests above see
/// each of them.
#[test]
fn what_made_the_mockup_flicker_is_seen() {
    for (kind, fault) in [
        (Kind::Drop, Fault::ForgetsItsTurns),
        (Kind::Veil, Fault::BreathOfItsAge),
        (Kind::Nebula, Fault::CutsItsBlinks),
        (Kind::Drop, Fault::StartsAgain),
        (Kind::Veil, Fault::StartsAgain),
    ] {
        for (rate, much) in [(1000., 1.5), (165., 1.)] {
            let frames = Frames::Every(rate);
            let one = every_pair(kind, frames, Some(fault));
            let other = storm(kind, frames, 60., Some(fault));
            let worst = one.0.max(other.0);
            assert!(
                worst > much,
                "{kind:?}, {fault:?}: only {worst} times, {one:?} {other:?}"
            );
            println!("{kind:?}, {fault:?}, at {rate}: {worst} times");
        }
    }
}

/// What is on the screen: nothing, once it is away.
fn picture(life: &Life, small: f32) -> Vec<u8> {
    drawn(life, 24.5, small)
}

fn drawn(life: &Life, radius: f32, small: f32) -> Vec<u8> {
    let wide = (radius * 3.6) as usize;
    let middle = wide as f32 / 2.;
    let sheet = Sheet {
        wide,
        high: wide,
        x: middle,
        y: middle,
        radius,
        small,
        dark: true,
    };
    let mut out = vec![0; wide * wide * 4];
    if !life.is_away() {
        matter::draw(life.kind(), &life.pose(small), &sheet, 1., &mut out);
    }
    out
}

/// A pixel as it is seen, over black.
fn shown(pixel: &[u8; 4]) -> [f32; 4] {
    let [b, g, r, much] = pixel.map(|part| f32::from(part) / 255.);
    [b * much, g * much, r * much, much]
}

/// How far each pixel of a picture is from the same of another, from 0 to 1.
fn apart(before: &[u8], after: &[u8]) -> impl Iterator<Item = [f32; 4]> {
    let pixels = before
        .as_chunks::<4>()
        .0
        .iter()
        .zip(after.as_chunks::<4>().0);
    pixels.filter(|(a, b)| a != b).map(|(a, b)| {
        let (a, b) = (shown(a), shown(b));
        std::array::from_fn(|part| (a[part] - b[part]).abs())
    })
}

/// How much two pictures differ, from 0 to 1: the mean over all that is on
/// them.
fn change(before: &[u8], after: &[u8]) -> f32 {
    apart(before, after).flatten().sum::<f32>() / before.len() as f32
}

/// How much of the picture can change in so long. What changes it most is a
/// body that goes: its outline, 2 pi long, sweeps the way it goes, of the 13
/// squared radii of the picture. The fastest is the leap of a mochi, 24 radii
/// a second.
fn most(passed: f32) -> f32 {
    2. * std::f32::consts::PI * 24. / 13. * passed
}

/// The largest change between two frames, for what it may be.
fn drawn_storm(kind: Kind, frames: Frames, seconds: f32, fault: Option<Fault>) -> f32 {
    let mut chance = Chance(kind as u64 + 5);
    let mut life = settled(kind, Mood::Waits, fault);
    let (mut age, mut next, mut worst) = (0., 0., 0f32);
    let mut before = picture(&life, 1.);
    while age < seconds {
        if age >= next {
            next = age + 0.05 + 0.45 * chance.next();
            life.feels(chance.one(&MOODS));
        }
        let passed = frames.next(&mut chance);
        speaks(&mut life, &mut chance);
        life.lives(passed);
        age += passed;
        let after = picture(&life, 1.);
        // Each color rounds by up to one.
        let much = (change(&before, &after) - 1. / 255.).max(0.) / most(passed);
        worst = worst.max(much);
        before = after;
    }
    worst
}

#[test]
fn no_picture_jumps_from_the_one_before() {
    std::thread::scope(|scope| {
        for kind in KINDS {
            scope.spawn(move || {
                let worst = drawn_storm(kind, Frames::Every(165.), 12., None);
                println!("{kind:?}: {worst}");
                assert!(worst < 1., "{kind:?}: {worst}");
                let fine = drawn_storm(kind, Frames::Every(1000.), 2., None);
                println!("{kind:?}, closely: {fine}");
                assert!(fine < 1., "{kind:?}, closely: {fine}");
            });
        }
    });
}

#[test]
fn a_jump_is_seen_in_the_pictures() {
    for (kind, fault) in [
        (Kind::Drop, Fault::StartsAgain),
        (Kind::Veil, Fault::StartsAgain),
        (Kind::Nebula, Fault::ForgetsItsTurns),
    ] {
        let worst = drawn_storm(kind, Frames::Every(1000.), 3., Some(fault));
        println!("{kind:?}, {fault:?}: {worst}");
        assert!(worst > 1., "{kind:?}, {fault:?}: {worst}");
    }
}

/// The furthest a pixel goes at once within `passed`. What goes there little
/// by little comes from nearer and nearer as less and less time passes; what
/// jumps doesn't.
fn jump(life: &Life, before: &[u8], radius: f32, passed: f32) -> (f32, f32) {
    let mut after = life.clone();
    after.lives(passed);
    let after = drawn(&after, radius, 1.);
    let far = apart(before, &after).flatten().fold(0., f32::max);
    // The fastest edge goes a hundredth of a pixel in the shortest time.
    if far < 0.08 || passed < 2e-5 {
        return (far, passed);
    }
    let one = jump(life, before, radius, passed / 2.);
    let mut midway = life.clone();
    midway.lives(passed / 2.);
    let before = drawn(&midway, radius, 1.);
    let other = jump(&midway, &before, radius, passed / 2.);
    if one.0 > other.0 { one } else { other }
}

/// Not only is there little that changes from a frame to the next: no pixel
/// of it, be it of an eye or of a star, goes there at once. In the pill it is
/// of the first size on a screen at 125 %, of the second on a Mac.
#[test]
fn no_pixel_jumps() {
    std::thread::scope(|scope| {
        for (kind, radius) in KINDS
            .into_iter()
            .flat_map(|kind| [(kind, 17.5), (kind, 28.)])
        {
            scope.spawn(move || {
                let mut chance = Chance(kind as u64 + 21);
                let mut life = settled(kind, Mood::Waits, None);
                let mut worst = (0f32, String::new());
                let mut told = Mood::Waits;
                for frame in 0..600 {
                    if frame % 30 == 0 {
                        told = chance.one(&MOODS);
                        life.feels(told);
                    }
                    speaks(&mut life, &mut chance);
                    let before = drawn(&life, radius, 1.);
                    let (far, within) = jump(&life, &before, radius, 1. / 60.);
                    if far > worst.0 {
                        worst = (far, format!("frame {frame}, {told:?}, within {within} s"));
                    }
                    life.lives(1. / 60.);
                }
                println!("{kind:?}, {radius}: {worst:?}");
                assert!(worst.0 < 0.08, "{kind:?}, {radius}: {worst:?}");
            });
        }
    });
}

/// What holds it holds all of it: nothing is cut at its edges.
#[test]
fn nothing_of_it_is_out_of_its_reach() {
    const RADIUS: f32 = 12.;
    std::thread::scope(|scope| {
        for kind in KINDS {
            scope.spawn(move || {
                let mut chance = Chance(kind as u64 + 31);
                let mut life = settled(kind, Mood::Tidies, None);
                for frame in 0..4000 {
                    if frame % 40 == 0 {
                        life.feels(chance.one(&MOODS));
                        life.is_pulled((30. * chance.next() - 15., 0.));
                    }
                    speaks(&mut life, &mut chance);
                    life.lives(1. / 60.);
                    if life.is_away() {
                        continue;
                    }
                    let [left, right, low, high] = life.reach().map(|at| at * RADIUS);
                    let wide = (RADIUS * 6.) as usize;
                    let sheet = Sheet {
                        wide,
                        high: wide,
                        x: RADIUS * 3.,
                        y: RADIUS * 3.,
                        radius: RADIUS,
                        small: 1.,
                        dark: true,
                    };
                    let mut out = vec![0; wide * wide * 4];
                    matter::draw(kind, &life.pose(1.), &sheet, 1., &mut out);
                    for (at, pixel) in out.as_chunks::<4>().0.iter().enumerate() {
                        let x = (at % wide) as f32 + 0.5 - sheet.x;
                        let y = sheet.y - (at / wide) as f32 - 0.5;
                        let out = x < left - 0.5 || x > right + 0.5;
                        let out = out || y < low - 0.5 || y > high + 0.5;
                        assert!(
                            !out || pixel[3] <= 2,
                            "{kind:?}, frame {frame}: {pixel:?} at {x}, {y}, {left} {right} {low} {high}"
                        );
                    }
                }
            });
        }
    });
}

/// It stays on for days: its clocks must be as fine then as at first.
#[test]
fn it_is_as_smooth_after_a_year() {
    std::thread::scope(|scope| {
        for kind in KINDS {
            scope.spawn(move || {
                let mut young = settled(kind, Mood::Thinks, None);
                let mut old = young.clone();
                old.grows_old(365. * 24. * 3600.);
                let mut worst = Worst::default();
                let mut changes = [0.; 2];
                for (life, all) in [&mut young, &mut old].into_iter().zip(&mut changes) {
                    let mut before = (seen(life), picture(life, 0.));
                    for _ in 0..200 {
                        life.lives(1. / 165.);
                        let after = (seen(life), picture(life, 0.));
                        worst.see(&before.0, &after.0, 1. / 165., || format!("{kind:?}, old"));
                        *all += change(&before.1, &after.1);
                        before = after;
                    }
                }
                let [young, old] = changes;
                println!("{kind:?}: {young} when young, {old} when old");
                assert!(
                    old < young * 1.5 && old > young * 0.5,
                    "{kind:?}: {old} for {young}"
                );
            });
        }
    });
}

/// Hours of it, seen now and then: it is never crushed, blown up nor lost.
#[test]
fn it_keeps_its_shape_for_hours() {
    std::thread::scope(|scope| {
        for kind in KINDS {
            scope.spawn(move || {
                let mut chance = Chance(3);
                let mut life = Life::new(kind);
                for turn in 0..1500 {
                    life.feels(chance.one(&MOODS));
                    for _ in 0..40 {
                        speaks(&mut life, &mut chance);
                        life.lives(0.1);
                    }
                    let Some(pose) = seen(&life) else { continue };
                    let place = [pose.x, pose.y, pose.shear, pose.roll, pose.yaw, pose.pitch];
                    assert!(
                        place.iter().all(|at| at.abs() < 1.),
                        "{kind:?}, {turn}: {pose:?}"
                    );
                    let size = [pose.wide, pose.tall];
                    assert!(
                        size.iter().all(|at| (0.5..1.7).contains(at)),
                        "{kind:?}, {turn}: {pose:?}"
                    );
                }
            });
        }
    });
}

/// How many of its pixels are plainly not as they were, in the pill, on a
/// screen at 125 %.
fn moved(life: &Life, before: &[u8]) -> usize {
    apart(before, &drawn(life, 17.5, 1.))
        .filter(|parts| parts.iter().any(|part| *part > 0.1))
        .count()
}

/// Quiet, it isn't taken for one that hangs: for as long as that lasts, it is
/// plainly seen to move every few seconds.
#[test]
fn asleep_it_is_seen_to_live() {
    std::thread::scope(|scope| {
        for kind in KINDS {
            scope.spawn(move || {
                let mut life = settled(kind, Mood::Waits, None);
                life.feels(Mood::Sleeps);
                let mut least = usize::MAX;
                // The first minutes, then hours later.
                for later in [0., 3. * 3600.] {
                    for _ in 0..(later * 10.) as u32 {
                        life.lives(0.1);
                    }
                    for _ in 0..20 {
                        let before = drawn(&life, 17.5, 1.);
                        let mut most = 0;
                        for _ in 0..80 {
                            life.lives(0.05);
                            most = most.max(moved(&life, &before));
                        }
                        least = least.min(most);
                    }
                }
                println!("{kind:?}: {least} pixels in four seconds");
                assert!(least > 60, "{kind:?}: only {least} pixels");
            });
        }
    });
}

#[test]
fn its_head_sinks_and_is_up_again_and_letters_leave_it() {
    for kind in KINDS {
        let mut life = settled(kind, Mood::Waits, None);
        life.feels(Mood::Sleeps);
        let upright = |pose: &Pose| pose.roll.abs() < 0.03;
        let (mut sinks, mut down, mut zeds) = (0, false, 0);
        for _ in 0..60 * 60 {
            life.lives(1. / 60.);
            let pose = life.pose(1.);
            if pose.roll.abs() > 0.1 {
                down = true;
            } else if down && upright(&pose) {
                (sinks, down) = (sinks + 1, false);
            }
            zeds += u32::from(pose.zeds.iter().any(|zed| zed.much > 0.5));
        }
        assert!(
            (4..15).contains(&sinks),
            "{kind:?}: {sinks} times in a minute"
        );
        assert!(zeds > 600, "{kind:?}: there for {zeds} frames");
    }
}

/// Its eyes are open and its head is up before one has said a word.
#[test]
fn it_wakes_at_once() {
    for kind in KINDS {
        for slept in [0.4, 3., 5.5, 30.] {
            for mood in [Mood::Waits, Mood::Listens] {
                let mut life = settled(kind, Mood::Waits, None);
                let open = life.pose(1.).left[1];
                life.feels(Mood::Sleeps);
                for _ in 0..(slept * 60.) as u32 {
                    life.lives(1. / 60.);
                }
                life.feels(mood);
                let mut opened = None;
                for frame in 0..90 {
                    life.lives(1. / 60.);
                    let pose = life.pose(1.);
                    if opened.is_none() && pose.left[1] > 0.8 * open {
                        opened = Some(frame);
                    }
                }
                let when = format!("{kind:?}, {mood:?} after {slept} s");
                assert!(opened.is_some_and(|frame| frame < 24), "{when}: {opened:?}");
                assert!(
                    life.pose(1.).zeds.iter().all(|zed| zed.much < 0.1),
                    "{when}: it still snores"
                );
            }
        }
    }
}

/// Under reduced motion it is told from one that is awake, and is still.
#[test]
fn kept_still_it_is_asleep_all_the_same() {
    for kind in KINDS {
        let mut life = settled(kind, Mood::Waits, None);
        life.keeps_still(true);
        life.feels(Mood::Sleeps);
        for _ in 0..240 {
            life.lives(1. / 60.);
        }
        let (before, pose) = (drawn(&life, 17.5, 1.), life.pose(1.));
        assert_eq!(
            pose.zeds.iter().filter(|zed| zed.much > 0.9).count(),
            2,
            "{kind:?}"
        );
        assert!(pose.roll.abs() > 0.1, "{kind:?}");
        for _ in 0..600 {
            life.lives(1. / 60.);
        }
        assert_eq!(moved(&life, &before), 0, "{kind:?}");
    }
}

/// Two of them that touch are no letters any more.
#[test]
fn its_letters_keep_apart() {
    for kind in KINDS {
        for still in [false, true] {
            let mut life = settled(kind, Mood::Waits, None);
            life.keeps_still(still);
            life.feels(Mood::Sleeps);
            for frame in 0..120 * 60 {
                life.lives(1. / 60.);
                let zeds = life.pose(1.).zeds;
                let seen: Vec<_> = zeds.iter().filter(|zed| zed.much > 0.1).collect();
                for (at, one) in seen.iter().enumerate() {
                    for other in &seen[at + 1..] {
                        // Half of each, with its thickness.
                        let both = 1.27 * (one.size + other.size);
                        let apart = (one.x - other.x).abs().max((one.y - other.y).abs());
                        assert!(
                            apart > both,
                            "{kind:?}, still: {still}, frame {frame}: {apart} of {both}"
                        );
                    }
                }
            }
        }
    }
}
