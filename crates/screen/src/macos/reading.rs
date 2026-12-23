//! Reads what is written in a part of the screen, as macOS does.

use super::capture;
use crate::{
    machine::{Area, Pixels},
    reading::Word,
};
use objc2::{AnyThread as _, rc::autoreleasepool};
use objc2_core_foundation::{CFData, CFRetained};
use objc2_core_graphics::{
    CGBitmapInfo, CGColorRenderingIntent, CGColorSpace, CGDataProvider, CGImage, CGImageAlphaInfo,
    CGImageByteOrderInfo,
};
use objc2_foundation::{NSArray, NSDictionary, NSString};
use objc2_vision::{
    VNImageRequestHandler, VNRecognizeTextRequest, VNRequest, VNRequestTextRecognitionLevel,
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::channel,
    },
    thread,
    time::{Duration, Instant},
};

/// Letters are read far better with twice as many pixels as points.
const SHARP: usize = 2;
/// Less sure than this, it is an icon taken for letters.
const SURE: f32 = 0.35;
/// How long the careful reading is waited for: the user waits for the answer
/// all that time.
const PATIENCE: Duration = Duration::from_millis(400);

/// It took longer than that, and not only the first time, which has to be
/// made ready: this Mac is read fast.
static SLOW: AtomicBool = AtomicBool::new(false);
static READY: AtomicBool = AtomicBool::new(false);
/// One is still under way.
static BUSY: AtomicBool = AtomicBool::new(false);

pub fn read(area: Area) -> Vec<Vec<Word>> {
    let start = Instant::now();
    let Ok((pixels, part)) = capture::sharp(area, SHARP) else {
        return Vec::new();
    };
    let pixels = Arc::new(pixels);
    let careful = carefully(&pixels, part);
    let how = if careful.is_some() { "carefully" } else { "fast" };
    let lines = careful.unwrap_or_else(|| lines(&pixels, part, VNRequestTextRecognitionLevel::Fast));
    log::debug!("screen: {} lines read {how} in the picture in {:?}", lines.len(), start.elapsed());
    lines
}

/// What the careful reading finds, unless it takes too long.
fn carefully(pixels: &Arc<Pixels>, part: Area) -> Option<Vec<Vec<Word>>> {
    if SLOW.load(Ordering::Relaxed) || BUSY.swap(true, Ordering::AcqRel) {
        return None;
    }
    let (told, found) = channel();
    let pixels = pixels.clone();
    let started = thread::Builder::new().name("reading".into()).spawn(move || {
        let start = Instant::now();
        let lines = autoreleasepool(|_| {
            lines(&pixels, part, VNRequestTextRecognitionLevel::Accurate)
        });
        let long = start.elapsed();
        if READY.swap(true, Ordering::Relaxed) && long > PATIENCE {
            log::info!("screen: read fast from now on, a careful reading took {long:?}");
            SLOW.store(true, Ordering::Relaxed);
        }
        BUSY.store(false, Ordering::Release);
        let _ = told.send(lines);
    });
    if started.is_err() {
        BUSY.store(false, Ordering::Release);
        return None;
    }
    found.recv_timeout(PATIENCE).ok()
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

fn lines(pixels: &Pixels, part: Area, how: VNRequestTextRecognitionLevel) -> Vec<Vec<Word>> {
    let Some(image) = image(pixels) else {
        return Vec::new();
    };
    let request = VNRecognizeTextRequest::new();
    let languages = ["fr-FR", "en-US"].map(NSString::from_str);
    request.setRecognitionLevel(how);
    request.setRecognitionLanguages(&NSArray::from_retained_slice(&languages));
    // The names of tabs and files aren't words of a language.
    request.setUsesLanguageCorrection(false);
    // SAFETY: there are no options for their kinds to be wrong.
    let handler = unsafe {
        VNImageRequestHandler::initWithCGImage_options(
            VNImageRequestHandler::alloc(),
            &image,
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
