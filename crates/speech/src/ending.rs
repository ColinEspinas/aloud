//! Whether what the user said so far is all of a sentence, as its words tell:
//! someone who stops after "open the" is looking for a word, and is not done.
//!
//! The recogniser ends a sentence with a sign when it hears one end, and
//! writes none when the voice stays up in the middle of one.

/// How what was said so far ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ending {
    /// On all that was asked of the user: a yes, or a no.
    Answer,
    /// As a sentence does.
    Whole,
    /// With no sign of an end: perhaps in the middle of a sentence.
    Open,
    /// On what calls for more: a word that ends no sentence, a comma, a
    /// hesitation.
    Hanging,
}

/// What is said while looking for words.
const HESITATIONS: [&str; 15] = [
    "euh", "heu", "euhm", "hum", "hmm", "hm", "mmh", "mm", "uh", "uhm", "um", "umm", "er", "erm",
    "ehm",
];

/// Whether there is a word in `text`, and not only a hesitation: it is also
/// what a hum or a chord is heard as.
pub(crate) fn worded(text: &str) -> bool {
    text.split(|sign: char| !sign.is_alphanumeric())
        .any(|word| !word.is_empty() && !HESITATIONS.contains(&word.to_lowercase().as_str()))
}

/// The words that end no sentence, in French then in English, even when the
/// recogniser took it for ended. Not those that end one now and then, in
/// either language: "le", for "envoie-le", "to", for "if you want to", or
/// "car", which one stops.
const CALLING: [&str; 77] = [
    "et", "ou", "mais", "donc", "ni", "que", "parce", "puisque", "lorsque", "dont", "ce", "celui",
    "celle", "ceux", "celles", "de", "du", "des", "à", "au", "aux", "dans", "chez", "vers", "cet",
    "cette", "ces", "mon", "ma", "mes", "ta", "tes", "ses", "nos", "vos", "notre", "votre",
    "leurs", "je", "c'est", "j'ai", "quel", "quelle", "quels", "quelles", "chaque", "très", "and",
    "or", "but", "because", "if", "than", "the", "my", "your", "our", "their", "its", "every",
    "of", "from", "with", "into", "onto", "very", "i'm", "it's", "let's", "he's", "she's", "we're",
    "they're", "you're", "i'll", "i'd", "gonna",
];

/// What opens a sentence, and is none alone.
const OPENING: [&str; 14] = [
    "alors", "bon", "ben", "bah", "bref", "enfin", "du coup", "en fait", "et puis", "so", "well",
    "actually", "okay so", "ok so",
];

/// What opens a clause that another completes: "when Nora writes to me".
const CLAUSES: [&str; 11] = [
    "si", "quand", "lorsque", "puisque", "comme", "if", "when", "whenever", "while", "unless",
    "although",
];

/// Whether the last sentence of `said` is only such a clause. A short one is
/// an answer, as "if you want", and a long one has more than that in it.
fn is_clause(said: &str) -> bool {
    let sentence = said.rsplit(['.', '?', '!']).next().unwrap_or_default();
    let mut words = sentence.split_whitespace();
    let first = words.next().unwrap_or_default().to_lowercase();
    let first = first.split('\'').next().unwrap_or_default();
    // "S'il", "lorsqu'elle", "puisqu'on".
    let opens = CLAUSES.contains(&first) || matches!(first, "s" | "lorsqu" | "puisqu");
    opens && (4..=8).contains(&words.count()) && !sentence.contains(',')
}

/// What opens one more thing of a list. Not "le" nor "the", which say again
/// what was just said: "that one, the red one".
const THINGS: [&str; 9] = ["du", "des", "de", "un", "une", "some", "a", "an", "any"];

/// Whether `said` is a list still without its last thing, which "and" comes
/// before: "I need some bread, some milk".
fn is_list(said: &str) -> bool {
    let sentence = said.rsplit(['.', '?', '!']).next().unwrap_or_default();
    let Some((before, thing)) = sentence.rsplit_once(',') else {
        return false;
    };
    let thing: Vec<String> = thing.split_whitespace().map(str::to_lowercase).collect();
    let listed = thing
        .first()
        .is_some_and(|word| THINGS.contains(&word.as_str()))
        && (2..=4).contains(&thing.len());
    let last = thing
        .iter()
        .any(|word| ["et", "ou", "and", "or"].contains(&word.as_str()));
    // "No, a red one" lists nothing.
    listed && !last && before.split_whitespace().count() >= 2
}

impl Ending {
    pub fn of(text: &str) -> Self {
        let text = text.trim();
        if !worded(text) {
            // Nothing was said yet: a cough, a door, or "uh".
            return Self::Whole;
        }
        let bare = text.trim_end_matches(|sign: char| !sign.is_alphanumeric() && sign != '\'');
        let signs = text[bare.len()..].trim();
        let said = bare.replace('’', "'");
        let last = said.split_whitespace().next_back().unwrap_or_default();
        let last = last.to_lowercase();
        let hesitates = HESITATIONS.contains(&last.as_str());
        if hesitates || signs.contains('…') || signs.contains("...") {
            return Self::Hanging;
        }
        if signs.contains(['?', '!']) {
            return Self::Whole;
        }
        let alone = said.replace(',', "").to_lowercase();
        if CALLING.contains(&last.as_str())
            || last.ends_with('\'')
            || OPENING.contains(&alone.as_str())
            || signs.starts_with([',', ';', ':', '-', '–', '—'])
        {
            return Self::Hanging;
        }
        if signs.contains('.') && !is_clause(&said) && !is_list(&said) {
            Self::Whole
        } else {
            Self::Open
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(ending: Ending, texts: &[&str]) {
        for text in texts {
            assert_eq!(Ending::of(text), ending, "{text:?}");
        }
    }

    #[test]
    fn a_sentence_with_its_sign_is_whole() {
        all(
            Ending::Whole,
            &[
                "Ouvre Discord.",
                "Tu m'entends ?",
                "Envoie-le.",
                "Envoie le.",
                "Non, pas celui-là.",
                "Et alors ?",
                "C'est laquelle ?",
                "If you want to.",
                "Turn it on.",
                "Take option A.",
                "Stop the car.",
                "Il y en a.",
                "Mais si.",
                "Si tu veux.",
                "Euh…",
                "Non, un autre.",
                "Je prends celui-là, le rouge.",
                "I need some bread, some milk and eggs.",
                "Quand Nora écrit, préviens-moi.",
                "When is the meeting with Nora?",
                "I think so.",
                "Stop!",
                "Oui.",
            ],
        );
    }

    #[test]
    fn without_a_sign_it_may_go_on() {
        all(
            Ending::Open,
            &[
                "C'est exactement",
                "This is the first message that",
                "Ouvre Discord",
                "D'accord. Quand Nora m'écrit sur Discord.",
                "S'il y a un nouveau message.",
                "Il me faut du pain, du lait.",
                "I need some bread, some milk.",
                "If there is a new message.",
            ],
        );
    }

    #[test]
    fn some_words_call_for_others_whatever_the_sign() {
        all(
            Ending::Hanging,
            &[
                "Ouvre le fichier et",
                "Ouvre le fichier et.",
                "Je voudrais que.",
                "Écris à Nora que c'est.",
                "Je suis d'accord avec ceux.",
                "Monsieur le Président,",
                "Mets-le dans",
                "Open the file and.",
                "It is thinner under the",
                "Alors.",
                "So,",
                "En fait",
            ],
        );
    }

    #[test]
    fn a_hesitation_is_no_end() {
        all(
            Ending::Hanging,
            &[
                "Ouvre le dossier euh.",
                "I'm sorry for my uh",
                "Envoie à...",
                "Turn on the, um?",
            ],
        );
    }

    #[test]
    fn no_words_are_waited_for_no_longer() {
        all(Ending::Whole, &["", ".", " … "]);
    }
}
