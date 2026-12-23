//! The agent's hand: its pointer, and what it draws with it, one thing after
//! the other.
//!
//! There is one for all the screens, in the pixels of the desktop. Where it
//! is comes from the time alone: what happens between two frames happens at
//! its own instant, however many frames there are.

use super::{
    is_on,
    lines::{self, Line, Trace},
    place_of,
};
use crate::{
    ball::Spot,
    motion::{How, Value},
    native::Screen,
};
use conversation::engine::Pointer;
use fndn::{motion::CubicBezier, tokens};
use gpui::{Bounds, Pixels, Point, point, px};
use screen::{
    machine::Area,
    marks::{Mark, Shape},
};
use std::time::{Duration, Instant};

/// A line drawn by hand: it sets off at once, and slows down as it closes.
const DRAW: CubicBezier = CubicBezier { x1: 0.45, y1: 0.05, x2: 0.25, y2: 1. };
/// The head of an arrow, which opens with a snap.
const SNAP: How = How::Spring { swing: 0.32, hold: 0.5 };
/// Between two things drawn, and before it goes back to the ball.
const PAUSE: f32 = 0.06;
const LINGER: Duration = Duration::from_millis(360);
/// All that is drawn at once is there by then, in seconds: when there is a lot of
/// it, the hand is quicker, then begins one thing while another ends.
const LONGEST: f32 = 2.8;
const QUICKEST: f32 = 0.55;
/// How long the speed it had takes to be lost when it is sent elsewhere.
const PUSHED: f32 = 0.25;
/// How large it is as it comes out of the ball, and while it draws.
const SMALL: f32 = 0.3;
const PRESSED_ON: f32 = 0.92;
/// Between two things that leave, and the ring of a press.
const APART: Duration = Duration::from_millis(30);
const RING: Duration = Duration::from_millis(420);
/// The room left at the top of the screen, for the pill, and at its edges.
const TOP: f32 = 60.;
const EDGE: f32 = 8.;

/// A place of the desktop, in the points of the window over `screen`.
pub fn here(screen: &Screen, at: Spot) -> Point<Pixels> {
    point(
        px((at.0 - screen.whole.x as f32) / screen.scale),
        px((at.1 - screen.whole.y as f32) / screen.scale),
    )
}

/// A place of the window over `screen`, in the pixels of the desktop.
pub fn there(screen: &Screen, at: Point<Pixels>) -> Spot {
    (
        screen.whole.x as f32 + f32::from(at.x) * screen.scale,
        screen.whole.y as f32 + f32::from(at.y) * screen.scale,
    )
}

pub fn area_here(screen: &Screen, area: Area) -> Bounds<Pixels> {
    Bounds::from_corners(
        here(screen, (area.x as f32, area.y as f32)),
        here(screen, ((area.x + area.width) as f32, (area.y + area.height) as f32)),
    )
}

/// Where words can go on `screen`.
pub fn room(screen: &Screen) -> Bounds<Pixels> {
    let free = area_here(screen, screen.free);
    Bounds::from_corners(
        free.origin + point(px(EDGE), px(TOP)),
        free.bottom_right() - point(px(EDGE), px(EDGE)),
    )
}

/// What is drawn for a mark, in the points of its screen.
#[derive(Clone, Debug)]
pub enum Strokes {
    Line(Trace),
    /// Gone over with a marker, from left to right.
    Wash(Bounds<Pixels>),
    Arrow(Trace),
    /// Nothing but words, beside this.
    Words(Bounds<Pixels>),
}

impl Strokes {
    fn of(mark: &Mark, screen: &Screen) -> Option<Self> {
        Some(match &mark.shape {
            Shape::Circle(area) => {
                Self::Line(Trace::new(lines::circle(area_here(screen, *area))))
            }
            Shape::Box(area) => Self::Line(Trace::new(lines::frame(area_here(screen, *area)))),
            Shape::Path(points) => {
                let points: Line = points
                    .iter()
                    .map(|at| here(screen, (at.x as f32, at.y as f32)))
                    .collect();
                Self::Line(Trace::new(lines::free(points)))
            }
            Shape::Highlight(area) => {
                let mut area = area_here(screen, *area).dilate(px(3.));
                area.origin.x -= px(2.);
                area.size.width += px(4.);
                Self::Wash(area)
            }
            Shape::Arrow(area) => {
                let (shaft, _) = lines::arrow(area_here(screen, *area), room(screen));
                Self::Arrow(Trace::new(shaft))
            }
            Shape::Note(area) => Self::Words(area_here(screen, (*area)?)),
        })
    }

    /// Where the hand is once that much of it is drawn.
    fn at(&self, share: f32) -> Point<Pixels> {
        match self {
            Self::Line(trace) | Self::Arrow(trace) => trace.at(share),
            Self::Wash(area) => {
                point(area.left() + area.size.width * share, area.center().y)
            }
            // It shows what the words are about.
            Self::Words(about) => point(
                about.right() - px(4.).min(about.size.width / 2.),
                about.center().y + px(3.),
            ),
        }
    }

    /// How long it takes to draw, in seconds.
    fn takes(&self) -> f32 {
        match self {
            Self::Line(_) => 0.62,
            Self::Wash(_) => 0.46,
            Self::Arrow(_) => 0.42,
            Self::Words(_) => 0.32,
        }
    }

    /// How long it takes to leave.
    fn leaves(&self) -> Duration {
        Duration::from_millis(match self {
            Self::Line(_) => 220,
            Self::Wash(_) => 190,
            Self::Arrow(_) => 200,
            Self::Words(_) => 130,
        })
    }

    /// The room it takes on the screen.
    pub fn around(&self) -> Bounds<Pixels> {
        match self {
            Self::Line(trace) | Self::Arrow(trace) => trace.around(),
            Self::Wash(area) | Self::Words(area) => *area,
        }
    }
}

/// How much of a mark is seen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seen {
    /// The part of its line that is there: drawn up to its end, and taken
    /// back by its start.
    pub from: f32,
    pub to: f32,
    /// How open the head of an arrow is.
    pub head: f32,
    pub opacity: f32,
}

/// A mark, and when it is drawn.
#[derive(Clone, Debug)]
pub struct Drawn {
    pub mark: Mark,
    pub screen: Screen,
    pub strokes: Strokes,
    /// When the hand sets off to it, when its line begins, how long that
    /// takes, and when the hand is free for the next.
    flies: Instant,
    begins: Instant,
    takes: Duration,
    next: Instant,
    /// The hand went to it, or never will.
    met: bool,
    leaves: Option<Instant>,
    /// The user's pointer is on its words: it stays, even once done with.
    held: bool,
    still: bool,
}

impl Drawn {
    fn new(mark: Mark, screen: Screen, still: bool, now: Instant) -> Option<Self> {
        Some(Self {
            strokes: Strokes::of(&mark, &screen)?,
            mark,
            screen,
            flies: now,
            begins: now,
            takes: Duration::ZERO,
            next: now,
            met: still,
            leaves: None,
            held: false,
            still,
        })
    }

    /// How much of it is drawn.
    fn share(&self, now: Instant) -> f32 {
        let now = self.leaves.map_or(now, |leaves| now.min(leaves));
        let gone = now.saturating_duration_since(self.begins);
        if now < self.begins {
            0.
        } else if gone >= self.takes {
            1.
        } else {
            DRAW.ease(gone.as_secs_f32() / self.takes.as_secs_f32())
        }
    }

    /// How far it is on its way out, for what takes that long to leave.
    fn left(&self, over: Duration, now: Instant) -> f32 {
        self.leaves.map_or(0., |leaves| {
            let gone = now.saturating_duration_since(leaves).as_secs_f32();
            tokens::EASING_OUT_STRONG.ease((gone / over.as_secs_f32()).min(1.))
        })
    }

    pub fn seen(&self, now: Instant) -> Seen {
        let to = self.share(now);
        let left = self.left(self.strokes.leaves(), now);
        if self.still {
            let come = now.saturating_duration_since(self.begins).as_secs_f32() / 0.15;
            return Seen { from: 0., to: 1., head: 1., opacity: come.min(1.) * (1. - left) };
        }
        let head = if matches!(self.strokes, Strokes::Arrow(_)) {
            let opens = self.begins + self.takes.mul_f32(0.83);
            if now < opens {
                0.
            } else {
                let mut open = Value::new(SMALL);
                open.go(1., SNAP, opens);
                open.value(now) * (1. - self.left(Duration::from_millis(100), now))
            }
        } else {
            0.
        };
        Seen { from: to * left, to, head, opacity: 1. }
    }

    /// When its words come.
    pub fn speaks(&self) -> Instant {
        self.begins
            + match self.strokes {
                Strokes::Line(_) | Strokes::Arrow(_) => self.takes + Duration::from_millis(30),
                Strokes::Wash(_) => self.takes,
                Strokes::Words(_) => Duration::ZERO,
            }
    }

    /// Since when it leaves.
    pub fn leaves(&self) -> Option<Instant> {
        self.leaves
    }

    fn is_gone(&self, now: Instant) -> bool {
        self.leaves.is_some_and(|leaves| {
            // Its words take less.
            now >= leaves + self.strokes.leaves() || leaves <= self.begins
        })
    }

    fn moves(&self, now: Instant) -> bool {
        // The head of an arrow settles.
        self.leaves.is_some() || now < self.begins + self.takes + Duration::from_millis(500)
    }

    fn end(&self, share: f32) -> Spot {
        there(&self.screen, self.strokes.at(share))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Toward {
    /// Where the engine says.
    Told,
    Mark(u64),
    /// Back into the ball.
    Home,
}

/// From one place to another, on a slight curve, slow at both ends.
#[derive(Clone, Copy, Debug)]
struct Flight {
    toward: Toward,
    from: Spot,
    to: Spot,
    /// How fast it went as it was sent there, a second.
    push: Spot,
    /// How far it goes to the side of the straight way.
    bend: f32,
    since: Instant,
    takes: Duration,
}

impl Flight {
    fn ends(&self) -> Instant {
        self.since + self.takes
    }

    fn at(&self, now: Instant) -> Spot {
        let gone = now.saturating_duration_since(self.since).as_secs_f32();
        let takes = self.takes.as_secs_f32();
        if gone >= takes {
            return self.to;
        }
        let share = tokens::EASING_MOVE.ease(gone / takes);
        let (x, y) = (self.to.0 - self.from.0, self.to.1 - self.from.1);
        let out = (std::f32::consts::PI * share).sin() * self.bend / x.hypot(y).max(1.);
        // What is left of its speed takes it a little further that way.
        let lost = PUSHED.min(takes);
        let pushed = if gone < lost { gone * (1. - gone / lost).powi(2) } else { 0. };
        (
            self.from.0 + x * share - y * out + self.push.0 * pushed,
            self.from.1 + y * share + x * out + self.push.1 * pushed,
        )
    }
}

/// How long it takes to go that far, in points: from 300 to 640 ms.
fn time_for(far: f32) -> f32 {
    (0.3 + far * 0.0005).min(0.64)
}

#[derive(Clone, Copy, Debug)]
enum Doing {
    /// In the ball: it isn't seen.
    Away,
    Rests(Spot, Instant),
    Flies(Flight),
    Draws(u64),
}

/// The pointer as it is seen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shown {
    pub at: Spot,
    pub size: f32,
    pub opacity: f32,
}

pub struct Hand {
    doing: Doing,
    here: Value,
    size: Value,
    /// Where the engine wants it.
    told: Option<Pointer>,
    pressed: Option<(Instant, Spot)>,
    pub drawn: Vec<Drawn>,
    /// Marks put away here that the engine still has.
    closed: Vec<u64>,
    /// Where the ball is.
    home: Spot,
    /// How many pixels of the desktop a point is, where it last went.
    scale: f32,
    /// Reduced motion: nothing travels.
    still: bool,
}

impl Hand {
    pub fn new() -> Self {
        Self {
            doing: Doing::Away,
            here: Value::new(0.),
            size: Value::new(SMALL),
            told: None,
            pressed: None,
            drawn: Vec::new(),
            closed: Vec::new(),
            home: (0., 0.),
            scale: 1.,
            still: false,
        }
    }

    pub fn keeps_still(&mut self, still: bool) {
        self.still = still;
    }

    fn of(&self, id: u64) -> Option<&Drawn> {
        self.drawn.iter().find(|drawn| drawn.mark.id == id)
    }

    /// Where it is, in the pixels of the desktop.
    fn at(&self, now: Instant) -> Spot {
        match self.doing {
            Doing::Away => self.home,
            Doing::Rests(at, _) => at,
            Doing::Flies(flight) => flight.at(now),
            Doing::Draws(id) => {
                self.of(id).map_or(self.home, |drawn| drawn.end(drawn.share(now)))
            }
        }
    }

    /// How fast it goes, a second.
    fn speed(&self, now: Instant) -> Spot {
        const STEP: f32 = 1e-3;
        let before = now.checked_sub(Duration::from_secs_f32(STEP)).unwrap_or(now);
        let (from, to) = (self.at(before), self.at(now));
        ((to.0 - from.0) / STEP, (to.1 - from.1) / STEP)
    }

    fn sent(&mut self, toward: Toward, to: Spot, takes: Duration, now: Instant) {
        let (from, push) = (self.at(now), self.speed(now));
        let (x, y) = (to.0 - from.0, to.1 - from.1);
        // Over the straight way, whichever side it goes to.
        let side = if x > 0. { -1. } else { 1. };
        self.doing = Doing::Flies(Flight {
            toward,
            from,
            to,
            push,
            bend: side * (x.hypot(y) * 0.13).min(46. * self.scale),
            since: now,
            takes: if self.still { Duration::ZERO } else { takes },
        });
        if toward == Toward::Home {
            // It is seen until it is nearly there.
            self.here.go_after(takes.mul_f32(0.6), 0., How::LEAVE, now);
            self.size.go_after(takes.mul_f32(0.35), SMALL, How::FOLD, now);
        } else {
            self.here.go(1., How::SHOW, now);
            self.size.go(1., How::POP, now);
        }
    }

    fn goes_home(&mut self, now: Instant) {
        if !matches!(self.doing, Doing::Away | Doing::Flies(Flight { toward: Toward::Home, .. })) {
            let (from, to) = (self.at(now), self.home);
            let far = (to.0 - from.0).hypot(to.1 - from.1) / self.scale;
            let takes = Duration::from_secs_f32(time_for(far) * 0.8);
            self.sent(Toward::Home, to, takes, now);
        }
    }

    /// Brings it to `now`: each thing it does begins and ends when it has to,
    /// not when a frame is drawn.
    pub fn settle(&mut self, now: Instant) {
        loop {
            let waits = self
                .drawn
                .iter()
                .enumerate()
                .filter(|(_, drawn)| !drawn.met && drawn.leaves.is_none())
                .min_by_key(|(_, drawn)| drawn.flies)
                .map(|(at, drawn)| (at, drawn.flies));
            let ends = match self.doing {
                Doing::Flies(flight) => Some(flight.ends()),
                Doing::Draws(id) => {
                    Some(self.of(id).map_or(now, |drawn| drawn.begins + drawn.takes))
                }
                Doing::Rests(_, since) if self.told.is_none() && waits.is_none() => {
                    Some(since + LINGER)
                }
                Doing::Away | Doing::Rests(..) => None,
            };
            let ends = ends.filter(|at| *at <= now);
            match (ends, waits.filter(|(_, at)| *at <= now)) {
                (Some(at), next) if next.is_none_or(|(_, next)| at <= next) => self.ends(at),
                (_, Some((index, at))) => self.goes_to(index, at),
                _ => break,
            }
        }
    }

    /// It has done what it was at.
    fn ends(&mut self, at: Instant) {
        match self.doing {
            Doing::Flies(flight) => {
                self.doing = match flight.toward {
                    Toward::Told => Doing::Rests(flight.to, at),
                    Toward::Home => Doing::Away,
                    Toward::Mark(id) if self.of(id).is_some() => {
                        self.size.go(PRESSED_ON, How::GROW, at);
                        Doing::Draws(id)
                    }
                    Toward::Mark(_) => Doing::Rests(flight.to, at),
                };
            }
            Doing::Draws(_) => {
                self.size.go(1., How::GROW, at);
                self.doing = Doing::Rests(self.at(at), at);
            }
            Doing::Rests(..) => self.goes_home(at),
            Doing::Away => {}
        }
    }

    /// Off to the mark at `index`.
    fn goes_to(&mut self, index: usize, at: Instant) {
        let drawn = &mut self.drawn[index];
        drawn.met = true;
        let takes = drawn.begins.saturating_duration_since(at);
        let (id, to) = (drawn.mark.id, drawn.end(0.));
        self.scale = drawn.screen.scale;
        self.sent(Toward::Mark(id), to, takes, at);
    }

    /// When each of the marks that wait is drawn.
    fn plan(&mut self, now: Instant) {
        // The hand is free once what it is at is done.
        let (mut from, mut at) = match self.doing {
            Doing::Flies(flight) if flight.toward == Toward::Told => (flight.to, flight.ends()),
            Doing::Flies(Flight { toward: Toward::Mark(id), .. }) | Doing::Draws(id) => {
                match self.of(id) {
                    Some(drawn) if drawn.leaves.is_none() => (drawn.end(1.), drawn.next),
                    _ => (self.at(now), now),
                }
            }
            _ => (self.at(now), now),
        };
        at = at.max(now);
        let mut ways = Vec::new();
        for (index, drawn) in self.drawn.iter().enumerate() {
            if drawn.met || drawn.leaves.is_some() {
                continue;
            }
            let to = drawn.end(0.);
            let far = (to.0 - from.0).hypot(to.1 - from.1) / drawn.screen.scale;
            ways.push((index, time_for(far), drawn.strokes.takes()));
            from = drawn.end(1.);
        }
        let whole: f32 = ways.iter().map(|(_, fly, takes)| fly + takes + PAUSE).sum();
        let pace = (LONGEST / whole.max(1e-3)).clamp(QUICKEST, 1.);
        // Quicker than that, it is no longer seen drawing: they overlap.
        let close = (LONGEST / (whole * pace).max(1e-3)).min(1.);
        for (index, fly, takes) in ways {
            let slot = (fly + takes + PAUSE) * pace * close;
            let drawn = &mut self.drawn[index];
            drawn.flies = at;
            drawn.begins = at + Duration::from_secs_f32((fly * pace).min(slot * 0.6));
            drawn.takes = Duration::from_secs_f32(takes * pace);
            drawn.next = at + Duration::from_secs_f32(slot);
            at = drawn.next;
        }
    }

    /// Takes in what there is to show: where the engine wants the pointer,
    /// the marks, the screens, where the ball is. Whether something changed.
    pub fn look(
        &mut self,
        told: Option<Pointer>,
        marks: &[Mark],
        screens: &[Screen],
        home: Spot,
        now: Instant,
    ) -> bool {
        self.settle(now);
        self.is_at_home(home);
        let mut changed = self.puts_away(marks, now);
        let mut came = false;
        for mark in marks {
            let on = |screen: &&Screen| is_on(mark, screen);
            let screen = screens.iter().find(on).copied();
            if let Some(known) = self.drawn.iter_mut().find(|drawn| drawn.mark.id == mark.id) {
                if let Some(screen) = screen
                    && (known.mark != *mark || known.screen != screen)
                    && let Some(strokes) = Strokes::of(mark, &screen)
                {
                    (known.mark, known.screen, known.strokes) = (mark.clone(), screen, strokes);
                    changed = true;
                }
            } else if !self.closed.contains(&mark.id)
                && let Some(screen) = screen
                && let Some(drawn) = Drawn::new(mark.clone(), screen, self.still, now)
            {
                self.drawn.push(drawn);
                came = true;
            }
        }
        if came && !self.still {
            self.plan(now);
        }
        changed |= came | self.follows(told, screens, now);
        self.settle(now);
        changed
    }

    /// Where the ball is, which it comes out of and goes back into.
    pub fn is_at_home(&mut self, home: Spot) {
        self.home = home;
        if let Doing::Flies(flight) = &mut self.doing
            && flight.toward == Toward::Home
        {
            flight.to = home;
        }
    }

    /// Has the marks that are no longer in `marks` leave.
    fn puts_away(&mut self, marks: &[Mark], now: Instant) -> bool {
        let has = |id: u64| marks.iter().any(|mark| mark.id == id);
        self.closed.retain(|id| has(*id));
        let leaving = |drawn: &&mut Drawn| {
            drawn.leaves.is_none() && !drawn.held && !has(drawn.mark.id)
        };
        let count = self.drawn.iter_mut().filter(leaving).count();
        let apart = APART.min(Duration::from_millis(240) / u32::try_from(count).unwrap_or(1).max(1));
        for (drawn, order) in self.drawn.iter_mut().filter(leaving).zip(0..) {
            drawn.leaves = Some(now + apart * order);
        }
        if count > 0 {
            self.lets_go(now);
        }
        let before = self.drawn.len();
        self.drawn.retain(|drawn| !drawn.is_gone(now));
        count > 0 || self.drawn.len() != before
    }

    /// Leaves what it draws when that is put away.
    fn lets_go(&mut self, now: Instant) {
        let (Doing::Flies(Flight { toward: Toward::Mark(id), .. }) | Doing::Draws(id)) = self.doing
        else {
            return;
        };
        if self.of(id).is_some_and(|drawn| drawn.leaves.is_none()) {
            return;
        }
        if self.drawn.iter().any(|drawn| !drawn.met && drawn.leaves.is_none()) {
            self.plan(now);
        } else if let Some(told) = self.told {
            let to = (told.at.x as f32, told.at.y as f32);
            self.sent(Toward::Told, to, Duration::from_millis(300), now);
        } else {
            self.goes_home(now);
        }
    }

    /// Goes where the engine says.
    fn follows(&mut self, told: Option<Pointer>, screens: &[Screen], now: Instant) -> bool {
        let was = std::mem::replace(&mut self.told, told);
        let Some(told) = told else {
            if was.is_some() && matches!(self.doing, Doing::Rests(..) | Doing::Flies(_)) {
                let waits = self.drawn.iter().any(|drawn| !drawn.met && drawn.leaves.is_none());
                let draws = matches!(
                    self.doing,
                    Doing::Flies(Flight { toward: Toward::Mark(_), .. })
                );
                if !waits && !draws {
                    self.goes_home(now);
                }
            }
            return was.is_some();
        };
        let to = (told.at.x as f32, told.at.y as f32);
        let moved = was.is_none_or(|was| was.moves != told.moves);
        if moved {
            // What is left to draw is drawn without it: it has work to do.
            for drawn in &mut self.drawn {
                drawn.met = true;
            }
            self.scale = screens
                .iter()
                .find(|screen| screen.whole.has(told.at))
                .map_or(1., |screen| screen.scale);
            let from = self.at(now);
            let far = (to.0 - from.0).hypot(to.1 - from.1) / self.scale;
            // The engine presses after the time it told: it is there by
            // then, but for the last few pixels.
            let takes = Duration::from_secs_f32(time_for(far)).min(told.over.mul_f32(1.25));
            self.sent(Toward::Told, to, takes, now);
        }
        let pressed = was.map_or(0, |was| was.presses) != told.presses;
        if pressed {
            self.pressed = Some((now, to));
            if !self.still {
                self.size.push(-7., How::POP, now);
            }
        }
        moved || pressed
    }

    /// Whether the user's pointer is on the words of a mark.
    pub fn holds(&mut self, id: u64, held: bool) {
        if let Some(drawn) = self.drawn.iter_mut().find(|drawn| drawn.mark.id == id) {
            drawn.held = held;
        }
    }

    /// The user put it away: it leaves at once, before the engine knows.
    pub fn puts_one_away(&mut self, id: u64, now: Instant) {
        self.closed.push(id);
        if let Some(drawn) = self.drawn.iter_mut().find(|drawn| drawn.mark.id == id) {
            drawn.leaves.get_or_insert(now);
            self.lets_go(now);
        }
    }

    /// The pointer, unless it is in the ball.
    pub fn pointer(&mut self, now: Instant) -> Option<Shown> {
        self.settle(now);
        let (opacity, size) = (self.here.value(now), self.size.value(now));
        (opacity > 0.004).then(|| Shown {
            at: self.at(now),
            size: if self.still { 1. } else { size },
            opacity,
        })
    }

    /// Where it is when it works or shows something, and not on its way back
    /// to the ball: the ball goes along with it.
    pub fn leads(&self, now: Instant) -> Option<Spot> {
        let back = matches!(
            self.doing,
            Doing::Away | Doing::Flies(Flight { toward: Toward::Home, .. })
        );
        (!back).then(|| self.at(now))
    }

    /// The ring of the last press, and how far it is on its way out.
    pub fn ring(&self, now: Instant) -> Option<(Spot, f32)> {
        let (since, at) = self.pressed?;
        let gone = now.saturating_duration_since(since);
        (gone < RING).then(|| (at, gone.as_secs_f32() / RING.as_secs_f32()))
    }

    /// Whether something of it is on that screen, or is about to be.
    pub fn is_on(&self, screen: &Screen, now: Instant) -> bool {
        let near = |(x, y): Spot| {
            let reach = 40. * screen.scale;
            let whole = screen.whole;
            x > whole.x as f32 - reach
                && y > whole.y as f32 - reach
                && x < (whole.x + whole.width) as f32 + reach
                && y < (whole.y + whole.height) as f32 + reach
        };
        self.drawn.iter().any(|drawn| drawn.screen == *screen)
            || match self.doing {
                Doing::Away => self.here.moves() && near(self.home),
                Doing::Flies(flight) => near(self.at(now)) || near(flight.to),
                Doing::Rests(..) | Doing::Draws(_) => near(self.at(now)),
            }
    }

    /// Whether another frame is needed.
    pub fn moves(&self, now: Instant) -> bool {
        self.here.moves()
            || self.size.moves()
            || self.ring(now).is_some()
            || self.drawn.iter().any(|drawn| drawn.moves(now))
            || match self.doing {
                Doing::Flies(_) | Doing::Draws(_) => true,
                Doing::Rests(..) => self.told.is_none(),
                Doing::Away => false,
            }
    }

    /// Whether the user can press what the mark is about, having been shown
    /// it: it is of no use once pressed.
    pub fn shows_at(&self, at: screen::machine::Point) -> Vec<u64> {
        self.drawn
            .iter()
            .filter(|drawn| drawn.leaves.is_none())
            .filter(|drawn| !matches!(drawn.mark.shape, Shape::Note(_) | Shape::Path(_)))
            .filter(|drawn| place_of(&drawn.mark).is_some_and(|area| area.has(at)))
            .map(|drawn| drawn.mark.id)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use screen::{machine::Point as Place, marks::Color};

    fn later(since: Instant, millis: f32) -> Instant {
        since + Duration::from_secs_f32(millis / 1000.)
    }

    fn screen(x: i32, width: i32, height: i32, scale: f32) -> Screen {
        let whole = Area { x, y: 0, width, height };
        Screen { whole, free: whole, scale, known: 0 }
    }

    /// Those of the user: a wide one at 125 %, and a smaller one beside it.
    fn screens() -> Vec<Screen> {
        vec![screen(0, 3440, 1440, 1.25), screen(3440, 1920, 1080, 1.)]
    }

    fn circle(id: u64, x: i32, y: i32) -> Mark {
        Mark {
            id,
            shape: Shape::Circle(Area { x, y, width: 120, height: 34 }),
            text: String::new(),
            color: Color::Blue,
        }
    }

    fn told(x: i32, y: i32, moves: u64, presses: u64) -> Pointer {
        Pointer {
            at: Place { x, y },
            over: Duration::from_millis(550),
            onto: None,
            moves,
            presses,
        }
    }

    const HOME: Spot = (1720., 30.);

    #[test]
    fn a_place_is_the_same_on_both_sides_of_two_scales() {
        let screens = screens();
        // A hundred points in, on each: not as many pixels.
        assert_eq!(here(&screens[0], (125., 250.)), point(px(100.), px(200.)));
        assert_eq!(here(&screens[1], (3540., 200.)), point(px(100.), px(200.)));
        for screen in &screens {
            for at in [(3439.6, 17.3), (3440.4, 900.7), (12.25, 0.5)] {
                let back = there(screen, here(screen, at));
                assert!((back.0 - at.0).abs() < 1e-2 && (back.1 - at.1).abs() < 1e-2);
            }
        }
    }

    #[test]
    fn the_pointer_turns_from_where_it_has_got_to() {
        let start = Instant::now();
        let mut hand = Hand::new();
        hand.look(Some(told(1000, 600, 1, 0)), &[], &screens(), HOME, start);
        // It comes out of the ball.
        assert_eq!(hand.at(start), HOME);
        assert_eq!(hand.at(later(start, 700.)), (1000., 600.));
        let halfway = later(start, 300.);
        let (before, speed) = (hand.at(halfway), hand.speed(halfway));
        assert!(speed.0.hypot(speed.1) > 500., "{speed:?}");
        hand.look(Some(told(1720, 900, 2, 1)), &[], &screens(), HOME, halfway);
        let at = hand.at(halfway);
        assert!((at.0 - before.0).hypot(at.1 - before.1) < 0.01);
        // And keeps its speed.
        let after = hand.at(later(start, 301.));
        let kept = ((after.0 - at.0) * 1000., (after.1 - at.1) * 1000.);
        let change = (kept.0 - speed.0).hypot(kept.1 - speed.1);
        assert!(change < 0.1 * speed.0.hypot(speed.1), "{speed:?} then {kept:?}");
        assert_eq!(hand.ring(halfway), Some(((1720., 900.), 0.)));
        hand.settle(later(start, 2000.));
        assert_eq!(hand.at(later(start, 2000.)), (1720., 900.));
        // Done with, it goes back into the ball, and isn't seen any more.
        hand.look(None, &[], &screens(), HOME, later(start, 2000.));
        assert!(hand.pointer(later(start, 2050.)).is_some());
        assert_eq!(hand.pointer(later(start, 2900.)), None);
        assert!(!hand.moves(later(start, 2900.)));
    }

    /// What is told at each instant, whatever the frames.
    fn story(hand: &mut Hand, step: usize, now: Instant) {
        let marks = [circle(1, 400, 300), circle(2, 2500, 900), circle(3, 3700, 400)];
        let (told, marks): (Option<Pointer>, &[Mark]) = match step {
            0 => (Some(told(900, 500, 1, 0)), &[]),
            1 => (Some(told(2900, 200, 2, 0)), &[]),
            2 => (None, &marks[..1]),
            3 => (None, &marks),
            4 => (None, &marks[2..]),
            5 => (Some(told(4000, 800, 3, 1)), &marks[2..]),
            _ => (None, &[]),
        };
        hand.look(told, marks, &screens(), HOME, now);
    }
    const STORY: [f32; 7] = [0., 190., 420., 700., 1530., 2100., 2330.];

    /// Where the pointer is every `frame` milliseconds of the story.
    fn played(frame: impl Fn(usize) -> f32) -> Vec<(f32, Spot)> {
        let start = Instant::now();
        let mut hand = Hand::new();
        let (mut at, mut step, mut seen) = (0., 0, Vec::new());
        for count in 0.. {
            while STORY.get(step).is_some_and(|told| *told <= at) {
                story(&mut hand, step, later(start, STORY[step]));
                step += 1;
            }
            hand.settle(later(start, at));
            seen.push((at, hand.at(later(start, at))));
            if at > 4000. {
                break;
            }
            at += frame(count);
        }
        seen
    }

    #[test]
    fn it_never_jumps_at_any_number_of_frames() {
        let fine = played(|_| 0.5);
        let step = |two: &[(f32, Spot)]| {
            let ((_, a), (_, b)) = (two[0], two[1]);
            (b.0 - a.0).hypot(b.1 - a.1)
        };
        // Across the whole desktop in 640 ms at most: 20 pixels a
        // millisecond is as fast as it can go.
        let most = fine.windows(2).map(step).fold(0f32, f32::max);
        assert!(most < 14., "{most} pixels in half a millisecond");
        // Nor does its speed, but where a line begins and ends.
        for frame in [1000. / 60., 1000. / 165.] {
            for (at, (x, y)) in played(|_| frame) {
                let near = &fine[((at * 2.).round() as usize).min(fine.len() - 1)];
                let off = (near.1.0 - x).hypot(near.1.1 - y);
                assert!(off < 14., "{off} pixels off at {at} ms, {frame} ms a frame");
            }
        }
        let uneven = [3., 41., 6., 6., 90., 11., 2.];
        for (at, (x, y)) in played(|count| uneven[count % uneven.len()]) {
            let near = &fine[((at * 2.).round() as usize).min(fine.len() - 1)];
            assert!((near.1.0 - x).hypot(near.1.1 - y) < 14., "at {at} ms");
        }
    }

    #[test]
    fn marks_are_drawn_one_after_the_other() {
        let start = Instant::now();
        let mut hand = Hand::new();
        let marks = [circle(1, 400, 300), circle(2, 900, 500), circle(3, 1500, 300)];
        hand.look(None, &marks, &screens(), HOME, start);
        for two in hand.drawn.windows(2) {
            assert!(two[1].begins >= two[0].begins + two[0].takes, "one at a time");
        }
        // The pointer is at the end of each line as it grows.
        for order in 0..3 {
            let drawn = hand.drawn[order].clone();
            let now = drawn.begins + drawn.takes.mul_f32(0.4);
            hand.settle(now);
            let (at, end) = (hand.at(now), drawn.end(drawn.seen(now).to));
            assert!((at.0 - end.0).hypot(at.1 - end.1) < 0.01);
            assert!(drawn.seen(now).to > 0. && drawn.seen(now).to < 1.);
        }
        let last = hand.drawn[2].clone();
        assert!(last.speaks() <= later(start, 3200.));
        assert!(last.speaks() > last.begins + last.takes, "its words come once it is closed");
    }

    #[test]
    fn many_marks_overlap_rather_than_make_one_wait() {
        let start = Instant::now();
        let mut hand = Hand::new();
        let marks: Vec<Mark> =
            (0..12).map(|at| circle(at as u64 + 1, 100 + 250 * at, 200 + 90 * (at % 5))).collect();
        hand.look(None, &marks, &screens(), HOME, start);
        let drawn = &hand.drawn;
        assert!(drawn.windows(2).all(|two| two[1].begins > two[0].begins), "in order");
        assert!(drawn.windows(2).any(|two| two[1].begins < two[0].begins + two[0].takes));
        let last = drawn.iter().map(|drawn| drawn.begins + drawn.takes).max();
        assert!(last.is_some_and(|last| last < later(start, 3300.)));
        // One that comes later waits for its turn.
        let mut more = marks.clone();
        more.push(circle(40, 300, 900));
        hand.look(None, &more, &screens(), HOME, later(start, 500.));
        assert!(hand.drawn.windows(2).all(|two| two[1].begins > two[0].begins));
    }

    #[test]
    fn a_mark_leaves_from_where_it_is() {
        let start = Instant::now();
        let mut hand = Hand::new();
        let marks = [circle(1, 400, 300), circle(2, 900, 500)];
        hand.look(None, &marks, &screens(), HOME, start);
        let first = hand.drawn[0].clone();
        let now = first.begins + first.takes.mul_f32(0.5);
        hand.settle(now);
        let before = hand.drawn[0].seen(now);
        assert!(before.to > 0.1 && before.to < 0.99 && before.from == 0.);
        hand.look(None, &[], &screens(), HOME, now);
        // The one that was not begun is not begun any more.
        assert_eq!(hand.drawn.len(), 1);
        let mut was = before;
        for at in 0..60u16 {
            let seen = hand.drawn[0].seen(later(now, f32::from(at) * 4.));
            assert!((seen.to - before.to).abs() < 1e-5, "it is drawn no further");
            assert!(seen.from >= was.from && seen.from - was.from < 0.2, "{was:?} then {seen:?}");
            was = seen;
        }
        assert!((was.from - was.to).abs() < 1e-3);
        hand.look(None, &[], &screens(), HOME, later(now, 240.));
        assert!(hand.drawn.is_empty());
        // And the hand goes back.
        assert_eq!(hand.pointer(later(now, 1200.)), None);
    }

    #[test]
    fn what_the_user_holds_stays_and_what_they_close_goes() {
        let start = Instant::now();
        let mut hand = Hand::new();
        let marks = [circle(1, 400, 300), circle(2, 900, 500)];
        hand.look(None, &marks, &screens(), HOME, start);
        let now = later(start, 3000.);
        hand.look(None, &marks, &screens(), HOME, now);
        hand.holds(1, true);
        hand.look(None, &[], &screens(), HOME, now);
        assert_eq!(hand.of(1).and_then(Drawn::leaves), None);
        assert!(hand.of(2).and_then(Drawn::leaves).is_some());
        hand.puts_one_away(1, later(now, 100.));
        assert!(hand.of(1).and_then(Drawn::leaves).is_some());
        // The engine still has them for a moment: they don't come back.
        hand.closed.push(2);
        hand.look(None, &marks, &screens(), HOME, later(now, 600.));
        assert!(hand.drawn.is_empty());
    }

    #[test]
    fn nothing_travels_when_the_user_wants_less_motion() {
        let start = Instant::now();
        let mut hand = Hand::new();
        hand.keeps_still(true);
        hand.look(Some(told(900, 500, 1, 0)), &[circle(1, 400, 300)], &screens(), HOME, start);
        assert_eq!(hand.at(start), (900., 500.));
        let seen = hand.drawn[0].seen(later(start, 75.));
        assert_eq!((seen.from, seen.to), (0., 1.));
        assert!(seen.opacity > 0.4 && seen.opacity < 0.6);
    }
}
