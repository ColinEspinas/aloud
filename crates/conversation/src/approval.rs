//! What the user is asked before, and whether what they say allows it.
//!
//! Only a short answer that says nothing else is taken: "yes, but not that
//! file" allows nothing.

use agents::Ask;
use screen::risk;
use serde_json::Value;

/// Whether `ask`, a tool of the agent's own, can be used without asking the
/// user: it only looks, or changes a file of theirs that an agent is
/// expected to. Whatever isn't known to be harmless isn't.
pub fn harmless(ask: &Ask) -> bool {
    let given = |name: &str| ask.input.get(name).and_then(Value::as_str);
    match ask.kind.as_str() {
        "read" | "search" | "think" | "fetch" => true,
        "edit" => ["file_path", "path", "notebook_path", "abs_path"]
            .into_iter()
            .find_map(given)
            .is_some_and(ordinary),
        "execute" => given("command").is_some_and(risk::only_looks),
        _ => false,
    }
}

/// Whether `file` is one of the user's work: not of the system's, nor one
/// that says how programs run. The paths of every system are read on each:
/// what isn't understood would pass for harmless.
fn ordinary(file: &str) -> bool {
    let named = |part: &str| {
        let part = part.to_lowercase();
        !part.starts_with('.')
            && ![
                "windows",
                "program files",
                "program files (x86)",
                "programdata",
                "appdata",
                "library",
                "system32",
                "startup",
                "etc",
                "bin",
                "usr",
            ]
            .contains(&part.as_str())
    };
    !risk::is_program_file(file)
        && file
            .split(['/', '\\'])
            .all(|part| part == "." || named(part))
}

/// What an answer out loud means.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Allow,
    Deny,
}

const ALLOW: [&str; 27] = [
    "yes", "yes please", "yeah", "yep", "sure", "ok", "okay", "allow", "allow it", "approve",
    "approved", "go ahead", "do it", "yes go ahead", "yes do it", "oui", "ouais", "d accord",
    "vas y", "oui vas y", "allez y", "autorise", "accepte", "fais le", "oui fais le", "oui d accord",
    "c est bon",
];

const DENY: [&str; 19] = [
    "no", "nope", "no thanks", "don t", "do not", "don t do it", "deny", "refuse", "reject",
    "no don t", "non", "non merci", "refuser", "ne fais pas ça", "ne le fais pas", "surtout pas",
    "pas ça", "non ne fais pas ça", "refuse le",
];

const STOP: [&str; 14] = [
    "stop", "stop it", "stop that", "cancel", "cancel that", "never mind", "nevermind", "arrête",
    "arrête toi", "arrête ça", "annule", "laisse tomber", "stop stop", "shut up",
];

/// What is said to someone at work without asking them anything: it is all
/// right, or it goes on.
const ALONG: [&str; 82] = [
    "ok", "okay", "yes", "yeah", "yep", "sure", "right", "alright", "all right", "good", "great",
    "nice", "nice one", "cool", "perfect", "awesome", "excellent", "amazing", "lovely", "very good",
    "looks good", "well done", "good job", "thanks", "thank you", "got it", "i see", "go on",
    "keep going", "continue", "carry on", "go ahead", "no problem", "take your time", "exactly",
    "interesting", "wow", "mm", "mmm", "hm", "hmm", "mhm", "uh huh", "oh", "ah", "oui", "ouais",
    "d accord", "super", "parfait", "génial", "très bien", "bien", "c est bien", "nickel", "top",
    "impeccable", "merci", "merci beaucoup", "vas y", "allez y", "continuez", "exactement", "voilà",
    "je vois", "compris", "prends ton temps", "pas de souci", "pas de problème", "intéressant",
    "bravo", "bien joué", "beau travail", "hum", "euh", "uh", "um", "eh bien", "bon", "ça marche",
    "ça roule", "très joli",
];

/// Whether `said` is only that, once or several times. With `begun`, whether
/// it may still be, once whole.
fn along(said: &str, begun: bool) -> bool {
    let after = |rest: &str| rest.is_empty() || rest.starts_with(' ');
    said.is_empty()
        || ALONG.iter().any(|one| {
            begun && one.starts_with(said)
                || said
                    .strip_prefix(one)
                    .is_some_and(|rest| after(rest) && along(rest.trim_start(), begun))
        })
}

/// Whether `said`, to an agent at work, changes nothing of what it does.
pub fn goes_along(said: &str) -> bool {
    along(&plain(said), false)
}

/// Whether `said`, that isn't whole, may still change nothing.
pub fn may_go_along(said: &str) -> bool {
    along(&plain(said), true)
}

/// What `said` means as an answer: `None` when it is anything else.
pub fn verdict(said: &str) -> Option<Verdict> {
    let said = plain(said);
    if DENY.contains(&said.as_str()) || STOP.contains(&said.as_str()) {
        Some(Verdict::Deny)
    } else if ALLOW.contains(&said.as_str()) {
        Some(Verdict::Allow)
    } else {
        None
    }
}

/// Whether `said` only asks to stop.
pub fn stops(said: &str) -> bool {
    STOP.contains(&plain(said).as_str())
}

/// `said` in lower case, its words apart by one space, without marks.
pub fn plain(said: &str) -> String {
    said.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_answer_is_taken_in_both_languages() {
        for said in ["Yes.", "yes, go ahead", "OK!", "Oui.", "D'accord", "Vas-y !", "C'est bon."] {
            assert_eq!(verdict(said), Some(Verdict::Allow), "{said}");
        }
        for said in ["No.", "Don't!", "Non merci.", "Ne fais pas ça.", "Stop.", "Annule."] {
            assert_eq!(verdict(said), Some(Verdict::Deny), "{said}");
        }
    }

    #[test]
    fn an_answer_that_says_more_allows_nothing() {
        for said in [
            "Yes, but not that file.",
            "Yes yes yes no",
            "Did you say yes?",
            "Oui mais pas maintenant",
            "I would not",
            "",
        ] {
            assert_eq!(verdict(said), None, "{said}");
        }
    }

    #[test]
    fn what_only_looks_or_works_on_the_user_s_files_isn_t_asked_about() {
        let ask = |kind: &str, input: Value| Ask {
            tool: "a tool".into(),
            input,
            kind: kind.into(),
        };
        let file = |path: &str| serde_json::json!({ "file_path": path });
        let command = |command: &str| serde_json::json!({ "command": command });
        for (kind, input) in [
            ("read", file("C:\\Windows\\win.ini")),
            ("search", Value::Null),
            ("fetch", Value::Null),
            ("edit", file("C:\\Users\\me\\projects\\site\\index.html")),
            ("edit", file("/home/me/notes.md")),
            ("edit", file("./src/notes.md")),
            ("execute", command("git status")),
        ] {
            assert!(harmless(&ask(kind, input.clone())), "{kind} {input}");
        }
        for (kind, input) in [
            ("edit", file("C:\\Users\\me\\.ssh\\config")),
            ("edit", file("C:\\Windows\\System32\\drivers\\hosts")),
            ("edit", file("/home/me/.bashrc")),
            ("edit", file("/home/me/work/../.bashrc")),
            ("edit", file("notes/../../other.md")),
            ("edit", file("C:\\Users\\me\\run.ps1")),
            ("edit", Value::Null),
            ("execute", command("git push")),
            ("execute", Value::Null),
            ("delete", file("/home/me/notes.md")),
            ("other", Value::Null),
            ("", file("/home/me/notes.md")),
        ] {
            assert!(!harmless(&ask(kind, input.clone())), "{kind} {input}");
        }
    }

    #[test]
    fn a_word_to_someone_at_work_is_told_from_a_request() {
        for said in [
            "OK.", "Super, merci !", "Yes, perfect. Go on.", "D'accord, très bien.", "Hmm...",
            "Oh, nice!", "Vas-y, continue.",
        ] {
            assert!(goes_along(said) && may_go_along(said), "{said}");
        }
        for said in [
            "OK, but in the other folder.", "No.", "Wait.", "Attends", "Continue with the second one",
            "C'est bon.", "Oui mais pas celui-là", "Good question", "Goodbye",
        ] {
            assert!(!goes_along(said), "{said}");
        }
        assert!(may_go_along("Super, mer") && may_go_along("très"));
        assert!(!may_go_along("Super, mais"));
    }

    #[test]
    fn stopping_is_said_alone() {
        assert!(stops("Stop!"));
        assert!(stops("Laisse tomber."));
        assert!(!stops("Stop the server."));
    }
}
