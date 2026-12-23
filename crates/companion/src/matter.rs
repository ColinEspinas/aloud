//! What the balls are made of, and how a picture of one is drawn.
//!
//! GPUI takes no shader of ours, so the processor does it, eight points at a
//! time. A picture is small, and only what is on the ball costs anything.

pub mod drop;
pub mod mochi;
pub mod nebula;
pub mod veil;

use crate::Kind;
use crate::life::{EVERY, HEARD, Pose, ZEDS, Zed};
use crate::wide::lanes::{Lanes, WIDEST};
use crate::wide::{All as _, C, Colors as _, F, I, Light, Over, length, light, over};
use std::f64::consts::TAU;

/// How far a picture goes from the middle of the ball, in radii: its light
/// has faded to nothing there.
pub fn view(kind: Kind) -> f32 {
    match kind {
        Kind::Drop | Kind::Mochi => 1.75,
        Kind::Veil => 1.7,
        Kind::Nebula => 1.85,
    }
}

/// The picture to draw on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sheet {
    /// Its width and height, in pixels.
    pub wide: usize,
    pub high: usize,
    /// Where the middle of the ball is on it, between two pixels too, and
    /// how many pixels its radius is.
    pub x: f32,
    pub y: f32,
    pub radius: f32,
    /// From 0 to 1: how much its face is to be read from afar.
    pub small: f32,
    pub dark: bool,
}

/// An angle that only grows, brought back to one turn: a `f32` could no
/// longer tell two frames apart after some hours.
fn turn(angle: f64) -> f32 {
    (angle % TAU) as f32
}

/// Turns by an angle.
#[derive(Clone, Copy, Debug)]
struct Turn {
    cos: f32,
    sin: f32,
}

impl Turn {
    fn by(angle: f64) -> Self {
        let (sin, cos) = (angle % TAU).sin_cos();
        Self {
            cos: cos as f32,
            sin: sin as f32,
        }
    }

    #[inline(always)]
    fn of<L: Lanes>(self, x: F<L>, y: F<L>) -> (F<L>, F<L>) {
        (x * self.cos - y * self.sin, x * self.sin + y * self.cos)
    }
}

/// Where in a noise without end something is read: a whole number of its
/// squares, and the rest.
#[derive(Clone, Copy, Debug, Default)]
struct Far {
    whole: (i32, i32),
    rest: (f32, f32),
}

impl Far {
    fn at((x, y): (f64, f64)) -> Self {
        // It wraps after centuries.
        let whole = |at: f64| at.floor() as i64 as i32;
        Self {
            whole: (whole(x), whole(y)),
            rest: ((x - x.floor()) as f32, (y - y.floor()) as f32),
        }
    }
}

/// A noise in several sizes, each half as strong as the one before, that
/// drifts.
#[derive(Clone, Copy, Debug)]
struct Drift<const N: usize>([Far; N]);

/// Each size of the noise is turned from the one before, by as much.
const TURNED: (f32, f32) = (0.825_335_6, 0.564_642_5);

impl<const N: usize> Drift<N> {
    fn new(at: (f64, f64), finer: f64, moved: f64) -> Self {
        let (mut x, mut y) = at;
        Self(std::array::from_fn(|_| {
            let far = Far::at((x, y));
            let (cos, sin) = (f64::from(TURNED.0), f64::from(TURNED.1));
            (x, y) = (
                (x * cos - y * sin) * finer + moved,
                (x * sin + y * cos) * finer + moved,
            );
            far
        }))
    }
}

/// The two noises of the balls: a broad one of two sizes, a cloudy one of
/// four.
type Slow = Drift<2>;
type Cloud = Drift<4>;

fn slow_at(x: f64, y: f64) -> Slow {
    Drift::new((x, y), 1.9, 4.7)
}

fn cloud_at(x: f64, y: f64) -> Cloud {
    Drift::new((x, y), 2.03, 7.1)
}

#[inline(always)]
fn finer<L: Lanes>(x: F<L>, y: F<L>, by: f32) -> (F<L>, F<L>) {
    let (cos, sin) = (TURNED.0 * by, TURNED.1 * by);
    (x * cos - y * sin, x * sin + y * cos)
}

#[inline(always)]
fn slow<L: Lanes>(x: F<L>, y: F<L>, at: &Slow) -> F<L> {
    let (u, v) = finer(x, y, 1.9);
    noise(x, y, at.0[0]) * 0.68 + noise(u, v, at.0[1]) * 0.32
}

#[inline(always)]
fn cloud<L: Lanes>(mut x: F<L>, mut y: F<L>, at: &Cloud) -> F<L> {
    let mut all: F<L> = 0f32.all();
    let mut much = 0.5;
    for far in at.0 {
        all += noise(x, y, far) * much;
        (x, y) = finer(x, y, 2.03);
        much *= 0.5;
    }
    all
}

/// Whole numbers by chance for a square, always the same. The low bits are
/// the best of them.
#[inline(always)]
fn chance<L: Lanes>(x: I<L>, y: I<L>, seed: i32) -> L::Whole {
    let x = L::times(x.0, L::whole(0x27d4_eb2d));
    let y = L::times(y.0, L::whole(0x1656_67b1));
    let h = L::plus(L::xor(x, y), L::whole(seed));
    let h = L::times(
        L::xor(h, L::down::<15>(h)),
        L::whole(0x85eb_ca6b_u32 as i32),
    );
    L::xor(h, L::down::<13>(h))
}

/// A number from 0 to 1 for a square.
#[inline(always)]
fn hash<L: Lanes>(x: I<L>, y: I<L>) -> F<L> {
    let low = L::and(chance(x, y, 0), L::whole(0x00ff_ffff));
    F(L::number(low)) * (1. / 16_777_216.)
}

#[inline(always)]
fn ease<L: Lanes>(f: F<L>) -> F<L> {
    f * f * f * f.times_plus(6., -15.).times_plus(f, 10.)
}

#[inline(always)]
fn noise<L: Lanes>(x: F<L>, y: F<L>, far: Far) -> F<L> {
    let (x, y) = (x + far.rest.0, y + far.rest.1);
    let ((left, i), (low, j)) = (x.floor(), y.floor());
    let (i, j) = (i.plus(far.whole.0), j.plus(far.whole.1));
    let (u, v) = (ease(x - left), ease(y - low));
    let (i1, j1) = (i.plus(1), j.plus(1));
    let down = hash(i, j).mix(hash(i1, j), u);
    let up = hash(i, j1).mix(hash(i1, j1), u);
    down.mix(up, v)
}

/// What goes round the body: the cosine and the sine of so many times the
/// angle.
#[derive(Clone, Copy)]
struct Round<L> {
    cos: F<L>,
    sin: F<L>,
}

impl<L: Lanes> Round<L> {
    #[inline(always)]
    fn at(x: F<L>, y: F<L>, far: F<L>) -> Self {
        let by = 1. / far.max(1e-4);
        Self {
            cos: x * by,
            sin: y * by,
        }
    }

    #[inline(always)]
    fn and(self, other: Self) -> Self {
        Self {
            cos: self.cos * other.cos - self.sin * other.sin,
            sin: self.sin * other.cos + self.cos * other.sin,
        }
    }

    /// The cosine once turned by `by` more.
    #[inline(always)]
    fn wave(self, by: Turn) -> F<L> {
        self.cos * by.cos - self.sin * by.sin
    }
}

/// Everything about an instant that is the same all over the picture.
pub struct Scene<'a> {
    pose: &'a Pose,
    small: f32,
    dark: bool,
    opacity: f32,
    view: f32,
    /// The width of a drawn point, in radii.
    dot: f32,
    /// From the picture to the resting body.
    to_body: [f32; 6],
    /// How much smaller than at rest it is, for distances.
    scale: f32,
    yaw: Turn,
    pitch: Turn,
    left: Eye,
    right: Eye,
    said: [f32; HEARD],
    heard: [f32; HEARD],
    zeds: [Zed; ZEDS],
    /// Their color.
    pale: Light,
}

#[derive(Clone, Copy)]
struct Eye {
    x: f32,
    y: f32,
    wide: f32,
    high: f32,
    curve: f32,
    turn: Turn,
}

impl<'a> Scene<'a> {
    fn new(pose: &'a Pose, sheet: &Sheet, view: f32, dot: f32) -> Self {
        let (wide, tall) = (pose.wide.max(0.02), pose.tall.max(0.02));
        // Longer the way it goes, thinner across: what was drawn out by m
        // is brought back.
        let (vx, vy) = pose.pull;
        let m = vx.hypot(vy);
        let (along, across) = (1. / (1. + m), 1. + 0.55 * m);
        let (ux, uy) = if m > 1e-6 { (vx / m, vy / m) } else { (1., 0.) };
        let k = along - across;
        let back = [
            across + k * ux * ux,
            k * ux * uy,
            k * ux * uy,
            across + k * uy * uy,
        ];
        let (sin, cos) = pose.roll.sin_cos();
        let (a, b) = (cos * back[0] + sin * back[2], cos * back[1] + sin * back[3]);
        let (c, d) = (
            -sin * back[0] + cos * back[2],
            -sin * back[1] + cos * back[3],
        );
        let (a, b) = ((a - pose.shear * c) / wide, (b - pose.shear * d) / wide);
        let (c, d) = (c / tall, d / tall);
        let lean = -0.4 * pose.shear / wide;
        let eye = |side: f32, [wide, high, curve, turned]: [f32; 4]| Eye {
            x: side * pose.spacing,
            y: pose.eyes_at,
            wide: wide.max(1e-3),
            high: high.max(4e-3),
            curve,
            turn: Turn::by(turned.into()),
        };
        Self {
            pose,
            small: sheet.small,
            dark: sheet.dark,
            opacity: 1.,
            view,
            dot,
            to_body: [
                a,
                b,
                lean - a * pose.x - b * pose.y,
                c,
                d,
                -c * pose.x - d * pose.y,
            ],
            scale: wide.min(tall),
            yaw: Turn::by(pose.yaw.into()),
            pitch: Turn::by(pose.pitch.into()),
            left: eye(-1., pose.left),
            right: eye(1., pose.right),
            said: pose.said.map(|loud| loud * pose.speaks.max(0.)),
            heard: pose.heard.map(|loud| loud * pose.listens.max(0.)),
            zeds: pose.zeds,
            pale: [0.; 3],
        }
    }

    /// The letters that leave it as it sleeps, over the rest.
    #[inline(always)]
    fn zeds<L: Lanes>(&self, x: F<L>, y: F<L>, under: Over<L>) -> Over<L> {
        let mut all = under;
        for zed in self.zeds.iter().filter(|zed| zed.much > 0.) {
            let turn = Turn::by(zed.turn.into());
            let (u, v) = turn.of(x - zed.x, y - zed.y);
            // Two lines, and the one that goes from one to the other.
            const HALF: f32 = std::f32::consts::FRAC_1_SQRT_2;
            let lines = length((u.abs() - zed.size).max(0.), v.abs() - zed.size);
            let (along, across) = ((u + v) * HALF, (u - v) * HALF);
            let slant = length((along.abs() - zed.size / HALF).max(0.), across);
            let thick = zed.size * 0.27;
            let ink = (lines.min(slant) - thick).step(self.dot * 0.75, -self.dot * 0.75);
            all = over((C::of(self.pale), ink * (zed.much * 0.85)), all);
        }
        all
    }

    /// Whether one of them is on a row of the picture.
    fn has_zeds(&self, high: f32, low: f32) -> bool {
        let is = |zed: &&Zed| {
            zed.much > 0. && zed.y - 1.7 * zed.size < high && zed.y + 1.7 * zed.size > low
        };
        self.zeds.iter().any(|zed| is(&zed))
    }

    #[inline(always)]
    fn body<L: Lanes>(&self, x: F<L>, y: F<L>) -> (F<L>, F<L>) {
        let [a, b, e, c, d, f] = self.to_body;
        (x * a + y * b + e, x * c + y * d + f)
    }

    /// Where a point of the body is on the face, which turns the way it
    /// looks, and how much it is on this side.
    #[inline(always)]
    fn face<L: Lanes>(&self, x: F<L>, y: F<L>) -> (F<L>, F<L>, F<L>) {
        let far = x * x + y * y;
        let out = 1. / far.max(1.).sqrt();
        let (x, y, z) = (x * out, y * out, (1. - far).max(0.).sqrt());
        let (y, z) = self.pitch.of(y, z);
        let (x, z) = self.yaw.of(x, z);
        (x, y, z)
    }

    /// The voice over the body, as it was `ago` seconds ago.
    #[inline(always)]
    fn said<L: Lanes>(&self, ago: F<L>) -> F<L> {
        (ago * (1. / EVERY)).within(&self.said)
    }

    #[inline(always)]
    fn heard<L: Lanes>(&self, ago: F<L>) -> F<L> {
        (ago * (1. / EVERY)).within(&self.heard)
    }

    /// How far a point is from where the body is, which its light follows.
    #[inline(always)]
    fn around<L: Lanes>(&self, x: F<L>, y: F<L>) -> F<L> {
        length(x - self.pose.x, y - self.pose.y)
    }

    /// Its light on what is behind.
    #[inline(always)]
    fn halo<L: Lanes>(&self, x: F<L>, y: F<L>, out: F<L>, fades: f32) -> F<L> {
        (out.max(0.) * -fades).exp() * self.around(x, y).step(self.view * 0.98, self.view * 0.3)
    }

    /// Something went wrong: it reddens, as one who is sorry.
    #[inline(always)]
    fn reddened<L: Lanes>(&self, c: C<L>, red: Light, much: f32) -> C<L> {
        let wrong = self.pose.wrong;
        if wrong <= 0. {
            return c;
        }
        let bright = c.r * 0.3 + c.g * 0.55 + c.b * 0.15;
        c.mix(C::of(red).times(bright * 1.1 + 0.36), wrong * much)
    }

    /// The crumbs it takes in, from two of its colors.
    #[inline(always)]
    fn crumbs<L: Lanes>(&self, x: F<L>, y: F<L>, from: Light, to: Light) -> Option<Over<L>> {
        let mut all: Option<Over<L>> = None;
        for crumb in self.pose.crumbs.iter().filter(|crumb| crumb.size > 0.) {
            let edge = self.dot / self.scale * 0.75;
            let far = length(x - crumb.x, y - crumb.y) - crumb.size;
            let color = C::of(from).mix(to, crumb.color);
            // One too small for a pixel is fainter, it doesn't flicker.
            let much = (crumb.size / edge).min(1.);
            let one = (color, far.step(edge, -edge) * much);
            all = Some(match all {
                Some(others) => over(one, others),
                None => one,
            });
        }
        all
    }
}

impl Eye {
    /// Where a point of the face is from its middle.
    #[inline(always)]
    fn from<L: Lanes>(&self, x: F<L>, y: F<L>) -> (F<L>, F<L>) {
        (x - self.x, y - self.y)
    }

    /// How far a point is from its edge, inside when under 0: an upright
    /// lens when open, a line when shut, an arch when it is glad.
    #[inline(always)]
    fn lens<L: Lanes>(&self, x: F<L>, y: F<L>) -> F<L> {
        let (x, y) = self.turn.of(x, y);
        let k = (x * (1. / self.wide)).clamp(-1., 1.);
        let slope = k * (2. * self.curve);
        let y = (y + (k * k - 0.42) * (self.curve * self.wide)) / (1. + slope * slope * 0.8).sqrt();
        let round = self.wide.min(self.high);
        let (bx, by) = (x.abs() - (self.wide - round), y.abs() - (self.high - round));
        length(bx.max(0.), by.max(0.)) + bx.max(by).min(0.) - round
    }
}

/// How a kind is drawn: its color at eight points, and how much of it there
/// is.
pub trait Matter {
    fn at<L: Lanes>(&self, scene: &Scene, x: F<L>, y: F<L>) -> Over<L>;
}

/// The color of what leaves it asleep: one of its own, to be read on what the
/// screen is of.
fn pale(kind: Kind, dark: bool) -> Light {
    match (kind, dark) {
        (Kind::Drop, true) => light(0xff_c4_a0),
        (Kind::Drop, false) => light(0xd8_3a_78),
        (Kind::Veil, true) => light(0xa6_ec_e4),
        (Kind::Veil, false) => light(0x1a_7f_c4),
        (Kind::Mochi, true) => light(0xc3_cc_ff),
        (Kind::Mochi, false) => light(0x65_70_e4),
        (Kind::Nebula, true) => light(0xd3_b9_ff),
        (Kind::Nebula, false) => light(0x6c_3e_e0),
    }
}

/// Draws it whole on `out`, four bytes a pixel, as GPUI takes them: blue,
/// green, red, and how much, by which the colors aren't multiplied.
pub fn draw(kind: Kind, pose: &Pose, sheet: &Sheet, opacity: f32, out: &mut [u8]) {
    assert_eq!(out.len(), sheet.wide * sheet.high * 4);
    // Small, its eyes are a few pixels: each is looked at four times. Dust
    // and light have no edge that would need it.
    let finely = sheet.radius < 24. && matches!(kind, Kind::Drop | Kind::Mochi);
    let dot = if finely { 0.5 } else { 1. } / sheet.radius;
    let scene = Scene {
        opacity: opacity * pose.seen,
        pale: pale(kind, sheet.dark),
        ..Scene::new(pose, sheet, view(kind), dot)
    };
    match kind {
        Kind::Drop => fast(&drop::Drop::new(&scene), &scene, sheet, finely, out),
        Kind::Veil => fast(&veil::Veil::new(&scene), &scene, sheet, finely, out),
        Kind::Mochi => fast(&mochi::Mochi::new(&scene), &scene, sheet, finely, out),
        Kind::Nebula => fast(&nebula::Nebula::new(&scene), &scene, sheet, finely, out),
    }
}

/// With all that this processor can do.
fn fast<M: Matter>(matter: &M, scene: &Scene, sheet: &Sheet, finely: bool, out: &mut [u8]) {
    #[cfg(target_arch = "x86_64")]
    {
        use crate::wide::lanes::x86::{Avx2, Sse2};

        #[target_feature(enable = "avx2,fma")]
        fn with_avx2<M: Matter>(
            matter: &M,
            scene: &Scene,
            sheet: &Sheet,
            finely: bool,
            out: &mut [u8],
        ) {
            by::<Avx2, M>(matter, scene, sheet, finely, out);
        }

        if is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma") {
            // SAFETY: it was just asked whether it has them.
            unsafe { with_avx2(matter, scene, sheet, finely, out) };
        } else {
            by::<Sse2, M>(matter, scene, sheet, finely, out);
        }
    }
    #[cfg(target_arch = "aarch64")]
    by::<crate::wide::lanes::arm::Neon, M>(matter, scene, sheet, finely, out);
    #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
    by::<crate::wide::lanes::Lone, M>(matter, scene, sheet, finely, out);
}

#[inline(always)]
fn by<L: Lanes, M: Matter>(matter: &M, scene: &Scene, sheet: &Sheet, finely: bool, out: &mut [u8]) {
    if finely {
        rows::<L, M, 2>(matter, scene, sheet, out);
    } else {
        rows::<L, M, 1>(matter, scene, sheet, out);
    }
}

/// `N` points across and down for each pixel.
#[inline(always)]
fn rows<L: Lanes, M: Matter, const N: usize>(
    matter: &M,
    scene: &Scene,
    sheet: &Sheet,
    out: &mut [u8],
) {
    let by = 1. / sheet.radius;
    let part = 1. / N as f32;
    let whole = 255. * part * part * scene.opacity;
    let across: [f32; WIDEST] = std::array::from_fn(|at| (at as f32 + 0.5) * part * by);
    // What each pixel of a row gathers from its points.
    let mut sums = vec![[0.; 4]; sheet.wide];
    for (down, row) in out.chunks_exact_mut(sheet.wide * 4).enumerate() {
        sums.fill([0.; 4]);
        let top = (sheet.y - down as f32) * by;
        let zeds = scene.has_zeds(top + by, top - 2. * by);
        for line in 0..N {
            let y = (sheet.y - down as f32 - (line as f32 + 0.5) * part) * by;
            for from in (0..sheet.wide * N).step_by(L::WIDE) {
                let x = F(L::of(across)) + (from as f32 * part - sheet.x) * by;
                let mut all = matter.at(scene, x, y.all());
                if zeds {
                    all = scene.zeds(x, y.all(), all);
                }
                let (color, much) = all;
                let (color, much) = (color.shown(), much.clamp(0., 1.));
                let points = [
                    (color.b * much).told(),
                    (color.g * much).told(),
                    (color.r * much).told(),
                    much.told(),
                ];
                for at in 0..L::WIDE.min(sheet.wide * N - from) {
                    for (color, of) in points.iter().enumerate() {
                        sums[(from + at) / N][color] += of[at];
                    }
                }
            }
        }
        for (at, (pixel, sum)) in row.as_chunks_mut::<4>().0.iter_mut().zip(&sums).enumerate() {
            let all = sum[3];
            if all < 1e-4 {
                pixel.fill(0);
                continue;
            }
            // Light that fades over many pixels would show its steps: each
            // pixel rounds in its own way, always the same.
            let grain = GRAIN[(down & 7) * 8 + (at & 7)];
            let by = 255. / all;
            for color in 0..3 {
                pixel[color] = (sum[color] * by + grain) as u8;
            }
            pixel[3] = (all * whole + grain) as u8;
        }
    }
}

/// From 0 to 1, each once, far from its likes.
static GRAIN: [f32; 64] = {
    let mut all = [0.; 64];
    let mut at = 0;
    while at < 64 {
        let (x, y) = (at & 7, at >> 3);
        let (z, mut bit, mut rank) = (x ^ y, 0, 0);
        while bit < 3 {
            rank |= ((z >> bit) & 1) << (5 - 2 * bit);
            rank |= ((y >> bit) & 1) << (4 - 2 * bit);
            bit += 1;
        }
        all[at] = (rank as f32 + 0.5) / 64.;
        at += 1;
    }
    all
};

#[inline(always)]
fn unit<L: Lanes>(x: F<L>, y: F<L>, z: F<L>) -> (F<L>, F<L>, F<L>) {
    let by = 1. / (x * x + y * y + z * z).max(1e-8).sqrt();
    (x * by, y * by, z * by)
}

/// `F::step` for one.
fn eased(at: f32, from: f32, to: f32) -> f32 {
    let k = ((at - from) / (to - from)).clamp(0., 1.);
    k * k * (3. - 2. * k)
}
