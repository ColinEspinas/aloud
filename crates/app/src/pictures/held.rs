//! Watches that the thread of the windows does what it is given, on a Mac:
//! where it is when it doesn't, and what has it go on.

use gpui::App;
use std::{
    ffi::c_void,
    process::Command,
    ptr::{null, null_mut},
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
    thread::sleep,
    time::{Duration, Instant},
};

/// How often it is given something to do.
const BEAT: Duration = Duration::from_millis(40);
/// Without an answer for that long, it is held up.
const HELD: Duration = Duration::from_millis(500);
/// How long it is left so before something is done about it.
const LEFT: Duration = Duration::from_millis(1500);

#[repr(C)]
struct Context {
    version: isize,
    info: *mut c_void,
    unused: [*const c_void; 7],
    perform: extern "C" fn(*mut c_void),
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFRunLoopCommonModes: *const c_void;
    fn CFRunLoopGetMain() -> *mut c_void;
    fn CFRunLoopWakeUp(which: *mut c_void);
    fn CFRunLoopAddSource(which: *mut c_void, source: *mut c_void, mode: *const c_void);
    fn CFRunLoopSourceCreate(
        with: *const c_void,
        order: isize,
        context: *mut Context,
    ) -> *mut c_void;
    fn CFRunLoopSourceSignal(source: *mut c_void);
}

unsafe extern "C" {
    static _dispatch_main_q: c_void;
    fn dispatch_async_f(queue: *const c_void, with: *mut c_void, work: extern "C" fn(*mut c_void));
    fn _dispatch_main_queue_callback_4CF(message: *mut c_void);
}

static BEATS: AtomicU64 = AtomicU64::new(0);
static LOOPS: AtomicU64 = AtomicU64::new(0);
static EMPTIES: AtomicBool = AtomicBool::new(false);

extern "C" fn beats(_: *mut c_void) {
    BEATS.fetch_add(1, Ordering::Relaxed);
}

extern "C" fn nothing(_: *mut c_void) {}

/// The run loop goes round: it empties the queue itself, when asked.
extern "C" fn goes_round(_: *mut c_void) {
    LOOPS.fetch_add(1, Ordering::Relaxed);
    if EMPTIES.swap(false, Ordering::Relaxed) {
        // SAFETY: it is on the thread of the windows, and does nothing when
        // the queue is being emptied already.
        unsafe { _dispatch_main_queue_callback_4CF(null_mut()) };
    }
}

pub fn watch(how: String, _: &App) {
    // SAFETY: the context is read during the call; what is made is kept for
    // as long as the program runs.
    let source = unsafe {
        let mut context = Context {
            version: 0,
            info: null_mut(),
            unused: [null(); 7],
            perform: goes_round,
        };
        let source = CFRunLoopSourceCreate(null(), 0, &mut context);
        CFRunLoopAddSource(CFRunLoopGetMain(), source, kCFRunLoopCommonModes);
        source as usize
    };
    std::thread::spawn(move || look(&how, source));
}

fn look(how: &str, source: usize) {
    let (mut given, mut held, mut sampled) = (0, None::<Instant>, 0);
    let (mut last, mut done) = (Instant::now(), None::<Instant>);
    loop {
        sleep(BEAT);
        let answered = BEATS.load(Ordering::Relaxed);
        let now = Instant::now();
        if answered == given {
            if let Some(since) = held.take() {
                log::info!(
                    "queue: held up for {} ms, went on {:?} after what was done",
                    since.elapsed().as_millis(),
                    done.map(|done| done.elapsed())
                );
            }
            (last, done) = (now, None);
            given += 1;
            // SAFETY: the queue is the system's, and nothing is given with it.
            unsafe { dispatch_async_f(&raw const _dispatch_main_q, null_mut(), beats) };
            continue;
        }
        let long = now - last;
        if long < HELD {
            continue;
        }
        if held.is_none() {
            held = Some(last);
            let rounds = LOOPS.load(Ordering::Relaxed);
            // SAFETY: both live for as long as the program runs.
            unsafe {
                CFRunLoopSourceSignal(source as *mut c_void);
                if how.contains("sample") {
                    sampled += 1;
                    let file = format!("trial/held-{}-{sampled}.txt", std::process::id());
                    let _ = Command::new("/usr/bin/sample")
                        .args([&std::process::id().to_string(), "1", "-file", &file])
                        .output();
                }
            }
            log::info!(
                "queue: held up, the loop went round {} times since",
                LOOPS.load(Ordering::Relaxed) - rounds
            );
        }
        if long >= LEFT && done.is_none() {
            done = Some(Instant::now());
            // SAFETY: as above.
            unsafe {
                let main = CFRunLoopGetMain();
                if how.contains("wakes") {
                    CFRunLoopWakeUp(main);
                } else if how.contains("gives") {
                    dispatch_async_f(&raw const _dispatch_main_q, null_mut(), nothing);
                } else if how.contains("empties") {
                    EMPTIES.store(true, Ordering::Relaxed);
                    CFRunLoopSourceSignal(source as *mut c_void);
                    CFRunLoopWakeUp(main);
                } else {
                    done = None;
                }
            }
        }
    }
}
