//! A copy of the conversation, made shorter ahead of time.
//!
//! An agent that remembers a long conversation shortens it by itself once it
//! is full, and answers nothing meanwhile: half a minute or more, that comes
//! right after the user asked something. So it is done before, in a copy of
//! the session: the first one goes on answering, and the conversation goes on
//! in the copy once it is ready. What was said in between is told to it with
//! the next message, and what was said just before: the user may answer a
//! question the summary doesn't tell of.

use super::ConfigOption;
use std::{fmt::Write as _, time::Duration};

/// How much an agent remembers when a copy is made, in tokens. Claude's
/// shortens at 367 000 by itself, and answers half a second sooner under
/// this. A little sooner still under 100 000, which is some five minutes of
/// looking at the screen: what was said is lost to a summary that often.
const LONG: u64 = 180_000;
/// The part of what an agent can remember that it is made at, for one that
/// remembers less.
const PART: (u64, u64) = (6, 10);
/// How much more is remembered before another is made, when one failed or
/// didn't make it shorter.
const MORE: u64 = 60_000;
/// How long an agent isn't asked anything for before the user is taken to be
/// away. Claude keeps what it read at hand for an hour, and then reads it all
/// again before it answers, for many times the price.
const AWAY: Duration = Duration::from_secs(50 * 60);
/// How long it isn't asked anything for before a copy is made of a long
/// conversation: not between two sentences.
pub const CALM: Duration = Duration::from_secs(30);
/// How much it remembers for a copy to be made while they are.
const LONG_AWAY: u64 = 50_000;
/// How much of that was said: its own instructions and tools, which come
/// first, are in the copy too.
const SAID: u64 = 15_000;
/// The most characters of what was said since the copy was made. With more,
/// a new copy is better.
const MOST: usize = 24_000;
/// The most of what was said just before it: the last few answers, as they
/// were given.
const BEFORE: usize = 8_000;

/// Whether what an agent remembers, `used` of `size` tokens, is long.
pub fn is_long(used: u64, size: u64) -> bool {
    used >= LONG.min(size / PART.1 * PART.0)
}

/// Whether it is long for a conversation that began with `first` tokens, and
/// that the user left.
pub fn is_long_away(used: u64, size: u64, first: u64) -> bool {
    used >= LONG_AWAY.min(size / PART.1 * PART.0) && used >= first + SAID
}

/// Whether the user is away, `since` the agent was last asked something.
pub fn is_away(since: Duration) -> bool {
    since >= AWAY
}

/// Whether a copy of a long conversation can be made, `since` the agent was
/// last asked something. It isn't waited for a quiet moment without end: with
/// a quarter more, it is made between two answers.
pub fn is_calm(since: Duration, used: u64, size: u64) -> bool {
    since >= CALM || used >= LONG.min(size / PART.1 * PART.0) / 4 * 5
}

/// When another copy is made after one that came to nothing, with `used`
/// tokens remembered.
pub fn again(used: u64) -> u64 {
    used + MORE
}

/// How far a copy is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// The agent was asked for it.
    Copying,
    /// Its options are set as the first one's: it is made shorter by the
    /// same model, as hard as it thinks.
    Setting,
    Shortening,
    /// The conversation can go on in it.
    Ready,
}

pub struct Spare {
    pub stage: Stage,
    /// The session, once the agent made it.
    pub session: Option<String>,
    pub options: Vec<ConfigOption>,
    /// It said that it is shorter.
    pub shorter: bool,
    /// How much it remembers, once shorter.
    pub used: Option<u64>,
    /// What was said since it was made, and just before.
    pub since: Since,
}

impl Spare {
    /// A copy to be, of a conversation that ended with `last`.
    pub fn new(last: &Since) -> Self {
        Self {
            stage: Stage::Copying,
            session: None,
            options: Vec::new(),
            shorter: false,
            used: None,
            since: last.end(),
        }
    }

    /// The options that aren't as in `wanted`, of those the copy offers, each
    /// with the value it is to have.
    pub fn differs(&self, wanted: &[ConfigOption]) -> Vec<(String, String)> {
        let differs = |option: &&ConfigOption| {
            self.options.iter().any(|own| {
                own.id == option.id
                    && own.current != option.current
                    && own.choices.iter().any(|(choice, _)| *choice == option.current)
            })
        };
        wanted
            .iter()
            .filter(differs)
            .map(|option| (option.id.clone(), option.current.clone()))
            .collect()
    }

    /// Whether too much was said since for the copy to be told.
    pub fn is_old(&self) -> bool {
        self.since.text.len() > MOST
    }

    /// What the summary may not tell of, as it is told. `None` when nothing
    /// was said.
    pub fn told(self) -> Option<String> {
        let said = self.since.text.trim();
        (!said.is_empty()).then(|| {
            format!("<since>\nThese are the last things said, that the summary above may not tell of. What the user asked there was answered then: don't answer it again.\n{said}\n</since>")
        })
    }
}

/// What was said in a session, each thing by who said it.
#[derive(Clone, Default)]
pub struct Since {
    text: String,
    by: &'static str,
}

impl Since {
    pub fn asks(&mut self, said: &str) {
        self.part("The user", said);
    }

    pub fn says(&mut self, text: &str) {
        self.part("You", text);
    }

    /// Takes in a tool the agent used.
    pub fn uses(&mut self, tool: &str) {
        self.part("You used", &format!("{tool}\n"));
    }

    /// The last of it, from something the user said when there is.
    pub fn end(&self) -> Self {
        let from = self.text.len().saturating_sub(BEFORE);
        let from = (from..=self.text.len()).find(|at| self.text.is_char_boundary(*at));
        let mut text = &self.text[from.unwrap_or_default()..];
        if text.len() < self.text.len()
            && let Some((_, whole)) = text.split_once("\nThe user: ")
        {
            text = &text[text.len() - whole.len() - "The user: ".len()..];
        }
        Self {
            text: text.into(),
            by: self.by,
        }
    }

    fn part(&mut self, by: &'static str, text: &str) {
        if self.by != by {
            let end = if self.text.is_empty() || self.text.ends_with('\n') { "" } else { "\n" };
            let _ = write!(self.text, "{end}{by}: ");
            self.by = by;
        }
        self.text.push_str(text);
        if by == "The user" {
            // What they say next is another thing.
            self.text.push('\n');
            self.by = "";
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_conversation_is_long_well_before_the_agent_shortens_it() {
        // Claude's, by itself at 367 000 of 1 000 000, and at 167 000 of
        // 200 000.
        assert!(!is_long(179_999, 1_000_000) && is_long(180_000, 1_000_000));
        assert!(!is_long(119_999, 200_000) && is_long(120_000, 200_000));
        assert!(!is_long(59_999, 100_000) && is_long(60_000, 100_000));
    }

    #[test]
    fn a_long_one_waits_for_a_quiet_moment_and_not_for_ever() {
        let moment = Duration::from_secs(4);
        assert!(!is_calm(moment, 190_000, 1_000_000) && is_calm(CALM, 190_000, 1_000_000));
        assert!(is_calm(moment, 225_000, 1_000_000) && is_calm(moment, 150_000, 200_000));
    }

    #[test]
    fn one_that_was_left_is_long_sooner() {
        assert!(!is_away(Duration::from_secs(49 * 60)) && is_away(Duration::from_secs(50 * 60)));
        assert!(!is_long_away(49_999, 1_000_000, 0) && is_long_away(50_000, 1_000_000, 0));
        // One whose instructions are most of it has little to be made shorter.
        assert!(!is_long_away(59_999, 1_000_000, 45_000) && is_long_away(60_000, 1_000_000, 45_000));
    }

    #[test]
    fn the_last_things_said_are_kept_whole() {
        let mut last = Since::default();
        for at in 0..100 {
            last.asks(&format!("Question {at}?"));
            last.says(&"a".repeat(200));
        }
        let end = last.end();
        assert!(end.text.len() <= BEFORE && end.text.len() > BEFORE - 300);
        assert!(end.text.starts_with("The user: Question "), "{}", &end.text[..40]);
        // A short one is kept as it is.
        let mut short = Since::default();
        short.says("Hello.");
        short.asks("Hi.");
        assert_eq!(short.end().text, short.text);
    }

    #[test]
    fn what_was_said_since_is_told_by_who_said_it() {
        assert_eq!(Spare::new(&Since::default()).told(), None);
        let mut last = Since::default();
        last.asks("What time is it?");
        last.says("It's ");
        let mut spare = Spare::new(&last);
        spare.since.says("noon.");
        spare.since.asks("Open Notepad.");
        spare.since.uses("Bash");
        spare.since.uses("Read");
        spare.since.says("Done.");
        let told = spare.told().expect("something was said");
        assert!(told.ends_with(
            "\nThe user: What time is it?\nYou: It's noon.\nThe user: Open Notepad.\nYou used: Bash\nRead\nYou: Done.\n</since>"
        ), "{told}");
    }

    #[test]
    fn a_copy_that_was_left_behind_is_old() {
        // Of what was said before, only the end is kept.
        let mut last = Since::default();
        last.says(&"é".repeat(MOST));
        last.says("!");
        let mut spare = Spare::new(&last);
        assert!(spare.since.text.len() <= BEFORE && spare.since.text.ends_with("é!"));
        spare.since.says(&"a".repeat(MOST - BEFORE));
        assert!(!spare.is_old());
        spare.since.asks(&"b".repeat(200));
        assert!(spare.is_old());
    }
}
