//! A window that isn't in front, as if it were the whole computer.
//!
//! What is done through it takes neither the user's pointer, nor their
//! keyboard, nor the window they are in: the doer works there while they go
//! on elsewhere, by the same rules as in front.
//!
//! - Every place is counted from the corner of the window: the user may move
//!   it meanwhile.
//! - The user's hands only matter while they are in it. It is then theirs:
//!   what is to be done waits for them to leave, and is looked at again.
//! - What can't be done so is refused with [`NEEDS_FRONT`], and nothing of it
//!   is done. Once the user lets the window come up, it is done as usual, for
//!   as long as the window stays in front.
//!
//! [`NEEDS_FRONT`]: crate::machine::NEEDS_FRONT

use crate::{
    access::{Lets, Need},
    machine::{
        Area, Button, Chord, Display, Done, Element, Frame, Hands, Handling, Key, Machine, Modifier,
        Pixels, Point, Stacked, Trouble,
    },
    picture,
    reading::Word,
};
use std::{
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::{Sender, channel},
    },
    thread::sleep,
    time::{Duration, Instant},
};

/// What was pressed, and what is written after it is for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pressed {
    /// The keyboard may be anywhere in the window.
    #[default]
    Other,
    /// A field, which holds the keyboard from now on.
    Field,
    /// A box that holds a list. It isn't opened: that would be over the
    /// user's windows.
    List,
}

/// What a system can do in one window that isn't in front, and only in it.
/// Its places are those of the desktop.
pub trait Window: Send + Sync {
    /// The windows it is made of, the one over the others first: what it
    /// asks, and itself. None once it is closed.
    fn frames(&self) -> Vec<Frame>;
    /// Its menus and its lists, windows of their own without a title, the one
    /// over the others first.
    fn over(&self) -> Vec<Frame> {
        Vec::new()
    }
    /// The pixels in one of the user's points, where it is.
    fn scale(&self) -> f32;
    /// The picture of one of them, whatever is over it.
    fn picture(&self, frame: &Frame) -> Done<Pixels>;
    /// The words written in `pixels`, which are the picture of `area`.
    fn read(&self, pixels: &Pixels, area: Area, scale: f32) -> Vec<Vec<Word>>;
    fn elements(&self, id: isize, area: Area) -> Vec<Element>;
    fn text(&self, id: isize) -> String;
    fn at(&self, at: Point) -> Option<Element>;
    /// What would have the keyboard, if the window had it.
    fn focused(&self) -> Option<Element>;

    fn press(&self, at: Point, times: u8) -> Done<Pressed>;
    /// Puts `text` in the field that was pressed, in place of what it holds.
    fn set(&self, text: &str) -> Done;
    /// Takes the choice named so, in the list that was pressed.
    fn choose(&self, text: &str) -> Done;
    fn write(&self, text: &str) -> Done;
    fn key(&self, chord: &Chord) -> Done;
    fn scroll(&self, at: Point, right: i32, down: i32) -> Done;
    fn close(&self, id: isize) -> Done;
    /// Puts it back under the other windows when it is minimised: nothing of
    /// it can be seen otherwise.
    fn put_back(&self) -> Done;

    /// Whether the user is in it.
    fn is_in_front(&self) -> bool;
    /// It is a page, that sleeps with the screen, and the screen is off.
    fn sleeps(&self) -> bool {
        false
    }
    /// It is a page, and nothing of it was there when it was last looked at.
    fn is_mute(&self) -> bool {
        false
    }
}

/// How the user's window and the one worked in stand.
#[derive(Debug, Default)]
struct Stands {
    /// The user let it come up, and it is in front since.
    up: bool,
    /// They are in it.
    inside: bool,
    /// When they last were.
    left: Option<Instant>,
    /// How often they were, for what is seen in it to be looked at again.
    presses: u64,
    /// The hands are watched, for whoever works in it.
    watching: bool,
}

/// What was pressed last.
#[derive(Clone, Debug, Default)]
struct Pen {
    on: Pressed,
    /// All that the field holds is to be written over.
    all: bool,
    /// The list has its choice.
    chosen: bool,
    /// Where it was, from the corner of the window, and what it was: it is
    /// pressed again by hand once the window comes up.
    at: Option<(Point, Option<Element>)>,
}

/// The computer, when it is only that window.
pub struct Behind {
    window: Box<dyn Window>,
    /// The whole of it, for when the window comes up.
    computer: Arc<dyn Machine>,
    stands: Mutex<Stands>,
    pen: Mutex<Pen>,
    /// The part last looked at to act on it.
    about: Mutex<Option<Area>>,
}

/// The key held for most shortcuts.
const COMMAND: Modifier = if cfg!(target_os = "macos") {
    Modifier::System
} else {
    Modifier::Control
};
/// Whether a page may be given the keyboard of its own application, for what it
/// takes no other way: keys, lists, and texts with a layout. Not before it is
/// known, on a real screen, that no browser comes to the front for it.
pub static WAKES_PAGES: AtomicBool = AtomicBool::new(false);
/// How many times this very program was asked to bring a window up.
static BROUGHT: AtomicUsize = AtomicUsize::new(0);

/// This program is about to bring a window up: one that is kept behind is let
/// come, as when the user goes to it.
pub(crate) fn brings_up() {
    BROUGHT.fetch_add(1, Ordering::SeqCst);
}

/// Changes each time it does.
pub(crate) fn brought_up() -> usize {
    BROUGHT.load(Ordering::SeqCst)
}

/// Said to the agent, which has to tell the user.
pub const SCREEN_OFF: &str =
    "the screen is off, and a page only shows with the screen on: tell the user so, and stop there";
/// The same, of a page that was covered since it opened.
const UNSEEN: &str = r#"nothing is told of what is in the page: it may be empty, or its window may have to be seen once, which /front "its title" asks the user for"#;
/// How long the screen is kept on after a page was last looked at: the agent
/// thinks between two looks, and a question may wait for long.
const LIT: Duration = Duration::from_secs(120);

/// Keeps the screen on while something goes on in a page.
#[derive(Default)]
pub struct Lamp(Mutex<Option<Sender<()>>>);

impl Lamp {
    /// What `keep` gives lives until this isn't called any more, or this is
    /// dropped.
    pub fn stays<T: 'static>(&self, keep: fn() -> Option<T>) {
        let mut lamp = lock(&self.0);
        if lamp.as_ref().is_some_and(|lamp| lamp.send(()).is_ok()) {
            return;
        }
        let (again, asked) = channel();
        let started = std::thread::Builder::new().name("lit".into()).spawn(move || {
            let Some(_kept) = keep() else { return };
            while asked.recv_timeout(LIT).is_ok() {}
        });
        match started {
            Ok(_) => *lamp = Some(again),
            Err(error) => log::warn!("screen: it isn't kept on: {error}"),
        }
    }
}

/// How long a field takes to have the keyboard once it is pressed by hand.
const TAKES_UP: Duration = Duration::from_millis(90);
/// How long the window is given to come up.
const COMES: Duration = Duration::from_millis(600);
/// How much is shown around what a question is about, in the user's points.
const AROUND: (f32, f32) = (150., 60.);

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(|error| error.into_inner())
}

fn closed() -> Trouble {
    Trouble("the window is closed".into())
}

/// `area`, moved by this much.
fn moved(area: Area, by: Point) -> Area {
    Area {
        x: area.x + by.x,
        y: area.y + by.y,
        ..area
    }
}

/// What holds them all.
fn around(areas: impl IntoIterator<Item = Area>) -> Option<Area> {
    areas.into_iter().reduce(|one, other| {
        let (x, y) = (one.x.min(other.x), one.y.min(other.y));
        Area {
            x,
            y,
            width: (one.x + one.width).max(other.x + other.width) - x,
            height: (one.y + one.height).max(other.y + other.height) - y,
        }
    })
}

/// Lays `over`, that is at `at`, on `under`, that is at `area`.
fn lay(under: &mut Pixels, area: Area, over: &Pixels, at: Area) {
    let own = Area {
        width: over.width as i32,
        height: over.height as i32,
        ..at
    };
    let Some(both) = own.within(area) else { return };
    let wide = both.width as usize * 4;
    for down in 0..both.height {
        let start = |pixels: &Pixels, of: Area| {
            ((both.y + down - of.y) as usize * pixels.width as usize + (both.x - of.x) as usize) * 4
        };
        let (from, to) = (start(over, own), start(under, area));
        let (Some(from), Some(to)) = (over.bytes.get(from..from + wide), under.bytes.get_mut(to..to + wide))
        else {
            return;
        };
        to.copy_from_slice(from);
    }
}

impl Behind {
    pub fn new(window: Box<dyn Window>, computer: Arc<dyn Machine>) -> Self {
        if let Err(why) = window.put_back() {
            log::debug!("screen: a window stays minimised: {why}");
        }
        Self {
            window,
            computer,
            stands: Mutex::default(),
            pen: Mutex::default(),
            about: Mutex::default(),
        }
    }

    /// Where its corner is on the desktop.
    fn corner(&self) -> Option<Point> {
        let own = self.window.frames().pop()?;
        Some(Point {
            x: own.area.x,
            y: own.area.y,
        })
    }

    /// Whether what is done in it is done: a page that sleeps says nothing,
    /// and does nothing.
    fn answers(&self) -> Done {
        if self.window.sleeps() { Err(Trouble(SCREEN_OFF.into())) } else { Ok(()) }
    }

    fn on_desktop(&self, at: Point) -> Done<Point> {
        let corner = self.corner().ok_or_else(closed)?;
        Ok(Point {
            x: at.x + corner.x,
            y: at.y + corner.y,
        })
    }

    fn in_the_window(&self, element: Element) -> Option<Element> {
        let corner = self.corner()?;
        let area = moved(element.area, Point { x: -corner.x, y: -corner.y });
        Some(Element { area, ..element })
    }

    /// Looks where the user is.
    fn look_for_the_user(&self) -> MutexGuard<'_, Stands> {
        let front = self.window.is_in_front();
        let mut stands = lock(&self.stands);
        if stands.up {
            if front {
                return stands;
            }
            // They went elsewhere: it goes on behind.
            stands.up = false;
            stands.presses += self.computer.hands().presses + 1;
            if stands.watching {
                self.computer.watch(false);
            }
        }
        if front && !stands.inside {
            stands.presses += 1;
        }
        if front || stands.inside {
            stands.left = Some(Instant::now());
        }
        stands.inside = front;
        stands
    }

    fn is_up(&self) -> bool {
        self.look_for_the_user().up
    }

    /// What it is made of now, each where it is from its corner, with the
    /// area that holds them.
    fn seen(&self) -> Option<(Vec<Frame>, Area)> {
        let corner = self.corner()?;
        let back = Point { x: -corner.x, y: -corner.y };
        let mut all = self.window.over();
        all.extend(self.window.frames());
        let area = around(all.iter().map(|frame| moved(frame.area, back)))?;
        Some((all, area))
    }

    fn whole(&self) -> Done<(Pixels, Area)> {
        let (mut all, _) = self.seen().ok_or_else(closed)?;
        if all.iter().any(|frame| frame.minimised) {
            self.window.put_back()?;
            all = self.seen().ok_or_else(closed)?.0;
        }
        let area = around(all.iter().map(|frame| frame.area)).ok_or_else(closed)?;
        let mut pixels = Pixels {
            width: area.width.max(1) as u32,
            height: area.height.max(1) as u32,
            bytes: vec![0; area.width.max(1) as usize * area.height.max(1) as usize * 4],
        };
        for frame in all.iter().rev() {
            match self.window.picture(frame) {
                Ok(own) => lay(&mut pixels, area, &own, frame.area),
                Err(why) => log::debug!("screen: a window behind can't be seen: {why}"),
            }
        }
        let corner = all.last().map(|own| own.area).unwrap_or_default();
        Ok((pixels, moved(area, Point { x: -corner.x, y: -corner.y })))
    }

    /// `pixels`, no larger than this, for the user.
    fn fits(pixels: Pixels, wide: u32, high: u32) -> Done<Pixels> {
        let share = (f64::from(wide) / f64::from(pixels.width.max(1)))
            .min(f64::from(high) / f64::from(pixels.height.max(1)))
            .min(1.);
        let size = |side: u32| ((f64::from(side) * share).round() as u32).max(1);
        let mut small =
            picture::smaller(&pixels, size(pixels.width), size(pixels.height))?.unwrap_or(pixels);
        small.bytes.iter_mut().skip(3).step_by(4).for_each(|solid| *solid = 255);
        Ok(small)
    }

    /// The window came up: what was pressed in it from behind only holds the
    /// keyboard once it is pressed by hand.
    fn take_up_the_pen(&self) -> Done {
        let pen = std::mem::take(&mut *lock(&self.pen));
        let Some((at, was)) = pen.at.filter(|_| pen.on != Pressed::Other && !pen.chosen) else {
            return Ok(());
        };
        let there = self.on_desktop(at)?;
        let now = self.window.at(there).map(|now| (now.role, now.name));
        if now != was.map(|was| (was.role, was.name)) {
            return Err(Trouble("something else took its place meanwhile: see what is there now".into()));
        }
        self.computer.press(there, Button::Left, 1, &[])?;
        sleep(TAKES_UP);
        if pen.all {
            self.computer.key(&all())?;
            sleep(TAKES_UP);
        }
        Ok(())
    }
}

/// The keys that choose all that a field holds.
fn all() -> Chord {
    Chord {
        held: vec![COMMAND],
        key: Key::Writes('a'),
    }
}

/// Whether `chord` takes or changes what the user copied.
fn is_of_the_clipboard(chord: &Chord) -> bool {
    let held = |one: Modifier| chord.held == [one];
    match chord.key {
        Key::Writes(letter) => {
            chord.held.contains(&COMMAND) && matches!(letter.to_ascii_lowercase(), 'c' | 'x' | 'v')
        }
        Key::Insert => held(Modifier::Control) || held(Modifier::Shift),
        Key::Delete => held(Modifier::Shift),
        _ => false,
    }
}

impl Machine for Behind {
    /// Nothing is asked from there: to see the screen, the application would
    /// start again in the middle of it. It goes by the words of the window.
    fn lets(&self, need: Need) -> Lets {
        match self.computer.lets(need) {
            Lets::NotYet => Lets::No,
            told => told,
        }
    }

    fn displays(&self) -> Vec<Display> {
        let scale = self.window.scale();
        self.seen().map(|(_, area)| Display { area, scale }).into_iter().collect()
    }

    fn pixels(&self, area: Area) -> Done<Pixels> {
        let (pixels, all) = self.whole()?;
        if area == all {
            return Ok(pixels);
        }
        // What is out of it is black, as is what is out of the screens.
        let mut part = Pixels {
            width: area.width.max(1) as u32,
            height: area.height.max(1) as u32,
            bytes: vec![0; area.width.max(1) as usize * area.height.max(1) as usize * 4],
        };
        lay(&mut part, area, &pixels, all);
        Ok(part)
    }

    /// The user's is elsewhere.
    fn pointer(&self) -> Point {
        Point {
            x: i32::MIN / 2,
            y: i32::MIN / 2,
        }
    }

    fn read(&self, pixels: &Pixels, area: Area, scale: f32) -> Vec<Vec<Word>> {
        self.window.read(pixels, area, scale)
    }

    fn frames(&self) -> Vec<Frame> {
        let mut frames = self.window.frames();
        let Some(own) = frames.last().map(|own| own.area) else {
            return frames;
        };
        for frame in &mut frames {
            frame.area = moved(frame.area, Point { x: -own.x, y: -own.y });
            // Out of the way, it is worked in all the same.
            frame.minimised = false;
        }
        frames
    }

    /// All of it is of the window: what it asks and its lists are private when
    /// it is.
    fn stack(&self) -> Vec<Stacked> {
        let frames = self.frames();
        let (Some(corner), Some(of)) = (self.corner(), frames.last().map(|own| own.id)) else {
            return Vec::new();
        };
        let over = self.window.over().into_iter().map(|frame| Frame {
            area: moved(frame.area, Point { x: -corner.x, y: -corner.y }),
            ..frame
        });
        over.chain(frames)
            .map(|frame| Stacked { of, frame, process: 0, solid: true, previews: false })
            .collect()
    }

    fn elements(&self, id: isize, area: Area) -> Vec<Element> {
        let Some(corner) = self.corner() else {
            return Vec::new();
        };
        let mut elements = self.window.elements(id, moved(area, corner));
        for element in &mut elements {
            element.area = moved(element.area, Point { x: -corner.x, y: -corner.y });
        }
        elements
    }

    fn text(&self, id: isize) -> String {
        self.window.text(id)
    }

    fn element_at(&self, at: Point) -> Option<Element> {
        let there = self.window.at(self.on_desktop(at).ok()?).and_then(|there| self.in_the_window(there));
        *lock(&self.about) = Some(there.as_ref().map_or(
            Area {
                x: at.x,
                y: at.y,
                width: 1,
                height: 1,
            },
            |there| there.area,
        ));
        there
    }

    fn focused(&self) -> Option<Element> {
        let focused = self.window.focused().and_then(|focused| self.in_the_window(focused))?;
        *lock(&self.about) = Some(focused.area);
        Some(focused)
    }

    fn press(&self, at: Point, button: Button, times: u8, held: &[Modifier]) -> Done {
        let there = self.on_desktop(at)?;
        if self.is_up() {
            *lock(&self.pen) = Pen::default();
            return self.computer.press(there, button, times, held);
        }
        // Another button opens a menu, over the user's windows.
        if button != Button::Left || !held.is_empty() {
            return Err(Trouble::needs_front());
        }
        self.answers()?;
        let was = self.window.at(there);
        let on = self.window.press(there, times)?;
        *lock(&self.pen) = Pen {
            on,
            at: Some((at, was)),
            ..Pen::default()
        };
        Ok(())
    }

    fn hover(&self, at: Point) -> Done {
        let there = self.on_desktop(at)?;
        if self.is_up() {
            return self.computer.hover(there);
        }
        Err(Trouble::needs_front())
    }

    fn drag(&self, from: Point, to: Point, goes: &dyn Fn() -> bool) -> Done {
        let (from, to) = (self.on_desktop(from)?, self.on_desktop(to)?);
        if self.is_up() {
            return self.computer.drag(from, to, goes);
        }
        Err(Trouble::needs_front())
    }

    fn scroll(&self, at: Point, right: i32, down: i32, goes: &dyn Fn() -> bool) -> Done {
        let there = self.on_desktop(at)?;
        if self.is_up() {
            return self.computer.scroll(there, right, down, goes);
        }
        self.answers()?;
        // It goes at once: it is asked for each notch before the first.
        let some = |notches: i32| {
            (0..notches.abs()).take_while(|_| goes()).count() as i32 * notches.signum()
        };
        let (down, right) = (some(down), some(right));
        if (right, down) == (0, 0) {
            return Ok(());
        }
        self.window.scroll(there, right, down)
    }

    fn write(&self, text: &str) -> Done {
        if self.is_up() {
            self.take_up_the_pen()?;
            return self.computer.write(text);
        }
        self.answers()?;
        let mut pen = lock(&self.pen);
        if pen.on == Pressed::List && !pen.chosen {
            self.window.choose(text)?;
            pen.chosen = true;
            return Ok(());
        }
        if pen.all {
            self.window.set(text)?;
            pen.all = false;
            return Ok(());
        }
        self.window.write(text)
    }

    fn key(&self, chord: &Chord) -> Done {
        let alone = chord.held.is_empty();
        // The list was never opened: Enter would be for something else.
        if chord.key == Key::Enter && alone && std::mem::take(&mut lock(&self.pen).chosen) {
            return Ok(());
        }
        if self.is_up() {
            self.take_up_the_pen()?;
            return self.computer.key(chord);
        }
        if is_of_the_clipboard(chord) {
            return Err(Trouble(
                "what the user copied is theirs while they work: write the text itself with /type or /set".into(),
            ));
        }
        self.answers()?;
        let mut pen = lock(&self.pen);
        match (pen.on, &chord.key) {
            // It is done once it is known what comes next: nothing is shown
            // as chosen in some of the windows that aren't in front.
            (Pressed::Field, _) if *chord == all() => {
                pen.all = true;
                return Ok(());
            }
            (Pressed::Field, Key::Backspace | Key::Delete) if pen.all && alone => {
                self.window.set("")?;
                pen.all = false;
                return Ok(());
            }
            _ => {}
        }
        if std::mem::take(&mut pen.all) {
            self.window.key(&all())?;
        }
        self.window.key(chord)?;
        if alone && matches!(chord.key, Key::Tab | Key::Enter | Key::Escape) {
            *pen = Pen::default();
        }
        Ok(())
    }

    fn handle(&self, id: isize, handling: Handling) -> Done {
        if self.is_up() {
            return self.computer.handle(id, handling);
        }
        match handling {
            Handling::Front => Err(Trouble::needs_front()),
            Handling::Close => self.window.close(id),
            Handling::Restore => self.window.put_back(),
            Handling::Minimise | Handling::Maximise => {
                Err(Trouble("the user has it as they want it: leave its size".into()))
            }
        }
    }

    fn open(&self, _: &str) -> Done<String> {
        Err(Trouble("only this window can be worked in from here".into()))
    }

    fn give_way(&self) {}

    fn silent(&self) -> Option<Trouble> {
        let mute = || self.window.is_mute().then(|| Trouble(UNSEEN.into()));
        self.answers().err().or_else(mute)
    }

    fn watch(&self, watching: bool) {
        let mut stands = lock(&self.stands);
        // Escape and the rest of what they press is for where they are.
        if stands.up && stands.watching != watching {
            self.computer.watch(watching);
        }
        stands.watching = watching;
    }

    fn hands(&self) -> Hands {
        let stands = self.look_for_the_user();
        if stands.up {
            let hands = self.computer.hands();
            return Hands {
                presses: hands.presses + stands.presses,
                ..hands
            };
        }
        Hands {
            since: stands.left.map(|left| left.elapsed().as_millis() as u64),
            presses: stands.presses,
        }
    }

    fn stopped(&self) -> bool {
        self.is_up() && self.computer.stopped()
    }

    fn small(&self, wide: u32, high: u32) -> Done<Pixels> {
        Self::fits(self.whole()?.0, wide, high)
    }

    fn about(&self, wide: u32, high: u32) -> Done<Pixels> {
        let (pixels, all) = self.whole()?;
        let Some(part) = *lock(&self.about) else {
            return Self::fits(pixels, wide, high);
        };
        // What is beside it tells what it is, in the shape it is shown in.
        let scale = self.window.scale();
        let (across, down) = ((AROUND.0 * scale) as i32, (AROUND.1 * scale) as i32);
        let shape = f64::from(wide.max(1)) / f64::from(high.max(1));
        let (mut width, mut height) = (part.width + 2 * across, part.height + 2 * down);
        width = width.max((f64::from(height) * shape) as i32).min(all.width);
        height = height.max((f64::from(width) / shape) as i32).min(all.height);
        let middle = part.middle();
        let start = |middle: i32, size: i32, from: i32, whole: i32| {
            (middle - size / 2).clamp(from, from + (whole - size).max(0))
        };
        let part = Area {
            x: start(middle.x, width, all.x, all.width),
            y: start(middle.y, height, all.y, all.height),
            width,
            height,
        };
        Self::fits(picture::cut(&pixels, all, part), wide, high)
    }

    fn gives_way(&self) -> bool {
        self.look_for_the_user().inside
    }

    fn comes_up(&self) -> Done {
        let front = self.window.frames().into_iter().next().ok_or_else(closed)?;
        self.computer.handle(front.id, Handling::Front)?;
        let until = Instant::now() + COMES;
        while !self.window.is_in_front() {
            if Instant::now() > until {
                return Err(Trouble("the window stays behind: ask the user to go to it".into()));
            }
            sleep(Duration::from_millis(10));
        }
        let mut stands = lock(&self.stands);
        if !std::mem::replace(&mut stands.up, true) && stands.watching {
            self.computer.watch(true);
        }
        stands.inside = false;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
