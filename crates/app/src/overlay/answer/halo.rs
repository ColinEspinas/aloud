//! The soft light around the words written on the screen itself, of the
//! opposite tone: what makes them readable over anything.
//!
//! GPUI blurs neither text nor pictures. The letters of each word are drawn
//! once in a small picture, from the font itself, and blurred there twice: a
//! close edge that follows them, and a wide wash. It is painted under them.

use gpui::{Pixels, RenderImage, Size, px, size};
use image::{Frame, RgbaImage};
use std::sync::Arc;
use tiny_skia::{FillRule, Mask, Path, PathBuilder, Rect, Transform};
use ttf_parser::{Face, GlyphId, OutlineBuilder, Tag};

/// The typeface of fndn, which GPUI draws the words with.
const INTER: &[u8] = include_bytes!("../../../../fndn/assets/fonts/InterVariable.ttf");

/// How far each of the two is spread, in points, how much it is made
/// stronger, and how strong it is where it is the most.
const EDGE: Light = Light {
    spread: 1.3,
    gain: 2.6,
    most: 0.8,
};
const WASH: Light = Light {
    spread: 6.,
    gain: 2.4,
    most: 0.62,
};

struct Light {
    spread: f32,
    gain: f32,
    most: f32,
}

/// Something with a light around it, in points from the left of its word and
/// the top of its line.
#[derive(Clone, Copy, Debug)]
pub enum Shape {
    /// A letter of Inter, where it stands.
    Letter {
        glyph: u16,
        x: f32,
        baseline: f32,
        size: f32,
    },
    /// Any other: what it takes.
    Block {
        x: f32,
        y: f32,
        width: f32,
        height: f32,
    },
}

pub struct Halo {
    pub picture: Arc<RenderImage>,
    /// How far it goes past the word on its left and above.
    pub around: Pixels,
    pub size: Size<Pixels>,
}

pub struct Letters {
    face: Option<Face<'static>>,
}

impl Letters {
    pub fn new(weight: f32) -> Self {
        let mut face = Face::parse(INTER, 0)
            .inspect_err(|error| log::warn!("the typeface can't be read: {error}"))
            .ok();
        if let Some(face) = &mut face {
            let _ = face.set_variation(Tag::from_bytes(b"wght"), weight);
        }
        Self { face }
    }

    /// The light of `tone` (red, green, blue) around `shapes`, which take
    /// `width` by `height`, on a screen with `scale` pixels in a point.
    pub fn light(
        &self,
        shapes: &[Shape],
        width: f32,
        height: f32,
        scale: f32,
        tone: [u8; 3],
    ) -> Option<Halo> {
        let around = (3. * WASH.spread * scale).ceil();
        let across = (width * scale).ceil() as u32 + 2 * around as u32;
        let down = (height * scale).ceil() as u32 + 2 * around as u32;
        let mut mask = Mask::new(across, down)?;
        for shape in shapes {
            if let Some(path) = self.path(*shape) {
                let place = Transform::from_scale(scale, scale).post_translate(around, around);
                mask.fill_path(&path, FillRule::Winding, true, place);
            }
        }
        let drawn: Vec<f32> = mask
            .data()
            .iter()
            .map(|alpha| f32::from(*alpha) / 255.)
            .collect();
        let wide = across as usize;
        let wash = Wash::of(&drawn, wide, WASH.spread * scale);
        let mut edge = drawn;
        blur(&mut edge, wide, EDGE.spread * scale);
        let strong = |light: &Light, alpha: f32| {
            // It rises to its most without a corner, which would be seen.
            let alpha = (alpha * light.gain).min(1.);
            light.most * alpha * (2. - alpha)
        };
        let mut pixels = Vec::with_capacity(edge.len() * 4);
        for (y, edges) in edge.chunks_exact(wide).enumerate() {
            let washes = wash.row(y);
            for (x, edge) in edges.iter().enumerate() {
                let wash = washes.at(x);
                let clear = (1. - strong(&EDGE, *edge)) * (1. - strong(&WASH, wash));
                // In the order GPUI takes them.
                pixels.extend([
                    tone[2],
                    tone[1],
                    tone[0],
                    ((1. - clear) * 255.).round() as u8,
                ]);
            }
        }
        let picture = RgbaImage::from_raw(across, down, pixels)?;
        Some(Halo {
            picture: Arc::new(RenderImage::new([Frame::new(picture)])),
            around: px(around / scale),
            size: size(px(across as f32 / scale), px(down as f32 / scale)),
        })
    }

    fn path(&self, shape: Shape) -> Option<Path> {
        match shape {
            Shape::Block {
                x,
                y,
                width,
                height,
            } => Some(PathBuilder::from_rect(Rect::from_xywh(
                x, y, width, height,
            )?)),
            Shape::Letter {
                glyph,
                x,
                baseline,
                size,
            } => {
                let face = self.face.as_ref()?;
                let mut outline = Outline {
                    path: PathBuilder::new(),
                    x,
                    baseline,
                    scale: size / f32::from(face.units_per_em()),
                };
                face.outline_glyph(GlyphId(glyph), &mut outline)?;
                outline.path.finish()
            }
        }
    }
}

/// The outline of a letter, whose heights go up from where it stands.
struct Outline {
    path: PathBuilder,
    x: f32,
    baseline: f32,
    scale: f32,
}

impl Outline {
    fn at(&self, x: f32, y: f32) -> (f32, f32) {
        (self.x + x * self.scale, self.baseline - y * self.scale)
    }
}

impl OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.at(x, y);
        self.path.move_to(x, y);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.at(x, y);
        self.path.line_to(x, y);
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let ((x1, y1), (x, y)) = (self.at(x1, y1), self.at(x, y));
        self.path.quad_to(x1, y1, x, y);
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let ((x1, y1), (x2, y2), (x, y)) = (self.at(x1, y1), self.at(x2, y2), self.at(x, y));
        self.path.cubic_to(x1, y1, x2, y2, x, y);
    }

    fn close(&mut self) {
        self.path.close();
    }
}

/// What is spread so far that it is worked out on a picture some times
/// smaller, and read between its points.
struct Wash {
    small: Vec<f32>,
    wide: usize,
    high: usize,
}

impl Wash {
    const LESS: usize = 4;

    fn of(drawn: &[f32], wide: usize, spread: f32) -> Self {
        let less = Self::LESS;
        let (across, down) = (wide.div_ceil(less), (drawn.len() / wide).div_ceil(less));
        let mut small = vec![0.; across * down];
        for (y, row) in drawn.chunks_exact(wide).enumerate() {
            let small = &mut small[y / less * across..][..across];
            for (part, small) in row.chunks(less).zip(small) {
                *small += part.iter().sum::<f32>();
            }
        }
        let share = 1. / (less * less) as f32;
        small.iter_mut().for_each(|value| *value *= share);
        blur(&mut small, across, spread / less as f32);
        Self {
            small,
            wide: across,
            high: down,
        }
    }

    /// Between which two points `at` is, and how near it is to the second.
    fn between(at: usize, most: usize) -> (usize, usize, f32) {
        let at = ((at as f32 + 0.5) / Self::LESS as f32 - 0.5).max(0.);
        let first = (at as usize).min(most - 1);
        (first, (first + 1).min(most - 1), at - first as f32)
    }

    fn row(&self, y: usize) -> WashRow {
        let (above, below, share) = Self::between(y, self.high);
        let row = |at: usize| &self.small[at * self.wide..][..self.wide];
        let mixed = row(above).iter().zip(row(below));
        WashRow(
            mixed
                .map(|(above, below)| above + (below - above) * share)
                .collect(),
        )
    }
}

struct WashRow(Vec<f32>);

impl WashRow {
    fn at(&self, x: usize) -> f32 {
        let (left, right, share) = Wash::between(x, self.0.len());
        self.0[left] + (self.0[right] - self.0[left]) * share
    }
}

/// Blurs `drawn`, in lines of `wide`, as a Gaussian of deviation `spread`
/// would, to the eye: three times the mean of what is around.
fn blur(drawn: &mut [f32], wide: usize, spread: f32) {
    let around = (((4. * spread * spread + 1.).sqrt() - 1.) / 2.)
        .round()
        .max(1.) as usize;
    let mut before = vec![0.; drawn.len()];
    for _ in 0..3 {
        before.copy_from_slice(drawn);
        for (from, row) in before.chunks_exact(wide).zip(drawn.chunks_exact_mut(wide)) {
            mean(from, around, |at, value| row[at] = value);
        }
        before.copy_from_slice(drawn);
        columns(&before, drawn, wide, around);
    }
}

/// The means down the columns, a line at a time.
fn columns(from: &[f32], to: &mut [f32], wide: usize, around: usize) {
    let share = 1. / (2 * around + 1) as f32;
    let line = |at: usize| from.get(at * wide..(at + 1) * wide);
    let mut sums = vec![0.; wide];
    let add = |sums: &mut [f32], line: Option<&[f32]>, times: f32| {
        for (sum, value) in sums.iter_mut().zip(line.unwrap_or_default()) {
            *sum += value * times;
        }
    };
    (0..around).for_each(|at| add(&mut sums, line(at), 1.));
    for (at, row) in to.chunks_exact_mut(wide).enumerate() {
        add(&mut sums, line(at + around), 1.);
        for (value, sum) in row.iter_mut().zip(&sums) {
            *value = sum.max(0.) * share;
        }
        add(&mut sums, at.checked_sub(around).and_then(line), -1.);
    }
}

/// The mean of the values up to `around` away from each: nothing is past the
/// ends.
fn mean(values: &[f32], around: usize, mut put: impl FnMut(usize, f32)) {
    let share = 1. / (2 * around + 1) as f32;
    let mut sum: f32 = values.iter().take(around).sum();
    for at in 0..values.len() {
        sum += values.get(at + around).copied().unwrap_or_default();
        put(at, sum.max(0.) * share);
        sum -= at.checked_sub(around).map_or(0., |gone| values[gone]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_blur_spreads_and_loses_nothing() {
        let wide = 41;
        let mut drawn = vec![0.; wide * wide];
        drawn[wide * wide / 2] = 100.;
        blur(&mut drawn, wide, 3.);
        assert!((drawn.iter().sum::<f32>() - 100.).abs() < 0.1);
        let middle = drawn[wide * wide / 2];
        assert!(middle < 3. && middle > drawn[wide * wide / 2 + 4]);
        // The same on both sides.
        assert!((drawn[wide * wide / 2 + 4] - drawn[wide * wide / 2 - 4]).abs() < 1e-3);
        assert!((drawn[wide * wide / 2 + 4] - drawn[wide * wide / 2 + 4 * wide]).abs() < 1e-3);
    }

    #[test]
    #[ignore = "it measures time"]
    fn a_word_is_lit_within_a_millisecond() {
        let letters = Letters::new(500.);
        let word: Vec<Shape> = (0..9u8)
            .map(|at| Shape::Letter {
                glyph: 60 + u16::from(at),
                x: f32::from(at) * 13.,
                baseline: 24.,
                size: 22.,
            })
            .collect();
        for scale in [1., 1.25, 2.] {
            let since = std::time::Instant::now();
            for _ in 0..100 {
                assert!(letters.light(&word, 117., 32., scale, [0; 3]).is_some());
            }
            println!("at {scale}: {:?}", since.elapsed() / 100);
        }
    }

    #[test]
    fn a_letter_has_its_light() {
        let letters = Letters::new(500.);
        let glyph = letters
            .face
            .as_ref()
            .and_then(|face| face.glyph_index('H'))
            .expect("the letter is there");
        let shape = Shape::Letter {
            glyph: glyph.0,
            x: 0.,
            baseline: 24.,
            size: 22.,
        };
        let halo = letters
            .light(&[shape], 16., 32., 1.25, [250, 240, 230])
            .expect("a light");
        let size = halo.picture.size(0);
        let pixels = halo.picture.as_bytes(0).expect("its pixels");
        let at = |x: f32, y: f32| {
            let around = f32::from(halo.around);
            let (x, y) = (
                ((x + around) * 1.25) as usize,
                ((y + around) * 1.25) as usize,
            );
            &pixels[(y * size.width.0 as usize + x) * 4..][..4]
        };
        assert_eq!(at(8., 16.)[..3], [230, 240, 250]);
        // Strong on the letter, weaker beside it, gone at the edges.
        let (on, beside, far) = (at(8., 16.)[3], at(-9., 16.)[3], at(-17., -17.)[3]);
        assert!(
            on > 180 && beside < on && beside > 5 && far == 0,
            "{on} {beside} {far}"
        );
    }
}
