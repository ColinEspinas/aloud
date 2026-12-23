//! Says things to the real agent, headless and in writing, and shows what the
//! application keeps, remembers and changes for them.
//!
//! `cargo run -p conversation --example before -- <a new folder> <agents> <model> <said>...`
//!
//! What is said may also be `:anew`, `:undo`, `:list`, `:delete` (the last of
//! the earlier ones), `:yes` or `:no`. `FOLDER` is where it works.

use agents::Answer;
use conversation::{
    Command, Engine, Settings,
    engine::{Agent, Places, Shown},
    talk::By,
};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

struct Log(Instant);

impl log::Log for Log {
    fn enabled(&self, _: &log::Metadata) -> bool {
        true
    }

    fn log(&self, record: &log::Record) {
        let ours = ["agents", "conversation"].iter().any(|name| record.target().starts_with(name));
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
    let mut next = || arguments.next().expect("a folder, the one of the agents, a model");
    let home = PathBuf::from(next());
    // Found there, and nothing is written there.
    agents::installed_in(next().into());
    let folder = std::env::var_os("FOLDER").map_or_else(std::env::temp_dir, PathBuf::from);
    let mut settings = Settings { folder: Some(folder), writes: true, acts: false, ..Default::default() };
    if std::env::var("LANGUAGE").is_ok_and(|language| language == "french") {
        settings.manner.language = speech::Language::French;
    }
    let options = settings.options.entry(settings.agent.clone()).or_default();
    options.insert("model".into(), next());
    let places = Places {
        models: home.join("models"),
        agents: home.join("agents"),
        resumes: std::env::var("RESUMES").ok(),
        home,
        ..Places::default()
    };
    let (changed, changes) = std::sync::mpsc::channel();
    let engine = Engine::start(settings, String::new(), places, false, None, move || {
        let _ = changed.send(());
    })
    .expect("started");
    let until = |what: &str, so: &dyn Fn(&Shown) -> bool| {
        let since = Instant::now();
        while !so(&engine.shown()) {
            assert!(since.elapsed() < Duration::from_secs(90), "{what}: {:?}", engine.shown());
            let _ = changes.recv_timeout(Duration::from_millis(50));
        }
    };
    let rests = |shown: &Shown| {
        let view = &shown.view;
        let going = view.lines.iter().any(|line| line.going);
        shown.agent == Agent::Ready && !going && !matches!(format!("{:?}", view.status).as_str(), "Thinking" | "Working" | "Speaking")
    };
    until("ready", &|shown| shown.agent == Agent::Ready);
    for said in arguments {
        println!("\n> {said}");
        let shown = engine.shown();
        match said.as_str() {
            ":anew" => engine.tell(Command::Anew),
            ":undo" => engine.tell(Command::Undo(shown.news.as_ref().map_or(0, |news| news.id))),
            ":delete" => engine.tell(Command::Delete(shown.earlier[0].id.clone())),
            ":yes" => engine.tell(Command::Answer(Answer::Allow)),
            ":no" => engine.tell(Command::Answer(Answer::Deny)),
            // Time enough for a title to come.
            ":list" => std::thread::sleep(Duration::from_secs(8)),
            _ => engine.tell(Command::Tell(said.clone())),
        }
        std::thread::sleep(Duration::from_millis(700));
        until("an answer", &rests);
        std::thread::sleep(Duration::from_millis(300));
        let shown = engine.shown();
        for line in shown.view.lines.iter().rev().take(3).rev() {
            if line.by != By::User {
                println!("{:?}: {}", line.by, line.text.trim());
            }
        }
        if let Some((ask, _)) = &shown.view.asked {
            println!("ASKED: {}", ask.input);
        }
        println!("NEWS: {:?}", shown.news.as_ref().map(|news| (&news.text, news.then)));
        println!("HERE: {:?}", shown.goes_on.as_ref().map(|entry| &entry.title));
        println!("BEFORE: {:?}", shown.earlier.iter().map(|entry| &entry.title).collect::<Vec<_>>());
        println!("REMEMBERS: {:?}", shown.remembers);
        println!("SET: {:?}", shown.set);
    }
    // The agent is told what is to be deleted.
    std::thread::sleep(Duration::from_secs(2));
}
