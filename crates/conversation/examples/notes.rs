//! A trial: the notes a real agent makes of what was said.
//!
//! `cargo run -p conversation --example notes -- <agents folder> <empty folder> <said.json> [jotted]...`
//!
//! The file is what `speech`'s examples `meeting` and `around` write. With
//! `+Lina,Tom` among what is jotted down, they are said to be there. The agent
//! is the smallest, in a conversation that nothing shows, and is refused all
//! that it asks for.

use agents::{AgentKind, Session, Setup, System};
use conversation::{
    library::Library,
    notes::{Taking, making, making::Making, saying::With},
};
use futures::{StreamExt as _, executor::block_on};
use speech::{
    Language,
    prints::Print,
    scribe::{Said, Voice, Who},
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
        // What `around` hears is near the microphone.
        let who = if one["source"].is_null() { Who::You } else { who };
        let text = one["text"].as_str().expect("words").into();
        let numbers = one["voice"]["print"].as_array().map(|all| all.iter().filter_map(|of| of.as_f64()));
        let voice = numbers.and_then(|numbers| {
            let bytes: Vec<u8> = numbers.flat_map(|number| (number as f32).to_le_bytes()).collect();
            Some(Voice { id: one["voice"]["id"].as_u64()? as u32, print: Print::from_bytes(&bytes)? })
        });
        taking.says(Said { who, from: at("from"), to: at("to"), text, voice }).expect("kept");
    }
    for one in jotted {
        match one.strip_prefix('+') {
            Some(names) => {
                let names = names.split(',').map(String::from).collect();
                taking.with(With { names, many: None });
            }
            None => taking.jots(one).expect("kept"),
        }
    }
    let lines = taking.lines().count();
    let mut taken = taking.ends().expect("something was said");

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
            for one in &notes.voices {
                println!("told: {one:?}");
            }
            for one in taken.finds(&notes.voices) {
                println!("kept: {one:?}");
            }
            let place = taken.place();
            taken.noted(notes).expect("kept");
            println!("{}", std::fs::read_to_string(place.join("notes.md")).expect("the notes"));
        }
        Err(why) => println!("none: {why}"),
    }
}
