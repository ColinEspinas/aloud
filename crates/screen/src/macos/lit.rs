//! Whether the screen is on, and what keeps it on: a page sleeps with it.

use objc2::{rc::Retained, runtime::ProtocolObject};
use objc2_core_graphics::{CGDisplayIsAsleep, CGMainDisplayID};
use objc2_foundation::{NSActivityOptions, NSObjectProtocol, NSProcessInfo, NSString};

pub fn is_lit() -> bool {
    !CGDisplayIsAsleep(CGMainDisplayID())
}

/// The screen stays on, and the computer awake, for as long as this lives.
pub struct Kept(Retained<ProtocolObject<dyn NSObjectProtocol>>);

/// `None` when the screen is off: it isn't lit for that.
pub fn keep() -> Option<Kept> {
    is_lit().then(|| {
        let needs = NSActivityOptions::IdleDisplaySleepDisabled | NSActivityOptions::IdleSystemSleepDisabled;
        let why = NSString::from_str("An agent works in a page");
        Kept(NSProcessInfo::processInfo().beginActivityWithOptions_reason(needs, &why))
    })
}

impl Drop for Kept {
    fn drop(&mut self) {
        // SAFETY: it is what was given when it began.
        unsafe { NSProcessInfo::processInfo().endActivity(&self.0) };
    }
}
