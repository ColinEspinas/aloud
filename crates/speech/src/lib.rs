//! Hearing and speaking.
//!
//! - [`audio`] opens the microphone and the speakers, and takes what the
//!   speakers play out of what the microphone hears, for the user to be able
//!   to talk over the voice;
//! - [`computer`] is what the other programs play, and [`calls`] says when one
//!   of them is in a call;
//! - [`scribe`] writes down what is said there and what the user says, side by
//!   side;
//! - [`hearing`] turns the microphone into what the user said, a turn at a
//!   time;
//! - [`deciphering`] finds the words in it, while the user speaks;
//! - [`prints`] is what a voice is known by, and [`whose`] tells the user's
//!   from the others' with it, as they speak;
//! - [`apart`] tells who says what in a sound that has several people in it;
//! - [`learning`] learns the user's from sentences they read aloud;
//! - [`ending`] tells a sentence from the beginning of one, for the user not
//!   to be cut while they look for a word;
//! - [`pieces`] cuts an answer, as it is written, into what is said at once;
//! - [`voices`] says those pieces, on this computer or with ElevenLabs;
//! - [`samples`] are the recordings of the voices, for the user to choose one;
//! - [`models`] is what is downloaded for the computer to hear and speak by
//!   itself.
//!
//! Every engine runs on a thread of its own and is spoken to through
//! channels: nothing here waits on the window's thread.

// The systems whose turn comes later don't use all of it.
#![cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]

mod ahead;
pub mod apart;
pub mod audio;
pub mod calls;
pub mod computer;
pub mod deciphering;
pub mod ending;
pub mod hearing;
pub mod learning;
pub mod models;
pub mod pieces;
mod places;
pub mod prints;
pub mod samples;
pub mod scribe;
pub mod turns;
pub mod voices;
pub mod whose;

use serde::{Deserialize, Serialize};

/// A language the user speaks and is answered in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    English,
    French,
}

impl Language {
    pub const ALL: [Language; 2] = [Language::English, Language::French];

    /// Its ISO 639-1 code, as every engine takes it.
    pub fn code(self) -> &'static str {
        match self {
            Language::English => "en",
            Language::French => "fr",
        }
    }

    /// What is said to the user in the language.
    pub fn pick<T>(self, english: T, french: T) -> T {
        match self {
            Language::English => english,
            Language::French => french,
        }
    }

    /// Its name, in itself.
    pub fn name(self) -> &'static str {
        match self {
            Language::English => "English",
            Language::French => "Français",
        }
    }
}
