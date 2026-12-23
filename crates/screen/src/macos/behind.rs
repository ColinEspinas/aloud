//! One window of another application, worked in while the user is in theirs.
//!
//! Everything goes through what is there for those who can't see: it is asked
//! of the application itself, and takes neither the front nor the pointer.
//! What it doesn't do is refused: keys sent to an application that isn't in
//! front may be lost, and a list opens over the user's windows.

use super::{
    capture,
    elements::{self, Node},
    frames, lit, reading,
};
use crate::{
    behind::{Lamp, Pressed, Window, brought_up},
    machine::{Area, Chord, Done, Element, Frame, Key, Modifier, Pixels, Point, Trouble},
    reading::Word,
};
use objc2::rc::autoreleasepool;
use objc2_core_graphics::{CGEventSource, CGEventSourceStateID, CGEventType};
use std::{
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread::sleep,
    time::{Duration, Instant},
};

/// How long a field is given to hold what was put in it.
const TAKES: Duration = Duration::from_millis(300);
/// How long after a step the application may still come to the front by itself.
const WATCHED: Duration = Duration::from_millis(2500);
/// How far a notch of a wheel goes, in points.
const NOTCH: f64 = 60.;

/// The field or the list that was pressed.
struct Held(Node);

// SAFETY: macOS lets any thread ask an application about its parts, and this
// one is used by a thread at a time, under its lock.
unsafe impl Send for Held {}

pub struct Only {
    id: isize,
    process: i32,
    held: Mutex<Option<Held>>,
    guard: Arc<Guard>,
    /// There is a page in it.
    page: AtomicBool,
    lamp: Lamp,
}

impl Only {
    /// `None` too for a window in the Dock: it would come out of it over the
    /// user's.
    pub fn new(id: isize) -> Option<Self> {
        autoreleasepool(|_| {
            elements::prepare();
            let (_, window) = frames::node(id)?;
            let process = frames::process_of(id).filter(|process| !super::is_ours(*process))?;
            (!window.is("AXMinimized")).then(|| Self {
                id,
                process,
                held: Mutex::new(None),
                guard: Arc::default(),
                page: AtomicBool::new(false),
                lamp: Lamp::default(),
            })
        })
    }

    /// The windows it is made of, the one over the others first: what it asks
    /// comes out of its frame.
    fn all(&self) -> Vec<(isize, Node)> {
        let Some((_, window)) = frames::node(self.id) else {
            return Vec::new();
        };
        let mut all: Vec<_> = window
            .nodes("AXChildren")
            .into_iter()
            .filter(|part| part.words("AXRole") == "AXSheet")
            .filter_map(|sheet| Some((sheet.window()? as isize, sheet)))
            .collect();
        all.push((self.id, window));
        all
    }

    fn node(&self, id: isize) -> Option<Node> {
        self.all().into_iter().find(|(one, _)| *one == id).map(|(_, node)| node)
    }

    /// Whether `part` is in it: the application has other windows.
    fn has(&self, part: &Node) -> bool {
        let of = part.window().map(|of| of as isize);
        self.all().iter().any(|(id, _)| Some(*id) == of)
    }

    fn there(&self, at: Point) -> Option<(Node, Element)> {
        elements::part(self.process, at).filter(|(part, _)| self.has(part))
    }

    /// Does what changes something: the application is kept from coming to
    /// the front by itself.
    fn act<T>(&self, act: impl FnOnce() -> Done<T>) -> Done<T> {
        autoreleasepool(|_| {
            elements::allowed()?;
            if frames::known(self.id).is_none() {
                return Err(Trouble("the window is closed".into()));
            }
            self.guard.clone().watch(self.process);
            act()
        })
    }

    /// Writes in the field that was pressed, or that has the keyboard there.
    fn put(&self, text: &str, over_all: bool) -> Done {
        let held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        let own = match &*held {
            Some(held) => Some(held.0.clone()),
            None => elements::holding(self.process)
                .filter(|(part, there)| there.role == "field" && self.has(part))
                .map(|(part, _)| part),
        };
        let field = own.ok_or_else(Trouble::needs_front)?;
        // The Enter at the end of a line is a key.
        if text.ends_with('\n') && field.words("AXRole") != "AXTextArea" {
            return Err(Trouble::needs_front());
        }
        if field.knows("AXDOMIdentifier") {
            in_a_page(&field, text, over_all)
        } else if frames::front_process() == Some(self.process) {
            // The user is in another of its windows: the keyboard is theirs.
            Err(Trouble::needs_front())
        } else {
            in_an_application(&field, text, over_all)
        }
    }
}

fn plain(text: &str) -> String {
    text.replace(['\r', '\n'], "")
}

/// Waits for `field` to hold what `is` wants.
fn takes(field: &Node, is: impl Fn(&str) -> bool) -> Done {
    let until = Instant::now() + TAKES;
    loop {
        if is(&plain(&field.words("AXValue"))) {
            return Ok(());
        }
        if Instant::now() > until {
            return Err(Trouble::needs_front());
        }
        sleep(Duration::from_millis(15));
    }
}

/// Whether a field of a page holds more than letters. It would show what is
/// put in it, and the page wouldn't know: a message would go empty.
fn is_rich(field: &Node) -> bool {
    !field.nodes("AXChildren").is_empty()
}

fn in_a_page(field: &Node, text: &str, over_all: bool) -> Done {
    if is_rich(field) {
        return Err(Trouble::needs_front());
    }
    let whole = if over_all { text.to_string() } else { field.words("AXValue") + text };
    if !field.says("AXValue", &whole) {
        return Err(Trouble::needs_front());
    }
    // What is hidden can't be compared.
    if field.words("AXSubrole") != "AXSecureTextField" {
        takes(field, |holds| holds == plain(&whole))?;
    }
    // An empty one looked like any other before.
    if is_rich(field) { Err(Trouble::needs_front()) } else { Ok(()) }
}

/// Writes where the caret is, as the keyboard would: some applications aren't
/// told when what a field holds is changed at once.
fn in_an_application(field: &Node, text: &str, over_all: bool) -> Done {
    field.set("AXFocused", true);
    if over_all && !field.chooses_all() || !field.says("AXSelectedText", text) {
        return Err(Trouble::needs_front());
    }
    if field.words("AXSubrole") == "AXSecureTextField" {
        return Ok(());
    }
    takes(field, |holds| {
        if over_all { holds == plain(text) } else { holds.contains(&plain(text)) }
    })
}

impl Window for Only {
    fn frames(&self) -> Vec<Frame> {
        autoreleasepool(|_| {
            self.all()
                .into_iter()
                .filter_map(|(id, node)| {
                    let minimised = id == self.id && node.is("AXMinimized");
                    Some(Frame { minimised, ..frames::one(id)? })
                })
                .collect()
        })
    }

    fn scale(&self) -> f32 {
        1.
    }

    fn picture(&self, frame: &Frame) -> Done<Pixels> {
        autoreleasepool(|_| capture::of_window(frame.id as u32, frame.area))
    }

    fn read(&self, pixels: &Pixels, area: Area, _: f32) -> Vec<Vec<Word>> {
        autoreleasepool(|_| reading::of(pixels.clone(), area))
    }

    fn elements(&self, id: isize, area: Area) -> Vec<Element> {
        autoreleasepool(|_| {
            let found =
                self.node(id).map(|node| elements::of(self.process, &node, area)).unwrap_or_default();
            // Once it is known for one: it may say nothing while it sleeps.
            if found.iter().any(|part| part.role == "document") {
                self.page.store(true, Ordering::SeqCst);
            }
            if self.page.load(Ordering::SeqCst) {
                self.lamp.stays(lit::keep);
            }
            found
        })
    }

    fn text(&self, id: isize) -> String {
        autoreleasepool(|_| self.node(id).map(|node| elements::written(id, &node)).unwrap_or_default())
    }

    fn at(&self, at: Point) -> Option<Element> {
        autoreleasepool(|_| self.there(at).map(|(_, there)| there))
    }

    fn focused(&self) -> Option<Element> {
        autoreleasepool(|_| {
            let held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
            match &*held {
                Some(held) => elements::is(&held.0),
                None => elements::holding(self.process)
                    .filter(|(part, _)| self.has(part))
                    .map(|(_, there)| there),
            }
        })
    }

    fn press(&self, at: Point, times: u8) -> Done<Pressed> {
        self.act(|| {
            *self.held.lock().unwrap_or_else(PoisonError::into_inner) = None;
            let (part, there) = self.there(at).ok_or_else(Trouble::needs_front)?;
            if !there.enabled {
                return Err(Trouble("it is disabled: do first what enables it".into()));
            }
            let on = match there.role {
                "field" | "number field" => Pressed::Field,
                "list box" => Pressed::List,
                _ => Pressed::Other,
            };
            if on != Pressed::Other {
                *self.held.lock().unwrap_or_else(PoisonError::into_inner) = Some(Held(part));
                return Ok(on);
            }
            // What a menu opens is over the user's windows.
            let opens = matches!(part.words("AXRole").as_str(), "AXMenuBarItem" | "AXMenuButton");
            let pressed = times == 1
                && !opens
                && (matches!(there.role, "row" | "tree item") && part.set("AXSelected", true)
                    || part.presses());
            if pressed { Ok(on) } else { Err(Trouble::needs_front()) }
        })
    }

    fn set(&self, text: &str) -> Done {
        self.act(|| self.put(text, true))
    }

    /// It can only be opened, over the user's windows.
    fn choose(&self, _: &str) -> Done {
        Err(Trouble::needs_front())
    }

    fn write(&self, text: &str) -> Done {
        self.act(|| self.put(text, false))
    }

    fn key(&self, chord: &Chord) -> Done {
        match chord.key {
            Key::Writes(letter) if chord.held.is_empty() => self.write(&letter.to_string()),
            Key::Writes(letter) if chord.held == [Modifier::Shift] => {
                self.write(&letter.to_uppercase().to_string())
            }
            Key::Space if chord.held.is_empty() => {
                self.write(" ")
            }
            _ => Err(Trouble::needs_front()),
        }
    }

    fn scroll(&self, at: Point, right: i32, down: i32) -> Done {
        self.act(|| {
            let mut part = self.there(at).map(|(part, _)| part).or_else(|| self.node(self.id));
            for _ in 0..30 {
                let Some(one) = part else { break };
                if one.words("AXRole") == "AXScrollArea" {
                    let mut rolled = false;
                    for (notches, bar, across) in [
                        (down, "AXVerticalScrollBar", false),
                        (right, "AXHorizontalScrollBar", true),
                    ] {
                        rolled |= notches != 0 && roll(&one, bar, across, notches).unwrap_or(false);
                    }
                    if rolled {
                        return Ok(());
                    }
                }
                part = one.nodes("AXParent").into_iter().next();
            }
            // Those of a page don't say how far they are.
            Err(Trouble::needs_front())
        })
    }

    fn close(&self, id: isize) -> Done {
        self.act(|| {
            let cross = self.node(id).and_then(|node| node.nodes("AXCloseButton").into_iter().next());
            if cross.is_some_and(|cross| cross.presses()) {
                Ok(())
            } else {
                Err(Trouble("that window doesn't let it be done".into()))
            }
        })
    }

    fn put_back(&self) -> Done {
        let away = autoreleasepool(|_| {
            frames::node(self.id).is_some_and(|(_, window)| window.is("AXMinimized"))
        });
        if away {
            return Err(Trouble("the user put the window in the Dock: ask them to take it out".into()));
        }
        Ok(())
    }

    fn is_in_front(&self) -> bool {
        autoreleasepool(|_| {
            frames::front_process() == Some(self.process)
                && !self.guard.came.load(Ordering::SeqCst)
                && frames::first_of(self.process)
                    .is_some_and(|first| first == self.id || self.node(first).is_some())
        })
    }

    fn sleeps(&self) -> bool {
        self.page.load(Ordering::SeqCst) && !lit::is_lit()
    }
}

/// Moves the bar `name` of what scrolls by as much as notches of a wheel do.
fn roll(scrolls: &Node, name: &str, across: bool, notches: i32) -> Option<bool> {
    let bar = scrolls.nodes(name).into_iter().next()?;
    let (seen, whole) = (scrolls.area()?, scrolls.nodes("AXContents").first()?.area()?);
    let hidden = if across { whole.width - seen.width } else { whole.height - seen.height };
    if hidden <= 0 {
        return None;
    }
    let to = bar.number("AXValue")? + f64::from(notches) * NOTCH / f64::from(hidden);
    Some(bar.measures("AXValue", to.clamp(0., 1.)))
}

/// Keeps an application from coming to the front by itself, for a while after
/// something was done in it.
#[derive(Default)]
struct Guard {
    /// Counts the steps: each is watched for as long.
    steps: AtomicU64,
    watching: AtomicBool,
    /// It is in front, and the user didn't go to it.
    came: AtomicBool,
}

/// Whether the user just pressed a button, or a key that is held, as those that
/// go from an application to another.
fn goes_elsewhere() -> bool {
    [CGEventType::LeftMouseDown, CGEventType::FlagsChanged].into_iter().any(|kind| {
        let state = CGEventSourceStateID::HIDSystemState;
        CGEventSource::seconds_since_last_event_type(state, kind) < 1.2
    })
}

impl Guard {
    fn watch(self: Arc<Self>, process: i32) {
        self.steps.fetch_add(1, Ordering::SeqCst);
        if self.watching.swap(true, Ordering::SeqCst) {
            return;
        }
        let watched = self.clone();
        let users = frames::front_process();
        let started = std::thread::Builder::new().name("behind".into()).spawn(move || {
            autoreleasepool(|_| watched.keeps(process, users));
            watched.came.store(false, Ordering::SeqCst);
            watched.watching.store(false, Ordering::SeqCst);
        });
        if let Err(error) = started {
            log::warn!("screen: a window behind isn't watched: {error}");
            self.watching.store(false, Ordering::SeqCst);
        }
    }

    fn keeps(&self, process: i32, mut users: Option<i32>) {
        let (mut step, mut since) = (self.steps.load(Ordering::SeqCst), Instant::now());
        let (mut brought, mut lets) = (brought_up(), None);
        while since.elapsed() < WATCHED {
            sleep(Duration::from_millis(20));
            let now = self.steps.load(Ordering::SeqCst);
            if now != step {
                (step, since) = (now, Instant::now());
            }
            if std::mem::replace(&mut brought, brought_up()) != brought {
                lets = Some(Instant::now());
            }
            let front = frames::front_process();
            if front == users || front.is_none() {
                self.came.store(false, Ordering::SeqCst);
                continue;
            }
            let by_hand = goes_elsewhere()
                || lets.is_some_and(|when: Instant| when.elapsed() < Duration::from_millis(1200));
            match users {
                Some(theirs) if front == Some(process) && !by_hand => {
                    // Until it is back: the user isn't in it.
                    if !self.came.swap(true, Ordering::SeqCst) {
                        log::info!("screen: a window behind came to the front, and is sent back");
                    }
                    frames::bring(theirs, None);
                }
                _ => {
                    users = front;
                    self.came.store(false, Ordering::SeqCst);
                }
            }
        }
    }
}
