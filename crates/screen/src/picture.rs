//! The picture an agent is given of a screen, and its pixels turned into
//! the desktop's.

use crate::machine::{Area, Done, Machine, Pixels, Point, Trouble};
use fast_image_resize::{
    FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer, images::Image, images::ImageRef,
};
use jpeg_encoder::{ColorType, Encoder, SamplingFactor};

/// How large a picture the agent's model reads without making it smaller
/// itself, which would move everything it points at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sharpness {
    /// The longest side.
    pub side: u32,
    /// The squares of 28 pixels it is cut into.
    pub squares: u32,
}

impl Sharpness {
    /// What every model that sees reads.
    pub const USUAL: Self = Self {
        side: 1568,
        squares: 1568,
    };
    /// What Claude reads since Opus 4.7. Its agent makes pictures of more
    /// than 2000 pixels smaller.
    pub const FINE: Self = Self {
        side: 2000,
        squares: 3000,
    };

    /// The size a picture of `width` by `height` is given at.
    pub fn fits(self, width: i32, height: i32) -> (u32, u32) {
        let (width, height) = (width.max(1) as u32, height.max(1) as u32);
        let long = width.max(height);
        let share = |side: u32, long_at: u32| {
            let side = f64::from(side) * f64::from(long_at) / f64::from(long);
            (side.round() as u32).max(1)
        };
        (1..=long.min(self.side))
            .rev()
            .map(|at| (share(width, at), share(height, at)))
            .find(|(across, down)| across.div_ceil(28) * down.div_ceil(28) <= self.squares)
            .unwrap_or((1, 1))
    }
}

/// How the picture an agent was given of a screen lies on the desktop.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sight {
    pub area: Area,
    pub width: u32,
    pub height: u32,
}

impl Sight {
    pub fn of(area: Area, sharpness: Sharpness) -> Self {
        let (width, height) = sharpness.fits(area.width, area.height);
        Self {
            area,
            width,
            height,
        }
    }

    /// Where on the desktop the picture's `x`, `y` is.
    pub fn to_desktop(&self, x: f64, y: f64) -> Point {
        let across = f64::from(self.area.width) / f64::from(self.width);
        let down = f64::from(self.area.height) / f64::from(self.height);
        self.area.nearest(Point {
            x: self.area.x + (x * across).round() as i32,
            y: self.area.y + (y * down).round() as i32,
        })
    }

    /// Where in the picture `point` of the desktop is.
    pub fn from_desktop(&self, point: Point) -> (i32, i32) {
        let share = |at: i32, start: i32, whole: i32, size: u32| {
            (f64::from(at - start) * f64::from(size) / f64::from(whole.max(1))).round() as i32
        };
        (
            share(point.x, self.area.x, self.area.width, self.width),
            share(point.y, self.area.y, self.area.height, self.height),
        )
    }
}

/// A picture ready to be given.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Jpeg {
    pub width: u32,
    pub height: u32,
    pub bytes: Vec<u8>,
}

/// Small letters stay readable at this quality.
const QUALITY: u8 = 82;

/// `pixels` at this size. `None` when it is theirs already.
pub fn smaller(pixels: &Pixels, width: u32, height: u32) -> Done<Option<Pixels>> {
    if (pixels.width, pixels.height) == (width, height) {
        return Ok(None);
    }
    let failed = |error: &dyn std::fmt::Display| Trouble(format!("The picture failed: {error}"));
    let from = ImageRef::new(pixels.width, pixels.height, &pixels.bytes, PixelType::U8x4)
        .map_err(|error| failed(&error))?;
    let mut to = Image::new(width, height, PixelType::U8x4);
    let options = ResizeOptions::new()
        .resize_alg(ResizeAlg::Convolution(FilterType::CatmullRom))
        .use_alpha(false);
    Resizer::new()
        .resize(&from, &mut to, &options)
        .map_err(|error| failed(&error))?;
    Ok(Some(Pixels {
        width,
        height,
        bytes: to.into_vec(),
    }))
}

pub fn jpeg(pixels: &Pixels) -> Done<Jpeg> {
    let mut bytes = Vec::with_capacity(pixels.bytes.len() / 12);
    let mut encoder = Encoder::new(&mut bytes, QUALITY);
    // Coloured letters are thin: their colour is kept whole.
    encoder.set_sampling_factor(SamplingFactor::F_1_1);
    let size = |side: u32| u16::try_from(side).map_err(|_| Trouble("The picture is too large.".into()));
    encoder
        .encode(
            &pixels.bytes,
            size(pixels.width)?,
            size(pixels.height)?,
            ColorType::Bgra,
        )
        .map_err(|error| Trouble(format!("The picture failed: {error}")))?;
    Ok(Jpeg {
        width: pixels.width,
        height: pixels.height,
        bytes,
    })
}

/// The pixels of `part`, out of those of `area`, that it is in.
pub fn cut(pixels: &Pixels, area: Area, part: Area) -> Pixels {
    let (width, height) = (part.width.max(0) as usize, part.height.max(0) as usize);
    let (left, top) = ((part.x - area.x).max(0) as usize, (part.y - area.y).max(0) as usize);
    let line = pixels.width as usize * 4;
    let bytes = pixels
        .bytes
        .chunks_exact(line.max(1))
        .skip(top)
        .take(height)
        .flat_map(|row| &row[left * 4..(left + width) * 4])
        .copied()
        .collect();
    Pixels {
        width: width as u32,
        height: height as u32,
        bytes,
    }
}

/// The picture of `sight`, from its pixels when they were just taken.
pub fn take(machine: &dyn Machine, sight: &Sight, taken: Option<&Pixels>) -> Done<Jpeg> {
    let own;
    let pixels = match taken {
        Some(pixels) => pixels,
        None => {
            own = machine.pixels(sight.area)?;
            &own
        }
    };
    match smaller(pixels, sight.width, sight.height)? {
        Some(small) => jpeg(&small),
        None => jpeg(pixels),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_is_cut_out() {
        let area = |x, y, width, height| Area { x, y, width, height };
        let pixels = Pixels {
            width: 4,
            height: 3,
            bytes: (0..12u8).flat_map(|at| [at; 4]).collect(),
        };
        let part = cut(&pixels, area(10, 20, 4, 3), area(11, 21, 2, 2));
        assert_eq!((part.width, part.height), (2, 2));
        assert_eq!(part.bytes, [5, 6, 9, 10].map(|at| [at; 4]).concat());
    }

    #[test]
    fn a_picture_is_as_large_as_the_model_reads() {
        // The sizes the documentation of Claude gives for its usual models.
        assert_eq!(Sharpness::USUAL.fits(1920, 1080), (1456, 819));
        assert_eq!(Sharpness::USUAL.fits(200, 200), (200, 200));
        let (width, height) = Sharpness::USUAL.fits(3440, 1440);
        assert_eq!((width, height), (1568, 656));
        let (width, height) = Sharpness::FINE.fits(3440, 1440);
        assert_eq!((width, height), (2000, 837));
        for (width, height) in [(2560, 1440), (1080, 1920), (5120, 1440), (1, 9000)] {
            let (across, down) = Sharpness::FINE.fits(width, height);
            assert!(across.div_ceil(28) * down.div_ceil(28) <= Sharpness::FINE.squares);
            assert!(across.max(down) <= 2000);
        }
    }

    #[test]
    fn a_place_in_the_picture_is_one_on_the_desktop() {
        let sight = Sight::of(
            Area {
                x: -3440,
                y: 100,
                width: 3440,
                height: 1440,
            },
            Sharpness::USUAL,
        );
        let at = sight.to_desktop(784., 328.);
        assert_eq!(at, Point { x: -1720, y: 820 });
        assert_eq!(sight.from_desktop(at), (784, 328));
        // What is out of the picture is brought back to its edge.
        assert_eq!(sight.to_desktop(9999., -5.), Point { x: -1, y: 100 });
    }

    #[test]
    fn pixels_become_a_picture() {
        let pixels = Pixels {
            width: 64,
            height: 32,
            bytes: [10, 20, 200, 0].repeat(64 * 32),
        };
        let small = smaller(&pixels, 32, 16).expect("smaller").expect("another size");
        assert_eq!(small.bytes.len(), 32 * 16 * 4);
        assert_eq!(small.bytes[..3], [10, 20, 200]);
        let picture = jpeg(&small).expect("a picture");
        assert_eq!(picture.bytes[..2], [0xff, 0xd8]);
    }
}
