//! A conversation out loud with a coding agent.
//!
//! [`talk`] holds the rules: what is done with what the user says, what the
//! agent writes and what the voice says. It has no sound, no agent and no
//! clock of its own. [`engine`] runs it with the real ones, on a thread of
//! its own, and shows a [`talk::View`] of it to the window.

mod acting;
pub mod approval;
mod consent;
pub mod engine;
mod french;
pub mod instructions;
pub mod settings;
mod subtitles;
pub mod talk;
pub mod writing;

pub use engine::{Command, Engine};
pub use settings::Settings;
pub use talk::{Line, Status, View};
