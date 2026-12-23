//! Notes asked for, or ended, in so many words: it is done at once, without
//! the agent. Said in any other way, the agent understands it.

use crate::writing::{bare, is_one_of};

const TAKE: &[&str] = &[
    "take notes",
    "take some notes",
    "take the notes",
    "take notes for me",
    "take notes of this",
    "take notes of this call",
    "take notes of this meeting",
    "take notes of the call",
    "take notes of the meeting",
    "start taking notes",
    "start the notes",
    "prends des notes",
    "prends les notes",
    "prends note",
    "prends des notes pour moi",
    "prends des notes de l appel",
    "prends des notes de la reunion",
    "prenez des notes",
    "prenez les notes",
    "prenez des notes de l appel",
    "prenez des notes de la reunion",
    "commence a prendre des notes",
    "commencez a prendre des notes",
    "prendre des notes",
    "prendre les notes",
];

const END: &[&str] = &[
    "stop taking notes",
    "stop the notes",
    "end the notes",
    "stop the transcript",
    "finish the notes",
    "that s enough notes",
    "you can stop taking notes",
    "arrete les notes",
    "arretez les notes",
    "arrete la prise de notes",
    "arretez la prise de notes",
    "arrete de prendre des notes",
    "arretez de prendre des notes",
    "termine les notes",
    "terminez les notes",
    "arreter les notes",
    "arreter de prendre des notes",
];

/// Whether all `said` asks for is that notes be taken, when it is, or ended.
pub fn asks(said: &str) -> Option<bool> {
    let said = bare(said);
    if is_one_of(&said, TAKE, false) {
        Some(true)
    } else if is_one_of(&said, END, false) {
        Some(false)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_are_asked_for_and_ended_in_both_languages() {
        for said in [
            "Take notes.",
            "Can you take notes, please?",
            "Okay, start taking notes.",
            "Prends des notes.",
            "Est-ce que tu peux prendre des notes ?",
            "Prenez des notes de la réunion, s'il vous plaît.",
        ] {
            assert_eq!(asks(said), Some(true), "{said}");
        }
        for said in ["Stop taking notes.", "Okay, stop the notes.", "Arrête de prendre des notes.", "Arrête les notes !"] {
            assert_eq!(asks(said), Some(false), "{said}");
        }
        for said in [
            "Take notes of this page.",
            "Take note that I'm away on Friday.",
            "Write the notes to Paul.",
            "Prends des notes sur ce fichier.",
            "Où sont les notes ?",
            "Stop.",
            "",
        ] {
            assert_eq!(asks(said), None, "{said}");
        }
    }
}
