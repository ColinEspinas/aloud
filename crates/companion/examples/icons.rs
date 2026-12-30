//! Draws the icons of the application from the drop itself:
//!
//! ```text
//! cargo run --release -p companion --example icons -- assets
//! ```
//!
//! `icon.ico`, for Windows: small, in the taskbar and the hidden icons, the
//! drop alone, whose eyes are still seen; large, `icon.png` without the room
//! a Mac wants around it. `menu-bar.png`, for the menu bar of a Mac, which
//! gives it its own color: only its shape, with holes for its eyes.

use companion::{Kind, Life, Mood, Sheet, draw};
use image::{ImageEncoder as _, RgbaImage, codecs::png::PngEncoder, imageops};
use std::{error::Error, fs, path::PathBuf};

/// The sizes Windows asks for, from a small one at 100 % to a large at 400 %.
const ALONE: [u32; 8] = [16, 20, 24, 28, 32, 40, 48, 64];
const WHOLE: [u32; 2] = [128, 256];
/// How many times larger it is drawn, to be made small smoothly.
const FINER: u32 = 8;
/// How far from its middle it goes, on `icon.png`: from 0 to 1.
const TILE: (u32, u32) = (100, 824);

fn main() -> Result<(), Box<dyn Error>> {
    let folder = PathBuf::from(std::env::args().nth(1).ok_or("where to put them")?);
    let whole = image::open(folder.join("icon.png"))?.into_rgba8();
    let tile = imageops::crop_imm(&whole, TILE.0, TILE.0, TILE.1, TILE.1).to_image();
    let mut pictures = Vec::new();
    for side in ALONE {
        pictures.push((side, png(&alone(side, 0.47))?));
    }
    for side in WHOLE {
        pictures.push((side, png(&imageops::resize(&tile, side, side, imageops::FilterType::Lanczos3))?));
    }
    fs::write(folder.join("icon.ico"), ico(&pictures))?;
    // Twice as sharp as the 18 points it takes there.
    fs::write(folder.join("menu-bar.png"), png(&shape(&alone(36, 0.45)))?)?;
    Ok(())
}

/// The drop as it is at rest, looking ahead, `radius` of the picture wide.
fn alone(side: u32, radius: f32) -> RgbaImage {
    let mut life = Life::new(Kind::Drop);
    life.feels(Mood::Waits);
    life.looks_at(Some((0., 0.)));
    for _ in 0..90 {
        life.lives(0.016);
    }
    let large = side * FINER;
    let sheet = Sheet {
        wide: large as usize,
        high: large as usize,
        x: large as f32 / 2.,
        y: large as f32 / 2.,
        radius: large as f32 * radius,
        small: 1.,
        dark: true,
    };
    let mut bytes = vec![0; (large * large * 4) as usize];
    draw(Kind::Drop, &life.pose(1.), &sheet, 1., &mut bytes);
    for pixel in bytes.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
        // Without its light, which the edges of the picture would cut.
        let body = (f32::from(pixel[3]) / 255. - 0.8) / 0.2;
        pixel[3] = (body.clamp(0., 1.) * 255.) as u8;
    }
    let picture = RgbaImage::from_raw(large, large, bytes).expect("as many as it takes");
    imageops::resize(&picture, side, side, imageops::FilterType::Triangle)
}

/// Black where it is, and nothing where its eyes are.
fn shape(picture: &RgbaImage) -> RgbaImage {
    let (wide, high) = picture.dimensions();
    let dark = |x: u32, y: u32| {
        let [red, .., alpha] = picture.get_pixel(x, y).0;
        if alpha < 200 { 0. } else { 1. - ((f32::from(red) - 90.) / 90.).clamp(0., 1.) }
    };
    RgbaImage::from_fn(wide, high, |x, y| {
        // What shines in an eye is between two dark parts of it.
        let half = if x < wide / 2 { 0..wide / 2 } else { wide / 2..wide };
        let most = |all: &mut dyn Iterator<Item = f32>| all.fold(0_f32, f32::max);
        let across = most(&mut (half.start..=x).map(|x| dark(x, y))).min(most(&mut (x..half.end).map(|x| dark(x, y))));
        let along = most(&mut (0..=y).map(|y| dark(x, y))).min(most(&mut (y..high).map(|y| dark(x, y))));
        let alpha = f32::from(picture.get_pixel(x, y)[3]) * (1. - across.max(along));
        image::Rgba([0, 0, 0, alpha as u8])
    })
}

fn png(picture: &RgbaImage) -> Result<Vec<u8>, image::ImageError> {
    let mut bytes = Vec::new();
    let (wide, high) = picture.dimensions();
    PngEncoder::new(&mut bytes).write_image(picture, wide, high, image::ExtendedColorType::Rgba8)?;
    Ok(bytes)
}

/// The file of an icon: what each picture is, then the pictures.
fn ico(pictures: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let mut file = vec![0, 0, 1, 0];
    file.extend((pictures.len() as u16).to_le_bytes());
    let mut at = 6 + 16 * pictures.len() as u32;
    for (side, bytes) in pictures {
        // 256 is written 0.
        file.extend([*side as u8, *side as u8, 0, 0, 1, 0, 32, 0]);
        file.extend((bytes.len() as u32).to_le_bytes());
        file.extend(at.to_le_bytes());
        at += bytes.len() as u32;
    }
    for (_, bytes) in pictures {
        file.extend(bytes);
    }
    file
}
