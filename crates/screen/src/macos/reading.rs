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
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, channel},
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
/// And the fast one, after it. The answer is given without either.
const LAST: Duration = Duration::from_millis(500);
/// How long this Mac is only read fast, once it was slow.
const SLOW: Duration = Duration::from_secs(600);

/// How long the careful reading takes here.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Pace {
    /// It wasn't read yet.
    Unknown,
    /// It was read once, and slowly: it had to be made ready.
    Began,
    Quick,
    Slow(Instant),
}

static PACE: Mutex<Pace> = Mutex::new(Pace::Unknown);
/// A careful reading is still under way.
static BUSY: AtomicBool = AtomicBool::new(false);

impl Pace {
    fn now() -> Self {
        *PACE.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What it is once one took `long`.
    fn took(self, long: Duration, now: Instant) -> Self {
        match self {
            _ if long <= PATIENCE => Self::Quick,
            Self::Unknown => Self::Began,
            _ => Self::Slow(now),
        }
    }

    fn is_slow(self, now: Instant) -> bool {
        matches!(self, Self::Slow(since) if now.saturating_duration_since(since) < SLOW)
    }
}

pub fn read(area: Area) -> Vec<Vec<Word>> {
    let start = Instant::now();
    let Ok((pixels, part)) = capture::sharp(area, SHARP) else {
        return Vec::new();
    };
    log::debug!("screen: seen closer to be read in {:?}", start.elapsed());
    of(pixels, part)
}

/// Reads what is written in `pixels`, the picture of `part`.
pub fn of(pixels: Pixels, part: Area) -> Vec<Vec<Word>> {
    let start = Instant::now();
    let pixels = Arc::new(pixels);
    let pace = Pace::now();
    let careful = (!pace.is_slow(start) && !BUSY.swap(true, Ordering::AcqRel)).then(|| {
        begin(&pixels, part, VNRequestTextRecognitionLevel::Accurate, |long| {
            let mut pace = PACE.lock().unwrap_or_else(PoisonError::into_inner);
            *pace = pace.took(long, Instant::now());
            log::debug!("screen: a careful reading took {long:?}: {pace:?}");
            BUSY.store(false, Ordering::Release);
        })
    });
    let fast = || begin(&pixels, part, VNRequestTextRecognitionLevel::Fast, |_| {});
    // Both at once, until it is known to be quick.
    let ahead = (pace != Pace::Quick).then(fast);
    let read = careful.and_then(|careful| careful.recv_timeout(PATIENCE).ok());
    let how = if read.is_some() { "carefully" } else { "fast" };
    let lines = read.or_else(|| ahead.unwrap_or_else(fast).recv_timeout(LAST).ok());
    let Some(lines) = lines else {
        log::info!("screen: no time to read the picture, after {:?}", start.elapsed());
        return Vec::new();
    };
    log::debug!("screen: {} lines read {how} in the picture in {:?}", lines.len(), start.elapsed());
    lines
}

/// Reads `pixels` on a thread of its own, which says how long it took.
fn begin(
    pixels: &Arc<Pixels>,
    part: Area,
    how: VNRequestTextRecognitionLevel,
    took: impl FnOnce(Duration) + Send + 'static,
) -> Receiver<Vec<Vec<Word>>> {
    let (told, found) = channel();
    let pixels = pixels.clone();
    let work = move || {
        let start = Instant::now();
        let lines = autoreleasepool(|_| lines(&pixels, part, how));
        took(start.elapsed());
        let _ = told.send(lines);
    };
    if let Err(error) = thread::Builder::new().name("reading".into()).spawn(work) {
        log::warn!("screen: the picture can't be read: {error}");
    }
    found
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slow_mac_is_read_fast_for_a_while() {
        let (now, slow, quick) = (Instant::now(), PATIENCE * 3, PATIENCE / 3);
        let first = Pace::Unknown.took(slow, now);
        assert!(!first.is_slow(now), "the first one had to be made ready");
        let then = first.took(slow, now);
        assert!(then.is_slow(now) && !then.is_slow(now + SLOW));
        assert_eq!(first.took(quick, now), Pace::Quick);
        assert!(Pace::Quick.took(slow, now).is_slow(now));
    }
}
