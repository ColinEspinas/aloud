//! Talk with an agent that sees the screen and acts on it: a pill over the
//! other windows, which listens, says what is being done and asks for what
//! needs a yes.
//!
//! `--profile <folder>` runs a copy for trying, which keeps everything in
//! that folder, and `--silent` one with neither microphone nor speakers. It
//! starts itself again with `--resume`, `--muted` or `--listening`, and
//! `--away`, as it was.

// The systems whose turn comes later don't use all of it.
#![cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]

// No terminal window alongside it, outside development.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod awake;
mod ball;
mod choice;
mod dot;
mod home;
#[cfg(any(windows, target_os = "macos"))]
mod icon;
mod legible;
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
mod saying;
mod secret;
mod updating;
mod window;
mod words;

use conversation::settings::Settings;
use gpui::App;
use home::{Home, Start};
use std::{
    fs,
    io::Write as _,
    path::{Path, PathBuf},
    process::ExitCode,
    sync::{LazyLock, OnceLock},
    time::Instant,
};

/// Where the log is kept, for a user to say what went wrong: outside
/// development, there is no terminal.
static KEPT: OnceLock<fs::File> = OnceLock::new();
static STARTED: LazyLock<Instant> = LazyLock::new(Instant::now);

struct Log;

impl log::Log for Log {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.level() <= log::max_level()
    }

    fn log(&self, record: &log::Record) {
        if self.enabled(record.metadata()) {
            let since = STARTED.elapsed().as_secs_f32();
            let line = format!("{since:9.3} {:5} {}\n", record.level(), record.args());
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
    // Asked by the one that runs, which can't know it of itself.
    if std::env::args().nth(1).is_some_and(|argument| argument == screen::access::SEES) {
        return permissions::sees();
    }
    let level = match std::env::var("ALOUD_LOG").as_deref() {
        Ok("debug") => log::LevelFilter::Debug,
        Ok("warn") => log::LevelFilter::Warn,
        // Nothing of what the user says, writes or sees is told at this one.
        _ => log::LevelFilter::Info,
    };
    if log::set_logger(&Log).is_ok() {
        log::set_max_level(level);
    }

    #[cfg(target_os = "macos")]
    native::keeps_letters_even();

    #[cfg(feature = "pictures")]
    if let Some(folder) = after("--pictures") {
        let _ = fs::create_dir_all(&folder);
        if let Ok(log) = fs::File::create(folder.join("log.txt")) {
            let _ = KEPT.set(log);
        }
        pictures::take(folder);
        return ExitCode::SUCCESS;
    }

    #[cfg(feature = "pictures")]
    if let Some(folder) = after("--written") {
        let requests = std::env::args().skip_while(|argument| argument != "--written").skip(2);
        if let Ok(log) = fs::File::create(folder.join("log.txt")) {
            let _ = KEPT.set(log);
        }
        pictures::written(folder, requests.collect());
        return ExitCode::SUCCESS;
    }

    #[cfg(all(feature = "pictures", windows))]
    if let Some(folder) = after("--dragged") {
        if let Ok(log) = fs::File::create(folder.join("log.txt")) {
            let _ = KEPT.set(log);
        }
        pictures::dragged(folder);
        return ExitCode::SUCCESS;
    }

    #[cfg(feature = "pictures")]
    if let Some(folder) = after("--chosen") {
        pictures::chosen(folder);
        return ExitCode::SUCCESS;
    }

    #[cfg(feature = "pictures")]
    if let Some(folder) = after("--whole") {
        if let Ok(log) = fs::File::create(folder.join("log.txt")) {
            let _ = KEPT.set(log);
        }
        pictures::whole(folder);
        return ExitCode::SUCCESS;
    }

    #[cfg(feature = "pictures")]
    if let Some(seconds) = after("--live") {
        pictures::live(seconds.to_string_lossy().parse().unwrap_or(10));
        return ExitCode::SUCCESS;
    }

    if let Err(why) = started_well(std::env::args().skip(1), cfg!(debug_assertions)) {
        log::error!("{why}");
        return ExitCode::FAILURE;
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
        .map(updating::holds);
    let _lock = match held {
        Ok(Ok(lock)) => lock,
        Ok(Err(_)) => {
            log::warn!("it runs already: it is asked to show itself");
            // Whoever starts a program may be answered by it, and by no other.
            native::lets_another_answer();
            let _ = fs::write(folder.join(home::DOOR), "");
            return ExitCode::SUCCESS;
        }
        Err(error) => {
            log::error!("{} can't be written: {error}", folder.display());
            return ExitCode::FAILURE;
        }
    };
    keep_log(&folder);
    let Some(kept) = updating::begins(&folder, trying) else {
        log::info!("updates: the new version takes its place");
        return ExitCode::SUCCESS;
    };
    let told = |name: &str| std::env::args().any(|argument| argument == name);
    let start = Start {
        folder,
        trying,
        silent: told("--silent"),
        was: updating::Was {
            session: after("--resume").and_then(|session| session.into_os_string().into_string().ok()),
            muted: if told("--listening") { Some(false) } else { told("--muted").then_some(true) },
            away: told("--away"),
        },
        kept,
    };
    let application = gpui_platform::application().with_assets(fndn::Assets);
    // Its picture is only in the Dock while a window is opened.
    #[cfg(target_os = "macos")]
    let application = application.with_windowing(gpui::WindowingRequest::Headless);
    #[cfg(target_os = "macos")]
    menus::bring_back(&application);
    application.run(move |cx| {
        fndn::init(cx);
        fndn::Theme::set_reduced_motion(native::reduces_motion(), cx);
        awake::stay(cx);
        cx.on_app_quit(|_| {
            log::info!("it ends");
            async {}
        })
        .detach();
        let settings = home::settings(&start.folder);
        home::apply_theme(&settings, cx);
        #[cfg(target_os = "macos")]
        menus::first(settings.manner.language, cx);
        // What is allowed where it is now would be lost by the next start.
        if screen::access::ASKED && !start.silent && permissions::wait() {
            let language = settings.manner.language;
            let begins = Box::new(move |cx: &mut App| begin(&start, settings, cx));
            permissions::open(language, Some(begins), cx);
            return;
        }
        begin(&start, settings, cx);
    });
    ExitCode::SUCCESS
}

/// Shows the pill, once nothing is left to ask.
fn begin(start: &Start, settings: Settings, cx: &mut App) {
    match Home::open(start, settings, cx) {
        Ok(home) => {
            #[cfg(target_os = "macos")]
            menus::whole(&home, cx);
            #[cfg(any(windows, target_os = "macos"))]
            icon::show(&home, cx);
            overlay::open(&home, cx);
            pill::open(home, cx);
        }
        Err(error) => {
            log::error!("it could not start: {error:#}");
            cx.quit();
        }
    }
}

/// Keeps the log in `folder`, and the one of the time before beside it: it
/// says why the application ended, once the user started it again.
fn keep_log(folder: &Path) {
    let file = folder.join("log.txt");
    let _ = fs::rename(&file, folder.join("log-before.txt"));
    if let Ok(log) = fs::File::create(&file) {
        let _ = KEPT.set(log);
    }
    let told = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        let place = panic.location().map(ToString::to_string).unwrap_or_default();
        let why = panic.payload();
        let why = why
            .downcast_ref::<&str>()
            .copied()
            .or_else(|| why.downcast_ref::<String>().map(String::as_str))
            .unwrap_or("it didn't say why");
        log::error!("it failed at {place}: {why}");
        told(panic);
    }));
    log::info!(
        "{} {} on {}, {}",
        words::NAME,
        env!("CARGO_PKG_VERSION"),
        native::system(),
        std::env::consts::ARCH
    );
    if screen::access::ASKED {
        for need in screen::access::Need::ALL {
            log::info!("permissions: {need:?}, {}", screen::access::has(need));
        }
    }
}

/// Whether these arguments start the application, or why they don't. It listens
/// and acts as soon as it runs: a mistake in them never does so on what the
/// user keeps, nor does a build made to be tried, which is told where to keep
/// its own.
fn started_well(arguments: impl Iterator<Item = String>, tried_out: bool) -> Result<(), String> {
    const USAGE: &str = "aloud [--profile <folder> [--silent]] [--resume <conversation>]";
    let (mut arguments, mut profile) = (arguments, false);
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--silent" | "--muted" | "--listening" | "--away" => {}
            // Finder starts an application with one of these.
            finder if finder.starts_with("-psn_") => {}
            "--profile" | "--resume" => {
                if arguments.next().is_none_or(|value| value.starts_with("--")) {
                    return Err(format!("{argument} says nothing. {USAGE}"));
                }
                profile |= argument == "--profile";
            }
            _ => return Err(format!("{argument} isn't known. {USAGE}")),
        }
    }
    if tried_out && !profile {
        return Err(format!("a build for development needs a folder of its own. {USAGE}"));
    }
    Ok(())
}

/// What follows `name` among the arguments.
fn after(name: &str) -> Option<PathBuf> {
    let mut arguments = std::env::args_os().skip_while(|argument| argument != name);
    arguments.next()?;
    arguments.next().map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mistake_in_how_it_is_started_starts_nothing() {
        let starts = |arguments: &[&str], tried_out| {
            started_well(arguments.iter().map(ToString::to_string), tried_out).is_ok()
        };
        assert!(starts(&[], false) && starts(&["-psn_0_1"], false) && starts(&["--resume", "a"], false));
        assert!(starts(&["--profile", "try", "--silent"], true) && starts(&["--resume", "a", "--muted", "--away"], false));
        for wrong in [&["--help"][..], &["help"], &["--profile"], &["--profile", "--silent"], &["--card"]] {
            assert!(!starts(wrong, false), "{wrong:?}");
        }
        // One to be tried never runs on what the user keeps.
        assert!(!starts(&[], true) && !starts(&["--silent"], true));
    }
}
