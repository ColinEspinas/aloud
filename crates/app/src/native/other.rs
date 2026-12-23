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
    pub fn area(self) -> Option<Area> {
        None
    }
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

pub fn screens() -> Vec<Screen> {
    Vec::new()
}
