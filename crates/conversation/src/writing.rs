//! The answers given in writing, and what the user says to go from one way
//! of answering to the other.
//!
//! All that the agent writes of an answer is kept, however it is given: one
//! that is said goes on in writing from the sentence the voice was in, and
//! one that is written goes on aloud after the sentence being written.

use crate::approval::plain;
use std::time::Instant;

/// An answer in writing, as it is shown.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Written {
    /// Which it is: another one takes the place of the one before.
    pub answer: u64,
    pub text: String,
    /// The agent may write more of it.
    pub going: bool,
    /// How many times the user said to show the rest of it.
    pub more: u32,
    /// When the agent gave its first word.
    pub since: Option<Instant>,
}

/// What the agent wrote of the answer under way.
#[derive(Debug, Default)]
pub(crate) struct Writing {
    answer: u64,
    text: String,
    /// The part of it that is shown, when some is: from there, and up to
    /// there once the rest is said.
    shown: Option<usize>,
    until: Option<usize>,
    /// What is before is in the pieces a voice was given, or would have
    /// been.
    cut: usize,
    /// The sentence under way was being written when the voice was asked
    /// for: its end is written too.
    tail: bool,
    more: u32,
    since: Option<Instant>,
}

impl Writing {
    /// Another answer begins.
    pub fn begins(&mut self, written: bool) {
        *self = Self {
            answer: self.answer + 1,
            shown: written.then_some(0),
            ..Self::default()
        };
    }

    /// The same one, in another conversation.
    pub fn anew(&self) -> Self {
        Self {
            answer: self.answer + 1,
            ..Self::default()
        }
    }

    pub fn adds(&mut self, text: &str) {
        self.since.get_or_insert_with(Instant::now);
        self.text.push_str(text);
    }

    /// What comes next is apart from what there is.
    pub fn parts(&mut self) {
        if !self.text.is_empty() && !self.text.ends_with("\n\n") {
            self.text.push_str("\n\n");
        }
    }

    /// Takes in that `piece` is whole: where it begins, unless it is one that
    /// is only written.
    pub fn piece(&mut self, piece: &str) -> Option<usize> {
        let start = self.cut;
        self.cut = after(&self.text, start, piece);
        if std::mem::take(&mut self.tail) {
            self.until = Some(self.cut);
            return None;
        }
        Some(start)
    }

    /// Nothing is left in pieces.
    pub fn flushed(&mut self) {
        self.cut = self.text.len();
        if std::mem::take(&mut self.tail) {
            self.until = Some(self.cut);
        }
    }

    /// Where what comes next begins.
    pub fn cut(&self) -> usize {
        self.cut
    }

    /// What is shown goes away: what is written after it is another answer.
    pub fn put_away(&mut self) {
        if self.shown.is_some() && self.until.is_none() {
            self.answer += 1;
            self.shown = Some(self.text.len());
            self.more = 0;
        } else if self.until.is_some() {
            self.shown = None;
            self.until = None;
        }
    }

    /// It is written from now on, from what is after `from`.
    pub fn written_from(&mut self, from: usize) {
        self.answer += 1;
        self.shown = Some(from);
        self.until = None;
        self.tail = false;
        self.more = 0;
    }

    /// It is said from now on, once the sentence under way is written.
    pub fn said(&mut self) {
        if self.shown.is_none() {
            return;
        }
        self.tail = self.text[self.cut..].contains(char::is_alphanumeric);
        if !self.tail {
            self.until = Some(self.text.len());
        }
    }

    pub fn shows_more(&mut self) {
        self.more += 1;
    }

    /// Whether the agent wrote anything that is shown.
    pub fn is_shown(&self) -> bool {
        !self.part().is_empty()
    }

    fn part(&self) -> &str {
        let until = self.until.unwrap_or(self.text.len());
        // Its end is left as it is: a word that isn't whole is told from one
        // that is by what follows it.
        self.shown
            .and_then(|from| self.text.get(from..until))
            .unwrap_or_default()
            .trim_start()
    }

    /// What is to be shown. `going` when the agent isn't done.
    pub fn view(&self, going: bool) -> Option<Written> {
        self.is_shown().then(|| Written {
            answer: self.answer,
            text: self.part().into(),
            going: going && self.until.is_none(),
            more: self.more,
            since: self.since,
        })
    }
}

/// Where `piece`, said without the marks of `text`, ends in it from `start`.
fn after(text: &str, start: usize, piece: &str) -> usize {
    /// How far the next word is looked for: an address may be in between.
    const FAR: usize = 400;
    let mut at = start;
    for word in piece
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
    {
        let mut far = (at + FAR).min(text.len());
        while !text.is_char_boundary(far) {
            far += 1;
        }
        if let Some(found) = text[at..far].find(word) {
            at += found + word.len();
        }
    }
    let rest = &text[at..];
    // The address of a link is of its last word.
    if rest.starts_with("](")
        && let Some(end) = rest.find(')')
    {
        at += end + 1;
    }
    let marks = |c: char| !c.is_alphanumeric() && !c.is_whitespace();
    let rest = &text[at..];
    let left = rest.trim_start_matches(marks).trim_start();
    text.len() - left.len()
}

/// `said` in lower case, with neither marks nor accents: what is heard may
/// be written with them or without.
pub(crate) fn bare(said: &str) -> String {
    let mut bare = String::with_capacity(said.len());
    for letter in plain(said).chars() {
        match letter {
            'à' | 'â' | 'ä' => bare.push('a'),
            'é' | 'è' | 'ê' | 'ë' => bare.push('e'),
            'î' | 'ï' => bare.push('i'),
            'ô' | 'ö' => bare.push('o'),
            'ù' | 'û' | 'ü' => bare.push('u'),
            'ç' => bare.push('c'),
            'œ' => bare.push_str("oe"),
            letter => bare.push(letter),
        }
    }
    bare
}

/// What may come before a sentence, and after it, without making it another.
const BEFORE: &[&str] = &[
    "ok",
    "okay",
    "hey",
    "please",
    "now",
    "so",
    "and",
    "well",
    "actually",
    "yes",
    "yeah",
    "no",
    "alright",
    "all right",
    "wait",
    "sorry",
    "um",
    "uh",
    "can you",
    "could you",
    "would you",
    "will you",
    "you can",
    "you may",
    "i want you to",
    "i d like you to",
    "i would like you to",
    "from now on",
    "go ahead and",
    "just",
    "oui",
    "non",
    "bon",
    "alors",
    "euh",
    "allez",
    "vas y",
    "attends",
    "maintenant",
    "desormais",
    "s il te plait",
    "s il vous plait",
    "tu peux",
    "vous pouvez",
    "peux tu",
    "pouvez vous",
    "est ce que tu peux",
    "est ce que vous pouvez",
    "je veux que tu",
    "je voudrais que tu",
];
const AFTER: &[&str] = &[
    "please",
    "now",
    "from now on",
    "instead",
    "again",
    "this time",
    "for now",
    "for a bit",
    "thanks",
    "thank you",
    "will you",
    "would you",
    "if you can",
    "okay",
    "ok",
    "rather",
    "s il te plait",
    "s il vous plait",
    "stp",
    "maintenant",
    "desormais",
    "dorenavant",
    "a partir de maintenant",
    "plutot",
    "a nouveau",
    "de nouveau",
    "encore",
    "cette fois",
    "pour l instant",
    "pour le moment",
    "merci",
    "d accord",
    "tu veux bien",
    "si tu peux",
];

const WRITE: &[&str] = &[
    "answer in writing",
    "answer me in writing",
    "reply in writing",
    "reply to me in writing",
    "respond in writing",
    "respond to me in writing",
    "in writing",
    "answer in text",
    "answer me in text",
    "answer with text",
    "reply in text",
    "respond in text",
    "write your answers",
    "write down your answers",
    "write me your answers",
    "write your answers down",
    "write your replies",
    "write your answers on the screen",
    "answer on the screen",
    "answer me on the screen",
    "text mode",
    "writing mode",
    "switch to text",
    "switch to text mode",
    "switch to writing",
    "switch back to text",
    "go back to text",
    "go to text mode",
    "use text",
    "write instead of talking",
    "write instead of speaking",
    "stop talking and write",
    "stop speaking and write",
    "don t speak write",
    "don t talk write",
    "reponds par ecrit",
    "reponds moi par ecrit",
    "repondez par ecrit",
    "repondez moi par ecrit",
    "reponse par ecrit",
    "reponses par ecrit",
    "par ecrit",
    "reponds a l ecrit",
    "reponds moi a l ecrit",
    "reponds en texte",
    "reponds moi en texte",
    "ecris tes reponses",
    "ecris moi tes reponses",
    "ecris les reponses",
    "ecris tes reponses a l ecran",
    "ecrivez vos reponses",
    "reponds a l ecran",
    "reponds moi a l ecran",
    "ecris au lieu de parler",
    "mode texte",
    "mode ecrit",
    "passe en mode texte",
    "passe en mode ecrit",
    "passe en texte",
    "passe a l ecrit",
    "repasse a l ecrit",
    "repasse en texte",
    "repasse en mode texte",
    "arrete de parler et ecris",
    "ne parle plus ecris",
    "ne parle pas ecris",
    "repondre par ecrit",
    "me repondre par ecrit",
    "repondre a l ecrit",
    "me repondre a l ecrit",
    "ecrire tes reponses",
    "m ecrire tes reponses",
    "passer en mode texte",
    "passer a l ecrit",
];

const SPEAK: &[&str] = &[
    "speak to me",
    "talk to me",
    "speak",
    "speak up",
    "speak out loud",
    "speak aloud",
    "talk out loud",
    "start talking",
    "start speaking",
    "start talking to me",
    "start speaking to me",
    "answer out loud",
    "answer me out loud",
    "answer aloud",
    "answer me aloud",
    "reply out loud",
    "reply aloud",
    "respond out loud",
    "respond aloud",
    "answer with your voice",
    "answer me with your voice",
    "answer by voice",
    "reply by voice",
    "use your voice",
    "voice mode",
    "switch to voice",
    "switch to voice mode",
    "switch back to voice",
    "switch back to voice mode",
    "go back to voice",
    "go back to voice mode",
    "go back to talking",
    "go back to speaking",
    "back to voice",
    "turn your voice on",
    "turn your voice back on",
    "stop writing and talk",
    "reparle",
    "reparle moi",
    "reparlez moi",
    "parle",
    "parle moi",
    "parlez moi",
    "parle a voix haute",
    "parle moi a voix haute",
    "reponds a voix haute",
    "reponds moi a voix haute",
    "repondez a voix haute",
    "repondez moi a voix haute",
    "reponds a haute voix",
    "reponds moi a haute voix",
    "a voix haute",
    "a haute voix",
    "reponds a l oral",
    "reponds moi a l oral",
    "a l oral",
    "reponds avec ta voix",
    "reponds moi avec ta voix",
    "utilise ta voix",
    "mode voix",
    "mode vocal",
    "passe en mode voix",
    "passe en mode vocal",
    "passe en vocal",
    "passe a l oral",
    "repasse en mode voix",
    "repasse en mode vocal",
    "repasse en vocal",
    "repasse a l oral",
    "repasse a la voix",
    "remets la voix",
    "reprends la voix",
    "reviens a la voix",
    "recommence a parler",
    "recommence a me parler",
    "remets toi a parler",
    "reparler",
    "me reparler",
    "parler",
    "me parler",
    "repondre a voix haute",
    "me repondre a voix haute",
    "passer en mode vocal",
    "passer en mode voix",
    "repasser en mode vocal",
    "repasser en mode voix",
];

const MORE: &[&str] = &[
    "go on",
    "continue",
    "keep going",
    "carry on",
    "more",
    "show more",
    "show me more",
    "show the rest",
    "show me the rest",
    "the rest",
    "read more",
    "more lines",
    "show me the other lines",
    "scroll down",
    "what s next",
    "and then",
    "continuez",
    "poursuis",
    "la suite",
    "suite",
    "et la suite",
    "et apres",
    "montre la suite",
    "montre moi la suite",
    "affiche la suite",
    "la fin",
    "montre la fin",
    "montre moi la fin",
    "le reste",
    "montre le reste",
    "montre moi le reste",
    "affiche le reste",
    "voir la suite",
    "voir plus",
    "montre plus",
    "montre m en plus",
    "descends",
    "deroule",
];

const SAY: &[&str] = &[
    "say it",
    "say it out loud",
    "say it aloud",
    "say that out loud",
    "say that aloud",
    "read it out",
    "read it out loud",
    "read it aloud",
    "read it to me",
    "read it to us",
    "read that out loud",
    "read that aloud",
    "dis le",
    "dites le",
    "dis le a voix haute",
    "dites le a voix haute",
    "dis le tout haut",
    "dis ca a voix haute",
    "lis le a voix haute",
    "lisez le a voix haute",
    "lis le moi",
    "lisez le moi",
    "lis le nous",
    "lis ca a voix haute",
];

/// Whether the whole of `said` is one of `sentences`, but for what may be
/// around it. With `begun`, whether it may become one.
pub(crate) fn is_one_of(said: &str, sentences: &[&str], begun: bool) -> bool {
    let is = |sentence: &&str| *sentence == said || begun && sentence.starts_with(said);
    said.is_empty() && begun
        || sentences.iter().any(is)
        || begun && BEFORE.iter().any(|before| before.starts_with(said))
        || BEFORE.iter().any(|before| {
            said.strip_prefix(before)
                .and_then(|rest| rest.strip_prefix(' '))
                .is_some_and(|rest| is_one_of(rest, sentences, begun))
        })
        || AFTER.iter().any(|after| {
            said.strip_suffix(after)
                .and_then(|rest| rest.strip_suffix(' '))
                .is_some_and(|rest| is_one_of(rest, sentences, false))
        })
}

/// Whether all `said` asks for is another way of answering: in writing, when
/// it is, or aloud.
pub fn switches(said: &str) -> Option<bool> {
    let said = bare(said);
    if is_one_of(&said, WRITE, false) {
        Some(true)
    } else if is_one_of(&said, SPEAK, false) {
        Some(false)
    } else {
        None
    }
}

/// Whether all `said` asks for is the rest of what is written.
pub fn asks_for_more(said: &str) -> bool {
    is_one_of(&bare(said), MORE, false)
}

/// Whether all `said` asks for is to hear what is written.
pub fn asks_to_hear(said: &str) -> bool {
    is_one_of(&bare(said), SAY, false)
}

/// Whether `said`, that isn't whole, may still become a sentence that leaves
/// what is written where it is.
pub fn may_leave_it(said: &str) -> bool {
    let said = bare(said);
    [WRITE, SPEAK, MORE, SAY]
        .iter()
        .any(|sentences| is_one_of(&said, sentences, true))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_written_is_said_when_that_is_all_they_ask() {
        for said in ["Say it.", "Okay, say it out loud.", "Can you read it to us?", "Dis-le.", "Lis-le-moi, s'il te plaît."] {
            assert!(asks_to_hear(said) && switches(said).is_none(), "{said}");
        }
        for said in ["Say it to Marc.", "Say hello.", "Dis-le à Marc.", "Read it again and fix it."] {
            assert!(!asks_to_hear(said), "{said}");
        }
    }

    #[test]
    fn another_way_of_answering_is_asked_for_in_both_languages() {
        for said in [
            "Answer in writing.",
            "answer me in writing, please",
            "Can you write your answers instead?",
            "Okay, switch to text mode.",
            "From now on, answer in writing.",
            "Réponds par écrit.",
            "Réponds-moi par écrit s'il te plaît",
            "Est-ce que tu peux me répondre par écrit ?",
            "reponds par ecrit",
            "Passe en mode texte.",
            "Bon, écris tes réponses maintenant.",
        ] {
            assert_eq!(switches(said), Some(true), "{said}");
        }
        for said in [
            "Speak to me again.",
            "You can talk to me again now.",
            "Switch back to voice.",
            "Answer out loud, please.",
            "Vas-y, reparle-moi.",
            "Tu peux me reparler.",
            "Réponds à voix haute.",
            "Repasse en mode vocal !",
            "Allez, parle-moi à nouveau.",
        ] {
            assert_eq!(switches(said), Some(false), "{said}");
        }
    }

    #[test]
    fn what_is_asked_of_the_agent_isn_t_taken_for_it() {
        for said in [
            "Écris-lui une réponse.",
            "Answer her in writing.",
            "Answer in writing to Paul.",
            "Tell him to answer in writing.",
            "Réponds-lui par écrit.",
            "Réponds par écrit à Marie.",
            "Écris une réponse.",
            "Write your answer in the box.",
            "Write it down.",
            "Speak to me about the weather.",
            "Talk to me in French.",
            "Parle-moi de ce projet.",
            "Reparle-moi de la réunion.",
            "Parle-lui à nouveau.",
            "What is text mode?",
            "Turn on dark mode.",
            "",
        ] {
            assert_eq!(switches(said), None, "{said}");
        }
    }

    #[test]
    fn the_rest_is_asked_for_alone() {
        for said in [
            "Go on.",
            "Continue",
            "Okay, show me the rest.",
            "La suite !",
            "Vas-y, continue.",
        ] {
            assert!(asks_for_more(said), "{said}");
        }
        for said in [
            "Go on the website.",
            "Continue the tests.",
            "Yes.",
            "La suite de la réunion ?",
        ] {
            assert!(!asks_for_more(said), "{said}");
        }
    }

    #[test]
    fn what_is_written_waits_for_a_sentence_that_leaves_it() {
        for said in [
            "",
            "Go",
            "Con",
            "Vas-y",
            "Vas-y contin",
            "Answer in",
            "Can you",
            "Réponds par",
        ] {
            assert!(may_leave_it(said), "{said}");
        }
        for said in ["What time", "Go to the", "Réponds à Paul", "Yes send it"] {
            assert!(!may_leave_it(said), "{said}");
        }
    }

    #[test]
    fn a_piece_is_found_in_what_was_written() {
        let text = "**Sure.** The [retry guide](https://a.example/b) helps. It is `long`, yes.";
        let first = after(text, 0, "Sure.");
        assert_eq!(&text[first..first + 5], "The [");
        let second = after(text, first, "The retry guide helps.");
        assert_eq!(&text[second..], "It is `long`, yes.");
        assert_eq!(after(text, second, "It is long, yes."), text.len());
        // One that ends with a link, before its full stop.
        let text = "See [the guide](https://a.example). Then go.";
        assert_eq!(&text[after(text, 0, "See the guide.")..], "Then go.");
    }
}
