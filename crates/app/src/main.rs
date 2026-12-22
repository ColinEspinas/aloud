//! Talk with an agent that sees the screen and acts on it: a pill over the
//! other windows, which listens, says what is being done and asks for what
//! needs a yes.
//!
//! `--profile <folder>` runs a copy for trying, which keeps everything in
//! that folder, and `--silent` one with neither microphone nor speakers.

// No terminal window alongside it, outside development.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod ball;
mod home;
#[cfg(target_os = "macos")]
mod menus;
mod motion;
mod native;
mod orb;
mod overlay;
mod permissions;
mod pill;
#[cfg(feature = "pictures")]
mod pictures;
mod preferences;
mod secret;
mod shortcut;
mod words;

use home::{Home, Start};
use std::{fs, io::Write as _, path::PathBuf, process::ExitCode, sync::OnceLock};

/// Where the log is kept, for a user to say what went wrong: outside
/// development, there is no terminal.
static KEPT: OnceLock<fs::File> = OnceLock::new();

struct Log;

impl log::Log for Log {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.level() <= log::max_level()
    }

    fn log(&self, record: &log::Record) {
        if self.enabled(record.metadata()) {
            let line = format!("{:5} {}\n", record.level(), record.args());
            // With no terminal, there is nowhere to write to.
            let _ = std::io::stderr().write_all(line.as_bytes());
            if let Some(mut kept) = KEPT.get() {
                let _ = kept.write_all(line.as_bytes());
            }
        }
    }

    fn flush(&self) {}
}

fn main() -> ExitCode {
    let level = match std::env::var("ALOUD_LOG").as_deref() {
        Ok("debug") => log::LevelFilter::Debug,
        Ok("info") => log::LevelFilter::Info,
        _ => log::LevelFilter::Warn,
    };
    if log::set_logger(&Log).is_ok() {
        log::set_max_level(level);
    }

    #[cfg(feature = "pictures")]
    if let Some(folder) = after("--pictures") {
        pictures::take(folder);
        return ExitCode::SUCCESS;
    }

    #[cfg(feature = "pictures")]
    if let Some(seconds) = after("--live") {
        pictures::live(seconds.to_string_lossy().parse().unwrap_or(10));
        return ExitCode::SUCCESS;
    }

    let tried = after("--profile");
    let trying = tried.is_some();
    let Some(folder) = tried.or_else(|| Some(dirs::data_local_dir()?.join(words::NAME))) else {
        log::error!("the user has no folder for the application to keep its files in");
        return ExitCode::FAILURE;
    };
    // Held for as long as it runs: two would answer each other.
    let held = fs::create_dir_all(&folder)
        .and_then(|()| fs::File::create(folder.join("lock")))
        .map(|lock| lock.try_lock().map(|()| lock));
    let _lock = match held {
        Ok(Ok(lock)) => lock,
        Ok(Err(_)) => {
            log::warn!("it runs already: it is asked to show itself");
            let _ = fs::write(folder.join(home::DOOR), "");
            return ExitCode::SUCCESS;
        }
        Err(error) => {
            log::error!("{} can't be written: {error}", folder.display());
            return ExitCode::FAILURE;
        }
    };
    if let Ok(log) = fs::File::create(folder.join("log.txt")) {
        let _ = KEPT.set(log);
    }
    let start = Start {
        folder,
        trying,
        silent: std::env::args().any(|argument| argument == "--silent"),
    };
    let application = gpui_platform::application().with_assets(fndn::Assets);
    #[cfg(target_os = "macos")]
    menus::bring_back(&application);
    application.run(move |cx| {
        fndn::init(cx);
        let settings = home::settings(&start.folder);
        home::apply_theme(&settings, cx);
        #[cfg(target_os = "macos")]
        menus::first(settings.manner.language, cx);
        // Nothing is heard nor seen before the user allows it.
        if screen::access::ASKED && !start.silent && permissions::wait(&start.folder) {
            permissions::open(start.folder, settings.manner.language, false, cx);
            return;
        }
        match Home::open(&start, settings, cx) {
            Ok(home) => {
                #[cfg(target_os = "macos")]
                menus::whole(&home, cx);
                overlay::open(&home, cx);
                pill::open(home, cx);
            }
            Err(error) => {
                log::error!("it could not start: {error:#}");
                cx.quit();
            }
        }
    });
    ExitCode::SUCCESS
}

/// What follows `name` among the arguments.
fn after(name: &str) -> Option<PathBuf> {
    let mut arguments = std::env::args_os().skip_while(|argument| argument != name);
    arguments.next()?;
    arguments.next().map(PathBuf::from)
}
