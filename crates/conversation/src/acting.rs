//! What is said to the user, and to the agent, of what is done on the
//! screen.

use crate::{
    guests,
    notes::Found,
    talk::{Follows, QUESTION},
};
use agents::{Ask, Message, OptionKind, Question};
use screen::{
    access::Need,
    doer::{Doing, Without},
    machine::Done,
    risk,
    view::View,
};
use serde_json::{Value, json};
use speech::Language;

/// Tells the questions asked before a step from the agent's own.
const ID: &str = "screen";
/// The same of what goes on beside the conversation, with its number.
const BESIDE: &str = "beside";
/// The same of one that the agent sent, with the id of its request.
const SENT: &str = "sent";
const SURE: &str = "setting";
/// The same of the one before the microphone is opened.
const HEARS: &str = "hears";
/// The same of the one before the user's voice is learnt, and what the window
/// knows it by.
const LEARNS: &str = "learns";
/// The same of the one before someone else is listened to.
const CALLS: &str = "calls";

/// The same of the one of who was there, and what the window has the words
/// that say so under.
const NAMES: &str = "names";
const WHO: &str = "who";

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

/// What the agent is told once the user stopped it all.
pub const STOPPED: &str = "Nobody said anything: the user stopped you. End what you left running for them, if something still is, and do nothing else. No word to the user.";

/// What the agent is told once what it waited for `came`, for it to go on with
/// its `task`, as it wrote it.
pub fn woken(came: &str, task: &str) -> String {
    format!(
        "Nobody said anything: what you were waiting for has come. {came}\nYou wrote what to do then: \"{task}\". Do it now. Should it turn out not to have come, write another /when or /remind, and no word to the user."
    )
}

/// What the user said while the agent uses its tools, which go on.
pub fn meanwhile(said: &str) -> String {
    format!("{}\n{MEANWHILE}", guests::told(said))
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
/// to say `before` it. Or what nobody said, when the agent is `woken`.
pub fn message(said: &str, seen: Done<View>, before: &str, woken: bool) -> Message {
    let told = if woken { said.to_string() } else { guests::told(said) };
    let said = guests::whole(said);
    match seen {
        Ok(view) => Message {
            text: format!("{}\n{before}{told}", view.told().trim_end()),
            picture: view.picture.map(|picture| picture.bytes.clone()),
            said,
        },
        Err(why) => {
            log::warn!("screen: {why}");
            Message {
                text: format!("The screen can't be seen: {why}.\n{before}{told}"),
                picture: None,
                said,
            }
        }
    }
}

/// What someone else said, and what there is to say `before` it. What is on
/// the screen is the user's.
pub fn unseen(said: &str, before: &str) -> Message {
    Message {
        text: format!("The screen isn't shown.\n{before}{}", guests::told(said)),
        picture: None,
        said: guests::whole(said),
    }
}

/// What came of the agent's steps, for someone else who may not see the screen.
pub fn outcome_unseen(told: String, said: Option<&str>) -> Message {
    let came = told.split("<screen>").next().unwrap_or_default().trim();
    let more = said.map(|said| format!("\n{}", guests::told(said))).unwrap_or_default();
    Message {
        text: format!("{came}\nThe screen isn't shown.{more}"),
        picture: None,
        said: said.map_or_else(|| format!("({came})"), guests::whole),
    }
}

/// What came of the agent's steps, with the screen as it is now, and with
/// what the user `said` meanwhile.
pub fn outcome(told: String, view: View, said: Option<&str>) -> Message {
    // What came of the steps is before the screen.
    let came = told.split("<screen>").next().unwrap_or_default().trim();
    Message {
        said: match said {
            Some(said) if came.is_empty() => guests::whole(said),
            Some(said) => format!("{} ({came})", guests::whole(said)),
            None if came.is_empty() => "(your steps were done)".into(),
            None => format!("({came})"),
        },
        text: match said {
            Some(said) => format!("{}\n{}", told.trim_end(), guests::told(said)),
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
        Doing::Allowing(Need::Microphone) => asks_too(language).into(),
        Doing::Allowing(_) => switches_on(language).into(),
        Doing::Reopening => language
            .pick("Now press Quit & Reopen", "Acceptez de quitter et de rouvrir Aloud")
            .into(),
    })
}

/// What is said while the settings of the system are open for the user.
pub fn switches_on(language: Language) -> &'static str {
    language.pick("Switch Aloud on in macOS", "Activez Aloud dans macOS")
}

/// What is said while the system asks the user.
pub fn asks_too(language: Language) -> &'static str {
    language.pick("macOS asks you too", "macOS vous le demande aussi")
}

/// What is said while it goes on with what waited for the application to start
/// again.
pub fn returns(language: Language) -> &'static str {
    language.pick("Back. Looking at your screen", "Me revoilà. Je regarde votre écran")
}

/// What is said once the user said no, of what goes on without it: in English
/// and in French.
pub fn without(without: Without) -> (&'static str, &'static str) {
    match without {
        Without::Acting => {
            ("All right. I'll tell you how to do it.", "D'accord. Je vous dis comment faire.")
        }
        Without::Seeing => {
            ("All right. I'll go by what you tell me.", "D'accord. Je m'en tiens à ce que vous me dites.")
        }
        Without::Picture => (
            "All right. I'll go by the words I can read.",
            "D'accord. Je m'en tiens à ce que je peux lire.",
        ),
        Without::Writing => ("All right. I write nothing.", "D'accord. Je n'écris rien."),
    }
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
            // It is answered with "Later", or yes.
            return (own(), ask(json!({ QUESTION: words, FRONT: title })));
        }
        Of::Allow(need, program) => return (own(), needs(need, &program, language)),
        Of::StartAgain => {
            let words = language.pick("Start again to see your screen?", "Redémarrer pour voir votre écran ?");
            let why = language.pick("macOS shows it to me only after that.", "macOS ne me le montre qu'après.");
            return (own(), needing("restart", words, why));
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

/// What is asked before the system asks the user the same: what for, and what
/// it takes of them.
fn needs(need: Need, program: &str, language: Language) -> Ask {
    match need {
        Need::Microphone => needing(
            "microphone",
            language.pick("Can I listen to you?", "Je peux vous écouter ?"),
            language.pick("Your words are understood on this Mac.", "Vos paroles sont comprises sur ce Mac."),
        ),
        Need::Screen => needing(
            SCREEN,
            language.pick("Can I see your screen?", "Je peux voir votre écran ?"),
            language.pick(
                "This can't be read, only seen. macOS will reopen Aloud, then I go on.",
                "Cela ne se lit pas, il faut le voir. macOS va rouvrir Aloud, puis je reprends.",
            ),
        ),
        Need::Acting => {
            let there = if program.is_empty() { language.pick("that window", "cette fenêtre") } else { program };
            let why = language.pick(
                format!("To do this, I have to read {there} and type in it. You switch that on in macOS."),
                format!("Pour cela, je dois lire {there} et y écrire. Cela s'active dans macOS."),
            );
            needing(
                "windows",
                language.pick("Can I use your windows?", "Je peux utiliser vos fenêtres ?"),
                &why,
            )
        }
    }
}

fn needing(what: &str, words: &str, why: &str) -> Ask {
    ask(json!({ QUESTION: format!("{words} {why}"), WHY: why, NEEDS: what }))
}

/// The question before the user's voice is learnt.
pub fn asked_to_learn(language: Language) -> (Question, Ask) {
    let words = language.pick("Can I learn your voice?", "Je peux apprendre votre voix ?");
    let why = language.pick(
        "Then I leave alone what others say. I keep a print of it on this computer, never the sound.",
        "Je laisse alors de côté ce que disent les autres. Je garde une empreinte de votre voix sur cet ordinateur, jamais le son.",
    );
    (asks_as(json!(LEARNS)), ask(json!({ QUESTION: format!("{words} {why}"), WHY: why, LEARNS: true })))
}

/// Whether `question` is that one.
pub fn is_to_learn(question: &Question) -> bool {
    question.id == LEARNS
}

/// The question before someone who calls it, and `said` that, is listened to.
pub fn asked_to_let_in(name: Option<&str>, said: &str, language: Language) -> (Question, Ask) {
    let words = match name {
        Some(name) => language.pick(format!("{name} is calling me."), format!("{name} m'appelle.")),
        None => language.pick("Someone else is calling me.", "Quelqu'un d'autre m'appelle.").into(),
    };
    let why = match name {
        Some(name) => language.pick(format!("Shall I listen to {name} too?"), format!("J'écoute aussi {name} ?")),
        None => language.pick("Shall I listen to them too?", "J'écoute aussi cette personne ?").into(),
    };
    let mut ask = ask(json!({ QUESTION: format!("{words} {why}"), WHY: why }));
    if !said.is_empty() {
        ask.input[SAID] = json!(quoted(said, language));
    }
    (asks_as(json!(CALLS)), ask)
}

/// Whether `question` is that one.
pub fn is_to_let_in(question: &Question) -> bool {
    question.id == CALLS
}

/// The question before the screen is looked at for someone else, who `said`
/// that.
pub fn asked_to_look(name: Option<&str>, said: &str, language: Language) -> (Question, Ask) {
    let who = name.unwrap_or(language.pick("Your guest", "Votre invité"));
    let words = format!("{who} {} {}", language.pick("asks:", "demande :"), quoted(said, language));
    let why = language.pick("I'd look at your screen. All right?", "Je regarderais votre écran. D'accord ?");
    (own(), ask(json!({ QUESTION: format!("{words} {why}"), WHY: why })))
}

/// Who asks for what the user is asked about.
pub fn guest_asks(name: Option<&str>, language: Language) -> String {
    match name {
        Some(name) => language.pick(format!("{name} asks"), format!("{name} le demande")),
        None => language.pick("Your guest asks", "Votre invité le demande").into(),
    }
}

/// The beginning of what was `said`, as someone's words.
fn quoted(said: &str, language: Language) -> String {
    const MOST: usize = 140;
    let mut said = said.trim().to_string();
    if let Some((cut, _)) = said.char_indices().nth(MOST) {
        said.truncate(said[..cut].rfind(' ').unwrap_or(cut));
        said.push('…');
    }
    language.pick(format!("“{said}”"), format!("« {said} »"))
}

/// The question before the microphone is opened for the first time.
pub fn asked_to_hear(language: Language) -> (Question, Ask) {
    (asks_as(json!(HEARS)), needs(Need::Microphone, "", language))
}

/// Whether `question` is that one.
pub fn is_to_hear(question: &Question) -> bool {
    question.id == HEARS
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

/// The question once notes are ready, of who it was that they were `found` to
/// be from what was said: with it, the words that say so.
pub fn asked_who(found: &[Found], language: Language) -> (Question, Ask) {
    let names: Vec<&str> = found.iter().map(|one| one.name.as_str()).collect();
    let names = both(&names, language);
    let words = language.pick(format!("Was that {names}?"), format!("C'était {names} ?"));
    let who: Vec<Value> = found
        .iter()
        .map(|one| json!({ "name": one.name, "asked": one.asked, "said": one.said }))
        .collect();
    (asks_as(json!(NAMES)), ask(json!({ QUESTION: words, WHO: who })))
}

/// Whether `question` is that one.
pub fn is_of_names(question: &Question) -> bool {
    question.id == NAMES
}

/// Whether that is of one person only.
pub fn asks_of_one(ask: &Ask) -> bool {
    ask.input[WHO].as_array().is_some_and(|who| who.len() == 1)
}

/// "Lina, Tom and Marc".
pub fn both(names: &[&str], language: Language) -> String {
    match names {
        [first @ .., last] if !first.is_empty() => {
            format!("{} {} {last}", first.join(", "), language.pick("and", "et"))
        }
        names => names.concat(),
    }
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

/// `question`, asked by one that the agent sent: it waits whatever becomes of
/// the turn.
pub fn of_sent(question: Question) -> Question {
    Question { id: json!({ SENT: question.id }), ..question }
}

/// The agent's own question, when it is one of these.
pub fn is_of_sent(question: &Question) -> Option<Question> {
    let id = question.id.get(SENT)?.clone();
    Some(Question { id, options: question.options.clone() })
}

/// What is asked for a window to be brought to the front, by its title: the
/// other answer is "later", not no.
pub const FRONT: &str = "front";
/// What is given with a question about what is gone, costs or is secret.
pub const WARNS: &str = "warns";
/// What is given with a question that the system asks too: what it is about,
/// `microphone`, `windows`, `screen`, or `restart` once the screen is allowed;
/// and why, which the words of the question end with.
pub const NEEDS: &str = "needs";
pub const WHY: &str = "why";
/// What someone else said, that the question is about; and who asks for what
/// it is about, when that isn't the user.
pub const SAID: &str = "said";
pub const FOR: &str = "for";
/// The one that takes the application to start again.
pub const SCREEN: &str = "screen";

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
        let told = message("No, to Marc.", unseen(), "", false).text;
        assert_eq!(told, "The screen can't be seen: no screen.\n<user>No, to Marc.</user>");
        let told = message("No, to Marc.", unseen(), MIDWAY, false).text;
        let (before, said) = told.split_once("<user>").expect("their words");
        assert!(before.ends_with(MIDWAY));
        assert_eq!(said, "No, to Marc.</user>");
        // What nobody said isn't taken for theirs.
        let told = message(&woken("The window is still.", "read it"), unseen(), "", true).text;
        assert!(told.contains("\"read it\"") && !told.contains("<user>"), "{told}");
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
