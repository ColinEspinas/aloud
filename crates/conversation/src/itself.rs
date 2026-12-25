//! What the user asks of the application itself: it is done at once, and the
//! agent never hears of it.

use crate::{
    approval::{self, Verdict, plain},
    people,
};
use screen::machine::Chord;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Asked {
    /// Not to look at the window in front any more.
    Private,
    /// To write this where their cursor is, as they said it.
    Writes(String),
    /// Something of their voice.
    Voice(Voice),
    /// Something of who else it listens to.
    Others(Others),
}

/// What they say of the others.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Others {
    /// It is to listen to this one too.
    LetsIn(String),
    /// Not any more, or to nobody but the user.
    LetsOut(Option<String>),
    /// Nothing is to be left of their voice.
    Forgets(String),
    /// Someone else says what they are called.
    Is(String),
}

/// What they say of their voice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Voice {
    /// What it left alone was from them.
    WasMe,
    /// What it is answering wasn't.
    WasNotMe,
    Forget,
    Learn,
}

/// What `said` asks for, when it is all that it does.
pub fn asked(said: &str) -> Option<Asked> {
    if is_private(&plain(said)) {
        return Some(Asked::Private);
    }
    if let Some(of) = of_voice(&plain(said)) {
        return Some(Asked::Voice(of));
    }
    if let Some(of) = of_others(&plain(said)).or_else(|| lets_in_2(said)) {
        return Some(Asked::Others(of));
    }
    written(said).map(|text| Asked::Writes(text.into()))
}

/// The same, of someone else: they only say who they are. The rest is for the
/// agent, who asks the user.
pub fn asked_by_guest(said: &str) -> Option<Asked> {
    name_said(said).map(|name| Asked::Others(Others::Is(name)))
}

/// What someone says they are called, among other things.
pub fn name_in(said: &str) -> Option<String> {
    said.split([',', '.', '!', '?', ';', ':']).find_map(name_said)
}

/// Who the user says it is, when they are asked about someone, and say yes to
/// it or nothing else.
pub fn yes_it_is(said: &str) -> Option<String> {
    let parts = said.split([',', '.', '!', '?', ';', ':']).filter(|part| !part.trim().is_empty());
    let mut others = parts.filter(|part| approval::verdict(part) != Some(Verdict::Allow));
    let one = others.next().filter(|_| others.next().is_none())?;
    let of = plain(one);
    let of = ["yes ", "oui "].iter().find_map(|yes| of.strip_prefix(yes)).unwrap_or(&of);
    let named = ["it s ", "that s ", "this is ", "it is ", "c est "].iter().find_map(|is| name(of.strip_prefix(is)?))?;
    is_written(&named, one).then_some(named)
}

/// Who the user says someone they are with is, in so many words.
pub fn they_are(said: &str) -> Option<String> {
    const IS: [&str; 17] = [
        "this is ", "that s ", "it s ", "meet ", "her name is ", "his name is ", "their name is ", "she s called ",
        "he s called ", "they re called ", "c est ", "voici ", "je te présente ", "je vous présente ", "elle s appelle ",
        "il s appelle ", "son nom est ",
    ];
    let of = plain(said);
    let of = bare(&of);
    let named = IS.iter().find_map(|is| name(of.strip_prefix(is)?))?;
    is_written(&named, said).then_some(named)
}

/// "Listen to Lina too", as it is often heard: "Listen to Lina 2".
fn lets_in_2(said: &str) -> Option<Others> {
    let of = plain(said);
    let of = bare(&of);
    let of = ["listen to ", "you can listen to "].iter().find_map(|listen| of.strip_prefix(listen))?;
    let named = [" 2", " two", " to"].iter().find_map(|too| name(of.strip_suffix(too)?))?;
    is_written(&named, said).then_some(Others::LetsIn(named))
}

/// How it is asked to listen to someone, before their name and after it.
/// "Listen to Radiohead" is for the agent: nothing in it says "too".
const LETS_IN: [(&str, &[&str]); 12] = [
    ("listen to ", TOO), ("you can listen to ", TOO), ("also listen to ", &[""]), ("you can also listen to ", &[""]),
    ("let ", &["talk to you", "talk to you too", "speak to you", "speak to you too"]),
    ("", &["can talk to you", "can talk to you too", "can speak to you", "can speak to you too"]),
    ("écoute aussi ", &[""]), ("écoutez aussi ", &[""]), ("écoute ", AUSSI), ("écoutez ", AUSSI),
    ("tu peux écouter ", AUSSI),
    ("", &["peut te parler", "peut te parler aussi", "peut aussi te parler", "peut vous parler", "peut aussi vous parler"]),
];
const TOO: &[&str] = &["too", "as well", "also"];
const AUSSI: &[&str] = &["aussi", "également"];
/// How it is asked not to any more.
const LETS_OUT: [&str; 14] = [
    "stop listening to ", "don t listen to ", "do not listen to ", "you can stop listening to ", "n écoute plus ",
    "n écoutez plus ", "arrête d écouter ", "arrêtez d écouter ", "ne écoute plus ", "écoute plus ",
    "tu peux arrêter d écouter ", "ne l écoute plus ", "don t listen any more to ", "stop hearing ",
];
const ONLY_ME: [&str; 16] = [
    "only listen to me", "listen only to me", "listen to me only", "just listen to me", "listen to nobody else",
    "listen to no one else", "stop listening to the others", "stop listening to everyone else", "only me now",
    "n écoute que moi", "écoute que moi", "écoute seulement moi", "écoute moi seulement", "n écoutez que moi",
    "n écoute plus les autres", "n écoute plus que moi",
];
const LATER: [&str; 6] = ["any more", "anymore", "now", "maintenant", "s il te plaît", "please"];
/// What someone is to the user, before their name.
const WHO: [&str; 18] = [
    "my friend ", "my colleague ", "my wife ", "my husband ", "my partner ", "my brother ", "my sister ", "my mother ",
    "my father ", "my son ", "my daughter ", "mon ami ", "mon amie ", "ma collègue ", "mon collègue ", "ma femme ",
    "mon mari ", "ma copine ",
];
/// Who isn't called anything by that.
const NO_NAME: [&str; 26] = [
    "me", "us", "them", "her", "him", "it", "this", "that", "music", "everyone", "everybody", "the", "moi", "nous",
    "eux", "elle", "lui", "ça", "cela", "ceci", "la", "le", "les", "tout", "my", "someone",
];

/// `said`, when it is no more than a name.
fn name(said: &str) -> Option<String> {
    let said = WHO.iter().find_map(|who| said.strip_prefix(who)).unwrap_or(said).trim();
    let words: Vec<&str> = said.split(' ').collect();
    let is_one = !said.is_empty() && words.len() <= 3 && !words.iter().any(|word| NO_NAME.contains(word));
    people::called(said).filter(|_| is_one)
}

fn of_others(said: &str) -> Option<Others> {
    let said = bare(said);
    let said = LATER.iter().find_map(|later| said.strip_suffix(later)?.strip_suffix(' ')).unwrap_or(said);
    if ONLY_ME.contains(&said) {
        return Some(Others::LetsOut(None));
    }
    for (before, after) in LETS_IN {
        let Some(rest) = said.strip_prefix(before) else { continue };
        let named = after.iter().find_map(|after| {
            let named = if after.is_empty() { rest } else { rest.strip_suffix(after)?.strip_suffix(' ')? };
            name(named)
        });
        if let Some(named) = named {
            return Some(Others::LetsIn(named));
        }
    }
    if let Some(named) = LETS_OUT.iter().find_map(|out| name(said.strip_prefix(out)?)) {
        return Some(Others::LetsOut(Some(named)));
    }
    let of = said.split_once(' ').filter(|(does, _)| FORGETS.contains(does)).map(|(_, of)| of)?;
    let french = ["la voix de ", "la voix d "].iter().find_map(|of_whom| of.strip_prefix(of_whom));
    let whose = french.or_else(|| of.strip_suffix(" s voice")).or_else(|| of.strip_suffix(" voice"))?;
    name(whose).map(Others::Forgets)
}

/// The name someone says is theirs. "I'm hungry" isn't one: a name is written
/// with a capital.
fn name_said(said: &str) -> Option<String> {
    const CALLED: [&str; 8] = [
        "my name is ", "you can call me ", "call me ", "je m appelle ", "moi c est ", "appelle moi ",
        "tu peux m appeler ", "mon nom est ",
    ];
    const IS: [&str; 5] = ["i m ", "i am ", "this is ", "je suis ", "c est "];
    const FROM: [&str; 10] = [
        "French", "English", "American", "British", "Canadian", "German", "Italian", "Spanish", "Belgian", "Swiss",
    ];
    const AFTER: [&str; 6] = ["by the way", "here", "too", "au fait", "aussi", "d ailleurs"];
    let of = plain(said);
    let of = bare(&of);
    let of = ["hello ", "hi ", "hey ", "bonjour ", "salut ", "and ", "et "].iter().find_map(|hi| of.strip_prefix(hi)).unwrap_or(of);
    let of = AFTER.iter().find_map(|after| of.strip_suffix(after)?.strip_suffix(' ')).unwrap_or(of);
    if let Some(named) = CALLED.iter().find_map(|is| name(of.strip_prefix(is)?)) {
        return Some(named);
    }
    let named = IS.iter().find_map(|is| name(of.strip_prefix(is)?))?;
    (is_written(&named, said) && !FROM.contains(&named.as_str())).then_some(named)
}

/// Whether `said` has each word of `name` as it is written.
fn is_written(name: &str, said: &str) -> bool {
    name.split(' ').all(|word| said.split(|letter: char| !letter.is_alphanumeric()).any(|one| one == word))
}

/// How what is said of their voice is said. What they say of anyone else's is
/// for the agent.
const WAS_ME: [&str; 12] = [
    "that was me", "it was me", "this was me", "that s me", "it s me", "that was me talking",
    "that was me speaking", "c était moi", "c est moi", "ça c était moi", "c était moi qui parlais",
    "c est moi qui parlais",
];
const WAS_NOT_ME: [&str; 17] = [
    "that wasn t me", "that was not me", "it wasn t me", "it was not me", "this wasn t me", "wasn t me",
    "that s not me", "that isn t me", "it s not me", "ce n était pas moi", "c était pas moi",
    "ce n est pas moi", "c est pas moi", "ça n était pas moi", "ça c était pas moi", "ce n était pas moi qui parlais",
    "c était pas moi qui parlais",
];
const FORGETS: [&str; 12] = [
    "forget", "delete", "erase", "oublie", "efface", "supprime", "oubliez", "effacez", "supprimez", "oublier",
    "effacer", "supprimer",
];
const LEARNS: [&str; 14] = [
    "learn", "recognize", "recognise", "learn to recognize", "learn to recognise", "get to know", "apprends",
    "apprenez", "apprendre", "réapprends", "réapprenez", "reconnais", "reconnaissez", "apprends à reconnaître",
];
const VOICE: [&str; 6] =
    ["my voice", "my voice print", "my voiceprint", "ma voix", "l empreinte de ma voix", "mon empreinte vocale"];
const CAN_YOU: [&str; 6] = ["can you", "could you", "will you", "peux tu", "tu peux", "pouvez vous"];
const ONCE_MORE: [&str; 5] = ["again", "now", "encore", "à nouveau", "maintenant"];

fn of_voice(said: &str) -> Option<Voice> {
    let said = bare(said);
    // "Yes, that was me", "no, that wasn't me".
    let (_, after) = said.split_once(' ').filter(|(first, _)| ANSWERS.contains(first)).unwrap_or(("", said));
    if WAS_ME.contains(&after) {
        return Some(Voice::WasMe);
    }
    if WAS_NOT_ME.contains(&after) {
        return Some(Voice::WasNotMe);
    }
    let said = CAN_YOU.iter().find_map(|can| said.strip_prefix(can)?.strip_prefix(' ')).unwrap_or(said);
    let said = ONCE_MORE.iter().find_map(|more| said.strip_suffix(more)?.strip_suffix(' ')).unwrap_or(said);
    VOICE.iter().filter_map(|voice| said.strip_suffix(voice)?.strip_suffix(' ')).find_map(|does| {
        if FORGETS.contains(&does) {
            return Some(Voice::Forget);
        }
        LEARNS.contains(&does).then_some(Voice::Learn)
    })
}

const ANSWERS: [&str; 8] = ["yes", "no", "but", "hey", "oui", "si", "non", "mais"];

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
    fn what_is_said_of_their_voice_is_understood_in_both_languages() {
        for (said, of) in [
            ("That was me.", Voice::WasMe),
            ("Yes, that was me!", Voice::WasMe),
            ("Hey, it was me.", Voice::WasMe),
            ("C'était moi.", Voice::WasMe),
            ("Mais c'est moi !", Voice::WasMe),
            ("That wasn't me.", Voice::WasNotMe),
            ("No, it wasn’t me.", Voice::WasNotMe),
            ("Ce n'était pas moi.", Voice::WasNotMe),
            ("Non, c'était pas moi !", Voice::WasNotMe),
            ("Forget my voice.", Voice::Forget),
            ("Can you delete my voice print, please?", Voice::Forget),
            ("Oublie ma voix.", Voice::Forget),
            ("Peux-tu effacer l'empreinte de ma voix ?", Voice::Forget),
            ("Learn my voice.", Voice::Learn),
            ("Please learn my voice again.", Voice::Learn),
            ("Apprends ma voix, s'il te plaît.", Voice::Learn),
        ] {
            assert_eq!(asked(said), Some(Asked::Voice(of)), "{said}");
        }
        for said in [
            "That was me who sent it to Lina, last week.", "It was mean.", "Was that me?", "Forget it.",
            "Forget my voice mail.", "Learn my name.", "Raise my voice.", "That wasn't meant for you.",
            "C'est moi qui l'ai envoyé.", "Oublie ma question.", "Baisse ta voix.", "It wasn't me who broke it.",
        ] {
            assert_eq!(asked(said), None, "{said}");
        }
    }

    #[test]
    fn who_else_is_listened_to_is_said_in_both_languages() {
        let lets_in = |name: &str| Others::LetsIn(name.into());
        let lets_out = |name: &str| Others::LetsOut(Some(name.into()));
        for (said, of) in [
            ("Listen to Lina too.", lets_in("Lina")),
            ("You can listen to my friend Lina too, please.", lets_in("Lina")),
            ("Listen to Jean Marc as well.", lets_in("Jean Marc")),
            ("Let Tom talk to you.", lets_in("Tom")),
            ("Lina can talk to you too.", lets_in("Lina")),
            ("Écoute aussi Lina.", lets_in("Lina")),
            ("Tu peux écouter mon amie Éloïse aussi ?", lets_in("Éloïse")),
            ("Lina peut te parler.", lets_in("Lina")),
            ("Listen to Lina 2.", lets_in("Lina")),
            ("Listen to Lina to.", lets_in("Lina")),
            ("Stop listening to Lina.", lets_out("Lina")),
            ("Don't listen to Tom anymore.", lets_out("Tom")),
            ("N'écoute plus Lina, s'il te plaît.", lets_out("Lina")),
            ("Only listen to me.", Others::LetsOut(None)),
            ("N'écoute que moi maintenant.", Others::LetsOut(None)),
            ("Forget Lina's voice.", Others::Forgets("Lina".into())),
            ("Oublie la voix de Tom.", Others::Forgets("Tom".into())),
        ] {
            assert_eq!(asked(said), Some(Asked::Others(of)), "{said}");
        }
        for said in [
            "Listen to Radiohead.", "Listen to this too.", "Listen to chapter 2.", "Listen to the last song by Lina too.", "Let me talk to you.",
            "Écoute la radio aussi.", "Listen to me.", "Forget the voice mail.", "Can you talk to Lina?",
            "Let Lina know that I'm late.", "I'm Lina.",
        ] {
            assert_eq!(asked(said), None, "{said}");
        }
    }

    #[test]
    fn someone_else_says_what_they_are_called() {
        for (said, name) in [
            ("I'm Lina, by the way.", "Lina"), ("Hi, I'm Tom.", "Tom"), ("My name is lina.", "Lina"),
            ("Je suis Lina, au fait.", "Lina"), ("Moi c'est Tom.", "Tom"), ("Je m'appelle Jean-Marc.", "Jean Marc"),
        ] {
            assert_eq!(asked_by_guest(said), Some(Asked::Others(Others::Is(name.into()))), "{said}");
        }
        for said in [
            "I'm hungry.", "I'm French.", "I'm on my way to Lyon.", "Je suis fatigué.", "C'est bon.", "Forget my voice.",
            "Listen to Tom too.", "Don't look at this window.",
        ] {
            assert_eq!(asked_by_guest(said), None, "{said}");
        }
        assert_eq!(name_in("Hi, I'm Lina, what's on at the cinema?").as_deref(), Some("Lina"));
        assert_eq!(name_in("What's on at the cinema?"), None);
    }

    #[test]
    fn the_user_says_who_they_are_with() {
        for said in [
            "This is Lina.", "Meet my friend Lina!", "Her name is Lina.", "C'est Lina.", "Voici Lina.",
            "Je te présente ma collègue Lina.", "Elle s'appelle Lina.",
        ] {
            assert_eq!(they_are(said).as_deref(), Some("Lina"), "{said}");
        }
        for said in ["This is it.", "This is fine.", "C'est bon.", "Voici la suite.", "It's Lina who told me.", "Lina."] {
            assert_eq!(they_are(said), None, "{said}");
        }
    }

    #[test]
    fn who_calls_is_named_by_the_user_with_their_yes() {
        for said in ["Yes, that's Lina.", "It's my friend Lina.", "Oui, c'est Lina !", "Yes, sure. It's Lina."] {
            assert_eq!(yes_it_is(said).as_deref(), Some("Lina"), "{said}");
        }
        for said in ["Yes.", "No, it's Lina.", "Yes, that's fine.", "It's late.", "Oui, c'est bon.", "What time is it?"] {
            assert_eq!(yes_it_is(said), None, "{said}");
        }
    }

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
