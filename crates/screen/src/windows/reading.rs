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
    let mut lines = Vec::new();
    for line in found.Lines()? {
        let mut words = Vec::new();
        for word in line.Words()? {
            let place = word.BoundingRect()?;
            let at = |place: f32| (place / larger).round() as i32;
            words.push(Word {
                text: word.Text()?.to_string(),
                area: Area {
                    x: area.x + at(place.X),
                    y: area.y + at(place.Y),
                    width: at(place.Width).max(1),
                    height: at(place.Height).max(1),
                },
            });
        }
        lines.push(words);
    }
    Ok(lines)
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
