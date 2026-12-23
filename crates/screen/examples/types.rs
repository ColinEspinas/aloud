//! A trial, on a Mac: whether a program takes in all that is typed in it.
//!
//! `cargo run --release -p screen --example types -- <letters at once> <wait in ms> [<characters> [<seconds before>]]`
//!
//! It types in whatever has the keyboard once the seconds are over, 8 unless
//! told otherwise, and nothing but letters, digits and spaces: no Enter. What
//! it typed is in `typed.txt`. `types compare typed.txt got.txt` says what is
//! missing in what the program took in.

/// Words that say where they are, of lengths that have a space fall at each
/// place of a run in turn.
fn words(long: usize) -> String {
    let mut text = String::new();
    for at in 0.. {
        if text.chars().count() >= long {
            break;
        }
        let end = &"abcdefghij"[..1 + at * 7 % 10];
        text.push_str(&format!("{at:03}{end} "));
    }
    text.chars().take(long).collect::<String>().trim_end().into()
}

/// What `got` lacks of `typed`: where in it, and what.
fn missing(typed: &str, got: &str) -> Vec<(usize, String)> {
    let (typed, got): (Vec<char>, Vec<char>) = (typed.chars().collect(), got.chars().collect());
    let (mut gone, mut at) = (Vec::new(), 0);
    let mut from = 0;
    while from < typed.len() {
        if got.get(at) == Some(&typed[from]) {
            (from, at) = (from + 1, at + 1);
            continue;
        }
        // As little as has the twelve letters that follow be the same.
        let same = |skipped: &usize| {
            let rest = &typed[from + skipped..];
            let long = rest.len().min(12);
            got.get(at..at + long) == Some(&rest[..long])
        };
        let skipped = (1..=typed.len() - from).find(same).unwrap_or(typed.len() - from);
        gone.push((from, typed[from..from + skipped].iter().collect()));
        from += skipped;
    }
    gone
}

fn main() {
    let told: Vec<String> = std::env::args().skip(1).collect();
    if let [what, typed, got] = &told[..]
        && what == "compare"
    {
        let read = |file: &str| std::fs::read_to_string(file).expect(file);
        // A program may show it on several lines.
        let (typed, got) = (read(typed), read(got).replace(['\r', '\n'], ""));
        let gone = missing(typed.trim_end(), got.trim_end());
        let lost: usize = gone.iter().map(|(_, what)| what.chars().count()).sum();
        println!("{lost} of {} characters are missing, at {} places", typed.chars().count(), gone.len());
        for (at, what) in gone {
            println!("  at {at}, {} characters: {what:?}", what.chars().count());
        }
        return;
    }
    let number = |at: usize, usual: usize| {
        told.get(at).map_or(usual, |told| told.parse().expect("a number"))
    };
    let (run, wait, long, before) = (number(0, 16), number(1, 6), number(2, 600), number(3, 8));
    let text = words(long);
    std::fs::write("typed.txt", &text).expect("typed.txt");
    println!("{} characters, {run} at once, {wait} ms apart, in {before} s", text.chars().count());
    std::thread::sleep(std::time::Duration::from_secs(before as u64));
    let began = std::time::Instant::now();
    system::types(&text, run, std::time::Duration::from_millis(wait as u64));
    println!("typed in {:?}", began.elapsed());
}

#[cfg(target_os = "macos")]
mod system {
    use objc2_core_graphics::{
        CGEvent, CGEventFlags, CGEventSource, CGEventSourceStateID, CGEventTapLocation,
    };
    use std::time::Duration;

    /// As the application does: see `macos/input.rs`.
    pub fn types(text: &str, run: usize, wait: Duration) {
        let source = CGEventSource::new(CGEventSourceStateID::Private).expect("macOS refused it");
        CGEventSource::set_local_events_suppression_interval(Some(&source), 0.);
        let units: Vec<u16> = text.encode_utf16().collect();
        for run in units.chunks(run.max(1)) {
            for down in [true, false] {
                let event = CGEvent::new_keyboard_event(Some(&source), 0, down).expect("an event");
                CGEvent::set_flags(Some(&event), CGEventFlags::empty());
                // SAFETY: the letters are read during the call.
                unsafe {
                    CGEvent::keyboard_set_unicode_string(Some(&event), run.len() as _, run.as_ptr());
                }
                CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&event));
            }
            std::thread::sleep(wait);
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod system {
    pub fn types(_: &str, _: usize, _: std::time::Duration) {
        eprintln!("only a Mac types so");
    }
}
