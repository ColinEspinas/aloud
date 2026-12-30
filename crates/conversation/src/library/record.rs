//! The one going on, written as it goes.

use super::{ABOUT, AGENT, About, Entry, JOTTED, Known, Library, NOTES, Of, SAID, Said, Titled, Who, lines, put, title};
use agents::Past;
use jiff::Zoned;
use std::{
    fs, io,
    io::{Read as _, Seek as _, SeekFrom, Write as _},
    path::PathBuf,
    time::SystemTime,
};

/// Writes a conversation, or a meeting, as it goes. Nothing is on the disk
/// before something was said.
#[derive(Debug)]
pub struct Record {
    library: Library,
    pub(super) about: About,
    known: Known,
    /// Its folder is there.
    kept: bool,
    /// How much of `said.txt` is of lines that won't change.
    whole: u64,
    /// After them, there are some that may.
    more: bool,
    /// What the disk refused, for the next time.
    waits: Vec<Said>,
    /// The user said something in it.
    asked: bool,
    /// Something was answered in it.
    answered: bool,
    /// How it was when it was taken up.
    was: Option<(u64, About)>,
}

impl Library {
    /// One that begins now.
    pub fn begin(&self, of: Of) -> Record {
        Record {
            library: self.clone(),
            about: About::new(of, SystemTime::now()),
            known: Known::default(),
            kept: false,
            whole: 0,
            more: false,
            waits: Vec::new(),
            asked: false,
            answered: false,
            was: None,
        }
    }

    /// Goes on with `id`: what is said is added to it.
    pub fn take_up(&self, id: &str) -> Option<Record> {
        let about = self.about(id)?;
        let mut record = Record {
            library: self.clone(),
            about,
            known: self.known(id),
            kept: true,
            whole: 0,
            more: false,
            waits: Vec::new(),
            asked: true,
            answered: true,
            was: None,
        };
        // A last line that was cut is ended: nothing is written after it.
        let file = record.place().join(SAID);
        let text = fs::read(&file).unwrap_or_default();
        record.whole = text.len() as u64;
        if text.last().is_some_and(|last| *last != b'\n') {
            let ended = fs::OpenOptions::new().append(true).open(&file).and_then(|mut file| file.write_all(b"\n"));
            record.whole += u64::from(ended.is_ok());
        }
        record.was = Some((record.whole, record.about.clone()));
        Some(record)
    }
}

impl Record {
    pub fn entry(&self) -> &Entry {
        &self.about.entry
    }

    /// Where it is kept.
    pub fn place(&self) -> PathBuf {
        self.library.place(&self.about.entry.id)
    }

    /// Whether nothing was said in it yet.
    pub fn is_empty(&self) -> bool {
        !self.kept && self.waits.is_empty()
    }

    /// Whether the user said something in it: what is told by itself is no
    /// conversation yet.
    pub fn is_asked(&self) -> bool {
        self.asked
    }

    /// Whether there is an answer in it: with none, there is nothing to go back
    /// to.
    pub fn is_answered(&self) -> bool {
        self.answered
    }

    /// Adds `said`, and after it what is `going`: that is written again each
    /// time, until it is given as said, or no longer given.
    pub fn says(&mut self, said: Vec<Said>, going: &[Said]) -> io::Result<()> {
        if said.is_empty() && going.is_empty() && self.waits.is_empty() && !self.more {
            return Ok(());
        }
        for said in &said {
            self.asked |= said.who == Who::User;
            self.answered |= said.who != Who::User;
            self.about.entry.last = said.at;
            let request = said.who == Who::User && self.about.titled == Titled::Said;
            // "Hello" is no title, once there is one.
            let short = self.about.entry.title.split_whitespace().count() < 2;
            if request && short {
                let title = title::of_request(&said.text);
                if title.split_whitespace().count() >= 2 || self.about.entry.title.is_empty() {
                    self.about.entry.title.clone_from(&title);
                }
            }
        }
        let news = !said.is_empty();
        self.waits.extend(said);
        self.more = !going.is_empty();
        let whole: String = self.waits.iter().map(lines::write).collect();
        let going: String = going.iter().map(lines::write).collect();
        self.is_kept()?;
        let file = fs::OpenOptions::new().write(true).create(true).truncate(false).open(self.place().join(SAID));
        // Its folder was taken away: what is said from now on has another.
        let gone = file.as_ref().is_err_and(|error| error.kind() == io::ErrorKind::NotFound);
        (self.kept, self.whole) = (!gone, if gone { 0 } else { self.whole });
        let mut file = file?;
        // One the user made shorter meanwhile is theirs.
        let at = self.whole.min(file.metadata()?.len());
        file.set_len(at)?;
        file.seek(SeekFrom::Start(at))?;
        file.write_all(format!("{whole}{going}").as_bytes())?;
        self.whole = at + whole.len() as u64;
        self.waits.clear();
        if news { self.about.write(&self.place()) } else { Ok(()) }
    }

    /// What was said in it is given again from the first word, in place of what
    /// there is.
    pub fn begins_again(&mut self) {
        self.whole = 0;
        self.waits.clear();
    }

    /// Has its folder made.
    fn is_kept(&mut self) -> io::Result<()> {
        if self.kept {
            return Ok(());
        }
        fs::create_dir_all(&self.library.folder)?;
        let began = Zoned::try_from(self.about.entry.began).map_err(io::Error::other)?;
        let id = began.strftime("%Y-%m-%d-%H%M%S").to_string();
        let mut number = 1;
        loop {
            self.about.entry.id = if number == 1 { id.clone() } else { format!("{id}-{number}") };
            match fs::create_dir(self.place()) {
                Ok(()) => break,
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists && number < 100 => number += 1,
                Err(error) => return Err(error),
            }
        }
        self.kept = true;
        self.about.write(&self.place())
    }

    /// Gives it a title, unless it has a better one. Whether it did.
    pub fn is_titled(&mut self, title: &str, by: Titled) -> bool {
        let titled = self.about.is_titled(title, by);
        if titled && self.kept {
            self.tells_trouble(self.about.write(&self.place()));
        }
        titled
    }

    /// Keeps the notes, in place of those there were.
    pub fn notes(&mut self, notes: &str) -> io::Result<()> {
        self.is_kept()?;
        put(&self.place().join(NOTES), notes.as_bytes())
    }

    /// Adds what the user wrote down.
    pub fn jots(&mut self, text: &str) -> io::Result<()> {
        self.is_kept()?;
        let mut file = fs::OpenOptions::new().append(true).create(true).open(self.place().join(JOTTED))?;
        writeln!(file, "{}", text.trim())
    }

    /// How `agent` takes it up, and all that it keeps of it.
    pub fn is_with(&mut self, agent: &str, past: Past, sessions: impl IntoIterator<Item = String>) -> io::Result<()> {
        let known = Known { agent: agent.into(), past: Some(past), sessions: self.known.sessions.clone() };
        self.knows(known, agent, sessions)
    }

    /// All that `agent` keeps of it, for that to be deleted with it: nothing is
    /// taken up again there.
    pub fn is_known_by(&mut self, agent: &str, sessions: impl IntoIterator<Item = String>) -> io::Result<()> {
        self.knows(self.known.clone(), agent, sessions)
    }

    fn knows(&mut self, mut known: Known, agent: &str, sessions: impl IntoIterator<Item = String>) -> io::Result<()> {
        for session in sessions {
            let one = (agent.to_string(), session);
            if !known.sessions.contains(&one) {
                known.sessions.push(one);
            }
        }
        if !self.kept || known == self.known {
            return Ok(());
        }
        put(&self.place().join(AGENT), &serde_json::to_vec(&known)?)?;
        self.known = known;
        Ok(())
    }

    /// How `agent` takes it up, if it was the last to be in it.
    pub fn past(&self, agent: &str) -> Option<Past> {
        self.known.past.clone().filter(|_| self.known.agent == agent)
    }

    /// Whether there are more words of the user's in it than the last.
    pub fn is_more(&self) -> bool {
        self.said().iter().filter(|said| said.who == Who::User).nth(1).is_some()
    }

    /// It is let go of, with nothing left of it.
    pub fn vanishes(self) {
        if self.kept {
            self.tells_trouble(self.library.delete(&self.about.entry.id));
        }
    }

    /// What was said in it.
    pub fn said(&self) -> Vec<Said> {
        // Without what may still change.
        let mut said = self.first(self.whole);
        said.extend(self.waits.iter().cloned());
        said
    }

    /// How many things the user said in it since it was taken up.
    pub fn since(&self) -> usize {
        let asked = |said: &[Said]| said.iter().filter(|said| said.who == Who::User).count();
        let before = self.was.as_ref().map_or(0, |(whole, _)| asked(&self.first(*whole)));
        asked(&self.said()).saturating_sub(before)
    }

    /// What is in the first `long` bytes of what was said.
    fn first(&self, long: u64) -> Vec<Said> {
        let mut text = Vec::new();
        let read = fs::File::open(self.place().join(SAID)).and_then(|file| file.take(long).read_to_end(&mut text));
        if self.kept && read.is_ok() { lines::read(&text) } else { Vec::new() }
    }

    /// It is over: what goes in the list. One nobody answered leaves nothing,
    /// nor does one with nothing in it but what the application told by itself.
    pub fn ends(self) -> Option<Entry> {
        if self.about.entry.of == Of::Conversation && !(self.asked && self.answered) {
            self.vanishes();
            return None;
        }
        self.kept.then_some(self.about.entry)
    }

    /// As it was before it was taken up: what goes back in the list. One that
    /// wasn't is gone.
    pub fn reverts(mut self) -> Option<Entry> {
        let Some((whole, about)) = self.was.take() else {
            self.vanishes();
            return None;
        };
        let file = fs::OpenOptions::new().write(true).open(self.place().join(SAID));
        self.tells_trouble(file.and_then(|file| file.set_len(whole)).and_then(|()| about.write(&self.place())));
        Some(about.entry)
    }

    fn tells_trouble(&self, done: io::Result<()>) {
        if let Err(error) = done {
            log::warn!("library: {ABOUT} of {}: {error}", self.about.entry.id);
        }
    }
}
