//! Does the steps the agent writes, one after the other, and tells what
//! came of them.
//!
//! - The user's hands come first: while they move the pointer or type,
//!   nothing is done, and once they pressed something the rest of the steps
//!   is dropped, as the screen isn't the one they were written for.
//! - A step that fails, or that the user refuses, takes those written after
//!   it with it.
//! - What was asked for next never waits for what was asked before: each
//!   step is of a round, and those of a round that was stopped are let go.
//! - What the user says meanwhile doesn't drop the steps: those left are set
//!   aside, and told with those that were done, for the agent to go on with
//!   them or to write others.

use crate::{
    dragging,
    given::{Given, Looked, News, Print},
    machine::{Area, Button, Chord, Done, Element, Handling, Key, Machine, Modifier, Point, Trouble},
    marks::{Color, Mark, Shape},
    picture::{self, Sharpness, Sight},
    leave::{Leave, Request},
    risk::{self, Question},
    script::{Drawn, Look, Step, Target, Way},
    view::{Looker, View, Wanted, harmless},
};
use std::{
    fmt::Write as _,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    time::{Duration, Instant},
};

/// What is being done, for the user to be told of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Doing {
    /// What is pressed, when it has a name.
    Pressing(String),
    Writing,
    Keys,
    Scrolling,
    Opening(String),
    Looking,
    Moving,
    Showing,
    Waiting,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Happened {
    /// The answer to [`Doer::look`].
    Seen(Box<Done<View>>),
    Doing(Doing),
    /// The agent's own pointer goes there, in this long, onto what has this
    /// area when it is known.
    Pointer(Point, Duration, Option<Area>),
    /// It presses where it is.
    Pressed,
    /// What is drawn over the screen now.
    Marks(Vec<Mark>),
    /// The user has the pointer or the keyboard: it waits for them, or no
    /// longer.
    Yielding(bool),
    /// Waits for [`Doer::answer`].
    Asks(Question),
    /// The answer to [`Doer::finish`].
    Finished(Box<Outcome>),
    /// The user pressed Escape twice.
    Stopped,
}

/// What came of the steps of a message.
#[derive(Clone, Debug, PartialEq)]
pub struct Outcome {
    /// What to tell the agent for it to go on, with what it sees now.
    /// `None` when there is nothing more to do.
    pub next: Option<(String, View)>,
    /// It goes round in circles, and is stopped.
    pub lost: bool,
}

/// How fast the agent's pointer goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pace {
    /// Slow enough to follow every step.
    Calm,
    #[default]
    Usual,
    Fast,
}

/// From here on, a place is as far as any other.
const FAR: f64 = 1600.;

impl Pace {
    /// How long it takes to go from one place to the other: a little longer
    /// when it is far, for the user to follow it.
    fn glide(self, from: Point, to: Point) -> Duration {
        let (near, more) = match self {
            Self::Calm => (400., 240.),
            Self::Usual => (120., 130.),
            Self::Fast => (50., 40.),
        };
        let far = f64::from(to.x - from.x).hypot(f64::from(to.y - from.y));
        Duration::from_secs_f64((near + more * (far / FAR).min(1.).sqrt()) / 1000.)
    }
}

/// How it goes about it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Manners {
    pub pace: Pace,
    /// The user is asked before what can't be undone.
    pub asks: bool,
    pub sharpness: Sharpness,
    /// The agent can be given pictures.
    pub pictures: bool,
}

impl Default for Manners {
    fn default() -> Self {
        Self {
            pace: Pace::default(),
            asks: true,
            sharpness: Sharpness::USUAL,
            pictures: true,
        }
    }
}

enum Order {
    Look,
    Step(u64, Step),
    Finish(u64),
    /// Another thing is asked: the count of the rounds starts again.
    Begin(Request),
    /// Something was said in the middle of what was asked.
    Join(Request),
    Manners(Manners),
    Clear,
    Remove(u64),
    /// Nothing more is done for now.
    Rest,
    /// The agent was given what was looked at then.
    Given(Instant),
    /// It remembers none of what it was given.
    Forgotten,
}

#[derive(Default)]
struct Shared {
    /// The round under way: what is of another is let go.
    round: AtomicU64,
    /// The user speaks.
    held: AtomicBool,
    /// They said something the agent is to be told before anything else is
    /// done.
    aside: AtomicBool,
    answer: Mutex<Option<bool>>,
}

/// The one that does the steps, on a thread of its own.
pub struct Doer {
    orders: Sender<Order>,
    shared: Arc<Shared>,
}

impl Doer {
    pub fn start(
        machine: Arc<dyn Machine>,
        happened: impl Fn(Happened) + Send + 'static,
    ) -> std::io::Result<Self> {
        let (orders, given) = channel();
        let shared = Arc::new(Shared::default());
        let working = shared.clone();
        std::thread::Builder::new()
            .name("screen".into())
            .spawn(move || {
                Working {
                    machine,
                    happened: Box::new(happened),
                    shared: working,
                    manners: Manners::default(),
                    looker: Looker::default(),
                    view: None,
                    looked: None,
                    given: Given::default(),
                    sample: Vec::new(),
                    marks: Vec::new(),
                    drawn: 0,
                    pointer: None,
                    batch: Batch::default(),
                    left: Vec::new(),
                    rounds: 0,
                    before: Vec::new(),
                    same: 0,
                    wrote: false,
                    leave: Leave::default(),
                    agreed: None,
                    pressed: None,
                    watching: false,
                    yielding: false,
                }
                .run(&given);
            })?;
        Ok(Self { orders, shared })
    }

    fn give(&self, order: Order) {
        let _ = self.orders.send(order);
    }

    fn round(&self) -> u64 {
        self.shared.round.load(Ordering::SeqCst)
    }

    pub fn manners(&self, manners: Manners) {
        self.give(Order::Manners(manners));
    }

    /// The user asked for something: what follows is for it, and isn't
    /// asked about when it is what they said.
    pub fn begin(&self, request: Request) {
        self.takes_up();
        self.give(Order::Begin(request));
    }

    /// The user said this in the middle of what they asked: it is known to
    /// be theirs, and what was set aside may still be done.
    pub fn join(&self, request: Request) {
        self.give(Order::Join(request));
    }

    /// Looks at the screen: [`Happened::Seen`].
    pub fn look(&self) {
        self.give(Order::Look);
    }

    pub fn step(&self, step: Step) {
        self.give(Order::Step(self.round(), step));
    }

    /// The agent wrote all its steps: [`Happened::Finished`] once they are
    /// done, unless they are stopped.
    pub fn finish(&self) {
        self.give(Order::Finish(self.round()));
    }

    /// Drops what is left to do, at once.
    pub fn stop(&self) {
        self.shared.round.fetch_add(1, Ordering::SeqCst);
        self.takes_up();
        self.hold(false);
    }

    /// Does none of the steps left, but the one under way, and keeps them:
    /// what comes of [`Doer::finish`] tells which.
    pub fn set_aside(&self) {
        self.shared.aside.store(true, Ordering::SeqCst);
        self.hold(false);
    }

    /// The agent knows what steps were set aside for: those it writes from
    /// now on are done.
    pub fn takes_up(&self) {
        self.shared.aside.store(false, Ordering::SeqCst);
    }

    /// Nothing is done for as long as the user speaks.
    pub fn hold(&self, held: bool) {
        self.shared.held.store(held, Ordering::SeqCst);
    }

    pub fn answer(&self, yes: bool) {
        *self
            .shared
            .answer
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = Some(yes);
    }

    /// Takes everything drawn off the screen.
    pub fn clear(&self) {
        self.give(Order::Clear);
    }

    pub fn remove(&self, mark: u64) {
        self.give(Order::Remove(mark));
    }

    pub fn rest(&self) {
        self.give(Order::Rest);
    }

    /// The agent was given `view`: of the next, it is told what changed.
    pub fn given(&self, view: &View) {
        self.give(Order::Given(view.taken));
    }

    /// The agent remembers no screen: it is given all of the next.
    pub fn forgotten(&self) {
        self.give(Order::Forgotten);
    }
}

/// Why a step isn't done.
enum Not {
    /// It was stopped, with all of its round.
    Stopped,
    /// It waits for the agent to know what the user said. With what is left
    /// of it, when a part was done.
    Aside(Option<Step>),
    Failed(Trouble),
}

impl From<Trouble> for Not {
    fn from(trouble: Trouble) -> Self {
        Self::Failed(trouble)
    }
}

fn failed<T>(why: impl Into<String>) -> Result<T, Not> {
    Err(Not::Failed(Trouble(why.into())))
}

/// The steps of a message.
#[derive(Debug, Default)]
struct Batch {
    /// Those done, as they are told.
    steps: Vec<String>,
    /// The one that failed, and why.
    failed: Option<(String, String)>,
    skipped: Vec<String>,
    /// Those set aside.
    left: Vec<Step>,
    acted: bool,
    opened: bool,
    look: Option<Look>,
    read: bool,
    done: bool,
    /// How often the user had pressed something when it began.
    presses: Option<u64>,
}

struct Working {
    machine: Arc<dyn Machine>,
    happened: Box<dyn Fn(Happened) + Send>,
    shared: Arc<Shared>,
    manners: Manners,
    looker: Looker,
    /// What the agent last saw.
    view: Option<View>,
    /// What it remembers if it is given that, and what it does until then.
    looked: Option<Looked>,
    given: Given,
    /// A few of the pixels of what it last saw, to tell a change.
    sample: Vec<u8>,
    marks: Vec<Mark>,
    /// How many were drawn.
    drawn: u64,
    /// Where the agent's own pointer went last.
    pointer: Option<Point>,
    batch: Batch,
    /// The steps set aside in the message before.
    left: Vec<Step>,
    /// How many messages were for what the user asked.
    rounds: usize,
    /// The steps of the message before, and how often they changed nothing.
    before: Vec<String>,
    same: usize,
    /// It wrote something, that a button may send.
    wrote: bool,
    /// What the user asked for themselves.
    leave: Leave,
    /// What they last said yes to, in the agent's words, for one step.
    agreed: Option<String>,
    /// When it last pressed something: an application is given the time to
    /// act on it before the next step.
    pressed: Option<Instant>,
    watching: bool,
    yielding: bool,
}

/// The user's hands are away once they have been still for this long, in
/// milliseconds.
const AWAY: u64 = 650;
const SLICE: Duration = Duration::from_millis(15);
/// The most messages for one thing the user asked.
const MOST_ROUNDS: usize = 40;
/// How long an application takes to act on what was pressed.
const PRESSES: Duration = Duration::from_millis(80);
/// How long an application takes to show what a step changed, at most.
const SETTLES: Duration = Duration::from_millis(900);
const OPENS: Duration = Duration::from_millis(4000);
/// One pixel in this many, each way, tells a change.
const SPARSE: usize = 8;
/// The share of them that differ in two pictures of the same thing: a caret
/// that blinks, a clock.
const STILL: f32 = 0.0006;

/// The key held for most shortcuts.
const COMMAND: Modifier = if cfg!(target_os = "macos") {
    Modifier::System
} else {
    Modifier::Control
};

impl Working {
    fn run(&mut self, orders: &Receiver<Order>) {
        loop {
            // Looked at often only while it works, for Escape.
            let wait = if self.watching {
                Duration::from_millis(80)
            } else {
                Duration::from_secs(3600)
            };
            let order = match orders.recv_timeout(wait) {
                Ok(order) => order,
                Err(RecvTimeoutError::Timeout) => {
                    self.notice_stop();
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => break,
            };
            match order {
                Order::Look => {
                    self.tell(Happened::Doing(Doing::Looking));
                    let seen = self.look(Look::Again, None);
                    self.tell(Happened::Seen(Box::new(seen)));
                }
                Order::Begin(request) => {
                    self.leave.begin(&request);
                    self.agreed = None;
                    self.rounds = 0;
                    self.same = 0;
                    self.before.clear();
                    self.wrote = false;
                    self.batch = Batch::default();
                    self.left.clear();
                    self.looker.choose(None);
                    self.clear();
                    self.watch(true);
                }
                Order::Join(request) => {
                    self.leave.begin(&request);
                    self.agreed = None;
                    self.rounds = 0;
                    self.same = 0;
                    self.before.clear();
                    self.watch(true);
                }
                Order::Step(round, step) => {
                    if round == self.round() {
                        self.take(step);
                    } else {
                        self.batch = Batch::default();
                    }
                }
                Order::Finish(round) => {
                    let batch = std::mem::take(&mut self.batch);
                    if round == self.round()
                        && let Some(outcome) = self.finish(batch)
                    {
                        self.tell(Happened::Finished(Box::new(outcome)));
                    }
                }
                Order::Manners(manners) => self.manners = manners,
                Order::Clear => self.clear(),
                Order::Remove(id) => {
                    self.marks.retain(|mark| mark.id != id);
                    self.tell(Happened::Marks(self.marks.clone()));
                }
                Order::Rest => {
                    self.watch(false);
                    self.yields(false);
                }
                Order::Given(taken) => {
                    if let Some(looked) = self.looked.take_if(|looked| looked.taken == taken) {
                        self.given = looked.given;
                    }
                }
                Order::Forgotten => {
                    self.looked = None;
                    self.given = Given::default();
                }
            }
        }
        self.watch(false);
    }

    fn tell(&self, happened: Happened) {
        (self.happened)(happened);
    }

    fn round(&self) -> u64 {
        self.shared.round.load(Ordering::SeqCst)
    }

    fn aside(&self) -> bool {
        self.shared.aside.load(Ordering::SeqCst)
    }

    fn watch(&mut self, watching: bool) {
        if self.watching != watching {
            self.watching = watching;
            self.machine.watch(watching);
        }
    }

    fn yields(&mut self, yielding: bool) {
        if self.yielding != yielding {
            self.yielding = yielding;
            self.tell(Happened::Yielding(yielding));
        }
    }

    fn clear(&mut self) {
        if !self.marks.is_empty() {
            self.marks.clear();
            self.tell(Happened::Marks(Vec::new()));
        }
    }

    /// Whether the user pressed Escape twice: what is left is dropped.
    fn notice_stop(&self) -> bool {
        if self.watching && self.machine.stopped() {
            self.shared.round.fetch_add(1, Ordering::SeqCst);
            self.tell(Happened::Stopped);
            return true;
        }
        false
    }

    /// Waits, for no longer than the round lasts.
    fn wait(&self, time: Duration, round: u64) -> Result<(), Not> {
        let until = Instant::now() + time;
        loop {
            if self.notice_stop() || self.round() != round {
                return Err(Not::Stopped);
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(());
            }
            std::thread::sleep(left.min(SLICE));
        }
    }

    /// Waits for the user to be done with the pointer, the keyboard, or
    /// what they are saying.
    fn wait_for_the_user(&mut self, round: u64) -> Result<(), Not> {
        loop {
            self.wait(Duration::ZERO, round)?;
            if self.aside() {
                self.yields(false);
                return Err(Not::Aside(None));
            }
            let hands = self.machine.hands();
            let busy = hands.since.is_some_and(|since| since < AWAY);
            let held = self.shared.held.load(Ordering::SeqCst);
            if !busy && !held {
                self.yields(false);
                let began = *self.batch.presses.get_or_insert(hands.presses);
                if hands.presses != began {
                    return failed(
                        "the user pressed something themselves meanwhile: see where they are now",
                    );
                }
                return Ok(());
            }
            self.yields(busy);
            self.wait(Duration::from_millis(40), round)?;
        }
    }

    fn take(&mut self, step: Step) {
        let round = self.round();
        if step == Step::Continue {
            for step in std::mem::take(&mut self.left) {
                if self.round() == round {
                    self.take(step);
                }
            }
            return;
        }
        let told = step.told();
        if self.batch.failed.is_some() {
            self.batch.skipped.push(told);
            return;
        }
        // What comes after a look was written without having seen it.
        if (self.batch.look.is_some() || self.batch.read) && step != Step::Done {
            self.batch.skipped.push(told);
            return;
        }
        if self.aside() {
            self.batch.left.push(step);
            return;
        }
        let acts = step.acts();
        match self.step(step.clone(), round) {
            Ok(()) => {
                self.batch.acted |= acts;
                self.batch.steps.push(told);
            }
            Err(Not::Stopped) => self.batch = Batch::default(),
            Err(Not::Aside(rest)) => {
                if rest.is_some() {
                    self.batch.acted = true;
                    self.batch.steps.push(format!("the first part of {told}"));
                }
                self.batch.left.push(rest.unwrap_or(step));
            }
            Err(Not::Failed(why)) => {
                log::debug!("screen: a step failed: {why}");
                self.batch.acted |= acts;
                self.batch.failed = Some((told, why.0));
            }
        }
    }

    fn step(&mut self, step: Step, round: u64) -> Result<(), Not> {
        if step.acts() {
            if let Some(pressed) = self.pressed.take() {
                self.wait(PRESSES.saturating_sub(pressed.elapsed()), round)?;
            }
            self.wait_for_the_user(round)?;
        }
        match step {
            Step::Click {
                at,
                button,
                times,
                held,
            } => {
                let (area, element) = self.find(at)?;
                let name = element.as_ref().map(|e| e.name.clone()).unwrap_or_default();
                self.tell(Happened::Doing(Doing::Pressing(harmless(&name, 40))));
                if button == Button::Left {
                    self.ask_to_press(area.middle(), element.as_ref(), round)?;
                }
                self.go(area.middle(), Some(area), round)?;
                self.tell(Happened::Pressed);
                self.machine.press(area.middle(), button, times, &held)?;
                self.pressed = Some(Instant::now());
            }
            Step::Hover(at) => {
                let (area, _) = self.find(at)?;
                self.tell(Happened::Doing(Doing::Moving));
                self.go(area.middle(), Some(area), round)?;
                self.machine.hover(area.middle())?;
                self.wait(Duration::from_millis(250), round)?;
            }
            Step::Drag(from, to) => {
                let ((from, _), (target, onto)) = (self.find(from)?, self.find(to)?);
                self.tell(Happened::Doing(Doing::Moving));
                if let Some(onto) = onto
                    && is_bin(&onto.name)
                {
                    self.ask(Question::Press(onto.name, self.program()), round)?;
                }
                self.go(from.middle(), Some(from), round)?;
                self.tell(Happened::Pressed);
                let (from, to) = (from.middle(), target.middle());
                self.tell(Happened::Pointer(to, dragging::lasts(from, to), Some(target)));
                self.pointer = Some(to);
                self.machine.drag(from, to)?;
            }
            Step::Scroll { at, way, by } => {
                let at = match at {
                    Some(at) => self.find(at)?.0.middle(),
                    None => self.middle_of_front(),
                };
                self.tell(Happened::Doing(Doing::Scrolling));
                self.go(at, None, round)?;
                let by = i32::from(by);
                let (right, down) = match way {
                    Way::Up => (0, -by),
                    Way::Down => (0, by),
                    Way::Left => (-by, 0),
                    Way::Right => (by, 0),
                };
                self.machine.scroll(at, right, down)?;
            }
            Step::Type(text) => self.write(&text, round)?,
            Step::Set(at, text) => self.fill(at, &text, round)?,
            Step::Keys(chords) => {
                self.tell(Happened::Doing(Doing::Keys));
                self.machine.give_way();
                for (at, chord) in chords.iter().enumerate() {
                    let ready = self
                        .wait_for_the_user(round)
                        .and_then(|()| self.ask_to_key(chord, round));
                    match ready {
                        Err(Not::Aside(_)) if at > 0 => {
                            return Err(Not::Aside(Some(Step::Keys(chords[at..].to_vec()))));
                        }
                        ready => ready?,
                    }
                    self.machine.key(chord)?;
                    self.wait(Duration::from_millis(35), round)?;
                }
            }
            Step::Open(what) => self.open(&what, round)?,
            Step::Window(handling, title) => self.handle(handling, title.as_deref(), round)?,
            Step::Wait(time) => {
                self.tell(Happened::Doing(Doing::Waiting));
                self.wait(time, round)?;
                // It is to see what comes of it.
                self.batch.acted = true;
            }
            Step::Look(look) => self.batch.look = Some(look),
            Step::Read => self.batch.read = true,
            Step::Ask(what) => {
                // A no to it leaves nothing agreed to.
                self.agreed = None;
                self.ask(Question::Said(what.clone()), round)?;
                self.agreed = Some(what);
            }
            Step::Draw {
                what,
                at,
                text,
                color,
            } => {
                let area = self.find(at)?.0;
                self.draw(
                    match what {
                        Drawn::Circle => Shape::Circle(area),
                        Drawn::Box => Shape::Box(area),
                        Drawn::Highlight => Shape::Highlight(area),
                        Drawn::Arrow => Shape::Arrow(area),
                    },
                    text,
                    color,
                );
            }
            Step::Note { text, at, color } => {
                let beside = at.map(|at| self.find(at)).transpose()?.map(|found| found.0);
                self.draw(Shape::Note(beside), text, color);
            }
            Step::Path(points, color) => {
                let mut path = Vec::with_capacity(points.len());
                for (x, y) in points {
                    path.push(self.find(Target::Place(x, y))?.0.middle());
                }
                self.draw(Shape::Path(path), String::new(), color);
            }
            Step::Clear => self.clear(),
            // Its steps are taken one by one.
            Step::Continue => {}
            Step::Done => self.batch.done = true,
            Step::Wrong(_, why) => return failed(why),
        }
        Ok(())
    }

    fn find(&self, target: Target) -> Result<(Area, Option<Element>), Not> {
        let Some(view) = &self.view else {
            return failed("the screen wasn't seen yet: /look first");
        };
        let (area, element) = view.find(target)?;
        if let Some(element) = element
            && !element.enabled
            && matches!(target, Target::Element(_))
        {
            return failed("it is disabled: do first what enables it");
        }
        Ok((area, element.cloned()))
    }

    fn program(&self) -> String {
        self.machine
            .frames()
            .into_iter()
            .find(|frame| !frame.minimised)
            .map(|frame| frame.program)
            .unwrap_or_default()
    }

    fn middle_of_front(&self) -> Point {
        let front = self.machine.frames().into_iter().find(|frame| !frame.minimised);
        match (front, &self.view) {
            (Some(front), _) => front.area.middle(),
            (None, Some(view)) => view.sight.area.middle(),
            (None, None) => self.machine.pointer(),
        }
    }

    /// The agent's pointer goes there, for the user to see where it is
    /// about to act.
    fn go(&mut self, to: Point, onto: Option<Area>, round: u64) -> Result<(), Not> {
        let from = self.pointer.unwrap_or_else(|| self.machine.pointer());
        let glide = self.manners.pace.glide(from, to);
        self.pointer = Some(to);
        self.tell(Happened::Pointer(to, glide, onto));
        self.wait(glide, round)
    }

    fn draw(&mut self, shape: Shape, text: String, color: Color) {
        self.tell(Happened::Doing(Doing::Showing));
        self.drawn += 1;
        self.marks.push(Mark {
            id: self.drawn,
            shape,
            text,
            color,
        });
        self.tell(Happened::Marks(self.marks.clone()));
    }

    /// Asks the user, unless they said yes to just that, or asked for it
    /// themselves.
    fn ask(&mut self, question: Question, round: u64) -> Result<(), Not> {
        if !self.manners.asks {
            return Ok(());
        }
        let covered = self.agreed.as_deref().is_some_and(|allowed| match &question {
            Question::Press(name, _) => risk::covers(allowed, name),
            Question::Send(_) => ["send", "envoyer", "envoie", "post", "publier"]
                .iter()
                .any(|word| risk::covers(allowed, word)),
            Question::Password => ["password", "passe"].iter().any(|word| risk::covers(allowed, word)),
            Question::DeleteForGood => {
                ["delete", "supprimer"].iter().any(|word| risk::covers(allowed, word))
            }
            // A warning and a command are shown as they are.
            _ => false,
        });
        if covered {
            self.agreed = None;
            return Ok(());
        }
        if self.leave.takes(&question) {
            log::info!("screen: not asked, the user asked for it");
            return Ok(());
        }
        self.asked(question, round)
    }

    fn asked(&self, question: Question, round: u64) -> Result<(), Not> {
        let answer = || {
            self.shared
                .answer
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .take()
        };
        // Its kind only: the rest is the user's own.
        log::info!(
            "screen: asks, {}",
            match &question {
                Question::Said(_) => "in the agent's words",
                Question::Press(..) => "before a button",
                Question::Agree(..) => "before agreeing to a warning",
                Question::Send(_) => "before a key that sends",
                Question::DeleteForGood => "before deleting for good",
                Question::Command(_) => "before a command",
                Question::Password => "before a password",
                Question::Run(_) => "before running a file",
            }
        );
        // One given to something else.
        answer();
        self.tell(Happened::Asks(question));
        loop {
            match answer() {
                Some(true) => return Ok(()),
                Some(false) => return failed("the user said no: don't do it another way"),
                // They said something else.
                None if self.aside() => return Err(Not::Aside(None)),
                None => self.wait(Duration::from_millis(30), round)?,
            }
        }
    }

    /// Asks before a press that sends, pays, deletes, or agrees to it.
    fn ask_to_press(
        &mut self,
        at: Point,
        seen: Option<&Element>,
        round: u64,
    ) -> Result<(), Not> {
        // What is there now: a button may have taken the place of another.
        let there = self.machine.element_at(at);
        for element in [there.as_ref(), seen].into_iter().flatten() {
            if let Some(name) = risk::commits(element, self.wrote) {
                self.ask(Question::Press(name, self.program()), round)?;
                self.wrote = false;
                return Ok(());
            }
        }
        self.ask_to_agree(there.as_ref().or(seen), round)
    }

    fn ask_to_agree(
        &mut self,
        element: Option<&Element>,
        round: u64,
    ) -> Result<(), Not> {
        let Some(element) = element.filter(|element| risk::agrees(element)) else {
            return Ok(());
        };
        let front = self.machine.frames().into_iter().find(|frame| !frame.minimised);
        let Some(front) = front else { return Ok(()) };
        let said = format!("{}\n{}", front.title, self.machine.text(front.id));
        match risk::warning(&said) {
            Some(warning) => self.ask(
                Question::Agree(element.name.clone(), harmless(&warning, 120)),
                round,
            ),
            None => Ok(()),
        }
    }

    /// Asks before a key that sends, or presses what does.
    fn ask_to_key(&mut self, chord: &Chord, round: u64) -> Result<(), Not> {
        let enter = chord.key == Key::Enter;
        if chord.key == Key::Delete && chord.held == [Modifier::Shift] {
            return self.ask(Question::DeleteForGood, round);
        }
        if !enter && chord.key != Key::Space {
            return Ok(());
        }
        let program = self.program();
        if enter && !chord.held.is_empty() && !chord.held.contains(&Modifier::Shift) {
            return self.ask(Question::Send(program), round);
        }
        if enter && chord.held.is_empty() && risk::sends_with_enter(&program) {
            // Someone looked for by their name.
            if self.machine.focused().is_some_and(|focused| risk::looks_for(&focused)) {
                return Ok(());
            }
            return self.ask(Question::Send(program), round);
        }
        if chord.held.is_empty()
            && let Some(focused) = self.machine.focused()
        {
            if let Some(name) = risk::commits(&focused, self.wrote) {
                return self.ask(Question::Press(name, program), round);
            }
            return self.ask_to_agree(Some(&focused), round);
        }
        Ok(())
    }

    fn write(&mut self, text: &str, round: u64) -> Result<(), Not> {
        self.tell(Happened::Doing(Doing::Writing));
        self.machine.give_way();
        let focused = self.machine.focused();
        if focused.is_some_and(|focused| focused.value.contains("a password")) {
            self.ask(Question::Password, round)?;
        }
        let ends_a_line = text.contains('\n');
        if ends_a_line {
            let program = self.program();
            if risk::is_terminal(&program) {
                for line in text.lines().filter(|line| !line.trim().is_empty()) {
                    if !risk::only_looks(line) {
                        self.ask(Question::Command(text.trim().into()), round)?;
                        break;
                    }
                }
            } else if risk::sends_with_enter(&program) {
                self.ask(Question::Send(program), round)?;
            }
        }
        self.machine.write(text)?;
        self.wrote = true;
        self.wait(Duration::from_millis(40), round)
    }

    fn fill(&mut self, at: Target, text: &str, round: u64) -> Result<(), Not> {
        let (area, element) = self.find(at)?;
        if let Some(element) = &element
            && matches!(element.role, "button" | "link" | "checkbox" | "menu item" | "tab" | "option")
        {
            return failed(format!("it is a {}, not a field", element.role));
        }
        self.tell(Happened::Doing(Doing::Writing));
        self.go(area.middle(), Some(area), round)?;
        self.tell(Happened::Pressed);
        self.machine.press(area.middle(), Button::Left, 1, &[])?;
        self.wait(Duration::from_millis(90), round)?;
        if element.is_some_and(|element| element.role == "list box") {
            // What is written there chooses, once it is open.
            self.machine.write(text)?;
            self.wait(Duration::from_millis(90), round)?;
            self.machine.key(&Chord {
                held: Vec::new(),
                key: Key::Enter,
            })?;
            return Ok(());
        }
        // Everything would be written over what has the keyboard instead.
        if let Some(focused) = self.machine.focused()
            && !matches!(
                focused.role,
                "field" | "list box" | "number field" | "document" | "text" | "control" | "part"
                    | "row" | "item"
            )
        {
            return failed(format!(
                "the keyboard went to a {} instead: click in the field first",
                focused.role
            ));
        }
        self.machine.key(&Chord {
            held: vec![COMMAND],
            key: Key::Writes('a'),
        })?;
        self.wait(Duration::from_millis(30), round)?;
        if text.is_empty() {
            self.machine.key(&Chord {
                held: Vec::new(),
                key: Key::Backspace,
            })?;
            return Ok(());
        }
        self.write(text, round)
    }

    fn open(&mut self, what: &str, round: u64) -> Result<(), Not> {
        self.tell(Happened::Doing(Doing::Opening(harmless(what, 40))));
        let is_there = std::path::Path::new(what).exists();
        let what = if is_there {
            what.to_string()
        } else {
            risk::as_address(what).unwrap_or_else(|| what.to_string())
        };
        if is_there && risk::is_program_file(&what) {
            self.ask(Question::Run(what.clone()), round)?;
        }
        let front = |machine: &dyn Machine| {
            machine
                .frames()
                .into_iter()
                .find(|frame| !frame.minimised)
                .map(|frame| (frame.id, frame.title))
        };
        let before = front(&*self.machine);
        self.machine.open(&what)?;
        self.batch.opened = true;
        // The keys that follow are for what opens.
        let start = Instant::now();
        while start.elapsed() < OPENS {
            self.wait(Duration::from_millis(40), round)?;
            if front(&*self.machine) != before {
                return self.wait(Duration::from_millis(160), round);
            }
        }
        Ok(())
    }

    fn handle(&mut self, handling: Handling, title: Option<&str>, round: u64) -> Result<(), Not> {
        self.tell(Happened::Doing(Doing::Moving));
        let frames = self.machine.frames();
        let found = match title {
            None => frames.iter().find(|frame| !frame.minimised),
            Some(title) => {
                let wanted = title.trim().to_lowercase();
                let is = |test: &dyn Fn(&str) -> bool| {
                    frames
                        .iter()
                        .find(|frame| test(&frame.title.to_lowercase()))
                        .or_else(|| frames.iter().find(|frame| test(&frame.program.to_lowercase())))
                };
                is(&|name| name == wanted).or_else(|| is(&|name| name.contains(&wanted)))
            }
        };
        let Some(frame) = found else {
            return failed("there is no such window: go by the titles given with the screen");
        };
        self.machine.handle(frame.id, handling)?;
        self.wait(Duration::from_millis(120), round)
    }

    /// The pixels that tell a change, with those they are of.
    fn sampled(&self, area: Area) -> Option<(Vec<u8>, crate::machine::Pixels)> {
        let pixels = self.machine.pixels(area).ok()?;
        let line = pixels.width as usize * 4;
        let mut sample = Vec::with_capacity(pixels.bytes.len() / (SPARSE * SPARSE));
        for row in pixels.bytes.chunks_exact(line).step_by(SPARSE) {
            for pixel in row.as_chunks::<4>().0.iter().step_by(SPARSE) {
                sample.extend_from_slice(&pixel[..3]);
            }
        }
        Some((sample, pixels))
    }

    /// Waits for what the steps changed to be there, and to stop moving.
    fn settle(
        &self,
        opened: bool,
        round: u64,
    ) -> Result<Option<(Vec<u8>, crate::machine::Pixels)>, Not> {
        let Some(area) = self.view.as_ref().map(|view| view.sight.area) else {
            return Ok(None);
        };
        let most = if opened { SETTLES * 2 } else { SETTLES };
        // What opens draws itself in several times.
        let mut stills = if opened { 3 } else { 1 };
        let start = Instant::now();
        self.wait(Duration::from_millis(80), round)?;
        let mut last = self.sampled(area);
        loop {
            self.wait(Duration::from_millis(50), round)?;
            let now = self.sampled(area);
            let (Some(before), Some(after)) = (&last, &now) else {
                return Ok(now);
            };
            let still = !differ(&before.0, &after.0);
            let changed = differ(&self.sample, &after.0);
            if still && changed {
                stills -= 1;
            }
            if stills == 0 || start.elapsed() >= most {
                return Ok(now);
            }
            last = now;
        }
    }

    fn look(
        &mut self,
        look: Look,
        taken: Option<(Vec<u8>, crate::machine::Pixels)>,
    ) -> Done<View> {
        if let Look::Screen(screen) = look {
            self.looker.choose(Some(screen));
        }
        let sharpness = self.manners.sharpness;
        let pictures = self.manners.pictures;
        // Most often it is the same screen as before: its pixels are taken
        // once, for the picture and for what tells a change.
        let area = self
            .view
            .as_ref()
            .map(|view| view.sight.area)
            .or_else(|| self.looker.area(&*self.machine));
        let taken = taken.or_else(|| self.sampled(area?));
        let (mut sample, pixels) = taken.unzip();
        let closer = matches!(look, Look::Closer(..)) && pictures;
        let mut print = area.zip(pixels.as_ref()).map(|(area, pixels)| Print::of(area, pixels));
        let mut news = match &print {
            Some(print) if pictures && !closer => self.given.news(print),
            _ => News::All,
        };
        let part = match (news, area.zip(pixels.as_ref())) {
            (News::Part(part), Some((area, pixels))) => Some(picture::cut(pixels, area, part)),
            _ => None,
        };
        let mut wanted = Wanted {
            sharpness,
            picture: pictures && !closer && news == News::All,
        };
        let mut view = self.looker.look(&*self.machine, wanted, pixels)?;
        if area != Some(view.sight.area) {
            // It is of another screen than the one compared.
            (sample, print) = (None, None);
            if pictures && !closer {
                news = News::All;
                wanted.picture = true;
                view = self.looker.look(&*self.machine, wanted, None)?;
            }
        }
        if let (News::Part(area), Some(part)) = (news, &part) {
            let sight = Sight::of(area, sharpness);
            view.picture = Some(Arc::new(picture::take(&*self.machine, &sight, Some(part))?));
        }
        view.news = news;
        view.known = self.given.lines(view.front.as_ref().map(|front| front.id));
        self.sample = sample
            .or_else(|| self.sampled(view.sight.area).map(|taken| taken.0))
            .unwrap_or_default();
        if let Look::Closer(from, to) = look
            && pictures
        {
            self.looker.closer(&*self.machine, &mut view, from, to, sharpness)?;
            print = None;
        }
        self.looked = Some(Looked {
            taken: view.taken,
            given: self.given.with(&view, print),
        });
        self.view = Some(view.clone());
        Ok(view)
    }

    /// What came of the steps. `None` when they were stopped meanwhile.
    fn finish(&mut self, mut batch: Batch) -> Option<Outcome> {
        let aside = self.aside();
        self.left = std::mem::take(&mut batch.left);
        let goes_on = aside
            || batch.failed.is_some()
            || batch.look.is_some()
            || batch.read
            || (batch.acted && !batch.done);
        if !goes_on {
            return Some(Outcome {
                next: None,
                lost: false,
            });
        }
        let round = self.round();
        self.tell(Happened::Doing(Doing::Looking));
        let was = std::mem::take(&mut self.sample);
        self.sample.clone_from(&was);
        let taken = if batch.acted {
            self.settle(batch.opened, round).ok()?
        } else {
            None
        };
        let mut told = String::new();
        if aside {
            told.push_str(&spoke(&batch.steps, &self.left));
        }
        if let Some((step, why)) = &batch.failed {
            let _ = writeln!(told, "{step} wasn't done: {why}.");
            if !batch.skipped.is_empty() {
                let _ = writeln!(told, "Nor what came after it: {}.", batch.skipped.join(", "));
            }
        } else if !batch.skipped.is_empty() {
            let _ = writeln!(
                told,
                "What you wrote after looking wasn't done: {}.",
                batch.skipped.join(", ")
            );
        }
        let read = batch.read.then(|| {
            let front = self.machine.frames().into_iter().find(|frame| !frame.minimised);
            front.map(|front| self.machine.text(front.id)).unwrap_or_default()
        });
        if batch.look.is_some() {
            // It asked to see it: it is shown all of it.
            self.given.unseen();
        }
        let view = match self.look(batch.look.unwrap_or_default(), taken) {
            Ok(view) => view,
            Err(why) => {
                // It can't go on without seeing.
                log::warn!("screen: {why}");
                return Some(Outcome {
                    next: None,
                    lost: true,
                });
            }
        };
        let unchanged = batch.acted && batch.failed.is_none() && !differ(&was, &self.sample);
        if unchanged {
            told.push_str("Nothing changed on the screen.\n");
        }
        // The same steps that change nothing, or fail, again and again.
        if (unchanged || batch.failed.is_some()) && !aside && batch.steps == self.before {
            self.same += 1;
        } else {
            self.same = 0;
        }
        self.before = batch.steps;
        self.rounds += 1;
        if self.same >= 3 || self.rounds >= MOST_ROUNDS {
            return Some(Outcome {
                next: None,
                lost: true,
            });
        }
        if let Some(read) = read {
            let _ = writeln!(
                told,
                "<text>\n{}\n</text>",
                read.lines()
                    .map(|line| harmless(line.trim_end(), 2000))
                    .collect::<Vec<_>>()
                    .join("\n")
            );
        }
        told.push_str(&view.told());
        self.notice_stop();
        (self.round() == round).then_some(Outcome {
            next: Some((told, view)),
            lost: false,
        })
    }
}

/// What the agent is told when the user spoke while its steps were done:
/// those that were, and those that wait.
fn spoke(done: &[String], left: &[Step]) -> String {
    let mut told = String::from("The user spoke while your steps were done.");
    if done.is_empty() {
        told.push_str(" None was done yet.");
    } else {
        let _ = write!(told, " Done: {}.", done.join(", "));
    }
    if left.is_empty() {
        told.push_str(" That was all of them.\n");
        return told;
    }
    let left: Vec<String> = left.iter().map(Step::told).collect();
    let _ = writeln!(
        told,
        " Not done, and waiting for you: {}. If what they said doesn't change them, write /continue: they are done as you wrote them. If it does, write others instead.",
        left.join(", ")
    );
    told
}

fn is_bin(name: &str) -> bool {
    risk::words(name)
        .iter()
        .any(|word| ["trash", "bin", "corbeille", "delete", "supprimer"].contains(&word.as_str()))
}

/// Whether two samples are of two different things.
fn differ(one: &[u8], other: &[u8]) -> bool {
    if one.len() != other.len() || one.is_empty() {
        return true;
    }
    let differing = one
        .as_chunks::<3>()
        .0
        .iter()
        .zip(other.as_chunks::<3>().0)
        .filter(|(a, b)| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > 12))
        .count();
    differing as f32 / (one.len() / 3) as f32 > STILL
}

#[cfg(test)]
mod tests;
