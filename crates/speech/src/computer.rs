//! What the computer plays, without what this program does: the others in a
//! call, a lecture, a video.
//!
//! It is given on as it comes and never kept, neither here nor in a file.

use sherpa_onnx::LinearResampler;
use std::{
    io,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

#[cfg(target_os = "macos")]
#[path = "computer/macos.rs"]
mod system;
#[cfg(windows)]
#[path = "computer/windows.rs"]
mod system;
/// The other systems have it to come.
#[cfg(not(any(windows, target_os = "macos")))]
mod system {
    use super::{How, Sound};
    use std::sync::atomic::AtomicBool;

    pub(super) const SPEAKERS: bool = false;

    pub(super) fn left_out() -> Option<u32> {
        None
    }

    pub(super) fn listen(_: How, _: &AtomicBool, _: &dyn Fn(Sound)) -> Result<(), String> {
        Err("what the computer plays can't be heard on this system yet".into())
    }
}

/// The samples in a second of what is given on, in one channel.
pub const RATE: u32 = 48_000;

/// What comes of the computer.
#[derive(Clone, Debug, PartialEq)]
pub enum Sound {
    /// What the others play, at [`RATE`].
    Apart(Vec<f32>),
    /// The same with what this program plays in it: older systems give no
    /// better.
    Mixed(Vec<f32>),
    /// It can't be heard, and why. It is tried again.
    Deaf(String),
}

/// How it is heard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum How {
    /// The program that has this process, and no other.
    Program(u32),
    /// Every program but this one.
    Others,
    /// All that the speakers play.
    Speakers,
}

/// How long after it couldn't be heard it is tried again.
const TRIED_AGAIN: Duration = Duration::from_secs(3);

/// The sound of the computer, heard for as long as it is kept.
pub struct Computer(Arc<AtomicBool>);

impl Drop for Computer {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

impl Computer {
    /// Hears the program that has the process `whose`, or every program but
    /// this one: what comes goes to `heard`, on a thread of its own.
    pub fn listen(
        whose: Option<u32>,
        heard: impl Fn(Sound) + Send + 'static,
    ) -> io::Result<Self> {
        Self::start(move |over| {
            while !over.load(Ordering::Relaxed) {
                let how = match whose.or_else(system::left_out) {
                    Some(process) => How::Program(process),
                    None => How::Others,
                };
                let mut why = system::listen(how, over, &heard);
                // The program may be gone, or the system older.
                for how in [Some(How::Others), system::SPEAKERS.then_some(How::Speakers)] {
                    if let (Err(before), Some(how)) = (&why, how) {
                        log::warn!("computer: {how:?} is heard instead: {before}");
                        why = system::listen(how, over, &heard);
                    }
                }
                if let Err(why) = why {
                    heard(Sound::Deaf(why));
                    wait(TRIED_AGAIN, over);
                }
            }
        })
    }

    /// The speakers as they are, all of it let go of, to see that it opens.
    /// `closed` is told once it isn't any more, or when there are none.
    #[cfg(all(test, windows))]
    pub(crate) fn of_the_speakers(closed: std::sync::mpsc::Sender<Result<(), String>>) -> io::Result<Self> {
        Self::start(move |over| {
            let _ = closed.send(system::listen(How::Speakers, over, &|_| ()));
        })
    }

    fn start(run: impl FnOnce(&AtomicBool) + Send + 'static) -> io::Result<Self> {
        let over = Arc::new(AtomicBool::new(false));
        let kept = over.clone();
        std::thread::Builder::new()
            .name("computer".into())
            .spawn(move || run(&kept))?;
        Ok(Self(over))
    }
}

fn wait(lasting: Duration, over: &AtomicBool) {
    let step = Duration::from_millis(100);
    let mut left = lasting;
    while !left.is_zero() && !over.load(Ordering::Relaxed) {
        std::thread::sleep(step.min(left));
        left = left.saturating_sub(step);
    }
}

/// What brings a sound to [`RATE`], when it isn't.
#[cfg_attr(not(target_os = "macos"), expect(dead_code, reason = "Windows gives the rate it is asked for"))]
fn bringing(from: u32) -> Option<LinearResampler> {
    (from != RATE)
        .then(|| LinearResampler::create(from as i32, RATE as i32))
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        sync::mpsc::{RecvTimeoutError, channel},
        time::Instant,
    };

    /// It opens, sound comes at the pace of the clock, even of nothing, and
    /// it closes. How much there is of it is all that is looked at.
    #[test]
    fn the_computer_is_heard_until_it_is_let_go_of() {
        let (told, came) = channel();
        let computer = Computer::listen(None, move |sound| {
            let _ = told.send(match sound {
                Sound::Apart(samples) => Ok(samples.len()),
                Sound::Mixed(samples) => Err(format!("mixed: {}", samples.len())),
                Sound::Deaf(why) => Err(why),
            });
        });
        let Ok(computer) = computer else {
            panic!("no thread");
        };
        let mut heard = 0;
        let Ok(first) = came.recv_timeout(Duration::from_secs(10)) else {
            // The system asks who is in front of it first, and waits: no one
            // is where it is only built.
            return;
        };
        // A machine that only builds may have no sound at all, or an older
        // system.
        if first.is_ok() {
            let began = Instant::now();
            while began.elapsed() < Duration::from_secs(1) {
                if let Ok(Ok(count)) = came.recv_timeout(Duration::from_secs(1)) {
                    heard += count;
                }
            }
            let seconds = heard as f64 / f64::from(RATE);
            assert!((0.7..1.4).contains(&seconds), "{seconds} s came in one");
        }
        drop(computer);
        let closing = Instant::now();
        loop {
            match came.recv_timeout(Duration::from_secs(5)) {
                Err(RecvTimeoutError::Disconnected) => break,
                _ => assert!(closing.elapsed() < Duration::from_secs(5), "it goes on"),
            }
        }
    }
}
