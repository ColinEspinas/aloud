//! The bar over the other windows, the home of the ball: as wide as what
//! there is to say, it becomes the question itself, and folds back around
//! the next words.
//!
//! Its window is larger than what it shows, and keeps its size: what moves in
//! it moves by itself, without the window being drawn twice at two sizes.
//! Everywhere else in it, the pointer goes through to the windows under.
//!
//! It is held by any part of it, a button too, and goes where the hand does:
//! see [`place`] for where it then lands.

mod approval;
mod bar;
mod card;
mod escape;
mod folds;
mod landing;
mod learns;
mod one;
mod place;
mod row;
mod setup;
mod show;
mod written;

pub use self::escape::TWICE;
#[cfg(feature = "pictures")]
pub use self::landing::{Goal, Print};
use self::{
    bar::{Bar, Holds},
    card::Pieces,
    escape::Twice,
    folds::Folds,
    landing::Landing,
    place::{AROUND, Hold, Lands, Stand, TALL, WIDTH, Way},
    row::Row,
    show::{Card, End, Mark, Past, Seen, Show},
};
use crate::{
    awake::{Coming, Frames, over_the_others},
    ball::{Calls, Spot},
    home::Home,
    legible,
    motion::{How, Value},
    native::{self, Key, Native, Screen},
    orb::{Cast, Mood},
    saying::{Ink, Saying, Seen as InSight},
    window::{self, Page},
    words,
};
use conversation::{Command, Settings, Status, library::Of, settings::Place, talk::By, under_way::{Peek, What}};
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, Elevated as _, Icon, IconName, Kbd,
    TextArea, TextAreaEvent, Theme, elevation, focus, motion::mix, tokens,
};
use futures::{
    FutureExt as _, StreamExt as _,
    channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded},
};
use gpui::{
    AnyElement, App, AppContext as _, AvailableSpace, Bounds, BoxShadow, ContentMask, Context,
    CursorStyle, DispatchPhase, ElementId, Entity, FocusHandle, Focusable as _, FontWeight, Hsla,
    InteractiveElement as _, IntoElement,
    KeyDownEvent, MouseButton, MouseDownEvent, MouseUpEvent, ParentElement as _, Pixels,
    PlatformInput, Render, RenderImage, RenderOnce, Role, ScrollHandle, Size, accesskit::Live,
    StatefulInteractiveElement as _, Styled as _, Window,
    WindowBounds, WindowOptions, canvas, div, point,
    fill, prelude::FluentBuilder as _, px, size,
};
use screen::{
    machine::{Area, Point as Pixel},
    marks::Shape as Drawn,
};
use std::{
    cell::RefCell,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant, SystemTime},
};

/// Between the bar and the notes under it, or over it at the bottom of the
/// screen.
const UNDER: f32 = 8.;
/// How often it is looked at, and while the pointer is near.
const LOOK: Duration = Duration::from_millis(16);
const CLOSE_LOOK: Duration = Duration::from_millis(12);
/// While it is put away.
const AWAY_LOOK: Duration = Duration::from_millis(40);
/// Later than this, it is told in the log.
const LATE: Duration = Duration::from_millis(250);
/// How often the screens are looked at, in looks, and while it is held: one
/// may come or go.
const SCREENS: usize = 60;
const HELD_SCREENS: usize = 30;
/// The room kept around it in its window where that one is on one screen at a
/// time, while it goes from one to the other: the screen it is on is then the
/// one the window is on.
const SNUG: f32 = 120.;
/// Where nothing is, for a press to end there.
const NOWHERE: f32 = -10_000.;
/// How wide what is held to scroll is, at the right of it.
const SCROLLS: f32 = 12.;
/// How long the buttons stay once the pointer left.
const GRACE: Duration = Duration::from_millis(260);
/// How long the ball asks with all its heart.
const PATIENCE: Duration = Duration::from_secs(20);
/// From how far the ball sees the user's pointer, in its own widths.
const SIGHT: f32 = 16.;
/// Where it looks when someone else spoke, and for how long.
const UP: Spot = (0.4, -2.4);
const LOOKS_UP: Duration = Duration::from_secs(1);
/// What a question is about, around the tip of the pointer.
const ABOUT: (f32, f32) = (52., 18.);
/// The most room the title of a window takes in the bar.
const TITLE: f32 = 168.;

/// What a clock says at that instant: a picture's isn't the present one.
fn clock(now: Instant) -> SystemTime {
    let present = Instant::now();
    SystemTime::now() + now.saturating_duration_since(present) - present.saturating_duration_since(now)
}

/// Where the pill is on the screen it is on.
pub fn place(settings: &Settings) -> Place {
    place::rests(settings, &native::screens()).map_or(settings.place, |(_, place)| place)
}

/// Where the ball is on the desktop as the bar holds nothing else.
pub fn home(settings: &Settings, screens: &[Screen]) -> Option<Spot> {
    let (on, place) = place::rests(settings, screens)?;
    let Screen { scale, .. } = screens[on];
    let Stand { window, at, part } = Stand::rests(place, &screens[on], (WIDTH, TALL));
    let middle = |from: i32, at: f32, part: f32| {
        from as f32 + (at + (0.5 - part) * bar::HIGH) * scale
    };
    Some((middle(window.x, at.0, part.0), middle(window.y, at.1, part.1)))
}

/// Has it be at `place` of that screen.
pub fn puts(settings: &mut Settings, place: Place) {
    let screens = native::screens();
    match place::rests(settings, &screens) {
        Some((on, _)) => settings.puts(place, &screens[on].name()),
        None => settings.place = place,
    }
}

pub fn open(home: Entity<Home>, cx: &mut App) {
    let whole = size(px(WIDTH), px(TALL));
    let screen = cx
        .primary_display()
        .map(|display| display.visible_bounds())
        .unwrap_or_default();
    let place = point(
        screen.origin.x + (screen.size.width - whole.width) / 2.,
        screen.origin.y,
    );
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(place, whole))),
        // Shown once it is without a frame.
        show: !cfg!(any(windows, target_os = "macos")),
        ..over_the_others()
    };
    let opening = cx.open_window(options, |window, cx| {
        window.set_window_title(words::NAME);
        cx.new(|cx| Pill::new(home, window, cx))
    });
    cx.spawn(async move |cx| {
        let opened = opening.await.and_then(|window| {
            let any: gpui::AnyWindowHandle = window.into();
            let native = any.update(cx, |_, window, _| Native::of(window))?;
            let (pill, frames) = window.update(cx, |pill, _, cx| {
                (cx.weak_entity(), std::mem::replace(&mut pill.frames.1, unbounded().1))
            })?;
            Ok((any, native, pill, frames))
        });
        let (any, native, pill, mut frames) = match opened {
            Ok(opened) => opened,
            Err(error) => {
                log::error!("the pill could not be opened: {error:#}");
                cx.update(|cx| native::ends("its window couldn't be opened", cx));
                return;
            }
        };
        let mut landing = None;
        if let Some(native) = native {
            native.float();
            native.keeps_its_scale();
            landing = match Landing::new(cx).await {
                Ok(landing) => Some(landing),
                Err(error) => {
                    log::warn!("where the pill lands can't be shown: {error:#}");
                    None
                }
            };
        }
        // From here on, the window is only changed from this loop: between
        // two looks, GPUI is not at work. It is shown once it is in its place.
        let mut passes = None;
        let mut shown = native.is_none();
        let mut due = Instant::now();
        loop {
            let late = Instant::now().saturating_duration_since(due);
            if late > LATE {
                log::info!("pill: held up for {} ms", late.as_millis());
            }
            let Ok(wish) = pill.update(cx, |pill, cx| pill.look(native, cx)) else {
                break;
            };
            if let Some(native) = native {
                match wish.place {
                    Some((area, Put::Moved)) => native.moves(area.x, area.y),
                    Some((area, Put::Becomes)) => native.place(area),
                    Some((area, Put::DrawnFor(scale))) => native.draws_for(scale, area),
                    None => {}
                }
                if wish.unhands {
                    let _ = any.update(cx, |_, window, cx| unhand(window, cx));
                }
                if let Some(landing) = &mut landing {
                    landing.shows(wish.goal, native, cx);
                }
                if shown != wish.shown {
                    shown = wish.shown;
                    native.show(shown);
                }
                if passes != Some(wish.passes) {
                    passes = Some(wish.passes);
                    native.passes(wish.passes);
                }
                if let Some(takes) = wish.keyboard {
                    native.takes_keyboard(takes);
                }
            }
            due = Instant::now() + wish.wait;
            // While it moves, it is looked at as each frame of the screen has
            // been drawn: its window goes there for the same one.
            let mut timer = cx.background_executor().timer(wish.wait).fuse();
            futures::select_biased! {
                _ = frames.next() => while frames.try_recv().is_ok() {},
                () = timer => {}
            }
        }
    })
    .detach();
}

/// Has GPUI take a press as over, away from anything: what was pressed isn't
/// any more, without having been clicked.
fn unhand(window: &mut Window, cx: &mut App) {
    let up = MouseUpEvent {
        button: MouseButton::Left,
        position: point(px(NOWHERE), px(NOWHERE)),
        ..Default::default()
    };
    window.dispatch_event(PlatformInput::MouseUp(up), cx);
}

/// How the window is put in its place.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Put {
    /// As large as it is.
    Moved,
    Becomes,
    /// It is on a screen of that scale from now on.
    DrawnFor(f32),
}

/// What the window is to be made, once GPUI is done.
struct Wish {
    place: Option<(Area, Put)>,
    /// What is pressed in it isn't any more.
    unhands: bool,
    /// Where it would land.
    goal: Option<landing::Goal>,
    passes: bool,
    shown: bool,
    keyboard: Option<bool>,
    /// Until it is looked at again.
    wait: Duration,
}

/// A note under the bar, or on its way out.
struct Note {
    id: u64,
    text: String,
    shown: Value,
    under: Value,
    gone: bool,
}

/// What is drawn, as it moves.
struct Face {
    bar: Bar,
    row: Row,
    words: Saying,
    since: Saying,
    pieces: Pieces,
    /// What is in the one card, from top to bottom.
    folds: Folds,
    notes: Vec<Note>,
    /// The notes are over the bar, and how much of them is there: they go
    /// from one side to the other unseen.
    above: bool,
    beside: Value,
    /// How much the bar is under the pointer, while a press there opens it.
    pointed: Value,
    /// What it shows, as last drawn: the rest lets the pointer through. The
    /// bar is the first.
    shapes: Vec<Bounds<Pixels>>,
}

/// The agent's own pointer as it goes, until the sheet that draws it says
/// where it is.
#[derive(Default)]
struct Goes {
    at: Option<[Value; 2]>,
    moves: u64,
}

impl Goes {
    /// It comes out of the ball, which is `from` there.
    fn follow(
        &mut self,
        told: Option<conversation::engine::Pointer>,
        from: Spot,
        now: Instant,
    ) -> Option<Spot> {
        let Some(told) = told else {
            self.at = None;
            return None;
        };
        let to = [told.at.x as f32, told.at.y as f32];
        let at = self.at.get_or_insert_with(|| [Value::new(from.0), Value::new(from.1)]);
        if self.moves != told.moves || at.iter().zip(to).any(|(at, to)| at.target() != to) {
            self.moves = told.moves;
            for (at, to) in at.iter_mut().zip(to) {
                at.go(to, How::Over(told.over, tokens::EASING_MOVE), now);
            }
        }
        Some((at[0].value(now), at[1].value(now)))
    }
}

pub struct Pill {
    rate: Frames,
    /// How its words come.
    coming: Coming,
    home: Entity<Home>,
    composer: Entity<TextArea>,
    /// Of the command asked for, and of an answer.
    reading: ScrollHandle,
    answered: ScrollHandle,
    face: Rc<RefCell<Face>>,
    past: Past,
    /// What it shows, as last looked at, and the last mark it had.
    show: Show,
    marked: Mark,
    goes: Goes,
    /// The user wants the tool asked for to be allowed from now on.
    always: bool,
    /// The pointer is on the bar, or was a moment ago.
    over: bool,
    left: Option<Instant>,
    /// The one card is open: the user writes in it, and looks at one of what
    /// is under way.
    writing: bool,
    opened: Option<u64>,
    /// How much the user said, and whether something is asked of them, as last
    /// seen.
    spoken: usize,
    asks: bool,
    /// When what is asked was first shown.
    asked: Instant,
    /// When the sentence that is read aloud came.
    sentence: Instant,
    /// How many times what someone else said was left alone, and until when
    /// the ball looks up for the last.
    left_alone: u64,
    looks_up: Option<Instant>,
    /// What sees them press the ball in it, which closes it.
    on_ball: bool,
    /// What work behind sees of its window, as it is drawn.
    peeked: Option<(Peek, Arc<RenderImage>)>,
    keyboard: Option<bool>,
    /// The user called it to use it with the keys, which are its own then.
    keyed: bool,
    keys: FocusHandle,
    /// Its window has the keyboard.
    active: bool,
    /// When it was last seen whether it is called, and when it was.
    listened: Instant,
    called: Instant,
    /// Whether it rests, is held or lands, and where it rests, or will.
    way: Way,
    place: Place,
    rests: Option<Stand>,
    /// The place it would go to, let go of now.
    goal: Option<(usize, Place)>,
    /// It was put back while the button was still down, and the key that did
    /// so still is: neither is for anything else.
    spent: bool,
    escapes: bool,
    escaped: Twice,
    unhands: bool,
    /// It was put somewhere, which is yet to be kept.
    unkept: bool,
    /// When it was last drawn, and for a window that is there.
    drawn: Option<(Instant, Area)>,
    /// Told of each frame while it moves.
    frames: (UnboundedSender<()>, UnboundedReceiver<()>),
    /// The pixels of the desktop in one of the points it is drawn in.
    scale: f32,
    /// The screens, looked at now and then, and which one it is on.
    screens: Vec<Screen>,
    screen: usize,
    looks: usize,
    /// The ball does more than breathe.
    lively: bool,
    /// What it does, and since when.
    felt: Option<(Mood, Instant)>,
    /// The instant it is drawn at, for a picture.
    #[cfg(feature = "pictures")]
    at: Option<Instant>,
    /// The last answer given in it.
    #[cfg(feature = "pictures")]
    pub answers: std::cell::Cell<Option<agents::Answer>>,
}

/// The square of the button that stops, `.0` as large as it is to be, and of
/// the colour of its button. It is drawn for its edges to be sharp; and its
/// corners are barely round, for it not to be taken for one of the dots.
#[derive(IntoElement)]
struct Square(f32);

impl Square {
    const ACROSS: f32 = 10.;
    const ROUND: f32 = 2.;

    /// How wide it is on a screen of this scale, so that as many of its pixels
    /// are left on each side of it in its button.
    fn across(scale: f32) -> f32 {
        let [button, across] = [28., Self::ACROSS].map(|long| (long * scale).round());
        (across + (button - across) % 2.) / scale
    }
}

impl RenderOnce for Square {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        div()
            .size(px(Self::across(window.scale_factor()) * self.0))
            .rounded(px(Self::ROUND * self.0))
            .bg(window.text_style().color)
    }
}

impl Pill {
    pub fn new(home: Entity<Home>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let composer = cx.new(|cx| {
            TextArea::new(window, cx)
                .most_lines(4)
                .submit_on_enter(true)
        });
        cx.subscribe(&composer, |pill, _, event, cx| match event {
            TextAreaEvent::Submit => pill.send(cx),
            _ => cx.notify(),
        })
        .detach();
        cx.observe(&home, |pill, _, cx| pill.follow(cx)).detach();
        cx.observe_window_appearance(window, |pill, _, cx| {
            let home = pill.home.clone();
            home.update(cx, |home, cx| home.apply_theme(cx));
        })
        .detach();
        // Left for another window with nothing written, the field closes.
        cx.observe_window_activation(window, |pill, window, cx| {
            let empty = pill.composer.read(cx).text().trim().is_empty();
            pill.active = window.is_window_active();
            if !pill.active {
                pill.gives_keys_back();
                if empty {
                    pill.write(false, cx);
                }
                cx.notify();
            }
        })
        .detach();
        let place = home.read(cx).settings.place;
        Self {
            rate: Frames::of("pill"),
            coming: Coming::of("pill"),
            home,
            composer,
            reading: ScrollHandle::new(),
            answered: ScrollHandle::new(),
            face: Rc::new(RefCell::new(Face {
                bar: Bar::default(),
                row: Row::default(),
                words: Saying::new(tokens::TEXT_SM, 20., FontWeight::MEDIUM),
                since: Saying::new(tokens::TEXT_SM, 20., FontWeight::NORMAL).letters(),
                pieces: Pieces::default(),
                folds: Folds::default(),
                notes: Vec::new(),
                above: place::part(place).1 == 1.,
                beside: Value::new(1.),
                pointed: Value::new(0.),
                shapes: Vec::new(),
            })),
            past: Past::default(),
            show: Show::default(),
            marked: Mark::Answers,
            goes: Goes::default(),
            always: false,
            over: false,
            left: None,
            writing: false,
            opened: None,
            spoken: 0,
            asks: false,
            asked: Instant::now(),
            sentence: Instant::now(),
            left_alone: 0,
            looks_up: None,
            on_ball: false,
            peeked: None,
            keyboard: None,
            keyed: false,
            keys: cx.focus_handle(),
            active: false,
            listened: Instant::now(),
            called: Instant::now(),
            way: Way::Rests,
            place,
            rests: None,
            goal: None,
            spent: false,
            escapes: false,
            escaped: Twice::default(),
            unhands: false,
            unkept: false,
            drawn: None,
            frames: unbounded(),
            scale: native::drawn_for(window),
            screens: Vec::new(),
            screen: 0,
            looks: 0,
            lively: false,
            felt: None,
            #[cfg(feature = "pictures")]
            at: None,
            #[cfg(feature = "pictures")]
            answers: std::cell::Cell::new(None),
        }
    }

    fn now(&self) -> Instant {
        #[cfg(feature = "pictures")]
        if let Some(at) = self.at {
            return at;
        }
        Instant::now()
    }

    /// Where the user's pointer is: a picture has none.
    fn pointer(&self) -> Option<Pixel> {
        #[cfg(feature = "pictures")]
        if self.at.is_some() {
            return None;
        }
        native::pointer()
    }

    /// As it is at `now`, for a picture.
    #[cfg(feature = "pictures")]
    pub fn stands(
        &mut self,
        now: Instant,
        over: bool,
        writing: Option<&str>,
        opened: Option<u64>,
        screen: Screen,
        cx: &mut Context<Self>,
    ) {
        (self.at, self.over, self.writing) = (Some(now), over, writing.is_some());
        self.opened = opened;
        if let Some(words) = writing {
            // Even the same: the caret blinks to the real time, and is held as
            // the text is set.
            self.composer
                .update(cx, |composer, cx| composer.set_text(words, cx));
        }
        self.screens = vec![screen];
        self.scale = screen.scale;
        self.way = Way::Rests;
        // Its window is all that is seen of the screen.
        self.place = self.home.read(cx).settings.place;
        self.rests = Some(Stand::within(screen.whole, screen.scale, self.place));
        self.sees(now, cx);
        // There is no pointer for it to look at.
        let up = self.looks_up.is_some_and(|until| now < until);
        self.home.read(cx).ball.borrow_mut().orb.looks_at(up.then_some(UP));
    }

    /// The same, with what the user did in it since.
    #[cfg(feature = "pictures")]
    pub fn goes_on(&mut self, now: Instant, screen: Screen, cx: &mut Context<Self>) {
        let (text, opened) = (self.composer.read(cx).text().to_string(), self.opened);
        self.stands(now, false, self.writing.then_some(&text), opened, screen, cx);
    }

    /// Which of what is under way is looked at.
    #[cfg(feature = "pictures")]
    pub fn looks_at(&self) -> Option<u64> {
        self.opened
    }

    /// It is in the user's hand, for a picture.
    #[cfg(feature = "pictures")]
    pub fn lifts(&mut self, held: bool, now: Instant) {
        self.face.borrow_mut().bar.is_lifted(held, now);
    }

    /// Whether it is held where nothing is pressed, whether it has a card, and
    /// what was written in it.
    #[cfg(feature = "pictures")]
    pub fn state(&self, cx: &App) -> (bool, bool, String) {
        let text = self.composer.read(cx).text().to_string();
        let opens = matches!(&self.way, Way::Held(hold) if hold.opens);
        (opens, self.show.card.is_some(), text)
    }

    /// How large the bar is as it was last drawn, and where it is of its
    /// window, in points.
    #[cfg(all(feature = "pictures", windows))]
    pub fn bar(&self) -> Option<Bounds<Pixels>> {
        self.face.borrow().shapes.first().copied()
    }

    /// The button is up, as `held` sees it on a screen.
    #[cfg(feature = "pictures")]
    pub fn lets_go(&mut self, cx: &mut Context<Self>) {
        if let Way::Held(hold) = &self.way {
            let opens = hold.opens;
            self.goes_back(self.now(), cx);
            if opens {
                self.is_pressed(cx);
            }
        }
    }

    /// The user called it, and goes through it with the keys.
    #[cfg(feature = "pictures")]
    pub fn takes_keys(&mut self, cx: &mut Context<Self>) {
        self.keyed = true;
        cx.notify();
    }

    /// Closes the card.
    #[cfg(all(feature = "pictures", windows))]
    pub fn closes(&mut self, cx: &mut Context<Self>) {
        self.write(false, cx);
    }

    /// Where it rests, or will, and whether it is there.
    #[cfg(all(feature = "pictures", windows))]
    pub fn rests_at(&self) -> (usize, Place, bool) {
        (self.screen, self.place, matches!(self.way, Way::Rests))
    }

    /// Takes in that the conversation changed.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let home = self.home.read(cx);
        if home.hidden && (home.shown.view.asked.is_some() || one::takes_notes(&home.shown)) {
            // It waits for the user, who couldn't know of it. And what others
            // say is never written down without a sign of it.
            let home = self.home.clone();
            cx.defer(move |cx| home.update(cx, |home, cx| home.show(cx)));
        }
        let is_there = |id: u64| self.home.read(cx).shown.under_way.iter().any(|one| one.id == id);
        if self.opened.is_some_and(|id| !is_there(id)) {
            self.opens(None, cx);
        }
        self.gives_room(cx);
        self.sees(self.now(), cx);
        cx.notify();
    }

    /// The card closes once the user said something with it open, or something
    /// is asked of them: the answer wouldn't be seen behind it, and the question
    /// is all there is then. What they write in it keeps it: the question comes
    /// over that.
    fn gives_room(&mut self, cx: &mut Context<Self>) {
        let view = &self.home.read(cx).shown.view;
        let spoken = view.lines.iter().filter(|line| line.by == By::User).count();
        let asks = view.asked.is_some();
        let comes = spoken > self.spoken || asks && !self.asks;
        (self.spoken, self.asks) = (spoken, asks);
        if comes && self.writing && self.composer.read(cx).text().trim().is_empty() {
            self.write(false, cx);
        }
    }

    /// Works out what there is to show, and where the ball is wanted.
    /// Whether that changed.
    fn sees(&mut self, now: Instant, cx: &mut Context<Self>) -> bool {
        let home = self.home.read(cx);
        let ball = home.ball.clone();
        let still = cx.theme().reduced_motion();
        let mut ball = ball.borrow_mut();
        let clock = clock(now);
        let seen = |out: bool| Seen {
            shown: &home.shown,
            settings: &home.settings,
            news: &home.news,
            begun: home.begun,
            hidden: home.hidden,
            over: self.over,
            writing: self.writing,
            opened: self.opened,
            clock,
            out,
        };
        self.past.follows(&seen(!ball.is_home(now)), now);
        let pointer = self.goes.follow(home.shown.pointer, ball.place_now(now).0, now);
        let pointer = home.pointer(now).or(pointer);
        let calls = self.past.calls(&seen(false), pointer, home.written);

        ball.orb.wakes(now);
        ball.keeps_still(still);
        ball.bar_is_away(home.hidden);
        let screen = match calls {
            Calls {
                needed: false,
                written: None,
                pointer: Some(at),
            } => {
                let at = Pixel {
                    x: at.0 as i32,
                    y: at.1 as i32,
                };
                self.screens.iter().find(|screen| screen.whole.has(at))
            }
            _ => self.screens.get(self.screen),
        };
        if let Some(screen) = screen {
            ball.is_on(screen.free, screen.scale);
        }
        let seat = home.decides.borrow_mut().seat(calls, now);
        ball.goes_to(seat, now);

        self.face.borrow_mut().bar.is_here(!home.hidden, now);
        let show = self.past.shows(&seen(!ball.is_home(now)), now);
        ball.orb.feels(show.mood);
        ball.has(show.dot, now);
        ball.says.clone_from(&show.says);
        drop(ball);
        home.pill_waits.set(self.writing || show.waits());
        let changed = show != self.show;
        if home.shown.left_alone != self.left_alone {
            self.left_alone = home.shown.left_alone;
            self.looks_up = Some(now + LOOKS_UP);
        }
        if changed {
            let read = [&self.show, &show].map(|show| match &show.card {
                Some(Card::Reads(sentence)) => Some(sentence.reads.at),
                _ => None,
            });
            if read[0] != read[1] {
                self.sentence = now;
            }
            if read[1].is_some() && std::mem::take(&mut self.writing) {
                // What is read takes its place.
                self.keyboard = Some(false);
            }
            let asked = [&self.show, &show].map(|show| show.card.as_ref().and_then(Card::asked));
            let same = match asked {
                [Some(was), Some(is)] => was.is_as(is),
                [was, is] => was.is_none() && is.is_none(),
            };
            if !same {
                // What was ticked was for the one before.
                (self.asked, self.always) = (now, false);
            }
        }
        self.show = show;
        changed
    }

    /// Looks at the sound, and at the pointer: what the window is to be.
    fn look(&mut self, native: Option<Native>, cx: &mut Context<Self>) -> Wish {
        self.looks = self.looks.wrapping_add(1);
        let now = self.now();
        self.home.update(cx, |home, cx| home.leaves(now, cx));
        self.coming.tells(now, cx);
        if self.looks.is_multiple_of(SCREENS) {
            // The user may change it at any time.
            Theme::set_reduced_motion(native::reduces_motion(), cx);
        }
        let (hidden, levels, ball) = {
            let home = self.home.read(cx);
            (home.hidden, home.levels(), home.ball.clone())
        };
        if self.sees(now, cx) {
            cx.notify();
        }
        self.stops(now, cx);
        self.is_called(now, cx);
        let seen = { self.face.borrow_mut().bar.is_seen(now) };
        if !seen {
            if matches!(self.way, Way::Held(_)) {
                self.way = Way::Rests;
            }
            self.goal = None;
            self.home.update(cx, |home, _| home.held = false);
            self.gives_keys_back();
            // What the ball has to do elsewhere goes on.
            let wait = if ball.borrow().moves() {
                CLOSE_LOOK
            } else {
                AWAY_LOOK
            };
            return Wish {
                place: None,
                unhands: false,
                goal: None,
                passes: true,
                shown: false,
                keyboard: self.keyboard.take(),
                wait,
            };
        }

        let area = native.and_then(Native::area);
        let pointer = native::pointer();
        let every = if matches!(self.way, Way::Held(_)) { HELD_SCREENS } else { SCREENS };
        if self.screens.is_empty() || self.looks.is_multiple_of(every) {
            self.screens = native::screens();
        }
        let place = area.and_then(|area| self.puts_window(area, pointer, now, cx));
        let scale = self.scale;
        let near = |by: f32| {
            let (Some(area), Some(at)) = (area, pointer) else {
                return false;
            };
            let at = point(
                px((at.x - area.x) as f32 / scale),
                px((at.y - area.y) as f32 / scale),
            );
            let face = self.face.borrow();
            face.shapes
                .iter()
                .any(|shape| shape.dilate(px(by)).contains(&at))
        };
        let inside = near(0.) && !hidden && !screen::borrows_pointer();
        let held = matches!(self.way, Way::Held(_)) || self.spent;
        if inside || held {
            self.left = None;
        } else if self.over {
            self.left.get_or_insert(now);
        }
        let stays = self
            .left
            .is_none_or(|left| now.saturating_duration_since(left) < GRACE);
        let over = ((inside || held || self.over) && stays || self.keyed) && !self.writing;
        if over != self.over {
            self.over = over;
            cx.notify();
        }

        let mut ball = ball.borrow_mut();
        ball.orb.hears(levels.0, levels.1);
        let watched = self.watched(pointer, &mut ball, now, cx);
        ball.orb.looks_at(watched);
        // At rest it breathes, all day: that needs no more than this look,
        // and less often.
        // Anything else it does is drawn as often as the screen shows it.
        // So does a question nobody comes to answer.
        let mood = self.show.mood;
        if self.felt.is_none_or(|(felt, _)| felt != mood) {
            self.felt = Some((mood, now));
        }
        let long = self.felt.is_some_and(|(_, since)| now - since > PATIENCE);
        // Notes are taken for an hour.
        let notes = mood == Mood::Listens && self.home.read(cx).shown.view.status != Status::Hearing;
        let rests = matches!(mood, Mood::Away | Mood::Waits | Mood::Sleeps)
            || notes
            || long && matches!(mood, Mood::Asks | Mood::Wrong);
        // Its eyes are still on a pointer that doesn't move.
        let looks = watched.is_some() && ball.orb.rests() == Some(Duration::ZERO);
        // To see what it costs without.
        #[cfg(feature = "pictures")]
        let always = std::env::var("ALOUD_HELD").is_ok_and(|how| how.contains("always"));
        #[cfg(feature = "pictures")]
        let looks = looks || always && watched.is_some();
        self.lively = !rests || looks || levels.0.max(levels.1) > 0.05;
        if ball.is_in_bar() || ball.moves() {
            cx.notify();
        }
        let calm = !self.lively && !ball.moves();
        let rest = ball.orb.rests().filter(|_| calm).map_or(LOOK, |rest| rest.max(LOOK));
        #[cfg(feature = "pictures")]
        let rest = if always { LOOK } else { rest };
        drop(ball);
        let moves = !matches!(self.way, Way::Rests);
        Wish {
            place,
            unhands: std::mem::take(&mut self.unhands),
            goal: self.lands_at(),
            passes: !inside && !held,
            shown: true,
            keyboard: self.keyboard.take(),
            wait: if moves || near(120.) {
                CLOSE_LOOK
            } else if self.busy(cx) {
                // Escape, which stops it, isn't down for long.
                rest.min(AWAY_LOOK)
            } else {
                rest
            },
        }
    }

    /// Whether the user started the application again: they want the pill, and
    /// it is there, so that it is for the keys.
    fn is_called(&mut self, now: Instant, cx: &mut Context<Self>) {
        const KNOCKS: Duration = Duration::from_millis(400);
        // How long the system has to give it the keyboard.
        const ANSWERS: Duration = Duration::from_secs(2);
        if now.saturating_duration_since(self.listened) < KNOCKS {
            return;
        }
        self.listened = now;
        let called = self.home.update(cx, |home, cx| {
            home.answer_the_door(cx);
            std::mem::take(&mut home.called)
        });
        let asks = self.home.read(cx).shown.view.asked.is_some();
        if called && !self.writing {
            self.called = now;
            if asks {
                (self.keyed, self.keyboard) = (true, Some(true));
                cx.notify();
            } else {
                self.write(true, cx);
            }
        } else if self.keyed && !self.active && now.saturating_duration_since(self.called) > ANSWERS {
            // The system kept them where they were.
            self.gives_keys_back();
            cx.notify();
        }
    }

    /// The keys are for the program the user was in again.
    fn gives_keys_back(&mut self) {
        if std::mem::take(&mut self.keyed) {
            self.keyboard = Some(false);
        }
    }

    /// The arrows go from one control to the next, as Tab does: seen before the
    /// field sees them, which has a use for them once something is written.
    fn on_arrow(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let forward = match event.keystroke.key.as_str() {
            "down" => true,
            "up" => false,
            _ => return,
        };
        let field = self.composer.focus_handle(cx).is_focused(window) && !self.composer.read(cx).text().is_empty();
        if (self.writing || self.keyed) && !field && !event.keystroke.modifiers.modified() {
            focus::cycle(&self.keys, forward, window, cx);
            cx.stop_propagation();
        }
    }

    /// Goes with the keys, once the pill was called.
    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let escapes = event.keystroke.key == "escape";
        if escapes && (matches!(self.way, Way::Held(_)) || self.escapes) {
            // It is put back where it was: see `held`.
        } else if escapes && self.writing {
            self.write(false, cx);
        } else if escapes && self.keyed {
            // Twice, it stops what goes on: see `stops`.
            self.gives_keys_back();
        } else if escapes {
            self.home.read(cx).tell(Command::Stop);
        } else if self.keyed || self.writing {
            if let Some(forward) = focus::tabbed(event) {
                focus::cycle(&self.keys, forward, window, cx);
            } else if focus::presses(event) && self.show.card.is_none() {
                // What is on a button isn't told here.
                self.write(true, cx);
            } else {
                return;
            }
            cx.stop_propagation();
        }
    }

    /// Stops what goes on when Escape is pressed twice.
    fn stops(&mut self, now: Instant, cx: &App) {
        let home = self.home.read(cx);
        // The field, and the pill in the user's hand, have a use for it too.
        // What the agent presses during a step isn't the user's.
        let counts = self.busy(cx)
            && !self.writing
            && !home.held
            && home.shown.doing.is_none()
            && !screen::borrows_pointer();
        if self.escaped.sees(native::is_down(Key::Escape), counts, now) {
            home.tell(Command::Stop);
        }
    }

    /// What the ball looks at: the agent's pointer while that works, the
    /// user's when it is near.
    fn watched(
        &self,
        pointer: Option<Pixel>,
        ball: &mut crate::ball::Ball,
        now: Instant,
        cx: &App,
    ) -> Option<Spot> {
        let home = self.home.read(cx);
        if self.looks_up.is_some_and(|until| now < until) {
            return Some(UP);
        }
        let (middle, across) = ball.place_now(now);
        let toward = |at: Spot| ((at.0 - middle.0) / across, (at.1 - middle.1) / across);
        if self.show.mood == Mood::Works
            && let Some(at) = home.pointer(now).or_else(|| {
                home.shown
                    .pointer
                    .map(|pointer| (pointer.at.x as f32, pointer.at.y as f32))
            })
        {
            return Some(toward(at));
        }
        let at = toward(pointer.map(|at| (at.x as f32, at.y as f32))?);
        (at.0.hypot(at.1) < SIGHT && !screen::borrows_pointer()).then_some(at)
    }

    /// Where it is, in its window and with it, at `now`.
    fn stand(&mut self, now: Instant) -> Stand {
        match &mut self.way {
            Way::Held(hold) => hold.stand(),
            Way::Lands(lands) => lands.stand(now),
            Way::Rests => self.rests.unwrap_or_else(|| {
                // The system has it where it wants, at the top of the screen.
                let whole = Area { x: 0, y: 0, width: WIDTH as i32, height: TALL as i32 };
                Stand::within(whole, 1., self.place)
            }),
        }
    }

    /// Where its window, which is at `area`, is to go, and how.
    fn puts_window(
        &mut self,
        area: Area,
        pointer: Option<Pixel>,
        now: Instant,
        cx: &mut Context<Self>,
    ) -> Option<(Area, Put)> {
        let was = self.scale;
        self.held(pointer, now, cx);
        if !matches!(self.way, Way::Held(_)) {
            self.settles(area, now, cx);
        }
        let window = match (&self.way, self.drawn) {
            (Way::Held(hold), _) => hold.stand().window,
            // Where it was just drawn for.
            (Way::Lands(_), Some((then, drawn))) if now - then < CLOSE_LOOK => drawn,
            _ => self.stand(now).window,
        };
        if self.scale != was {
            return Some((window, Put::DrawnFor(self.scale)));
        }
        let same = (window.width, window.height) == (area.width, area.height);
        (window != area).then_some((window, if same { Put::Moved } else { Put::Becomes }))
    }

    /// Taken by the pointer, wherever on the bar that is.
    fn is_taken(&mut self, event: &MouseDownEvent, window: &Window, cx: &mut Context<Self>) {
        let Some(area) = Native::of(window).and_then(Native::area) else { return };
        let stand = self.stand(self.drawn.map_or_else(Instant::now, |(then, _)| then));
        let (now, scale) = (self.now(), self.scale);
        let at = (f32::from(event.position.x), f32::from(event.position.y));
        let mut face = self.face.borrow_mut();
        let on_it = face.shapes.first().is_some_and(|bar| bar.contains(&event.position));
        if !on_it || matches!(self.way, Way::Held(_)) {
            return;
        }
        let held = face.bar.is_taken(at, &stand.room(scale, self.place), now);
        drop(face);
        let pixels = |points: f32| (points * scale).round() as i32;
        let from = Pixel { x: area.x + pixels(at.0), y: area.y + pixels(at.1) };
        let stand = Stand { window: area, at: held.at, part: held.part };
        self.way = Way::Held(Hold::new(from, stand, now));
        let _ = self.frames.0.unbounded_send(());
        cx.notify();
    }

    /// What was pressed keeps the pointer for itself: the bar stays.
    fn is_not_taken(&mut self, cx: &mut Context<Self>) {
        self.goes_back(self.now(), cx);
    }

    /// The button is up, before the bar has seen it: what it was pressed on
    /// isn't told, once the bar was moved by it.
    fn is_let_go(&mut self, event: &MouseUpEvent, window: &Window, cx: &mut Context<Self>) {
        if event.position.x <= px(NOWHERE) {
            return;
        }
        let far = match &self.way {
            Way::Held(hold) => {
                hold.moved || self.pointer().is_some_and(|at| hold.is_far(at, self.scale))
            }
            _ => self.spent,
        };
        if far {
            cx.stop_propagation();
            window.defer(cx, unhand);
        }
    }

    /// Goes with the pointer that holds it, for as long as the button is down.
    fn held(&mut self, pointer: Option<Pixel>, now: Instant, cx: &mut Context<Self>) {
        let presses = native::pressing();
        self.spent &= presses;
        let escapes = native::is_down(Key::Escape);
        self.escapes &= escapes;
        self.home.update(cx, |home, _| home.held = self.spent || self.escapes);
        let Way::Held(hold) = &mut self.way else { return };
        let was = hold.moved;
        let stand = match pointer {
            Some(at) => hold.follows(at, self.scale, now),
            None => hold.stand(),
        };
        let (moved, opens, speed) = (hold.moved, hold.opens, hold.speed());
        if moved && !was {
            // What it was pressed on isn't pressed: it is only held by it.
            self.unhands = true;
            self.face.borrow_mut().bar.is_lifted(true, now);
            cx.notify();
        }
        self.home.update(cx, |home, _| home.held |= moved);
        if !moved {
            if !presses {
                self.goes_back(now, cx);
                if opens {
                    self.is_pressed(cx);
                }
            }
            return;
        }
        if escapes {
            (self.spent, self.escapes) = (presses, true);
            self.goes_back(now, cx);
            return;
        }
        self.goal = self.nearest(&stand, speed, cx);
        if presses {
            self.keeps_close();
        } else if let Some((on, place)) = self.goal.take() {
            self.lands(stand, speed, on, place, now, cx);
        } else {
            self.goes_back(now, cx);
        }
    }

    /// The place it would go to from `stand`, at the speed it has.
    fn nearest(&self, stand: &Stand, speed: Spot, cx: &App) -> Option<(usize, Place)> {
        let bar = self.face.borrow().shapes.first().copied()?;
        let long = (f32::from(bar.size.width), f32::from(bar.size.height));
        let middle = (
            stand.window.x as f32 + (stand.at.0 + (0.5 - stand.part.0) * long.0) * self.scale,
            stand.window.y as f32 + (stand.at.1 + (0.5 - stand.part.1) * long.1) * self.scale,
        );
        let speed = if cx.theme().reduced_motion() { (0., 0.) } else { speed };
        place::nearest(middle, speed, long, &self.screens, self.goal)
    }

    /// What is shown of where it would land.
    fn lands_at(&self) -> Option<landing::Goal> {
        let (on, place) = self.goal?;
        let bar = self.face.borrow().shapes.first().copied()?;
        let long = (f32::from(bar.size.width), f32::from(bar.size.height));
        let radius = if long.1 > bar::HIGH * 1.5 { bar::CORNER } else { long.1 / 2. };
        Some(landing::Goal { screen: *self.screens.get(on)?, place, long, radius })
    }

    /// Where a window is only on one screen, cuts it around what it shows
    /// while it may go from one to the other: it is then where the bar is.
    fn keeps_close(&mut self) {
        let Way::Held(hold) = &mut self.way else { return };
        if native::spans() || self.screens.len() < 2 {
            return;
        }
        let face = self.face.borrow();
        let window = hold.stand().window;
        let long = |area: Area| (area.width, area.height);
        let drawn = self.drawn.is_some_and(|(_, drawn)| long(drawn) == long(window));
        let Some(all) = face.shapes.iter().copied().reduce(|all, one| all.union(&one)) else { return };
        let whole = (window.width as f32 / self.scale, window.height as f32 / self.scale);
        let near = all.dilate(px(AROUND));
        let is_cut = self.rests.is_some_and(|rests| long(rests.window) != long(window));
        let fits = near.left() >= px(-0.5)
            && near.top() >= px(-0.5)
            && near.right() <= px(whole.0 + 0.5)
            && near.bottom() <= px(whole.1 + 0.5);
        if drawn && !(is_cut && fits) {
            let all = all.dilate(px(SNUG));
            let to = [all.left(), all.top(), all.right(), all.bottom()].map(f32::from);
            hold.cuts(to, self.scale);
        }
    }

    /// It is put back where it was.
    fn goes_back(&mut self, now: Instant, cx: &mut Context<Self>) {
        self.goal = None;
        let from = self.stand(now);
        self.drawn = None;
        self.face.borrow_mut().bar.is_lifted(false, now);
        self.way = match self.rests {
            Some(to) if from != to && !cx.theme().reduced_motion() => {
                Way::Lands(Box::new(Lands::new(&from, self.as_large(to, &from), (0., 0.), self.scale, now)))
            }
            _ => Way::Rests,
        };
        cx.notify();
    }

    /// `to`, in a window as large as that of `from`: it takes its own size
    /// once it is there.
    fn as_large(&self, to: Stand, from: &Stand) -> Stand {
        let long = |window: Area| (window.width as f32 / self.scale, window.height as f32 / self.scale);
        match self.screens.get(self.screen) {
            Some(screen) if long(from.window) != long(to.window) => {
                Stand::rests(self.place, screen, long(from.window))
            }
            _ => to,
        }
    }

    /// The hand let go of it: it goes to `place` of the screen `on`, as it
    /// was thrown there.
    fn lands(
        &mut self,
        mut from: Stand,
        speed: Spot,
        on: usize,
        place: Place,
        now: Instant,
        cx: &mut Context<Self>,
    ) {
        let screen = self.screens[on];
        let to = Stand::rests(place, &screen, (WIDTH, TALL));
        let long = |area: Area| (area.width, area.height);
        let cut = self.rests.is_some_and(|rests| long(rests.window) != long(from.window));
        self.drawn = None;
        let mut face = self.face.borrow_mut();
        face.bar.is_lifted(false, now);
        if screen.scale != self.scale {
            // Drawn for that screen from now on, the point it is held by
            // stays under the pointer.
            let by = self.scale - screen.scale;
            from.window.x += (from.at.0 * by).round() as i32;
            from.window.y += (from.at.1 * by).round() as i32;
            face.bar.was_larger(self.scale / screen.scale, now);
            self.scale = screen.scale;
        }
        drop(face);
        if !cut {
            (from.window.width, from.window.height) = (to.window.width, to.window.height);
        }
        (self.screen, self.place, self.rests) = (on, place, Some(to));
        self.home.update(cx, |home, cx| home.puts(place, &screen.name(), cx));
        self.unkept = true;
        self.way = if cx.theme().reduced_motion() {
            Way::Rests
        } else {
            Way::Lands(Box::new(Lands::new(&from, self.as_large(to, &from), speed, self.scale, now)))
        };
        cx.notify();
    }

    /// Lands, stays where it is wanted, or goes there when that changed:
    /// another place was chosen, a screen has another scale, or went away.
    fn settles(&mut self, area: Area, now: Instant, cx: &mut Context<Self>) {
        if matches!(&self.way, Way::Lands(lands) if !lands.moves()) {
            self.way = Way::Rests;
            if let Some(bar) = self.face.borrow().shapes.first() {
                let on = |from: i32, at: Pixels| from + (f32::from(at) * self.scale).round() as i32;
                let (x, y) = (on(area.x, bar.origin.x), on(area.y, bar.origin.y));
                let [width, height] = [bar.size.width, bar.size.height].map(|long| on(0, long));
                log::debug!("pill: it landed at {:?}: {x} {y} {width} {height}", self.place);
            }
            cx.notify();
        }
        if self.unkept && matches!(self.way, Way::Rests) {
            self.unkept = false;
            self.home.read(cx).keeps();
        }
        let rests = place::rests(&self.home.read(cx).settings, &self.screens);
        let Some((on, place)) = rests else { return };
        let screen = self.screens[on];
        let to = Stand::rests(place, &screen, (WIDTH, TALL));
        self.screen = on;
        if self.rests == Some(to) && self.scale == screen.scale {
            return;
        }
        let from = self.stand(now);
        let first = self.rests.is_none();
        let far = !self.screens.iter().any(|screen| screen.whole.within(area).is_some());
        (self.place, self.rests, self.drawn) = (place, Some(to), None);
        cx.notify();
        self.way = if first || far || screen.scale != self.scale || cx.theme().reduced_motion() {
            // It isn't seen on its way.
            self.scale = screen.scale;
            Way::Rests
        } else {
            let Area { width, height, .. } = to.window;
            let from = Stand { window: Area { width, height, ..area }, ..from };
            Way::Lands(Box::new(Lands::new(&from, to, (0., 0.), self.scale, now)))
        };
    }

    /// Pressed where there is nothing else to press: the card opens, and closes
    /// from the ball. So it does under what is asked.
    fn is_pressed(&mut self, cx: &mut Context<Self>) {
        match &self.show.card {
            None => self.write(true, cx),
            Some(Card::Approval(_)) if self.on_ball => self.write(true, cx),
            Some(Card::One(_)) if self.on_ball => self.write(false, cx),
            _ => {}
        }
    }

    /// Takes in where on the bar it is pressed. Whether that does something.
    fn takes_press(&mut self, at: gpui::Point<Pixels>) -> bool {
        let bar = self.face.borrow().shapes.first().copied().unwrap_or_default();
        let ball = Bounds::new(bar.origin, size(px(bar::HIGH), px(bar::HIGH)));
        self.on_ball = ball.contains(&at);
        self.show.card.is_none()
            || self.on_ball && matches!(self.show.card, Some(Card::Approval(_) | Card::One(_)))
    }

    /// Opens the one card, or closes it.
    fn write(&mut self, writing: bool, cx: &mut Context<Self>) {
        // What is read aloud is all there is for now.
        let reads = self.home.read(cx).shown.knows.reads.is_some();
        if self.writing != writing && !(writing && reads) {
            self.writing = writing;
            self.keyboard = Some(writing);
            self.keyed = false;
            let opened = if writing { one::opens_on(&self.home.read(cx).shown) } else { None };
            self.opens(opened, cx);
        }
    }

    /// One of what is under way is looked at in the card, or none.
    fn opens(&mut self, opened: Option<u64>, cx: &mut Context<Self>) {
        if self.opened != opened {
            self.opened = opened;
            let home = self.home.read(cx);
            let works = |id: &u64| {
                let one = home.shown.under_way.iter().find(|one| one.id == *id);
                one.is_some_and(|one| matches!(one.what, What::Behind { .. }))
            };
            home.tell(Command::Peek(opened.filter(works)));
        }
        self.sees(self.now(), cx);
        cx.notify();
    }

    /// Opens the window on a page, and leaves the card.
    fn opens_window(&mut self, page: Page, cx: &mut Context<Self>) {
        window::open(&self.home, page, cx);
        self.write(false, cx);
    }

    fn send(&mut self, cx: &mut Context<Self>) {
        let text = self.composer.read(cx).text().trim().to_string();
        if !text.is_empty() {
            self.composer
                .update(cx, |composer, cx| composer.set_text("", cx));
            // What is written while notes are looked at goes to them, unless it
            // asks something.
            let field = one::Part::Field { jots: true };
            let notes = matches!(&self.show.card, Some(Card::One(parts)) if parts.contains(&field));
            let jots = notes && !text.ends_with('?');
            let home = self.home.read(cx);
            home.tell(if jots { Command::Jot(text) } else { Command::Tell(text) });
            // It takes in what it is given.
            home.ball.borrow_mut().orb.is_pushed();
            if jots {
                return;
            }
        }
        self.write(false, cx);
    }

    /// Whether something is said or done that can be stopped.
    fn busy(&self, cx: &App) -> bool {
        matches!(
            self.home.read(cx).shown.view.status,
            Status::Thinking
                | Status::Working
                | Status::Speaking
                | Status::Asking
                | Status::Yielding
        )
    }

    fn button(id: impl Into<ElementId>, icon: IconName) -> Button {
        Button::new(id)
            .icon(icon)
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::Sm)
    }

    /// The button that stops, quiet until the pointer is on it.
    fn stop(id: impl Into<ElementId>, grown: Option<f32>, theme: &Theme) -> Button {
        let button = Button::new(id)
            .picture(Square(grown.unwrap_or(1.)))
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::Sm);
        legible::quiet(button, theme)
    }

    fn end(&self, end: End, live: bool, grown: Option<f32>, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let colors = theme.colors();
        let home = self.home.read(cx);
        let language = home.language();
        let on = |does: fn(&mut Self, &mut Context<Self>)| {
            cx.listener(move |pill: &mut Self, _: &gpui::ClickEvent, _, cx| {
                if live {
                    does(pill, cx);
                }
            })
        };
        // For one of what is under way, by its number.
        let on_one = |one: u64, does: fn(&mut Self, u64, &mut Context<Self>)| {
            cx.listener(move |pill: &mut Self, _: &gpui::ClickEvent, _, cx| {
                if live {
                    does(pill, one, cx);
                }
            })
        };
        let labelled = |id: &'static str, label: &'static str, variant: ButtonVariant| {
            Button::new(id).label(label).variant(variant).size(ButtonSize::Sm)
        };
        // As high as a button, for what isn't one.
        let beside = || div().flex().items_center().h(px(28.));
        // What is filled is a little further from the words than what isn't.
        let apart = |end: AnyElement| div().pl(px(4.)).child(end).into_any_element();
        match end {
            End::Window => beside()
                .px(px(4.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .h(px(24.))
                        .px(px(8.))
                        .rounded_full()
                        .bg(colors.field)
                        .text_size(px(tokens::TEXT_XS))
                        .text_color(colors.ink_2)
                        .child(Icon::new(IconName::AppWindow).size(px(12.)))
                        .child(
                            div()
                                .max_w(px(TITLE))
                                .truncate()
                                .child(self.show.window.clone().unwrap_or_default()),
                        ),
                )
                .into_any_element(),
            End::Key => beside()
                .pl(px(4.))
                .pr(px(6.))
                .child(Kbd::new(words::one_key(&home.settings.key, language)))
                .into_any_element(),
            End::Stop => Self::stop("stop", grown, theme)
                .tooltip(
                    language.pick("Stop", "Arrêter"),
                    Some(words::escape_twice(language)),
                )
                .on_click(on(|pill, cx| pill.home.read(cx).tell(Command::Stop)))
                .into_any_element(),
            End::Ends(one) => Self::stop("ends", grown, theme)
                .tooltip(language.pick("Stop", "Arrêter"), None::<String>)
                .on_click(on_one(one, |pill, one, cx| pill.home.read(cx).tell(Command::End(one))))
                .into_any_element(),
            End::Microphone => {
                let muted = home.shown.muted;
                let icon = if muted { IconName::MicrophoneSlash } else { IconName::Microphone };
                legible::quiet(Self::button("microphone", icon), theme)
                    .open(muted)
                    .tooltip(
                        if muted {
                            language.pick("Turn the microphone on", "Activer le micro")
                        } else {
                            language.pick("Turn the microphone off", "Couper le micro")
                        },
                        home.one_key(),
                    )
                    .on_click(on(|pill, cx| {
                        pill.home.update(cx, |home, _| home.toggle_microphone());
                    }))
                    .into_any_element()
            }
            End::Retry => apart(
labelled("retry", language.pick("Try again", "Réessayer"), ButtonVariant::Secondary)
                .icon(IconName::ArrowClockwise)
                .on_click(on(|pill, cx| pill.home.read(cx).tell(Command::TryAgain)))
                .into_any_element(),
            ),
            End::ShowMe(one) => apart(
labelled("shows", words::show_me(language), ButtonVariant::Secondary)
                .on_click(on_one(one, |pill, one, cx| {
                    pill.did(cx);
                    pill.shows_me(one, cx);
                }))
                .into_any_element(),
            ),
            End::Undo(one) => labelled("undo", language.pick("Undo", "Annuler"), ButtonVariant::Ghost)
                .on_click(on_one(one, |pill, one, cx| {
                    pill.did(cx);
                    pill.home.read(cx).tell(Command::Undo(one));
                }))
                .into_any_element(),
            End::WasMe(_) => labelled("was-me", language.pick("It was me", "C'était moi"), ButtonVariant::Ghost)
                .on_click(on(|pill, cx| {
                    pill.did(cx);
                    pill.home.read(cx).tell(Command::WasMe);
                }))
                .into_any_element(),
            End::Open => apart(
labelled("opens", language.pick("Open", "Ouvrir"), ButtonVariant::Secondary)
                .on_click(on(|pill, cx| {
                    pill.did(cx);
                    let earlier = &pill.home.read(cx).shown.earlier;
                    let last = earlier.iter().find(|entry| entry.of == Of::Meeting);
                    let last = last.map(|entry| entry.id.clone());
                    pill.opens_window(last.map_or(Page::All, Page::Entry), cx);
                }))
                .into_any_element(),
            ),
            End::TakeNotes => apart(
legible::yes(Button::new("take-notes"), theme)
                .label(language.pick("Take notes", "Prendre des notes"))
                .size(ButtonSize::Sm)
                .on_click(on(|pill, cx| pill.home.read(cx).tell(Command::TakeNotes)))
                .into_any_element(),
            ),
            End::DoIt(one) => labelled("do-it", language.pick("Do it for me", "Faites-le pour moi"), ButtonVariant::Ghost)
                .on_click(on_one(one, |pill, one, cx| pill.home.read(cx).tell(Command::DoIt(one))))
                .into_any_element(),
        }
    }

    /// The user did what there was to do about the news: it goes at once.
    fn did(&mut self, cx: &mut Context<Self>) {
        self.past.is_done(self.home.read(cx).shown.news.as_ref());
        cx.notify();
    }

    /// Where the pointer is for what is `inside`, a text that is written or
    /// what scrolls: the bar isn't moved from there, or from no more than
    /// `last` of it, at its right.
    fn keeps(
        inside: impl IntoElement,
        last: Option<f32>,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let pill = cx.entity().downgrade();
        let presses = canvas(
            |_, _, _| {},
            move |bounds, (), window, _| {
                let from = last.map_or(bounds.left(), |last| bounds.right() - px(last));
                let kept = Bounds::from_corners(point(from, bounds.top()), bounds.bottom_right());
                // Seen before what is inside, and after the bar took it.
                window.on_mouse_event(move |event: &MouseDownEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture && kept.contains(&event.position) {
                        let _ = pill.update(cx, |pill, cx| pill.is_not_taken(cx));
                    }
                });
            },
        );
        div().relative().occlude().child(inside).child(presses.absolute().inset_0())
    }

    /// The notes the agent wrote that are about no place in particular: what
    /// fits, the last ones.
    fn notes(&mut self, still: bool, now: Instant, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let language = self.home.read(cx).language();
        let marks = &self.home.read(cx).shown.marks;
        let there: Vec<(u64, String)> = marks
            .iter()
            .filter(|mark| mark.shape == Drawn::Note(None))
            .map(|mark| (mark.id, mark.text.clone()))
            .collect();
        let there = &there[there.len().saturating_sub(3)..];
        let mut face = self.face.borrow_mut();
        face.notes
            .retain_mut(|note| !(note.gone && note.shown.value(now) <= 0.01));
        for note in &mut face.notes {
            if !note.gone && !there.iter().any(|(id, _)| *id == note.id) {
                note.gone = true;
                note.shown.go(0., How::HIDE, now);
            }
        }
        for (id, text) in there {
            if let Some(note) = face.notes.iter_mut().find(|note| note.id == *id) {
                note.text.clone_from(text);
                continue;
            }
            let mut note = Note {
                id: *id,
                text: text.clone(),
                shown: Value::new(0.),
                under: Value::new(if still { 0. } else { -14. }),
                gone: false,
            };
            note.shown.go(1., How::SHOW, now);
            note.under.go(0., How::POP, now);
            face.notes.push(note);
        }
        let theme = cx.theme();
        let (colors, shadows) = (theme.colors(), theme.shadows());
        let radius = px(tokens::RADIUS_WINDOW);
        // They are on the side where there is room, and change sides unseen.
        let above = place::part(self.place).1 == 1.;
        if face.notes.is_empty() || still {
            face.above = above;
            face.beside.set(1.);
        } else if face.above != above {
            face.beside.go(0., How::HIDE, now);
            if face.beside.value(now) <= 0.01 {
                face.above = above;
                face.beside.go(1., How::SHOW, now);
            }
        } else {
            face.beside.go(1., How::SHOW, now);
        }
        let beside = face.beside.value(now);
        let all: Vec<(u64, String, f32, bool)> = face
            .notes
            .iter_mut()
            .map(|note| {
                (
                    note.id,
                    note.text.clone(),
                    note.shown.value(now) * beside,
                    !note.gone,
                )
            })
            .collect();
        drop(face);
        all.into_iter()
            .map(|(id, text, shown, live)| {
                div()
                    .id(("note", id))
                    .relative()
                    .flex()
                    .items_start()
                    .gap(px(tokens::SPACE_2))
                    .w(px(bar::CARD))
                    .p(px(6.))
                    .pl(px(tokens::SPACE_3))
                    .rounded(radius)
                    .bg(colors.surface)
                    .opacity(shown)
                    .text_size(px(tokens::TEXT_SM))
                    .line_height(px(19.5))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .py(px(4.))
                            .child(written::shown(&text, cx)),
                    )
                    .child(
                        legible::quiet(Button::new(("away", id)), theme)
                            .icon(IconName::X)
                            .variant(ButtonVariant::Ghost)
                            .size(ButtonSize::Sm)
                            .tooltip(language.pick("Close", "Fermer"), None::<String>)
                            .on_click(cx.listener(move |pill, _, _, cx| {
                                if live {
                                    pill.home.read(cx).tell(Command::Unmark(Some(id)));
                                }
                            })),
                    )
                    .elevated(radius, elevation(shadows.raised))
                    .into_any_element()
            })
            .collect()
    }

    /// Draws what work behind sees from now on, when that changed.
    fn peeks(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let peek = self.home.read(cx).shown.peek.clone();
        let same = self.peeked.as_ref().map(|(of, _)| of) == peek.as_ref();
        // Its picture stays for as long as a card may be on its way out.
        if same || peek.is_none() && !self.face.borrow().pieces.is_empty() {
            return;
        }
        if let Some((_, old)) = self.peeked.take() {
            cx.drop_image(old, Some(window));
        }
        self.peeked = peek.and_then(|peek| {
            // Its bytes are in the order GPUI has them in already.
            let mut picture = image::RgbaImage::from_raw(peek.wide, peek.high, peek.pixels.to_vec())?;
            // What is too high for its place is cut, evenly when a question is
            // about what is in its middle.
            let asks = self.home.read(cx).shown.asks_for == Some(peek.id);
            let place = if asks { approval::PICTURE } else { one::PICTURE };
            let high = one::tall(&peek, place) * peek.wide as f32 / place.0;
            let high = (high.round() as u32).clamp(1, peek.high.max(1));
            let from = if asks { (peek.high - high) / 2 } else { 0 };
            let picture = image::imageops::crop(&mut picture, 0, from, peek.wide, high).to_image();
            Some((peek, Arc::new(RenderImage::new([image::Frame::new(picture)]))))
        });
    }

    /// Whether the mark is the red dot: as it goes, it stays what it was.
    fn is_red(&mut self, mark: Option<Mark>) -> bool {
        if let Some(mark) = mark {
            self.marked = mark;
        }
        self.marked == Mark::Red
    }

    /// Where what the question is about is in the window.
    fn about(&self, origin: Spot, scale: f32, cx: &App) -> Option<[f32; 4]> {
        let shown = &self.home.read(cx).shown;
        shown.view.asked.as_ref()?;
        let marked = shown.marks.iter().rev().find_map(|mark| match &mark.shape {
            Drawn::Circle(area)
            | Drawn::Box(area)
            | Drawn::Highlight(area)
            | Drawn::Arrow(area) => Some(*area),
            _ => None,
        });
        let x = |x: f32| (x - origin.0) / scale;
        let y = |y: f32| (y - origin.1) / scale;
        match (marked, shown.pointer) {
            (Some(area), _) => Some([
                x(area.x as f32),
                y(area.y as f32),
                x((area.x + area.width) as f32),
                y((area.y + area.height) as f32),
            ]),
            (_, Some(pointer)) => {
                let (x, y) = (x(pointer.at.x as f32), y(pointer.at.y as f32));
                Some([x - ABOUT.0, y - ABOUT.1, x + ABOUT.0, y + ABOUT.1])
            }
            _ => None,
        }
    }
}

fn measured(
    element: &mut AnyElement,
    wide: Option<f32>,
    window: &mut Window,
    cx: &mut App,
) -> Size<Pixels> {
    let wide = wide.map_or(AvailableSpace::MaxContent, |wide| {
        AvailableSpace::Definite(px(wide))
    });
    element.layout_as_root(size(wide, AvailableSpace::MaxContent), window, cx)
}

impl Render for Pill {
    #[expect(
        clippy::too_many_lines,
        reason = "one frame, from what it holds to what is painted"
    )]
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = {
            let mut ball = self.home.read(cx).ball.borrow_mut();
            self.rate.drawn(Instant::now());
            ball.begins(crate::ball::Window::Bar, self.now())
        };
        let (coming, began) = (self.coming.clone(), Instant::now());
        self.sees(now, cx);
        if self.keyed && !self.keys.contains_focused(window, cx) {
            // What had them is gone.
            window.focus(&self.keys, cx);
        }
        let show = self.show.clone();
        let theme = cx.theme();
        let (colors, family, still) = (theme.colors(), theme.font_family(), theme.reduced_motion());
        let shadows = theme.shadows();
        // Of the places of the desktop, which aren't everywhere counted in the
        // pixels a window is drawn in.
        let scale = self.scale;
        let native = Native::of(window);
        // It is drawn for where its window will be as this is seen.
        let stand = self.stand(now);
        let area = native.is_some().then_some(stand.window);
        self.drawn = area.map(|area| (now, area));
        let origin = area.map_or((0., 0.), |area| (area.x as f32, area.y as f32));
        let (room, rests) = (stand.room(scale, self.place), self.rests.unwrap_or(stand));
        let about = self.about((rests.window.x as f32, rests.window.y as f32), scale, cx);
        let rests = rests.room(scale, self.place);
        let held = !matches!(self.way, Way::Rests | Way::Lands(_));
        let carried = self.spent || matches!(&self.way, Way::Held(hold) if hold.moved);
        let travels = !matches!(self.way, Way::Rests);
        let writes = self.home.read(cx).settings.writes;
        let ball = self.home.read(cx).ball.clone();
        let is_home = ball.borrow().is_home(now);
        let opacity = {
            let mut face = self.face.borrow_mut();
            let face = &mut *face;
            face.bar.keeps_still(still);
            face.words.keeps_still(still);
            face.since.keeps_still(still);
            // Out, it says it where it is.
            let text = if is_home && show.card.is_none() {
                show.says.text.as_str()
            } else {
                ""
            };
            face.words.says_of(show.says.who.as_deref(), text, show.says.unsure, now, window, cx);
            face.words
                .shimmers(show.says.shimmers && !text.is_empty(), now);
            face.since.says(
                show.since.as_deref().unwrap_or_default(),
                0,
                now,
                window,
                cx,
            );
            face.row.holds(&show.ends, still, now);
            face.pieces.holds(show.card.as_ref(), now);
            face.bar.line(now)
        };
        let slots: Vec<(End, bool, f32, Option<f32>)> = {
            let mut face = self.face.borrow_mut();
            let slots = face.row.slots.iter_mut();
            slots
                .map(|slot| {
                    let (shown, grown) = slot.now(now);
                    let grown = (!slot.is_settled()).then_some(grown);
                    (slot.end, !slot.gone, shown, grown)
                })
                .collect()
        };
        let mut ends: Vec<AnyElement> = slots
            .into_iter()
            .map(|(end, live, shown, grown)| {
                let button = self.end(end, live, grown, cx);
                div()
                    // Apart from the bar, where a press opens the card.
                    .when(!matches!(end, End::Window | End::Key), |end| end.occlude())
                    .flex()
                    .opacity((shown * opacity).clamp(0., 1.))
                    .child(button)
                    .into_any_element()
            })
            .collect();
        self.peeks(window, cx);
        let mut cards = self.cards(still, now, cx);
        let mut parts = self.parts(still, now, window, cx);
        let mut notes = self.notes(still, now, cx);
        let holds = cx.listener(|pill: &mut Self, event: &MouseDownEvent, _, cx| {
            let does = pill.takes_press(event.position);
            if let Way::Held(hold) = &mut pill.way {
                hold.opens = true;
                if does {
                    pill.home.read(cx).ball.borrow_mut().orb.is_pushed();
                }
            }
        });
        let clicks = cx.listener(|pill: &mut Self, event: &gpui::ClickEvent, _, cx| {
            pill.takes_press(event.position());
            pill.is_pressed(cx);
        });
        let ink = Ink {
            color: if show.quiet { colors.ink_2 } else { colors.ink }.into(),
            unsure: colors.ink_3.into(),
            name: colors.ink_2.into(),
        };
        let quiet = Ink {
            color: colors.ink_3.into(),
            unsure: colors.ink_3.into(),
            name: colors.ink_3.into(),
        };
        let mark = if writes {
            IconName::TextAa
        } else {
            IconName::SpeakerHigh
        };
        let mark_color = Hsla::from(colors.ink_2);
        let is_red = self.is_red(show.mark);
        let lively = self.lively;
        let frames = self.frames.0.clone();
        let taken = cx.entity().downgrade();
        let (let_go, opened) = (taken.clone(), taken.clone());
        let writes_here = show.card.is_none();
        let language = self.home.read(cx).language();
        let write = language.pick("Write, or see what is under way", "Écrire, ou voir ce qui est en cours");
        let red = Hsla::from(colors.red);
        let read = show.read(self.home.read(cx).shown.view.status, language);
        let pointed = {
            let mut face = self.face.borrow_mut();
            let to = if writes_here && self.over && !carried { 1. } else { 0. };
            if still { face.pointed.set(to) } else { face.pointed.go(to, How::SHOW, now) }
            face.pointed.value(now)
        };
        let (face, painted) = (self.face.clone(), self.face.clone());
        let painted_ball = ball.clone();

        let all = canvas(
            move |bounds, window, cx| {
                let mut face = face.borrow_mut();
                let face = &mut *face;
                let mut ball = ball.borrow_mut();
                let wide: Vec<f32> = ends
                    .iter_mut()
                    .map(|end| f32::from(measured(end, None, window, cx).width))
                    .collect();
                let pieces = face.pieces.0.iter().zip(&mut cards);
                let high: Vec<f32> = pieces
                    .map(|(piece, card)| f32::from(measured(card, Some(piece.card.wide()), window, cx).height))
                    .collect();
                let there = face.pieces.0.iter().zip(&high).filter(|(piece, _)| !piece.gone);
                let high_of = |is: fn(&Card) -> bool| {
                    there.clone().find(|(piece, _)| is(&piece.card)).map(|(_, high)| *high)
                };
                let asks = high_of(|card| matches!(card, Card::Approval(_) | Card::Reads(_)));
                let card = high_of(|card| !matches!(card, Card::Approval(_) | Card::Reads(_) | Card::One(_)));
                // On whole pixels, for the lines between them to be sharp.
                let sharp = window.scale_factor();
                let high: Vec<f32> = parts
                    .iter_mut()
                    .map(|part| f32::from(measured(part, Some(bar::ONE), window, cx).height))
                    .map(|high| (high * sharp).round() / sharp)
                    .collect();
                let one = matches!(show.card, Some(Card::One(_)))
                    .then(|| face.folds.measured(&high, still, now))
                    .or(asks);
                let holds_now = Holds {
                    ball: ball.is_home(now),
                    words: face.words.width(),
                    leads: show.leads,
                    since: face.since.width(),
                    mark: match show.mark {
                        Some(Mark::Answers) => bar::MARK,
                        Some(Mark::Red) => bar::RED,
                        None => 0.,
                    },
                    ends: face.row.measured(&wide, still, now),
                    card,
                    one,
                    // Over what the user writes, it stays where they do.
                    about: about.filter(|_| asks.is_some()),
                    held,
                };
                face.bar.holds(&holds_now, &rests, now);
                let shape = face.bar.shape(&room, now);
                let mut goes = face.bar.clone();
                ball.bar_goes(move |now| {
                    let (x, y, across) = goes.shape(&room, now).ball;
                    ((origin.0 + x * scale, origin.1 + y * scale), across * scale)
                });
                ball.bar_reaches(area.map(|area| {
                    let (right, bottom) = (area.x + area.width, area.y + area.height);
                    [area.x, area.y, right, bottom].map(|at| at as f32)
                }));
                ball.bar_covers([
                    origin.0 + shape.left * scale,
                    origin.1 + shape.top * scale,
                    origin.0 + (shape.left + shape.wide) * scale,
                    origin.1 + (shape.top + shape.high) * scale,
                ]);

                let at = |x: f32, y: f32| bounds.origin + point(px(x), px(y));
                let radius = px(shape.radius);
                let mut surface = div()
                    .id("bar")
                    .when(writes_here, |bar| {
                        focus::read(bar.role(Role::Button).aria_label(write), move |_, cx| {
                            let _ = opened.update(cx, |pill, cx| pill.write(true, cx));
                        })
                    })
                    .size_full()
                    .rounded(radius)
                    .bg(mix(colors.surface, colors.hover, pointed))
                    .when(writes_here, |bar| bar.cursor_pointer())
                    .opacity(shape.opacity)
                    .map(|bar| {
                        if native.is_some() {
                            bar.on_mouse_down(MouseButton::Left, holds)
                        } else {
                            bar.on_click(clicks)
                        }
                    })
                    .elevated(radius, raised(shadows, shape.lift))
                    .into_any_element();
                let long = size(px(shape.wide), px(shape.high));
                let within = Bounds::new(at(shape.left, shape.top), long);
                surface.prepaint_as_root(
                    within.origin,
                    long.map(AvailableSpace::Definite),
                    window,
                    cx,
                );
                let mut bands = Vec::with_capacity(parts.len());
                window.with_content_mask(Some(ContentMask { bounds: within }), |window| {
                    let (left, top, right) = shape.inside();
                    let mut down = top;
                    for (fold, part) in face.folds.0.iter_mut().zip(&mut parts) {
                        let from = at(left, down);
                        let band = Bounds::new(from, size(px(bar::ONE), px(fold.now(now).0)));
                        window.with_content_mask(Some(ContentMask { bounds: band }), |window| {
                            part.prepaint_at(from, window, cx);
                        });
                        bands.push(band);
                        down += f32::from(band.size.height);
                    }
                    for (slot, end) in face.row.slots.iter_mut().zip(&mut ends) {
                        let x = right - 4. - slot.reach(now);
                        end.prepaint_at(at(x, top + 4.), window, cx);
                    }
                    for card in &mut cards {
                        card.prepaint_at(at(left, top), window, cx);
                    }
                });
                face.shapes.clear();
                face.shapes.push(within);
                let high: Vec<f32> = notes
                    .iter_mut()
                    .map(|note| f32::from(measured(note, Some(bar::CARD), window, cx).height))
                    .collect();
                // The oldest is left out where there is no room for all.
                let above = face.above;
                let there = if above {
                    shape.top - UNDER
                } else {
                    room.tall - shape.top - shape.high - UNDER
                };
                let mut over: f32 = -there;
                for (note, high) in face.notes.iter().zip(&high) {
                    over += if note.gone { 0. } else { high + UNDER };
                }
                let mut fits = Vec::with_capacity(notes.len());
                let mut far = UNDER;
                let x = room.left(bar::CARD);
                for ((note, element), high) in face.notes.iter_mut().zip(&mut notes).zip(&high) {
                    let left_out = !note.gone && over > 0.;
                    fits.push(!left_out);
                    if left_out {
                        over -= high + UNDER;
                        continue;
                    }
                    let away = far + note.under.value(now);
                    let y = if above { shape.top - away - high } else { shape.top + shape.high + away };
                    let place = at(x, y);
                    element.prepaint_at(place, window, cx);
                    if !note.gone {
                        face.shapes.push(Bounds::new(place, size(px(bar::CARD), px(*high))));
                        far += high + UNDER;
                    }
                }
                let mut fits = fits.into_iter();
                notes.retain(|_| fits.next().unwrap_or(true));
                // Carried, nothing in it is under the pointer.
                let cover = carried.then(|| {
                    let mut cover =
                        div().size_full().occlude().cursor(CursorStyle::ClosedHand).into_any_element();
                    let long = long.map(AvailableSpace::Definite);
                    cover.prepaint_as_root(within.origin, long, window, cx);
                    cover
                });
                if let Some(area) = area.filter(|_| !travels) {
                    let pixels = |points: Pixels| (f32::from(points) * scale).round() as i32;
                    let parts = face.shapes.iter().map(|shape| {
                        let from = shape.origin - bounds.origin;
                        Area {
                            x: area.x + pixels(from.x),
                            y: area.y + pixels(from.y),
                            width: pixels(shape.size.width),
                            height: pixels(shape.size.height),
                        }
                    });
                    screen::quiet::shows(area, parts.collect());
                }
                (surface, ends, cards, parts, bands, notes, cover, shape, within)
            },
            move |bounds,
                  (mut surface, mut ends, mut cards, mut parts, bands, mut notes, cover, shape, within),
                  window,
                  cx| {
                // Heard of before what is pressed hears of it, buttons too:
                // the bar is held by any part of it.
                window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                    if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                        let _ = taken.update(cx, |pill, cx| pill.is_taken(event, window, cx));
                    }
                });
                window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                    if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                        let _ = let_go.update(cx, |pill, cx| pill.is_let_go(event, window, cx));
                    }
                });
                let mut face = painted.borrow_mut();
                let face = &mut *face;
                let mut ball = painted_ball.borrow_mut();
                for note in &mut notes {
                    note.paint(window, cx);
                }
                surface.paint(window, cx);
                window.with_content_mask(Some(ContentMask { bounds: within }), |window| {
                    let there = shape.line * shape.opacity;
                    let (left, top, right) = shape.inside();
                    let wide = right - left;
                    let at = |x: f32| {
                        bounds.origin + point(px(left + x), px(top + (bar::HIGH - 20.) / 2.))
                    };
                    // Never under what is at its end.
                    let end = face
                        .row
                        .slots
                        .iter_mut()
                        .map(|slot| slot.reach(now) * slot.now(now).0.min(1.))
                        .fold(0., f32::max);
                    let since = face.since.width();
                    let taken = 4. + end + if end > 0. { 2. } else { 0. };
                    let after = wide - taken - if since > 0. { since + 12. } else { 0. };
                    let room = after - shape.words;
                    let reach = face.words.reach(now) - shape.gone;
                    let seen = InSight {
                        gone: shape.gone,
                        room: (reach > room + 0.5).then_some(room),
                    };
                    face.words
                        .paint(at(shape.words), ink, seen, there, now, window);
                    let reach = face.since.reach(now).max(since);
                    face.since.paint(
                        at(wide - taken - reach - if end > 0. { 6. } else { 8. }),
                        quiet,
                        InSight::default(),
                        there,
                        now,
                        window,
                    );
                    let ((x, y), grown, marked) = shape.mark;
                    let middle = bounds.origin + point(px(x), px(y));
                    if marked * there > 0.01 && is_red {
                        let across = px(bar::RED * grown);
                        let place = Bounds::centered_at(middle, size(across, across));
                        let color = red.opacity(marked * there);
                        window.paint_quad(fill(place, color).corner_radii(across / 2.));
                    } else if marked * there > 0.01 {
                        let place = Bounds::centered_at(middle, size(px(bar::MARK), px(bar::MARK)));
                        let _ = window.paint_svg(
                            place,
                            mark.path().into(),
                            None,
                            scaled(grown, place, window.scale_factor()),
                            mark_color.opacity(marked * there),
                            cx,
                        );
                    }
                    for end in &mut ends {
                        end.paint(window, cx);
                    }
                    for card in &mut cards {
                        card.paint(window, cx);
                    }
                    for (part, band) in parts.iter_mut().zip(bands) {
                        window.with_content_mask(Some(ContentMask { bounds: band }), |window| {
                            part.paint(window, cx);
                        });
                    }
                });
                if let Some(is) = ball.in_bar(now) {
                    ball.orb.lives(now);
                    let middle = bounds.origin
                        + point(
                            px((is.middle.0 - origin.0) / scale),
                            px((is.middle.1 - origin.1) / scale),
                        );
                    let cast = Cast {
                        middle,
                        across: is.across / scale,
                        pull: is.pull,
                        opacity: shape.opacity,
                    };
                    let share = ball.bar_share(now);
                    ball.orb.paint_share(cast, share, window, cx);
                    ball.dot.paint(cast, share, now, window, cx);
                }
                if let Some(mut cover) = cover {
                    cover.paint(window, cx);
                }
                if travels {
                    // Its window is to go where this was drawn for.
                    window.on_next_frame(move |_, _| {
                        let _ = frames.unbounded_send(());
                    });
                }
                let moves = travels
                    || face.beside.moves()
                    || face.pointed.moves()
                    || lively && ball.is_in_bar()
                    || ball.moves()
                    || face.bar.moves()
                    || face.row.moves()
                    || face.words.moves()
                    || face.since.moves()
                    || face.pieces.moves(still, now)
                    || face.folds.moves()
                    || ball.dot.moves()
                    || face
                        .notes
                        .iter()
                        .any(|note| note.gone || note.shown.moves() || note.under.moves());
                if face.words.goes() {
                    coming.drew(began, cx);
                }
                if moves {
                    window.request_animation_frame();
                }
            },
        )
        .size_full();
        div()
            .id("pill")
            .role(Role::Group)
            .aria_label(words::NAME)
            .track_focus(&self.keys)
            .size_full()
            .font_family(family)
            .text_color(colors.ink)
            .capture_key_down(cx.listener(Self::on_arrow))
            .on_key_down(cx.listener(Self::on_key))
            // Its words are drawn by hand: they are here for who doesn't see
            // them.
            .children(read.map(|(words, comes)| {
                let live = if comes { Live::Polite } else { Live::Off };
                div()
                    .id("says")
                    .role(Role::Label)
                    .aria_label(words.clone())
                    .aria_value(words)
                    .a11y_synthetic_children(move |node| node.parent_node().set_live(live))
                    .absolute()
                    .size_full()
            }))
            .child(all)
    }
}

/// The shadow of the bar: that of what floats, and that of what is raised with
/// it as it is lifted.
fn raised(shadows: &tokens::Shadows, lift: f32) -> Vec<BoxShadow> {
    let mut all = elevation(shadows.overlay);
    if lift > 0. {
        let more = elevation(shadows.raised).into_iter();
        all.extend(more.filter(|shadow| shadow.blur_radius > px(0.)).map(|shadow| BoxShadow {
            color: shadow.color.opacity(lift.min(1.)),
            ..shadow
        }));
    }
    all
}

/// As large as `share` of `place`, around its middle.
fn scaled(share: f32, place: Bounds<Pixels>, scale: f32) -> gpui::TransformationMatrix {
    let middle = place.center().scale(scale);
    gpui::TransformationMatrix::unit()
        .translate(middle)
        .scale(size(share, share))
        .translate(middle.map(|at| -at))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_square_that_stops_is_in_the_middle_of_its_button() {
        for scale in [1., 1.25, 1.5, 1.75, 2., 2.25, 3.] {
            let across = (Square::across(scale) * scale).round();
            let button = (28. * scale).round();
            assert_eq!((button - across) % 2., 0., "at {scale}");
            assert!((across - Square::ACROSS * scale).abs() <= 1.5, "at {scale}");
        }
    }

    #[test]
    fn the_agent_s_pointer_is_followed_on_its_way() {
        let now = Instant::now();
        let told = conversation::engine::Pointer {
            at: Pixel { x: 500, y: 100 },
            over: Duration::from_millis(400),
            onto: None,
            moves: 1,
            presses: 0,
        };
        let mut goes = Goes::default();
        // It comes out of the ball, wherever the user's own pointer is.
        let ball = (100., 100.);
        assert_eq!(goes.follow(Some(told), ball, now), Some((100., 100.)));
        let half = goes.follow(Some(told), ball, now + Duration::from_millis(200)).expect("a place");
        assert!(half.0 > 150. && half.0 < 450.);
        assert_eq!(goes.follow(Some(told), ball, now + Duration::from_millis(500)), Some((500., 100.)));
        assert_eq!(goes.follow(None, ball, now), None);
    }
}
