//! What is said to the user, and to the agent, of what is done on the
//! screen.

use crate::talk::{Follows, QUESTION};
use agents::{Ask, Message, OptionKind, Question};
use screen::{doer::Doing, machine::Done, risk, view::View};
use serde_json::{Value, json};
use speech::Language;

/// Tells the questions asked before a step from the agent's own.
const ID: &str = "screen";

/// Before what the user said, when it cut the agent in the middle of what it
/// was doing.
const MIDWAY: &str = "You were in the middle of a task when the user said this. Go on with what is left of it, unless this changes or stops it.\n";

/// Before what the user said while the agent couldn't answer.
pub const WAITED: &str = "The user said this while they waited for you: take it as one message. What they had asked just before it got no answer, and may no longer matter to them. Answer once, only what they still want.\n";

/// After what the user said while the agent uses its tools.
const MEANWHILE: &str = "They said this while you work, and nothing was stopped. If it calls for an answer, give it now, in a few words. Then go on with what you were doing, unless this changes or stops it.";

/// What the user said while the agent uses its tools, which go on.
pub fn meanwhile(said: &str) -> String {
    format!("<user>{said}</user>\n{MEANWHILE}")
}

/// What the agent is told before what the user said, for what it `follows`.
pub fn before(follows: &Follows) -> &'static str {
    match (follows.midway, follows.waited) {
        (true, _) => MIDWAY,
        (_, true) => WAITED,
        _ => "",
    }
}

/// What the user said, with the screen they said it before, and what there is
/// to say `before` it.
pub fn message(said: &str, seen: Done<View>, before: &str) -> Message {
    match seen {
        Ok(view) => Message {
            text: format!("{}\n{before}<user>{said}</user>", view.told().trim_end()),
            picture: view.picture.map(|picture| picture.bytes.clone()),
            said: said.into(),
        },
        Err(why) => {
            log::warn!("screen: {why}");
            Message {
                text: format!("The screen can't be seen: {why}.\n{before}<user>{said}</user>"),
                picture: None,
                said: said.into(),
            }
        }
    }
}

/// What came of the agent's steps, with the screen as it is now, and with
/// what the user `said` meanwhile.
pub fn outcome(told: String, view: View, said: Option<&str>) -> Message {
    // What came of the steps is before the screen.
    let came = told.split("<screen>").next().unwrap_or_default().trim();
    Message {
        said: match said {
            Some(said) if came.is_empty() => said.into(),
            Some(said) => format!("{said} ({came})"),
            None if came.is_empty() => "(your steps were done)".into(),
            None => format!("({came})"),
        },
        text: match said {
            Some(said) => format!("{}\n<user>{said}</user>", told.trim_end()),
            None => told,
        },
        picture: view.picture.map(|picture| picture.bytes.clone()),
    }
}

/// What is being done, in a few words. `None` when it says nothing to the
/// user.
pub fn caption(doing: &Doing, language: Language) -> Option<String> {
    let named = |name: &str, english: &str, french: &str| {
        format!("{} {name}", language.pick(english, french))
    };
    Some(match doing {
        Doing::Looking => return None,
        Doing::Pressing(name) if name.is_empty() => language.pick("Clicking", "Je clique").into(),
        Doing::Pressing(name) => named(name, "Clicking", "Je clique sur"),
        Doing::Opening(name) => named(name, "Opening", "J'ouvre"),
        Doing::Writing => language.pick("Typing", "J'écris").into(),
        Doing::Keys => language.pick("Pressing keys", "J'utilise le clavier").into(),
        Doing::Scrolling => language.pick("Scrolling", "Je fais défiler").into(),
        Doing::Moving => language.pick("Moving", "Je déplace").into(),
        Doing::Showing => language.pick("Showing you", "Je vous montre").into(),
        Doing::Waiting => language.pick("Waiting", "J'attends").into(),
    })
}

/// The question to the user before a step.
pub fn asked(question: risk::Question, language: Language) -> (Question, Ask) {
    use risk::Question as Of;
    let words = match question {
        Of::Command(command) => {
            // Shown, and not read.
            return (own(), ask(json!({ "command": command })));
        }
        Of::Said(words) => words,
        Of::Press(name, program) if program.is_empty() => language.pick(
            format!("Can I press {name}?"),
            format!("Je peux appuyer sur {name} ?"),
        ),
        Of::Press(name, program) => language.pick(
            format!("Can I press {name}, in {program}?"),
            format!("Je peux appuyer sur {name}, dans {program} ?"),
        ),
        Of::Agree(name, warning) => language.pick(
            format!("It says: {warning} Can I press {name}?"),
            format!("Il est écrit : {warning} Je peux appuyer sur {name} ?"),
        ),
        Of::Send(program) if program.is_empty() => {
            language.pick("Can I send it?", "Je peux l'envoyer ?").into()
        }
        Of::Send(program) => language.pick(
            format!("Can I send it, in {program}?"),
            format!("Je peux l'envoyer, dans {program} ?"),
        ),
        Of::DeleteForGood => language
            .pick("Can I delete this for good?", "Je peux supprimer ceci définitivement ?")
            .into(),
        Of::Password => language
            .pick(
                "This is a field for a password. Can I write in it?",
                "C'est un champ de mot de passe. Je peux y écrire ?",
            )
            .into(),
        Of::Run(file) => {
            let name = file.rsplit(['/', '\\']).next().unwrap_or_default();
            language.pick(format!("Can I run {name}?"), format!("Je peux lancer {name} ?"))
        }
    };
    (own(), ask(json!({ QUESTION: words })))
}

fn own() -> Question {
    Question {
        id: json!(ID),
        options: vec![
            ("yes".into(), OptionKind::AllowOnce),
            ("no".into(), OptionKind::RejectOnce),
        ],
    }
}

fn ask(input: Value) -> Ask {
    Ask {
        tool: String::new(),
        input,
        kind: String::new(),
        name: String::new(),
    }
}

/// Whether `question` was asked before a step on the screen.
pub fn is_own(question: &Question) -> bool {
    question.id == ID
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_cut_is_told_before_the_user_s_words() {
        let unseen = || Err(screen::machine::Trouble("no screen".into()));
        let told = message("No, to Marc.", unseen(), "").text;
        assert_eq!(told, "The screen can't be seen: no screen.\n<user>No, to Marc.</user>");
        let told = message("No, to Marc.", unseen(), MIDWAY).text;
        let (before, said) = told.split_once("<user>").expect("their words");
        assert!(before.ends_with(MIDWAY));
        assert_eq!(said, "No, to Marc.</user>");
        let follows = |midway, waited| Follows { midway, waited, ..Follows::default() };
        assert_eq!(super::before(&follows(false, false)), "");
        assert_eq!(super::before(&follows(false, true)), WAITED);
        // A task it had begun is what matters.
        assert_eq!(super::before(&follows(true, true)), MIDWAY);
    }

    #[test]
    fn a_question_before_a_step_is_told_from_the_agent_s() {
        let (question, ask) = asked(risk::Question::Send("slack".into()), Language::English);
        assert!(is_own(&question));
        assert!(!question.offers_always());
        assert_eq!(ask.input[QUESTION], "Can I send it, in slack?");
        assert!(!is_own(&Question {
            id: json!(7),
            options: Vec::new()
        }));
        let (_, ask) = asked(risk::Question::Command("rm a".into()), Language::French);
        assert_eq!(ask.input["command"], "rm a");
    }
}
