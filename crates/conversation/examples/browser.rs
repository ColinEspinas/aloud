//! Gives the real agent a browser of its own for a computer, that no one
//! sees, and times what it does there. The user's screen, pointer and
//! keyboard are not touched.
//!
//! `cargo run --release -p conversation --example browser -- <models> <agents> <browser> <page> <model> <effort> [yes|no] <request>...`
//!
//! A request that begins with `+3.5:` is said that many seconds after the one
//! before it, whatever goes on.

mod page;

use conversation::{
    Command, Engine, Settings, Status,
    engine::{Agent, Places},
    talk::By,
};
use page::{BROWSER, Page};
use serde_json::json;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

/// Says what the agent does, and when.
struct Log(Instant);

impl log::Log for Log {
    fn enabled(&self, _: &log::Metadata) -> bool {
        true
    }
    fn log(&self, record: &log::Record) {
        let ours = ["screen", "conversation", "agents"]
            .iter()
            .any(|name| record.target().starts_with(name));
        if ours {
            println!("    {:>6} ms  {}", self.0.elapsed().as_millis(), record.args());
        }
    }
    fn flush(&self) {}
}

fn main() {
    // Whatever happens, the browser doesn't outlive this.
    let asked = std::env::args().skip(1);
    let ended = std::panic::catch_unwind(|| tried(asked));
    if let Some(mut browser) = BROWSER
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .take()
    {
        let _ = browser.kill();
        let _ = browser.wait();
    }
    std::process::exit(i32::from(ended.is_err()));
}

fn tried(arguments: std::iter::Skip<std::env::Args>) {
    let mut arguments = arguments.peekable();
    let mut next = || arguments.next().expect("an argument");
    let places = Places {
        home: std::env::temp_dir().join("aloud-example"),
        models: next().into(),
        agents: next().into(),
        resumes: std::env::var("RESUMES").ok(),
        ..Places::default()
    };
    let page = Arc::new(Page::open(&next(), &next()));
    let mut settings = Settings {
        folder: Some(std::env::temp_dir()),
        writes: true,
        ..Default::default()
    };
    let options = settings.options.entry(settings.agent.clone()).or_default();
    options.insert("model".into(), next());
    options.insert("effort".into(), next());
    let yes = arguments
        .next_if(|said| said == "yes" || said == "no")
        .is_none_or(|said| said == "yes");
    let (changed, changes) = std::sync::mpsc::channel();
    let engine = Engine::start(
        settings,
        String::new(),
        places,
        false,
        Some(page.clone()),
        move || {
            let _ = changed.send(());
        },
    )
    .expect("started");
    let started = Instant::now();
    while engine.shown().agent != Agent::Ready {
        assert!(started.elapsed() < Duration::from_secs(60), "{:?}", engine.shown());
        let _ = changes.recv_timeout(Duration::from_millis(20));
    }
    if log::set_logger(Box::leak(Box::new(Log(Instant::now())))).is_ok() {
        log::set_max_level(log::LevelFilter::Debug);
    }
    let later = |arguments: &mut std::iter::Peekable<_>| {
        let said: String = arguments.next_if(|said: &String| said.starts_with('+'))?;
        let (seconds, said) = said[1..].split_once(':').expect("seconds, then what is said");
        let seconds = seconds.parse().expect("how many seconds");
        Some((Duration::from_secs_f32(seconds), said.to_string()))
    };
    while let Some(request) = arguments.next() {
        let mut next = later(&mut arguments);
        println!("\n> {request}");
        let before = engine.shown().view.lines.len();
        let asked = Instant::now();
        engine.tell(Command::Tell(request));
        let (mut begun, mut first, mut acted) = (false, None, None);
        let mut answered = false;
        loop {
            let _ = changes.recv_timeout(Duration::from_millis(5));
            if let Some((_, said)) = next.take_if(|(at, _)| asked.elapsed() >= *at) {
                println!("\n> after {:.1?}: {said}", asked.elapsed());
                engine.tell(Command::Tell(said));
                next = later(&mut arguments);
            }
            let shown = engine.shown();
            begun |= shown.view.status == Status::Thinking;
            if first.is_none() && shown.view.timing.first_word.is_some() {
                first = shown.view.timing.first_word;
            }
            if acted.is_none() && (shown.pointer.is_some() || shown.doing.is_some()) {
                acted = Some(asked.elapsed());
            }
            match &shown.view.asked {
                Some((ask, _)) if !answered => {
                    println!("    asked {}: {}", ask.input, if yes { "yes" } else { "no" });
                    answered = true;
                    engine.tell(Command::Answer(if yes {
                        agents::Answer::Allow
                    } else {
                        agents::Answer::Deny
                    }));
                }
                Some(_) => {}
                None => answered = false,
            }
            if begun && next.is_none() && matches!(shown.view.status, Status::Listening | Status::Starting | Status::Muted) {
                break;
            }
            if asked.elapsed() > Duration::from_secs(90) {
                println!("    not over: {:?}", shown.view.status);
                engine.tell(Command::Stop);
                std::thread::sleep(Duration::from_secs(1));
                break;
            }
        }
        let shown = engine.shown();
        for line in &shown.view.lines[before..] {
            if line.by != By::User {
                println!("  {:?}: {}", line.by, line.text.trim());
            }
        }
        println!("  room: {:?}", shown.room);
        if let Some(written) = &shown.view.written {
            println!("  written: {:?}", written.text);
        }
        for mark in &shown.marks {
            println!("  drawn: {mark:?}");
        }
        let after = |time: Option<Duration>| time.map_or(0, |time| time.as_millis());
        println!(
            "  first word {} ms, first act {} ms, over {} ms; the page: {}",
            after(first),
            after(acted),
            asked.elapsed().as_millis(),
            page.evaluate("JSON.stringify(window.happened || location.href)")
        );
    }
    let _ = page.ask("Browser.close", json!({}));
}
