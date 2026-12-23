//! What keeps it going on a Mac, where no window of it is ever in front and
//! one of them always moves a little.

use gpui::{ActivityGuard, App, Global, WindowBackgroundAppearance, WindowKind, WindowOptions};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

/// A clear window over the others. It is never the active one, and moves as
/// smoothly as one: GPUI would draw it 30 times a second at most, and all of
/// them too where a computer saves its battery.
pub fn over_the_others() -> WindowOptions {
    WindowOptions {
        titlebar: None,
        kind: WindowKind::PopUp,
        focus: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        inactive_frame_interval: None,
        low_power_frame_interval: Some(Duration::from_micros(16_667)),
        ..Default::default()
    }
}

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

/// How smoothly the words of a window came: told in the log once they are
/// there, without what they are.
#[derive(Clone)]
pub struct Coming {
    name: &'static str,
    run: Rc<RefCell<Option<Run>>>,
}

#[derive(Debug, PartialEq)]
struct Run {
    since: Instant,
    last: Instant,
    frames: u32,
    /// The longest from a frame to the next, to draw one, and to wait for the
    /// screen to take it.
    apart: Duration,
    drawing: Duration,
    waiting: Duration,
}

impl Coming {
    /// Without a frame for this long, they are there.
    const OVER: Duration = Duration::from_millis(250);

    pub fn of(name: &'static str) -> Self {
        Self { name, run: Rc::default() }
    }

    /// A frame where words are on their way was drawn, from `began` to now.
    pub fn drew(&self, began: Instant, cx: &mut App) {
        let drawn = Instant::now();
        self.counts(began, drawn);
        let run = self.run.clone();
        // Once the window has given it to the screen.
        cx.defer(move |_| {
            if let Some(run) = &mut *run.borrow_mut() {
                run.waiting = run.waiting.max(drawn.elapsed());
            }
        });
    }

    fn counts(&self, began: Instant, drawn: Instant) {
        let mut run = self.run.borrow_mut();
        let run = run.get_or_insert(Run {
            since: began,
            last: began,
            frames: 0,
            apart: Duration::ZERO,
            drawing: Duration::ZERO,
            waiting: Duration::ZERO,
        });
        run.frames += 1;
        run.apart = run.apart.max(began.saturating_duration_since(run.last));
        run.drawing = run.drawing.max(drawn.saturating_duration_since(began));
        run.last = began;
    }

    /// Tells of it once they are there.
    pub fn tells(&self, now: Instant, cx: &App) {
        if let Some(told) = self.told(now) {
            log::info!("{told}, power {:?}, heat {:?}", cx.power_mode(), cx.thermal_state());
        }
    }

    fn told(&self, now: Instant) -> Option<String> {
        let mut run = self.run.borrow_mut();
        let Run { since, last, frames, apart, drawing, waiting } =
            run.take_if(|run| now.saturating_duration_since(run.last) >= Self::OVER)?;
        let lasted = last.saturating_duration_since(since);
        // A word alone says nothing.
        (frames > 8).then(|| {
            let millis = |long: Duration| long.as_secs_f32() * 1000.;
            format!(
                "{}: words came for {:.0} ms in {frames} frames, {:.1} ms apart, {:.1} at the most, \
                 drawn in {:.1} ms and waited for in {:.1} at the most",
                self.name,
                millis(lasted),
                millis(lasted) / (frames - 1) as f32,
                millis(apart),
                millis(drawing),
                millis(waiting),
            )
        })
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_over_the_others_is_drawn_under_60_times_a_second() {
        let options = over_the_others();
        let limits =
            [options.inactive_frame_interval, options.low_power_frame_interval, options.thermal_frame_interval];
        for limit in limits.into_iter().flatten() {
            assert!(limit <= Duration::from_micros(16_667), "{limit:?}");
        }
    }

    #[test]
    fn how_the_words_came_is_told_once_they_are_there() {
        let start = Instant::now();
        let later = |millis: u64| start + Duration::from_millis(millis);
        let coming = Coming::of("pill");
        for frame in 0..20 {
            // One of them came late.
            let began = later(frame * 8 + if frame >= 10 { 30 } else { 0 });
            coming.counts(began, began + Duration::from_millis(2));
            assert_eq!(coming.told(began), None);
        }
        let told = coming.told(later(182 + 250)).expect("it is over");
        assert!(told.contains("182 ms in 20 frames") && told.contains("38.0 at the most"), "{told}");
        assert_eq!(coming.told(later(900)), None);
    }
}
