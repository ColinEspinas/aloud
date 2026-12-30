//! A conversation out loud with a coding agent.
//!
//! [`talk`] holds the rules: what is done with what the user says, what the
//! agent writes and what the voice says. It has no sound, no agent and no
//! clock of its own. [`engine`] runs it with the real ones, on a thread of
//! its own, and shows a [`talk::View`] of it to the window.

mod acting;
mod beside;
mod itself;
mod waits;
pub mod approval;
mod attention;
mod consent;
pub mod engine;
pub mod french;
mod guests;
pub mod instructions;
mod kept;
pub mod library;
mod name;
pub mod notes;
pub mod own;
pub mod people;
pub mod remembers;
pub mod settings;
mod subtitles;
pub mod talk;
pub mod under_way;
pub mod voice;
pub mod writing;

pub use engine::{Command, Engine};
pub use kept::last as session;
pub use settings::Settings;
pub use talk::{Line, Status, View};
