//! A drop of something bright: tight skin, deep color, a hard glint. It
//! splits to think.

use super::*;
use crate::wide::melt;
use std::f32::consts::PI;

/// Something round that leaves the body or comes back to it.
#[derive(Clone, Copy, Debug, Default)]
struct Bead {
    x: f32,
    y: f32,
    size: f32,
    /// How far it pulls the skin.
    melts: f32,
    /// How much further it is for its light: a speck has none.
    dim: f32,
    /// How round its top is, squared: a cone would glitter at its tip.
    top: f32,
}

pub struct Drop {
    waves: [Turn; 5],
    beads: [Bead; 10],
    count: usize,
    thought: Bead,
    voice: f32,
    ear: f32,
    warp: [Slow; 2],
    drift: Slow,
    second: Slow,
}

impl Drop {
    pub fn new(scene: &Scene) -> Self {
        let pose = scene.pose;
        let (time, flow, spin) = (pose.time, pose.flow, pose.spin);
        let mut beads = [Bead::default(); 10];
        let mut count = 0;
        // One smaller than a pixel would come at once, half of it: it comes
        // from as far under nothing as its edge is soft.
        let edge = scene.dot / scene.scale * 0.75;
        let mut put = |mut bead: Bead| {
            if bead.size > 1e-4 {
                bead.dim = 0.9 * (1. - bead.size / 0.06).max(0.).powi(2);
                bead.size -= edge * (1. - bead.size / (2. * edge)).max(0.);
                let top = 0.6 * bead.size.max(0.);
                bead.top = top * top;
                if top > 0. {
                    bead.size = bead.size.hypot(top);
                }
                beads[count] = bead;
                count += 1;
            }
        };
        // What it thinks of leaves it and comes back.
        let thinks = pose.thinks;
        let (sin, cos) = turn(spin * 2.3 + 0.6).sin_cos();
        let far = 0.5 + thinks * (0.77 + 0.2 * turn(spin * 3.6 - 0.6).sin());
        let thought = Bead {
            x: far * cos * 1.02,
            y: far * sin * 0.94,
            size: 0.185 * thinks * (1. + 0.12 * turn(spin * 5.).sin()),
            melts: 0.27 * (thinks * 3.).min(1.),
            ..Bead::default()
        };
        put(thought);
        // Beads thrown by the jump.
        let k = pose.beads;
        for bead in 0..4 {
            let f = bead as f32;
            let (sin, cos) = (PI * (0.22 + 0.186 * f)).sin_cos();
            let size = 0.13 * (PI * k).sin().max(0.) * (0.7 + 0.3 * (f * 9.).sin());
            put(Bead {
                x: cos * (1. + 1.1 * k),
                y: sin * (1. + 1.2 * k) - 1.15 * k * k,
                size,
                melts: 0.2 * (size / 0.05).min(1.),
                ..Bead::default()
            });
        }
        for crumb in pose.crumbs {
            let melts = 0.24 * (crumb.size / 0.06).min(1.);
            put(Bead {
                x: crumb.x,
                y: crumb.y,
                size: crumb.size,
                melts,
                ..Bead::default()
            });
        }
        let last = -time * 2.1 + 2.;
        Self {
            waves: [time * 0.9, -time * 1.3 + 1., time * 1.7, last, -last * 1.6].map(Turn::by),
            beads,
            count,
            thought,
            voice: turn(time * 19.),
            ear: turn(time * 17.),
            warp: [slow_at(flow * 0.4, 0.), slow_at(4.2, -flow * 0.33)],
            drift: slow_at(flow * 0.13, flow * 0.13),
            second: slow_at(9. - flow * 0.16, 9. - flow * 0.16),
        }
    }

    /// How far the skin is, what gives light, and the body alone.
    #[inline(always)]
    fn skin<L: Lanes>(&self, modes: &[f32; 4], x: F<L>, y: F<L>) -> (F<L>, F<L>, F<L>) {
        let far = length(x, y);
        let one = Round::at(x, y, far);
        let two = one.and(one);
        let four = two.and(two);
        let waves = two.wave(self.waves[0]) * modes[0]
            + two.and(one).wave(self.waves[1]) * modes[1]
            + four.wave(self.waves[2]) * modes[2]
            + (four.and(two).wave(self.waves[3]) + four.and(four).wave(self.waves[4]) * 0.35)
                * modes[3];
        // Around its very middle, all the waves meet: none is left there.
        let mut d = far - 1. - waves * (far * far * 2.5).min(1.);
        let body = d;
        let mut light = d;
        for bead in &self.beads[..self.count] {
            let (bx, by) = (x - bead.x, y - bead.y);
            let far = (bx * bx + by * by + bead.top).sqrt() - bead.size;
            d = melt(d, far, bead.melts);
            light = melt(light, far + bead.dim, bead.melts);
        }
        (d, light, body)
    }
}

impl Matter for Drop {
    #[inline(always)]
    fn at<L: Lanes>(&self, scene: &Scene, px: F<L>, py: F<L>) -> Over<L> {
        let (pose, dot, s) = (scene.pose, scene.dot, scene.scale);
        let (x, y) = scene.body(px, py);
        let (d, light, body) = self.skin(&pose.modes, x, y);
        let here = eased(s, 0.03, 0.09);
        let halo = (
            C::of(HOT).mix(SUN, py.step(-1., 1.)),
            scene.halo(px, py, light * s, 5.2)
                * (if scene.dark { 0.34 } else { 0.24 }
                    * eased(pose.born, 0., 1.)
                    * (1. - 0.6 * pose.sleeps)
                    * (1. + 0.8 * pose.level)
                    * here),
        );
        let edge = (d * s).step(dot * 0.75, -dot * 0.75);
        if !edge.any_over(0.) {
            return halo;
        }

        const E: f32 = 0.012;
        let gx = (self.skin(&pose.modes, x + E, y).0 - d) * (1. / E);
        let gy = (self.skin(&pose.modes, x, y + E).0 - d) * (1. / E);
        let by = 1. / length(gx, gy).max(0.8);
        let (gx, gy) = (gx * by, gy * by);
        let shallow = 1. - (-d).clamp(0., 1.);
        let z = (1. - shallow * shallow).max(0.).sqrt();
        let l = length(x, y);

        // The voice runs over it in rings, from the middle out.
        let ringing = scene.said(l * 0.3);
        let wave =
            (l * 17. - self.voice).cos() * ringing * 0.5 * l.step(0., 0.25) * l.step(1.02, 0.7);
        let side = x * 0.8 + y * 0.3;
        let hears = scene.heard((1.05 - side).max(0.) * 0.2);
        let wave = wave + (side * 15. + self.ear).cos() * hears * 0.3 * l.step(1., 0.6);
        let out = wave * 0.5 / l.max(1e-3);
        let (nx, ny, nz) = unit(gx * shallow + x * out, gy * shallow + y * out, z + 0.02);

        // The bead it thinks with is as round as it is.
        let by = 1. / (0.2 * pose.thinks.max(0.01));
        let (bx, by) = ((x - self.thought.x) * by, (y - self.thought.y) * by);
        let bead = length(bx, by).step(1.15, 0.75) * l.step(0.95, 1.06);
        let bz = (1. - bx * bx - by * by).max(0.02).sqrt();
        let (nx, ny, nz) = unit(nx.mix(bx, bead), ny.mix(by, bead), nz.mix(bz, bead));
        let z = z.mix(nz, bead);

        // What is but a few pixels wide would glitter as it goes: the light
        // plays less on it.
        let wide = (d * (-s / dot)).step(0.6, 3.);
        let plays = 1. - body.step(0., 0.12) * (1. - wide);
        let (nx, ny, nz) = (nx * plays, ny * plays, 1. - (1. - nz) * plays);

        // Inside, colors that never quite mix.
        let (ix, iy) = (x - nx * 0.3, y - ny * 0.3);
        let wx = slow(ix * 0.8, iy * 0.8, &self.warp[0]) - 0.5;
        let wy = slow(ix * 0.8, iy * 0.8, &self.warp[1]) - 0.5;
        let up = (ix + wx * 1.15) * -0.301_1 + (iy + wy * 1.15) * 0.953_6;
        let mixed = slow(ix * 0.75 + wx * 1.6, iy * 0.75 + wy * 1.6, &self.drift) - 0.5;
        let m = 0.52 + up * 0.5 + mixed * 0.5 + ringing * 0.16;
        let mut c = C::ramp(PLUM, HOT, SUN, m);
        let second = slow(ix * 1.05 - wx * 1.4, iy * 1.05 - wy * 1.4, &self.second);
        c = c.mix(PINK, second.step(0.5, 0.78) * 0.42 * m.step(1., 0.3));
        // It is lit from within, a little more as it breathes in.
        let (cx, cy) = (x - 0.12, y + 0.1);
        let within = ((cx * cx + cy * cy) * -2.4).exp();
        c = c.add(
            EMBER,
            within * ((0.3 + 0.08 * pose.breath) * (1. - 0.7 * pose.sleeps)),
        );
        // Light goes in at the top and gathers at the bottom.
        let low = (x * 0.355_2 - y * 0.934_8).max(0.).pow(2.6) * l.step(1.02, 0.72);
        c = c.mix(PEACH, low * 0.75);
        let rim = (1. - z).max(0.).pow(2.4) * 0.75;
        c = c.mix(C::of(VIOLET).mix(CREAM, ny.step(-0.4, 0.9)), rim);
        c = c.times(1. - y.step(0.2, -1.) * 0.16 * (1. - low));
        let plum = PLUM.map(|one| one * 0.12);
        c = c.mix(c.times(0.62).add(plum, 1.), 0.55 * pose.sleeps);
        c = scene.reddened(c, RED, 0.62);

        // The face.
        let (fx, fy, fz) = scene.face(x * (1. / 1.02), y * (1. / 1.02));
        let blur = dot / s * 0.75;
        let on = fz.step(0., 0.15);
        let (left, right) = (&scene.left, &scene.right);
        let ((lx, ly), (rx, ry)) = (left.from(fx, fy), right.from(fx, fy));
        let eyes = left.lens(lx, ly).min(right.lens(rx, ry));
        c = c.times(1. - on * eyes.step(0.12, 0.) * 0.225);
        let ink = on * eyes.step(blur, -blur);
        c = c.mix(INK, ink);
        let open = eased(left.high, 0.07, 0.13);
        if open > 0. {
            let bright = spot(lx, ly, left.high).min(spot(rx, ry, right.high))
                - (0.034 + 0.012 * scene.small);
            let faint = spark(lx, ly, left.high).min(spark(rx, ry, right.high)) - 0.014;
            let shine = bright
                .step(blur, -blur)
                .max(faint.step(blur, -blur) * (0.7 * (1. - scene.small)));
            c = c.mix([1.; 3], ink * open * shine);
        }

        // The glint, a window's.
        let shines = nx * -0.430_3 + ny * 0.692_3 + nz * 0.580_1;
        let bar = (nx * 0.838 + ny * 0.544_7 - nz * 0.052_4).abs() + 0.06;
        let glint = shines.step(0.955, 0.985) * bar.step(-0.02, 0.06) * (1. - ink * 0.8);
        c = c.mix([1., 0.985, 0.96], glint * (0.92 - 0.35 * pose.sleeps));
        let back = (nx * 0.635_9 - ny * 0.615_4 + nz * 0.461_5).step(0.7, 1.);
        c = c.add(APRICOT, back * 0.35 * (1. - ink));
        over((c, edge * here), halo)
    }
}

/// The light in an eye, and the lesser one across from it.
#[inline(always)]
fn spot<L: Lanes>(x: F<L>, y: F<L>, high: f32) -> F<L> {
    length(x + 0.028, (y - high * 0.45) * (1. / 1.15))
}

#[inline(always)]
fn spark<L: Lanes>(x: F<L>, y: F<L>, high: f32) -> F<L> {
    length(x - 0.03, y + high * 0.5)
}

const PLUM: Light = light(0x4a_16_c8);
const HOT: Light = light(0xff_3d_77);
const SUN: Light = light(0xff_b2_57);
const PINK: Light = light(0xff_7a_d0);
const EMBER: Light = light(0xff_8a_5c);
const PEACH: Light = light(0xff_9a_6b);
const VIOLET: Light = light(0x7a_2b_ff);
const CREAM: Light = light(0xff_d2_a8);
const APRICOT: Light = light(0xff_b4_8a);
const INK: Light = light(0x1b_07_30);
const RED: Light = light(0xe0_12_28);
