//! Tries what can be done in a window that isn't in front, without the
//! pointer, the keyboard or the clipboard: pressing, ticking, choosing,
//! writing, scrolling, menus, keys, questions, pictures. In real windows of
//! each kind people have, each behind, covered and minimised.
//!
//!   cargo run -p screen --example behind -- <folder> [window=program …]
//!
//! It never shows on the user's screen: it makes a desktop of its own, that
//! nobody sees, and starts everything there, itself first. `<folder>` is
//! where it writes, and where it keeps the profiles of the browsers. The
//! windows it can make itself are `plain`; the others are given, as
//! `forms=C:\…\forms.exe` (made from `apps`), `chrome=…`, `edge=…`,
//! `firefox=…`, `electron=…`, and `shelf=<folder>` for the editors of
//! `editors.html`.
//!
//! What it can't tell: on a desktop nobody sees there is no window in front,
//! and Windows refuses it to all. Who asked for it is counted instead
//! (`counted.rs`), but in the browsers, which aren't changed: there it is
//! told only whether the window woke up.

#[cfg(not(windows))]
fn main() {
    println!("this is for Windows: the Mac's is `behind_mac`");
}

#[cfg(windows)]
mod counted;
#[cfg(windows)]
mod desk;
#[cfg(windows)]
mod plain;
#[cfg(windows)]
mod sees;
#[cfg(windows)]
mod serves;
#[cfg(windows)]
mod trial;
#[cfg(windows)]
mod ui;
#[cfg(windows)]
mod works;

#[cfg(windows)]
fn main() {
    use std::path::PathBuf;
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    // Nothing is shown but on the hidden desktop, whoever starts this.
    let hidden = desk::here() == desk::name();
    match arguments.first().map(String::as_str) {
        Some("--user") if hidden => return plain::the_user(&PathBuf::from(&arguments[1])),
        Some("--plain") if hidden => return plain::the_window(&PathBuf::from(&arguments[1])),
        _ => {}
    }
    let Some(folder) = arguments.first().filter(|one| !one.starts_with("--")).map(PathBuf::from)
    else {
        return println!("a folder to write in is needed");
    };
    if hidden {
        return trial::run(&folder, &arguments[1..]);
    }
    std::fs::create_dir_all(&folder).expect("the folder");
    let told = folder.join("trial.txt");
    let _ = std::fs::remove_file(&told);
    desk::make();
    let job = desk::Job::new();
    let program = std::env::current_exe().expect("this program");
    let given: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let trial = desk::start(&job, &program, &given, &[]).expect("the trial");
    let ended = trial.ends_within(15 * 60_000);
    println!("{}", std::fs::read_to_string(&told).unwrap_or_default());
    println!("ended: {ended:?}");
}
