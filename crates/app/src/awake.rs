//! What keeps it going on a Mac, where no window of it is ever in front and
//! one of them always moves a little.

use gpui::{ActivityGuard, App, Global};
use std::{
    cell::Cell,
    time::{Duration, Instant},
};

/// Held for as long as it runs.
struct Awake {
    _held: ActivityGuard,
}

impl Global for Awake {}

/// Has the system neither slow it down behind the others nor leave what it
/// has to do for later. The computer still goes to sleep when nobody is at
/// it.
pub fn stay(cx: &mut App) {
    let held = cx.background_executor().prevent_app_nap("It listens, and shows what the agent does");
    cx.set_global(Awake { _held: held });
    #[cfg(target_os = "macos")]
    queue::follow();
}

#[cfg(target_os = "macos")]
mod queue {
    //! What the thread of the windows is given to do, which macOS forgets
    //! for as long as a window is drawn without a rest.
    //!
    //! A frame waits for the screen to be done with one before it, which
    //! takes until the next is due: macOS turns to that one, again and again,
    //! and only comes to the rest after about five seconds. All stood still
    //! but the ball. So the queue is emptied at each turn, between two
    //! frames.

    use std::{
        ffi::c_void,
        ptr::{null, null_mut},
    };

    /// Before it looks at what came: at each turn, busy or not.
    const BEFORE_SOURCES: usize = 1 << 2;

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        static kCFRunLoopCommonModes: *const c_void;
        fn CFRunLoopGetMain() -> *mut c_void;
        fn CFRunLoopObserverCreate(
            with: *const c_void,
            when: usize,
            repeats: u8,
            order: isize,
            call: extern "C" fn(*mut c_void, usize, *mut c_void),
            context: *mut c_void,
        ) -> *mut c_void;
        fn CFRunLoopAddObserver(which: *mut c_void, observer: *mut c_void, mode: *const c_void);
    }

    unsafe extern "C" {
        /// What macOS itself empties the queue with. It does nothing when the
        /// queue is empty, or is being emptied already.
        fn _dispatch_main_queue_callback_4CF(message: *mut c_void);
    }

    extern "C" fn turns(_: *mut c_void, _: usize, _: *mut c_void) {
        // SAFETY: the main loop calls this, on the thread the queue is of.
        unsafe { _dispatch_main_queue_callback_4CF(null_mut()) };
    }

    pub fn follow() {
        // To see how it goes without.
        #[cfg(feature = "pictures")]
        if std::env::var("ALOUD_HELD").is_ok_and(|how| how.contains("without")) {
            return;
        }
        // SAFETY: the main loop keeps the observer for as long as the program
        // runs, and nothing is given with it.
        unsafe {
            let observer = CFRunLoopObserverCreate(null(), BEFORE_SOURCES, 1, 0, turns, null_mut());
            CFRunLoopAddObserver(CFRunLoopGetMain(), observer, kCFRunLoopCommonModes);
        }
    }
}

/// Counts the frames of a window, told once a second while it draws: for
/// what isn't smooth to be found in the log.
pub struct Frames {
    name: &'static str,
    since: Cell<Option<Instant>>,
    last: Cell<Option<Instant>>,
    drawn: Cell<u32>,
    longest: Cell<Duration>,
}

impl Frames {
    /// Two frames further apart aren't of the same movement.
    const APART: Duration = Duration::from_millis(250);

    pub fn of(name: &'static str) -> Self {
        Self {
            name,
            since: Cell::default(),
            last: Cell::default(),
            drawn: Cell::default(),
            longest: Cell::default(),
        }
    }

    /// One is drawn at `now`.
    pub fn drawn(&self, now: Instant) {
        if !log::log_enabled!(log::Level::Debug) {
            return;
        }
        let gap = self.last.replace(Some(now)).map(|last| now.saturating_duration_since(last));
        let since = match (self.since.get(), gap) {
            (Some(since), Some(gap)) if gap < Self::APART => {
                self.longest.set(self.longest.get().max(gap));
                since
            }
            _ => {
                self.drawn.set(0);
                self.longest.set(Duration::ZERO);
                self.since.set(Some(now));
                now
            }
        };
        self.drawn.set(self.drawn.get() + 1);
        let lasted = now.saturating_duration_since(since);
        if lasted >= Duration::from_secs(1) {
            log::debug!(
                "{}: {:.0} frames a second, {} ms between two at the most",
                self.name,
                f64::from(self.drawn.get() - 1) / lasted.as_secs_f64(),
                self.longest.get().as_millis()
            );
            self.drawn.set(1);
            self.longest.set(Duration::ZERO);
            self.since.set(Some(now));
        }
    }
}
