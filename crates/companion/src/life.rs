//! How the ball lives: what it feels becomes how it stands, looks and
//! ripples.
//!
//! Nothing here is worked out from a date or from a list of what happened:
//! each part has a place and a speed of its own, and goes on from there,
//! whatever comes and however soon. A blink or a hop that began always ends,
//! what turns turns at a rate that itself changes slowly, and a ball called
//! back while it leaves comes back from where it had got to.

use crate::matter::view;
use crate::{Kind, Mood};
use std::f32::consts::{PI, TAU};

const MOODS: usize = 11;
/// The longest step the parts are moved by, in seconds.
const STEP: f32 = 1. / 240.;
/// The longest that passes for it between two pictures. Kept from being
/// drawn for longer, it goes on from what was last seen.
const LONGEST: f32 = 0.1;
/// The voice is kept for as long as it runs over the body: so many times a
/// second, and as the drawing reads it.
const TICKS: usize = 240;
pub const HEARD: usize = 16;
pub const EVERY: f32 = 0.034;

/// Swings a second, and how much it is held back: under 1 it goes past its
/// place and comes back.
type Hold = (f32, f32);

const CALM: Hold = (1.1, 0.95);
const QUICK: Hold = (3., 0.95);

/// Something that goes to where it is sent as if by a spring.
#[derive(Clone, Copy, Debug, Default)]
struct Part {
    at: f32,
    speed: f32,
    /// A push that it takes in over a few frames: nothing starts at once.
    push: f32,
}

impl Part {
    fn at(at: f32) -> Self {
        Self {
            at,
            ..Self::default()
        }
    }

    /// Exactly where a held spring takes it, however long the step is.
    fn goes(&mut self, to: f32, (swings, hold): Hold, step: f32) {
        let given = self.push * (1. - (-step / 0.016).exp());
        self.push -= given;
        self.speed += given;
        let turn = TAU * swings;
        let hold = hold.min(0.999);
        let (held, round) = (hold * turn, turn * (1. - hold * hold).sqrt());
        let (sin, cos) = (round * step).sin_cos();
        let left = (-held * step).exp();
        let far = self.at - to;
        let at = left * (far * cos + (self.speed + held * far) / round * sin);
        self.speed =
            left * (self.speed * cos - (held * self.speed + turn * turn * far) / round * sin);
        self.at = to + at;
    }

    /// Struck, so as to swing by `far`. Struck again and again, it doesn't
    /// swing further and further.
    fn struck(&mut self, far: f32, (swings, _): Hold, most: f32) {
        let turn = TAU * swings;
        let most = most * turn;
        let speed = (self.speed + self.push + far * turn).clamp(-most, most);
        self.push = speed - self.speed;
    }

    /// Whether it goes slower than this.
    fn rests(&self, slow: f32) -> bool {
        self.speed.abs() < slow && self.push.abs() < slow
    }
}

/// Nears `to`, a share of the way each second: most of it in `time`.
fn near(at: &mut f32, to: f32, time: f32, step: f32) {
    *at += (to - *at) * (1. - (-step / time).exp());
}

fn mix(from: f32, to: f32, by: f32) -> f32 {
    from + (to - from) * by
}

fn eased(at: f32, from: f32, to: f32) -> f32 {
    let k = ((at - from) / (to - from)).clamp(0., 1.);
    k * k * (3. - 2. * k)
}

/// Chance, the same each time.
#[derive(Clone, Debug)]
struct Chance(u32);

impl Chance {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x6d2b_79f5);
        let mut x = (self.0 ^ (self.0 >> 15)).wrapping_mul(1 | self.0);
        x = x.wrapping_add((x ^ (x >> 7)).wrapping_mul(61 | x)) ^ x;
        ((x ^ (x >> 14)) >> 8) as f32 / 16_777_216.
    }

    fn between(&mut self, low: f32, high: f32) -> f32 {
        mix(low, high, self.next())
    }
}

/// What makes one move unlike another.
#[derive(Clone, Copy, Debug)]
struct Nature {
    /// The body, slow and soft; its lean; the eyes, which lead.
    body: Hold,
    lean: Hold,
    eyes: Hold,
    /// How long a breath is, in seconds, and how deep.
    breath: (f32, f32),
    /// How far it glances.
    look: f32,
    /// How slowly it blinks.
    blink: f32,
    /// Eyes at rest: half their width and height, how far from the middle,
    /// how high.
    eye: [f32; 4],
    /// How much larger they are when it is small.
    big: f32,
    /// A hop: how high, how long, how hard it lands, how many.
    hop: (f32, f32, f32, u8),
}

fn nature(kind: Kind) -> Nature {
    match kind {
        Kind::Drop => Nature {
            body: (2.1, 0.27),
            lean: (1.6, 0.42),
            eyes: (5.5, 0.72),
            breath: (3.1, 0.022),
            look: 1.,
            blink: 1.,
            eye: [0.105, 0.2, 0.3, 0.1],
            big: 1.3,
            hop: (0.34, 0.46, 0.2, 1),
        },
        Kind::Veil => Nature {
            body: (0.95, 0.62),
            lean: (0.8, 0.7),
            eyes: (2.6, 0.95),
            breath: (4.6, 0.035),
            look: 0.7,
            blink: 1.6,
            eye: [0.092, 0.158, 0.31, 0.05],
            big: 1.42,
            hop: (0.12, 1.1, 0.04, 1),
        },
        Kind::Mochi => Nature {
            body: (2.7, 0.33),
            lean: (2.2, 0.45),
            eyes: (7., 0.65),
            breath: (2.7, 0.028),
            look: 1.1,
            blink: 1.,
            eye: [0.088, 0.104, 0.42, 0.02],
            big: 1.3,
            hop: (0.42, 0.4, 0.22, 2),
        },
        Kind::Nebula => Nature {
            body: (1.25, 0.5),
            lean: (1., 0.6),
            eyes: (4., 0.85),
            breath: (5.2, 0.04),
            look: 0.8,
            blink: 1.,
            eye: [0.118, 0.135, 0.33, 0.04],
            big: 1.22,
            hop: (0.12, 1.1, 0.04, 1),
        },
    }
}

/// How much it feels each mood, for a part of it.
#[derive(Clone, Debug)]
struct Felt([Part; MOODS]);

impl Felt {
    fn new() -> Self {
        Self([Part::default(); MOODS])
    }

    fn goes(&mut self, wanted: &[f32; MOODS], hold: Hold, step: f32) {
        for (part, to) in self.0.iter_mut().zip(wanted) {
            part.goes(*to, hold, step);
        }
    }

    fn of(&self, mood: Mood) -> f32 {
        self.0[mood as usize].at
    }

    /// The same, never past its ends.
    fn much(&self, mood: Mood) -> f32 {
        self.of(mood).clamp(0., 1.)
    }

    fn rests(&self) -> bool {
        self.0.iter().all(|part| part.rests(0.06))
    }
}

/// Something that began, and how long ago. Another can't begin before it
/// ends.
#[derive(Clone, Copy, Debug, Default)]
struct Event {
    since: Option<f32>,
    long: f32,
}

impl Event {
    fn begins(&mut self, long: f32) -> bool {
        let free = self.since.is_none();
        if free {
            *self = Self {
                since: Some(0.),
                long,
            };
        }
        free
    }

    /// Whether it ended in this step.
    fn goes(&mut self, step: f32) -> bool {
        let Some(since) = &mut self.since else {
            return false;
        };
        *since += step;
        let ends = *since >= self.long;
        if ends {
            self.since = None;
        }
        ends
    }
}

/// How loud something is, softened, and as it was a moment ago.
#[derive(Clone, Debug)]
struct Loud {
    told: f32,
    first: f32,
    now: f32,
    was: [f32; TICKS],
    at: usize,
    /// How much of a tick has passed since the last was kept.
    part: f32,
}

impl Loud {
    fn new() -> Self {
        Self {
            told: 0.,
            first: 0.,
            now: 0.,
            was: [0.; TICKS],
            at: 0,
            part: 0.,
        }
    }

    fn goes(&mut self, step: f32) {
        // Told now and then, in steps: up at once, down as a voice dies.
        let time = |to: f32, at: f32| if to > at { 0.016 } else { 0.06 };
        let slow = time(self.told, self.first);
        near(&mut self.first, self.told, slow, step);
        let slow = time(self.first, self.now);
        near(&mut self.now, self.first, slow, step);
        self.part += step * TICKS as f32;
        while self.part >= 1. {
            self.part -= 1.;
            self.at = (self.at + 1) % TICKS;
            self.was[self.at] = self.now;
        }
    }

    /// How loud it was `ago` seconds ago.
    fn ago(&self, ago: f32) -> f32 {
        let ticks = ago * TICKS as f32 - self.part;
        if ticks <= 0. {
            let k = (-ticks / self.part.max(1e-3)).clamp(0., 1.);
            return mix(self.was[self.at], self.now, k);
        }
        let low = ticks as usize;
        let kept = |back: usize| self.was[(self.at + TICKS - back.min(TICKS - 1)) % TICKS];
        mix(kept(low), kept(low + 1), ticks - low as f32)
    }
}

/// A crumb that it takes in as it tidies up.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Crumb {
    pub x: f32,
    pub y: f32,
    pub size: f32,
    /// Which of its colors, from 0 to 1.
    pub color: f32,
}

pub const CRUMBS: usize = 5;

/// A letter that leaves it as it sleeps: from the middle of the picture, in
/// its radii, half as wide as `size`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Zed {
    pub x: f32,
    pub y: f32,
    pub size: f32,
    pub turn: f32,
    /// How much of it is seen.
    pub much: f32,
}

/// Those on their way, then those of one that keeps still.
const RISING: usize = 2;
pub const ZEDS: usize = RISING + 2;
/// How long one is on its way.
const RISES: f32 = 3.6;
/// How long after the first the second leaves.
const NEXT: f32 = 2.6;
/// How deep it breathes asleep, for its height: enough to be seen in the
/// pill, where it is 28 points wide. The one that has feet goes up by all of
/// it.
const DEEP: f32 = 0.15;
const DEEP_ON_FEET: f32 = 0.09;
/// How slowly its head sinks, and how quickly it is up again.
const SINKS: Hold = (0.2, 0.95);
const RIGHTS: Hold = (1.7, 0.5);
/// It is fast asleep after as many seconds: its head stays down for longer,
/// and fewer letters leave it.
const DEEPLY: f32 = 40.;

/// How it stands at an instant: all that is needed to draw it. Its radius is
/// 1, up is up.
#[derive(Clone, Debug, Default)]
pub struct Pose {
    pub wide: f32,
    pub tall: f32,
    pub shear: f32,
    pub roll: f32,
    pub x: f32,
    pub y: f32,
    /// Between -0.5, breathed out, and 0.5.
    pub breath: f32,
    /// How much it stretches the way it goes, and which way that is.
    pub pull: (f32, f32),
    pub yaw: f32,
    pub pitch: f32,
    /// Each eye: half its width and height, how curved, how turned.
    pub left: [f32; 4],
    pub right: [f32; 4],
    pub spacing: f32,
    pub eyes_at: f32,
    /// How open its mouth is, how much it smiles, how wide it is.
    pub mouth: [f32; 3],
    pub modes: [f32; 4],
    pub said: [f32; HEARD],
    pub heard: [f32; HEARD],
    pub listens: f32,
    pub thinks: f32,
    pub speaks: f32,
    pub asks: f32,
    pub joy: f32,
    pub sleeps: f32,
    pub wrong: f32,
    pub level: f32,
    /// How much of it is there, from its first light on.
    pub born: f32,
    /// How far it is gone.
    pub gone: f32,
    /// What it throws as it hops: how far on their way the drops are, and
    /// how far its dust flies.
    pub beads: f32,
    pub burst: f32,
    pub flash: f32,
    /// How far a veil is wound on itself.
    pub wound: f32,
    pub crumbs: [Crumb; CRUMBS],
    pub zeds: [Zed; ZEDS],
    pub seen: f32,
    /// Its clocks. They grow for as long as it lives: only their place in a
    /// turn is ever drawn.
    pub time: f64,
    pub flow: f64,
    pub spin: f64,
    pub drift: f64,
}

impl Pose {
    /// Its values, by name, and the fastest each may go, a second. A blink
    /// is the quickest thing it does: 70 ms to shut its eyes.
    #[cfg(test)]
    pub fn values(&self) -> Vec<(&'static str, f32, f32)> {
        let voice = 45.;
        let mut all = vec![
            ("wide", self.wide, 14.),
            ("tall", self.tall, 14.),
            ("shear", self.shear, 4.),
            ("roll", self.roll, 4.),
            ("x", self.x, 4.),
            ("y", self.y, 24.),
            ("breath", self.breath, 1.6),
            ("pull x", self.pull.0, 6.),
            ("pull y", self.pull.1, 6.),
            ("yaw", self.yaw, 14.),
            ("pitch", self.pitch, 14.),
            ("spacing", self.spacing, 1.),
            ("mouth open", self.mouth[0], 40.),
            ("mouth smile", self.mouth[1], 17.),
            ("mouth wide", self.mouth[2], 3.),
            ("listens", self.listens, 8.),
            ("thinks", self.thinks, 8.),
            ("speaks", self.speaks, 8.),
            ("asks", self.asks, 8.),
            ("joy", self.joy, 8.),
            ("sleeps", self.sleeps, 8.),
            ("wrong", self.wrong, 8.),
            ("level", self.level, voice),
            ("born", self.born, 8.),
            ("gone", self.gone, 8.),
            ("burst", self.burst, 4.),
            ("flash", self.flash, 9.),
            ("wound", self.wound, 3.),
            ("seen", self.seen, 16.),
            ("time", self.time as f32, 1.1),
            ("flow", self.flow as f32, 3.),
            ("spin", self.spin as f32, 2.),
            ("drift", self.drift as f32, 2.),
        ];
        for (names, eye) in [
            (
                ["left wide", "left lid", "left curve", "left turn"],
                self.left,
            ),
            (
                ["right wide", "right lid", "right curve", "right turn"],
                self.right,
            ),
        ] {
            all.extend(
                names
                    .into_iter()
                    .zip(eye)
                    .zip([3., 9., 18., 3.])
                    .map(|((n, v), m)| (n, v, m)),
            );
        }
        all.extend(self.modes.map(|mode| ("mode", mode, 4.)));
        all.extend(self.said.map(|loud| ("said", loud, voice)));
        all.extend(self.heard.map(|loud| ("heard", loud, voice)));
        // A crumb comes from nothing and goes to nothing: its place only
        // matters as much as it can be seen.
        for crumb in &self.crumbs {
            all.push(("crumb", crumb.size, 2.));
            all.push(("crumb x", crumb.x * self.wide * crumb.size, 2.4));
            all.push(("crumb y", crumb.y * self.tall * crumb.size, 2.4));
        }
        for zed in &self.zeds {
            let much = zed.much * zed.size;
            all.push(("zed", much, 2.));
            all.push(("zed x", zed.x * much, 2.4));
            all.push(("zed y", zed.y * much, 4.));
            all.push(("zed turn", zed.turn * much, 2.));
        }
        all
    }
}

#[derive(Clone, Debug)]
pub struct Life {
    kind: Kind,
    nature: Nature,
    mood: Mood,
    chance: Chance,
    /// What it feels, for its eyes, its body, its lean and its colors. The
    /// body and the lean are told a little late.
    eyes: Felt,
    body: Felt,
    lean: Felt,
    calm: Felt,
    late: [f32; MOODS],
    talks: Part,
    ears: Part,
    /// How its shut eyes bend, up when glad and down when asleep, and how
    /// much its mouth smiles and its eyes slant: all slower than the lids,
    /// or they would snap.
    bends: Part,
    slants: Part,
    smiles: Part,
    said: Loud,
    heard: Loud,

    /// Its height, which swings when it is struck, and three ways its skin
    /// rings.
    bounce: Part,
    rings: [Part; 3],
    breath: f32,

    /// Where it looks when it likes, and when to look elsewhere.
    glance: (f32, f32),
    glance_in: f32,
    /// For how long nothing happened.
    idle: f32,
    /// For how long nothing began to move it: it takes a while to show.
    stirred: f32,
    strays: bool,
    looks: [Part; 2],
    leans: [Part; 2],
    /// Where it looks as it thinks or works.
    ponder: usize,
    ponder_in: f32,
    ponders: Part,
    ponders_lean: Part,
    scan: (f32, f32),
    scan_in: f32,
    scans: [Part; 2],
    /// What it is shown to look at: where, how much, and both softened.
    shown: Option<(f32, f32)>,
    gaze: [Part; 2],
    minds: Part,

    blink: Event,
    blink_in: f32,
    nod: Event,
    /// Asleep, how far its head has sunk, to which side, and when that
    /// changes: down, then up with a start.
    sinks: Part,
    sunk: bool,
    side: f32,
    sinks_in: f32,
    zeds: [Event; RISING],
    zed_in: [f32; RISING],
    /// It is woken: its eyes open wide.
    starts: Event,
    shake: Event,
    hop: Event,
    hops: u8,
    /// How much of a hop this one is.
    much: f32,
    beads: Event,
    burst: Event,
    flash: Event,
    wound: Part,
    cheer: f32,
    nudge_in: f32,
    tap_in: f32,
    chew: f64,
    crumbs: [Event; CRUMBS],
    crumb_in: f32,
    crumb_next: usize,
    /// Where each crumb comes from.
    crumb_from: [f32; CRUMBS],

    /// How it comes and goes, each kind in its own way.
    born: Part,
    gone: Part,
    gathers: Part,
    /// How large it has grown, for one that comes from nothing.
    grown: Part,
    /// How much it is seen: under reduced motion it only fades.
    seen: Part,
    wakes: Part,
    high: f32,
    climbs: f32,
    /// How fast, softened: a landing stops it at once.
    rush: f32,
    /// How long it still crouches before it leaves.
    crouch: f32,
    lies: bool,

    pull: ((f32, f32), [Part; 2]),
    /// Not under reduced motion.
    lively: Part,
    still: bool,
    time: f64,
    flow: f64,
    spin: f64,
    drift: f64,

    #[cfg(test)]
    pub fault: Option<Fault>,
    #[cfg(test)]
    age: f64,
}

/// What made the ball of the mockup flicker, to be put back.
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fault {
    /// How far it turned is forgotten with the mood that turned it.
    ForgetsItsTurns,
    /// Where it is in its breath is its age divided by how long a breath is.
    BreathOfItsAge,
    /// A change of mood cuts a blink short.
    CutsItsBlinks,
    /// It leaves and comes back from set shapes.
    StartsAgain,
}

impl Life {
    pub fn new(kind: Kind) -> Self {
        Self {
            kind,
            nature: nature(kind),
            mood: Mood::Away,
            chance: Chance(match kind {
                Kind::Drop => 3,
                Kind::Veil => 17,
                Kind::Mochi => 41,
                Kind::Nebula => 71,
            }),
            eyes: Felt::new(),
            body: Felt::new(),
            lean: Felt::new(),
            calm: Felt::new(),
            late: [0.; MOODS],
            talks: Part::default(),
            ears: Part::default(),
            bends: Part::default(),
            slants: Part::default(),
            smiles: Part::at(0.55),
            said: Loud::new(),
            heard: Loud::new(),
            bounce: Part::default(),
            rings: [Part::default(); 3],
            breath: 0.,
            glance: (0., 0.),
            glance_in: 0.9,
            idle: 0.,
            stirred: 0.,
            strays: false,
            looks: [Part::default(); 2],
            leans: [Part::default(); 2],
            ponder: 0,
            ponder_in: 0.,
            ponders: Part::default(),
            ponders_lean: Part::default(),
            scan: (0., 0.),
            scan_in: 0.,
            scans: [Part::default(); 2],
            shown: None,
            gaze: [Part::default(); 2],
            minds: Part::default(),
            blink: Event::default(),
            blink_in: 2.,
            nod: Event::default(),
            sinks: Part::default(),
            sunk: false,
            side: 1.,
            sinks_in: 0.,
            zeds: [Event::default(); RISING],
            zed_in: [f32::MAX; RISING],
            starts: Event::default(),
            shake: Event::default(),
            hop: Event::default(),
            hops: 0,
            much: 1.,
            beads: Event::default(),
            burst: Event::default(),
            flash: Event::default(),
            wound: Part::default(),
            cheer: 0.,
            nudge_in: 1.1,
            tap_in: 0.3,
            chew: 0.,
            crumbs: [Event::default(); CRUMBS],
            crumb_in: 0.,
            crumb_next: 0,
            crumb_from: [0.; CRUMBS],
            born: Part::default(),
            gone: Part::default(),
            gathers: Part::default(),
            grown: Part::default(),
            seen: Part::default(),
            wakes: Part::default(),
            high: 0.,
            climbs: 0.,
            rush: 0.,
            crouch: 0.,
            lies: false,
            pull: ((0., 0.), [Part::default(); 2]),
            lively: Part::at(1.),
            still: false,
            time: 0.,
            flow: 0.,
            spin: 0.,
            drift: 0.,
            #[cfg(test)]
            fault: None,
            #[cfg(test)]
            age: 60.,
        }
    }

    /// The same one, made of something else from now on.
    pub fn made_of(&self, kind: Kind) -> Self {
        let mut other = self.clone();
        (other.kind, other.nature) = (kind, nature(kind));
        // On its feet, whichever way the other one stood.
        if self.is_here() {
            other.bounce.struck(-0.12, other.nature.body, 0.16);
            other.lies = self.high == 0.;
        }
        other
    }

    pub fn kind(&self) -> Kind {
        self.kind
    }

    pub fn mood(&self) -> Mood {
        self.mood
    }

    fn is_here(&self) -> bool {
        self.mood != Mood::Away
    }

    /// Whether nothing of it can be seen, nor will.
    pub fn is_away(&self) -> bool {
        !self.is_here() && self.seen.at == 0.
    }

    pub fn feels(&mut self, mood: Mood) {
        if mood == self.mood {
            return;
        }
        (self.idle, self.stirred) = (0., 0.);
        let was = std::mem::replace(&mut self.mood, mood);
        #[cfg(test)]
        match self.fault {
            Some(Fault::ForgetsItsTurns) if mood == Mood::Asks => self.spin = 0.,
            Some(Fault::CutsItsBlinks) => self.blink = Event::default(),
            Some(Fault::StartsAgain) => (self.gathers, self.gone) = Default::default(),
            _ => {}
        }
        if mood == Mood::Away {
            // It gathers itself before it jumps.
            self.crouch = if self.lies { 0.13 } else { 0. };
            return;
        }
        if was == Mood::Away {
            if self.seen.at == 0. {
                self.arrives();
            }
            self.blink_in = self.blink_in.max(0.75);
        } else {
            // The body answers every change: it crouches, then springs.
            let much = if mood == Mood::Sleeps { 0.4 } else { 1. };
            self.bounce.struck(-0.1 * much, self.nature.body, 0.15);
            for (ring, hold) in self.rings.iter_mut().zip(RINGS) {
                ring.struck(much, hold, 1.4);
            }
        }
        if was == Mood::Sleeps {
            // It is up at once. What pleases it has a hop of its own.
            self.sunk = false;
            self.zed_in = [f32::MAX; RISING];
            self.starts.begins(0.7);
            if mood != Mood::Pleased && self.hop.since.is_none() {
                self.hops = 1;
                self.hops_once(0.5);
            }
        }
        match mood {
            Mood::Pleased => {
                if self.hop.since.is_none() {
                    self.hops = self.nature.hop.3;
                    self.hops_once(1.);
                }
            }
            Mood::Sleeps => {
                self.nod.begins(1.1);
                (self.sunk, self.sinks_in) = (false, 1.4);
                self.zed_in = [1.6, 1.6 + NEXT];
            }
            Mood::Wrong => {
                self.shake.begins(0.85);
                self.blinks_in(0.03);
            }
            Mood::Asks => {
                self.nudge_in = 1.1;
                self.blinks_in(0.03);
            }
            Mood::Thinks => {
                (self.ponder, self.ponder_in) = (0, 0.);
                self.blinks_in(0.03);
            }
            Mood::Works => {
                self.scan_in = 0.;
                self.blinks_in(0.03);
            }
            _ => self.blinks_in(0.03),
        }
    }

    pub fn hears(&mut self, user: f32, voice: f32) {
        (self.heard.told, self.said.told) = (user.clamp(0., 1.), voice.clamp(0., 1.));
    }

    pub fn looks_at(&mut self, toward: Option<(f32, f32)>) {
        let shown = toward.map(|(x, y)| {
            // Far or near, it only turns so far.
            let by = 1.2 / (2.2 + x.hypot(y));
            (x * by, -y * by)
        });
        let same = match (self.shown, shown) {
            (Some(was), Some(is)) => (was.0 - is.0).hypot(was.1 - is.1) < 0.01,
            (was, is) => was == is,
        };
        if !same {
            self.stirred = 0.;
        }
        self.shown = shown;
    }

    pub fn is_pushed(&mut self) {
        self.stirred = 0.;
        self.bounce.struck(-0.13, self.nature.body, 0.17);
        for (ring, hold) in self.rings.iter_mut().zip(RINGS) {
            ring.struck(1.2, hold, 1.5);
        }
    }

    pub fn keeps_still(&mut self, still: bool) {
        if still != self.still {
            self.stirred = 0.;
        }
        self.still = still;
    }

    /// How fast it is taken somewhere, in its own widths a second.
    pub fn is_pulled(&mut self, (x, y): (f32, f32)) {
        if (self.pull.0.0 - x).hypot(self.pull.0.1 + y) > 0.05 {
            self.stirred = 0.;
        }
        self.pull.0 = (x, -y);
    }

    /// Stands where it comes from, where nothing of it is seen.
    fn arrives(&mut self) {
        (self.born, self.gone, self.gathers, self.grown) = Default::default();
        self.wakes = Part::default();
        (self.climbs, self.lies, self.crouch) = (0., false, 0.);
        self.high = match self.kind {
            Kind::Drop => 1.5,
            Kind::Mochi => -2.3,
            _ => 0.,
        };
        if self.still {
            (self.high, self.lies) = (0., true);
            self.gathers = Part::at(1.);
            self.grown = Part::at(1.);
            self.wakes = Part::at(1.);
            self.born = Part::at(1.);
        } else if self.kind == Kind::Nebula {
            self.flash.begins(1.2);
        }
    }

    fn hops_once(&mut self, much: f32) {
        if self.still || self.hops == 0 {
            return;
        }
        self.hops -= 1;
        self.much = much;
        self.hop.begins(CROUCH + self.nature.hop.1);
        if much == 1. {
            match self.kind {
                Kind::Drop => {
                    self.beads.begins(1.05);
                }
                Kind::Nebula => {
                    self.burst.begins(3.4);
                }
                _ => {}
            }
        }
    }

    fn blinks_in(&mut self, wait: f32) {
        self.blink_in = self.blink_in.min(wait);
    }

    /// As if it had lived for so many seconds more.
    #[cfg(test)]
    pub fn grows_old(&mut self, seconds: f64) {
        self.time += seconds;
        self.flow += seconds * 0.8;
        self.spin += seconds * 0.3;
        self.drift += seconds * 0.3;
        self.chew += seconds;
    }

    /// How closely it is to be drawn: whether something quick goes on.
    pub fn is_calm(&self) -> bool {
        let quiet = |loud: &Loud| loud.told < 0.01 && loud.now < 0.01;
        // Slower than those, none goes a twentieth of a pixel from a calm
        // frame to the next, in a ball 28 points wide.
        let body = [
            &self.bounce,
            &self.born,
            &self.gone,
            &self.gathers,
            &self.grown,
        ];
        let mut body = body
            .into_iter()
            .chain([&self.seen, &self.wakes])
            .chain(&self.pull.1);
        let mut face = self.looks.iter().chain(&self.leans).chain(&self.gaze);
        self.stirred > 0.12
            && matches!(self.mood, Mood::Waits | Mood::Listens | Mood::Sleeps)
            && (quiet(&self.said) || self.talks.at.abs() < 0.01)
            && (quiet(&self.heard) || self.ears.at.abs() < 0.01)
            && [&self.eyes, &self.body, &self.lean, &self.calm]
                .iter()
                .all(|felt| felt.rests())
            && body.all(|part| part.rests(0.06))
            && face.all(|part| part.rests(0.25))
            && self.rings.iter().all(|part| part.rests(1.))
            && self.sinks.rests(0.7)
            && [
                self.blink,
                self.nod,
                self.shake,
                self.hop,
                self.beads,
                self.burst,
                self.flash,
                self.starts,
            ]
            .iter()
            .chain(&self.crumbs)
            .all(|event| event.since.is_none())
            && self.lies_still()
    }

    /// For how long nothing quick begins of itself, in seconds.
    pub fn stays_calm(&self) -> f32 {
        let blinks = match self.mood {
            // Its head goes up at once.
            Mood::Sleeps if self.sunk && !self.still => self.sinks_in,
            Mood::Sleeps => f32::MAX,
            _ => self.blink_in,
        };
        let glances = if self.glances() {
            self.glance_in
        } else {
            f32::MAX
        };
        blinks.min(glances).clamp(0., 60.)
    }

    /// Whether it moves in its sleep, more than with its breath: a letter is
    /// on its way, or its head.
    pub fn stirs(&self) -> bool {
        self.zeds.iter().any(|zed| zed.since.is_some()) || !self.sinks.rests(0.12)
    }

    /// How far it and its light go from its middle: left, right, down, up.
    pub fn reach(&self) -> [f32; 4] {
        let pose = self.pose(1.);
        let mut all = self.body_reach(&pose);
        for zed in pose.zeds.iter().filter(|zed| zed.much > 0.) {
            let far = zed.size * 1.7;
            all = [
                all[0].min(zed.x - far),
                all[1].max(zed.x + far),
                all[2].min(zed.y - far),
                all[3].max(zed.y + far),
            ];
        }
        all
    }

    fn body_reach(&self, pose: &Pose) -> [f32; 4] {
        let (x, y) = (pose.x, pose.y);
        // Pulled, it is longer. Its light keeps its size as it stretches:
        // what leaves it doesn't.
        let longer = 1. + pose.pull.0.hypot(pose.pull.1);
        let tidies = pose.crumbs.iter().any(|crumb| crumb.size > 0.);
        let more = if tidies { 0.12 } else { 0. };
        if self.kind == Kind::Mochi {
            // It has no light, but a shadow, on the ground.
            let wide = 1.7 + pose.shear.abs() + more;
            let high = 1.55 + 2. * more;
            let (wide, high) = if tidies {
                (wide * longer, high * longer)
            } else {
                (wide, high)
            };
            return [x - wide, x + wide, -1.6, (y + high).max(-1.5)];
        }
        let stretches = match self.kind {
            Kind::Drop => tidies || pose.thinks > 0. || pose.beads > 0.,
            Kind::Veil => true,
            Kind::Mochi | Kind::Nebula => tidies,
        };
        let by = |scale: f32| {
            if stretches {
                scale.max(1.) * longer
            } else {
                1.
            }
        };
        let view = view(self.kind);
        let (wide, high) = (view * by(pose.wide) + more, view * by(pose.tall) + more);
        [x - wide, x + wide, y - high, y + high]
    }

    fn lies_still(&self) -> bool {
        self.lies || matches!(self.kind, Kind::Veil | Kind::Nebula)
    }

    pub fn lives(&mut self, seconds: f32) {
        let seconds = seconds.clamp(0., LONGEST);
        let steps = (seconds / STEP).ceil().max(1.);
        for _ in 0..steps as u32 {
            self.goes(seconds / steps);
        }
    }

    fn goes(&mut self, step: f32) {
        let n = self.nature;
        let here = self.is_here();
        let mut wanted = [0.; MOODS];
        if here {
            wanted[self.mood as usize] = 1.;
        }
        for (late, to) in self.late.iter_mut().zip(wanted) {
            near(late, to, 0.045, step);
        }
        self.eyes.goes(&wanted, n.eyes, step);
        self.calm.goes(&wanted, CALM, step);
        self.body.goes(&self.late, n.body, step);
        self.lean.goes(&self.late, n.lean, step);
        self.talks.goes(wanted[Mood::Speaks as usize], QUICK, step);
        self.ears.goes(wanted[Mood::Listens as usize], QUICK, step);
        let is = |mood| wanted[mood as usize];
        let arch = if self.kind == Kind::Veil { 0.8 } else { 1.02 };
        let bend = arch * is(Mood::Pleased) - 0.62 * is(Mood::Sleeps);
        self.bends.goes(bend, (4.5, 0.95), step);
        let smile = 0.55 + 0.5 * is(Mood::Pleased)
            - 0.45 * is(Mood::Thinks)
            - 0.25 * is(Mood::Sleeps)
            - 1.2 * is(Mood::Wrong);
        self.smiles.goes(smile, (4., 0.9), step);
        let slant = 0.1 * is(Mood::Asks) - 0.08 * is(Mood::Thinks) - 0.2 * is(Mood::Wrong);
        self.slants.goes(slant, (3., 0.8), step);
        self.said.goes(step);
        self.heard.goes(step);
        self.lively
            .goes(if self.still { 0. } else { 1. }, QUICK, step);

        self.moves_its_eyes(step);
        self.comes_and_goes(step);
        near(&mut self.rush, self.climbs.abs(), 0.03, step);

        // Its height, and the shake of its skin.
        let crouches = if self.crouch > 0. { -0.24 } else { 0. };
        self.bounce.goes(crouches, n.body, step);
        for (ring, hold) in self.rings.iter_mut().zip(RINGS) {
            ring.goes(0., hold, step);
        }
        if self.hop.goes(step) {
            self.bounce.struck(-n.hop.2 * self.much, n.body, 0.3);
            self.hops_once(0.55);
        }
        self.beads.goes(step);
        self.burst.goes(step);
        self.flash.goes(step);
        self.wound
            .goes(3. * wanted[Mood::Thinks as usize], (0.22, 0.95), step);
        self.nod.goes(step);
        self.starts.goes(step);
        self.sleeps(step);
        self.shake.goes(step);
        let cheers = self.hop.since.is_some_and(|since| since < 0.3);
        let slow = if cheers { 0.06 } else { 0.55 };
        near(&mut self.cheer, if cheers { 1. } else { 0. }, slow, step);

        match self.mood {
            // Asked, it nudges now and then.
            Mood::Asks => {
                self.nudge_in -= step;
                if self.nudge_in <= 0. {
                    self.nudge_in = 1.9;
                    self.bounce.struck(0.045, n.body, 0.15);
                }
            }
            // At work, it taps along.
            Mood::Works => {
                self.tap_in -= step;
                if self.tap_in <= 0. {
                    self.tap_in = self.chance.between(0.22, 0.6);
                    let much = self.chance.between(0.015, 0.04);
                    self.bounce.struck(-much, n.body, 0.12);
                    self.rings[1].struck(0.25, RINGS[1], 1.2);
                }
            }
            _ => {}
        }
        self.takes_crumbs(step);

        // Its clocks, each at a rate that changes slowly.
        let asleep = self.calm.much(Mood::Sleeps);
        let lively = f64::from(self.lively.at.clamp(0., 1.));
        let thinks = f64::from(self.calm.much(Mood::Thinks));
        let passed = f64::from(step) * lively;
        self.breath += step / (n.breath.0 * mix(1., SLOWER, asleep));
        self.breath -= self.breath.floor();
        #[cfg(test)]
        {
            self.age += f64::from(step);
            if self.fault == Some(Fault::BreathOfItsAge) {
                let long = f64::from(n.breath.0 * mix(1., SLOWER, asleep));
                self.breath = (self.age / long).fract() as f32;
            }
        }
        self.time += passed * (1. - 0.45 * f64::from(asleep));
        self.flow += passed
            * (0.42
                + 0.75 * thinks
                + 0.45 * f64::from(self.calm.much(Mood::Speaks))
                + 0.6 * f64::from(self.calm.much(Mood::Pleased))
                + 0.35 * f64::from(self.calm.much(Mood::Works))
                + 0.3 * f64::from(self.calm.much(Mood::Tidies))
                - 0.26 * f64::from(asleep));
        self.spin += passed * (thinks + 0.35 * f64::from(self.calm.much(Mood::Tidies)));
        self.drift += passed * f64::from(self.calm.much(Mood::Listens));
        self.chew += passed * 2.3 * f64::from(self.calm.much(Mood::Tidies));

        let (x, y) = self.pull.0;
        let fast = x.hypot(y);
        // Past some speed it stretches no more.
        let much = if self.still {
            0.
        } else {
            0.26 * fast / (fast + 9.) / fast.max(1e-3)
        };
        self.pull.1[0].goes(x * much, (6., 0.8), step);
        self.pull.1[1].goes(y * much, (6., 0.8), step);
    }

    /// Its head sinks, little by little, and it rights itself with a start,
    /// half awake; letters leave it as it breathes out.
    fn sleeps(&mut self, step: f32) {
        let asleep = self.mood == Mood::Sleeps && !self.still;
        let deeply = eased(self.idle, DEEPLY * 0.5, DEEPLY * 1.5);
        if asleep {
            self.sinks_in -= step;
            if self.sinks_in <= 0. {
                self.sunk = !self.sunk;
                if self.sunk {
                    self.side = if self.chance.next() < 0.5 { -1. } else { 1. };
                    self.sinks_in = self.chance.between(3.6, 5.) * (1. + deeply);
                } else {
                    self.sinks_in = self.chance.between(2.4, 4.5) * (1. + 4. * deeply);
                    self.nod.begins(0.7);
                    self.bounce.struck(0.07, self.nature.body, 0.15);
                }
            }
        }
        // It only leans the other way once it is upright.
        let sunk = asleep && self.sunk;
        let to = if sunk { self.side } else { 0. };
        self.sinks.goes(to, if sunk { SINKS } else { RIGHTS }, step);

        for (zed, wait) in self.zeds.iter_mut().zip(&mut self.zed_in) {
            zed.goes(step);
            if asleep {
                *wait -= step;
                if *wait <= 0. && zed.begins(RISES) {
                    // With every breath, then with one of three.
                    let breaths = if deeply > 0.5 { 3. } else { 1. };
                    let breath = self.nature.breath.0 * SLOWER;
                    *wait = breath * breaths * if breath < RISES + NEXT { 2. } else { 1. };
                }
            }
        }
    }

    fn glances(&self) -> bool {
        matches!(
            self.mood,
            Mood::Waits | Mood::Speaks | Mood::Asks | Mood::Wrong
        )
    }

    fn free(&self) -> f32 {
        let calm = |mood| self.calm.much(mood);
        let taken = calm(Mood::Listens)
            .max(calm(Mood::Thinks))
            .max(calm(Mood::Works))
            .max(calm(Mood::Speaks) * 0.55)
            .max(calm(Mood::Asks) * 0.9)
            .max(calm(Mood::Pleased))
            .max(calm(Mood::Tidies))
            .max(calm(Mood::Wrong) * 0.8)
            .max(calm(Mood::Sleeps));
        1. - taken
    }

    fn moves_its_eyes(&mut self, step: f32) {
        let n = self.nature;
        // Left alone, it looks around less and less.
        self.idle += step;
        self.stirred += step;
        let idle = 1. + 3. * eased(self.idle, 10., 60.);
        // It only glances around when nothing holds its eyes.
        if self.glances() {
            self.glance_in -= step;
        }
        if self.glance_in <= 0. {
            self.stirred = 0.;
            // Home more often than not.
            self.strays = !self.strays || self.chance.next() < 0.25;
            let side = if self.chance.next() < 0.5 { -1. } else { 1. };
            self.glance = if self.strays {
                (
                    side * self.chance.between(0.35, 1.),
                    self.chance.between(-0.32, 0.58),
                )
            } else {
                (self.chance.between(-0.08, 0.08), 0.)
            };
            self.glance_in = if self.strays {
                self.chance.between(0.55, 1.45)
            } else {
                self.chance.between(0.9, 2.5) * idle
            };
            if self.strays && self.chance.next() < 0.45 && self.free() > 0.6 {
                self.blinks_in(0.02);
            }
        }
        for (parts, hold) in [(&mut self.looks, n.eyes), (&mut self.leans, n.lean)] {
            parts[0].goes(self.glance.0, hold, step);
            parts[1].goes(self.glance.1, hold, step);
        }

        // Thinking, they go up, one side, then the other.
        const PONDERS: [(f32, f32); 5] = [
            (-0.8, 1.35),
            (0.75, 0.95),
            (0.45, 1.1),
            (-0.7, 1.2),
            (-0.3, 1.),
        ];
        self.ponder_in -= step;
        if self.ponder_in <= 0. {
            self.ponder = (self.ponder + 1) % PONDERS.len();
            self.ponder_in = PONDERS[self.ponder].1;
        }
        self.ponders.goes(PONDERS[self.ponder].0, (3., 0.85), step);
        self.ponders_lean.goes(PONDERS[self.ponder].0, n.lean, step);

        // Working, they go over what it does, as one reads.
        self.scan_in -= step;
        if self.scan_in <= 0. {
            let next = self.scan.0 + self.chance.between(0.25, 0.6);
            self.scan = if next > 1. {
                (-0.8, self.chance.between(-0.5, 0.5))
            } else {
                (next, self.scan.1)
            };
            self.scan_in = self.chance.between(0.2, 0.55);
        }
        self.scans[0].goes(self.scan.0, (4.5, 0.9), step);
        self.scans[1].goes(self.scan.1, (4.5, 0.9), step);

        self.minds
            .goes(if self.shown.is_some() { 1. } else { 0. }, (2., 0.95), step);
        if let Some((x, y)) = self.shown {
            // Nothing was looked at until now: it doesn't cross the face.
            if self.minds.at < 1e-3 {
                self.gaze = [Part::at(x), Part::at(y)];
            }
            self.gaze[0].goes(x, (4., 0.85), step);
            self.gaze[1].goes(y, (4., 0.85), step);
        }

        self.blink.goes(step);
        if self.mood != Mood::Sleeps {
            self.blink_in -= step;
        }
        if self.blink_in <= 0. && self.blink.begins(0.26 * n.blink) {
            self.blink_in = if self.chance.next() < 0.17 {
                0.3 * n.blink
            } else {
                self.chance.between(2.1, 5.5)
            };
        }
    }

    fn comes_and_goes(&mut self, step: f32) {
        let here = self.is_here();
        let yes = if here { 1. } else { 0. };
        if self.is_away() {
            return;
        }
        if self.still {
            // It only fades.
            self.seen.goes(yes, (2.6, 0.95), step);
            for part in [
                &mut self.born,
                &mut self.gathers,
                &mut self.grown,
                &mut self.wakes,
            ] {
                part.goes(1., QUICK, step);
            }
            self.gone.goes(0., QUICK, step);
            near(&mut self.high, 0., 0.1, step);
            (self.climbs, self.lies) = (0., true);
        } else {
            self.seen.goes(1., (6., 0.95), step);
            self.born.goes(
                if self.kind == Kind::Nebula { 1. } else { yes },
                (1.6, 0.95),
                step,
            );
            match self.kind {
                Kind::Drop => self.falls_and_rises(step),
                Kind::Mochi => self.jumps_in_and_out(step),
                Kind::Veil => {
                    self.gathers.goes(yes, (1.2, 0.62), step);
                    self.gone.goes(0., QUICK, step);
                    self.lies = true;
                }
                Kind::Nebula => {
                    self.gathers.goes(1., (1.2, 0.62), step);
                    self.gone.goes(1. - yes, (1.1, 0.95), step);
                    self.lies = true;
                }
            }
            if !matches!(self.kind, Kind::Drop | Kind::Mochi) {
                self.grown.goes(1., QUICK, step);
                near(&mut self.high, 0., 0.1, step);
                self.climbs = 0.;
            }
            let awake = match self.kind {
                Kind::Mochi => true,
                Kind::Nebula => here && self.born.at > 0.5,
                Kind::Veil => here && self.gathers.at > 0.45,
                Kind::Drop => here && self.gathers.at > 0.6,
            };
            self.wakes
                .goes(if awake { 1. } else { 0. }, (3.2, 0.95), step);
        }
        // Once nothing is left to see, it is where it comes from.
        let left = match self.kind {
            _ if self.still => self.seen.at,
            Kind::Drop => self.grown.at - 0.025,
            Kind::Veil => self.born.at,
            // Falling, it is drawn out: it goes further than it came from.
            Kind::Mochi => self.high + 3.2,
            Kind::Nebula => 0.995 - self.gone.at,
        };
        if !here && left <= 0.002 {
            self.seen = Part::default();
            self.arrives();
        }
    }

    /// A bead falls, spreads where it lands and gathers itself; leaving, it
    /// is drawn up into one.
    fn falls_and_rises(&mut self, step: f32) {
        let here = self.is_here();
        self.gone.goes(0., QUICK, step);
        let grows = if here {
            (1., (4.5, 0.95))
        } else {
            (0., (2.2, 0.95))
        };
        self.grown.goes(grows.0, grows.1, step);
        self.crouch = 0.;
        if here {
            if self.high > 0. || self.climbs > 0. {
                self.climbs -= 75. * step;
                self.high += self.climbs * step;
                if self.high <= 0. {
                    let hard = (-self.climbs / 15.).min(1.);
                    self.bounce.struck(-0.32 * hard, self.nature.body, 0.34);
                    for (ring, hold) in self.rings.iter_mut().zip(RINGS) {
                        ring.struck(1.4 * hard, hold, 1.5);
                    }
                    (self.high, self.climbs, self.lies) = (0., 0., true);
                }
            } else {
                self.lies = true;
            }
        } else {
            self.lies = false;
            self.climbs += 14. * step;
            self.high += self.climbs * step;
        }
        self.gathers
            .goes(if self.lies { 1. } else { 0. }, (3.4, 0.8), step);
    }

    /// It jumps out from below, head first, and drops back there.
    fn jumps_in_and_out(&mut self, step: f32) {
        const WEIGHT: f32 = 30.;
        const LEGS: f32 = 200.;
        self.gone.goes(0., QUICK, step);
        self.gathers.goes(1., QUICK, step);
        self.grown.goes(1., QUICK, step);
        if self.is_here() {
            self.crouch = 0.;
            if self.lies {
                return;
            }
            // From below, it needs the speed that takes it a little over.
            // From further down it is no quicker, it only takes longer.
            let needs = (2. * WEIGHT * (0.22 - self.high).clamp(0., 2.5)).sqrt();
            if self.high < 0. && self.climbs < needs {
                self.climbs = (self.climbs + LEGS * step).min(needs);
            } else {
                self.climbs -= WEIGHT * step;
            }
            let was = self.high;
            self.high += self.climbs * step;
            if self.climbs < 0. && was >= 0. && self.high <= 0. {
                let hard = (-self.climbs / 5.).min(1.);
                self.bounce.struck(-0.26 * hard, self.nature.body, 0.3);
                (self.high, self.climbs, self.lies) = (0., 0., true);
            }
        } else if self.lies {
            self.crouch -= step;
            if self.crouch <= 0. {
                self.lies = false;
                self.climbs = 3.4;
            }
        } else {
            self.climbs -= WEIGHT * step;
            self.high = (self.high + self.climbs * step).max(-3.3);
        }
    }

    fn takes_crumbs(&mut self, step: f32) {
        for crumb in &mut self.crumbs {
            if crumb.goes(step) {
                self.bounce.struck(0.018, self.nature.body, 0.12);
            }
        }
        if self.mood == Mood::Tidies && !self.still {
            self.crumb_in -= step;
            if self.crumb_in <= 0. {
                self.crumb_in = self.chance.between(0.24, 0.42);
                let next = self.crumb_next;
                if self.crumbs[next].begins(1.3) {
                    // All around, never twice from the same side.
                    self.crumb_from[next] = next as f32 * 2.4 + self.chance.between(-0.5, 0.5);
                    self.crumb_next = (next + 1) % CRUMBS;
                }
            }
        }
    }

    /// How shut the lids are.
    fn shut(&self) -> f32 {
        let Some(since) = self.blink.since else {
            return 0.;
        };
        let at = since / self.nature.blink;
        let shut = if at < 0.07 {
            at / 0.07
        } else if at < 0.1 {
            1.
        } else {
            1. - (at - 0.1) / 0.16
        };
        eased(shut, 0., 1.)
    }

    /// How high it is in its hop, and how much taller.
    fn hopping(&self) -> (f32, f32) {
        let Some(since) = self.hop.since else {
            return (0., 0.);
        };
        let (high, long, ..) = self.nature.hop;
        if since < CROUCH {
            return (0., -0.16 * self.much * eased(since, 0., CROUCH));
        }
        let k = ((since - CROUCH) / long).min(1.);
        let (up, down) = (eased(k, 0., 0.2), 1. - eased(k, 0.8, 1.));
        let tall = -0.16 * (1. - up) + up * down * (0.13 * (k * TAU).cos() * (1. - k) + 0.05);
        (high * self.much * 4. * k * (1. - k), tall * self.much)
    }

    /// `small` is 1 for one so small that its eyes are to be larger.
    pub fn pose(&self, small: f32) -> Pose {
        let n = self.nature;
        let e = |mood| self.eyes.of(mood);
        let b = |mood| self.body.of(mood);
        let l = |mood| self.lean.of(mood);
        let c = |mood| self.calm.much(mood);
        let lively = self.lively.at.clamp(0., 1.);
        let time = self.time;
        let wave = |fast: f64, from: f64| ((time * fast + from) % f64::from(TAU)).sin() as f32;

        let talks = self.talks.at.clamp(0., 1.);
        let ears = self.ears.at.clamp(0., 1.);
        let said: [f32; HEARD] = std::array::from_fn(|at| self.said.ago(at as f32 * EVERY) * talks);
        let heard: [f32; HEARD] =
            std::array::from_fn(|at| self.heard.ago(at as f32 * EVERY) * ears);
        let level = said[0];
        // As a body feels it, which is slower.
        let weigh = |loud: &[f32; HEARD]| {
            loud.iter()
                .enumerate()
                .map(|(at, one)| one * (-(at as f32) / 4.).exp())
                .sum::<f32>()
                / 4.5
        };
        let (heavy, heavy_ear) = (weigh(&said), weigh(&heard));

        let minds = self.minds.at.clamp(0., 1.);
        let free = self.free() * lively.max(minds);
        let gaze = |glance: &[Part; 2], at: usize| {
            mix(glance[at].at * n.look * lively, self.gaze[at].at, minds)
        };
        let nods = self.shake.since.map_or(0., |since| {
            let k = since / self.shake.long;
            (k * TAU * 2.5).sin() * (1. - eased(k, 0.35, 1.)) * eased(k, 0., 0.12)
        }) * lively;
        let works = e(Mood::Works);
        let sinks = self.sinks.at * lively;
        let yaw = 0.3 * free * gaze(&self.looks, 0)
            + 0.14 * sinks
            + 0.3 * e(Mood::Thinks) * self.ponders.at * lively
            + 0.16 * e(Mood::Listens)
            + 0.05 * wave(1.9, 0.) * talks
            + works
                * mix(
                    0.17 * self.scans[0].at * lively,
                    0.42 * self.gaze[0].at,
                    minds,
                )
            + 0.34 * nods;
        let pitch = 0.2 * free * gaze(&self.looks, 1)
            + 0.3 * e(Mood::Thinks)
            + 0.05 * e(Mood::Listens) * wave(1.3, 0.)
            + 0.07 * e(Mood::Asks)
            + 0.1 * e(Mood::Pleased)
            - (0.2 + 0.2 * sinks.abs()) * e(Mood::Sleeps)
            - 0.16 * e(Mood::Wrong)
            - 0.13 * e(Mood::Tidies)
            + 0.03 * talks * wave(2.7, 1.)
            + works
                * mix(
                    -0.17 + 0.05 * self.scans[1].at * lively,
                    0.36 * self.gaze[1].at,
                    minds,
                );

        // In faster than out.
        let breath = if self.breath < 0.4 {
            0.5 - 0.5 * (self.breath / 0.4 * PI).cos()
        } else {
            0.5 + 0.5 * ((self.breath - 0.4) / 0.6 * PI).cos()
        } - 0.5;
        let deep = if self.kind == Kind::Mochi {
            DEEP_ON_FEET
        } else {
            DEEP
        };
        let breathes =
            breath * mix(n.breath.1, deep, c(Mood::Sleeps)) * (1. - 0.6 * talks) * lively;

        let leans = self.ponders_lean.at * l(Mood::Thinks) * lively;
        let toward = l(Mood::Works) * mix(0.3, self.gaze[0].at, minds);
        let mut shear = 0.12 * free * gaze(&self.leans, 0)
            + 0.13 * l(Mood::Listens)
            + 0.1 * leans
            + 0.14 * toward;
        let roll = -0.05 * free * gaze(&self.leans, 0) - 0.07 * l(Mood::Listens)
            + 0.18 * l(Mood::Asks)
            - 0.05 * leans
            - 0.09 * l(Mood::Wrong)
            - 0.05 * toward
            + 0.05 * nods
            // It leans the way it sinks. Still, it is as one who dropped off.
            - 0.2 * sinks
            - 0.14 * (1. - lively) * l(Mood::Sleeps);
        let x = 0.05 * l(Mood::Listens) + 0.05 * toward + 0.05 * nods + 0.05 * sinks;

        let (hops, hop_tall) = self.hopping();
        let chews = (self.chew % 1.) as f32 * TAU;
        let mut tall = breathes
            + (self.bounce.at + hop_tall) * lively
            + 0.05 * b(Mood::Asks)
            + 0.05 * b(Mood::Listens)
            - 0.02 * b(Mood::Thinks)
            + 0.04 * b(Mood::Speaks)
            + 0.02 * b(Mood::Works)
            - 0.07 * b(Mood::Wrong)
            - 0.03 * sinks.abs()
            + c(Mood::Tidies) * (-0.03 + 0.03 * chews.sin()) * lively;
        let mut size = 1. + 0.35 * breathes + 0.03 * b(Mood::Asks) + 0.04 * b(Mood::Listens)
            - 0.02 * b(Mood::Thinks)
            + 0.015 * b(Mood::Speaks)
            - 0.035 * b(Mood::Wrong);
        let mut y = (hops + self.high) * 1. + 0.07 * b(Mood::Asks) - 0.03 * b(Mood::Wrong);

        let ring = |at: usize| self.rings[at].at * lively;
        let modes;
        let asleep = b(Mood::Sleeps);
        match self.kind {
            // Liquid: its skin keeps every shake for a while.
            Kind::Drop => {
                modes = [
                    0.018 + 0.05 * ring(0) + 0.055 * heavy,
                    0.014 + 0.035 * ring(1) + 0.03 * level + 0.025 * heavy_ear,
                    0.01 + 0.03 * said[2] + 0.02 * ring(2),
                    0.036 * said[1] + 0.016 * heard[1],
                ];
                tall += -0.03 + 0.17 * (level - heavy) - 0.2 * asleep + 0.05 * heavy_ear;
                size += 0.05 * heavy + 0.03 * heavy_ear;
            }
            Kind::Veil => {
                modes = [0.05 + 0.02 * c(Mood::Thinks), 0.035 + 0.05 * heavy, 0., 0.];
                tall += 0.06 * heavy - 0.24 * asleep + 0.05 * heavy_ear;
                size += 0.09 * heavy + 0.05 * heavy_ear - 0.12 * asleep + 0.1 * self.cheer
                    - 0.05 * b(Mood::Thinks);
                y += 0.03 * wave(0.9, 0.);
            }
            // Soft: it chews what it thinks, and puffs with its words.
            Kind::Mochi => {
                let thinks = c(Mood::Thinks);
                modes = [
                    0.012 * thinks * wave(6.3, 0.),
                    0.02 * thinks * wave(4.1, 1.57),
                    0.,
                    0.,
                ];
                tall += 0.13 * level - 0.05 * heavy - 0.3 * asleep
                    + 0.03 * thinks * wave(7.6, 0.)
                    + 0.06 * heavy_ear;
                size += 0.045 * heavy + 0.03 * heavy_ear;
                shear += 0.1 * wave(3.4, 0.) * talks * heavy;
            }
            Kind::Nebula => {
                modes = [0.03, 0.03 + 0.03 * heavy, 0., 0.];
                tall += 0.02 * wave(0.7, 0.);
                size += 0.1 * heavy + 0.04 * heavy_ear - 0.2 * asleep + 0.12 * self.cheer;
                y += 0.035 * wave(0.8, 1.);
            }
        }
        // However much comes together, it is never crushed.
        let tall = 0.6 * (tall / 0.6).tanh();
        let (mut wide, mut tall) = (size * (1. - tall * 0.85), size * (1. + tall));
        let gathers = self.gathers.at;
        let grown = self.grown.at.clamp(0., 1.);
        match self.kind {
            Kind::Drop => {
                let quick = eased(self.rush, 0., 16.);
                wide *= mix(0.3, 1., gathers) * (1. - 0.1 * quick) * grown;
                tall *= mix(0.46, 1., gathers) * (1. + 0.12 * quick) * grown;
            }
            Kind::Mochi => {
                let quick = eased(self.rush, 1., 14.);
                (wide, tall) = (wide * (1. - 0.18 * quick), tall * (1. + 0.26 * quick));
            }
            // It unfurls from a thread.
            Kind::Veil => {
                wide *= mix(0.05, 1., gathers);
                tall *= mix(1.25, 1., self.born.at);
            }
            Kind::Nebula => {
                let k = mix(0.55, 1., gathers) * (1. + 0.35 * self.gone.at * self.gone.at);
                (wide, tall) = (wide * k, tall * k);
            }
        }
        // Squashed, it stays on what it stands on.
        match self.kind {
            Kind::Mochi => y += tall - 1.,
            Kind::Drop => y += (tall - 1.) * 0.55 * gathers.clamp(0., 1.),
            _ => {}
        }

        let sleeps = e(Mood::Sleeps).clamp(0., 1.);
        let happy = e(Mood::Pleased).clamp(0., 1.);
        let sorry = e(Mood::Wrong);
        let tidies = e(Mood::Tidies).clamp(0., 1.);
        // Falling asleep, the lids give way before they close.
        let nod = self
            .nod
            .since
            .map_or(0., |since| 0.55 * (since / self.nod.long * PI).sin());
        let starts = self
            .starts
            .since
            .map_or(0., |since| (since / self.starts.long * PI).sin().powi(2));
        let shut = self.shut().max(sleeps * (1. - nod)).max(0.45 * tidies);
        let open = 1. + 0.16 * e(Mood::Asks) + 0.1 * e(Mood::Listens)
            - 0.12 * e(Mood::Thinks)
            - 0.14 * works
            - 0.08 * sorry
            + 0.03 * heavy
            + 0.22 * starts * lively;
        let big = mix(1., n.big, small);
        let wakes = self.wakes.at.clamp(0., 1.);
        let eye = |side: f32| {
            let mut wide = n.eye[0] * big;
            let mut high = n.eye[1] * big * open;
            // One eye narrower at thought, one wider at a question.
            if side > 0. {
                let much = if self.kind == Kind::Mochi { 0.18 } else { 0.3 };
                high *= 1. - much * e(Mood::Thinks);
            } else {
                high *= 1. + 0.1 * e(Mood::Asks);
            }
            let thin = (wide * 0.45).min(0.05 * big);
            let closed = shut.max(happy);
            high = mix(high, thin, closed);
            let (glad, wider) = match self.kind {
                Kind::Mochi => (0.75, 0.5),
                Kind::Nebula => (0.35, 0.5),
                Kind::Veil => (0.75, 0.75),
                Kind::Drop => (0.6, 0.5),
            };
            wide *= 1. + (wider * shut).max(glad * happy);
            let curve = self.bends.at * (1. - nod);
            let turned = side * (self.slants.at - if self.kind == Kind::Veil { 0.12 } else { 0. });
            [wide * mix(0.4, 1., wakes), high * wakes, curve, turned]
        };

        let mouth = if self.kind == Kind::Mochi {
            [
                (0.95 * level
                    + 0.35 * e(Mood::Asks) * (1. - talks)
                    + 0.5 * self.cheer * happy
                    + 0.16 * tidies * (0.5 + 0.5 * chews.cos()))
                .clamp(0., 1.),
                self.smiles.at,
                0.1 + 0.03 * happy - 0.045 * e(Mood::Thinks) - 0.02 * works + 0.02 * level,
            ]
        } else {
            [0.; 3]
        };

        let crumbs = std::array::from_fn(|at| {
            let Some(since) = self.crumbs[at].since else {
                return Crumb::default();
            };
            let k = since / self.crumbs[at].long;
            let far = 1.5 - 0.8 * k * k;
            let turn = self.crumb_from[at] + 2.4 * k;
            let y = turn.sin() * far;
            // Those of the one that has feet stay over the ground.
            let up = if self.kind == Kind::Mochi && y < 0. {
                y / (1. - y * 0.55)
            } else {
                y
            };
            Crumb {
                // Told in the widths of the body, it is as far whatever its
                // shape. Leaving, it takes them along.
                x: turn.cos() * far / wide.max(0.6),
                y: up / tall.max(0.6),
                size: 0.1 * eased(k, 0., 0.3) * (1. - 0.3 * k) * (1. - eased(k, 0.88, 1.)),
                color: at as f32 / (CRUMBS - 1) as f32,
            }
        });
        // They leave from beside its head, wherever that is, and rise in the
        // air, not with what it does since. In the pill, they stay in it, over
        // the words.
        let mut zeds = [Zed::default(); ZEDS];
        let sleeps = c(Mood::Sleeps);
        // Seen from afar, they are to be read too.
        let large = mix(0.72, 1., small);
        let zed = |k: f32, size: f32, much: f32| Zed {
            x: 0.84 + 0.6 * k + 0.04 * (k * 7.).sin(),
            y: 0.48 + 0.56 * k,
            size: size * large,
            turn: 0.12 + 0.12 * (k * 5.).cos(),
            much: much * sleeps,
        };
        for (at, event) in self.zeds.iter().enumerate() {
            if let Some(since) = event.since {
                let k = since / event.long;
                let much = eased(k, 0., 0.16) * (1. - eased(k, 0.66, 1.));
                zeds[at] = zed(k, 0.115 + 0.055 * k + 0.01 * at as f32, much * lively);
            }
        }
        for (at, k) in [0.12, 0.92].into_iter().enumerate() {
            zeds[RISING + at] = zed(k, 0.11 + 0.055 * k, 1. - lively);
        }
        let burst = self.burst.since.map_or(0., |since| {
            let u = (since - 0.1).max(0.);
            1.26 * u * (-1.2 * u).exp() * (1. - eased(since, 1.6, 3.4))
        });
        let flash = self
            .flash
            .since
            .map_or(0., |since| (-((since - 0.5) * 7.).powi(2)).exp());

        Pose {
            wide,
            tall,
            shear,
            roll,
            x,
            y,
            breath,
            pull: (self.pull.1[0].at, self.pull.1[1].at),
            yaw,
            pitch,
            left: eye(-1.),
            right: eye(1.),
            spacing: n.eye[2] * mix(1., 1.06, small),
            eyes_at: n.eye[3],
            mouth,
            modes,
            said,
            heard,
            listens: c(Mood::Listens),
            thinks: c(Mood::Thinks),
            speaks: c(Mood::Speaks),
            asks: c(Mood::Asks),
            joy: c(Mood::Pleased),
            sleeps: c(Mood::Sleeps),
            wrong: c(Mood::Wrong),
            level,
            born: self.born.at.clamp(0., 1.),
            gone: self.gone.at.clamp(0., 1.),
            beads: self
                .beads
                .since
                .map_or(0., |since| ((since - 0.3) / 0.75).clamp(0., 1.)),
            burst,
            flash,
            wound: self.wound.at,
            crumbs,
            zeds,
            seen: self.seen.at.clamp(0., 1.),
            time,
            flow: self.flow,
            spin: self.spin,
            drift: self.drift,
        }
    }
}

/// How much longer a breath is asleep.
const SLOWER: f32 = 1.45;
/// It crouches for as long before it hops.
const CROUCH: f32 = 0.12;
/// The three ways the skin of a drop rings.
const RINGS: [Hold; 3] = [(2.4, 0.17), (3.8, 0.13), (5.2, 0.12)];
