//! Keeps what is drawn on what it is about: a circle goes with the page that
//! scrolls and the window that is moved, and leaves once what it shows can't be
//! seen any more. On something else, it would say what isn't so.
//!
//! It is found again by what it looks like: the rows of pixels that aren't of
//! one color are looked for above and below, then its columns beside. One that
//! changed where it is, or that a page put elsewhere, is known by its name.
//! It is looked after only while something is drawn, by a thread that ends with
//! the last drawing.

use crate::{
    machine::{Area, Element, Frame, Machine, Pixels, Point},
    marks::{Mark, Shape},
};
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

/// Between two looks while nothing moves.
const RESTS: Duration = Duration::from_millis(150);
/// The same while something does, and how long it is thought to.
const GOES: Duration = Duration::from_millis(8);
const GOING: Duration = Duration::from_millis(600);
/// How long what it shows may be out of sight before it leaves: a page is
/// drawn in several times.
const LOST: Duration = Duration::from_millis(300);
/// A row is known by parts of this many pixels.
const BAND: usize = 24;
/// A part of a row that is found more often than this tells nothing.
const OFTEN: usize = 3;
/// The least parts that tell where something is.
const LEAST: usize = 12;
/// It is known with this much around it, and more where that is bare: one
/// button is like another, and not what is beside it.
const AROUND: [i32; 3] = [48, 96, 160];
/// What of it is its own: a line is drawn around it.
const EDGE: i32 = 4;
/// The most looked at of something large, in its middle.
const LARGE: (i32, i32) = (900, 700);
/// The share of it that has to be there for it to be the same, to have only
/// changed a little, and to be found elsewhere; and the share with what is
/// around it.
const SAME: f32 = 0.85;
const LIKE: f32 = 0.4;
const FOUND: f32 = 0.5;
const WHOLE: f32 = 0.35;
/// The share of what is around it that says it didn't go, whatever it looks
/// like itself: a film, a button under the pointer.
const HERE: f32 = 0.6;

type Tell = Box<dyn Fn(Vec<Mark>) + Send + Sync>;

/// What is drawn over the screen now.
pub struct Drawings {
    shared: Arc<Shared>,
}

struct Shared {
    machine: Arc<dyn Machine>,
    /// Told of all of them each time one comes, goes or moves.
    tell: Tell,
    kept: Mutex<Kept>,
    changed: Condvar,
}

#[derive(Default)]
struct Kept {
    drawn: Vec<Drawn>,
    /// The thread that looks after them runs.
    runs: bool,
}

impl Kept {
    fn marks(&self) -> Vec<Mark> {
        self.drawn.iter().map(|drawn| drawn.mark.clone()).collect()
    }
}

#[derive(Clone)]
struct Drawn {
    mark: Mark,
    /// What it is about, by its name.
    about: Option<Element>,
    /// `None` for a note about nothing, and until it was looked at.
    subject: Option<Arc<Subject>>,
    place: Place,
}

/// Where what it is about is now.
#[derive(Clone, Default)]
struct Place {
    /// How far it went in its window.
    gone: Point,
    /// The window then, and what was seen there.
    window: Option<Area>,
    seen: Option<Arc<Pixels>>,
    /// It was seen again as it was drawn, once at least.
    known: bool,
    lost: Option<Instant>,
}

/// What a drawing is about, as it was when it was drawn.
struct Subject {
    shape: Shape,
    window: Option<(isize, Area)>,
    /// The screen it is on.
    screen: Area,
    looks: Option<Cloth>,
}

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Drawings {
    pub fn new(machine: Arc<dyn Machine>, tell: impl Fn(Vec<Mark>) + Send + Sync + 'static) -> Self {
        Self {
            shared: Arc::new(Shared {
                machine,
                tell: Box::new(tell),
                kept: Mutex::default(),
                changed: Condvar::new(),
            }),
        }
    }

    /// Draws `mark`, about the element `about` when it is of one. What it is
    /// about is looked at before this returns: the next step may scroll it.
    pub fn draw(&self, mark: Mark, about: Option<Element>) {
        let (id, shape) = (mark.id, mark.shape.clone());
        let about = about.filter(|about| !about.name.trim().is_empty());
        let mut kept = lock(&self.shared.kept);
        kept.drawn.push(Drawn { mark, about, subject: None, place: Place::default() });
        (self.shared.tell)(kept.marks());
        drop(kept);
        // Without one, it stays where it is drawn.
        let Some(subject) = self.shared.subject(&shape, &self.shared.machine.frames()) else { return };
        let mut kept = lock(&self.shared.kept);
        let Some(drawn) = kept.drawn.iter_mut().find(|drawn| drawn.mark.id == id) else { return };
        drawn.place.window = subject.window.map(|(_, area)| area);
        drawn.subject = Some(Arc::new(subject));
        if kept.runs {
            return;
        }
        let shared = self.shared.clone();
        let started = std::thread::Builder::new().name("drawings".into()).spawn(move || shared.follow());
        match started {
            Ok(_) => kept.runs = true,
            Err(error) => log::warn!("screen: drawings aren't followed: {error}"),
        }
    }

    /// Where what `id` is about is now, while it can be seen.
    pub fn area(&self, id: u64) -> Option<Area> {
        let kept = lock(&self.shared.kept);
        kept.drawn.iter().find(|drawn| drawn.mark.id == id).and_then(|drawn| place_of(&drawn.mark.shape))
    }

    pub fn remove(&self, id: u64) {
        let mut kept = lock(&self.shared.kept);
        kept.drawn.retain(|drawn| drawn.mark.id != id);
        (self.shared.tell)(kept.marks());
        self.shared.changed.notify_all();
    }

    pub fn clear(&self) {
        let mut kept = lock(&self.shared.kept);
        if !kept.drawn.is_empty() {
            kept.drawn.clear();
            (self.shared.tell)(Vec::new());
            self.shared.changed.notify_all();
        }
    }
}

impl Drop for Drawings {
    fn drop(&mut self) {
        lock(&self.shared.kept).drawn.clear();
        self.shared.changed.notify_all();
    }
}

impl Shared {
    /// Looks after the drawings, for as long as there are some.
    fn follow(&self) {
        let mut moved: Option<Instant> = None;
        loop {
            let drawn: Vec<Drawn> = {
                let mut kept = lock(&self.kept);
                let known = kept.drawn.iter().filter(|drawn| drawn.subject.is_some());
                let known = known.cloned().collect();
                kept.runs = !Vec::is_empty(&known);
                known
            };
            if drawn.is_empty() {
                return;
            }
            let frames = self.machine.frames();
            for mut one in drawn {
                let before = one.mark.shape.clone();
                let stays = self.looks_after(&mut one, &frames);
                let goes = one.mark.shape != before;
                if goes || one.place.lost.is_some() {
                    moved = Some(Instant::now());
                }
                let mut kept = lock(&self.kept);
                // It may have been put away meanwhile.
                let Some(at) = kept.drawn.iter().position(|known| known.mark.id == one.mark.id) else {
                    continue;
                };
                if stays {
                    kept.drawn[at] = one;
                } else {
                    kept.drawn.remove(at);
                }
                if goes || !stays {
                    (self.tell)(kept.marks());
                }
            }
            let wait = if moved.is_some_and(|moved| moved.elapsed() < GOING) { GOES } else { RESTS };
            let kept = lock(&self.kept);
            drop(self.changed.wait_timeout(kept, wait));
        }
    }

    /// Finds what `one` is about, and puts it there. Whether it can be seen.
    fn looks_after(&self, one: &mut Drawn, frames: &[Frame]) -> bool {
        let Some(subject) = one.subject.clone() else { return true };
        let (mut to, mut window) = (Point::default(), None);
        if let Some((id, was)) = subject.window {
            let Some(frame) = frames.iter().find(|frame| frame.id == id && !frame.minimised) else {
                return false;
            };
            to = Point { x: frame.area.x - was.x, y: frame.area.y - was.y };
            window = Some(frame.area);
        }
        let there = self.is_there(one, &subject, to, window);
        one.place.window = window;
        let gone = one.place.gone;
        one.mark.shape = moved(&subject.shape, Point { x: to.x + gone.x, y: to.y + gone.y });
        if there {
            one.place.lost = None;
            return true;
        }
        let lost = *one.place.lost.get_or_insert_with(Instant::now);
        if lost.elapsed() < LOST {
            return true;
        }
        // It is another to look at, or was put elsewhere.
        if self.by_name(one, &subject, frames) {
            return true;
        }
        if one.place.known {
            return false;
        }
        // It never looks the same twice, as a film: it goes with its window.
        let Subject { shape, window, screen, .. } = &*subject;
        one.subject =
            Some(Arc::new(Subject { shape: shape.clone(), window: *window, screen: *screen, looks: None }));
        one.place.lost = None;
        true
    }

    /// Whether it is where it was, or a little further, in its window that went
    /// this far `to`.
    fn is_there(&self, one: &mut Drawn, subject: &Subject, to: Point, window: Option<Area>) -> bool {
        // Nothing of it tells: it goes with its window.
        let Some(looks) = &subject.looks else { return true };
        let gone = one.place.gone;
        let expected = by(looks.area, Point { x: to.x + gone.x, y: to.y + gone.y });
        let Ok(now) = self.machine.glimpse(expected) else { return false };
        let now = Arc::new(now);
        if window == one.place.window && one.place.seen.as_ref() == Some(&now) && one.place.lost.is_none() {
            return true;
        }
        let keeps = |one: &mut Drawn, found: Point| {
            one.place.known = true;
            one.place.gone = found;
            // What is seen there is only known when it didn't move.
            one.place.seen = (found == gone).then(|| now.clone());
            true
        };
        let within = window.unwrap_or(subject.screen).within(subject.screen);
        let Some(within) = within else { return false };
        // The drawing itself is over it: what is under is only looked at when
        // that isn't enough, which a highlight never lets be.
        let mut share = looks.share(&now);
        if share.is_same() {
            return keeps(one, gone);
        }
        if !matches!(subject.shape, Shape::Highlight(_)) {
            let glimpse = |area: Area| self.machine.glimpse(area).ok();
            if let Some(found) = looks.find(gone, to, within, share, &glimpse) {
                return keeps(one, found);
            }
        }
        if share.around >= HERE {
            return keeps(one, gone);
        }
        let Ok(under) = self.machine.pixels(expected) else { return false };
        share = looks.share(&under);
        if share.is_same() {
            return keeps(one, gone);
        }
        let pixels = |area: Area| self.machine.pixels(area).ok();
        if let Some(found) = looks.find(gone, to, within, share, &pixels) {
            return keeps(one, found);
        }
        // It changed where it is.
        (share.own >= LIKE && share.whole >= WHOLE || share.around >= HERE) && keeps(one, gone)
    }

    /// Finds what `one` is about by its name, and puts it there.
    fn by_name(&self, one: &mut Drawn, subject: &Subject, frames: &[Frame]) -> bool {
        let (Some(about), Some((id, _))) = (&one.about, subject.window) else { return false };
        let Some(frame) = frames.iter().find(|frame| frame.id == id) else { return false };
        let is = |other: &Element| other.role == about.role && other.name == about.name;
        let found: Vec<Element> =
            self.machine.elements(id, frame.area).into_iter().filter(is).collect();
        // One among several of the same name may be another, but where it was.
        let here = place_of(&one.mark.shape);
        let found = match found.as_slice() {
            [found] => found,
            found => match found.iter().find(|found| Some(found.area) == here) {
                Some(found) => found,
                None => return false,
            },
        };
        // Under another window, it can't be seen.
        if !self.machine.element_at(found.area.middle()).is_some_and(|there| is(&there)) {
            return false;
        }
        let shape = match &one.mark.shape {
            Shape::Circle(_) => Shape::Circle(found.area),
            Shape::Box(_) => Shape::Box(found.area),
            Shape::Highlight(_) => Shape::Highlight(found.area),
            Shape::Arrow(_) => Shape::Arrow(found.area),
            Shape::Note(_) => Shape::Note(Some(found.area)),
            // It isn't of a thing.
            Shape::Path(_) => return false,
        };
        let Some(subject) = self.subject(&shape, frames) else { return false };
        let known = one.place.known;
        one.place = Place { window: Some(frame.area), known, ..Place::default() };
        one.subject = Some(Arc::new(subject));
        one.mark.shape = shape;
        true
    }

    /// What `shape` is about, as it is now.
    fn subject(&self, shape: &Shape, frames: &[Frame]) -> Option<Subject> {
        let place = place_of(shape)?;
        let middle = place.middle();
        let screen = self.machine.displays().into_iter().map(|one| one.area).find(|area| area.has(middle))?;
        let window = frames
            .iter()
            .find(|frame| !frame.minimised && frame.area.has(middle))
            .map(|frame| (frame.id, frame.area));
        let within = window.map_or(Some(screen), |(_, area)| area.within(screen))?;
        let own = dilated(at_most(place), EDGE);
        let looks = AROUND.iter().find_map(|more| {
            let area = dilated(own, *more).within(within)?;
            let cloth = Cloth::of(area, own, &self.machine.pixels(area).ok()?);
            (cloth.down.len() >= LEAST).then_some(cloth)
        });
        Some(Subject { shape: shape.clone(), window, screen, looks })
    }
}

/// What something looks like, by the parts of its rows and of its columns that
/// aren't of one color.
struct Cloth {
    area: Area,
    down: Vec<Thread>,
    across: Vec<Thread>,
}

/// A part of a row, or of a column.
#[derive(Clone, Copy)]
struct Thread {
    band: usize,
    at: i32,
    seal: u64,
    /// It is of the thing itself, and not of what is around.
    own: bool,
}

/// How much of something is there: of itself, of what is around it, and of
/// both.
#[derive(Clone, Copy, Debug)]
struct Share {
    own: f32,
    around: f32,
    whole: f32,
}

impl Share {
    fn is_same(self) -> bool {
        self.own >= SAME && self.whole >= WHOLE
    }
}

impl Cloth {
    /// What `own` looks like, with what is around it in `area`.
    fn of(area: Area, own: Area, pixels: &Pixels) -> Self {
        let telling = |turned: bool| {
            let mut all = threads(pixels, turned);
            let mut times: HashMap<(usize, u64), usize> = HashMap::new();
            for one in &all {
                *times.entry((one.band, one.seal)).or_default() += 1;
            }
            all.retain(|one| times[&(one.band, one.seal)] <= OFTEN);
            let side = BAND as i32;
            for one in &mut all {
                let (band, at) = (one.band as i32 * side, one.at);
                let part = if turned {
                    Area { x: area.x + at, y: area.y + band, width: 1, height: side }
                } else {
                    Area { x: area.x + band, y: area.y + at, width: side, height: 1 }
                };
                one.own = part.within(own).is_some();
            }
            // One that is bare is known by what is around it.
            if all.iter().filter(|one| one.own).count() < LEAST {
                all.iter_mut().for_each(|one| one.own = true);
            }
            all
        };
        Self { area, down: telling(false), across: telling(true) }
    }

    /// How much of it is in `pixels`, taken where it is thought to be.
    fn share(&self, pixels: &Pixels) -> Share {
        let now: HashSet<(usize, i32, u64)> =
            threads(pixels, false).into_iter().map(|one| (one.band, one.at, one.seal)).collect();
        let there = self.down.iter().filter(|one| now.contains(&(one.band, one.at, one.seal)));
        shares(&self.down, there.fold((0, 0), counted))
    }

    /// How far it went in its window, which went this far `to` and is seen
    /// `within`: above or below, else beside. It was `gone` so far, where this
    /// `share` of it still is.
    fn find(
        &self,
        gone: Point,
        to: Point,
        within: Area,
        share: Share,
        take: &dyn Fn(Area) -> Option<Pixels>,
    ) -> Option<Point> {
        let here = by(self.area, Point { x: to.x + gone.x, y: to.y + gone.y });
        let is = |found: &(i32, Share)| {
            found.1.own >= FOUND.max(share.own + 0.15) && found.1.whole >= WHOLE.max(share.whole)
        };
        let strip = Area { y: within.y, height: within.height, ..here };
        let from = here.y - gone.y - strip.y;
        let found = take(strip).and_then(|now| went(&self.down, &threads(&now, false), from, gone.y));
        if let Some((by, _)) = found.filter(is) {
            return Some(Point { y: by, ..gone });
        }
        let strip = Area { x: within.x, width: within.width, ..here };
        let from = here.x - gone.x - strip.x;
        let found = take(strip).and_then(|now| went(&self.across, &threads(&now, true), from, gone.x));
        found.filter(is).map(|(by, _)| Point { x: by, ..gone })
    }
}

fn counted((own, around): (usize, usize), one: &Thread) -> (usize, usize) {
    if one.own { (own + 1, around) } else { (own, around + 1) }
}

/// What the numbers `there` are of all of `threads`.
fn shares(threads: &[Thread], there: (usize, usize)) -> Share {
    let all = threads.iter().fold((0, 0), counted);
    let of = |there: usize, all: usize| there as f32 / all.max(1) as f32;
    Share {
        own: of(there.0, all.0),
        // Too little of it says nothing.
        around: if all.1 < LEAST { 0. } else { of(there.1, all.1) },
        whole: of(there.0 + there.1, all.0 + all.1),
    }
}

/// How far `was`, that began at `from`, is found in `now`, and how much of it.
/// Of two that are the same, the one with the same around it, then the nearest
/// to where it was last, `gone` from there.
fn went(was: &[Thread], now: &[Thread], from: i32, gone: i32) -> Option<(i32, Share)> {
    let mut places: HashMap<(usize, u64), Vec<i32>> = HashMap::new();
    for one in now {
        places.entry((one.band, one.seal)).or_default().push(one.at);
    }
    let mut votes: HashMap<i32, (usize, usize)> = HashMap::new();
    for one in was {
        // One that is everywhere tells nothing, and takes long.
        let found = places.get(&(one.band, one.seal)).filter(|places| places.len() <= 16 * OFTEN);
        for at in found.into_iter().flatten() {
            let vote = votes.entry(at - one.at - from).or_default();
            *vote = counted(*vote, one);
        }
    }
    let (by, count) =
        votes.into_iter().max_by_key(|(by, (own, around))| (*own, *around, -(by - gone).abs()))?;
    Some((by, shares(was, count)))
}

/// The parts of the rows of `pixels`, or of their columns when `turned`, that
/// aren't of one color.
fn threads(pixels: &Pixels, turned: bool) -> Vec<Thread> {
    let (width, height) = (pixels.width as usize, pixels.height as usize);
    let all = pixels.bytes.as_chunks::<4>().0;
    let (long, wide) = if turned { (width, height) } else { (height, width) };
    let mut threads = Vec::new();
    for at in 0..long {
        for (band, from) in (0..wide).step_by(BAND).enumerate() {
            let mut letters = (from..(from + BAND).min(wide)).map(|across| {
                let index = if turned { across * width + at } else { at * width + across };
                // The fourth byte of a pixel says nothing.
                all.get(index).map_or(0, |pixel| u32::from_le_bytes(*pixel) & 0x00ff_ffff)
            });
            let first = letters.next().unwrap_or_default();
            let (mut seal, mut plain) = (u64::from(first), true);
            for pixel in letters {
                plain &= pixel == first;
                seal = (seal.rotate_left(5) ^ u64::from(pixel)).wrapping_mul(0x517c_c1b7_2722_0a95);
            }
            if !plain {
                threads.push(Thread { band, at: at as i32, seal, own: true });
            }
        }
    }
    threads
}

/// Where `shape` is, when it is about a place.
fn place_of(shape: &Shape) -> Option<Area> {
    match shape {
        Shape::Circle(area) | Shape::Box(area) | Shape::Highlight(area) | Shape::Arrow(area) => Some(*area),
        Shape::Note(area) => *area,
        Shape::Path(points) => {
            let (xs, ys) = (points.iter().map(|at| at.x), points.iter().map(|at| at.y));
            let (x, y) = (xs.clone().min()?, ys.clone().min()?);
            Some(Area { x, y, width: xs.max()? - x + 1, height: ys.max()? - y + 1 })
        }
    }
}

/// `shape`, this far.
fn moved(shape: &Shape, far: Point) -> Shape {
    match shape {
        Shape::Circle(area) => Shape::Circle(by(*area, far)),
        Shape::Box(area) => Shape::Box(by(*area, far)),
        Shape::Highlight(area) => Shape::Highlight(by(*area, far)),
        Shape::Arrow(area) => Shape::Arrow(by(*area, far)),
        Shape::Note(area) => Shape::Note(area.map(|area| by(area, far))),
        Shape::Path(points) => {
            Shape::Path(points.iter().map(|at| Point { x: at.x + far.x, y: at.y + far.y }).collect())
        }
    }
}

fn by(area: Area, far: Point) -> Area {
    Area { x: area.x + far.x, y: area.y + far.y, ..area }
}

fn dilated(area: Area, more: i32) -> Area {
    Area {
        x: area.x - more,
        y: area.y - more,
        width: area.width + 2 * more,
        height: area.height + 2 * more,
    }
}

/// The middle of `area`, when it is large.
fn at_most(area: Area) -> Area {
    let (width, height) = (area.width.min(LARGE.0), area.height.min(LARGE.1));
    Area {
        x: area.x + (area.width - width) / 2,
        y: area.y + (area.height - height) / 2,
        width,
        height,
    }
}

#[cfg(test)]
mod tests;
