//! A lump of soft gel, matte and grainy, with cheeks and a small mouth. It
//! sits, hops and chews.

use super::*;

pub struct Mochi {
    warm: Cloud,
}

impl Mochi {
    pub fn new(scene: &Scene) -> Self {
        Self {
            warm: cloud_at(scene.pose.flow * 0.12, 3.),
        }
    }

    #[inline(always)]
    fn lump<L: Lanes>(&self, modes: &[f32; 4], x: F<L>, y: F<L>) -> F<L> {
        const N: f32 = 2.45;
        let x = x / (y.step(0.7, -0.9) * 0.075 + 0.97);
        let x = x + (y * 3.).sin() * modes[0];
        let y = y + x * modes[1];
        // A little flatter below.
        let y = y.under(0., y * 1.05, y);
        ((x.abs() + 1e-4).pow(N) + (y.abs() + 1e-4).pow(N)).pow(1. / N) - 1.
    }
}

impl Matter for Mochi {
    #[inline(always)]
    fn at<L: Lanes>(&self, scene: &Scene, px: F<L>, py: F<L>) -> Over<L> {
        let (pose, dot, s) = (scene.pose, scene.dot, scene.scale);
        // What it stands on: its shadow, that spreads as it goes up.
        let up = (pose.y - (pose.tall - 1.)).clamp(0., 1.4);
        let (sx, sy) = (
            (px - pose.x) * (1. / (0.86 * pose.wide.max(0.02) * (1. - 0.3 * up))),
            (py - (GROUND - 0.015)) * (1. / (0.11 + 0.05 * up)),
        );
        let under = ((sx * sx + sy * sy) * -1.6).exp()
            * (if scene.dark { 0.55 } else { 0.3 }
                * (1. - 0.62 * up.min(1.))
                * eased(pose.y, -1.4, -0.2));
        let shade = (C::of(if scene.dark { [0.; 3] } else { SHADE }), under);

        let (x, y) = scene.body(px, py);
        let d = self.lump(&pose.modes, x, y);
        // Below the line it comes from, nothing.
        let above = py.step(GROUND - 0.16, GROUND - 0.16 + dot * 1.5);
        let edge = (d * s).step(dot * 0.75, -dot * 0.75) * above;
        let shade = match scene.crumbs(x, y, PERI, ROSE) {
            Some((color, much)) => over((color, much * above), shade),
            None => shade,
        };
        if !edge.any_over(0.) {
            return shade;
        }

        const E: f32 = 0.012;
        let gx = (self.lump(&pose.modes, x + E, y) - d) * (1. / E);
        let gy = (self.lump(&pose.modes, x, y + E) - d) * (1. / E);
        let shallow = 1. - (-d).clamp(0., 1.);
        let z = (1. - shallow * shallow).max(0.).sqrt();
        let (nx, ny, nz) = unit(gx * shallow, gy * shallow, z + 0.05);

        // Light passes into it: shade is a color, not a dark.
        let lit = (nx * -0.412_8 + ny * 0.766_6 + nz * 0.491_4) * 0.5 + 0.5;
        let warm = cloud(x * 0.9, y * 0.9, &self.warm) - 0.5;
        let m = lit * 0.95 + warm * 0.22 + z * 0.06 + (0.1 * pose.level - 0.07);
        let mut c = C::of(NIGHT)
            .mix(PERI, m.step(0., 0.55))
            .mix(ROSE, m.step(0.5, 0.8));
        c = c.mix(MILK, m.step(0.76, 1.02) * 0.85);
        let rim = 1. - z;
        c = c.mix(BLUSH, rim * rim * 0.5 * y.step(-0.9, 0.4));
        let low = (-y).max(0.);
        c = c.add(BELLY, low * low * z * 0.16);
        // The grain: sand where the shade begins, none in the light, nor
        // where a pixel couldn't show it without flickering.
        let sand = eased(1. / dot, 130., 220.);
        if sand > 0. {
            let much = m.step(0.98, 0.3) * 0.34;
            c = c.mix(NIGHT, grain(x + 3., y + 3.).under(much, 0.5 * sand, 0.));
            c = c.mix(MILK, grain(x + 5., y + 5.).under(0.93, 0., 0.38 * sand));
        }
        let night = NIGHT.map(|one| one * 0.1);
        c = c.mix(c.times(0.72).add(night, 1.), 0.5 * pose.sleeps);
        c = scene.reddened(c, RED, 0.5);

        let (fx, fy, fz) = scene.face(x * 0.93, y * 0.93);
        let blur = dot / s * 0.75;
        let on = fz.step(0., 0.15);
        let small = 1. + 0.2 * scene.small;
        let (left, right) = (&scene.left, &scene.right);
        // Cheeks.
        let cheeks = {
            // The same on both sides.
            let x = (fx.abs() - pose.spacing * 1.42) * (1. / (0.17 * small));
            let y = (fy - (pose.eyes_at - 0.22)) * (1. / (0.11 * small));
            (-(x * x + y * y)).exp()
        };
        let red = 0.5 + 0.35 * pose.joy + 0.15 * pose.asks + 0.3 * pose.wrong;
        c = c.mix(CHEEK, on * cheeks * red);

        let ((lx, ly), (rx, ry)) = (left.from(fx, fy), right.from(fx, fy));
        let eyes = left.lens(lx, ly).min(right.lens(rx, ry));
        let ink = on * eyes.step(blur, -blur);
        c = c.mix(INK, ink);
        let open = eased(left.high, 0.05, 0.085);
        if open > 0. {
            let (left, right) = (lx + 0.026 * small, rx + 0.026 * small);
            let (ly, ry) = (ly - 0.036 * small, ry - 0.036 * small);
            let bright = length(left, ly).min(length(right, ry)) - 0.023 * small;
            c = c.mix([1.; 3], ink * open * bright.step(blur, -blur));
        }

        // The mouth: a line that smiles, or opens.
        let [opens, smiles, wide] = pose.mouth;
        let wide = wide * small;
        let (mx, my) = (fx, fy - (pose.eyes_at - 0.17 * small));
        let k = mx * (1. / wide);
        let line = (my + 0.03 * smiles - k * k * (0.055 * smiles)).abs() - 0.021 * small;
        let line = line.max(mx.abs() - wide);
        let (hw, hh) = (wide * (0.72 + 0.3 * opens), 0.02 + 0.15 * opens * small);
        let fallen = my + 0.035 * opens;
        let hole = (length(mx * (1. / hw), fallen * (1. / hh)) - 1.) * hw.min(hh);
        let opened = eased(opens, 0.04, 0.2);
        let mouth = on * line.mix(hole, opened).step(blur, -blur);
        c = c.mix(INK, mouth);
        let tongue = (fallen + hh * 0.35 + mx * mx * 2.).step(0.06, -0.05);
        c = c.mix(TONGUE, mouth * tongue * (opened * eased(opens, 0.3, 0.6)));

        let shines = nx * -0.430_5 + ny * 0.765_4 + nz * 0.478_4;
        c = c.mix([1.; 3], shines.step(0.93, 1.02) * 0.5 * (1. - ink));
        over((c, edge), shade)
    }
}

#[inline(always)]
fn grain<L: Lanes>(x: F<L>, y: F<L>) -> F<L> {
    let ((_, i), (_, j)) = ((x * 118.).floor(), (y * 118.).floor());
    hash(i, j)
}

/// Where its feet are.
const GROUND: f32 = -1.;

const NIGHT: Light = light(0x55_60_e8);
const PERI: Light = light(0x93_a5_ff);
const ROSE: Light = light(0xff_a9_cf);
const MILK: Light = light(0xff_f1_ea);
const BLUSH: Light = light(0xff_c2_dd);
const BELLY: Light = light(0xff_7f_b4);
const CHEEK: Light = light(0xff_5f_9b);
const INK: Light = light(0x23_1a_55);
const TONGUE: Light = light(0xff_6f_9f);
const SHADE: Light = light(0x3a_3f_ae);
const RED: Light = light(0xf2_30_48);
