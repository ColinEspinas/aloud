//! What GPUI doesn't do with a window that floats over the others: letting
//! the clicks beside what it shows go through, taking no keyboard, going
//! where it is told in the screens' own pixels.
//!
//! The system tells GPUI of each of these changes as it is made: none can
//! be made while GPUI is at work, in an update. They are made from a task,
//! between two of them.

#[cfg(windows)]
#[path = "native/windows.rs"]
mod system;
#[cfg(target_os = "macos")]
#[path = "native/macos.rs"]
mod system;
#[cfg(not(any(windows, target_os = "macos")))]
#[path = "native/other.rs"]
mod system;

use gpui::App;
use screen::machine::{Area, Point};
use std::path::Path;
pub use system::{Native, drawn_for, lets_another_answer, reduces_motion, screens};
#[cfg(target_os = "macos")]
pub use system::keeps_letters_even;

/// Whether a window between two screens is seen on both. On macOS, where each
/// has its own spaces, it is on the one that has most of it.
pub fn spans() -> bool {
    #[cfg(all(feature = "pictures", windows))]
    if tried::ON_ONE.load(std::sync::atomic::Ordering::Relaxed) {
        return false;
    }
    cfg!(not(target_os = "macos"))
}

/// Whether `program` is in an application macOS knows as one, and not a
/// program started from a terminal: it is the terminal that macOS then lists,
/// and lets see the screen or act.
pub fn is_an_application(program: &Path) -> bool {
    let above = |up: usize| program.ancestors().nth(up);
    above(2).is_some_and(|contents| contents.ends_with("Contents"))
        && above(3).and_then(Path::extension).is_some_and(|is| is == "app")
}

/// Waits for the program `$0` to have ended, since two never run at once, and
/// becomes the one that follows.
#[cfg(any(target_os = "macos", all(test, unix)))]
const AFTER: &str = r#"while kill -0 "$0" 2> /dev/null; do sleep 0.1; done; exec "$@""#;

/// Ends the application, and has the log say what asked for it: when nothing
/// did, it was the system.
pub fn ends(asked: &str, cx: &App) {
    log::info!("it is asked to end: {asked}");
    cx.quit();
}

/// Ends the application and starts it again, as it was started.
pub fn starts_again(cx: &mut App) {
    starts_again_with(std::env::args_os().skip(1).collect(), cx);
}

/// The same, with these `arguments`.
pub fn starts_again_with(mut arguments: Vec<std::ffi::OsString>, cx: &mut App) {
    arguments.retain(|argument| !argument.to_string_lossy().starts_with("-psn_"));
    // GPUI has macOS open it, which opens a program that is in no application
    // in a new terminal: what is allowed is then asked of that one.
    #[cfg(target_os = "macos")]
    if let Ok(program) = std::env::current_exe()
        && !is_an_application(&program)
    {
        use std::os::unix::process::CommandExt as _;
        let follows = std::process::Command::new("/bin/sh")
            .args(["-c", AFTER])
            .arg(std::process::id().to_string())
            .arg(program)
            .args(&arguments)
            .process_group(0)
            .spawn();
        match follows {
            Ok(_) => {
                log::info!("it starts again, from where it was started");
                cx.quit();
            }
            Err(error) => log::error!("it couldn't start again: {error}"),
        }
        return;
    }
    log::info!("it starts again");
    cx.set_restart_arguments(arguments);
    cx.restart();
}

/// Where the user's pointer is.
pub fn pointer() -> Option<Point> {
    #[cfg(all(feature = "pictures", windows))]
    if let Some(hand) = tried::hand() {
        return Some(hand.at);
    }
    system::pointer()
}

/// Whether the main button of the mouse is down.
pub fn pressing() -> bool {
    #[cfg(all(feature = "pictures", windows))]
    if let Some(hand) = tried::hand() {
        return hand.presses;
    }
    system::pressing()
}

/// Whether `key` is down now.
pub fn is_down(key: Key) -> bool {
    #[cfg(all(feature = "pictures", windows))]
    if let Some(hand) = tried::hand() {
        return key == Key::Escape && hand.escapes;
    }
    system::is_down(key)
}

/// A pointer that isn't the user's, for the application to be tried without
/// theirs being touched.
#[cfg(all(feature = "pictures", windows))]
pub mod tried {
    use screen::machine::Point;
    use std::sync::{Mutex, PoisonError, atomic::AtomicBool};

    /// Windows are taken as on one screen at a time, as on macOS.
    pub static ON_ONE: AtomicBool = AtomicBool::new(false);

    #[derive(Clone, Copy, Debug)]
    pub struct Hand {
        pub at: Point,
        pub presses: bool,
        pub escapes: bool,
    }

    static HAND: Mutex<Option<Hand>> = Mutex::new(None);

    pub fn is(hand: Option<Hand>) {
        *HAND.lock().unwrap_or_else(PoisonError::into_inner) = hand;
    }

    pub fn hand() -> Option<Hand> {
        *HAND.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Whether something can be written over the screen here. Where it can't,
/// what is answered in writing is under the pill.
pub const WRITES_ON_SCREEN: bool = cfg!(any(windows, target_os = "macos"));

/// A key looked at while something written is shown, and only then. It isn't
/// taken from the program the user is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Escape,
    Down,
}

/// The system it runs on, and its version when it says it.
pub fn system() -> String {
    #[cfg(target_os = "macos")]
    {
        let told = objc2_foundation::NSProcessInfo::processInfo().operatingSystemVersionString();
        format!("macOS, {told}")
    }
    #[cfg(not(target_os = "macos"))]
    {
        std::env::consts::OS.into()
    }
}

/// A screen, in its own pixels, or in its points on macOS, which counts
/// everything so: there, its scale is one, and isn't how sharp it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Screen {
    pub whole: Area,
    /// What the system's own bars leave.
    pub free: Area,
    pub scale: f32,
    /// What it is told from the others by, the same the next time it is
    /// there.
    pub known: u64,
}

impl Screen {
    /// What it is called in the settings.
    pub fn name(&self) -> String {
        format!("{:016x}", self.known)
    }
}

/// A number for the name the system gives a screen, the same on any day: what
/// the screen is isn't kept.
#[cfg(any(windows, target_os = "macos", test))]
fn known_by(name: &str) -> u64 {
    name.bytes().fold(0xcbf2_9ce4_8422_2325, |known, byte| {
        (known ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_in_an_application_is_told_from_one_of_a_terminal() {
        assert!(is_an_application(Path::new("/Applications/Aloud.app/Contents/MacOS/aloud")));
        assert!(is_an_application(Path::new("/Users/a/aloud/dist/Aloud.app/Contents/MacOS/aloud")));
        for alone in ["/Users/a/aloud/target/release/aloud", "/Users/a/My.app/aloud", "/aloud", "aloud"] {
            assert!(!is_an_application(Path::new(alone)), "{alone}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn what_starts_again_waits_for_the_one_before_and_is_told_the_same() {
        use std::process::Command;
        let mut before = Command::new("sleep").arg("0.6").spawn().expect("it sleeps");
        let began = std::time::Instant::now();
        // Its end is waited for by whoever started it, or it stays there.
        let id = before.id().to_string();
        let ends = std::thread::spawn(move || before.wait());
        let told = Command::new("/bin/sh")
            .args(["-c", AFTER, &id, "/bin/echo", "--profile", "a folder"])
            .output()
            .expect("it follows");
        assert!(began.elapsed().as_millis() >= 500, "it waited {:?}", began.elapsed());
        assert_eq!(String::from_utf8_lossy(&told.stdout), "--profile a folder\n");
        let _ = ends.join();
    }
}
