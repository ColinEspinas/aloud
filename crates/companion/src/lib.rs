//! A ball: a small living thing of light with two eyes, that shows what goes
//! on by how it looks and moves.
//!
//! [`Life`] is how it moves: it is told what goes on, lives, and has a
//! [`life::Pose`] at any moment. [`draw`] makes the picture of a pose, on
//! the processor. Neither knows of windows.

pub mod life;
pub mod matter;
#[cfg(test)]
mod tests;
mod wide;

pub use life::Life;
pub use matter::{Sheet, draw};

/// What it is made of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Kind {
    /// A drop of something bright, that ripples as it talks.
    #[default]
    Drop,
    /// Sheets of light that turn on themselves.
    Veil,
    /// Soft gel, with cheeks and a small mouth.
    Mochi,
    /// Dust and light, with two stars for eyes.
    Nebula,
}

/// What it does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Mood {
    /// It isn't there: it leaves, and comes back from there.
    Away,
    #[default]
    Waits,
    Listens,
    Thinks,
    /// It acts on the computer.
    Works,
    Speaks,
    /// It waits for a yes or a no.
    Asks,
    /// What was asked is done.
    Pleased,
    /// It tidies up its memory.
    Tidies,
    /// Something is wrong.
    Wrong,
    /// The microphone is off.
    Sleeps,
}
