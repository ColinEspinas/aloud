//! What the system would do to an application it takes for one nobody uses:
//! no window of it is ever in front.
//!
//! macOS lets the timers of such a one come seconds late, to spare the
//! battery: the pill would freeze, and the agent's pointer with it.

use gpui::{App, BackgroundExecutor, Global};
use std::{
    cell::Cell,
    time::{Duration, Instant},
};

/// What is done about it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct How {
    /// The system is told that the user is at work with it.
    told: bool,
    /// And that it can't wait.
    pressing: bool,
    /// What it draws goes by timers that are to be on time.
    strict: bool,
}

impl How {
    const ALL: Self = Self {
        told: true,
        pressing: true,
        strict: true,
    };

    /// Pictures are also taken without some of it, to see what each does.
    #[cfg(feature = "pictures")]
    fn is() -> Self {
        std::env::var("ALOUD_AWAKE").map_or(Self::ALL, |how| Self {
            told: how.contains("told"),
            pressing: how.contains("pressing"),
            strict: how.contains("strict"),
        })
    }

    #[cfg(not(feature = "pictures"))]
    fn is() -> Self {
        Self::ALL
    }
}

/// Held for as long as it runs.
struct Awake {
    _held: system::Held,
}

impl Global for Awake {}

/// Has the system leave it alone. The computer still goes to sleep when
/// nobody is at it.
pub fn stay(cx: &mut App) {
    let how = How::is();
    log::debug!("awake: {how:?}");
    if how.told {
        let held = system::hold(how.pressing, cx);
        cx.set_global(Awake { _held: held });
    }
}

/// The time between two looks of what is shown.
pub struct Clock {
    executor: BackgroundExecutor,
    strict: Option<system::Strict>,
    due: Instant,
}

impl Clock {
    pub fn new(executor: BackgroundExecutor) -> Self {
        Self {
            executor,
            strict: How::is().strict.then(system::Strict::new).flatten(),
            due: Instant::now(),
        }
    }

    /// Waits for `long` from now.
    pub fn after(&mut self, long: Duration) -> impl Future<Output = ()> + Unpin + '_ {
        self.due = Instant::now() + long;
        match &mut self.strict {
            Some(strict) => futures::future::Either::Left(strict.after(long)),
            None => futures::future::Either::Right(self.executor.timer(long)),
        }
    }

    /// How late it is, once it was waited for.
    pub fn late(&self) -> Duration {
        Instant::now().saturating_duration_since(self.due)
    }
}

#[cfg(target_os = "macos")]
mod system {
    use dispatch2::{
        _dispatch_source_type_timer, DispatchObject as _, DispatchQueue, DispatchRetained,
        DispatchSource, DispatchTime, GlobalQueueIdentifier, DispatchQoS,
        dispatch_source_timer_flags_t,
    };
    use futures::{
        StreamExt as _,
        channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded},
        future::FutureExt as _,
    };
    use gpui::App;
    use objc2::{rc::Retained, runtime::ProtocolObject};
    use objc2_foundation::{NSActivityOptions, NSObjectProtocol, NSProcessInfo, NSString};
    use std::{ffi::c_void, time::Duration};

    pub struct Held(Retained<ProtocolObject<dyn NSObjectProtocol>>);

    impl Drop for Held {
        fn drop(&mut self) {
            // SAFETY: it is what macOS gave for what was begun, given back
            // once.
            unsafe { NSProcessInfo::processInfo().endActivity(&self.0) };
        }
    }

    pub fn hold(pressing: bool, _: &App) -> Held {
        let mut what = NSActivityOptions::UserInitiatedAllowingIdleSystemSleep;
        if pressing {
            what |= NSActivityOptions::LatencyCritical;
        }
        let why = NSString::from_str("It listens, and shows what the agent does");
        Held(NSProcessInfo::processInfo().beginActivityWithOptions_reason(what, &why))
    }

    /// A timer macOS keeps on time, whatever else it makes wait.
    pub struct Strict {
        source: DispatchRetained<DispatchSource>,
        rings: UnboundedReceiver<()>,
    }

    /// How late it may be, in nanoseconds.
    const LEEWAY: u64 = 1_000_000;
    const ONCE: u64 = u64::MAX;

    extern "C" fn rings(to: *mut c_void) {
        // SAFETY: it is what it was made with, which lives until `gone`.
        let to = unsafe { &*to.cast::<UnboundedSender<()>>() };
        let _ = to.unbounded_send(());
    }

    extern "C" fn gone(to: *mut c_void) {
        // SAFETY: macOS calls it once, after the last ring.
        drop(unsafe { Box::from_raw(to.cast::<UnboundedSender<()>>()) });
    }

    impl Strict {
        pub fn new() -> Option<Self> {
            let (to, rings_of) = unbounded::<()>();
            let queue = DispatchQueue::global_queue(GlobalQueueIdentifier::QualityOfService(
                DispatchQoS::UserInteractive,
            ));
            // SAFETY: the kind is macOS's own, and takes these; what is given
            // as its context lives until it is cancelled.
            let source = unsafe {
                let source = DispatchSource::new(
                    (&raw const _dispatch_source_type_timer).cast_mut(),
                    0,
                    dispatch_source_timer_flags_t::DISPATCH_TIMER_STRICT.0 as usize,
                    Some(&queue),
                );
                source.set_context(Box::into_raw(Box::new(to)).cast());
                source
            };
            source.set_event_handler_f(rings);
            source.set_cancel_handler_f(gone);
            source.set_timer(DispatchTime::FOREVER, ONCE, LEEWAY);
            source.activate();
            Some(Self {
                source,
                rings: rings_of,
            })
        }

        pub fn after(&mut self, long: Duration) -> impl Future<Output = ()> + Unpin + '_ {
            // One that came once nobody waited for it any more.
            while self.rings.try_recv().is_ok() {}
            let when = DispatchTime::NOW.time(long.as_nanos() as i64);
            self.source.set_timer(when, ONCE, LEEWAY);
            self.rings.next().map(|_| ())
        }
    }

    impl Drop for Strict {
        fn drop(&mut self) {
            self.source.cancel();
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod system {
    use gpui::App;
    use std::time::Duration;

    pub type Held = gpui::ActivityGuard;

    pub fn hold(_: bool, cx: &App) -> Held {
        cx.background_executor().prevent_app_nap("It listens, and shows what the agent does")
    }

    /// Only macOS has them come late.
    pub enum Strict {}

    impl Strict {
        pub fn new() -> Option<Self> {
            None
        }

        pub fn after(&mut self, _: Duration) -> std::future::Ready<()> {
            match *self {}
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
