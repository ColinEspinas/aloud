//! Watches that the thread of the windows does what it is given, on a Mac.

use std::{
    ffi::c_void,
    process::Command,
    ptr::null_mut,
    sync::atomic::{AtomicU64, Ordering},
    thread::sleep,
    time::{Duration, Instant},
};

/// How often it is given something to do.
const BEAT: Duration = Duration::from_millis(40);
/// Without an answer for that long, it is held up.
const HELD: Duration = Duration::from_millis(250);

unsafe extern "C" {
    static _dispatch_main_q: c_void;
    fn dispatch_async_f(queue: *const c_void, with: *mut c_void, work: extern "C" fn(*mut c_void));
}

static BEATS: AtomicU64 = AtomicU64::new(0);

extern "C" fn beats(_: *mut c_void) {
    BEATS.fetch_add(1, Ordering::Relaxed);
}

/// Tells once a second how long it takes at the most, and where the thread
/// is when that is too long, when `how` wants a sample.
pub fn watch(how: String) {
    std::thread::spawn(move || {
        let (mut given, mut longest, mut said) = (0, Duration::ZERO, Instant::now());
        let (mut last, mut held) = (Instant::now(), false);
        loop {
            sleep(BEAT);
            let long = last.elapsed();
            if BEATS.load(Ordering::Relaxed) == given {
                longest = longest.max(long.saturating_sub(BEAT));
                (last, held) = (Instant::now(), false);
                given += 1;
                // SAFETY: the queue is the system's, and nothing is given
                // with it.
                unsafe { dispatch_async_f(&raw const _dispatch_main_q, null_mut(), beats) };
            } else if long > HELD && !held {
                held = true;
                if how.contains("sample") {
                    let file = format!("trial/held-{}-{given}.txt", std::process::id());
                    let _ = Command::new("/usr/bin/sample")
                        .args([&std::process::id().to_string(), "1", "-file", &file])
                        .output();
                }
            }
            if said.elapsed() >= Duration::from_secs(1) {
                log::info!("queue: {} ms at the most", longest.as_millis());
                (longest, said) = (Duration::ZERO, Instant::now());
            }
        }
    });
}
