//! Where the system isn't asked for anything: the windows are as GPUI makes
//! them.

use super::{Key, Screen};
use gpui::Window;
use screen::machine::{Area, Point};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Native;

impl Native {
    pub fn of(_: &Window) -> Option<Self> {
        None
    }
    pub fn float(self) {}
    pub fn passes(self, _: bool) {}
    pub fn takes_keyboard(self, _: bool) {}
    pub fn show(self, _: bool) {}
    pub fn place(self, _: Area) {}
    pub fn moves(self, _: i32, _: i32) {}
    pub fn shows_under(self, _: Self) {}
    pub fn keeps_its_scale(self) {}
    pub fn draws_for(self, _: f32, _: Area) {}
    pub fn area(self) -> Option<Area> {
        None
    }
}

/// The pixels of the desktop in one of the points it is drawn in.
pub fn drawn_for(_: &Window) -> f32 {
    1.
}

pub fn pointer() -> Option<Point> {
    None
}

pub fn pressing() -> bool {
    false
}

pub fn is_down(_: Key) -> bool {
    false
}

pub fn lets_another_answer() {}

pub fn reduces_motion() -> bool {
    false
}

pub fn screens() -> Vec<Screen> {
    Vec::new()
}
