//! What macOS asks the user before it lets an application do it.

use super::Need;
use block2::RcBlock;
use objc2::{class, msg_send, runtime::Bool};
use objc2_application_services::{
    AXIsProcessTrusted, AXIsProcessTrustedWithOptions, kAXTrustedCheckOptionPrompt,
};
use objc2_core_foundation::{CFBoolean, CFDictionary};
use objc2_foundation::NSString;
use std::{
    process::Command,
    sync::atomic::{AtomicBool, Ordering},
};

#[link(name = "AVFoundation", kind = "framework")]
unsafe extern "C" {
    static AVMediaTypeAudio: &'static NSString;
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGPreflightScreenCaptureAccess() -> bool;
    fn CGRequestScreenCaptureAccess() -> bool;
}

/// How the user answered for the microphone: not yet, no and yes are 0, 2
/// and 3, and 1 is that someone else decides for this Mac.
fn microphone() -> isize {
    // SAFETY: the class takes this name, and gives a number.
    unsafe {
        msg_send![class!(AVCaptureDevice), authorizationStatusForMediaType: AVMediaTypeAudio]
    }
}

pub fn has(need: Need) -> bool {
    match need {
        Need::Microphone => microphone() == 3,
        // SAFETY: each only gives an answer.
        Need::Screen => unsafe { CGPreflightScreenCaptureAccess() },
        // SAFETY: the same.
        Need::Acting => unsafe { AXIsProcessTrusted() },
    }
}

pub fn refused(need: Need) -> bool {
    need == Need::Microphone && microphone() == 1
}

/// Whether they said no to macOS itself, which only tells it of the microphone.
pub fn denied(need: Need) -> bool {
    need == Need::Microphone && microphone() == 2
}

/// Forgets what was allowed to a former version. macOS knows one that isn't
/// signed by a developer it knows by its very bytes: a new version is
/// another to it, which it shows as allowed and doesn't let do anything.
fn forget(service: &str) {
    let Some(name) = std::env::var_os("ALOUD_BUNDLE").or_else(bundle) else {
        return;
    };
    let _ = Command::new("/usr/bin/tccutil").arg("reset").arg(service).arg(name).output();
}

/// What macOS knows the application by, when it is started as one.
fn bundle() -> Option<std::ffi::OsString> {
    let name = objc2_foundation::NSBundle::mainBundle().bundleIdentifier()?;
    Some(name.to_string().into())
}

pub fn ask(need: Need) {
    // Once for each start: the user may be in the middle of allowing it.
    static SCREEN: AtomicBool = AtomicBool::new(false);
    static ACTING: AtomicBool = AtomicBool::new(false);
    match need {
        Need::Microphone => {
            // It was no, or it was yes to a former version: only once that is
            // forgotten does macOS ask again.
            if microphone() == 2 {
                forget("Microphone");
            }
            let told = RcBlock::new(|_: Bool| {});
            // SAFETY: the block is kept by macOS until it was called.
            unsafe {
                let _: () = msg_send![
                    class!(AVCaptureDevice),
                    requestAccessForMediaType: AVMediaTypeAudio,
                    completionHandler: &*told
                ];
            }
        }
        Need::Screen => {
            if !SCREEN.swap(true, Ordering::Relaxed) {
                forget("ScreenCapture");
            }
            // SAFETY: it only asks.
            unsafe { CGRequestScreenCaptureAccess() };
        }
        Need::Acting => {
            if !ACTING.swap(true, Ordering::Relaxed) {
                forget("Accessibility");
            }
            // SAFETY: the name is macOS's own, and takes yes or no.
            unsafe {
                let asks = CFDictionary::from_slices(
                    &[kAXTrustedCheckOptionPrompt],
                    &[CFBoolean::new(true)],
                );
                AXIsProcessTrustedWithOptions(Some(asks.as_opaque()));
            }
        }
    }
}

pub fn show(need: Need) {
    let page = match need {
        Need::Microphone => "Privacy_Microphone",
        Need::Screen => "Privacy_ScreenCapture",
        Need::Acting => "Privacy_Accessibility",
    };
    let address = format!("x-apple.systempreferences:com.apple.preference.security?{page}");
    if let Err(error) = Command::new("/usr/bin/open").arg(address).spawn() {
        log::warn!("the settings of macOS couldn't be opened: {error}");
    }
}
