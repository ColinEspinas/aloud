//! Notes asked for, or ended, in so many words, and who is there: it is done
//! at once, without the agent. Said in any other way, the agent understands
//! it.

use crate::{
    people::called,
    writing::{bare, is_one_of},
};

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
    "we re done",
    "we are done",
    "that s it for the notes",
    "on a fini",
    "on a termine",
    "nous avons fini",
    "nous avons termine",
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

/// What is heard as another word of the same sound is written as.
const SOUNDS: [(&str, &str); 6] = [
    ("prend", "prends"),
    ("commences", "commence"),
    ("commencer", "commencez"),
    ("arretes", "arrete"),
    ("termines", "termine"),
    ("terminer", "terminez"),
];

/// Whether all `said` asks for is that notes be taken, when it is, or ended.
pub fn asks(said: &str) -> Option<bool> {
    let mut said = bare(said);
    if let Some((heard, is)) = SOUNDS.iter().find(|(heard, _)| said.split(' ').next() == Some(*heard)) {
        said.replace_range(..heard.len(), is);
    }
    if is_one_of(&said, TAKE, false) {
        Some(true)
    } else if is_one_of(&said, END, false) {
        Some(false)
    } else {
        None
    }
}

/// Who the user says is there.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct With {
    pub names: Vec<String>,
    /// How many they are, themselves with the others.
    pub many: Option<usize>,
}

/// What the user says of who speaks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OfVoices {
    /// Who is there.
    With(With),
    /// The voice with this number is called that, or is theirs.
    Is(u32, String),
    IsMe(u32),
    /// Those who may be called that are.
    Are(Vec<String>),
    /// Nobody there is called that.
    IsNot(String),
    /// Whoever they are asked about is called that instead.
    Instead(String),
}

/// Who is there, when `said` asks for notes and says it: "Take notes, I'm with
/// Lina and Tom".
pub fn takes_with(said: &str) -> Option<With> {
    let cuts = said.char_indices().filter(|(_, letter)| *letter == ' ').map(|(at, _)| at);
    cuts.filter(|at| asks(&said[..*at]) == Some(true)).find_map(|at| {
        let rest = said[at..].trim();
        with(rest, false)
    })
}

/// How it is said who is there, before the names.
const BEFORE: &[&str] = &[
    "and i m here with", "i m here with", "i m with", "i am with", "we re with", "we are with", "it s just me and", "just me and",
    "it s me and", "me and", "there s", "there is", "there are", "it s just", "it s", "just", "with", "je suis avec",
    "on est avec", "nous sommes avec", "avec", "il y a", "c est", "juste", "et je suis avec", "and with",
];
/// How it is said how many they are, before the number and after it.
const COUNTED: &[(&str, &str)] = &[
    ("there are", "of us"), ("there s", "of us"), ("", "of us"), ("we are", ""), ("we re", ""), ("we are", "people"),
    ("we re", "people"), ("there are", "people"), ("on est", ""), ("nous sommes", ""), ("on sera", ""),
    ("il y a", "personnes"), ("on est", "personnes"), ("nous sommes", "personnes"),
];
const ALONE: &[&str] = &[
    "just me", "only me", "nobody", "no one", "it s just me", "i m alone", "juste moi", "moi seul", "moi seule", "personne",
    "je suis seul", "je suis seule",
];
const NUMBERS: [(&str, &str); 12] = [
    ("one", "un"), ("two", "deux"), ("three", "trois"), ("four", "quatre"), ("five", "cinq"), ("six", "six"),
    ("seven", "sept"), ("eight", "huit"), ("nine", "neuf"), ("ten", "dix"), ("eleven", "onze"), ("twelve", "douze"),
];
/// Themselves, in a list of names.
const ME: [&str; 4] = ["me", "myself", "moi", "i"];
/// What is written with a capital at the start of a sentence, or always, and
/// is nobody's name.
const NO_NAMES: &[&str] = &[
    "yes", "yeah", "no", "ok", "okay", "right", "well", "so", "and", "but", "the", "a", "an", "my", "our", "this", "that", "it",
    "i", "you", "we", "he", "she", "they", "what", "who", "when", "where", "why", "how", "hello", "hi", "thanks", "thank", "please",
    "sorry", "good", "great", "sure", "maybe", "now", "then", "here", "there", "nobody", "everyone", "everybody", "someone",
    "nothing", "stop", "wait", "mm", "um", "uh", "oh", "ah", "monday", "tuesday", "wednesday", "thursday", "friday", "saturday",
    "sunday", "january", "february", "march", "april", "june", "july", "august", "september", "october", "november", "december",
    "english", "french", "oui", "ouais", "non", "bon", "ben", "alors", "et", "mais", "le", "la", "les", "un", "une", "mon", "ma", "mes",
    "notre", "nos", "ce", "cette", "ca", "je", "tu", "il", "elle", "on", "nous", "vous", "ils", "elles", "quoi", "qui", "quand", "ou",
    "pourquoi", "comment", "bonjour", "salut", "merci", "pardon", "voila", "maintenant", "ici", "personne", "quelqu", "rien",
    "attends", "attendez", "euh", "exactement", "exactly", "absolutely", "perfect", "parfait", "correct", "true", "vrai",
];

/// A number, in figures or in words.
fn number(said: &str) -> Option<usize> {
    let said = bare(said);
    let words = NUMBERS.iter().position(|(english, french)| said == *english || said == *french);
    said.parse().ok().or(words.map(|at| at + 1)).filter(|many| (1..=30).contains(many))
}

/// A name, when that is all it is: one to three words, each with a capital.
fn name(said: &str) -> Option<String> {
    let words: Vec<&str> = said.split_whitespace().collect();
    let is = |word: &&str| {
        let letters = word.chars().all(|letter| letter.is_alphabetic() || matches!(letter, '-' | '\'' | '’'));
        letters && word.starts_with(char::is_uppercase) && !NO_NAMES.contains(&bare(word).as_str())
    };
    ((1..=3).contains(&words.len()) && words.iter().all(is)).then(|| called(said))?
}

/// The names in `said`, when there is nothing else in it.
fn names(said: &str) -> Option<Vec<String>> {
    let mut names = Vec::new();
    let said = said.replace([',', '&', ';'], " , ");
    let words: Vec<&str> = said.split_whitespace().collect();
    for one in words.split(|word| matches!(*word, "," | "and" | "et")).filter(|one| !one.is_empty()) {
        let one = one.join(" ");
        if !ME.contains(&bare(&one).as_str()) {
            names.push(name(&one)?);
        }
    }
    (!names.is_empty()).then_some(names)
}

/// Who `said` says is there, when that is all it does. Names alone are only
/// that when the user was `asked`.
pub fn with(said: &str, asked: bool) -> Option<With> {
    let said = said.trim().trim_end_matches(['.', '!', ',', '…']).trim();
    let whole = bare(said);
    if ALONE.contains(&whole.as_str()) {
        return asked.then_some(With { names: Vec::new(), many: Some(1) });
    }
    let many = COUNTED.iter().find_map(|(before, after)| {
        number(whole.strip_prefix(before)?.strip_suffix(after)?.trim())
    });
    if let Some(many) = many.or_else(|| number(&whole).filter(|_| asked)) {
        return Some(With { names: Vec::new(), many: Some(many) });
    }
    // The words before the names, however they are written.
    let words: Vec<(usize, &str)> = said.split_whitespace().map(|word| (word.as_ptr() as usize - said.as_ptr() as usize, word)).collect();
    let after = (1..words.len()).rev().find(|at| BEFORE.contains(&bare(&said[..words[*at].0]).as_str())).map(|at| words[at].0);
    let rest = match after {
        Some(after) => &said[after..],
        None if asked => said,
        None => return None,
    };
    Some(With { names: names(rest)?, many: None })
}

/// What stands before the number of a voice, and between it and the name.
const VOICES: [&str; 6] = ["voice", "voice number", "voix", "la voix", "la voix numero", "voix numero"];
const IS: [&str; 6] = ["is", "s", "was", "c est", "est", "c etait"];
const ARE: [&str; 6] = ["that was", "it was", "that s", "it s", "c etait", "c est"];
const IS_NOT: &[&str] = &[
    "that wasn t", "that was not", "it wasn t", "it was not", "that s not", "that isn t", "it s not", "this isn t", "there was no",
    "there s no", "ce n etait pas", "c etait pas", "ce n est pas", "c est pas", "il n y avait pas",
];

/// Who `said` says it was, when it answers no to whether it was someone else.
pub fn instead(said: &str) -> Option<String> {
    let (no, rest) = said.trim().split_once([',', '.', '!', ' '])?;
    if !["no", "nope", "non"].contains(&bare(no).as_str()) {
        return None;
    }
    match of_voices(rest)? {
        OfVoices::Are(names) => names.into_iter().next(),
        _ => None,
    }
}

/// What `said` says of whose a voice is, when that is all it does.
pub fn of_voices(said: &str) -> Option<OfVoices> {
    let said = said.trim().trim_end_matches(['.', '!', '…']).trim();
    let words: Vec<(usize, &str)> = said.split_whitespace().map(|word| (word.as_ptr() as usize - said.as_ptr() as usize, word)).collect();
    // The name is last: what is before it, without the words of politeness.
    let of_name = words.iter().skip(1).find_map(|(at, _)| {
        let (before, last) = (bare(&said[..*at]), &said[*at..]);
        let polite = ["no ", "non ", "actually ", "en fait ", "and ", "et "];
        let before = polite.iter().find_map(|word| before.strip_prefix(word)).unwrap_or(&before);
        let voice = IS.iter().find_map(|is| before.strip_suffix(is)?.strip_suffix(' ')).and_then(|voice| {
            VOICES.iter().rev().find_map(|word| number(voice.strip_prefix(word)?.strip_prefix(' ')?))
        });
        if ["me", "moi", "mine", "la mienne"].contains(&bare(last).as_str()) {
            return Some(OfVoices::IsMe(voice? as u32));
        }
        let name = name(last)?;
        if IS_NOT.contains(&before) {
            return Some(OfVoices::IsNot(name));
        }
        Some(OfVoices::Is(voice? as u32, name))
    });
    let are = |(at, _): &(usize, &str)| {
        let before = bare(&said[..*at]);
        let before = ["yes ", "oui "].iter().find_map(|yes| before.strip_prefix(yes)).unwrap_or(&before);
        ARE.contains(&before).then(|| names(&said[*at..]))?.map(OfVoices::Are)
    };
    of_name.or_else(|| words.iter().skip(1).find_map(are))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn there(names: &[&str], many: Option<usize>) -> Option<With> {
        Some(With { names: names.iter().map(|name| name.to_string()).collect(), many })
    }

    #[test]
    fn who_is_there_is_said_with_the_notes_that_are_asked_for() {
        for (said, names) in [
            ("Take notes, I'm with Lina and Tom.", &["Lina", "Tom"][..]),
            ("Take notes. I'm with Lina.", &["Lina"]),
            ("Can you take notes? I'm here with Marie Curie, Tom and Éloïse.", &["Marie Curie", "Tom", "Éloïse"]),
            ("Take notes with Lina and Tom.", &["Lina", "Tom"]),
            ("Prends des notes, je suis avec Lina et Jean-Paul.", &["Lina", "Jean-Paul"]),
            ("Prend des notes, je suis avec Lina et Tom.", &["Lina", "Tom"]),
            ("Prenez des notes avec Lina.", &["Lina"]),
        ] {
            assert_eq!(takes_with(said), there(names, None), "{said}");
        }
        assert_eq!(takes_with("Take notes, there are four of us."), there(&[], Some(4)));
        assert_eq!(takes_with("Prends des notes, on est 3."), there(&[], Some(3)));
        for said in ["Take notes.", "Take notes with the red pen.", "Take notes about Lina and Tom.", "I'm with Lina.", "Take notes, I'm with the team."] {
            assert_eq!(takes_with(said), None, "{said}");
        }
    }

    #[test]
    fn who_is_with_them_is_answered_in_a_few_words_and_nothing_else_is_an_answer() {
        for (said, names, many) in [
            ("Lina and Tom.", &["Lina", "Tom"][..], None),
            ("Lina.", &["Lina"], None),
            ("It's me, Lina and Tom.", &["Lina", "Tom"], None),
            ("Just me and Lina.", &["Lina"], None),
            ("There are four of us.", &[], Some(4)),
            ("Four of us", &[], Some(4)),
            ("Four.", &[], Some(4)),
            ("Just me.", &[], Some(1)),
            ("Avec Lina et Tom.", &["Lina", "Tom"], None),
            ("On est quatre.", &[], Some(4)),
            ("Lina, Tom et moi.", &["Lina", "Tom"], None),
        ] {
            assert_eq!(with(said, true), there(names, many), "{said}");
        }
        for said in ["Yes.", "Okay.", "Thursday.", "The chairs come on Thursday.", "Lina ordered the chairs.", "So, where were we?", "", "Bon, alors."] {
            assert_eq!(with(said, true), None, "{said}");
        }
        // Unasked, names alone say nothing.
        assert_eq!((with("Lina and Tom.", false), with("I'm with Lina.", false)), (None, there(&["Lina"], None)));
    }

    #[test]
    fn whose_a_voice_is_is_said_in_both_languages() {
        for (said, number, name) in [
            ("Voice 3 is Nora.", 3, "Nora"),
            ("No, voice three is Nora", 3, "Nora"),
            ("Voice 2 was Jean-Paul.", 2, "Jean-Paul"),
            ("La voix 3, c'est Nora.", 3, "Nora"),
            ("Voix deux est Marie Curie.", 2, "Marie Curie"),
        ] {
            assert_eq!(of_voices(said), Some(OfVoices::Is(number, name.into())), "{said}");
        }
        for (said, name) in [("That wasn't Tom.", "Tom"), ("No, that's not Lina.", "Lina"), ("Ce n'était pas Tom.", "Tom"), ("C'était pas Tom !", "Tom")] {
            assert_eq!(of_voices(said), Some(OfVoices::IsNot(name.into())), "{said}");
        }
        for (said, names) in [("Yes, that was Lina and Tom.", &["Lina", "Tom"][..]), ("C'était Lina.", &["Lina"])] {
            let names = names.iter().map(|name| name.to_string()).collect();
            assert_eq!(of_voices(said), Some(OfVoices::Are(names)), "{said}");
        }
        for said in ["No, it was Nora.", "No, that's Nora!", "No. That was Nora.", "Non, c'était Nora."] {
            assert_eq!(instead(said).as_deref(), Some("Nora"), "{said}");
        }
        for said in ["No.", "Yes, that was Nora.", "No, that wasn't Lina.", "No, it was late.", "Nora."] {
            assert_eq!(instead(said), None, "{said}");
        }
        for said in ["Voice 2 is me.", "La voix deux, c'est moi."] {
            assert_eq!(of_voices(said), Some(OfVoices::IsMe(2)), "{said}");
        }
        for said in ["Voice 3 is loud.", "Nora is here.", "That wasn't good.", "That wasn't me.", "The voice is Nora.", "Voice 3."] {
            assert_eq!(of_voices(said), None, "{said}");
        }
    }

    #[test]
    fn notes_are_asked_for_and_ended_in_both_languages() {
        for said in [
            "Take notes.",
            "Can you take notes, please?",
            "Okay, start taking notes.",
            "Prends des notes.",
            "Prend des notes.",
            "Est-ce que tu peux prendre des notes ?",
            "Prenez des notes de la réunion, s'il vous plaît.",
        ] {
            assert_eq!(asks(said), Some(true), "{said}");
        }
        for said in ["Stop taking notes.", "Okay, stop the notes.", "Arrête de prendre des notes.", "Arrête les notes !", "Terminer les notes."] {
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
