//! What is said around the user, written down as it is said: a call, a
//! lecture, a video, their own thoughts. Once it is over, notes are made of it
//! (see [`made`] and [`making`]).
//!
//! It has no window, no sound and no clock: it is told what was said, and
//! keeps it with the conversations (see [`crate::library`]).

pub mod made;
pub mod making;
pub mod saying;
pub mod who;

pub use made::{Notes, Task};
pub use who::{By, Found, Known};

use crate::{
    approval::plain,
    library::{self, Entry, Library, Of, Record, Titled},
    people::called,
};
use jiff::Zoned;
use saying::With;
use speech::{
    Language,
    prints::Print,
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
    pub who: By,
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

/// How many of the last things heard may be what the user just said to the
/// application.
const LATELY: usize = 8;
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

/// A file beside what was said for as long as its notes are to be made: how
/// many times they were asked for. The application may stop before.
const OWED: &str = "unfinished";

struct Held {
    at: Duration,
    to: Duration,
    /// Whose voice it is. Who that is may be known later.
    of: who::Of,
    text: String,
}

/// What is being written down.
pub struct Taking {
    record: Record,
    began: SystemTime,
    language: Language,
    there: who::There,
    /// All that was heard, for the voices to be sorted at the end.
    heard: Vec<Said>,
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
            there: who::There::default(),
            heard: Vec::new(),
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

    pub fn lines(&self) -> impl DoubleEndedIterator<Item = Line> {
        self.lines.iter().map(|held| self.line(held))
    }

    fn line(&self, held: &Held) -> Line {
        Line { at: held.at, who: self.there.by(held.of), text: held.text.clone() }
    }

    /// Whose voices are known already, as that is now.
    pub fn knows(&mut self, known: Known) {
        self.there.knows(known);
    }

    /// The user said who is there.
    pub fn with(&mut self, with: With) {
        self.there.with(with);
    }

    /// Whether what the computer plays is a call.
    pub fn is_in_a_call(&mut self, call: bool) {
        self.there.is_in_a_call(call);
    }

    /// Whether others are heard near the user.
    pub fn is_a_room(&self) -> bool {
        self.there.is_a_room()
    }

    /// Whether someone is heard near the user of whom nothing is known.
    pub fn has_a_stranger(&self) -> bool {
        self.there.has_a_stranger()
    }

    /// Those who are heard, as the user may speak of them.
    pub fn called(&self) -> Vec<By> {
        self.there.called()
    }

    /// The number of who is called that, or may be.
    pub fn number_of(&self, name: &str) -> Option<u32> {
        self.there.number_of(name)
    }

    /// The user said whose the voice with this number is: what it sounds like.
    pub fn is(&mut self, number: u32, by: By) -> Option<Print> {
        self.there.is(number, by)
    }

    /// Nobody there is called that: the number of who was.
    pub fn is_not(&mut self, name: &str) -> Option<u32> {
        self.there.is_not(name)
    }

    /// All that the user said of whose voices those are, to go back to it.
    pub fn names(&self) -> who::Said {
        self.there.names_said()
    }

    pub fn names_were(&mut self, said: who::Said) {
        self.there.names_were(said);
    }

    pub fn jotted(&self) -> &[String] {
        &self.jotted
    }

    /// Takes in what was `said`. It is on the disk when this is done, or is
    /// written with what comes next when the disk doesn't take it.
    pub fn says(&mut self, said: Said) -> io::Result<()> {
        let latest = said.to;
        self.adds(&said);
        self.heard.push(said);
        let old = |held: &Held| held.to + CHANGES < latest;
        let more = self.lines[self.settled..].iter().take_while(|held| old(held)).count();
        self.settles(self.settled + more)
    }

    /// The user said this to the application, and called it for that: it isn't
    /// for the notes, nor is its name, which `calls` tells.
    pub fn was_for_it(&mut self, said: &str, calls: impl Fn(&str) -> bool) -> io::Result<()> {
        let left = |text: &str| without(text, said, &calls);
        for heard in self.heard.iter_mut().rev().take(LATELY).filter(|heard| heard.who == Who::You) {
            if let Some(left) = left(&heard.text) {
                heard.text = left;
            }
        }
        self.heard.retain(|heard| !heard.text.is_empty());
        for held in &mut self.lines[self.settled..] {
            if let Some(left) = left(&held.text) {
                held.text = left;
            }
        }
        let settled = self.settled;
        let mut at = 0..;
        self.lines.retain(|held| at.next().is_some_and(|at| at < settled) || !held.text.is_empty());
        self.settles(settled)
    }

    /// The lines up to `to` won't change.
    fn settles(&mut self, to: usize) -> io::Result<()> {
        let kept = |held: &Held| self.line(held).kept(self.began);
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

    fn adds(&mut self, said: &Said) {
        let of = self.there.hears(said.who, said.voice.as_ref());
        // Never before what is written for good.
        let after = self.lines[self.settled..].iter().rposition(|held| held.at <= said.from);
        let at = self.settled + after.map_or(0, |after| after + 1);
        let before = after.map(|_| at - 1);
        if let Some(before) = before
            && self.there.by(self.lines[before].of) == self.there.by(of)
            && goes_on(&self.lines[before], said)
        {
            let held = &mut self.lines[before];
            held.text.push(' ');
            held.text.push_str(&said.text);
            held.to = held.to.max(said.to);
            return;
        }
        self.lines.insert(at, Held { at: said.from, to: said.to, of, text: said.text.clone() });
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
        let last = (self.lines().next_back(), self.jotted.len());
        let knows = self.knows.replace(last);
        if knows == self.knows {
            return String::new();
        }
        let mut told = format!(
            "<notes>\nNotes are being taken of what is said around the user, who is \"You\". Anyone else has their name when their voice is known, with a question mark when it is only likely, or a number when it isn't, as \"Voice 2\". \"Others\" is several people that nothing tells apart. It has gone on for {}. All of it is in \"{}\".\n",
            clock(self.lines.last().map_or(Duration::ZERO, |held| held.to)),
            self.record.place().join("said.txt").display(),
        );
        let new: Vec<Line> = self.lines().filter(|line| line.at >= self.told).collect();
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
        self.told = self.lines.last().map_or(Duration::ZERO, |held| held.at);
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
        if self.heard.iter().any(|said| said.voice.is_some()) {
            let heard = std::mem::take(&mut self.heard);
            self.there.settles(heard.iter().filter_map(|said| Some((said.who, said.voice.as_ref()?))));
            // Whose each line is may be another now.
            (self.settled, self.lines) = (0, Vec::new());
            for said in &heard {
                self.adds(said);
            }
            self.record.begins_again();
        }
        if let Err(error) = self.settles(self.lines.len()) {
            log::warn!("notes: the end isn't kept yet: {error}");
        }
        let ended = self.began + self.lines.last().map_or(Duration::ZERO, |held| held.to);
        let said: Vec<Line> = self.lines().collect();
        if said.is_empty() && self.jotted.is_empty() {
            return None;
        }
        Some(Taken {
            record: self.record,
            began: self.began,
            ended,
            language: self.language,
            said,
            voices: self.there.spoke(),
            with: self.there.told().clone(),
            names: Vec::new(),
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
    format!("[{at}] {}: {}", harmless(&line.who.kept()), harmless(&line.text))
}

impl Line {
    /// As it is kept, of one that `began` then.
    fn kept(&self, began: SystemTime) -> library::Said {
        library::Said { at: began + self.at, who: self.who.who(), text: self.text.clone() }
    }
}

/// `text` with nothing in it that would be read as a mark of ours.
fn harmless(text: &str) -> String {
    text.replace(['<', '\n'], " ")
}

/// What is left of `text` without what the user `asked` the application at the
/// end of it, nor its name before that, which `calls` tells. Nothing when that
/// isn't there.
pub fn without(text: &str, asked: &str, calls: &impl Fn(&str) -> bool) -> Option<String> {
    let words = |text: &str| plain(text).split(' ').filter(|word| !word.is_empty()).count();
    let long = words(asked);
    let ends = |text: &str| -> Vec<usize> {
        let starts = text.char_indices().filter(|(at, _)| *at == 0 || text[..*at].ends_with(char::is_whitespace));
        // In French a mark stands alone, and is no word.
        let is_word = |at: &usize| {
            text[*at..].split_whitespace().next().is_some_and(|word| word.contains(char::is_alphanumeric))
        };
        starts.map(|(at, _)| at).filter(is_word).collect()
    };
    let at = ends(text).into_iter().rev().find(|at| words(&text[*at..]) >= long)?;
    if long == 0 || plain(&text[at..]) != plain(asked) {
        return None;
    }
    let before = text[..at].trim_end();
    // "Hey Aloud", and not the end of the sentence before.
    let mut words = ends(before).into_iter().rev().take(3);
    let mut name = words.next().filter(|at| calls(&before[*at..]));
    while let (Some(last), Some(next)) = (name, words.next()) {
        if before[..last].trim_end().ends_with(['.', '!', '?', '…']) || !calls(&before[next..]) {
            break;
        }
        name = Some(next);
    }
    // One or two words end many sentences of the others.
    if long < 3 && at > 0 && name.is_none() {
        return None;
    }
    Some(before[..name.unwrap_or(before.len())].trim_end().into())
}

/// Whether `said`, by the same one, is the rest of what `before` has.
fn goes_on(before: &Held, said: &Said) -> bool {
    let words = |text: &str| text.split_whitespace().count();
    let text = &before.text;
    let whole = text.ends_with(['.', '!', '?', '…']) && words(text) >= SENTENCE;
    said.from.saturating_sub(before.to) < GOES_ON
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
    /// The voices there were, and who the user said was there.
    voices: Vec<who::Spoke>,
    with: With,
    /// The names found of those who have a number.
    names: Vec<(u32, By)>,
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
            who: By::of(&said.who),
            text: said.text,
        };
        let taken = Self {
            record: library.take_up(id)?,
            began,
            ended: whole.said.last().map_or(began, |last| last.at),
            language,
            said: whole.said.into_iter().map(line).collect(),
            voices: Vec::new(),
            with: With::default(),
            names: Vec::new(),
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

    /// Those of the names found in it that the words show, from now on with a
    /// question mark in it. No name is better than a wrong one.
    pub fn finds(&mut self, names: &[Found]) -> Vec<Found> {
        let mut found: Vec<Found> = Vec::new();
        for one in names {
            let Some(name) = called(&one.name).filter(|name| name.split(' ').count() <= 3) else { continue };
            let is = |other: &str| plain(other) == plain(&name);
            let taken = self.said.iter().any(|line| matches!(&line.who, By::Named(there) if is(there)));
            if taken || found.iter().any(|other| other.voice == one.voice || is(&other.name)) {
                continue;
            }
            let theirs = |line: &Line| line.who == By::Voice(one.voice);
            let quoted = |words: &str, theirs: &dyn Fn(&Line) -> bool| {
                let words = plain(words);
                !words.is_empty() && self.said.iter().any(|line| theirs(line) && plain(&line.text).contains(&words))
            };
            let named = |words: &str| format!(" {} ", plain(words)).contains(&format!(" {} ", plain(&name)));
            let asked = quoted(&one.asked, &|line| !theirs(line));
            let said = quoted(&one.said, &theirs);
            let told = self.with.names.iter().any(|there| is(there));
            if !said || !(named(&one.said) || asked && named(&one.asked) || told) {
                log::info!("notes: a name was found that the words don't show");
                continue;
            }
            let asked = if asked { one.asked.trim().into() } else { String::new() };
            found.push(Found { voice: one.voice, name, asked, said: one.said.trim().into() });
        }
        found.extend(self.is_left(&found));
        for one in &found {
            let (number, name) = (By::Voice(one.voice), By::Maybe(one.name.clone()));
            for who in self.said.iter_mut().map(|line| &mut line.who).filter(|who| **who == number) {
                who.clone_from(&name);
            }
            for who in self.voices.iter_mut().map(|voice| &mut voice.by).filter(|who| **who == number) {
                who.clone_from(&name);
            }
            self.names.push((one.voice, name));
        }
        if !found.is_empty() {
            self.record.begins_again();
            let all = self.said.iter().map(|line| line.kept(self.began)).collect();
            if let Err(error) = self.record.says(all, &[]) {
                log::warn!("notes: the names aren't kept yet: {error}");
            }
        }
        found
    }

    /// The only voice with no name is of the only one who was said to be there
    /// and has none.
    fn is_left(&self, found: &[Found]) -> Option<Found> {
        let named = |name: &&String| {
            let is = |other: &str| plain(other) == plain(name);
            found.iter().any(|one| is(&one.name)) || self.voices.iter().any(|voice| matches!(&voice.by, By::Named(there) if is(there)))
        };
        let mut names = self.with.names.iter().filter(|name| !named(name));
        let unknown = |voice: &&who::Spoke| {
            voice.by == By::Voice(voice.number) && !found.iter().any(|one| one.voice == voice.number) && voice.print.heard() >= who::NEW
        };
        let mut voices = self.voices.iter().filter(unknown);
        let (name, voice) = (names.next()?, voices.next()?);
        let yours = self.said.iter().any(|line| line.who == By::You);
        if names.next().is_some() || voices.next().is_some() || !yours {
            return None;
        }
        let first = self.said.iter().find(|line| line.who == voice.by)?;
        Some(Found { voice: voice.number, name: name.clone(), asked: String::new(), said: first.text.clone() })
    }

    /// Whose voices these were, for the user to name them.
    pub fn voices(&self) -> &[who::Spoke] {
        &self.voices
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
        // They were made with numbers, whatever the language.
        let mut names = self.names.clone();
        for line in &self.said {
            if let By::Voice(number) = line.who
                && !names.iter().any(|(of, _)| *of == number)
            {
                names.push((number, line.who.clone()));
            }
        }
        let named = |mut text: String| {
            for (number, name) in &names {
                for from in Language::ALL {
                    text = who::renamed(&text, &By::Voice(*number).shown(from), &name.shown(language));
                }
                // The one who made them said both, at times.
                if let By::Named(bare) | By::Maybe(bare) = name {
                    let shown = name.shown(language);
                    for twice in [format!("{shown} ({bare})"), format!("{bare} ({shown})")] {
                        text = text.replace(&twice, &shown);
                    }
                }
            }
            text
        };
        notes.title = named(notes.title);
        // A name it gave to a voice is as sure where it does something.
        for task in &mut notes.todo {
            let is = names.iter().find(|(_, name)| name.is_called(&task.who));
            if let Some((_, name)) = is {
                task.who = name.shown(language);
            }
        }
        let written = named(notes.written(self.began, self.ended, language));
        let kept = self.record.notes(&written);
        self.record.is_titled(&notes.title, Titled::Agent);
        kept?;
        self.settled();
        Ok(self.record.ends())
    }
}

#[cfg(test)]
mod tests;
