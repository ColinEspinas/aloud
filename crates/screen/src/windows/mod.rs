//! What Windows does for the agent.
//!
//! The application's own windows are never seen or acted in: neither in a
//! picture, nor among the windows and what is in them.

mod apps;
mod capture;
mod elements;
mod frames;
mod hands;
mod input;
mod reading;

use crate::{
    machine::{
        Area, Button, Chord, Display, Done, Element, Frame, Hands, Handling, Machine, Modifier,
        Pixels, Point,
    },
    reading::Word,
};
use windows::Win32::UI::{
    HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext},
    WindowsAndMessaging::GetCursorPos,
};

pub struct Computer {
    reader: elements::Reader,
}

impl Computer {
    pub fn new() -> Self {
        Self {
            reader: elements::Reader::default(),
        }
    }
}

/// Places are counted in the screens' own pixels, on whichever thread.
fn aware() {
    // SAFETY: it changes how the calls of this thread count.
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
}

fn pointer() -> Point {
    let mut at = windows::Win32::Foundation::POINT::default();
    // SAFETY: `at` is written to during the call only.
    let _ = unsafe { GetCursorPos(&mut at) };
    Point { x: at.x, y: at.y }
}

impl Machine for Computer {
    fn displays(&self) -> Vec<Display> {
        aware();
        capture::displays()
    }

    fn pixels(&self, area: Area) -> Done<Pixels> {
        aware();
        capture::pixels(area)
    }

    fn pointer(&self) -> Point {
        aware();
        pointer()
    }

    fn ours(&self) -> Vec<Area> {
        aware();
        capture::our_areas()
    }

    fn read(&self, pixels: &Pixels, area: Area, scale: f32) -> Vec<Vec<Word>> {
        reading::read(pixels, area, scale)
    }

    fn frames(&self) -> Vec<Frame> {
        aware();
        frames::all()
    }

    fn elements(&self, id: isize, area: Area) -> Vec<Element> {
        aware();
        self.reader.elements(frames::with_popups(id), area)
    }

    fn text(&self, id: isize) -> String {
        self.reader.text(id)
    }

    fn element_at(&self, at: Point) -> Option<Element> {
        self.reader.at(at)
    }

    fn focused(&self) -> Option<Element> {
        self.reader.focused()
    }

    fn press(&self, at: Point, button: Button, times: u8, held: &[Modifier]) -> Done {
        aware();
        input::press(at, button, times, held)
    }

    fn hover(&self, at: Point) -> Done {
        aware();
        input::hover(at)
    }

    fn drag(&self, from: Point, to: Point) -> Done {
        aware();
        input::drag(from, to)
    }

    fn scroll(&self, at: Point, right: i32, down: i32) -> Done {
        aware();
        input::scroll(at, right, down)
    }

    fn write(&self, text: &str) -> Done {
        input::write(text)
    }

    fn key(&self, chord: &Chord) -> Done {
        input::key(chord)
    }

    fn handle(&self, id: isize, handling: Handling) -> Done {
        frames::handle(id, handling)
    }

    fn open(&self, what: &str) -> Done<String> {
        apps::open(what)
    }

    fn give_way(&self) {
        aware();
        frames::give_way();
    }

    fn watch(&self, watching: bool) {
        hands::watch(watching);
    }

    fn hands(&self) -> Hands {
        hands::hands()
    }

    fn stopped(&self) -> bool {
        hands::stopped()
    }
}
