//! A veil of light folded on itself: no edge to speak of, eyes that are
//! openings.

use super::*;

const SHEETS: usize = 6;

struct Fold {
    /// Where its middle is, and how it is turned.
    x: f32,
    y: f32,
    turn: Turn,
    /// One over its size.
    wide: f32,
    high: f32,
    /// Its two slow waves.
    waves: [f32; 2],
    /// The side that is drawn tight.
    tight: (f32, f32),
    color: Light,
}

pub struct Veil {
    folds: [Fold; SHEETS],
    waves: [Turn; 2],
    shivers: [f32; 2],
    drift: Slow,
    spin: f32,
    ear: f32,
    glow: Turn,
}

impl Veil {
    pub fn new(scene: &Scene) -> Self {
        let pose = scene.pose;
        let (time, flow) = (pose.time, pose.flow);
        let folds = std::array::from_fn(|at| {
            let k = at as f64;
            let way = if at % 2 == 0 { 1. } else { -0.7 };
            let angle = k * 2.4 + flow * 0.5 * way + 0.3 * (flow * 0.7 + k * 1.9).sin();
            let ago = 0.05 * at as f32 / EVERY;
            let low = ago as usize;
            let said = scene.said[low]
                + (scene.said[(low + 1).min(HEARD - 1)] - scene.said[low]) * ago.fract();
            let push = 0.235 + 0.05 * turn(flow * 0.9 + k * 2.1).sin() + 0.24 * said
                - 0.1 * pose.sleeps
                + 0.08 * pose.joy;
            let push = push * (1. - 0.42 * scene.small);
            let (sin, cos) = turn(angle).sin_cos();
            let (up, along) = turn(k * 1.7 + flow * 0.3).sin_cos();
            Fold {
                x: push * cos,
                y: push * sin,
                turn: Turn::by(-angle - 0.5),
                wide: 1. / 0.9,
                high: 1. / (0.72 + 0.07 * (k as f32 * 3.).sin()),
                waves: [turn(time * 0.8 + k), turn(-time * 0.7 + k * 2.)],
                tight: (along, up),
                color: CLOTH[at],
            }
        });
        Self {
            folds,
            waves: [Turn::by(time * 0.9), Turn::by(-time * 1.3 + 1.)],
            shivers: [turn(-time * 15.), turn(time * 13.)],
            drift: slow_at(flow * 0.2, flow * 0.2),
            spin: turn(pose.spin * 1.5),
            ear: turn(time * 10.),
            glow: Turn::by(time * 0.3),
        }
    }
}

impl Matter for Veil {
    #[inline(always)]
    fn at<L: Lanes>(&self, scene: &Scene, px: F<L>, py: F<L>) -> Over<L> {
        let (pose, dot, s, small) = (scene.pose, scene.dot, scene.scale, scene.small);
        let around = scene.around(px, py);
        let furthest =
            scene.view * pose.wide.max(pose.tall).max(1.) * (1. + pose.pull.0.hypot(pose.pull.1));
        if !(furthest - around).any_over(0.) {
            return (SEA.all(), 0f32.all());
        }
        let (x, y) = scene.body(px, py);
        let l = length(x, y);
        let one = Round::at(x, y, l);
        let two = one.and(one);
        let z = (1. - l * l).max(0.).sqrt();
        let ringing = scene.said(l * 0.32);
        let hears = scene.heard((1. - x).max(0.) * 0.2);
        let env = two.wave(self.waves[0]) * (pose.modes[0] * 0.6)
            + two.and(one).wave(self.waves[1]) * pose.modes[1]
            + ringing * 0.05;
        let ball = l - (env * (l * l * 2.5).min(1.) + 1.) * 0.86;

        let mut d = ball;

        // Wound up by thought, thrown out by the voice.
        let angle = self.spin - l.min(1.2) * pose.wound;
        let (sin, cos) = (angle.sin(), angle.cos());
        let by = 1. + 0.12 * pose.sleeps;
        let u = (x * cos - y * sin) * by + hears * 0.05 * (y * 9. + self.ear).sin();
        let v = (x * sin + y * cos) * by;
        // The voice makes all of them shiver.
        let (u, v) = if pose.speaks > 0. {
            let much = ringing * 0.034;
            (
                u + (v * 13. + self.shivers[0]).sin() * much,
                v + (u * 12. + self.shivers[1]).cos() * much,
            )
        } else {
            (u, v)
        };
        // Where the point is on each sheet, and how far from its edge.
        let mut on = [(x, y, ball); SHEETS];
        for (fold, on) in self.folds.iter().zip(&mut on) {
            let (bx, by) = fold.turn.of(u - fold.x, v - fold.y);
            let wx = (by * 2.7 + fold.waves[0]).sin() * 0.1;
            let wy = (bx * 2.4 + fold.waves[1]).cos() * 0.1;
            let (bx, by) = (bx + wx, by + wy);
            let e = length(bx * fold.wide, by * fold.high) - 1.;
            d = d.min(e * 0.6 + 0.03);
            *on = (bx, by, e);
        }
        let halo = (
            C::of(SEA).mix(
                MINT,
                (one.sin * self.glow.cos + one.cos * self.glow.sin) * 0.5 + 0.5,
            ),
            scene.halo(px, py, d * s, 4.2)
                * (if scene.dark { 0.42 } else { 0.26 }
                    * eased(pose.born, 0., 1.)
                    * (1. - 0.65 * pose.sleeps)
                    * (1. + 0.9 * pose.level)),
        );
        // How far out of its edge a sheet is still seen: further when it is
        // so thin that a pixel is wide.
        let least = dot / s * 1.2;
        let out = (least * 0.5).max(0.2);
        // Half of the picture is but its halo.
        if !(-d).any_over(-0.03 - 0.6 * out) {
            return match scene.crumbs(x, y, MINT, LILAC) {
                Some(crumbs) => over(halo, crumbs),
                None => halo,
            };
        }

        let mixed = slow(x * 0.9, y * 0.9, &self.drift) - 0.5;
        let mut c = C::of(DEEP).mix(SEA, (y * 0.6 - x * 0.5 + mixed * 0.5).step(-0.9, 0.9));
        c = c.mix(DUSK, (x * 0.4 - y).step(0.1, 0.9) * 0.6);
        let mut al = ball.step(0.1, -0.22) * 0.94;
        for (fold, (bx, by, e)) in self.folds.iter().zip(on) {
            if !(-e).any_over(-out) {
                continue;
            }
            // One side of each sheet is drawn tight, the other lost in the air.
            let far = 1. / (length(bx, by) + 1e-3);
            let tight = ((bx * fold.tight.0 + by * fold.tight.1) * far).step(-0.35, 0.9);
            let soft = (0.3 - tight * 0.265).max(least);
            // From half as much outside to as much inside.
            let k = ((soft * 0.5 - e) / (soft * 1.5)).clamp(0., 1.);
            let sheet = k * k * (3. - 2. * k);
            let deep = (-e).max(0.) * 0.78;
            let light = (-deep * (2.6 + tight * 1.6)).exp();
            let hair = (deep * -22.).exp() * tight * tight;
            let color = C::of(fold.color).mix(WHITE, light * tight * 0.2 + hair * 0.55);
            let cover = sheet
                * ((0.42 + tight * 0.36) * light * light + hair * 0.14 + 0.12)
                * (1. - 0.35 * pose.sleeps);
            c = c.mix(color, cover.clamp(0., 0.94));
            let seen = sheet * (light * 0.6 + 0.3).mix(light * 0.2 + 0.78, small);
            al = al.max(seen * 0.96);
        }

        c = c.times(z * 0.2 + 0.9);
        let rim = 1. - z;
        c = c.add(MINT, rim * rim * rim * y.step(-0.6, 0.8) * 0.16);
        // The threads of the cloth, where there are pixels enough for them.
        let threads = eased(1. / dot, 90., 180.);
        if threads > 0. {
            let near = slow(u * 2.5, v * 2.5, &self.drift);
            let thread = ((u * 0.8 + v) * 150. + near * 6.).sin() * 0.5 + 0.5;
            c = c.times(1. - thread * (0.045 * threads));
        }
        let much = 0.55 * small + if scene.dark { 0. } else { 0.22 };
        c = c.mix(
            C {
                r: rich(c.r),
                g: rich(c.g),
                b: rich(c.b),
            },
            much,
        );
        let deep = DEEP.map(|one| one * 0.2);
        c = c.mix(c.times(0.42).add(deep, 1.), 0.7 * pose.sleeps);
        c = c.times(ringing * 0.3 + hears * 0.14 + 1.);
        c = scene.reddened(c, RED, 0.7);

        // Behind the face it is dark enough to see the eyes.
        let (fx, fy, fz) = scene.face(x, y);
        let on = fz.step(0.05, 0.3);
        let eyes = opening(&scene.left, fx, fy).min(opening(&scene.right, fx, fy));
        let out = eyes.max(0.);
        let hollow = out * (4.6 + 0.6 * small);
        let hollow = on * (-hollow * hollow).exp();
        c = c.mix(HOLLOW, hollow * ((0.62 + 0.24 * small) * pose.born));
        let soft = (dot / s * 0.65).max(0.012);
        let lit = on * eyes.step(soft, -soft);
        let bright = (1. - 0.28 * pose.sleeps) * eased(scene.left.high, 0.004, 0.024);
        c = c.add(GLOW, on * (out * -17.).exp() * (0.5 * bright));
        c = c.mix([1.; 3], lit * bright);
        al = al.max(lit * bright);

        // Away, only the thread is left.
        let thin = eased(pose.wide, 0., 0.5);
        let comes = eased(pose.born, 0., 0.12);
        let al = al * (comes + (1. - comes) * thin) * eased(pose.born, 0., 0.06);
        let all = over((c, al), halo);
        match scene.crumbs(x, y, MINT, LILAC) {
            Some(crumbs) => over(all, crumbs),
            None => all,
        }
    }
}

/// Rich colors stay rich where the sheets lie over each other.
#[inline(always)]
fn rich<L: Lanes>(x: F<L>) -> F<L> {
    x * x * 1.25 + x * 0.12
}

/// How far a point is from the edge of an eye: an egg when open.
#[inline(always)]
fn opening<L: Lanes>(eye: &Eye, x: F<L>, y: F<L>) -> F<L> {
    let (x, y) = eye.from(x, y);
    let egg = 0.16 * eased(eye.high, 0.05, 0.14) / eye.high;
    let x = x * (y * egg + 1.);
    let line = eye.lens(x, y);
    let (tx, ty) = eye.turn.of(x, y);
    let round =
        (length(tx * (1. / eye.wide), ty * (1. / eye.high)) - 1.) * (eye.wide.min(eye.high) * 0.8);
    line.mix(round, eased(eye.high, 0.05, 0.11))
}

const DEEP: Light = light(0x08_3c_86);
const SEA: Light = light(0x13_98_e0);
const MINT: Light = light(0x4f_f0_c4);
const LILAC: Light = light(0xb5_9b_ff);
const WHITE: Light = light(0xf4_ff_fb);
const DUSK: Light = light(0x5a_5b_e0);
const HOLLOW: Light = light(0x0a_45_a8);
/// Between the mint and the white.
const GLOW: Light = light(0xb0_f8_e1);
const RED: Light = light(0xf0_38_58);
const CLOTH: [Light; SHEETS] = [
    light(0x2f_e8_b4),
    light(0x1f_a8_ff),
    light(0xa5_83_ff),
    light(0x5c_f5_dc),
    light(0x3f_78_ff),
    light(0xe3_9b_ff),
];
