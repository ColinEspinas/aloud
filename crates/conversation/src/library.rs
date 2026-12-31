//! What was said before, kept on this computer: the conversations, and the
//! notes of meetings, in one list.
//!
//! Each is a folder of plain files that a person can read without the
//! application:
//!
//! - `about.json`: an [`Entry`].
//! - `agent.json`: what takes the conversation up again.
//! - `said.txt`: what was said, a line for each, as it comes.
//! - `notes.md`: the notes, when there are some.
//! - `jotted.txt`: what the user wrote during it.
//!
//! Nothing of the sound is ever kept.
//!
//! A [`Record`] writes the one going on. Nothing here stops a conversation: a
//! folder that isn't of the application is let be, a file cut in the middle
//! is read as far as it goes, and what a full disk refuses is written later.

mod find;
mod lines;
mod record;
mod retold;
mod title;

pub use find::{Finder, Found, Meant};
pub(crate) use find::fold;
pub use lines::{Said, Who};
pub use record::Record;
pub use retold::retold;

use crate::notes::who::{By, renamed};
use agents::Past;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use speech::Language;
use std::{
    fs, io,
    path::{Path, PathBuf},
    time::SystemTime,
};

/// What is kept of one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Of {
    Conversation,
    Meeting,
}

/// One of the list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// The name of its folder.
    pub id: String,
    pub of: Of,
    /// A few words, in the language it was in.
    pub title: String,
    pub began: SystemTime,
    /// When something was last said in it.
    pub last: SystemTime,
}

/// Where a title comes from: one is never replaced by a lesser one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Titled {
    /// The first words of the user.
    #[default]
    Said,
    /// An agent found it.
    Agent,
    User,
}

/// What `about.json` holds.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct About {
    #[serde(flatten)]
    pub entry: Entry,
    #[serde(default)]
    pub titled: Titled,
    /// What another version wrote.
    #[serde(flatten)]
    other: Map<String, Value>,
}

/// What `agent.json` holds.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Known {
    /// The agent it was last with, by its id, and how it takes it up.
    agent: String,
    past: Option<Past>,
    /// All that agents keep of it: which agent, and the id it gave.
    sessions: Vec<(String, String)>,
}

/// One of them, with all that was said in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Whole {
    pub entry: Entry,
    pub said: Vec<Said>,
    /// In Markdown. Empty when there are none.
    pub notes: String,
    /// What the user wrote during it.
    pub jotted: String,
}

/// What was said in one and its notes, before someone was called otherwise in
/// them.
#[derive(Clone, Debug)]
pub struct Before {
    id: String,
    said: Vec<u8>,
    notes: Option<Vec<u8>>,
}

const ABOUT: &str = "about.json";
const AGENT: &str = "agent.json";
const SAID: &str = "said.txt";
const NOTES: &str = "notes.md";
const JOTTED: &str = "jotted.txt";
/// How the folder of one being deleted begins, until it is gone.
const GONE: &str = "gone-";

/// The folder they are all in.
#[derive(Clone, Debug)]
pub struct Library {
    folder: PathBuf,
}

impl Library {
    /// The one of the application whose folder is `home`.
    pub fn of(home: &Path) -> Self {
        Self {
            folder: home.join("before"),
        }
    }

    /// Where `id` is kept.
    pub fn place(&self, id: &str) -> PathBuf {
        self.folder.join(id)
    }

    /// All of them, the newest first. It reads a file for each: not on the
    /// thread of the windows.
    pub fn list(&self) -> Vec<Entry> {
        let mut all = at_once(&self.ids(), |id| self.entry(id));
        all.sort_by_key(|entry| std::cmp::Reverse(entry.last));
        all
    }

    /// The names of the folders that may be one.
    fn ids(&self) -> Vec<String> {
        let folders = fs::read_dir(&self.folder).into_iter().flatten().flatten();
        folders.filter_map(|folder| folder.file_name().into_string().ok()).filter(|name| is_id(name)).collect()
    }

    pub fn entry(&self, id: &str) -> Option<Entry> {
        self.about(id).map(|about| about.entry)
    }

    /// What is known of `id`. One whose `about.json` can't be read is known by
    /// what was said in it.
    fn about(&self, id: &str) -> Option<About> {
        if !is_id(id) {
            return None;
        }
        let place = self.place(id);
        let known = fs::read(place.join(ABOUT)).ok().and_then(|text| serde_json::from_slice::<About>(&text).ok());
        if let Some(mut about) = known {
            // The folder may have been renamed: it is what it is found by.
            about.entry.id = id.into();
            return Some(about);
        }
        let said = lines::read(&fs::read(place.join(SAID)).ok()?);
        let first = said.iter().find(|said| said.who == Who::User).or(said.first())?;
        let of = if place.join(NOTES).exists() { Of::Meeting } else { Of::Conversation };
        let mut about = About::new(of, said.first()?.at);
        about.entry.id = id.into();
        about.entry.title = title::of_request(&first.text);
        about.entry.last = said.last()?.at;
        Some(about)
    }

    /// All of `id`.
    pub fn read(&self, id: &str) -> Option<Whole> {
        let entry = self.entry(id)?;
        let place = self.place(id);
        let text = |name| fs::read(place.join(name)).map(|text| String::from_utf8_lossy(&text).into_owned());
        Some(Whole {
            entry,
            said: fs::read(place.join(SAID)).map(|text| lines::read(&text)).unwrap_or_default(),
            notes: text(NOTES).unwrap_or_default(),
            jotted: text(JOTTED).unwrap_or_default(),
        })
    }

    /// Gives `id` a title of the user's. The one going on is renamed by its
    /// [`Record`].
    pub fn rename(&self, id: &str, title: &str) -> io::Result<()> {
        let mut about = self.about(id).ok_or(io::ErrorKind::NotFound)?;
        about.is_titled(title, Titled::User);
        about.write(&self.place(id))
    }

    /// Whoever is called `from` in `id` is called `to` from now on, in what was
    /// said and in its notes, in `language`. What there was, for it to be put
    /// back.
    pub fn calls(&self, id: &str, from: &By, to: &By, language: Language) -> io::Result<Before> {
        self.about(id).ok_or(io::ErrorKind::NotFound)?;
        let place = self.place(id);
        let before = Before { id: id.into(), said: fs::read(place.join(SAID))?, notes: fs::read(place.join(NOTES)).ok() };
        let mut said = lines::read(&before.said);
        for said in said.iter_mut().filter(|said| said.who == from.who()) {
            said.who = to.who();
        }
        put(&place.join(SAID), said.iter().map(lines::write).collect::<String>().as_bytes())?;
        if let Some(notes) = &before.notes {
            let mut notes = String::from_utf8_lossy(notes).into_owned();
            // They are in the language of what was said. "Others" may be a
            // word like any other there.
            let names = Language::ALL.iter().filter(|_| *from != By::Others);
            for from in names.map(|language| from.shown(*language)) {
                notes = renamed(&notes, &from, &to.shown(language));
            }
            put(&place.join(NOTES), notes.as_bytes())?;
        }
        Ok(before)
    }

    /// Puts back what was before [`Library::calls`].
    pub fn puts_back(&self, before: &Before) -> io::Result<()> {
        let place = self.place(&before.id);
        put(&place.join(SAID), &before.said)?;
        before.notes.as_ref().map_or(Ok(()), |notes| put(&place.join(NOTES), notes))
    }

    /// Deletes `id` for good. What agents keep of it is another matter: see
    /// [`Library::sessions`], to be read before.
    pub fn delete(&self, id: &str) -> io::Result<()> {
        // Never a folder that isn't one of these.
        self.about(id).ok_or(io::ErrorKind::NotFound)?;
        let gone = self.folder.join(format!("{GONE}{id}"));
        // It is off the list at once, whatever is left of it.
        fs::rename(self.place(id), &gone)?;
        fs::remove_dir_all(gone)
    }

    /// Deletes what is left of those whose deletion was cut short.
    pub fn sweep(&self) {
        for folder in fs::read_dir(&self.folder).into_iter().flatten().flatten() {
            let name = folder.file_name();
            if name.to_str().and_then(|name| name.strip_prefix(GONE)).is_some_and(is_id) {
                let _ = fs::remove_dir_all(folder.path());
            }
        }
    }

    /// What agents keep of `id`: which agent, and the id it gave.
    pub fn sessions(&self, id: &str) -> Vec<(String, String)> {
        self.known(id).sessions
    }

    fn known(&self, id: &str) -> Known {
        let text = Some(id).filter(|id| is_id(id)).and_then(|id| fs::read(self.place(id).join(AGENT)).ok());
        text.and_then(|text| serde_json::from_slice(&text).ok()).unwrap_or_default()
    }

    /// The one that is `session` for an agent, among the last ones.
    pub fn of_session(&self, session: &str) -> Option<String> {
        const LAST: usize = 50;
        let mut ids = self.ids();
        ids.sort_unstable_by(|one, other| other.cmp(one));
        ids.into_iter().take(LAST).find(|id| self.sessions(id).iter().any(|(_, known)| known == session))
    }
}

/// What `read` gives for each of `ids`. Most of it is waiting for the disk, and
/// for what watches over it: several are read at once.
fn at_once<T: Send>(ids: &[String], read: impl Fn(&String) -> Option<T> + Sync) -> Vec<T> {
    let threads = std::thread::available_parallelism().map_or(4, usize::from).clamp(1, 8);
    let read = &read;
    std::thread::scope(|scope| {
        let all: Vec<_> = ids
            .chunks(ids.len().div_ceil(threads).max(1))
            .map(|ids| scope.spawn(move || ids.iter().filter_map(read).collect::<Vec<T>>()))
            .collect();
        all.into_iter().filter_map(|part| part.join().ok()).flatten().collect()
    })
}

/// Whether `name` is one the application gives: nothing else of the folder is
/// read, nor deleted.
fn is_id(name: &str) -> bool {
    name.len() >= 10 && name.bytes().all(|letter| letter.is_ascii_digit() || letter == b'-')
}

impl About {
    fn new(of: Of, began: SystemTime) -> Self {
        Self {
            entry: Entry {
                id: String::new(),
                of,
                title: String::new(),
                began,
                last: began,
            },
            titled: Titled::default(),
            other: Map::new(),
        }
    }

    /// Takes `title`, unless it has a better one. Whether it did.
    fn is_titled(&mut self, title: &str, by: Titled) -> bool {
        let title = title::tidy(title);
        // An agent may find another each time it is asked: the first is known
        // to the user.
        let better = by > self.titled || by == Titled::User || self.entry.title.is_empty();
        if title.is_empty() || !better {
            return false;
        }
        self.titled = by;
        self.entry.title = title;
        true
    }

    /// Writes it in `place`, in one step.
    fn write(&self, place: &Path) -> io::Result<()> {
        put(&place.join(ABOUT), &serde_json::to_vec_pretty(self)?)
    }
}

/// Writes `file` in one step: it is read while it is written.
fn put(file: &Path, text: &[u8]) -> io::Result<()> {
    let partial = file.with_extension("partial");
    fs::write(&partial, text)?;
    fs::rename(partial, file)
}

#[cfg(test)]
mod tests;
