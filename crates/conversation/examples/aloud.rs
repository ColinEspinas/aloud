//! Says recorded questions to the real agent, and times its answers out
//! loud. Neither the microphone nor the speakers are used.
//!
//! `cargo run --release -p conversation --example aloud -- <models> <agents> <question.wav>...`

use conversation::{Command, Engine, Settings, Status, engine::{Agent, Places}};
use std::time::{Duration, Instant};

/// Says what the engine logs, and when.
struct Log(Instant);

impl log::Log for Log {
    fn enabled(&self, _: &log::Metadata) -> bool {
        true
    }

    fn log(&self, record: &log::Record) {
        let ours = ["speech", "conversation"].iter().any(|name| record.target().starts_with(name));
        if ours {
            println!("    {:>6} ms  {}", self.0.elapsed().as_millis(), record.args());
        }
    }

    fn flush(&self) {}
}

fn main() {
    if log::set_logger(Box::leak(Box::new(Log(Instant::now())))).is_ok() {
        log::set_max_level(log::LevelFilter::Debug);
    }
    let mut arguments = std::env::args().skip(1);
    let mut place = || arguments.next().expect("the folder of the models, then of the agents").into();
    // What is said here is of no use to anyone afterwards.
    let home = std::env::temp_dir().join("aloud-example");
    let places = Places { home, models: place(), agents: place(), ..Places::default() };
    let settings = Settings { folder: Some(std::env::temp_dir()), ..Default::default() };
    let (changed, changes) = std::sync::mpsc::channel();
    let engine = Engine::start(settings, String::new(), places, false, None, move || {
        let _ = changed.send(());
    })
    .expect("started");
    let wait = |what: &str, done: &dyn Fn(&conversation::engine::Shown) -> bool| {
        let started = Instant::now();
        while !done(&engine.shown()) {
            assert!(started.elapsed() < Duration::from_secs(60), "{what}: {:?}", engine.shown());
            let _ = changes.recv_timeout(Duration::from_millis(20));
        }
        println!("{what} after {:.0?}", started.elapsed());
    };
    wait("ready", &|shown| {
        if shown.agent == Agent::Missing {
            engine.tell(Command::InstallAgent);
            std::thread::sleep(Duration::from_millis(200));
        }
        shown.agent == Agent::Ready && shown.view.status == Status::Listening
    });
    for question in arguments {
        let wave = sherpa_wave(&question);
        // As fast as it is spoken, as a microphone would.
        for chunk in wave.chunks(320) {
            engine.tell(Command::Sound(chunk.to_vec()));
            std::thread::sleep(Duration::from_millis(20));
        }
        for _ in 0..40 {
            engine.tell(Command::Sound(vec![0.0; 320]));
            std::thread::sleep(Duration::from_millis(20));
        }
        log::debug!("the question is over");
        wait("answered", &|shown| {
            // It may want to use a tool: enough was heard.
            matches!(shown.view.status, Status::Listening | Status::Asking)
                && shown.view.timing.first_sound.is_some()
        });
        engine.tell(Command::Stop);
        let view = engine.shown().view;
        for line in view.lines.iter().rev().take(2).rev() {
            println!("  {:?}: {}", line.by, line.text);
        }
        let after = |time: Option<Duration>| time.map_or(0, |time| time.as_millis());
        let timing = view.timing;
        println!("  first word {} ms, first sound {} ms", after(timing.first_word), after(timing.first_sound));
    }
}

fn sherpa_wave(file: &str) -> Vec<f32> {
    let bytes = std::fs::read(file).expect("a recording");
    let rate = u32::from_le_bytes([bytes[24], bytes[25], bytes[26], bytes[27]]);
    let samples: Vec<f32> = bytes[44..]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| f32::from(i16::from_le_bytes(*pair)) / 32_768.0)
        .collect();
    let step = rate as f32 / 16_000.0;
    (0..(samples.len() as f32 / step) as usize)
        .map(|at| samples[(at as f32 * step) as usize])
        .collect()
}
