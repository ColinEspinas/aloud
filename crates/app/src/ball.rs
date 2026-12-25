//! Where the ball is: in its bar, beside the agent's pointer while it works,
//! or in front of what it writes on the screen. It is one thing for all the
//! windows, which draw it where this says.
//!
//! It goes from one place to another on a curve, and what it goes to may move
//! meanwhile: its way is worked out from the place it goes to, so that it
//! always lands on it. Sent elsewhere on its way, it turns from where it is
//! at the speed it has.
//!
//! No window can draw it everywhere. Near the bar, the bar and the sheets over
//! the screens each draw a share of it, at the same spot, that make it whole
//! together: it is never missing, nor seen twice.

use crate::{
    dot::{Dot, Dotted},
    motion::{How, Value},
    orb::Orb,
};
use conversation::settings::Orb as Kind;
use fndn::motion::CubicBezier;
use screen::machine::Area;
use std::time::{Duration, Instant};

/// A place of the desktop, in its pixels, between two of them too.
pub type Spot = (f32, f32);

/// Where it is wanted.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Seat {
    /// In its place in the bar.
    #[default]
    Bar,
    /// At work, beside the agent's pointer, which is there.
    Pointer(Spot),
    /// In front of what it writes: its middle, and how wide it is.
    Writing(Spot, f32),
}

impl Seat {
    /// Whether it is the same seat, wherever that is now.
    fn is_as(&self, other: &Self) -> bool {
        std::mem::discriminant(self) == std::mem::discriminant(other)
    }
}

/// Where it is now, in the pixels of the desktop.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Where {
    pub middle: Spot,
    pub across: f32,
    /// How fast it goes, in its own widths a second.
    pub pull: Spot,
}

/// What it says beside it while it is out of its bar.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Says {
    /// Who said it, when it is someone else than the user: it is before the
    /// words.
    pub who: Option<String>,
    pub text: String,
    /// How many of the last words aren't sure yet.
    pub unsure: usize,
    /// It is under way: a light goes over the words.
    pub shimmers: bool,
}

/// Its middle from the tip of the pointer, and how wide it is there, in
/// points.
const BESIDE: Spot = (24., 32.);
const SMALL: f32 = 20.;
/// The room it keeps from the edges of the screen, with its light.
const EDGE: f32 = 20.;
/// How it follows what it sits beside.
const TRAILS: How = How::Spring {
    swing: 0.3,
    hold: 0.8,
};
/// How long the sheets are kept once it is home, for the bar to have drawn it.
const SHARED: Duration = Duration::from_millis(80);
/// How long before it comes to a screen the sheet over it is drawn.
const SOON: Duration = Duration::from_millis(40);
/// How close to the bar it is all the bar's, its body being about to touch it,
/// and over how much more the bar and the sheets share it, in points.
const TOUCHES: f32 = 12.;
const HANDS: f32 = 56.;
/// How far its body and its light go from its middle, in its own widths.
const BODY: f32 = 0.7;
pub const LIGHT: f32 = 1.6;
/// How long before it lands it is taken as there, and the bar makes room for
/// it.
const LANDS: Duration = Duration::from_millis(110);
const NEARS: Duration = Duration::from_millis(230);
/// What is asked this close to a frame is asked for it.
const FRAME: Duration = Duration::from_millis(4);
/// How far from one frame of the screen to the next a window can be, and still
/// draw what the one before it drew: further when it did the last time, for it
/// not to go from one to the other.
const FOLLOWS: f32 = 0.7;
const JOINS: f32 = 0.5;
/// How far apart the frames of a screen are, at least and at most.
const FASTEST: Duration = Duration::from_millis(3);
const SLOWEST: Duration = Duration::from_millis(17);

/// A window that draws it: the bar's, or the sheet over the screen that
/// begins there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Window {
    Bar,
    Sheet(i32, i32),
}

/// Its middle and its width.
type Three = [f32; 3];

fn each(a: Three, b: Three, of: impl Fn(f32, f32) -> f32) -> Three {
    std::array::from_fn(|at| of(a[at], b[at]))
}

/// A way to where it goes, as how far it still is from it.
#[derive(Clone, Copy, Debug)]
struct Flight {
    since: Instant,
    over: Duration,
    curve: CubicBezier,
    /// How far it was as it set off, and how fast it went, a second.
    from: Three,
    speed: Three,
    /// How far out of the straight line it goes, halfway.
    bow: f32,
}

impl Flight {
    fn new(how: How, from: Three, speed: Three, scale: f32, now: Instant) -> Self {
        let How::Over(over, curve) = how else {
            unreachable!("it flies over a time")
        };
        let far = from[0].hypot(from[1]);
        // Across a wide screen at the same pace, it would only flash by.
        let more = ((far / scale.max(0.1) - 700.) * 0.11).clamp(0., 260.);
        let bow = (far * 0.16).min(60. * scale) * (-from[0] / (40. * scale)).tanh();
        Self {
            since: now,
            over: over + Duration::from_secs_f32(more / 1000.),
            curve,
            from,
            speed,
            bow,
        }
    }

    fn left(&self, now: Instant) -> Duration {
        (self.since + self.over).saturating_duration_since(now)
    }

    fn at(&self, seconds: f32) -> Three {
        let over = self.over.as_secs_f32();
        let share = (seconds / over).clamp(0., 1.);
        let gone = self.curve.ease(share);
        // What is left of the speed it had dies out on the way.
        let carried = over * share * (1. - share).powi(3);
        let mut at = each(self.from, self.speed, |from, speed| {
            from * (1. - gone) + speed * carried
        });
        let far = self.from[0].hypot(self.from[1]).max(1.);
        let out = (std::f32::consts::PI * gone).sin() * self.bow;
        // To the side of the way it goes.
        at[0] += self.from[1] / far * out;
        at[1] -= self.from[0] / far * out;
        at
    }

    /// How far it still is, and how fast that changes, a second.
    fn now(&self, now: Instant) -> (Three, Three) {
        const STEP: f32 = 5e-4;
        let gone = now.saturating_duration_since(self.since).as_secs_f32();
        let (before, after) = ((gone - STEP).max(0.), gone + STEP);
        let speed = each(self.at(before), self.at(after), |from, to| {
            (to - from) / (after - before)
        });
        (self.at(gone), speed)
    }
}

pub struct Ball {
    pub orb: Orb,
    /// What it has at its side, whoever draws it.
    pub dot: Dotted,
    /// What it says while it is out, for the sheet that draws it.
    pub says: Says,
    /// Its place in the bar at any instant, and how wide it is there.
    bar: Box<dyn FnMut(Instant) -> (Spot, f32)>,
    /// What the bar covers, and what its window does: the left, the top, the
    /// right and the bottom.
    covers: Option<[f32; 4]>,
    window: Option<[f32; 4]>,
    /// Where it is wanted, and where it is or goes: it only leaves the bar
    /// once another window has it.
    seat: Seat,
    follows: Seat,
    flight: Option<Flight>,
    /// Its place out of the bar, which goes after the pointer's.
    out: [Value; 3],
    scale: f32,
    /// What it stays in, when it is known.
    room: Option<Area>,
    still: bool,
    /// How much of it the bar draws at that instant, the same for all.
    share: Option<(Instant, f32)>,
    /// Since when the sheets have it, and the bar.
    sheets: Option<Instant>,
    home: Option<Instant>,
    /// There is no bar to draw it.
    put_away: bool,
    /// The last instant it was drawn at, and by which windows.
    frame: Option<Instant>,
    drew: Vec<Window>,
    /// When each window last drew, and whether it was what another had.
    turns: Vec<(Window, Instant, bool)>,
    /// How far apart the frames of the screen are, as they are seen to come.
    every: Duration,
}

impl Ball {
    pub fn new(kind: Kind) -> Self {
        Self {
            orb: Orb::new(kind),
            dot: Dotted::default(),
            says: Says::default(),
            bar: Box::new(|_| ((0., 0.), 28.)),
            covers: None,
            window: None,
            seat: Seat::Bar,
            follows: Seat::Bar,
            flight: None,
            out: [Value::new(0.); 3],
            scale: 1.,
            room: None,
            still: false,
            share: None,
            sheets: None,
            home: None,
            put_away: false,
            frame: None,
            drew: Vec::new(),
            turns: Vec::new(),
            every: SLOWEST,
        }
    }

    /// Its place in a bar that doesn't move.
    #[cfg(any(test, feature = "pictures"))]
    pub fn bar_is(&mut self, middle: Spot, across: f32) {
        self.bar_goes(move |_| (middle, across));
    }

    /// Told by the bar each time it is drawn: where it has the ball from now
    /// on, and how wide. The bar moves as the ball comes to it: a window that
    /// draws before the bar does has it at the very same place.
    pub fn bar_goes(&mut self, place: impl FnMut(Instant) -> (Spot, f32) + 'static) {
        self.bar = Box::new(place);
    }

    /// What the bar covers of the desktop, from its left and its top to its
    /// right and its bottom. A window under it can't show the ball there: the
    /// bar draws it as long as it is over it.
    pub fn bar_covers(&mut self, covers: [f32; 4]) {
        self.covers = Some(covers);
    }

    /// What the bar covers, as it was last told.
    pub fn covered(&self) -> Option<[f32; 4]> {
        self.covers.filter(|_| !self.put_away)
    }

    /// What the window of the bar covers: it can't draw it further.
    pub fn bar_reaches(&mut self, window: Option<[f32; 4]>) {
        self.window = window;
    }

    /// The bar is hidden, or shown again: hidden, it doesn't wait for it to
    /// draw the ball.
    pub fn bar_is_away(&mut self, away: bool) {
        self.put_away = away;
    }

    /// The screen it is wanted on: what is left free of it, and its scale.
    pub fn is_on(&mut self, room: Area, scale: f32) {
        (self.room, self.scale) = (Some(room), scale);
    }

    /// Something goes on beside the conversation, or nothing does.
    pub fn has(&mut self, dot: Option<Dot>, now: Instant) {
        self.dot.is(dot, self.still, now);
    }

    /// Under reduced motion, it is at once where it goes.
    pub fn keeps_still(&mut self, still: bool) {
        self.still = still;
        self.orb.keeps_still(still);
    }

    /// Sends it to `seat`, or lets it follow a seat that moves.
    pub fn goes_to(&mut self, seat: Seat, now: Instant) {
        let now = self.drawn_at(now);
        self.seat = seat;
        if seat.is_as(&self.follows) {
            if let Some(place) = self.place(seat) {
                for (value, to) in self.out.iter_mut().zip(place) {
                    if self.still {
                        value.set(to);
                    } else {
                        value.go(to, TRAILS, now);
                    }
                }
            }
        } else if self.follows != Seat::Bar || self.sheets.is_some() {
            self.sets_off(now);
        }
    }

    /// Where the seat is, out of the bar.
    fn place(&self, seat: Seat) -> Option<Three> {
        match seat {
            Seat::Bar => None,
            Seat::Writing((x, y), across) => Some([x, y, across]),
            Seat::Pointer(at) => {
                let long = |points: f32| points * self.scale;
                let (mut x, mut y) = (at.0 + long(BESIDE.0), at.1 + long(BESIDE.1));
                if let Some(room) = self.room {
                    // On its other side at the edge of the screen.
                    if x > (room.x + room.width) as f32 - long(EDGE) {
                        x = at.0 - long(BESIDE.0);
                    }
                    if y > (room.y + room.height) as f32 - long(EDGE) {
                        y = at.1 - long(BESIDE.0);
                    }
                }
                Some([x, y, long(SMALL)])
            }
        }
    }

    /// Leaves for the seat it is wanted in.
    fn sets_off(&mut self, now: Instant) {
        let (at, speed) = self.now(now);
        self.follows = self.seat;
        if let Some(place) = self.place(self.seat) {
            self.out = place.map(Value::new);
            self.home = None;
        }
        let to = self.target(now).0;
        let how = if self.seat == Seat::Bar {
            How::BACK
        } else {
            How::AWAY
        };
        self.flight = (!self.still)
            .then(|| Flight::new(how, each(at, to, |at, to| at - to), speed, self.scale, now));
    }

    pub fn seat(&self) -> Seat {
        self.seat
    }

    /// The place it goes to, and how fast that one moves.
    fn target(&mut self, now: Instant) -> (Three, Three) {
        if self.follows == Seat::Bar {
            let ((x, y), across) = (self.bar)(now);
            ([x, y, across], [0.; 3])
        } else {
            (
                std::array::from_fn(|at| self.out[at].value(now)),
                std::array::from_fn(|at| self.out[at].speed(now)),
            )
        }
    }

    fn now(&mut self, now: Instant) -> (Three, Three) {
        let (to, moves) = self.target(now);
        let Some(flight) = self.flight else {
            return (to, moves);
        };
        let (left, speed) = flight.now(now);
        (
            each(to, left, |to, left| to + left),
            each(moves, speed, |moves, speed| moves + speed),
        )
    }

    /// The instant `by` is to be drawn at, asked each time it is. The windows
    /// draw one after the other what is seen together: it is the same for
    /// all of them, until one of them draws again.
    ///
    /// What moves is worked out from it: one window has it go by as much from
    /// each of its frames to the next, however long the others take.
    pub fn begins(&mut self, by: Window, now: Instant) -> Instant {
        let turn = self.turns.iter().position(|(window, ..)| *window == by);
        let followed = turn.is_some_and(|turn| self.turns[turn].2);
        if let Some(turn) = turn {
            let gap = now.saturating_duration_since(self.turns[turn].1);
            if gap >= FASTEST {
                let gap = gap.min(SLOWEST);
                // The closest two are: a window may leave some out.
                self.every = if gap < self.every { gap } else { self.every + (gap - self.every) / 16 };
            }
        }
        let far = self.every.mul_f32(if followed { FOLLOWS } else { JOINS });
        let taken = self.frame.filter(|frame| {
            now == *frame || now > *frame && now - *frame < far && !self.drew.contains(&by)
        });
        if taken.is_none() {
            self.drew.clear();
            self.frame = Some(now);
        }
        self.drew.push(by);
        let is = (by, now, taken.is_some());
        match turn {
            Some(turn) => self.turns[turn] = is,
            None => self.turns.push(is),
        }
        taken.unwrap_or(now)
    }

    /// The instant of the frame that is being drawn, when one is: told of
    /// something between two windows, it stays the same for both.
    fn drawn_at(&self, now: Instant) -> Instant {
        self.frame
            .filter(|frame| now >= *frame && now - *frame < FRAME)
            .unwrap_or(now)
    }

    /// The instant every window draws it at, for one frame.
    fn frame(&mut self, now: Instant) -> Instant {
        let now = self.drawn_at(now);
        self.frame = Some(now);
        now
    }

    fn seen(&mut self, now: Instant) -> Where {
        let ([x, y, across], [right, down, _]) = self.now(now);
        let across = across.max(1.);
        Where {
            middle: (x, y),
            across,
            pull: (right / across, down / across),
        }
    }

    /// Where the sheets over the screens draw it: asking for it tells that
    /// they do.
    pub fn at(&mut self, now: Instant) -> Where {
        let now = self.frame(now);
        self.lands(now);
        if self.is_out() {
            let since = *self.sheets.get_or_insert(now);
            if !self.seat.is_as(&self.follows) && now >= since {
                self.sets_off(now);
            }
        }
        self.seen(now)
    }

    /// Where it is, whoever draws it: its middle, and how wide it is.
    pub fn place_now(&mut self, now: Instant) -> (Spot, f32) {
        let now = self.drawn_at(now);
        let at = self.seen(now);
        (at.middle, at.across)
    }

    /// How far from its middle it is seen, now and in the next few frames: a
    /// sheet it comes to has to be drawing by then.
    pub fn reach(&mut self, now: Instant) -> f32 {
        let now = self.drawn_at(now);
        let Where { across, pull, .. } = self.seen(now);
        across * (LIGHT + pull.0.hypot(pull.1) * SOON.as_secs_f32())
    }

    /// Where the bar draws it, when it has it.
    pub fn in_bar(&mut self, now: Instant) -> Option<Where> {
        let now = self.frame(now);
        self.lands(now);
        let share = self.bar_share(now);
        let near = self.flight.is_none_or(|flight| flight.left(now) <= LANDS);
        if self.follows == Seat::Bar && near && share >= 1. {
            self.home.get_or_insert(now);
        } else {
            self.home = None;
        }
        if share <= 0. {
            return None;
        }
        if self.still {
            let (middle, across) = (self.bar)(now);
            return Some(Where {
                middle,
                across,
                pull: (0., 0.),
            });
        }
        Some(self.seen(now))
    }

    /// How much of it the bar draws, from 0 to 1. It only depends on where the
    /// ball is: with all of it drawn by both, its light would be twice as
    /// strong, and under the bar the sheets can't show it.
    pub fn bar_share(&mut self, now: Instant) -> f32 {
        let now = self.frame(now);
        if let Some((_, share)) = self.share.filter(|(at, _)| *at == now) {
            return share;
        }
        let share = self.bar_has(now);
        self.share = Some((now, share));
        share
    }

    /// And the sheets.
    pub fn sheet_share(&mut self, now: Instant) -> f32 {
        // At once from one place to the other, it is whole in both.
        if self.still && self.follows != Seat::Bar {
            return 1.;
        }
        1. - self.bar_share(now)
    }

    fn bar_has(&mut self, now: Instant) -> f32 {
        let Some(since) = self.sheets else { return 1. };
        if self.put_away {
            return 0.;
        }
        if self.still {
            let stays = now.saturating_duration_since(since) < SHARED;
            return f32::from(self.follows == Seat::Bar || stays);
        }
        let Where { middle: (x, y), across, .. } = self.seen(now);
        let [left, top, right, bottom] = self.covers.unwrap_or_else(|| {
            let (x, y) = (self.bar)(now).0;
            [x, y, x, y]
        });
        let far = (left - x).max(x - right).max(0.).hypot((top - y).max(y - bottom).max(0.));
        let far = (far - across * BODY) / self.scale;
        let touches = ((TOUCHES - far) / TOUCHES).clamp(0., 1.);
        let near = ((TOUCHES + HANDS - far) / HANDS).clamp(0., 1.);
        let within = self.window.map_or(1., |[left, top, right, bottom]| {
            let inside = (x - left).min(right - x).min(y - top).min(bottom - y);
            ((inside - across * LIGHT) / self.scale / TOUCHES).clamp(0., 1.)
        });
        touches.max(near.min(within))
    }

    /// Takes in that it arrived.
    fn lands(&mut self, now: Instant) {
        if self.flight.is_some_and(|flight| flight.left(now).is_zero()) {
            self.flight = None;
        }
        let comes = self.follows == Seat::Bar && self.seat == Seat::Bar;
        let kept = self
            .home
            .is_some_and(|since| now.saturating_duration_since(since) >= SHARED);
        if comes && (kept || self.put_away && self.flight.is_none()) {
            self.sheets = None;
        }
    }

    /// Whether the bar draws it, or some of it.
    pub fn is_in_bar(&self) -> bool {
        self.sheets.is_none() || self.share.is_none_or(|(_, share)| share > 0.)
    }

    /// Whether the sheets over the screens draw it.
    pub fn is_out(&self) -> bool {
        self.seat != Seat::Bar || self.follows != Seat::Bar || self.sheets.is_some()
    }

    /// Whether the bar keeps its place for it: it is there, or about to be.
    pub fn is_home(&self, now: Instant) -> bool {
        self.follows == Seat::Bar && self.flight.is_none_or(|flight| flight.left(now) <= NEARS)
    }

    /// Whether it is beside the pointer, or about to be: it says there what
    /// it does.
    pub fn tells(&self, now: Instant) -> bool {
        matches!(
            (self.seat, self.follows),
            (Seat::Pointer(_), Seat::Pointer(_))
        ) && self.flight.is_none_or(|flight| flight.left(now) <= LANDS)
    }

    /// Whether it is on its way.
    pub fn moves(&self) -> bool {
        self.flight.is_some()
            || !self.seat.is_as(&self.follows)
            || self.follows == Seat::Bar && self.sheets.is_some()
            || self.follows != Seat::Bar && self.out.iter().any(Value::moves)
    }
}

/// What may call it, the first first.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Calls {
    /// There is a question, or something is wrong: it is told at home.
    pub needed: bool,
    /// Something is written on the screen, with this place in front of it.
    pub written: Option<(Spot, f32)>,
    /// The agent's pointer is at work there.
    pub pointer: Option<Spot>,
}

/// How long the work rests before it goes home: small acts one after the
/// other don't make it go back and forth.
const RESTS: Duration = Duration::from_millis(700);

/// Says which seat it takes.
#[derive(Clone, Copy, Debug, Default)]
pub struct Decides {
    /// Where the pointer last worked, and when.
    worked: Option<(Spot, Instant)>,
}

impl Decides {
    pub fn seat(&mut self, calls: Calls, now: Instant) -> Seat {
        if calls.needed {
            self.worked = None;
            return Seat::Bar;
        }
        if let Some((at, across)) = calls.written {
            self.worked = None;
            return Seat::Writing(at, across);
        }
        if let Some(at) = calls.pointer {
            self.worked = Some((at, now));
        }
        match self.worked {
            Some((at, last)) if now.saturating_duration_since(last) < RESTS => Seat::Pointer(at),
            _ => Seat::Bar,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOME: Spot = (900., 30.);

    /// Numbers that look like chance, the same each time.
    struct Dice(u32);

    impl Dice {
        fn roll(&mut self, sides: u32) -> u32 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 17;
            self.0 ^= self.0 << 5;
            self.0 % sides
        }
    }

    fn later(since: Instant, millis: f32) -> Instant {
        since + Duration::from_secs_f32(millis / 1000.)
    }

    /// One the bar has drawn already.
    fn ball(now: Instant) -> Ball {
        let mut ball = Ball::new(Kind::default());
        ball.bar_is(HOME, 28.);
        ball.in_bar(now);
        ball
    }

    #[test]
    fn what_needs_the_user_comes_first() {
        let now = Instant::now();
        let all = Calls {
            needed: true,
            written: Some(((5., 5.), 40.)),
            pointer: Some((9., 9.)),
        };
        let mut decides = Decides::default();
        assert_eq!(decides.seat(all, now), Seat::Bar);
        let written = Calls {
            needed: false,
            ..all
        };
        assert_eq!(decides.seat(written, now), Seat::Writing((5., 5.), 40.));
        let works = Calls {
            written: None,
            ..written
        };
        assert_eq!(decides.seat(works, now), Seat::Pointer((9., 9.)));
        // Between two acts it stays, then goes home.
        let rests = Calls::default();
        assert_eq!(
            decides.seat(rests, later(now, 400.)),
            Seat::Pointer((9., 9.))
        );
        assert_eq!(
            decides.seat(works, later(now, 500.)),
            Seat::Pointer((9., 9.))
        );
        assert_eq!(
            decides.seat(rests, later(now, 1100.)),
            Seat::Pointer((9., 9.))
        );
        assert_eq!(decides.seat(rests, later(now, 1300.)), Seat::Bar);
        // A question doesn't wait, and it doesn't go back after it by itself.
        decides.seat(works, later(now, 2000.));
        assert_eq!(decides.seat(all, later(now, 2010.)), Seat::Bar);
        assert_eq!(decides.seat(rests, later(now, 2020.)), Seat::Bar);
    }

    #[test]
    fn it_leaves_once_a_sheet_has_it_and_lands_beside_the_pointer() {
        let start = Instant::now();
        let mut ball = ball(start);
        ball.goes_to(Seat::Pointer((300., 500.)), start);
        // No sheet is there yet: it waits in its bar.
        let waits = later(start, 300.);
        assert_eq!(ball.in_bar(waits).map(|at| at.middle), Some(HOME));
        assert!(ball.is_out() && ball.is_in_bar());
        ball.at(later(start, 310.));
        let lands = later(start, 310. + 460. + 40.);
        assert_eq!(ball.at(lands).middle, (324., 532.));
        assert_eq!(ball.in_bar(lands), None);
        assert!(!ball.moves());
        // Home again, the bar takes it over before the sheets let go of it.
        ball.goes_to(Seat::Bar, lands);
        let back = later(start, 310. + 500. + 440.);
        assert_eq!(ball.at(back).middle, HOME);
        assert!(ball.is_out());
        assert_eq!(ball.in_bar(back).map(|at| at.middle), Some(HOME));
        ball.in_bar(later(back, 90.));
        assert!(!ball.is_out() && !ball.moves());
    }

    #[test]
    fn it_never_jumps_nor_goes_missing() {
        for seed in 1..60u32 {
            let mut dice = Dice(seed.wrapping_mul(2_654_435_761));
            let start = Instant::now();
            let mut ball = ball(start);
            let mut bar = HOME;
            let mut seat = Seat::Bar;
            let mut time = 0.;
            let mut was: Option<(Spot, f32)> = None;
            // The sheets take a while to be there, the first time.
            let mut opens = f32::MAX;
            for _ in 0..3000 {
                let gone = match seed % 3 {
                    0 => 1000. / 60.,
                    1 => 1000. / 165.,
                    _ => 4.1 + dice.roll(40) as f32,
                };
                time += gone;
                let now = later(start, time);
                if dice.roll(40) == 0 {
                    let pointer = (dice.roll(3400) as f32, 60. + dice.roll(1300) as f32);
                    seat = match dice.roll(4) {
                        0 => Seat::Bar,
                        1 => Seat::Writing((900., 500.), 44.),
                        _ => Seat::Pointer(pointer),
                    };
                }
                // The bar widens and steps aside meanwhile.
                bar.0 += (dice.roll(5) as f32 - 2.) * gone * 0.1;
                ball.bar_is(bar, 28.);
                // What it covers opens as a card, now and then.
                let high = if (time as u32 / 900).is_multiple_of(3) {
                    200.
                } else {
                    18.
                };
                let covers = [bar.0 - 18., 12., bar.0 + 338., 30. + high];
                ball.bar_covers(covers);
                ball.goes_to(seat, now);
                if ball.is_out() && opens == f32::MAX {
                    opens = time + dice.roll(200) as f32;
                }
                let in_bar = ball.in_bar(now);
                let mut shares = in_bar.map_or(0., |_| ball.bar_share(now));
                let on_sheet = (ball.is_out() && time >= opens).then(|| ball.at(now));
                shares += on_sheet.map_or(0., |_| ball.sheet_share(now));
                // Between them they draw it once, neither less nor more.
                assert!((shares - 1.).abs() < 1e-3, "seed {seed} at {time}: {shares} of it");
                let drawn = match (in_bar, on_sheet) {
                    (Some(bar), Some(sheet)) => {
                        let apart =
                            (bar.middle.0 - sheet.middle.0).hypot(bar.middle.1 - sheet.middle.1);
                        assert!(apart < 0.01, "seed {seed} at {time}: {apart} px apart");
                        bar
                    }
                    (one, other) => one
                        .or(other)
                        .unwrap_or_else(|| panic!("seed {seed}: nobody draws it at {time}")),
                };
                let speed = (drawn.pull.0 * drawn.across).hypot(drawn.pull.1 * drawn.across);
                if let Some((from, fast)) = was {
                    let far = (drawn.middle.0 - from.0).hypot(drawn.middle.1 - from.1);
                    // No further than its speed takes it, before or after:
                    // at its fastest it crosses a screen in half a second.
                    let most = (speed.max(fast) * 1.6 + 2500.) * gone / 1000. + 1.;
                    let most = if gone > 10. {
                        most.max(30_000. * gone / 1000.)
                    } else {
                        most
                    };
                    assert!(
                        far <= most,
                        "seed {seed} at {time}: {far} px in {gone} ms, {most}"
                    );
                }
                // A window under the bar can't show it there.
                let (x, y) = drawn.middle;
                let over =
                    (covers[0]..=covers[2]).contains(&x) && (covers[1]..=covers[3]).contains(&y);
                assert!(
                    !over || ball.bar_share(now) >= 1.,
                    "seed {seed} at {time}: under the bar"
                );
                was = Some((drawn.middle, speed));
            }
        }
    }

    /// How unevenly each of two windows is drawn, in milliseconds: the most
    /// one of its instants is from being one frame of the screen after the
    /// one before. The second is drawn `lags` after the first, more or less.
    fn uneven(every: f32, lags: f32) -> [f32; 2] {
        let start = Instant::now();
        let mut ball = ball(start);
        let windows = [Window::Bar, Window::Sheet(0, 0)];
        let (mut was, mut most) = ([None::<Instant>; 2], [0f32; 2]);
        let mut chance = 7u32;
        for frame in 0..400u16 {
            for (at, window) in windows.into_iter().enumerate() {
                chance = chance.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                let shakes = (chance >> 16 & 0xff) as f32 / 255. * 0.4;
                let now = later(start, f32::from(frame) * every + at as f32 * lags + shakes);
                let drawn = ball.begins(window, now);
                if let Some(was) = was[at].replace(drawn)
                    && frame > 20
                {
                    let step = drawn.saturating_duration_since(was).as_secs_f32() * 1000.;
                    most[at] = most[at].max((step - every).abs());
                }
            }
        }
        most
    }

    #[test]
    fn two_windows_that_take_their_time_are_each_drawn_evenly() {
        // Of a screen that shows 60, 120 or 165 frames a second.
        for every in [16.67, 8.33, 6.06] {
            for share in [0.1, 0.25, 0.4, 0.5, 0.6, 0.75, 0.9] {
                let uneven = uneven(every, every * share);
                let most = uneven[0].max(uneven[1]);
                assert!(most < 0.6, "{every} ms, {:.1} apart: {uneven:?}", every * share);
            }
        }
    }

    #[test]
    fn what_is_seen_together_is_drawn_at_one_instant() {
        let start = Instant::now();
        let mut ball = ball(start);
        let (one, other) = (Window::Sheet(0, 0), Window::Sheet(1920, 0));
        assert_eq!(ball.begins(Window::Bar, start), start);
        // The others are late, one more than the other.
        assert_eq!(ball.begins(one, later(start, 0.6)), start);
        assert_eq!(ball.begins(other, later(start, 3.2)), start);
        // The first draws again: it is the next frame, for all of them.
        let next = later(start, 6.1);
        assert_eq!(ball.begins(Window::Bar, next), next);
        assert_eq!(ball.begins(one, later(start, 6.3)), next);
        let then = later(start, 12.2);
        assert_eq!(ball.begins(one, then), then);
        // The bar comes long after it: it isn't a frame behind.
        assert_eq!(ball.begins(Window::Bar, later(start, 17.6)), later(start, 17.6));
        assert_eq!(ball.begins(one, later(start, 18.2)), later(start, 17.6));
        assert_eq!(ball.begins(Window::Bar, later(start, 23.7)), later(start, 23.7));
        assert_eq!(ball.begins(one, later(start, 24.3)), later(start, 23.7));
        // The bar rested meanwhile: it isn't given a frame long gone.
        assert_eq!(ball.begins(Window::Bar, later(start, 60.)), later(start, 60.));
    }

    #[test]
    fn it_goes_after_the_pointer_without_a_step() {
        let start = Instant::now();
        let mut ball = ball(start);
        ball.goes_to(Seat::Pointer((300., 500.)), start);
        ball.at(start);
        let mut was = ball.at(later(start, 900.)).middle;
        // It is told of the pointer at every third frame only.
        for frame in 1..200u16 {
            let now = later(start, 900. + f32::from(frame) * 6.06);
            if frame % 3 == 0 {
                let x = 300. + f32::from(frame.min(100)) * 5.;
                ball.goes_to(Seat::Pointer((x, 500.)), now);
            }
            let at = ball.at(now).middle;
            assert!(
                (at.0 - was.0).abs() < 7.5,
                "frame {frame}: {} to {}",
                was.0,
                at.0
            );
            was = at;
        }
        assert!((was.0 - 824.).abs() < 1.);
    }

    #[test]
    fn at_the_edge_of_the_screen_it_goes_to_the_other_side() {
        let start = Instant::now();
        let mut ball = ball(start);
        ball.is_on(
            Area {
                x: 0,
                y: 0,
                width: 1920,
                height: 1040,
            },
            1.,
        );
        ball.goes_to(Seat::Pointer((1900., 1020.)), start);
        ball.at(start);
        assert_eq!(ball.at(later(start, 900.)).middle, (1876., 996.));
    }

    #[test]
    fn with_no_motion_it_is_there_at_once() {
        let start = Instant::now();
        let mut ball = ball(start);
        ball.keeps_still(true);
        ball.goes_to(Seat::Pointer((300., 500.)), start);
        assert_eq!(ball.at(start).middle, (324., 532.));
        // The bar still has it for a moment, in its own place.
        assert_eq!(ball.in_bar(start).map(|at| at.middle), Some(HOME));
        assert!(ball.in_bar(later(start, 100.)).is_none());
    }

    #[test]
    fn with_the_bar_put_away_nothing_waits_for_it() {
        let start = Instant::now();
        let mut ball = ball(start);
        ball.goes_to(Seat::Pointer((300., 500.)), start);
        ball.at(start);
        ball.at(later(start, 600.));
        ball.bar_is_away(true);
        ball.goes_to(Seat::Bar, later(start, 600.));
        ball.at(later(start, 1100.));
        assert!(!ball.is_out() && !ball.moves());
    }
}
