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
    access::{Allowed, Lets, Need},
    change::{BLOCK, CARET, Change, Trace, Watching},
    dragging,
    follow::Drawings,
    given::{Given, Looked, News, Print},
    machine::{
        Area, Button, Chord, Done, Element, Frame, Handling, Key, Machine, Modifier, Pixels, Point,
        SELECTED, Trouble,
    },
    marks::{Color, Mark, Shape},
    picture::{self, Sharpness, Sight},
    leave::{Leave, Request},
    risk::{self, Keys, Place, Question},
    script::{Drawn, Lesson, Look, Step, Target, Way},
    view::{Looker, View, Wanted, harmless},
};
use std::{
    cell::Cell,
    collections::{HashMap, VecDeque},
    fmt::Write as _,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    time::{Duration, Instant},
};

mod allowing;
mod teaching;

pub use allowing::Without;

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What is being done, for the user to be told of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Doing {
    /// What is pressed, when it has a name.
    Pressing(String),
    Writing,
    /// The field that is filled in, by its name.
    Filling(String),
    Keys,
    Scrolling,
    Opening(String),
    Looking,
    Moving,
    Showing,
    Waiting,
    /// The user is allowing this in the system.
    Allowing(Need),
    /// The system offers them to start the application again, for that.
    Reopening,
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
    /// This many steps of the message are done.
    Did(usize),
    /// The answer to [`Doer::writes`]: whether it is written, or there is
    /// nowhere to.
    Wrote(Wrote),
    /// What the user had selected in this window was written over.
    Replaced(Replaced),
    /// The answer to [`Doer::put_back`]: whether it is as it was.
    PutBack(bool),
    /// The user is shown this step and does it themselves, or it doesn't wait
    /// for them any more.
    Teaches(Option<Lesson>),
    /// The answer to [`Doer::finish`].
    Finished(Box<Outcome>),
    /// The user pressed Escape twice.
    Stopped,
    /// What is under way waits for them to allow this in the system, or for
    /// nothing any more. The application may end meanwhile, and start again.
    Awaits(Option<Need>),
    /// They said no: this is what goes on without it.
    Without(Without),
    /// They want the application to start again.
    StartsAgain,
}

/// What came of the user's own words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wrote {
    Whole,
    /// Their cursor isn't where something can be written.
    Nowhere,
    /// They didn't let it be, and were told so.
    Refused,
    /// Not all of it, or none.
    Not,
}

/// What was there, and what is instead: enough for the first to be put back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Replaced {
    pub window: isize,
    pub before: String,
    pub after: String,
}

/// What came of the steps of a message.
#[derive(Clone, Debug, Default, PartialEq)]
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
    /// The user's own words are to be written where their cursor is.
    Writes(u64),
    PutBack(Replaced),
    Step(u64, Step),
    Finish(u64),
    /// Another thing is asked: the count of the rounds starts again.
    Begin(Request),
    /// Something was said in the middle of what was asked.
    Join(Request),
    Manners(Manners),
    Clear,
    /// Nothing more is done for now.
    Rest,
    /// The agent was given what was looked at then.
    Given(Instant),
    /// It remembers none of what it was given.
    Forgotten,
    /// Another conversation begins.
    Anew,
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
    /// The step they are shown is to be done for them.
    does: AtomicBool,
    /// Their own words, to be written.
    words: Mutex<VecDeque<String>>,
    /// The drawing they put away last.
    away: AtomicU64,
}

/// The one that does the steps, on a thread of its own.
pub struct Doer {
    orders: Sender<Order>,
    shared: Arc<Shared>,
    drawings: Arc<Drawings>,
}

impl Doer {
    pub fn start(
        machine: Arc<dyn Machine>,
        happened: impl Fn(Happened) + Send + 'static,
    ) -> std::io::Result<Self> {
        let (orders, given) = channel();
        let shared = Arc::new(Shared::default());
        let working = shared.clone();
        // What is drawn is looked after beside the steps, and told of too.
        let happened = Arc::new(Mutex::new(happened));
        let tell = move |what: Happened| happened.lock().unwrap_or_else(|error| error.into_inner())(what);
        let told = tell.clone();
        let drawings = Arc::new(Drawings::new(machine.clone(), move |marks| told(Happened::Marks(marks))));
        let drawn = drawings.clone();
        std::thread::Builder::new()
            .name("screen".into())
            .spawn(move || {
                Working {
                    machine,
                    happened: Box::new(tell),
                    shared: working,
                    manners: Manners::default(),
                    looker: Looker::default(),
                    view: None,
                    looked: None,
                    given: Given::default(),
                    trace: None,
                    before_it: None,
                    still: None,
                    acted: None,
                    lit: None,
                    drawings,
                    drawn: 0,
                    lesson: None,
                    pointer: None,
                    batch: Batch::default(),
                    left: Vec::new(),
                    rounds: 0,
                    before: Vec::new(),
                    same: 0,
                    wrote: false,
                    theirs: None,
                    leave: Leave::default(),
                    agreed: None,
                    pressed: None,
                    answered: None,
                    lines: HashMap::new(),
                    line: None,
                    watching: false,
                    yielding: false,
                    refused: Vec::new(),
                    agreed_to: Vec::new(),
                    no: false,
                }
                .run(&given);
            })?;
        Ok(Self { orders, shared, drawings: drawn })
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

    /// Looks at the screen: [`Happened::Seen`], once for each call, in their
    /// order. It may be asked before the user is done speaking, and again once
    /// they are: when nothing moved meanwhile, the second is the first, and
    /// takes no longer than its pixels do. The last one is to be used.
    pub fn look(&self) {
        self.give(Order::Look);
    }

    /// Writes `text`, the user's own, where their cursor is:
    /// [`Happened::Wrote`].
    pub fn writes(&self, text: String) {
        lock(&self.shared.words).push_back(text);
        self.give(Order::Writes(self.round()));
    }

    /// Does the step of a lesson that waits for the user.
    pub fn does_it(&self) {
        self.shared.does.store(true, Ordering::SeqCst);
    }

    /// Puts back what was written over, unless it can't be found any more:
    /// [`Happened::PutBack`].
    pub fn put_back(&self, replaced: Replaced) {
        self.give(Order::PutBack(replaced));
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

    /// At once: a step may be waiting for them.
    pub fn remove(&self, mark: u64) {
        self.shared.away.store(mark, Ordering::SeqCst);
        self.drawings.remove(mark);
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

    /// Another conversation begins: what the user said no to in the one before
    /// may be asked again.
    pub fn anew(&self) {
        self.give(Order::Anew);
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
    /// What tells a change from what it last saw.
    trace: Option<Trace>,
    /// What the screen was like before the last step, for `/wait` to know what
    /// comes of it.
    before_it: Option<Trace>,
    /// What there is once a wait ended by itself, and when.
    still: Option<(Instant, Trace, Pixels)>,
    /// When the last step that acts was done, and what button it pressed.
    acted: Option<Instant>,
    lit: Option<Area>,
    drawings: Arc<Drawings>,
    /// How many were drawn.
    drawn: u64,
    /// The one of the step the user is shown.
    lesson: Option<u64>,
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
    /// What the user had selected when they asked.
    theirs: Option<String>,
    /// What the user asked for themselves.
    leave: Leave,
    /// What they last said yes to, in the agent's words, for one step.
    agreed: Option<String>,
    /// When it last pressed something: an application is given the time to
    /// act on it before the next step.
    pressed: Option<Instant>,
    /// When they last answered a question.
    answered: Option<Instant>,
    /// What is written and not run yet, in each window where it may be, and
    /// the one the keyboard was last known to write in.
    lines: HashMap<isize, Line>,
    line: Option<isize>,
    watching: bool,
    yielding: bool,
    /// What the user said no to in this conversation, of what the system asks
    /// them, and what they said yes to for what they asked: they may be
    /// allowing it still.
    refused: Vec<Need>,
    agreed_to: Vec<Need>,
    /// They said no to some of it since they asked for something.
    no: bool,
}

/// What the agent wrote on the line of a terminal, and Enter would run.
#[derive(Clone, Debug, Default)]
struct Line {
    text: String,
    /// It is all there is on it. Else what the terminal shows is read.
    sure: bool,
    /// Something was put there that isn't known.
    pasted: bool,
    /// How often the user had pressed something then.
    presses: u64,
}

/// What becomes of what is written where the keyboard is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Runs {
    /// It stays a text.
    No,
    Shell,
    /// The box of Windows that runs things.
    Box,
    /// Nothing tells: only what is plainly a command is taken for one.
    Perhaps,
}

/// Where the keyboard is.
struct Desk {
    front: Option<Frame>,
    focused: Option<Element>,
    runs: Runs,
}

impl Desk {
    fn place(&self) -> Place<'_> {
        self.front.as_ref().map_or(Place::default(), |front| Place {
            program: &front.program,
            title: &front.title,
        })
    }

    fn program(&self) -> String {
        self.place().program.to_string()
    }

    /// Whether `other` is the same place: the same window, and the same
    /// thing in it as far as it says.
    fn is_still(&self, other: &Self) -> bool {
        let id = |desk: &Self| desk.front.as_ref().map(|front| front.id);
        let same = |one: &Element, other: &Element| {
            one.role == other.role && (one.name == other.name || one.area == other.area)
        };
        id(self) == id(other)
            && self.focused.as_ref().zip(other.focused.as_ref()).is_none_or(|(one, other)| same(one, other))
    }
}

/// What a press was judged by, to know it again just before it is done.
struct Judged {
    at: Area,
    there: Option<Element>,
    /// The name of what the user agreed to press, and what it looked like.
    agreed: Option<(String, Option<Pixels>)>,
    /// What was around one without a name that they agreed to press.
    bare: Option<(Area, Pixels)>,
}

/// How much is looked at around a place that has no name, to know it again.
const PATCH: i32 = 16;

/// The user's hands are away once they have been still for this long, in
/// milliseconds.
const AWAY: u64 = 650;
const SLICE: Duration = Duration::from_millis(15);
/// How long the hand that answered a question is given to leave, before it is
/// told that they are waited for.
const ANSWERS: Duration = Duration::from_millis(AWAY + 300);
/// How much is written between two looks at the user's hands, in characters.
const PIECE: usize = 40;
/// The most messages for one thing the user asked.
const MOST_ROUNDS: usize = 40;
/// How long an application takes to act on what was pressed.
const PRESSES: Duration = Duration::from_millis(80);
/// How long an application takes to show what a step changed, at most.
const SETTLES: Duration = Duration::from_millis(900);
const OPENS: Duration = Duration::from_millis(4000);
/// How long something small has to be still for, to be what was waited for.
const LASTS: Duration = Duration::from_millis(120);
/// The same, when it is only the button that was pressed: it lights up, and
/// what it does comes next.
const LIT: Duration = Duration::from_millis(400);
/// How long the screen has to be still for, once it changed, for `/wait` to
/// end before its time.
const ENDS: Duration = Duration::from_millis(300);
/// The same, when what changed is small.
const ENDS_SMALL: Duration = Duration::from_millis(600);
/// A wait as long as this is for something that takes its time, and may be
/// still before it is done: it lasts for all of it.
const LONG: Duration = Duration::from_secs(3);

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
                    let seen = self.look_again();
                    let selected = seen.as_ref().ok().and_then(|view| view.selected.as_ref());
                    self.theirs = selected.map(|selected| selected.text.clone()).filter(|text| !text.is_empty());
                    self.tell(Happened::Seen(Box::new(seen)));
                }
                Order::Writes(round) => {
                    // They may be written already, during a lesson.
                    self.writes_theirs(round);
                }
                Order::PutBack(Replaced { window, before, after }) => {
                    self.machine.give_way();
                    let there = self.machine.select(window, &after)
                        && self.desk().front.is_some_and(|front| front.id == window);
                    let back = there && self.machine.write(&before).is_ok();
                    self.tell(Happened::PutBack(back));
                }
                Order::Begin(request) => {
                    self.unsure();
                    self.leave.begin(&request);
                    self.agreed = None;
                    self.rounds = 0;
                    self.same = 0;
                    self.before.clear();
                    self.wrote = false;
                    self.batch = Batch::default();
                    self.left.clear();
                    self.agreed_to.clear();
                    self.no = false;
                    self.looker.choose(None);
                    self.drawings.clear();
                    self.watch(true);
                }
                Order::Join(request) => {
                    self.leave.begin(&request);
                    self.agreed = None;
                    self.rounds = 0;
                    self.same = 0;
                    self.no = false;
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
                Order::Manners(manners) => {
                    // Another picture may be wanted of the same screen.
                    if manners != self.manners {
                        self.looked = None;
                    }
                    self.manners = manners;
                }
                Order::Clear => self.drawings.clear(),
                Order::Rest => {
                    self.puts_down();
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
                Order::Anew => {
                    self.refused.clear();
                    self.agreed_to.clear();
                    self.no = false;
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
            // The hand that pressed Yes leaves by itself.
            let answers = self.answered.is_some_and(|when| when.elapsed() < ANSWERS);
            self.yields(busy && !answers);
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
        self.still = None;
        if acts {
            (self.before_it, self.lit) = (None, None);
        }
        let done = self.step(step.clone(), round);
        if acts {
            self.acted = Some(Instant::now());
        }
        match done {
            Ok(()) => {
                self.batch.acted |= acts;
                self.batch.steps.push(told);
                self.tell(Happened::Did(self.batch.steps.len()));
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
        self.allows(&step, round)?;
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
                self.click(area, element, button, times, &held, round)?;
            }
            Step::Teach(at, lesson) => self.teach(at, lesson, round)?,
            Step::Hover(at) => {
                let (area, _) = self.find(at)?;
                self.tell(Happened::Doing(Doing::Moving));
                self.go_and_see(area.middle(), Some(area), round)?;
                if let Err(why) = self.machine.hover(area.middle()) {
                    self.bring_up(why, round)?;
                    self.machine.hover(area.middle())?;
                }
                self.wait(Duration::from_millis(250), round)?;
            }
            Step::Drag(from, to) => {
                let ((from, _), (target, onto)) = (self.find(from)?, self.find(to)?);
                self.tell(Happened::Doing(Doing::Moving));
                let onto = self.machine.element_at(target.middle()).or(onto);
                if let Some(onto) = onto
                    && is_bin(&onto.name)
                {
                    self.ask(Question::Press(onto.name, self.program()), round)?;
                }
                self.drag(from, target, round)?;
            }
            Step::Scroll { at, way, by } => {
                let at = match at {
                    Some(at) => self.find(at)?.0.middle(),
                    None => self.middle_of_front(),
                };
                self.tell(Happened::Doing(Doing::Scrolling));
                self.go(at, None, round)?;
                self.scroll(at, way, i32::from(by), round)?;
            }
            Step::Type(text) => {
                let before = self.selected_by_them();
                self.write(&text, Step::Type, round)?;
                if let Some((window, before)) = before {
                    self.theirs = None;
                    self.tell(Happened::Replaced(Replaced { window, before, after: text }));
                }
            }
            Step::Set(at, text) => self.fill(at, &text, round)?,
            Step::Keys(chords) => {
                self.tell(Happened::Doing(Doing::Keys));
                // Nothing was done since the agent looked, most often.
                self.before_it = if self.batch.acted {
                    self.seen_now().map(|taken| taken.0)
                } else {
                    self.trace.clone()
                };
                self.machine.give_way();
                self.line = None;
                // Letters may be those of a command.
                if chords.iter().any(|chord| writes(chord).is_some() || pastes(chord)) {
                    self.follow(&self.desk());
                }
                for (at, chord) in chords.iter().enumerate() {
                    let ready = self
                        .wait_for_the_user(round)
                        .and_then(|()| self.ask_to_key(chord, round))
                        .and_then(|()| self.press_key(chord, round));
                    match ready {
                        Err(Not::Aside(_)) if at > 0 => {
                            return Err(Not::Aside(Some(Step::Keys(chords[at..].to_vec()))));
                        }
                        ready => ready?,
                    }
                    self.edits(chord);
                    self.wait(Duration::from_millis(35), round)?;
                }
            }
            Step::Open(what) => self.open(&what, round)?,
            Step::Window(handling, title) => self.handle(handling, title.as_deref(), round)?,
            Step::Wait(time) => {
                self.tell(Happened::Doing(Doing::Waiting));
                self.wait_for_what_comes(time, round)?;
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
                let (area, about) = self.find(at)?;
                self.draw(
                    match what {
                        Drawn::Circle => Shape::Circle(area),
                        Drawn::Box => Shape::Box(area),
                        Drawn::Highlight => Shape::Highlight(area),
                        Drawn::Arrow => Shape::Arrow(area),
                    },
                    text,
                    color,
                    about,
                );
            }
            Step::Note { text, at, color } => {
                let (beside, about) = at.map(|at| self.find(at)).transpose()?.unzip();
                self.draw(Shape::Note(beside), text, color, about.flatten());
            }
            Step::Path(points, color) => {
                let mut path = Vec::with_capacity(points.len());
                for (x, y) in points {
                    path.push(self.find(Target::Place(x, y))?.0.middle());
                }
                self.draw(Shape::Path(path), String::new(), color, None);
            }
            Step::Clear => self.drawings.clear(),
            // Its steps are taken one by one.
            Step::Continue => {}
            // The conversation does these.
            Step::Own(_) | Step::Notes | Step::Jot(_) => {}
            Step::Done => self.batch.done = true,
            Step::Wrong(_, why) => return failed(why),
        }
        Ok(())
    }

    fn click(
        &mut self,
        area: Area,
        element: Option<Element>,
        button: Button,
        times: u8,
        held: &[Modifier],
        round: u64,
    ) -> Result<(), Not> {
        let name = element.as_ref().map(|e| e.name.clone()).unwrap_or_default();
        self.tell(Happened::Doing(Doing::Pressing(harmless(&name, 40))));
        let judged = if button == Button::Left {
            let seen = element.as_ref().or_else(|| self.words_near(area.middle()));
            Some(self.ask_to_press(area, seen.cloned().as_ref(), round)?)
        } else {
            None
        };
        self.go_and_see(area.middle(), Some(area), round)?;
        self.wait_for_the_user(round)?;
        if let Some(judged) = &judged {
            self.is_still_there(judged)?;
        }
        self.tell(Happened::Pressed);
        self.unsure();
        if let Err(why) = self.machine.press(area.middle(), button, times, held) {
            self.bring_up(why, round)?;
            if let Some(judged) = &judged {
                self.is_still_there(judged)?;
            }
            self.machine.press(area.middle(), button, times, held)?;
        }
        self.pressed = Some(Instant::now());
        self.lit = element.filter(|element| matches!(element.role, "button" | "link" | "menu item")).map(|_| area);
        Ok(())
    }

    fn find(&self, target: Target) -> Result<(Area, Option<Element>), Not> {
        let Some(view) = &self.view else {
            return failed("the screen wasn't seen yet: /look first");
        };
        if view.is_blind() {
            return failed("you haven't seen what is there: /look first");
        }
        let (area, element) = view.find(target)?;
        if let Some(element) = element
            && !element.enabled
            && matches!(target, Target::Element(_))
        {
            return failed("it is disabled: do first what enables it");
        }
        Ok((area, element.cloned()))
    }

    fn front(&self) -> Option<Frame> {
        self.machine.frames().into_iter().find(|frame| !frame.minimised)
    }

    fn program(&self) -> String {
        self.front().map(|front| front.program).unwrap_or_default()
    }

    /// Where the keyboard is, and what becomes of what it writes.
    fn desk(&self) -> Desk {
        let mut desk = Desk {
            front: self.front(),
            focused: self.machine.focused(),
            runs: Runs::No,
        };
        let (place, focused) = (desk.place(), desk.focused.as_ref());
        desk.runs = if risk::runs_what_is_written(place, focused) {
            Runs::Shell
        } else if risk::is_run_box(place, focused) {
            Runs::Box
        } else if risk::may_run(place, focused) {
            Runs::Perhaps
        } else {
            Runs::No
        };
        desk
    }

    /// The words read in the picture of the window that `at` is beside: a button
    /// is larger than what is written on it.
    fn words_near(&self, at: Point) -> Option<&Element> {
        let words = self.view.as_ref()?.elements.iter().map(|one| &one.element);
        words
            .filter(|one| one.role == crate::reading::ROLE)
            .filter(|one| {
                let (tall, area) = (one.area.height, one.area);
                Area { x: area.x - 3 * tall, width: area.width + 6 * tall, ..around(area, tall) }.has(at)
            })
            .min_by_key(|one| {
                let middle = one.area.middle();
                (middle.x - at.x).abs() + 4 * (middle.y - at.y).abs()
            })
    }

    fn middle_of_front(&self) -> Point {
        match (self.front(), &self.view) {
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

    /// The same, and what the screen is like meanwhile is kept.
    fn go_and_see(&mut self, to: Point, onto: Option<Area>, round: u64) -> Result<(), Not> {
        let start = Instant::now();
        let from = self.pointer.unwrap_or_else(|| self.machine.pointer());
        let glide = self.manners.pace.glide(from, to);
        self.pointer = Some(to);
        self.tell(Happened::Pointer(to, glide, onto));
        self.before_it = self.seen_now().map(|taken| taken.0);
        self.wait(glide.saturating_sub(start.elapsed()), round)
    }

    /// Whether to go on with what takes a while: neither stopped, nor in the
    /// way of the user's hands. `moves` when moving the pointer is in the way
    /// too.
    fn goes_on(&self, began: u64, moves: bool, round: u64) -> bool {
        let hands = self.machine.hands();
        let moved = moves && hands.since.is_some_and(|since| since < 60);
        !self.notice_stop() && self.round() == round && hands.presses == began && !moved
    }

    fn drag(&mut self, from: Area, target: Area, round: u64) -> Result<(), Not> {
        // It is let go of where it was when they take the pointer, and done
        // again once they are done.
        for tried in 0..3 {
            self.go(from.middle(), Some(from), round)?;
            self.wait_for_the_user(round)?;
            self.tell(Happened::Pressed);
            self.unsure();
            let (from, to) = (from.middle(), target.middle());
            self.tell(Happened::Pointer(to, dragging::lasts(from, to), Some(target)));
            self.pointer = Some(to);
            let began = self.machine.hands().presses;
            let cut = Cell::new(false);
            let goes = || {
                let goes = self.goes_on(began, tried < 2, round);
                cut.set(cut.get() || !goes);
                goes
            };
            let dragged = self.machine.drag(from, to, &goes);
            if let Err(why) = dragged.clone()
                && why.is_of_the_front()
            {
                self.bring_up(why, round)?;
                continue;
            }
            if !cut.get() {
                return Ok(dragged?);
            }
            self.wait(Duration::ZERO, round)?;
        }
        failed("the user pressed something themselves meanwhile: see where they are now")
    }

    fn scroll(&mut self, at: Point, way: Way, by: i32, round: u64) -> Result<(), Not> {
        let (mut left, mut tried) = (by, 0);
        loop {
            self.wait_for_the_user(round)?;
            let (right, down) = match way {
                Way::Up => (0, -left),
                Way::Down => (0, left),
                Way::Left => (-left, 0),
                Way::Right => (left, 0),
            };
            let began = self.machine.hands().presses;
            // It is asked before each notch.
            let (notches, cut) = (Cell::new(0), Cell::new(false));
            let goes = || {
                let goes = self.goes_on(began, tried < 2, round);
                notches.set(notches.get() + i32::from(goes));
                cut.set(cut.get() || !goes);
                goes
            };
            let scrolled = self.machine.scroll(at, right, down, &goes);
            if let Err(why) = scrolled.clone()
                && why.is_of_the_front()
            {
                self.bring_up(why, round)?;
                continue;
            }
            if !cut.get() {
                return Ok(scrolled?);
            }
            self.wait(Duration::ZERO, round)?;
            left -= notches.get();
            tried += 1;
            if left <= 0 {
                return Ok(());
            }
        }
    }

    fn draw(&mut self, shape: Shape, text: String, color: Color, about: Option<Element>) {
        self.tell(Happened::Doing(Doing::Showing));
        self.drawn += 1;
        // A place in something large isn't that thing.
        let about = about.filter(|about| match &shape {
            Shape::Circle(area) | Shape::Box(area) | Shape::Highlight(area) | Shape::Arrow(area)
            | Shape::Note(Some(area)) => *area == about.area,
            Shape::Note(None) | Shape::Path(_) => false,
        });
        self.drawings.draw(Mark { id: self.drawn, shape, text, color }, about);
    }

    /// Asks the user, unless they said yes to just that, or asked for it
    /// themselves: whether they were asked.
    fn ask(&mut self, question: Question, round: u64) -> Result<bool, Not> {
        if !self.manners.asks {
            return Ok(false);
        }
        let covered = self.agreed.as_deref().is_some_and(|allowed| match &question {
            Question::Press(name, _) => risk::covers(allowed, name),
            Question::Beside(around, _) => risk::agreed(allowed, around),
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
            return Ok(false);
        }
        if self.leave.takes(&question) {
            log::info!("screen: not asked, the user asked for it");
            return Ok(false);
        }
        self.asked(question, round)?;
        // What they pressed to answer, or meanwhile, isn't in the way of the
        // steps: what these act on is looked at again.
        self.answered = Some(Instant::now());
        self.batch.presses = None;
        self.wait_for_the_user(round)?;
        Ok(true)
    }

    /// Asks before what the keyboard does in `desk`: a yes is for there.
    fn ask_at(&mut self, desk: &Desk, question: Question, round: u64) -> Result<(), Not> {
        if self.ask(question, round)? {
            self.machine.give_way();
            if !self.desk().is_still(desk) {
                return failed(
                    "the keyboard went elsewhere while the user answered: see where it is now",
                );
            }
        }
        Ok(())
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
                Question::Beside(..) => "before a button without a name",
                Question::Agree(..) => "before agreeing to a warning",
                Question::Send(_) => "before a key that sends",
                Question::DeleteForGood => "before deleting for good",
                Question::Command(_) => "before a command",
                Question::Password => "before a password",
                Question::Run(_) => "before running a file",
                Question::Front(_) => "before bringing its window up",
                Question::Allow(Need::Screen, _) => "to see the screen",
                Question::Allow(..) => "to use the windows",
                Question::StartAgain => "before starting again",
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

    /// What failed for `why` can be done again once this is: it was refused for
    /// the window being behind the user's, and they let it come up.
    fn bring_up(&mut self, why: Trouble, round: u64) -> Result<(), Not> {
        if !why.is_of_the_front() {
            return Err(Not::Failed(why));
        }
        // The window itself is behind what it asks.
        let title = self.machine.frames().pop().map(|own| own.title).unwrap_or_default();
        match self.asked(Question::Front(title), round) {
            Err(Not::Failed(_)) => {
                return failed(
                    "it needs the window in front, and the user keeps it behind for now: do what is left another way, or say what it waits for",
                );
            }
            answered => answered?,
        }
        self.answered = Some(Instant::now());
        self.batch.presses = None;
        self.machine.comes_up()?;
        self.wait_for_the_user(round)
    }

    fn press_key(&mut self, chord: &Chord, round: u64) -> Result<(), Not> {
        if let Err(why) = self.machine.key(chord) {
            self.bring_up(why, round)?;
            self.machine.key(chord)?;
        }
        Ok(())
    }

    /// The name of `element` when pressing it is asked about, where it is.
    fn commits(&self, element: &Element) -> Option<String> {
        // Where it is only ever makes it harmless.
        risk::commits(element, self.wrote, Place::default())?;
        let front = self.front();
        let place = front.as_ref().map_or(Place::default(), |front| Place {
            program: &front.program,
            title: &front.title,
        });
        risk::commits(element, self.wrote, place)
    }

    /// Asks before a press that sends, pays, deletes, or agrees to it.
    fn ask_to_press(
        &mut self,
        at: Area,
        seen: Option<&Element>,
        round: u64,
    ) -> Result<Judged, Not> {
        // What is there now: a button may have taken the place of another.
        let there = self.machine.element_at(at.middle());
        let mut judged = Judged { at, there, agreed: None, bare: None };
        let name = [judged.there.as_ref(), seen]
            .into_iter()
            .flatten()
            .find_map(|element| self.commits(element));
        if let Some(name) = name {
            let looks = self.machine.pixels(at).ok();
            self.ask(Question::Press(name.clone(), self.program()), round)?;
            self.wrote = false;
            judged.agreed = Some((name, looks));
            return Ok(judged);
        }
        if let Some(element) = judged.there.as_ref().or(seen)
            && let Some(warning) = self.warned(element)
        {
            let looks = self.machine.pixels(at).ok();
            self.ask(Question::Agree(element.name.clone(), warning), round)?;
            judged.agreed = Some((element.name.clone(), looks));
        } else if let Some(beside) = self.beside(at, judged.there.as_ref(), seen) {
            // Only its place can be shown of it.
            self.go(at.middle(), Some(at), round)?;
            let patch = around(at, PATCH);
            let looks = self.machine.pixels(patch).ok();
            self.ask(Question::Beside(beside, self.program()), round)?;
            judged.bare = looks.map(|looks| (patch, looks));
        }
        Ok(judged)
    }

    /// What is written beside `at`, when nothing there has a name and that says
    /// that it may pay, or close an account.
    fn beside(&self, at: Area, there: Option<&Element>, seen: Option<&Element>) -> Option<String> {
        if !self.manners.asks {
            return None;
        }
        let (view, front) = (self.view.as_ref()?, self.front()?);
        let size = |area: Area| i64::from(area.width) * i64::from(area.height);
        // A page, or what holds a part of it, has a name that isn't the button's.
        let holds = |one: &Element| one.role == "document" || size(one.area) * 8 > size(front.area);
        let middle = at.middle();
        // Nor is the amount it is under.
        let costs = |one: &Element| {
            one.role == crate::reading::ROLE
                && (risk::is_money(&one.name)
                    || risk::is_a_total(&one.name) && !one.area.has(middle))
        };
        let known = [there, seen].into_iter().flatten();
        for one in known.filter(|one| !holds(one) && !costs(one)) {
            let presses = matches!(one.role, "button" | "link" | "menu item" | "control" | "item");
            // What is written in, or chosen, commits to nothing.
            if !risk::words(&one.name).is_empty() || !presses {
                return None;
            }
        }
        let on = self.machine.displays().into_iter().find(|display| display.area.has(middle));
        let scale = on.map_or(1., |display| display.scale.max(0.5));
        let around: Vec<(i32, &str)> = view
            .elements
            .iter()
            .map(|one| &one.element)
            .filter(|one| !one.name.is_empty() && !holds(one))
            .map(|one| ((far(middle, one.area) as f32 / scale) as i32, one.name.as_str()))
            .collect();
        let place = Place { program: &front.program, title: &front.title };
        risk::beside(&around, place).map(|beside| harmless(&beside, 60))
    }

    /// Looks again at what is about to be pressed: a list that moved, or a
    /// page that was left while they answered, puts another thing there.
    fn is_still_there(&self, judged: &Judged) -> Result<(), Not> {
        // Nothing says what is there: it looks the same, or it isn't.
        if let Some((patch, looks)) = &judged.bare
            && self.machine.pixels(*patch).is_ok_and(|now| looks_another(looks, &now))
        {
            return failed("something else took its place meanwhile: see what is there now");
        }
        let now = self.machine.element_at(judged.at.middle());
        let is = |element: &Element, name: &str| risk::words(&element.name) == risk::words(name);
        let another = match (&judged.there, &now, &judged.agreed) {
            (Some(there), Some(now), _) if there.role == now.role && is(now, &there.name) => false,
            (_, Some(now), Some((name, _))) if judged.there.is_some() || !now.name.is_empty() => {
                !is(now, name)
            }
            // Nothing says what is there: it looks the same, or it isn't.
            (_, _, Some((_, looks))) => looks.as_ref().is_some_and(|looks| {
                self.machine.pixels(judged.at).is_ok_and(|now| looks_another(looks, &now))
            }),
            // It wasn't asked about: it matters only if it has to be.
            (_, Some(now), None) => self.commits(now).is_some() || self.warned(now).is_some(),
            (_, None, None) => false,
        };
        if another {
            return failed("something else took its place meanwhile: see what is there now");
        }
        Ok(())
    }

    /// The warning that `element` only agrees with.
    fn warned(&self, element: &Element) -> Option<String> {
        if !self.manners.asks || !risk::agrees(element) {
            return None;
        }
        let front = self.front()?;
        let mut said = format!("{}\n{}", front.title, self.machine.text(front.id));
        // A window that says nothing of itself was read in its picture.
        for one in self.view.iter().flat_map(|view| &view.elements) {
            if one.element.role == crate::reading::ROLE {
                let _ = write!(said, "\n{}", one.element.name);
            }
        }
        risk::warning(&said, &element.name).map(|warning| harmless(&warning, 120))
    }

    /// Asks before a key that sends, or presses what does.
    fn ask_to_key(&mut self, chord: &Chord, round: u64) -> Result<(), Not> {
        let alone = chord.held.is_empty();
        let matters = match chord.key {
            Key::Enter | Key::Space => true,
            Key::Delete | Key::Backspace => !alone,
            // Those of the shortcuts that send, or end a line.
            Key::Writes(letter) => !alone && "sdmjo".contains(letter.to_ascii_lowercase()),
            _ => false,
        };
        if !matters {
            return Ok(());
        }
        let desk = self.desk();
        if desk.runs != Runs::No && risk::ends_a_line(chord) {
            self.follow(&desk);
            return self.ask_to_run(&desk, "", round);
        }
        let (place, focused) = (desk.place(), desk.focused.as_ref());
        match risk::shortcut(chord, place, focused) {
            Some(Keys::Send) => return self.ask_at(&desk, Question::Send(desk.program()), round),
            Some(Keys::DeleteForGood) => return self.ask_at(&desk, Question::DeleteForGood, round),
            None => {}
        }
        let enter = chord.key == Key::Enter;
        if !alone || !enter && chord.key != Key::Space {
            return Ok(());
        }
        // A button that has the keyboard is pressed, even in a conversation.
        if let Some(focused) = focused {
            if let Some(name) = self.commits(focused) {
                return self.ask_at(&desk, Question::Press(name, desk.program()), round);
            }
            if let Some(warning) = self.warned(focused) {
                return self.ask_at(&desk, Question::Agree(focused.name.clone(), warning), round);
            }
            if matches!(focused.role, "button" | "link" | "checkbox" | "menu item" | "tab" | "option") {
                return Ok(());
            }
        }
        if !enter {
            return Ok(());
        }
        if risk::sends_with_enter(place, focused) {
            return self.ask_at(&desk, Question::Send(desk.program()), round);
        }
        // Enter in the field of a card presses the button that pays below it,
        // and where a name is written to confirm it, the one that deletes.
        if let Some(focused) = focused
            && matches!(focused.role, "field" | "number field")
            && !risk::looks_for(focused)
            && let Some(view) = &self.view
            && let Some(does) = view.elements.iter().map(|numbered| &numbered.element).find(|one| {
                one.role == "button"
                    && one.enabled
                    && (risk::pays_now(&one.name) || risk::confirms(focused) && risk::deletes(&one.name))
            })
        {
            let question = Question::Press(does.name.clone(), desk.program());
            return self.ask_at(&desk, question, round);
        }
        Ok(())
    }

    /// The window of `desk` is where the keyboard writes: what it writes there
    /// is known from now on, if it may be run.
    fn follow(&mut self, desk: &Desk) {
        self.line = desk.front.as_ref().map(|front| front.id).filter(|_| desk.runs != Runs::No);
        if let Some(id) = self.line {
            let presses = self.machine.hands().presses;
            let line = self.lines.entry(id).or_insert_with(|| Line { presses, ..Line::default() });
            line.sure &= line.presses == presses;
            line.presses = presses;
        }
    }

    /// Nothing tells any longer what else is on the lines written.
    fn unsure(&mut self) {
        self.lines.values_mut().for_each(|line| line.sure = false);
    }

    /// What `chord`, once pressed, does to the line being written.
    fn edits(&mut self, chord: &Chord) {
        let Some(line) = self.line.and_then(|id| self.lines.get_mut(&id)) else {
            return;
        };
        if let Some(letter) = writes(chord) {
            line.text.push(letter);
            return;
        }
        let controls = |letter: char| {
            chord.held == [Modifier::Control] && chord.key == Key::Writes(letter)
        };
        if risk::ends_a_line(chord) || controls('c') {
            *line = Line { sure: true, presses: line.presses, ..Line::default() };
        } else if chord.key == Key::Backspace && chord.held.is_empty() {
            line.text.pop();
        } else {
            line.sure = false;
            line.pasted |= pastes(chord);
        }
    }

    /// Asks before what is on the line of `desk` is run, once `more` is
    /// written after it. Without a line in it, Enter is what comes next.
    fn ask_to_run(&mut self, desk: &Desk, more: &str, round: u64) -> Result<(), Not> {
        if !self.manners.asks {
            return Ok(());
        }
        let line = self.line.and_then(|id| self.lines.get(&id)).cloned().unwrap_or_default();
        let whole = format!("{}{more}", line.text);
        // What isn't ended yet waits for its Enter.
        let ran = match whole.rsplit_once('\n') {
            Some((ran, _)) => ran,
            None => &whole,
        };
        let asks = |line: &str| match desk.runs {
            Runs::Shell => !risk::only_looks(line),
            Runs::Box => risk::run_box_asks(line),
            Runs::Perhaps => risk::is_plainly_a_command(line),
            Runs::No => false,
        };
        let mut lines = ran.lines().filter(|line| !line.trim().is_empty());
        let mut asked = lines.any(asks).then(|| ran.trim().to_string());
        if asked.is_none() && !line.sure && desk.runs == Runs::Shell {
            // Something else may be there: a command of before, or the user's.
            let shown = desk.front.as_ref().map(|front| self.machine.text(front.id)).unwrap_or_default();
            let there = risk::last_command(&shown);
            let last = || shown.lines().rfind(|line| !line.trim().is_empty()).unwrap_or_default().trim();
            asked = match there {
                Some(command) if command.is_empty() => None,
                Some(command) => asks(&command).then_some(command),
                None => line.pasted.then(|| last().to_string()),
            };
        }
        match asked {
            Some(command) => self.ask_at(desk, Question::Command(command), round),
            None => Ok(()),
        }
    }

    /// Writes the words of theirs that wait to be. Whether any did.
    fn writes_theirs(&mut self, round: u64) -> bool {
        let Some(text) = lock(&self.shared.words).pop_front() else { return false };
        // The steps under way go on after it.
        let batch = std::mem::take(&mut self.batch);
        let wrote = self.writes(&text, round);
        self.batch = batch;
        self.tell(Happened::Wrote(wrote));
        true
    }

    /// Writes the user's own `text` where their cursor is.
    fn writes(&mut self, text: &str, round: u64) -> Wrote {
        match self.needs(Need::Acting, Without::Writing, round) {
            Ok(()) => {}
            Err(Not::Failed(_)) => return Wrote::Refused,
            Err(_) => return Wrote::Not,
        }
        self.machine.give_way();
        let desk = self.desk();
        let there = desk.front.as_ref().and_then(|front| self.machine.selected(front.id));
        let role = desk.focused.as_ref().map(|focused| focused.role);
        // Elsewhere, letters are the shortcuts of the application.
        let can = there.is_some_and(|there| there.writes)
            || desk.runs != Runs::No
            || role.is_none_or(|role| matches!(role, "field" | "list box" | "number field"));
        if desk.front.is_none() || !can {
            return Wrote::Nowhere;
        }
        let watching = self.watching;
        self.watch(true);
        let wrote = self.write(text, Step::Type, round);
        self.watch(watching);
        match wrote {
            Ok(()) => Wrote::Whole,
            Err(Not::Failed(why)) => {
                log::info!("screen: their words weren't all written: {why}");
                Wrote::Not
            }
            Err(_) => Wrote::Not,
        }
    }

    /// What the user had selected when they asked, and the window it is in,
    /// when it is what will be written over.
    fn selected_by_them(&self) -> Option<(isize, String)> {
        let theirs = self.theirs.as_ref()?;
        let front = self.machine.frames().into_iter().find(|frame| !frame.minimised)?.id;
        let now = self.machine.selected(front)?;
        // One as long may go on after what was read.
        let whole = now.text.chars().count() < SELECTED;
        (now.writes && now.text == *theirs && whole).then_some((front, now.text))
    }

    /// Writes `text` where the keyboard is. `rest` makes a step of what is
    /// left of it.
    fn write(&mut self, text: &str, rest: impl Fn(String) -> Step, round: u64) -> Result<(), Not> {
        self.tell(Happened::Doing(Doing::Writing));
        self.machine.give_way();
        let desk = self.desk();
        if desk.focused.as_ref().is_some_and(|focused| focused.value.contains("a password")) {
            self.ask_at(&desk, Question::Password, round)?;
        }
        self.follow(&desk);
        if text.contains('\n') {
            if desk.runs != Runs::No {
                self.ask_to_run(&desk, text, round)?;
            } else if risk::sends_with_enter(desk.place(), desk.focused.as_ref()) {
                self.ask_at(&desk, Question::Send(desk.program()), round)?;
            }
        }
        self.wait_for_the_user(round)?;
        let began = self.machine.hands().presses;
        let pieces = pieces(text);
        let mut written = 0;
        for piece in &pieces {
            if written > 0 && !self.goes_on(began, false, round) {
                self.wait(Duration::ZERO, round)?;
                return failed(format!(
                    "the user pressed something themselves meanwhile: only its first {written} characters were written",
                ));
            }
            if written > 0 && self.aside() {
                return Err(Not::Aside(Some(rest(pieces.concat().chars().skip(written).collect()))));
            }
            if let Err(why) = self.machine.write(piece) {
                match self.bring_up(why, round) {
                    Err(Not::Aside(_)) if written > 0 => {
                        return Err(Not::Aside(Some(rest(pieces.concat().chars().skip(written).collect()))));
                    }
                    brought => brought?,
                }
                self.machine.write(piece)?;
            }
            self.wrote = true;
            written += piece.chars().count();
            if let Some(line) = self.line.and_then(|id| self.lines.get_mut(&id)) {
                match piece.rsplit_once('\n') {
                    Some((_, last)) => {
                        *line = Line {
                            text: last.into(),
                            sure: true,
                            presses: line.presses,
                            pasted: false,
                        };
                    }
                    None => line.text.push_str(piece),
                }
            }
        }
        self.wait(Duration::from_millis(40), round)
    }

    fn fill(&mut self, at: Target, text: &str, round: u64) -> Result<(), Not> {
        let (area, element) = self.find(at)?;
        if let Some(element) = &element
            && matches!(element.role, "button" | "link" | "checkbox" | "menu item" | "tab" | "option")
        {
            return failed(format!("it is a {}, not a field", element.role));
        }
        let name = element.as_ref().map(|element| harmless(&element.name, 40));
        self.tell(Happened::Doing(name.filter(|name| !name.is_empty()).map_or(Doing::Writing, Doing::Filling)));
        self.go(area.middle(), Some(area), round)?;
        self.wait_for_the_user(round)?;
        // What took its place isn't pressed.
        if let Some(there) = self.machine.element_at(area.middle())
            && (matches!(there.role, "button" | "link" | "checkbox" | "menu item" | "tab" | "option")
                && element.as_ref().is_none_or(|element| element.role != "words")
                || self.commits(&there).is_some())
        {
            return failed(format!("there is a {} in its place now: see where it went", there.role));
        }
        self.tell(Happened::Pressed);
        self.unsure();
        if let Err(why) = self.machine.press(area.middle(), Button::Left, 1, &[]) {
            self.bring_up(why, round)?;
            self.machine.press(area.middle(), Button::Left, 1, &[])?;
        }
        self.wait(Duration::from_millis(90), round)?;
        if element.is_some_and(|element| element.role == "list box") && self.desk().runs == Runs::No {
            // What is written there chooses, once it is open.
            if let Err(why) = self.machine.write(text) {
                self.bring_up(why, round)?;
                self.machine.write(text)?;
            }
            self.wait(Duration::from_millis(90), round)?;
            return self.press_key(
                &Chord {
                    held: Vec::new(),
                    key: Key::Enter,
                },
                round,
            );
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
        self.press_key(
            &Chord {
                held: vec![COMMAND],
                key: Key::Writes('a'),
            },
            round,
        )?;
        self.wait(Duration::from_millis(30), round)?;
        if text.is_empty() {
            return self.press_key(
                &Chord {
                    held: Vec::new(),
                    key: Key::Backspace,
                },
                round,
            );
        }
        self.write(text, Step::Type, round)
    }

    fn open(&mut self, what: &str, round: u64) -> Result<(), Not> {
        let what = what.trim();
        self.tell(Happened::Doing(Doing::Opening(harmless(what, 40))));
        let is_there = std::path::Path::new(what).exists();
        if risk::runs_when_opened(what) {
            self.ask(Question::Run(what.to_string()), round)?;
        }
        let what = if is_there {
            what.to_string()
        } else {
            risk::as_address(what).unwrap_or_else(|| what.to_string())
        };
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
            Some(title) => crate::machine::named(&frames, title),
        };
        let Some(frame) = found else {
            return failed("there is no such window: go by the titles given with the screen");
        };
        let id = frame.id;
        if let Err(why) = self.machine.handle(id, handling) {
            self.bring_up(why, round)?;
            self.machine.handle(id, handling)?;
        }
        self.wait(Duration::from_millis(120), round)
    }

    /// What is on the screen now, with what tells a change.
    fn sampled(&self, area: Area) -> Option<(Trace, Pixels)> {
        let pixels = self.machine.pixels(area).ok()?;
        Some((Trace::of(area, &pixels), pixels))
    }

    /// The same, of the screen the agent looks at.
    fn seen_now(&self) -> Option<(Trace, Pixels)> {
        self.sampled(self.view.as_ref()?.sight.area)
    }

    /// Watches the screen for what comes, that wasn't in `before`.
    fn watching(&self, before: Trace, now: Trace) -> Watching {
        let front = self.front();
        let caret = match &front {
            Some(front) if risk::is_terminal(&front.program) => BLOCK,
            _ => CARET,
        };
        let within = front.map_or(now.print.area(), |front| front.area);
        Watching::new(before, now, within, caret)
    }

    /// Waits for what the last step does, for no longer than `time`: until the
    /// screen changed and is still again.
    fn wait_for_what_comes(&mut self, time: Duration, round: u64) -> Result<(), Not> {
        let until = Instant::now() + time;
        let now = if time < LONG { self.seen_now() } else { None };
        let Some((now, _)) = now else { return self.wait(time, round) };
        let before = self.before_it.take().unwrap_or_else(|| now.clone());
        let mut watching = self.watching(before, now);
        // What says that more is to come is asked for once each time.
        let mut told = false;
        loop {
            let left = until.saturating_duration_since(Instant::now());
            self.wait(left.min(Duration::from_millis(50)), round)?;
            if left <= Duration::from_millis(50) {
                return Ok(());
            }
            let Some((now, pixels)) = self.seen_now() else { continue };
            watching.sees(now.clone());
            let enough = match watching.change() {
                Some(Change::Large) => ENDS,
                Some(Change::Small(_)) => ENDS_SMALL,
                None => continue,
            };
            if watching.dead() < enough {
                told = false;
            } else if !told && !watching.is_blank() {
                told = true;
                if !self.is_loading() {
                    self.still = Some((Instant::now(), now, pixels));
                    return Ok(());
                }
            }
        }
    }

    /// Whether the window in front says that what it shows isn't there yet.
    fn is_loading(&self) -> bool {
        const SAID: [&str; 14] = [
            "loading", "please wait", "one moment", "connecting", "signing in", "searching",
            "chargement", "patientez", "veuillez patienter", "un instant", "connexion en cours",
            "recherche en cours", "wird geladen", "cargando",
        ];
        let Some(front) = self.front() else { return false };
        let says = |text: &str| {
            let text = text.trim().to_lowercase();
            text.chars().count() < 60 && SAID.iter().any(|said| text.starts_with(said))
        };
        says(&front.title) || self.machine.elements(front.id, front.area).iter().any(|one| says(&one.name))
    }

    /// Waits for what the steps changed to be there, and to stop moving. Also
    /// says whether anything changed.
    fn settle(&mut self, opened: bool, round: u64) -> Result<Option<(bool, Trace, Pixels)>, Not> {
        let Some(area) = self.view.as_ref().map(|view| view.sight.area) else {
            return Ok(None);
        };
        // A wait has just seen to it.
        if let Some((when, trace, pixels)) = self.still.take()
            && when.elapsed() < Duration::from_millis(120)
        {
            return Ok(Some((true, trace, pixels)));
        }
        let most = if opened { SETTLES * 2 } else { SETTLES };
        // What opens draws itself in several times.
        let mut stills = if opened { 3 } else { 1 };
        // Some of it went by in a wait.
        let start = self.acted.unwrap_or_else(Instant::now);
        self.wait(Duration::from_millis(80).saturating_sub(start.elapsed()), round)?;
        let Some((now, pixels)) = self.sampled(area) else { return Ok(None) };
        let before = self.trace.clone().unwrap_or_else(|| now.clone());
        let known = self.trace.is_some();
        let mut watching = self.watching(before, now.clone());
        let mut last = (now, pixels);
        loop {
            if start.elapsed() >= most {
                return Ok(Some((!known || watching.change().is_some(), last.0, last.1)));
            }
            self.wait(Duration::from_millis(50), round)?;
            let Some(now) = self.sampled(area) else { return Ok(None) };
            watching.sees(now.0.clone());
            last = now;
            let there = match watching.change() {
                Some(Change::Large) if watching.is_steady() => {
                    stills -= 1;
                    stills == 0
                }
                Some(Change::Small(part)) if !opened => {
                    // It is told by squares, that go a little beyond it.
                    let lit = self.lit.is_some_and(|lit| part.within(around(lit, 16)) == Some(part));
                    watching.still() >= if lit { LIT } else { LASTS }
                }
                _ => false,
            };
            if there {
                return Ok(Some((true, last.0, last.1)));
            }
        }
    }

    /// Looks at the screen, unless it is as when it was last looked at and the
    /// agent wasn't given that yet.
    fn look_again(&mut self) -> Done<View> {
        /// What a window says of itself may change where nothing is seen to.
        const FRESH: Duration = Duration::from_secs(20);
        let start = Instant::now();
        let kept = self.view.as_ref().filter(|view| {
            view.taken.elapsed() < FRESH
                // More of it may be seen now.
                && view.allowed == self.allowed()
                && view.part.is_none()
                // One that said nothing may only have begun to.
                && !view.elements.is_empty()
                && self.looked.as_ref().is_some_and(|looked| looked.taken == view.taken)
                && self.looker.area(&*self.machine) == Some(view.sight.area)
        });
        let Some(kept) = kept.cloned() else { return self.look(Look::Again, None) };
        let taken = self.sampled(kept.sight.area);
        let same = taken.as_ref().zip(self.trace.as_ref()).is_some_and(|(now, was)| now.0.print == was.print);
        let (front, others): (Vec<Frame>, Vec<Frame>) =
            self.machine.frames().into_iter().partition(|frame| {
                kept.front.as_ref().is_some_and(|front| front.id == frame.id)
            });
        if !same || front.first() != kept.front.as_ref() || others != kept.others {
            return self.look(Look::Again, taken);
        }
        // A cursor that moved is little to see.
        let selected = kept.front.as_ref().and_then(|front| self.machine.selected(front.id));
        let view = View { pointer: self.machine.pointer(), selected, silent: self.machine.silent(), ..kept };
        log::info!("screen: as it was, seen again in {:?}", start.elapsed());
        self.view = Some(view.clone());
        Ok(view)
    }

    fn look(
        &mut self,
        look: Look,
        taken: Option<(Trace, Pixels)>,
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
        let (mut trace, pixels) = taken.unzip();
        let closer = matches!(look, Look::Closer(..)) && pictures;
        let mut print: Option<Arc<Print>> = trace.as_ref().map(|trace| trace.print.clone());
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
            (trace, print) = (None, None);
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
        view.allowed = self.allowed();
        view.news = news;
        let window = view.front.as_ref().map(|front| front.id);
        view.known = self.given.lines(window);
        view.words_known = self.given.has(window, view.words.as_ref());
        self.trace = trace.or_else(|| self.sampled(view.sight.area).map(|taken| taken.0));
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
        if self.left.is_empty() {
            // The step it was for isn't to be done any more.
            self.puts_down();
        }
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
        let settled = if batch.acted {
            self.settle(batch.opened, round).ok()?
        } else {
            None
        };
        let changed = match &settled {
            Some((changed, ..)) => *changed,
            None if batch.acted && self.goes_by_words() => {
                self.settles_in_words(batch.opened, round).ok()?
            }
            None => true,
        };
        let taken = settled.map(|(_, trace, pixels)| (trace, pixels));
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
            Ok(mut view) => {
                // One that asks to see it isn't told that it knows.
                view.words_known &= batch.look.is_none();
                if read.is_some() {
                    view.words = None;
                }
                view
            }
            Err(why) => {
                // It can't go on without seeing.
                log::warn!("screen: {why}");
                return Some(Outcome {
                    next: None,
                    lost: true,
                });
            }
        };
        let unchanged = batch.acted && batch.failed.is_none() && !changed;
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

/// How far `at` is from `area`, across or down: none when it is in it.
fn far(at: Point, area: Area) -> i32 {
    let across = (area.x - at.x).max(at.x - area.x - area.width);
    let down = (area.y - at.y).max(at.y - area.y - area.height);
    across.max(down).max(0)
}

/// `area`, with this much more on each side.
fn around(area: Area, more: i32) -> Area {
    Area {
        x: area.x - more,
        y: area.y - more,
        width: area.width + 2 * more,
        height: area.height + 2 * more,
    }
}

/// The letter `chord` writes on a line.
fn writes(chord: &Chord) -> Option<char> {
    match chord.key {
        _ if !chord.held.iter().all(|held| *held == Modifier::Shift) => None,
        Key::Writes(letter) if chord.held.is_empty() => Some(letter),
        Key::Writes(letter) => letter.to_uppercase().next(),
        Key::Space => Some(' '),
        _ => None,
    }
}

/// Whether `chord` puts on a line what isn't known: what was copied, or a
/// command of before.
fn pastes(chord: &Chord) -> bool {
    chord.held.is_empty() && chord.key == Key::Up
        || chord.held == [Modifier::Control] && chord.key == Key::Writes('p')
        || !chord.held.is_empty() && matches!(chord.key, Key::Writes('v' | 'V' | 'y' | 'r') | Key::Insert)
}

/// `text` in short pieces, for the user's hands to be looked at between them.
fn pieces(text: &str) -> Vec<String> {
    let letters: Vec<char> = text.replace("\r\n", "\n").chars().collect();
    letters.chunks(PIECE).map(|piece| piece.iter().collect()).collect()
}

/// Whether two pictures of the same place are of two different things. A
/// button that the pointer is over is a little lighter, and the same.
fn looks_another(one: &Pixels, other: &Pixels) -> bool {
    let (one, other) = (one.bytes.as_chunks::<4>().0, other.bytes.as_chunks::<4>().0);
    if one.len() != other.len() || one.is_empty() {
        return true;
    }
    let differing = one
        .iter()
        .zip(other)
        .filter(|(a, b)| a[..3].iter().zip(&b[..3]).any(|(a, b)| a.abs_diff(*b) > 40))
        .count();
    differing * 10 > one.len()
}

fn is_bin(name: &str) -> bool {
    risk::words(name)
        .iter()
        .any(|word| ["trash", "bin", "corbeille", "delete", "supprimer"].contains(&word.as_str()))
}

#[cfg(test)]
mod tests;
