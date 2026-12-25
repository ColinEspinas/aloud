//! What goes on beside the conversation: work done in a window behind the
//! user's, something waited for, notes being taken, a lesson.
//!
//! All of it is shown in the same place, behind the ball, and ended from
//! there or by saying so. Whoever runs one of these keeps its [`UnderWay`] up
//! to date, and takes it off the list once it is over.

use crate::notes::By;
use std::{sync::Arc, time::SystemTime};

/// What kind of thing it is, which gives its icon and what ends it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum What {
    /// Work done in a window that isn't in front, named as its title is.
    Behind { window: String },
    /// Something on the computer is waited for.
    Watch,
    /// The user is told something then.
    Reminder { at: SystemTime },
    /// What is said around the user is written down, since then.
    Notes { since: SystemTime },
    /// The user does something, one step after the other.
    Lesson,
}

/// Where it stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stands {
    #[default]
    Goes,
    /// The user is where it works: it goes on once they leave.
    GivesWay,
    /// It asked something, and waits for the answer.
    Asks,
    /// It is over, and what comes of it is being made: the notes of a meeting
    /// are written, and nothing is heard for them any more.
    Ends,
    /// It is done, and stays until the user has seen it.
    Done,
    Failed,
}

/// One of them, as it is shown.
#[derive(Clone, Debug, PartialEq)]
pub struct UnderWay {
    pub id: u64,
    pub what: What,
    /// In a few words, in the user's language: "Filling in the form".
    pub name: String,
    /// What it is at right now: "Writing the doctor's name".
    pub now: String,
    /// How far it is, when that is known: 4 of 6.
    pub far: Option<(usize, usize)>,
    pub stands: Stands,
}

impl UnderWay {
    /// Whether it isn't over.
    pub fn goes(&self) -> bool {
        !matches!(self.stands, Stands::Done | Stands::Failed)
    }
}

/// What it says by itself, with one thing the user can do about it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct News {
    /// What it is about: a number of its own, or of what is under way.
    pub id: u64,
    /// In a few words, in the user's language: "The export is over".
    pub text: String,
    pub then: Then,
}

/// What that is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Then {
    #[default]
    Nothing,
    /// `Command::ShowMe`, with its number.
    ShowMe,
    /// `Command::Undo`, with its number.
    Undo,
    /// `Command::WasMe`: what was left alone was from the user.
    WasMe,
    /// The window opens on the last meeting of [`Shown::earlier`]: its notes
    /// are ready.
    ///
    /// [`Shown::earlier`]: crate::engine::Shown::earlier
    Open,
}

/// What is written down while notes are taken, for the user to look at.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Notes {
    /// The last of what was said, the oldest first: a few lines.
    pub said: Vec<Said>,
    /// What the user jotted down, all of it.
    pub wrote: Vec<String>,
    /// No word has come for a while, though the call plays sound.
    pub deaf: bool,
    /// They are asked who is with them, for a few seconds: whoever they name is
    /// known by it.
    pub asks_who: bool,
    /// The room is written down with their call.
    pub both: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Said {
    pub at: SystemTime,
    pub by: By,
    pub text: String,
}

/// What the work sees of its window, small, while the user looks at it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Peek {
    pub id: u64,
    pub wide: u32,
    pub high: u32,
    /// Four bytes a pixel: blue, green, red, and one that is full.
    pub pixels: Arc<[u8]>,
}
