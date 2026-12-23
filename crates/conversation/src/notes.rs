//! What is said around the user, written down as it is said: a call, a
//! lecture, a video, their own thoughts. Once it is over, notes are made of it
//! (see [`made`] and [`making`]).
//!
//! It has no window, no sound and no clock: it is told what was said, and
//! keeps it with the conversations (see [`crate::library`]).

pub mod made;
pub mod making;
pub mod saying;

pub use made::{Notes, Task};

use crate::library::{self, Entry, Library, Of, Record, Titled};
use jiff::Zoned;
use speech::{
    Language,
    scribe::{Said, Who},
};
use std::{
    fmt::Write as _,
    fs, io,
    path::PathBuf,
    time::{Duration, SystemTime},
};

/// Something said, as it is shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    /// When, since it began.
    pub at: Duration,
    pub who: Who,
    pub text: String,
}

/// `at` as it is shown: 11:58, or 1:02:05 past an hour.
pub fn clock(at: Duration) -> String {
    let seconds = at.as_secs();
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes:02}:{seconds:02}")
    }
}

/// How long after something was said it may still change: something said
/// before it may be known later, as it takes longer to say.
const CHANGES: Duration = Duration::from_secs(20);
/// Someone who goes on after a shorter silence than this says the same thing.
const GOES_ON: Duration = Duration::from_secs(2);
/// What ends as a sentence does is one by itself, from this many words on.
const SENTENCE: usize = 4;
/// The most letters of a line that is still added to.
const LONG: usize = 280;
/// The most letters the agent is given of what was said last, some two
/// thousand tokens: the rest it can read.
const LAST: usize = 6_000;
/// With fewer words than this there is nothing to make notes of.
const FEW: usize = 8;

/// What the others are called in what is kept, as the library has names.
const OTHERS: &str = "Others";

/// A file beside what was said for as long as its notes are to be made: how
/// many times they were asked for. The application may stop before.
const OWED: &str = "unfinished";

struct Held {
    line: Line,
    to: Duration,
}

/// What is being written down.
pub struct Taking {
    record: Record,
    began: SystemTime,
    language: Language,
    /// In the order it was said.
    lines: Vec<Held>,
    /// How many of them won't change.
    settled: usize,
    /// It is known on the disk that its notes are to be made.
    owed: bool,
    jotted: Vec<String>,
    /// Up to when the agent knows of it.
    told: Duration,
    /// The last of what it was told: the line, and how much was jotted down.
    knows: Option<(Option<Line>, usize)>,
}

impl Taking {
    /// Begins one, for a user who speaks `language`. Nothing is on the disk
    /// before something was said.
    pub fn begin(library: &Library, language: Language) -> Self {
        let mut record = library.begin(Of::Meeting);
        let began = record.entry().began;
        let at = hour(began);
        // Until its notes give it a better one.
        let title = language.pick(format!("Notes of {at}"), format!("Notes de {at}"));
        record.is_titled(&title, Titled::Said);
        Self {
            record,
            began,
            language,
            lines: Vec::new(),
            settled: 0,
            owed: false,
            jotted: Vec::new(),
            told: Duration::ZERO,
            knows: None,
        }
    }

    pub fn began(&self) -> SystemTime {
        self.began
    }

    /// Where it is kept, once something was said in it.
    pub fn id(&self) -> &str {
        &self.record.entry().id
    }

    pub fn lines(&self) -> impl DoubleEndedIterator<Item = &Line> {
        self.lines.iter().map(|held| &held.line)
    }

    pub fn jotted(&self) -> &[String] {
        &self.jotted
    }

    /// Takes in what was `said`. It is on the disk when this is done, or is
    /// written with what comes next when the disk doesn't take it.
    pub fn says(&mut self, said: Said) -> io::Result<()> {
        let latest = said.to;
        self.adds(said);
        let old = |held: &Held| held.to + CHANGES < latest;
        let more = self.lines[self.settled..].iter().take_while(|held| old(held)).count();
        self.settles(self.settled + more)
    }

    /// The lines up to `to` won't change.
    fn settles(&mut self, to: usize) -> io::Result<()> {
        let kept = |held: &Held| library::Said {
            at: self.began + held.line.at,
            who: match held.line.who {
                Who::You => library::Who::User,
                Who::Others => library::Who::Other(OTHERS.into()),
            },
            text: held.line.text.clone(),
        };
        let said = self.lines[self.settled..to].iter().map(kept).collect();
        let going: Vec<_> = self.lines[to..].iter().map(kept).collect();
        self.settled = to;
        self.record.says(said, &going)?;
        self.owes()
    }

    /// Has its notes made even if the application stops before they are.
    fn owes(&mut self) -> io::Result<()> {
        if !self.owed {
            fs::write(self.record.place().join(OWED), "0")?;
            self.owed = true;
        }
        Ok(())
    }

    fn adds(&mut self, said: Said) {
        // Never before what is written for good.
        let after = self.lines[self.settled..].iter().rposition(|held| held.line.at <= said.from);
        let at = self.settled + after.map_or(0, |after| after + 1);
        let before = after.map(|_| at - 1);
        if let Some(before) = before
            && goes_on(&self.lines[before], &said)
        {
            let held = &mut self.lines[before];
            held.line.text.push(' ');
            held.line.text.push_str(&said.text);
            held.to = held.to.max(said.to);
            return;
        }
        let line = Line {
            at: said.from,
            who: said.who,
            text: said.text,
        };
        self.lines.insert(at, Held { line, to: said.to });
    }

    /// Takes in what the user jots down.
    pub fn jots(&mut self, text: &str) -> io::Result<()> {
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if text.is_empty() {
            return Ok(());
        }
        let kept = self.record.jots(&text);
        self.jotted.push(text);
        kept?;
        self.owes()
    }

    /// What the agent is told with what the user asks it meanwhile: what was
    /// said since it was last told, and where all of it is. Nothing when it
    /// knows.
    pub fn told(&mut self) -> String {
        let knows = self.knows.replace((self.lines.last().map(|held| held.line.clone()), self.jotted.len()));
        if knows == self.knows {
            return String::new();
        }
        let mut told = format!(
            "<notes>\nNotes are being taken of what is said around the user: the other side of their call, a lecture or a video is \"Others\", several people maybe, and the user is \"You\". It has gone on for {}. All of it is in \"{}\".\n",
            clock(self.lines.last().map_or(Duration::ZERO, |held| held.to)),
            self.record.place().join("said.txt").display(),
        );
        let new: Vec<&Line> = self.lines().filter(|line| line.at >= self.told).collect();
        let mut left = LAST;
        let last = new.iter().rev().take_while(|line| {
            let fits = line.text.len() < left;
            left = left.saturating_sub(line.text.len());
            fits
        });
        let last = last.count();
        if last < new.len() {
            told.push_str("[...]\n");
        }
        for line in &new[new.len() - last..] {
            let _ = writeln!(told, "{}", written(&clock(line.at), line));
        }
        for jotted in &self.jotted {
            let _ = writeln!(told, "The user jotted down: {}", harmless(jotted));
        }
        told.push_str("</notes>\n");
        // One that may still change is told again.
        self.told = self.lines.last().map_or(Duration::ZERO, |held| held.line.at);
        told
    }

    /// The agent remembers none of what it was told.
    pub fn forgotten(&mut self) {
        self.told = Duration::ZERO;
        self.knows = None;
    }

    /// It is over: all of it is on the disk. Nothing is left of one in which
    /// nothing was said.
    pub fn ends(mut self) -> Option<Taken> {
        if let Err(error) = self.settles(self.lines.len()) {
            log::warn!("notes: the end isn't kept yet: {error}");
        }
        let ended = self.began + self.lines.last().map_or(Duration::ZERO, |held| held.to);
        let said: Vec<Line> = self.lines.into_iter().map(|held| held.line).collect();
        if said.is_empty() && self.jotted.is_empty() {
            return None;
        }
        Some(Taken {
            record: self.record,
            began: self.began,
            ended,
            language: self.language,
            said,
            jotted: self.jotted,
            tries: 0,
        })
    }
}

/// At what time of the day, as what was said is shown once it is over.
fn hour(at: SystemTime) -> String {
    Zoned::try_from(at).map(|at| at.strftime("%H:%M").to_string()).unwrap_or_default()
}

/// A line, as the agent reads it.
fn written(at: &str, line: &Line) -> String {
    let who = match line.who {
        Who::You => "You",
        Who::Others => OTHERS,
    };
    format!("[{at}] {who}: {}", harmless(&line.text))
}

/// `text` with nothing in it that would be read as a mark of ours.
fn harmless(text: &str) -> String {
    text.replace(['<', '\n'], " ")
}

/// Whether `said` is the rest of what `before` has.
fn goes_on(before: &Held, said: &Said) -> bool {
    let words = |text: &str| text.split_whitespace().count();
    let text = &before.line.text;
    let whole = text.ends_with(['.', '!', '?', '…']) && words(text) >= SENTENCE;
    before.line.who == said.who
        && said.from.saturating_sub(before.to) < GOES_ON
        && text.len() + said.text.len() < LONG
        && (!whole || words(&said.text) < SENTENCE)
}

/// What was written down, once it is over.
pub struct Taken {
    record: Record,
    began: SystemTime,
    ended: SystemTime,
    language: Language,
    said: Vec<Line>,
    jotted: Vec<String>,
    /// How many times its notes were asked for.
    tries: usize,
}

/// Those whose notes were still to be made when the application stopped. It
/// reads a file for each that is kept: not while anyone waits.
pub fn left(library: &Library) -> Vec<String> {
    let owed = |entry: &Entry| entry.of == Of::Meeting && library.place(&entry.id).join(OWED).exists();
    library.list().into_iter().filter(owed).map(|entry| entry.id).collect()
}

impl Taken {
    /// One the application stopped before the end of, or before its notes
    /// were made: it is closed as it is, for a user who speaks `language`.
    pub fn left(library: &Library, id: &str, language: Language) -> Option<Self> {
        let owed = library.place(id).join(OWED);
        let tries = fs::read_to_string(&owed).ok()?.trim().parse().unwrap_or(0);
        let whole = library.read(id)?;
        let began = whole.entry.began;
        let line = |said: library::Said| Line {
            // The file has no less than a second.
            at: said.at.duration_since(began).unwrap_or_default(),
            who: if said.who == library::Who::User { Who::You } else { Who::Others },
            text: said.text,
        };
        let taken = Self {
            record: library.take_up(id)?,
            began,
            ended: whole.said.last().map_or(began, |last| last.at),
            language,
            said: whole.said.into_iter().map(line).collect(),
            jotted: whole.jotted.lines().map(String::from).collect(),
            tries,
        };
        // It stopped right after they were made.
        if !whole.notes.trim().is_empty() {
            taken.as_it_is();
            return None;
        }
        Some(taken)
    }

    /// How it is known in the list.
    pub fn id(&self) -> &str {
        &self.record.entry().id
    }

    pub fn began(&self) -> SystemTime {
        self.began
    }

    pub fn tries(&self) -> usize {
        self.tries
    }

    /// Its notes are asked for, once more.
    pub fn tried(&mut self) {
        self.tries += 1;
        if let Err(error) = fs::write(self.place().join(OWED), self.tries.to_string()) {
            log::warn!("notes: how many times they were asked for isn't kept: {error}");
        }
    }

    /// Nothing more is to be made of it.
    fn settled(&self) {
        let _ = fs::remove_file(self.place().join(OWED));
    }

    /// Whether there is enough in it to make notes of.
    pub fn says_something(&self) -> bool {
        let words = self.said.iter().map(|line| line.text.split_whitespace().count());
        words.sum::<usize>() >= FEW
    }

    /// Where it is kept.
    pub fn place(&self) -> PathBuf {
        self.record.place()
    }

    /// Its notes are being made in `session`: the agent keeps some of it too.
    pub fn is_known_by(&mut self, session: &agents::Session) -> io::Result<()> {
        self.record.is_known_by(session.kind().id(), session.sessions())
    }

    /// What was said is all that is kept.
    pub fn as_it_is(self) -> Option<Entry> {
        self.settled();
        self.record.ends()
    }

    /// Keeps the notes made of it: what the list has of it from now on.
    pub fn noted(mut self, mut notes: Notes) -> io::Result<Option<Entry>> {
        let hours: Vec<String> = self.said.iter().map(|line| hour(self.began + line.at)).collect();
        notes.refers_only_to(&hours);
        notes.wrote.clone_from(&self.jotted);
        if notes.title.is_empty() {
            notes.title.clone_from(&self.record.entry().title);
        }
        let language = notes.language.unwrap_or(self.language);
        let kept = self.record.notes(&notes.written(self.began, self.ended, language));
        self.record.is_titled(&notes.title, Titled::Agent);
        kept?;
        self.settled();
        Ok(self.record.ends())
    }
}

#[cfg(test)]
mod tests;
