//! A trial: how many tokens a text is to the agent, and what it answers.
//!
//! `cargo run -p agents --example tokens -- <agents folder> <empty folder> <message.txt>...`
//!
//! Each file is one message of the same conversation; the first should be
//! next to nothing, to know what the conversation weighs by itself.

use agents::{AgentKind, Event, Heard, Said, Session, Setup, System};
use futures::{StreamExt, executor::block_on};
use std::time::Instant;

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let [installed, folder, messages @ ..] = &arguments[..] else {
        eprintln!("tokens <agents folder> <empty folder> <message.txt>...");
        return;
    };
    agents::installed_in(installed.into());
    let kind = AgentKind::ClaudeCode;
    let program = kind.find().expect("Claude's adapter");
    let setup = Setup {
        folder: folder.into(),
        options: [("model", "opus"), ("effort", "low")]
            .map(|(id, value)| (id.to_string(), value.to_string()))
            .to_vec(),
        ..Setup::default()
    };
    let (mut session, mut heard) =
        Session::start(&System, kind, &program, &setup).expect("a session");
    for file in messages {
        let text = std::fs::read_to_string(file).expect("a message");
        let long = text.chars().count();
        session.send(text.as_str().into()).expect("sent");
        let asked = Instant::now();
        let (mut used, mut answer, mut first) = (0, String::new(), None);
        block_on(async {
            while let Some(said) = heard.next().await {
                let Heard::Line(line) = said else { break };
                let read: serde_json::Value = serde_json::from_str(&line).unwrap_or_default();
                let update = &read["params"]["update"];
                if update["sessionUpdate"] == "usage_update" {
                    used = update["used"].as_u64().unwrap_or(used);
                }
                let mut over = false;
                for event in session.heard(&line) {
                    match event {
                        Event::Said(Said::Text { text, .. }) => {
                            first.get_or_insert_with(|| asked.elapsed());
                            answer += &text;
                        }
                        Event::Said(Said::Ended { .. }) => over = true,
                        _ => {}
                    }
                }
                if over {
                    break;
                }
            }
        });
        println!("== {file}: {long} letters, {used} tokens in all after it, first word after {first:.1?}, all of it after {:.1?}\n{answer}\n", asked.elapsed());
    }
}
