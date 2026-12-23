//! Voices that say an answer, a piece at a time.
//!
//! A voice is given the pieces of a turn as they are written, and gives back
//! its sound as it is made. Every voice is a thread that takes [`Say`] and
//! tells [`Spoken`]: what plays the sound knows nothing of who made it.

pub mod elevenlabs;
pub mod known;
pub mod local;
pub mod natural;
mod reading;
mod trim;

use crate::Language;
use serde::{Deserialize, Serialize};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

/// What a voice is told.
#[derive(Clone, Debug, PartialEq)]
pub enum Say {
    /// Something will be said soon: a voice that needs a connection opens
    /// it.
    Soon,
    /// The next piece of the turn numbered.
    Piece { turn: u64, text: String },
    /// The turn has no other piece.
    End { turn: u64 },
    /// How to speak from now on.
    Manner(Manner),
    /// Another voice speaks, and works: what this one takes of the computer
    /// can be let go of, until it is told that something will be said.
    Rest,
}

/// What a voice gives back.
#[derive(Clone, Debug, PartialEq)]
pub enum Spoken {
    Sound {
        turn: u64,
        rate: u32,
        samples: Vec<f32>,
    },
    /// All of the turn was given.
    Done { turn: u64 },
    /// The turn can't be said, or no more of it, and why.
    Failed { turn: u64, why: Failure },
    /// Whether the voice can be counted on: that it can, once it is known and
    /// after each turn it says; that it can't, as soon as something is wrong,
    /// for another to be ready by the time it is known to have failed.
    Works(bool),
}

/// Why a voice couldn't speak.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The key is missing or refused.
    Key,
    /// The account has no credits left.
    Credits,
    /// It can't be reached.
    Unreachable,
    Other(String),
}

/// How a voice speaks.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Manner {
    pub language: Language,
    /// One of the voices of this computer.
    pub speaker: i32,
    /// The one that speaks French: those of [`local::FRENCH`] first, then
    /// the others.
    pub in_french: i32,
    /// Which of [`known::NATURAL`] speaks, when a graphics card does.
    pub natural: i32,
    /// The one that speaks French.
    pub natural_in_french: i32,
    /// 1 is the voice's own pace.
    pub speed: f32,
    /// The voice of ElevenLabs, by its id.
    pub elevenlabs_voice: String,
    pub elevenlabs_model: String,
    /// From 0, expressive, to 1, even.
    pub stability: f32,
    /// How close to the voice it was made from, from 0 to 1.
    pub similarity: f32,
    /// How much its style is pushed, from 0 to 1: slower above 0.
    pub style: f32,
}

impl Default for Manner {
    fn default() -> Self {
        Self {
            language: Language::default(),
            speaker: 0,
            in_french: 0,
            natural: 0,
            natural_in_french: 0,
            speed: 1.05,
            elevenlabs_voice: String::new(),
            elevenlabs_model: elevenlabs::MODELS[0].0.into(),
            stability: 0.5,
            similarity: 0.75,
            style: 0.0,
        }
    }
}

impl Manner {
    /// Which of [`local::FRENCH`] speaks, if one does.
    pub fn from_france(&self) -> Option<usize> {
        let at = usize::try_from(self.in_french).unwrap_or_default();
        (self.language == Language::French && at < local::FRENCH.len()).then_some(at)
    }

    /// Which of [`known::NATURAL`] speaks the language.
    pub fn natural_one(&self) -> usize {
        let at = self.language.pick(self.natural, self.natural_in_french);
        usize::try_from(at).unwrap_or_default().min(known::NATURAL.len() - 1)
    }

    /// Which of the other voices of this computer speaks.
    fn other(&self) -> i32 {
        let at = match self.language {
            Language::English => self.speaker,
            Language::French => self.in_french - local::FRENCH.len() as i32,
        };
        at.clamp(0, local::SPEAKERS - 1)
    }
}

/// `text` as a voice is given it.
fn as_said(text: &str, language: Language) -> String {
    match language {
        Language::French => reading::in_french(text),
        Language::English => text.to_string(),
    }
}

/// The turn being said: shared by who stops it and who speaks, for a voice
/// to stop in the middle of a piece.
#[derive(Clone, Debug, Default)]
pub struct Floor(Arc<AtomicU64>);

impl Floor {
    /// Every turn before `turn` is over.
    pub fn give(&self, turn: u64) {
        self.0.fetch_max(turn, Ordering::SeqCst);
    }

    /// Whether `turn` is still to be said.
    pub fn has(&self, turn: u64) -> bool {
        turn >= self.0.load(Ordering::SeqCst)
    }
}
