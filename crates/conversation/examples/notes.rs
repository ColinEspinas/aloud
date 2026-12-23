//! A trial: the notes a real agent makes of what was said.
//!
//! `cargo run -p conversation --example notes -- <agents folder> <empty folder> <said.json> [jotted]...`
//!
//! The file is what `speech`'s example `meeting` writes. The agent is the
//! smallest, in a conversation that nothing shows.

use agents::{AgentKind, Session, Setup, System};
use conversation::{
    library::Library,
    notes::{Taking, making, making::Making},
};
use futures::{StreamExt as _, executor::block_on};
use speech::{
    Language,
    scribe::{Said, Who},
};
use std::time::{Duration, Instant};

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let [installed, folder, file, jotted @ ..] = &arguments[..] else {
        eprintln!("notes <agents folder> <empty folder> <said.json> [jotted]...");
        return;
    };
    let said: Vec<serde_json::Value> =
        serde_json::from_slice(&std::fs::read(file).expect("a file")).expect("JSON");
    let mut taking = Taking::begin(&Library::of(folder.as_ref()), Language::English);
    for one in &said {
        let at = |name: &str| Duration::from_secs_f64(one[name].as_f64().expect("a time"));
        let who = if one["source"] == "You" { Who::You } else { Who::Others };
        let text = one["text"].as_str().expect("words").into();
        taking.says(Said { who, from: at("from"), to: at("to"), text }).expect("kept");
    }
    for one in jotted {
        taking.jots(one).expect("kept");
    }
    let lines = taking.lines().count();
    let taken = taking.ends().expect("something was said");

    agents::installed_in(installed.into());
    let kind = AgentKind::ClaudeCode;
    let program = kind.find().expect("Claude's adapter");
    let setup = Setup {
        folder: taken.place(),
        instructions: making::INSTRUCTIONS.into(),
        options: vec![("model".into(), "haiku".into()), ("mode".into(), "default".into())],
        ..Setup::default()
    };
    let asked = Instant::now();
    let (session, mut heard) = Session::start(&System, kind, &program, &setup).expect("a session");
    let mut making = Making::begin(session, &taken).expect("asked");
    let made = block_on(async {
        while let Some(heard) = heard.next().await {
            if let Some(made) = making.heard(heard) {
                return made;
            }
        }
        Err("it stopped".into())
    });
    println!("== {file}: {} said, {lines} lines, {:.1?}", said.len(), asked.elapsed());
    match made {
        Ok(notes) => {
            let place = taken.place();
            taken.noted(notes).expect("kept");
            println!("{}", std::fs::read_to_string(place.join("notes.md")).expect("the notes"));
        }
        Err(why) => println!("none: {why}"),
    }
}
