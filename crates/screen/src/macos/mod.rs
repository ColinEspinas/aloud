//! What macOS does for the agent.
//!
//! Places are counted in the points of the whole desktop, from the top left
//! of the main screen, as macOS counts them for the pointer: a screen twice
//! as sharp has as many. The application's own windows are never seen or
//! acted in.
//!
//! The user has to let the application see the screen and act in it, in the
//! settings of macOS: see [`crate::access`].

mod apps;
pub mod behind;
mod capture;
mod elements;
mod frames;
mod hands;
mod input;
mod lit;
mod reading;

pub(crate) use hands::OURS;

use crate::{
    access::{self, Lets, Need},
    machine::{
        Area, Button, Chord, Display, Done, Element, Frame, Hands, Handling, Machine, Modifier,
        Pixels, Point, Selected, Stacked,
    },
    reading::Word,
};
use dispatch2::DispatchQueue;
use objc2::{MainThreadMarker, rc::autoreleasepool};
use objc2_core_foundation::{CGPoint, CGRect};
use objc2_core_graphics::CGEvent;
use std::{sync::mpsc::channel, time::Duration};

pub struct Computer;

impl Computer {
    pub fn new() -> Self {
        elements::prepare();
        Self
    }
}

fn place(at: Point) -> CGPoint {
    CGPoint::new(f64::from(at.x), f64::from(at.y))
}

fn point(at: CGPoint) -> Point {
    Point {
        x: at.x.round() as i32,
        y: at.y.round() as i32,
    }
}

fn area(rect: CGRect) -> Area {
    let from = point(rect.origin);
    let to = point(CGPoint::new(
        rect.origin.x + rect.size.width,
        rect.origin.y + rect.size.height,
    ));
    Area {
        x: from.x,
        y: from.y,
        width: to.x - from.x,
        height: to.y - from.y,
    }
}

fn pointer() -> Point {
    CGEvent::new(None).map_or_else(Point::default, |now| point(CGEvent::location(Some(&now))))
}

fn is_ours(process: i32) -> bool {
    process == std::process::id() as i32
}

/// What `wanted` gives on the thread of the windows, where macOS wants some
/// things asked: `None` when it has no time for it.
fn on_main<T: Send + 'static>(
    wanted: impl FnOnce(MainThreadMarker) -> T + Send + 'static,
) -> Option<T> {
    if let Some(main) = MainThreadMarker::new() {
        return Some(wanted(main));
    }
    let (answer, answered) = channel();
    DispatchQueue::main().exec_async(move || {
        if let Some(main) = MainThreadMarker::new() {
            let _ = answer.send(wanted(main));
        }
    });
    answered.recv_timeout(Duration::from_millis(400)).ok()
}

impl Machine for Computer {
    fn lets(&self, need: Need) -> Lets {
        access::lets(need)
    }

    fn will_let(&self, need: Need) -> bool {
        access::will(need)
    }

    fn has_asked(&self, need: Need) {
        access::bring(need);
    }

    fn displays(&self) -> Vec<Display> {
        capture::displays()
    }

    fn pixels(&self, area: Area) -> Done<Pixels> {
        autoreleasepool(|_| capture::pixels(area))
    }

    fn pointer(&self) -> Point {
        pointer()
    }

    fn ours(&self) -> Vec<Area> {
        autoreleasepool(|_| frames::ours())
    }

    fn read(&self, _: &Pixels, area: Area, _: f32) -> Vec<Vec<Word>> {
        autoreleasepool(|_| reading::read(area))
    }

    fn stack(&self) -> Vec<Stacked> {
        frames::stack()
    }

    fn frames(&self) -> Vec<Frame> {
        autoreleasepool(|_| frames::all())
    }

    fn elements(&self, id: isize, area: Area) -> Vec<Element> {
        autoreleasepool(|_| elements::elements(id, area))
    }

    fn text(&self, id: isize) -> String {
        autoreleasepool(|_| elements::text(id))
    }

    fn element_at(&self, at: Point) -> Option<Element> {
        autoreleasepool(|_| elements::at(at))
    }

    fn focused(&self) -> Option<Element> {
        autoreleasepool(|_| elements::focused())
    }

    fn selected(&self, id: isize) -> Option<Selected> {
        autoreleasepool(|_| elements::selected(id))
    }

    fn select(&self, id: isize, text: &str) -> bool {
        autoreleasepool(|_| elements::select(id, text))
    }

    fn press(&self, at: Point, button: Button, times: u8, held: &[Modifier]) -> Done {
        autoreleasepool(|_| input::press(at, button, times, held))
    }

    fn hover(&self, at: Point) -> Done {
        autoreleasepool(|_| input::hover(at))
    }

    fn drag(&self, from: Point, to: Point, goes: &dyn Fn() -> bool) -> Done {
        autoreleasepool(|_| input::drag(from, to, goes))
    }

    fn scroll(&self, at: Point, right: i32, down: i32, goes: &dyn Fn() -> bool) -> Done {
        autoreleasepool(|_| input::scroll(at, right, down, goes))
    }

    fn write(&self, text: &str) -> Done {
        autoreleasepool(|_| input::write(text))
    }

    fn key(&self, chord: &Chord) -> Done {
        autoreleasepool(|_| input::key(chord))
    }

    fn handle(&self, id: isize, handling: Handling) -> Done {
        autoreleasepool(|_| frames::handle(id, handling))
    }

    fn open(&self, what: &str) -> Done<String> {
        autoreleasepool(|_| apps::open(what))
    }

    fn give_way(&self) {
        autoreleasepool(|_| frames::give_way());
    }

    fn runs(&self, program: &str) -> Option<bool> {
        let all = std::process::Command::new("/bin/ps").args(["-axco", "comm"]).output().ok()?;
        let wanted = program.trim().to_lowercase();
        let all = String::from_utf8_lossy(&all.stdout).to_lowercase();
        Some(all.lines().any(|name| name.trim() == wanted))
    }

    fn watch(&self, watching: bool) {
        hands::watch(watching);
    }

    fn hands(&self) -> Hands {
        hands::hands()
    }

    fn clicked(&self) -> (u64, Point) {
        hands::clicked()
    }

    fn stopped(&self) -> bool {
        hands::stopped()
    }
}
