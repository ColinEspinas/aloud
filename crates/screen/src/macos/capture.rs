//! The screens and their pixels.

use super::area;
use crate::{
    access::{self, Need},
    machine::{Area, Display, Done, Pixels, Trouble},
};
use block2::RcBlock;
use objc2::{AnyThread as _, rc::Retained, runtime::AnyClass};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGColorSpace, CGContext, CGDirectDisplayID,
    CGDisplayBounds, CGError, CGGetActiveDisplayList, CGImage, CGImageAlphaInfo, CGImageByteOrderInfo,
    CGMainDisplayID,
};
use objc2_foundation::{NSArray, NSError};
use objc2_screen_capture_kit::{
    SCContentFilter, SCScreenshotManager, SCShareableContent, SCStreamConfiguration,
};
use std::{
    sync::{Mutex, PoisonError, mpsc::channel},
    time::{Duration, Instant},
};

/// How long macOS is given to answer.
const PATIENCE: Duration = Duration::from_secs(3);

fn screens() -> Vec<(CGDirectDisplayID, Area)> {
    let mut ids = [0; 16];
    let mut count = 0;
    // SAFETY: at most as many numbers as there is room for are written.
    let told = unsafe { CGGetActiveDisplayList(ids.len() as u32, ids.as_mut_ptr(), &mut count) };
    if told != CGError::Success {
        return Vec::new();
    }
    let main = CGMainDisplayID();
    let mut found: Vec<_> = ids[..count as usize]
        .iter()
        .map(|&id| (id, area(CGDisplayBounds(id))))
        .collect();
    found.sort_by_key(|(id, area)| (*id != main, area.x, area.y));
    found
}

pub fn displays() -> Vec<Display> {
    screens()
        .into_iter()
        .map(|(_, area)| Display { area, scale: 1. })
        .collect()
}

/// What is taken of a screen: all but the application's own windows.
struct Seen {
    screen: CGDirectDisplayID,
    filter: Retained<SCContentFilter>,
}

// SAFETY: it is only made and read, never changed, and used by one thread at
// a time, under the lock below.
unsafe impl Send for Seen {}

/// Asking macOS what there is to see takes longer than taking it: what was
/// told is kept for as long as it works.
static KEPT: Mutex<Vec<Seen>> = Mutex::new(Vec::new());

fn failed(error: *mut NSError) -> String {
    // SAFETY: macOS gives an error that lives for the time of the call, or
    // none.
    unsafe { error.as_ref() }.map_or_else(
        || "macOS gave nothing".into(),
        |error| error.localizedDescription().to_string(),
    )
}

/// What there is to see on `screen`, and whether the application's own
/// windows are known to be left out of it for good.
fn seen(screen: CGDirectDisplayID) -> Result<(Seen, bool), String> {
    let (answer, answered) = channel();
    let told = RcBlock::new(move |content: *mut SCShareableContent, error: *mut NSError| {
        // SAFETY: the content lives for the time of the call, or is none.
        let Some(content) = (unsafe { content.as_ref() }) else {
            let _ = answer.send(Err(failed(error)));
            return;
        };
        // SAFETY: each only reads what was given.
        let found = unsafe {
            let ours: Vec<_> = content
                .applications()
                .iter()
                .filter(|app| super::is_ours(app.processID()))
                .collect();
            content
                .displays()
                .iter()
                .find(|display| display.displayID() == screen)
                .map(|display| {
                    let filter = SCContentFilter::initWithDisplay_excludingApplications_exceptingWindows(
                        SCContentFilter::alloc(),
                        &display,
                        &NSArray::from_retained_slice(&ours),
                        &NSArray::new(),
                    );
                    (Seen { screen, filter }, !ours.is_empty())
                })
        };
        let _ = answer.send(found.ok_or_else(|| "that screen is gone".into()));
    });
    // SAFETY: the block is kept by macOS until it was called.
    unsafe {
        SCShareableContent::getShareableContentExcludingDesktopWindows_onScreenWindowsOnly_completionHandler(
            false, false, &told,
        );
    }
    answered
        .recv_timeout(PATIENCE)
        .unwrap_or_else(|_| Err("macOS didn't answer".into()))
}

/// Takes `part` of `screen`, with so many pixels for each point.
fn take(seen: &Seen, part: Area, screen: Area, sharp: usize) -> Result<Pixels, String> {
    let (width, height) = (part.width as usize * sharp, part.height as usize * sharp);
    let (answer, answered) = channel();
    let taken = RcBlock::new(move |image: *mut CGImage, error: *mut NSError| {
        // SAFETY: the picture lives for the time of the call, or is none.
        let pixels = match unsafe { image.as_ref() } {
            Some(image) => read(image, width, height),
            None => Err(failed(error)),
        };
        let _ = answer.send(pixels);
    });
    // SAFETY: what is asked is whole, and the block is kept by macOS until it
    // was called.
    unsafe {
        let wanted = SCStreamConfiguration::new();
        wanted.setWidth(width);
        wanted.setHeight(height);
        wanted.setSourceRect(CGRect::new(
            CGPoint::new(f64::from(part.x - screen.x), f64::from(part.y - screen.y)),
            CGSize::new(f64::from(part.width), f64::from(part.height)),
        ));
        wanted.setShowsCursor(false);
        SCScreenshotManager::captureImageWithFilter_configuration_completionHandler(
            &seen.filter,
            &wanted,
            Some(&taken),
        );
    }
    answered
        .recv_timeout(PATIENCE)
        .unwrap_or_else(|_| Err("macOS didn't answer".into()))
}

/// The picture of the window `id`, that is at `area`, whatever is over it: one
/// pixel for each point.
pub fn of_window(id: u32, area: Area) -> Done<Pixels> {
    if !access::has(Need::Screen) || AnyClass::get(c"SCScreenshotManager").is_none() {
        // Said in full where the whole screen is seen.
        return Err(Trouble("macOS doesn't let the application see that window.".into()));
    }
    let (width, height) = (area.width.max(1) as usize, area.height.max(1) as usize);
    let (answer, answered) = channel();
    let taken = {
        let answer = answer.clone();
        RcBlock::new(move |image: *mut CGImage, error: *mut NSError| {
            // SAFETY: the picture lives for the time of the call, or is none.
            let _ = answer.send(match unsafe { image.as_ref() } {
                Some(image) => read(image, width, height),
                None => Err(failed(error)),
            });
        })
    };
    let told = RcBlock::new(move |content: *mut SCShareableContent, error: *mut NSError| {
        // SAFETY: the content lives for the time of the call, or is none, and
        // what is asked is whole.
        unsafe {
            let Some(content) = content.as_ref() else {
                let _ = answer.send(Err(failed(error)));
                return;
            };
            let all = content.windows();
            let Some(found) = all.iter().find(|one| one.windowID() == id) else {
                let _ = answer.send(Err("that window is gone".into()));
                return;
            };
            let filter =
                SCContentFilter::initWithDesktopIndependentWindow(SCContentFilter::alloc(), &found);
            let wanted = SCStreamConfiguration::new();
            wanted.setWidth(width);
            wanted.setHeight(height);
            wanted.setShowsCursor(false);
            // Else the window is smaller, in the middle of its shadow.
            wanted.setIgnoreShadowsSingleWindow(true);
            SCScreenshotManager::captureImageWithFilter_configuration_completionHandler(
                &filter,
                &wanted,
                Some(&taken),
            );
        }
    });
    // SAFETY: the block is kept by macOS until it was called. One that is
    // covered is wanted too.
    unsafe {
        SCShareableContent::getShareableContentExcludingDesktopWindows_onScreenWindowsOnly_completionHandler(
            true, false, &told,
        );
    }
    answered
        .recv_timeout(PATIENCE)
        .unwrap_or_else(|_| Err("macOS didn't answer".into()))
        .map_err(|why| Trouble(format!("The window can't be seen now: {why}.")))
}

/// The pixels of `image`, from the top down: blue, green, red and nothing.
fn read(image: &CGImage, width: usize, height: usize) -> Result<Pixels, String> {
    let mut bytes = vec![0_u8; width * height * 4];
    let colours = CGColorSpace::new_device_rgb();
    // SAFETY: the picture is drawn within `bytes`, which has four of them for
    // each pixel and outlives the drawing.
    let drawn = unsafe {
        CGBitmapContextCreate(
            bytes.as_mut_ptr().cast(),
            width,
            height,
            8,
            width * 4,
            colours.as_deref(),
            CGImageAlphaInfo::NoneSkipFirst.0 | CGImageByteOrderInfo::Order32Little.0,
        )
    };
    let drawn = drawn.ok_or("there is no room for the picture")?;
    CGContext::draw_image(
        Some(&drawn),
        CGRect::new(
            CGPoint::new(0., 0.),
            CGSize::new(width as f64, height as f64),
        ),
        Some(image),
    );
    drop(drawn);
    Ok(Pixels {
        width: width as u32,
        height: height as u32,
        bytes,
    })
}

/// The pixels of `wanted`, one for each point.
pub fn pixels(wanted: Area) -> Done<Pixels> {
    let (taken, part) = sharp(wanted, 1)?;
    Ok(if part == wanted {
        taken
    } else {
        within(&taken, part, wanted)
    })
}

/// The pixels of the part of `wanted` that is on a screen, so many for each
/// point, and that part.
pub fn sharp(wanted: Area, sharp: usize) -> Done<(Pixels, Area)> {
    if !access::has(Need::Screen) {
        return Err(Trouble(
            "macOS doesn't let the application see the screen. The user has to allow it in System Settings, under Privacy & Security, Screen & System Audio Recording, then start the application again.".into(),
        ));
    }
    if AnyClass::get(c"SCScreenshotManager").is_none() {
        return Err(Trouble("Seeing the screen takes macOS 14 or later.".into()));
    }
    let screens = screens();
    let (id, screen, part) = screens
        .iter()
        .filter_map(|&(id, screen)| Some((id, screen, wanted.within(screen)?)))
        .max_by_key(|(_, _, part)| i64::from(part.width) * i64::from(part.height))
        .ok_or_else(|| Trouble("There is no such part of the screen.".into()))?;
    let start = Instant::now();
    let mut kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
    let known = kept.iter().position(|seen| seen.screen == id);
    let taken = known.map(|at| take(&kept[at], part, screen, sharp));
    let taken = match (known, taken) {
        (_, Some(Ok(taken))) => Ok(taken),
        (known, _) => {
            // What was kept is of a screen that changed, or nothing was.
            if let Some(at) = known {
                kept.remove(at);
            }
            seen(id).and_then(|(seen, whole)| {
                let taken = take(&seen, part, screen, sharp);
                if whole && taken.is_ok() {
                    kept.push(seen);
                }
                taken
            })
        }
    };
    drop(kept);
    let taken = taken.map_err(|why| {
        log::warn!("screen: no picture could be taken: {why}");
        Trouble(format!("The screen can't be seen now: {why}."))
    })?;
    log::debug!("screen: a picture took {:?}", start.elapsed());
    Ok((taken, part))
}

/// `taken`, of `part`, in the middle of nothing: as large as `wanted`.
fn within(taken: &Pixels, part: Area, wanted: Area) -> Pixels {
    let (width, height) = (wanted.width.max(0) as usize, wanted.height.max(0) as usize);
    let mut bytes = vec![0; width * height * 4];
    let (left, top) = ((part.x - wanted.x) as usize, (part.y - wanted.y) as usize);
    let long = part.width as usize * 4;
    for (row, from) in taken.bytes.chunks_exact(long).enumerate() {
        let at = ((top + row) * width + left) * 4;
        bytes[at..at + long].copy_from_slice(from);
    }
    Pixels {
        width: width as u32,
        height: height as u32,
        bytes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_past_the_screen_is_black() {
        let part = Area { x: 0, y: 0, width: 2, height: 1 };
        let wanted = Area { x: -1, y: -1, width: 4, height: 3 };
        let taken = Pixels { width: 2, height: 1, bytes: vec![7; 8] };
        let whole = within(&taken, part, wanted);
        assert_eq!((whole.width, whole.height), (4, 3));
        assert_eq!(whole.bytes.iter().filter(|byte| **byte == 7).count(), 8);
        assert_eq!(whole.bytes[(4 + 1) * 4], 7);
        assert_eq!(whole.bytes[0], 0);
    }

    #[test]
    fn there_is_a_screen_and_the_main_one_starts_at_nothing() {
        let displays = displays();
        // A machine that builds may have none.
        if let Some(first) = displays.first() {
            assert_eq!((first.area.x, first.area.y), (0, 0));
            assert!(first.area.width > 0);
        }
    }
}
