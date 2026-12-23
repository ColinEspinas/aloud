//! Reads what is written in a picture, as Windows does.

use crate::{
    machine::{Area, Pixels},
    reading::Word,
};
use fast_image_resize::{FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer, images::Image};
use std::{sync::LazyLock, time::Instant};
use windows::{
    Globalization::Language,
    Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap},
    Media::Ocr::OcrEngine,
    Security::Cryptography::CryptographicBuffer,
    core::Result,
};

/// The picture of a screen whose things aren't drawn larger than this is made
/// larger, by that much: its letters are too low to be read well.
const LOW: f32 = 1.2;
const LARGER: f32 = 1.6;

/// What reads. One made for a language with accents reads English as well,
/// and not the other way around.
static ENGINE: LazyLock<Option<OcrEngine>> = LazyLock::new(|| {
    let usual = OcrEngine::TryCreateFromUserProfileLanguages().ok()?;
    let accents = || -> Result<Option<OcrEngine>> {
        for language in OcrEngine::AvailableRecognizerLanguages()? {
            let tag = language.LanguageTag()?.to_string();
            if ["fr", "es", "de", "it", "pt"].iter().any(|begins| tag.starts_with(begins)) {
                return OcrEngine::TryCreateFromLanguage(&language).map(Some);
            }
        }
        Ok(None)
    };
    let english = usual
        .RecognizerLanguage()
        .and_then(|language: Language| language.LanguageTag())
        .is_ok_and(|tag| tag.to_string().starts_with("en"));
    if english && let Ok(Some(other)) = accents() {
        return Some(other);
    }
    Some(usual)
});

/// The lines written in `pixels`, which are of `area` of the desktop, on a
/// screen of this scale.
pub fn read(pixels: &Pixels, area: Area, scale: f32) -> Vec<Vec<Word>> {
    let start = Instant::now();
    let Some(engine) = &*ENGINE else {
        return Vec::new();
    };
    match lines(engine, pixels, area, if scale < LOW { LARGER } else { 1. }) {
        Ok(lines) => {
            log::debug!("screen: {} lines read in the picture in {:?}", lines.len(), start.elapsed());
            lines
        }
        Err(error) => {
            log::debug!("screen: the picture can't be read: {error}");
            Vec::new()
        }
    }
}

fn lines(engine: &OcrEngine, pixels: &Pixels, area: Area, larger: f32) -> Result<Vec<Vec<Word>>> {
    let most = OcrEngine::MaxImageDimension()? as f32;
    let larger = larger.min(most / pixels.width.max(pixels.height).max(1) as f32);
    let (width, height) = (
        (pixels.width as f32 * larger) as u32,
        (pixels.height as f32 * larger) as u32,
    );
    let made;
    let bytes = if (width, height) == (pixels.width, pixels.height) {
        &pixels.bytes
    } else {
        let Some(image) = enlarged(pixels, width, height) else {
            return Ok(Vec::new());
        };
        made = image;
        &made
    };
    let buffer = CryptographicBuffer::CreateFromByteArray(bytes)?;
    let bitmap = SoftwareBitmap::CreateCopyFromBuffer(
        &buffer,
        BitmapPixelFormat::Bgra8,
        width as i32,
        height as i32,
    )?;
    let found = engine.RecognizeAsync(&bitmap)?.join()?;
    // No angle is told of a text that is straight.
    let angle = found.TextAngle().and_then(|angle| angle.Value()).unwrap_or_default() as f32;
    let middle = (width as f32 / 2., height as f32 / 2.);
    let mut lines = Vec::new();
    for line in found.Lines()? {
        let mut words = Vec::new();
        for word in line.Words()? {
            let place = word.BoundingRect()?;
            let at = |place: f32| (place / larger).round() as i32;
            let (x, y) = straight((place.X, place.Y), (place.Width, place.Height), middle, angle);
            words.push(Word {
                text: word.Text()?.to_string(),
                area: Area {
                    x: area.x + at(x),
                    y: area.y + at(y),
                    width: at(place.Width).max(1),
                    height: at(place.Height).max(1),
                },
            });
        }
        lines.push(words);
    }
    Ok(lines)
}

/// Where a word of this `size` is in the picture. Columns that aren't level with
/// each other are taken for a text that leans, by `angle` degrees, and the
/// places told are those once it is turned back around the `middle`.
fn straight(at: (f32, f32), size: (f32, f32), middle: (f32, f32), angle: f32) -> (f32, f32) {
    let (sin, cos) = angle.to_radians().sin_cos();
    let (x, y) = (at.0 + size.0 / 2. - middle.0, at.1 + size.1 / 2. - middle.1);
    (
        middle.0 + x * cos - y * sin - size.0 / 2.,
        middle.1 + x * sin + y * cos - size.1 / 2.,
    )
}

fn enlarged(pixels: &Pixels, width: u32, height: u32) -> Option<Vec<u8>> {
    // It is only read from.
    let from = fast_image_resize::images::ImageRef::new(
        pixels.width,
        pixels.height,
        &pixels.bytes,
        PixelType::U8x4,
    )
    .ok()?;
    let mut to = Image::new(width, height, PixelType::U8x4);
    let options = ResizeOptions::new()
        .resize_alg(ResizeAlg::Convolution(FilterType::Bilinear))
        .use_alpha(false);
    Resizer::new().resize(&from, &mut to, &options).ok()?;
    Some(to.into_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_is_where_it_is_when_the_text_is_thought_to_lean() {
        // What was told of a word at 153,157 in a picture of 1920x1080.
        let (x, y) = straight((162., 138.), (42., 11.), (960., 540.), -1.36);
        assert!((x - 153.).abs() < 2. && (y - 157.).abs() < 2., "{x}, {y}");
        assert_eq!(straight((20., 30.), (42., 11.), (960., 540.), 0.), (20., 30.));
    }
}
