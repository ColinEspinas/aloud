//! What is said to the user, and to the agent, of what is done on the
//! screen.

use crate::talk::{Follows, QUESTION};
use agents::{Ask, Message, OptionKind, Question};
use screen::{doer::Doing, machine::Done, risk, view::View};
use serde_json::{Value, json};
use speech::Language;

/// Tells the questions asked before a step from the agent's own.
const ID: &str = "screen";
/// The same of what goes on beside the conversation, with its number.
const BESIDE: &str = "beside";
const SURE: &str = "setting";
/// The same of the one before notes are taken, and what the window knows it by.
const NOTES: &str = "notes";

/// Before what the user said, when it cut the agent in the middle of what it
/// was doing.
const MIDWAY: &str = "You were in the middle of a task when the user said this. Go on with what is left of it, unless this changes or stops it.\n";

/// Before what the user said while the agent couldn't answer.
const WAITED: &str = "The user said this while they waited for you: take it as one message. What they had asked just before it got no answer, and may no longer matter to them. Answer once, only what they still want.\n";

/// Before what the user said, for the program that takes the conversation up
/// from one that stopped.
const AGAIN: &str = "Something went wrong on this computer and stopped you while you answered this, not the user. Go on from where you were, and neither say nor do again what is done.";

/// After what the user said while the agent uses its tools.
const MEANWHILE: &str = "They said this while you work, and nothing was stopped. If it calls for an answer, give it now, in a few words. Then go on with what you were doing, unless this changes or stops it.";

/// What the user said while the agent uses its tools, which go on.
pub fn meanwhile(said: &str) -> String {
    format!("<user>{said}</user>\n{MEANWHILE}")
}

/// What the agent is told before what the user said, for what it `follows`.
pub fn before(follows: &Follows) -> String {
    match follows {
        Follows { again: Some(said), .. } if said.is_empty() => format!("{AGAIN}\n"),
        // It is told what it writes once it is whole: it may not know.
        Follows { again: Some(said), .. } => {
            format!("{AGAIN} They already have this of your answer: \"{said}\"\n")
        }
        Follows { midway: true, .. } => MIDWAY.into(),
        Follows { waited: true, .. } => WAITED.into(),
        _ => String::new(),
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
        Doing::Filling(name) => named(name, "Filling in", "Je remplis"),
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
    let warns = matches!(question, Of::Beside(..) | Of::Agree(..) | Of::DeleteForGood | Of::Password);
    let words = match question {
        Of::Command(command) => {
            // Shown, and not read.
            return (own(), ask(json!({ "command": command })));
        }
        Of::Front(title) => {
            let words = language.pick(
                "It needs the window in front. Can I bring it up?",
                "Il me faut la fenêtre devant. Je peux l'y mettre ?",
            );
            // It is answered with "Later", or "Bring it up".
            return (own(), ask(json!({ QUESTION: words, FRONT: title })));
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
        Of::Beside(around, program) if program.is_empty() => language.pick(
            format!("Can I press the button beside {around}?"),
            format!("Je peux appuyer sur le bouton à côté de {around} ?"),
        ),
        Of::Beside(around, program) => language.pick(
            format!("Can I press the button beside {around}, in {program}?"),
            format!("Je peux appuyer sur le bouton à côté de {around}, dans {program} ?"),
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
    let mut ask = ask(json!({ QUESTION: words }));
    if warns {
        ask.input[WARNS] = json!(true);
    }
    (own(), ask)
}

/// The same of what goes on beside the conversation, under this number: it
/// says what it is about, for the user is at something else.
pub fn asked_beside(id: u64, name: &str, question: risk::Question, language: Language) -> (Question, Ask) {
    // The agent's own words say it, as it is told to.
    let says = matches!(question, risk::Question::Said(_));
    let (_, mut ask) = asked(question, language);
    if let Some(words) = ask.input.get(QUESTION).and_then(Value::as_str).filter(|_| !says) {
        let words = language.pick(format!("{name}: {words}"), format!("{name} : {words}"));
        ask.input[QUESTION] = json!(words);
    }
    (beside(id), ask)
}

/// The question to the user before a setting that protects them is changed.
pub fn sure(words: String) -> (Question, Ask) {
    (asks_as(json!(SURE)), ask(json!({ QUESTION: words })))
}

/// Whether `question` was asked before a setting is changed.
pub fn is_sure(question: &Question) -> bool {
    question.id == SURE
}

/// The question before notes are taken for the first time.
pub fn asked_for_notes(language: Language) -> (Question, Ask) {
    let words = language.pick(
        "Do the others know? What everyone says is written down.",
        "Les autres sont-ils prévenus ? Tout ce qui se dit sera écrit.",
    );
    (asks_as(json!(NOTES)), ask(json!({ NOTES: true, QUESTION: words })))
}

/// Whether `question` is that one.
pub fn is_for_notes(question: &Question) -> bool {
    question.id == NOTES
}

fn own() -> Question {
    asks_as(json!(ID))
}

fn beside(id: u64) -> Question {
    asks_as(json!({ BESIDE: id }))
}

fn asks_as(id: Value) -> Question {
    Question {
        id,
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

/// Which of what goes on beside the conversation asked `question`.
pub fn is_beside(question: &Question) -> Option<u64> {
    question.id.get(BESIDE)?.as_u64()
}

/// What is asked for a window to be brought to the front, by its title: the
/// other answer is "later", not no.
pub const FRONT: &str = "front";
/// What is given with a question about what is gone, costs or is secret.
pub const WARNS: &str = "warns";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_goes_on_beside_says_what_it_asks_about() {
        let asked = |question, language| {
            let (question, ask) = asked_beside(4, "The form", question, language);
            assert_eq!((is_beside(&question), is_own(&question)), (Some(4), false));
            ask.input
        };
        let press = || risk::Question::Press("Register".into(), String::new());
        assert_eq!(asked(press(), Language::English)[QUESTION], "The form: Can I press Register?");
        assert_eq!(asked(press(), Language::French)[QUESTION], "The form : Je peux appuyer sur Register ?");
        let said = risk::Question::Said("Send the registration?".into());
        assert_eq!(asked(said, Language::English)[QUESTION], "Send the registration?");
        let front = asked(risk::Question::Front("Paint".into()), Language::English);
        assert_eq!(front[FRONT], "Paint");
        assert_eq!(is_beside(&own()), None);
    }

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
        // And above all, that it was stopped.
        let again = |said: &str| super::before(&Follows { again: Some(said.into()), ..follows(true, false) });
        assert_eq!(again(""), format!("{AGAIN}\n"));
        assert!(again("It is noon").ends_with("of your answer: \"It is noon\"\n"));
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
        let beside = risk::Question::Beside("Total 49,99 €".into(), "shop".into());
        let (_, ask) = asked(beside, Language::French);
        assert_eq!(ask.input[QUESTION], "Je peux appuyer sur le bouton à côté de Total 49,99 €, dans shop ?");
    }
}
