//! Dust and light held together by attention. Its eyes are its two
//! brightest stars.

use super::*;
use crate::wide::melt;

pub struct Nebula {
    /// How scattered it is: before it gathers, and once it is gone.
    scatter: f32,
    gone: f32,
    wind: f32,
    warp: [Cloud; 2],
    gas: Cloud,
    fine: Cloud,
    /// How far its arms have turned.
    arms: f32,
    waves: [Turn; 2],
    sheets: [Sky; 3],
    count: usize,
    push: f32,
    twinkle: f32,
    glow: Turn,
}

/// One of its sheets of stars.
#[derive(Clone, Copy)]
struct Sky {
    turn: Turn,
    dense: f32,
    size: f32,
    seed: i32,
    keep: f32,
    much: f32,
}

impl Nebula {
    pub fn new(scene: &Scene) -> Self {
        let pose = scene.pose;
        let (time, flow, spin, small) = (pose.time, pose.flow, pose.spin, scene.small);
        let gone = pose.gone.min(1.);
        let scatter = (1. - pose.born).max(gone);
        let mix = |from: f32, to: f32| from + (to - from) * small;
        let size = mix(0.0085, 0.03);
        // No smaller than a pixel can show without a flicker, and then the
        // fainter for it.
        let sky =
            |angle: f64, dense: f32, size: f32, least: f32, seed: i32, keep: f32, much: f32| {
                let shown = size.max(scene.dot * least);
                Sky {
                    turn: Turn::by(angle),
                    dense,
                    size: shown,
                    seed,
                    keep,
                    much: much * size / shown,
                }
            };
        // Its gas is blown as it listens.
        let (dx, dy) = (-pose.drift * 0.16, -pose.drift * 0.05);
        Self {
            scatter,
            gone,
            wind: turn(flow * 0.35 + spin * 1.5),
            warp: [
                cloud_at(dx * 1.7 + flow * 0.12, dy * 1.7 + flow * 0.12),
                cloud_at(dx * 1.7 + 9.1 - flow * 0.1, dy * 1.7 + 2.7 - flow * 0.1),
            ],
            gas: cloud_at(dx * 1.5 + 3., dy * 1.5 + 3.),
            fine: cloud_at(dx * 3.6, dy * 3.6),
            arms: turn(spin * 3.),
            waves: [Turn::by(time * 0.9), Turn::by(-time * 1.3 + 1.)],
            sheets: [
                sky(
                    flow * 0.16 + spin * 1.1,
                    mix(5.5, 2.6),
                    size,
                    0.7,
                    13,
                    0.62,
                    1.,
                ),
                sky(
                    flow * 0.26 + spin * 1.6 + 1.,
                    mix(9., 3.4),
                    size * 0.62,
                    0.6,
                    77,
                    0.55,
                    0.75,
                ),
                sky(
                    -flow * 0.07 + spin * 0.7 + 2.,
                    15.,
                    0.0042,
                    0.5,
                    41,
                    0.6,
                    0.55 * eased(small, 0.9, 0.2),
                ),
            ],
            count: if small < 0.9 { 3 } else { 2 },
            push: 1. / ((1. + 1.5 * scatter) * (1. + pose.burst)),
            twinkle: turn(time * 0.125),
            glow: Turn::by(time * 0.4),
        }
    }

    /// The stars of a sheet around a point. None reaches further than the
    /// four squares nearest to it.
    #[inline(always)]
    fn stars<L: Lanes>(&self, sky: &Sky, x: F<L>, y: F<L>) -> F<L> {
        let (gx, gy) = (x * sky.dense, y * sky.dense);
        let ((cx, i), (cy, j)) = ((gx - 0.5).floor(), (gy - 0.5).floor());
        let reach = (sky.size * 7.).min(0.69 / sky.dense);
        let mut all = F(L::all(0.));
        for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            let [one, two, keep, pace] = hashes(i.plus(dx), j.plus(dy), sky.seed);
            let sx = gx - (cx + dx as f32 + 0.2) - one * 0.6;
            let sy = gy - (cy + dy as f32 + 0.2) - two * 0.6;
            let far = (sx * sx + sy * sy) * (1. / (sky.dense * sky.dense));
            // Each twinkles so many times a turn: it never skips.
            let beat = (pace * self.twinkle + two * 40.).sin() * 0.45 + 0.55;
            let near = sky.size * sky.size;
            // Its light spreads over the pixels around it: it goes from one to
            // the next without a flicker.
            let light =
                beat * near * 0.8 / (far + near * 0.5) * far.sqrt().step(reach, sky.size * 1.5);
            all += keep.under(sky.keep, light, 0.);
        }
        all * sky.much
    }
}

/// From 0 to 1, by the ten lowest bits.
#[inline(always)]
fn part<L: Lanes>(whole: L::Whole) -> F<L> {
    F(L::number(L::and(whole, L::whole(1023)))) * (1. / 1024.)
}

/// Three numbers from 0 to 1 for a square, and a whole one from 12 to 35.
#[inline(always)]
fn hashes<L: Lanes>(x: I<L>, y: I<L>, seed: i32) -> [F<L>; 4] {
    let h = chance(x, y, seed.wrapping_mul(0x3504_f335));
    let h = L::times(h, L::whole(0xc2b2_ae35_u32 as i32));
    let h = L::xor(h, L::down::<16>(h));
    let (one, two, three) = (part(h), part(L::down::<10>(h)), part(L::down::<20>(h)));
    let pace = L::times(L::down::<24>(h), L::whole(3));
    [
        one,
        two,
        three,
        F(L::number(L::plus(L::down::<5>(pace), L::whole(12)))),
    ]
}

/// A star of four points when open, a line of light when shut, an arch when
/// glad.
#[inline(always)]
fn spark<L: Lanes>(eye: &Eye, x: F<L>, y: F<L>) -> F<L> {
    const N: f32 = 0.72;
    let line = eye.lens(x, y);
    let open = eased(eye.high, 0.055, 0.1);
    if open <= 0. {
        return line;
    }
    let (tx, ty) = eye.turn.of(x, y);
    let a = (tx.abs() * (1. / (eye.wide * 1.32)) + 0.002).pow(N);
    let b = (ty.abs() * (1. / (eye.high.max(0.02) * 1.62)) + 0.002).pow(N);
    let star = ((a + b).pow(1. / N) - 1.) * (eye.wide.min(eye.high) * 0.55);
    let round = length(x, y * (eye.wide / eye.high)) - eye.wide * 0.5;
    line.mix(melt(star, round, 0.05), open)
}

impl Matter for Nebula {
    #[inline(always)]
    fn at<L: Lanes>(&self, scene: &Scene, px: F<L>, py: F<L>) -> Over<L> {
        let (pose, dot, s, small) = (scene.pose, scene.dot, scene.scale, scene.small);
        let around = scene.around(px, py);
        if !(scene.view - around).any_over(0.) {
            return (VIOLET.all(), 0f32.all());
        }
        let (x, y) = scene.body(px, py);
        // Thinking, it lies down and turns as galaxies do.
        let thinks = pose.thinks;
        let (sin, cos) = (-0.35 * thinks).sin_cos();
        let flat = 1. / (1. - thinks * 0.231);
        let kx = x.mix(x * cos - y * sin, thinks);
        let ky = y.mix((x * sin + y * cos) * flat, thinks);
        let l = length(kx, ky);
        let one = Round::at(kx, ky, l);
        let two = one.and(one);

        let ringing = scene.said(l * 0.3);
        let hears = scene.heard((1.3 - (x * 0.9 + y * 0.3)).max(0.) * 0.16);
        let wind = (l + 0.22).ln() * (thinks * 2.1) + self.wind;
        let (sin, cos) = (wind.sin(), wind.cos());
        let (ux, uy) = (kx * cos - ky * sin, kx * sin + ky * cos);
        let wx = cloud(ux * 1.7, uy * 1.7, &self.warp[0]);
        let wy = cloud(ux * 1.7, uy * 1.7, &self.warp[1]);
        let mut gas = cloud(ux * 1.5 + wx * 1.5, uy * 1.5 + wy * 1.5, &self.gas);
        let fine = cloud(ux * 3.6 + wx * 2.2, uy * 3.6 + wy * 2.2, &self.fine);
        gas = gas.mix(0.5, (l * l * -3.).exp() * (0.45 * (1. - thinks)));
        if thinks > 0. {
            let along = (l + 0.15).ln() * 4.2 + self.arms;
            let arms = (two.cos * along.cos() - two.sin * along.sin()) * 0.5 + 0.5;
            gas = gas.mix(gas * 0.55 + arms * 0.42, thinks * 0.75);
        }
        let waves = two.wave(self.waves[0]) * pose.modes[0]
            + two.and(one).wave(self.waves[1]) * pose.modes[1];
        let edge = waves * (l * l * 2.5).min(1.) + ringing * 0.1 + hears * 0.06 + 1.;
        let d = l - edge * 1.06;
        let ragged = (0.62 - 0.17 * small) * (1. + 1.9 * self.scatter);
        let body = (d + (0.5 - gas) * ragged).step(0.12, -0.5) * (1. - 0.55 * self.scatter);

        let core = (l * l * -2.2).exp();
        let heat = (gas * 1.3 - 0.3 + core * 0.3 + ringing * 0.4 + hears * 0.2).clamp(0., 1.);
        let mut c = C::of(NIGHT).mix(VIOLET, heat.step(0.14, 0.48));
        c = c.mix(ROSE, heat.step(0.45, 0.85) * 0.9);
        c = c.mix(GOLD, (heat + fine * 0.12).step(0.84, 1.15) * 0.8);
        c = c.mix(BLUE, fine.step(0.5, 0.75) * heat.step(0.75, 0.3) * 0.5);
        c = c.times(F(L::all(1.02)).mix(fine * 0.7 + 0.74, l.step(0.25, 0.85)));
        c = c.add(ROSE, ringing * (l * -1.4).exp() * 0.3);
        let haze = C::of(VIOLET)
            .mix(ROSE, gas.step(0.35, 0.7))
            .times(if scene.dark { 0.8 } else { 1.15 });
        c = haze.mix(c, body.step(0.05, 0.62));
        let ink = INK.map(|one| one * 0.3);
        c = c.mix(c.times(0.4).add(ink, 1.), 0.75 * pose.sleeps);
        c = scene.reddened(c, RED, 0.6);

        // Stars, in sheets that turn at their own speeds.
        let reach = (l * self.push).step(1.62, 0.75);
        let mut stars = F(L::all(0.));
        for sky in &self.sheets[..self.count] {
            let (x, y) = sky.turn.of(kx * self.push, ky * self.push);
            stars += self.stars(sky, x, y);
        }
        let grow = ringing * 1.3 + hears * 0.6 + (1. + 0.8 * pose.joy);
        let stars = (stars * reach * grow * (1. - 0.65 * pose.sleeps)).clamp(0., 1.);
        let mut star = C::of(GOLD).mix([1.; 3], stars * 0.8);
        star = if scene.dark {
            C::of(ICE).mix(star, 0.6)
        } else {
            C::of(VIOLET)
                .mix(ROSE, two.sin * 0.45 + 0.55)
                .mix(star, body.step(0.1, 0.55))
        };
        let mut all = over((star, stars * 0.95), (c, (body * 1.12).clamp(0., 0.97)));

        // The eyes.
        let (fx, fy, fz) = scene.face(x * 0.9, y * 0.9);
        let on = fz.step(0., 0.25)
            * length(x * 0.9, y * 0.9).step(1.12, 0.85)
            * ((1. - self.gone) * eased(pose.born, 0.35, 0.7));
        if on.any_over(0.) {
            let bright = (1. - 0.5 * pose.sleeps) * (1. + 0.25 * pose.level);
            let (left, right) = (&scene.left, &scene.right);
            let ((lx, ly), (rx, ry)) = (left.from(fx, fy), right.from(fx, fy));
            let eyes = spark(left, lx, ly).min(spark(right, rx, ry));
            let flat = 1. / (left.high / left.wide * 0.9).max(0.6);
            let round = length(lx, ly * flat).min(length(rx, ry * flat)) - left.wide * 0.55;
            let round = round.max(0.);
            let (cx, cy) = (
                fx * (1. / 0.74),
                (fy - pose.eyes_at) * (1. / (0.4 + 0.06 * small)),
            );
            let around = cx * cx + cy * cy;
            let dusk = on
                * (around * around * -0.9).exp()
                * ((0.62 + 0.18 * small) * (1. - 0.75 * thinks));
            let color = scene.reddened(C::of(DUSK).mix(VIOLET, gas * 0.4 + 0.35), RED, 0.4);
            all = over((color, dusk), all);
            let soft = (dot / s).max(0.009);
            let lit = on * eyes.step(soft, -soft);
            let glow = on * (round * -11.).exp() * (0.5 * bright);
            all = over((PALE.all(), glow.clamp(0., 1.)), all);
            let white = (round * -14.).exp() * 0.55 + eyes.step(0., -0.03) * 0.45;
            let color = C::of(CREAM)
                .mix([1.; 3], white)
                .mix(PEACH, 0.6 * pose.sleeps);
            all = over((color, lit * (1. - 0.2 * pose.sleeps)), all);
        }

        // Gathering itself, one flash.
        if pose.flash > 0.002 {
            let flash = ((l * l * -5.).exp() * (pose.flash * 1.2)).clamp(0., 1.);
            all = over((FLASH.all(), flash), all);
        }
        let turned = one.sin * self.glow.cos + one.cos * self.glow.sin;
        let halo = (
            C::of(VIOLET).mix(ROSE, turned * 0.3 + 0.4),
            scene.halo(px, py, d * s, 4.4)
                * (if scene.dark { 0.4 } else { 0.2 }
                    * eased(pose.born, 0., 1.)
                    * (1. - self.gone)
                    * (1. - 0.6 * pose.sleeps)
                    * (1. + pose.level)),
        );
        let (color, much) = match scene.crumbs(x, y, GOLD, ROSE) {
            Some(crumbs) => over(over(all, crumbs), halo),
            None => over(all, halo),
        };
        let seen = eased(self.gone, 1., 0.3) * eased(pose.born, 0., 0.1);
        (
            color,
            much * around.step(scene.view, scene.view * 0.82) * seen,
        )
    }
}

const INK: Light = light(0x17_0b_52);
/// A third of the way from the ink to the violet.
const NIGHT: Light = light(0x37_1a_97);
const VIOLET: Light = light(0x5a_2b_e6);
const ROSE: Light = light(0xf0_4f_b0);
const GOLD: Light = light(0xff_cf_8a);
const ICE: Light = light(0x9f_d4_ff);
const BLUE: Light = light(0x1f_6f_e0);
const DUSK: Light = light(0x3a_1a_a8);
const CREAM: Light = light(0xff_df_9e);
const PEACH: Light = light(0xff_cf_9a);
/// Half of the rose, half of white.
const PALE: Light = light(0xf9_c9_de);
/// Not a color of a screen, but nearly.
const FLASH: Light = [1., 0.93, 0.8];
const RED: Light = light(0xf0_28_50);
