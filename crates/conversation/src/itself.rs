//! What the user asks of the application itself: it is done at once, and the
//! agent never hears of it.

use crate::approval::plain;
use screen::machine::Chord;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Asked {
    /// Not to look at the window in front any more.
    Private,
    /// To write this where their cursor is, as they said it.
    Writes(String),
}

/// What `said` asks for, when it is all that it does.
pub fn asked(said: &str) -> Option<Asked> {
    if is_private(&plain(said)) {
        return Some(Asked::Private);
    }
    written(said).map(|text| Asked::Writes(text.into()))
}

/// How it is asked to write what comes next, and whether nothing else than
/// words can come after it: "write Lina an answer" is for the agent.
const WRITE: [(&str, bool); 9] = [
    ("type", true), ("tape", true), ("tapez", true), ("write", false), ("dictate", true),
    ("dictation", true), ("dictée", true), ("écris", false), ("écrivez", false),
];
/// How what is written to someone begins.
const BEGINS: [&str; 24] = [
    "hello", "hi", "hey", "dear", "thanks", "thank", "yes", "no", "sorry", "see", "good", "ok", "bonjour",
    "bonsoir", "salut", "coucou", "cher", "chère", "merci", "oui", "non", "désolé", "désolée", "je",
];
/// Where it goes, or what comes next: the agent is to see to it.
const ELSEWHERE: [&str; 12] = [
    "field", "box", "bar", "cell", "champ", "case", "barre", "cellule", "then", "puis", "ensuite", "please",
];
const THERE: [&str; 6] = [" here", " there", " ici", " là", " in it", " dedans"];

/// What comes after "Type:". The silence after it is what tells their words
/// from the rest, as in "type my address there": it is heard as the end of a
/// sentence, as a comma, or only makes a capital of the next letter.
fn written(said: &str) -> Option<&str> {
    let mut said = said.trim();
    for polite in ["please ", "Please ", "Please, "] {
        said = said.strip_prefix(polite).unwrap_or(said);
    }
    let (verb, rest) = said.split_at(said.find(|letter: char| !letter.is_alphabetic())?);
    let verb = verb.to_lowercase();
    let (_, only_words) = WRITE.iter().find(|(one, _)| *one == verb)?;
    let rest = rest.trim_start();
    let text = rest.trim_start_matches([':', '.', '…', ',', ' ', '\u{a0}']).trim();
    let words = plain(text);
    if words.is_empty() || POLITE.contains(&words.as_str()) {
        return None;
    }
    if rest.starts_with([':', '.', '…']) {
        return Some(text);
    }
    let first = words.split(' ').next().unwrap_or_default();
    let waited = rest.starts_with(',')
        || text.starts_with(char::is_uppercase) && (*only_words || BEGINS.contains(&first));
    let for_the_agent = words.split(' ').any(|word| ELSEWHERE.contains(&word))
        || THERE.iter().any(|there| words.ends_with(there))
        // "Lina's address", and the name of a key.
        || text.split(' ').next().is_some_and(|first| first.ends_with("'s") || first.ends_with("’s"))
        || Chord::read(&words).is_some();
    (waited && !for_the_agent).then_some(text)
}

/// How it is asked not to look, what at, and until when.
const DONT_LOOK: [&str; 18] = [
    "don t look at", "do not look at", "dont look at", "stop looking at", "never look at", "don t watch",
    "stop watching", "ne regarde pas", "ne regarde plus", "ne regardez pas", "ne regardez plus",
    "regarde pas", "regarde plus", "regardez pas", "arrête de regarder", "arrêtez de regarder",
    "ne regarde jamais", "ne regardez jamais",
];
const THIS: [&str; 34] = [
    "this", "that", "it", "this window", "that window", "this page", "that page", "this site",
    "this website", "this app", "this application", "this program", "this one", "that one", "my screen here",
    "ça", "ceci", "cela", "cette fenêtre", "cette page", "ce site", "cette appli", "cette application",
    "ce programme", "ce logiciel", "celle ci", "celui ci", "cette fenêtre ci", "cette page ci", "ici",
    "là", "cet onglet", "this tab", "ce document",
];
const PRIVATE: [&str; 10] = [
    "this is private", "that is private", "that s private", "it s private", "keep this private",
    "c est privé", "ceci est privé", "cette fenêtre est privée", "cette page est privée", "ce site est privé",
];
const ANY_MORE: [&str; 6] = ["any more", "anymore", "again", "ever again", "from now on", "désormais"];
const POLITE: [&str; 7] = [
    "please", "s il te plaît", "s il vous plaît", "hey", "ok", "d accord", "attends",
];

/// Without the words of politeness at its ends.
fn bare(said: &str) -> &str {
    let mut said = said;
    loop {
        let before = said;
        for polite in POLITE {
            said = said.strip_prefix(polite).filter(|rest| rest.starts_with(' ')).unwrap_or(said).trim_start();
            said = said.strip_suffix(polite).filter(|rest| rest.ends_with(' ')).unwrap_or(said).trim_end();
        }
        if said == before {
            return said;
        }
    }
}

fn is_private(said: &str) -> bool {
    let said = bare(said);
    if PRIVATE.contains(&said) {
        return true;
    }
    DONT_LOOK.iter().filter_map(|how| said.strip_prefix(how)?.strip_prefix(' ')).any(|what| {
        THIS.contains(&what)
            || ANY_MORE.iter().any(|when| what.strip_suffix(when).is_some_and(|what| THIS.contains(&what.trim_end())))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_comes_after_type_is_written_as_it_was_said() {
        for (said, text) in [
            ("Type: Hello Lina, I'll be there at nine.", "Hello Lina, I'll be there at nine."),
            ("Please type: 15:30", "15:30"),
            ("Type... Hello.", "Hello."),
            ("Write. See you on Friday!", "See you on Friday!"),
            ("Écrivez : bonjour à tous", "bonjour à tous"),
            ("Tapez\u{a0}: merci", "merci"),
            // As the recogniser hears a silence after it, most often.
            ("Type Hello Lina, I will be there at 9.", "Hello Lina, I will be there at 9."),
            ("type, hello Lina, I will be there at 9.", "hello Lina, I will be there at 9."),
            ("Type, see you on Friday.", "see you on Friday."),
            ("Please type, thank you for your help.", "thank you for your help."),
            ("Écrivez Bonjour Lina, je serai là à 9h.", "Bonjour Lina, je serai là à 9h."),
            ("Tapez, merci pour votre aide.", "merci pour votre aide."),
            ("Écrivez. Bonjour à tous.", "Bonjour à tous."),
        ] {
            assert_eq!(asked(said), Some(Asked::Writes(text.into())), "{said}");
        }
        for said in [
            "Type my address in the second field.",
            "Type it.",
            "Write. Please.",
            "Type:",
            "What type: a cat or a dog?",
            "Write an answer: I can't come.",
            "Look at the type. Is it right?",
            "Type hello Lina I will be late.",
            "Type Lina's address in the second field.",
            "Type Lina in the search box.",
            "Type Enter.",
            "Type, then send it.",
            "Type Ana there.",
            "Type 2 diabetes, what is it?",
            "Write Lina an answer.",
            "Write Python code that sorts a list.",
            "Écris à Lina que je suis en retard.",
            "Écrivez Lina dans le champ.",
        ] {
            assert_eq!(asked(said), None, "{said}");
        }
    }

    #[test]
    fn not_to_look_is_asked_of_the_application() {
        for said in [
            "Don't look at this.",
            "Please don't look at this window any more.",
            "Stop looking at that, please.",
            "Never look at this site.",
            "This is private.",
            "Ne regarde pas ça.",
            "Ne regardez plus cette fenêtre, s'il vous plaît.",
            "Arrête de regarder.\u{a0}ça",
            "C'est privé !",
        ] {
            assert_eq!(asked(said), Some(Asked::Private), "{said}");
        }
        for said in [
            "Don't look at this file, read the other one.",
            "Don't look at my calendar.",
            "Look at this.",
            "Is this private?",
            "Don't look at it that way.",
            "Ne regarde pas si c'est ouvert.",
            "What is this?",
        ] {
            assert_eq!(asked(said), None, "{said}");
        }
    }
}
