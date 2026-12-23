//! What was said before, told to an agent that wasn't there, or remembers
//! none of it.

use super::{Of, Said, Who, Whole};
use std::path::Path;

/// The most letters of it: some four thousand tokens.
const MOST: usize = 16_000;
/// The most of one thing said, and of each of the last ones.
const SHORT: usize = 500;
const LONG: usize = 2_000;
/// How many the last ones are.
const LAST: usize = 6;
/// The most of the notes of a meeting.
const NOTES: usize = 8_000;

/// `whole`, kept in `place`, shortened. Empty when nothing was said in it.
pub fn retold(whole: &Whole, place: &Path) -> String {
    let meeting = whole.entry.of == Of::Meeting;
    // What nobody answered is asked again.
    let answered = whole.said.iter().rposition(|said| meeting || said.who == Who::Aloud);
    let said = &whole.said[..answered.map_or(0, |at| at + 1)];
    if said.is_empty() && whole.notes.trim().is_empty() {
        return String::new();
    }
    let mut left = MOST;
    let mut parts = Vec::new();
    for (name, text) in [("notes", &whole.notes), ("what the user wrote", &whole.jotted)] {
        if !text.trim().is_empty() {
            let text = cut(text.trim(), NOTES);
            left = left.saturating_sub(text.len());
            parts.push(format!("({name})\n{text}\n"));
        }
    }
    let last = said.len().saturating_sub(LAST);
    let mut lines = Vec::new();
    let mut full = false;
    for (at, said) in said.iter().enumerate().rev() {
        let line = line(said, if at >= last { LONG } else { SHORT });
        full |= line.len() > left;
        // The first one says what it was about.
        if full && at > 0 {
            continue;
        }
        left = left.saturating_sub(line.len());
        lines.push((at, line));
    }
    let mut before = None;
    for (at, line) in lines.into_iter().rev() {
        if before.is_some_and(|before| before + 1 < at) {
            parts.push("[…]\n".into());
        }
        before = Some(at);
        parts.push(line);
    }
    let what = if meeting {
        "The user comes back to a meeting they had: its notes, and what was said"
    } else {
        "You take up a conversation the user had with you before: what was said"
    };
    format!(
        "{what}, shortened. It is what was said then, not what is asked now.\n<before>\n{}</before>\nAll of it is in {}\n",
        parts.concat(),
        place.join(super::SAID).display()
    )
}

fn line(said: &Said, most: usize) -> String {
    let who = match &said.who {
        Who::User => "User",
        Who::Aloud => "You",
        Who::Other(name) => name,
    };
    format!("{who}: {}\n", cut(said.text.trim(), most))
}

/// `text`, without its middle when it is longer than `most`.
fn cut(text: &str, most: usize) -> String {
    let long = text.chars().count();
    if long <= most {
        return text.into();
    }
    let begins: String = text.chars().take(most * 2 / 3).collect();
    let ends: String = text.chars().skip(long - most / 3).collect();
    format!("{begins} […] {ends}")
}
