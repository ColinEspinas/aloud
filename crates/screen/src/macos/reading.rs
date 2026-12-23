//! Reads what is written in a part of the screen, as macOS does.

use super::capture;
use crate::{
    machine::{Area, Pixels},
    reading::Word,
};
use objc2::AnyThread as _;
use objc2_core_foundation::{CFData, CFRetained};
use objc2_core_graphics::{
    CGBitmapInfo, CGColorRenderingIntent, CGColorSpace, CGDataProvider, CGImage, CGImageAlphaInfo,
    CGImageByteOrderInfo,
};
use objc2_foundation::{NSArray, NSDictionary, NSString};
use objc2_vision::{
    VNImageRequestHandler, VNRecognizeTextRequest, VNRequest, VNRequestTextRecognitionLevel,
};
use std::time::Instant;

/// Letters are read far better with twice as many pixels as points.
const SHARP: usize = 2;
/// Less sure than this, it is an icon taken for letters.
const SURE: f32 = 0.35;

pub fn read(area: Area) -> Vec<Vec<Word>> {
    let start = Instant::now();
    let Ok((pixels, part)) = capture::sharp(area, SHARP) else {
        return Vec::new();
    };
    let Some(image) = image(&pixels) else {
        return Vec::new();
    };
    let lines = lines(&image, part);
    log::debug!("screen: {} lines read in the picture in {:?}", lines.len(), start.elapsed());
    lines
}

fn image(pixels: &Pixels) -> Option<CFRetained<CGImage>> {
    let bytes = CFData::from_bytes(&pixels.bytes);
    let from = CGDataProvider::with_cf_data(Some(&bytes))?;
    let colours = CGColorSpace::new_device_rgb()?;
    let (width, height) = (pixels.width as usize, pixels.height as usize);
    // SAFETY: the bytes are kept by the picture, and are as many as it says.
    unsafe {
        CGImage::new(
            width,
            height,
            8,
            32,
            width * 4,
            Some(&colours),
            CGBitmapInfo(CGImageAlphaInfo::NoneSkipFirst.0 | CGImageByteOrderInfo::Order32Little.0),
            Some(&from),
            std::ptr::null(),
            false,
            CGColorRenderingIntent::RenderingIntentDefault,
        )
    }
}

fn lines(image: &CGImage, part: Area) -> Vec<Vec<Word>> {
    let request = VNRecognizeTextRequest::new();
    let languages = ["fr-FR", "en-US"].map(NSString::from_str);
    request.setRecognitionLevel(VNRequestTextRecognitionLevel::Accurate);
    request.setRecognitionLanguages(&NSArray::from_retained_slice(&languages));
    // The names of tabs and files aren't words of a language.
    request.setUsesLanguageCorrection(false);
    // SAFETY: there are no options for their kinds to be wrong.
    let handler = unsafe {
        VNImageRequestHandler::initWithCGImage_options(
            VNImageRequestHandler::alloc(),
            image,
            &NSDictionary::new(),
        )
    };
    let asked: &VNRequest = &request;
    if let Err(error) = handler.performRequests_error(&NSArray::from_slice(&[asked])) {
        log::debug!("screen: the picture can't be read: {}", error.localizedDescription());
        return Vec::new();
    }
    let (wide, tall) = (f64::from(part.width), f64::from(part.height));
    request
        .results()
        .into_iter()
        .flatten()
        .filter_map(|line| {
            let best = line.topCandidates(1).firstObject()?;
            if best.confidence() < SURE {
                return None;
            }
            // From the bottom, in shares of the picture.
            // SAFETY: it only reads what was found.
            let place = unsafe { line.boundingBox() };
            // macOS parts what is far apart by itself.
            Some(vec![Word {
                text: best.string().to_string(),
                area: Area {
                    x: part.x + (place.origin.x * wide).round() as i32,
                    y: part.y + ((1. - place.origin.y - place.size.height) * tall).round() as i32,
                    width: ((place.size.width * wide).round() as i32).max(1),
                    height: ((place.size.height * tall).round() as i32).max(1),
                },
            }])
        })
        .collect()
}
