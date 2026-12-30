//! Whether it is called by its name, from the words that were heard.
//!
//! A name is seldom written as the user writes it: "Aloud" is heard as
//! allowed, as Alaoud, as à Laoud. What is compared is roughly how each
//! sounds, in both languages at once, and only near the start of a sentence.

/// Said to it before its name, and nothing by themselves.
const CALLS: [&str; 40] = [
    "hey", "hi", "hello", "ok", "okay", "oh", "ah", "eh", "hé", "so", "well", "now", "um", "uh", "and",
    "right", "alright", "anyway", "dis", "dites", "moi", "bon", "alors", "euh", "salut", "bonjour", "bonsoir",
    "et", "donc", "du", "coup", "bah", "ben", "bref", "voilà", "hop", "tiens", "allez", "en", "fait",
];
/// Said before it too, and part of what it is asked.
const SAID: [&str; 21] = [
    "yes", "yeah", "no", "thanks", "thank", "you", "please", "stop", "wait", "cancel", "but", "oui",
    "ouais", "non", "merci", "arrête", "attends", "annule", "mais", "stoppe", "attendez",
];
/// The most of these there are: "euh, du coup, dis-moi".
const BEFORE: usize = 5;

/// How a word sounds, roughly: its consonants, and the vowels before, between
/// and after them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Sound {
    consonants: Vec<char>,
    /// One more than there are consonants.
    vowels: Vec<String>,
}

fn unaccented(letter: char) -> &'static str {
    match letter {
        'à' | 'â' | 'ä' | 'á' | 'ã' | 'å' => "a",
        'é' | 'è' | 'ê' | 'ë' => "e",
        'î' | 'ï' | 'í' => "i",
        'ô' | 'ö' | 'ó' | 'õ' => "o",
        'û' | 'ù' | 'ü' | 'ú' => "u",
        'ç' => "s",
        'ñ' => "n",
        'œ' => "e",
        'æ' => "e",
        _ => "",
    }
}

impl Sound {
    fn of(words: &str) -> Self {
        let mut letters: Vec<char> = Vec::new();
        for letter in words.to_lowercase().chars() {
            if letter.is_ascii_alphanumeric() {
                letters.push(letter);
            } else {
                letters.extend(unaccented(letter).chars());
            }
        }
        let mut sound = Self { consonants: Vec::new(), vowels: vec![String::new()] };
        let mut at = 0;
        while at < letters.len() {
            let next = letters.get(at + 1).copied().unwrap_or(' ');
            // The last e of a word is mute, after a consonant.
            if letters[at] == 'e' && next == ' ' && at > 1 && !"aeiouy".contains(letters[at - 1]) {
                break;
            }
            let soft = "eiy".contains(next);
            let mut taken = 1;
            let mut pair = |is: char| {
                taken = 2;
                is
            };
            let consonants: Vec<char> = match letters[at] {
                'a' if "uw".contains(next) => {
                    sound.vowel(pair('o'));
                    vec![]
                }
                'a' if "iy".contains(next) => {
                    sound.vowel(pair('e'));
                    vec![]
                }
                'e' if next == 'a' && letters.get(at + 2) == Some(&'u') => {
                    sound.vowel('o');
                    taken = 3;
                    vec![]
                }
                'o' if "uwoa".contains(next) => {
                    sound.vowel(pair('o'));
                    vec![]
                }
                'a' => {
                    sound.vowel('a');
                    vec![]
                }
                'e' | 'i' | 'y' => {
                    sound.vowel('e');
                    vec![]
                }
                'o' | 'u' => {
                    sound.vowel('o');
                    vec![]
                }
                'h' => vec![],
                'c' | 's' if next == 'h' => vec![pair('x')],
                'p' if next == 'h' => vec![pair('f')],
                't' if next == 'h' => vec![pair('t')],
                'g' if next == 'n' => vec![pair('n')],
                'q' if next == 'u' => vec![pair('k')],
                'c' if soft => vec!['s'],
                'c' | 'q' => vec!['k'],
                'g' if soft => vec!['j'],
                'z' => vec!['s'],
                'x' => vec!['k', 's'],
                letter => vec![letter],
            };
            for one in consonants {
                // Two of the same are one.
                let doubled = sound.consonants.last() == Some(&one)
                    && sound.vowels.last().is_some_and(String::is_empty);
                if !doubled {
                    sound.consonants.push(one);
                    sound.vowels.push(String::new());
                }
            }
            at += taken;
        }
        sound
    }

    fn vowel(&mut self, vowel: char) {
        if let Some(last) = self.vowels.last_mut()
            && !last.ends_with(vowel)
        {
            last.push(vowel);
        }
    }

    /// The same without its last consonant, when it ends with one and there is
    /// enough left to tell it by: "Allo" is, what is left of "Bob" is any "beau".
    fn unended(&self) -> Option<Self> {
        let [consonants @ .., _] = &self.consonants[..] else { return None };
        let [vowels @ .., last] = &self.vowels[..] else { return None };
        let told = !consonants.is_empty() && vowels.iter().filter(|vowels| !vowels.is_empty()).count() > 1;
        (last.is_empty() && told)
            .then(|| Self { consonants: consonants.to_vec(), vowels: vowels.to_vec() })
    }

    /// Whether `heard` may be this one, as it was written by who heard it.
    fn may_be(&self, heard: &Sound) -> bool {
        if self.consonants != heard.consonants {
            return false;
        }
        // Of a name with one consonant, each vowel tells.
        if self.consonants.len() < 2 {
            return self.vowels == heard.vowels;
        }
        self.vowels.iter().zip(&heard.vowels).enumerate().all(|(at, (is, heard))| {
            if at == 0 && !is.is_empty() {
                return !heard.is_empty();
            }
            // One vowel may be heard as two, not as another.
            let mut left = is.chars().peekable();
            for vowel in heard.chars() {
                left.next_if_eq(&vowel);
            }
            left.peek().is_none()
                && heard.chars().count() <= is.chars().count() + usize::from(!is.is_empty())
        })
    }
}

/// Whether one of these names may have been heard for the other: "Lena" for
/// Lina.
pub fn sound_alike(one: &str, other: &str) -> bool {
    let (one, other) = (Sound::of(one), Sound::of(other));
    one != Sound::of("") && (one.may_be(&other) || other.may_be(&one))
}

/// A word that was heard, and whether a mark parts it from the next.
struct Word<'a> {
    text: &'a str,
    parted: bool,
    /// Where what follows it begins.
    after: usize,
}

/// The name it is called by.
#[derive(Clone, Debug)]
pub struct Name {
    sound: Sound,
    words: usize,
}

impl Name {
    pub fn new(name: &str) -> Self {
        Self {
            sound: Sound::of(name),
            words: name.split_whitespace().count().max(1),
        }
    }

    /// What it is asked in `heard`, when it is called there: without its name,
    /// and with nothing of what was said before to someone else.
    pub fn called(&self, heard: &str) -> Option<String> {
        if self.sound == Sound::of("") {
            return None;
        }
        let mut start = 0;
        while start < heard.len() {
            let end = heard[start..]
                .find(['.', '!', '?', '…', '\n'])
                .map_or(heard.len(), |at| start + at + 1);
            if let Some(rest) = self.starts(&heard[start..end], &heard[start..]) {
                return Some(rest);
            }
            start = end;
            while !heard.is_char_boundary(start) {
                start += 1;
            }
        }
        None
    }

    /// Whether `heard` may begin with it all the same, its last consonant not
    /// heard, as French has it: "Allo" for Aloud. That is another word too: it is
    /// only taken with what they want after it.
    pub fn is_nearly(&self, heard: &str) -> bool {
        let Some(sound) = self.sound.unended().filter(|_| self.words == 1) else { return false };
        let words = words(heard);
        let calls = |word: &Word| CALLS.contains(&word.text.to_lowercase().as_str());
        let at = words.iter().take(BEFORE).take_while(|word| calls(word)).count();
        let is = words.get(at).is_some_and(|word| sound.may_be(&Sound::of(word.text)));
        is && words.len() > at + 2
    }

    /// Whether `said` has the name anywhere: the voice says it itself.
    pub fn is_in(&self, said: &str) -> bool {
        let words = words(said);
        (0..words.len()).any(|at| self.is_at(&words, at).is_some())
    }

    /// The same for one `sentence`, the first of `heard`.
    fn starts(&self, sentence: &str, heard: &str) -> Option<String> {
        let words = words(sentence);
        for at in 0..words.len().min(BEFORE + 1) {
            if let Some(last) = self.is_at(&words, at) {
                let before = words[..at].iter().map(|word| word.text);
                let calls = |word: &str| CALLS.contains(&word.to_lowercase().as_str());
                let kept: Vec<&str> = before.skip_while(|word| calls(word)).collect();
                let after = heard[words[last].after..]
                    .trim_start_matches(|letter: char| !letter.is_alphanumeric() && letter != '/');
                return Some(match (kept.is_empty(), after.is_empty()) {
                    (true, _) => after.into(),
                    (false, true) => kept.join(" "),
                    (false, false) => format!("{}, {after}", kept.join(" ")),
                });
            }
            let word = words[at].text.to_lowercase();
            if !CALLS.contains(&word.as_str()) && !SAID.contains(&word.as_str()) {
                return None;
            }
        }
        None
    }

    /// The last of the words the name is, when it begins `at` that one.
    fn is_at(&self, words: &[Word], at: usize) -> Option<usize> {
        let mut said = String::new();
        for (count, word) in words[at..].iter().take(self.words + 1).enumerate() {
            said.push_str(word.text);
            let last = at + count;
            // One word more than it has is what follows, or the name cut in
            // two: "a loud noise" isn't, "a loud, open this" is.
            let whole = count < self.words || word.parted || last + 1 == words.len();
            if whole && self.sound.may_be(&Sound::of(&said)) {
                return Some(last);
            }
            if word.parted {
                break;
            }
        }
        None
    }
}

/// The words of `text`, an elision with what it is said with.
fn words(text: &str) -> Vec<Word<'_>> {
    let inside = |letter: char| letter.is_alphanumeric() || matches!(letter, '\'' | '’');
    let mut words = Vec::new();
    let mut from = None;
    for (at, letter) in text.char_indices().chain([(text.len(), ' ')]) {
        match (from, inside(letter)) {
            (None, true) => from = Some(at),
            (Some(start), false) => {
                let parted = text[at..].trim_start().starts_with(|next: char| !inside(next));
                words.push(Word { text: &text[start..at], parted, after: at });
                from = None;
            }
            _ => {}
        }
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    fn called(name: &str, heard: &str) -> Option<String> {
        Name::new(name).called(heard)
    }

    /// As the recogniser wrote it, said by voices of both languages.
    #[test]
    fn it_answers_to_its_name_however_it_is_written() {
        for (heard, asked) in [
            ("Aloud, open the file.", "open the file."),
            ("Allowed open the file.", "open the file."),
            ("Allowed. Move it to 3.", "Move it to 3."),
            ("Aloud", ""),
            ("Allowed.", ""),
            ("Hey aloud, what's next?", "what's next?"),
            ("Okay, allowed stop.", "stop."),
            ("So aloud where were we?", "where were we?"),
            ("A loud, open the file.", "open the file."),
            ("Haloud ouvre le fichier.", "ouvre le fichier."),
            ("Alaoud mets-le à trois.", "mets-le à trois."),
            ("Allude ouvre le fichier.", "ouvre le fichier."),
            ("E Laoud, quelle heure est-il ?", "quelle heure est-il ?"),
            ("Euh, à Laoud, on en était où ?", "on en était où ?"),
            ("A lud, quelle heure est-il ?", "quelle heure est-il ?"),
            ("Stop, Aloud.", "Stop"),
            ("Non Aloud, pas celui-là.", "Non, pas celui-là."),
            ("Du coup Aloud, ouvre le fichier.", "ouvre le fichier."),
            ("Euh, bon, dis-moi Aloud, il est quelle heure ?", "il est quelle heure ?"),
            ("Right, aloud, open the file.", "open the file."),
        ] {
            assert_eq!(called("Aloud", heard).as_deref(), Some(asked), "{heard}");
        }
    }

    #[test]
    fn what_sounds_like_its_name_isn_t_it() {
        for heard in [
            "It's allowed.",
            "Is it allowed to park here?",
            "What time is it allowed?",
            "Read it out loud, please.",
            "A lot of people came.",
            "A lot.",
            "A loud noise woke me up.",
            "Along the road there was a cloud.",
            "How loud is it?",
            "Allow me to explain.",
            "Cloud storage is full.",
            "Claude, open the file.",
            "Allô, tu m'entends ?",
            "Allo ?",
            "Alors, on y va.",
            "Allons au marché.",
            "À l'aide !",
            "A l'aide.",
            "Aled.",
            "Il a loué une voiture.",
            "Alain, viens voir.",
            "À l'eau, les enfants.",
            "Allez, on se dépêche.",
            "Alouette, gentille alouette.",
            "La houle est forte.",
            "Hello.",
            "",
        ] {
            assert_eq!(called("Aloud", heard), None, "{heard}");
        }
    }

    #[test]
    fn its_end_may_not_be_heard() {
        let nearly = |name: &str, heard: &str| Name::new(name).is_nearly(heard);
        for heard in ["Allo ouvre le fichier.", "Euh, allô, quelle heure est-il ?", "Allow open the file."] {
            assert!(nearly("Aloud", heard), "{heard}");
        }
        for heard in [
            "Allô ?",
            "Allo, oui ?",
            "Hello, open the file.",
            "Alors, on y va demain.",
            "Allons au marché demain.",
            "À la une ce soir.",
            "Il a dit allô à tout le monde.",
            "",
        ] {
            assert!(!nearly("Aloud", heard), "{heard}");
        }
        // One that ends with a vowel is all there, and so is a short one.
        assert!(!nearly("Léa", "Les amis, ouvrez-le vite."));
        assert!(!nearly("Al", "À la une ce soir."));
        assert!(!nearly("Bob", "Beau travail, tout le monde."));
    }

    #[test]
    fn it_is_called_at_the_start_of_any_sentence() {
        assert_eq!(
            called("Aloud", "On y va demain. Aloud, note-le. Pour neuf heures."),
            Some("note-le. Pour neuf heures.".into())
        );
        assert_eq!(called("Aloud", "On en parlait hier avec Aloud, note-le."), None);
    }

    #[test]
    fn any_name_will_do() {
        for (name, heard, asked) in [
            ("Jarvis", "Jarvis, open it.", Some("open it.")),
            ("Jarvis", "Hey Jarvice open it.", Some("open it.")),
            ("Léa", "Leah, ouvre-le.", Some("ouvre-le.")),
            ("Léa", "Les amis, ouvrez-le.", None),
            ("Léa", "Là, ouvre-le.", None),
            ("Max", "Max ouvre-le.", Some("ouvre-le.")),
            ("Max", "Mais ouvre-le.", None),
            ("Bob", "Bob arrête.", Some("arrête.")),
            ("Bob", "Bon, on y va demain.", None),
            ("Bob", "Bobby is coming at noon.", None),
            ("Claude", "Cloud, open it.", Some("open it.")),
            ("Mon ami", "Mon ami, ouvre-le.", Some("ouvre-le.")),
            ("Mon ami", "Mon amie ouvre-le.", Some("ouvre-le.")),
            ("Mon ami", "Mon amour, ouvre-le.", None),
            ("", "Ouvre-le.", None),
            ("…", "Ouvre-le.", None),
        ] {
            assert_eq!(called(name, heard).as_deref(), asked, "{name}: {heard}");
        }
    }

    #[test]
    fn it_knows_when_the_voice_says_its_name() {
        let name = Name::new("Aloud");
        assert!(name.is_in("Sure. You can call me Aloud, or anything else."));
        assert!(!name.is_in("Sure, it is open."));
    }
}
