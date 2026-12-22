//! What the agent draws over the screen, to show something to the user.

use crate::machine::{Area, Point};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Color {
    #[default]
    Orange,
    Red,
    Green,
    Blue,
    Yellow,
    Purple,
}

impl Color {
    pub fn named(name: &str) -> Option<Self> {
        Some(match name.trim().to_lowercase().as_str() {
            "orange" => Self::Orange,
            "red" => Self::Red,
            "green" => Self::Green,
            "blue" => Self::Blue,
            "yellow" => Self::Yellow,
            "purple" | "violet" | "pink" => Self::Purple,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Shape {
    Circle(Area),
    Box(Area),
    Highlight(Area),
    /// Points at this.
    Arrow(Area),
    /// Words, beside this when it is about something.
    Note(Option<Area>),
    Path(Vec<Point>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark {
    pub id: u64,
    pub shape: Shape,
    pub text: String,
    pub color: Color,
}
