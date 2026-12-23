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
mod landing;
mod place;
mod row;
mod setup;
mod show;
mod written;

#[cfg(feature = "pictures")]
pub use self::landing::{Goal, Print};
use self::{
    bar::{Bar, Holds},
    card::Pieces,
    landing::Landing,
    place::{AROUND, Hold, Lands, Stand, TALL, WIDTH, Way},
    row::Row,
    show::{End, Past, Seen, Show},
};
use crate::{
    awake::Frames,
    ball::{Calls, Spot},
    home::Home,
    motion::{How, Value},
    native::{self, Key, Native, Screen},
    orb::{Cast, Mood},
    preferences,
    saying::{Ink, Saying, Seen as InSight},
    words,
};
use agents::Answer;
use conversation::{Command, Settings, Status, settings::Place};
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, Elevated as _, IconName, SegmentedControl,
    TextArea, TextAreaEvent, elevation, tokens,
};
use futures::{
    FutureExt as _, StreamExt as _,
    channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded},
};
use gpui::{
    AnyElement, App, AppContext as _, AvailableSpace, Bounds, BoxShadow, ContentMask, Context,
    CursorStyle, DispatchPhase, Entity, Focusable as _, FontWeight, Hsla, InteractiveElement as _, IntoElement,
    KeyDownEvent, MouseButton, MouseDownEvent, MouseUpEvent, ParentElement as _, Pixels,
    PlatformInput, Render, RenderOnce, ScrollHandle, Size,
    StatefulInteractiveElement as _, Styled as _, Transformation, Window,
    WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions, canvas, div, point,
    prelude::FluentBuilder as _, px, size, svg,
};
use screen::{
    machine::{Area, Point as Pixel},
    marks::Shape as Drawn,
};
use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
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
/// What a question is about, around the tip of the pointer.
const ABOUT: (f32, f32) = (52., 18.);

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
        titlebar: None,
        kind: WindowKind::PopUp,
        focus: false,
        // Shown once it is without a frame.
        show: !cfg!(any(windows, target_os = "macos")),
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        // It is never the active window, and moves as smoothly as one.
        inactive_frame_interval: None,
        ..Default::default()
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
                cx.update(|cx| cx.quit());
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
    notes: Vec<Note>,
    /// The notes are over the bar, and how much of them is there: they go
    /// from one side to the other unseen.
    above: bool,
    beside: Value,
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
    home: Entity<Home>,
    composer: Entity<TextArea>,
    /// Of the command asked for, and of an answer.
    reading: ScrollHandle,
    answered: ScrollHandle,
    face: Rc<RefCell<Face>>,
    past: Past,
    /// What it shows, as last looked at.
    show: Show,
    goes: Goes,
    /// The user wants the tool asked for to be allowed from now on.
    always: bool,
    /// The pointer is on the bar, or was a moment ago.
    over: bool,
    left: Option<Instant>,
    /// The user writes.
    writing: bool,
    keyboard: Option<bool>,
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
}

/// The square of the button that stops, `.0` as large as it is to be: small,
/// with round corners as all that is around it, and of the colour of its
/// button. The icon fndn has for it is larger, and its corners are sharp.
#[derive(IntoElement)]
struct Square(f32);

impl Square {
    const ACROSS: f32 = 8.;
    const ROUND: f32 = 3.;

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
            if !window.is_window_active() && empty {
                pill.write(false, cx);
            }
        })
        .detach();
        let place = home.read(cx).settings.place;
        Self {
            rate: Frames::of("pill"),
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
                notes: Vec::new(),
                above: place::part(place).1 == 1.,
                beside: Value::new(1.),
                shapes: Vec::new(),
            })),
            past: Past::default(),
            show: Show::default(),
            goes: Goes::default(),
            always: false,
            over: false,
            left: None,
            writing: false,
            keyboard: None,
            way: Way::Rests,
            place,
            rests: None,
            goal: None,
            spent: false,
            escapes: false,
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
        screen: Screen,
        cx: &mut Context<Self>,
    ) {
        (self.at, self.over, self.writing) = (Some(now), over, writing.is_some());
        if let Some(words) = writing
            && self.composer.read(cx).text() != words
        {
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

    /// Closes the field.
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
        if home.shown.view.asked.is_none() {
            self.always = false;
        } else if home.hidden {
            // It waits for the user, who couldn't know of it.
            let home = self.home.clone();
            cx.defer(move |cx| home.update(cx, |home, cx| home.show(cx)));
        }
        self.sees(self.now(), cx);
        cx.notify();
    }

    /// Works out what there is to show, and where the ball is wanted.
    /// Whether that changed.
    fn sees(&mut self, now: Instant, cx: &mut Context<Self>) -> bool {
        let home = self.home.read(cx);
        let ball = home.ball.clone();
        let still = cx.theme().reduced_motion();
        let mut ball = ball.borrow_mut();
        let seen = |out: bool| Seen {
            shown: &home.shown,
            settings: &home.settings,
            hidden: home.hidden,
            over: self.over,
            writing: self.writing,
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
        ball.says.clone_from(&show.says);
        drop(ball);
        let changed = show != self.show;
        self.show = show;
        changed
    }

    /// Looks at the sound, and at the pointer: what the window is to be.
    fn look(&mut self, native: Option<Native>, cx: &mut Context<Self>) -> Wish {
        self.looks = self.looks.wrapping_add(1);
        let now = self.now();
        let (hidden, levels, ball) = {
            let home = self.home.read(cx);
            (home.hidden, home.levels(), home.ball.clone())
        };
        if self.sees(now, cx) {
            cx.notify();
        }
        let seen = { self.face.borrow_mut().bar.is_seen(now) };
        if !seen {
            if matches!(self.way, Way::Held(_)) {
                self.way = Way::Rests;
            }
            self.goal = None;
            self.home.update(cx, |home, _| home.held = false);
            // Started again from the desktop, it comes back.
            if self.looks.is_multiple_of(10) {
                self.home.update(cx, |home, cx| home.answer_the_door(cx));
            }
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
        let over = (inside || held || self.over)
            && self
                .left
                .is_none_or(|left| now.saturating_duration_since(left) < GRACE)
            && !self.writing;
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
        let rests = matches!(mood, Mood::Away | Mood::Waits | Mood::Sleeps)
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
            } else {
                rest
            },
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
                if opens && self.show.card.is_none() {
                    self.write(true, cx);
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

    /// Opens the field to write in, or closes it.
    fn write(&mut self, writing: bool, cx: &mut Context<Self>) {
        if self.writing != writing {
            self.writing = writing;
            self.keyboard = Some(writing);
            self.sees(self.now(), cx);
            cx.notify();
        }
    }

    fn send(&mut self, cx: &mut Context<Self>) {
        let text = self.composer.read(cx).text().trim().to_string();
        if !text.is_empty() {
            self.composer
                .update(cx, |composer, cx| composer.set_text("", cx));
            let home = self.home.read(cx);
            home.tell(Command::Tell(text));
            // It takes in what it is given.
            home.ball.borrow_mut().orb.is_pushed();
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

    fn button(id: &'static str, icon: IconName) -> Button {
        Button::new(id)
            .icon(icon)
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::Sm)
    }

    /// A button of an icon alone, `grown` as large as it is to be.
    fn grows(id: &'static str, icon: IconName, grown: Option<f32>, color: Hsla) -> Button {
        match grown {
            // GPUI scales a drawing, and not what holds it.
            Some(grown) => Button::new(id)
                .picture(
                    svg()
                        .path(icon.path())
                        .size(px(15.))
                        .text_color(color)
                        .with_transformation(Transformation::scale(size(grown, grown))),
                )
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Sm),
            None => Self::button(id, icon),
        }
    }

    /// The button that stops, quiet until the pointer is on it.
    fn stop(id: &'static str, grown: Option<f32>) -> Button {
        Button::new(id)
            .picture(Square(grown.unwrap_or(1.)))
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::Sm)
            .muted()
    }

    fn end(&self, end: End, live: bool, grown: Option<f32>, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        let home = self.home.read(cx);
        let language = home.language();
        let muted = home.shown.muted;
        let writes = home.settings.writes;
        let shortcut = |keys: &str| (!keys.is_empty()).then(|| words::keys(keys));
        let keys = shortcut(&home.settings.shortcut);
        let on = |does: fn(&mut Self, &mut Context<Self>)| {
            cx.listener(move |pill: &mut Self, _: &gpui::ClickEvent, _, cx| {
                if live {
                    does(pill, cx);
                }
            })
        };
        let quiet = Hsla::from(colors.ink_3);
        match end {
            End::Stop => Self::stop("stop", grown)
                .tooltip(
                    language.pick("Stop", "Arrêter"),
                    Some(language.pick("Esc twice", "Échap deux fois")),
                )
                .on_click(on(|pill, cx| pill.home.read(cx).tell(Command::Stop)))
                .into_any_element(),
            End::Switch => {
                let home = self.home.downgrade();
                let keys = shortcut(&self.home.read(cx).settings.writes_shortcut);
                let name = language.pick("Voice or text", "Voix ou texte");
                div()
                    .id("switch")
                    .child(
                        SegmentedControl::new("voice-or-text", usize::from(writes))
                            .small()
                            .segment_width(px(24.))
                            .icon(IconName::SpeakerHigh)
                            .icon(IconName::TextAa)
                            .on_change(move |to, _, cx| {
                                let _ = home.update(cx, |home, cx| {
                                    home.ball.borrow_mut().orb.is_pushed();
                                    home.change(|settings| settings.writes = to == 1, cx);
                                });
                            }),
                    )
                    .tooltip(move |_, cx| {
                        fndn::Tooltip::build(name, keys.clone().map(Into::into), cx)
                    })
                    .into_any_element()
            }
            End::Between => div()
                .flex()
                .items_center()
                .justify_center()
                .w(px(9.))
                .h(px(28.))
                .child(div().w(px(1.)).h(px(16.)).bg(colors.line))
                .into_any_element(),
            End::Microphone => {
                let icon = if muted {
                    IconName::MicrophoneSlash
                } else {
                    IconName::Microphone
                };
                let color = if muted { colors.ink.into() } else { quiet };
                Self::grows("microphone", icon, grown, color)
                    .when(!muted, Button::muted)
                    .tooltip(
                        if muted {
                            language.pick("Turn the microphone on", "Activer le micro")
                        } else {
                            language.pick("Turn the microphone off", "Couper le micro")
                        },
                        keys,
                    )
                    .on_click(on(|pill, cx| {
                        pill.home.update(cx, |home, _| home.toggle_microphone());
                    }))
                    .into_any_element()
            }
            End::Settings => Self::grows("settings", IconName::Gear, grown, quiet)
                .muted()
                .tooltip(language.pick("Settings", "Réglages"), None::<String>)
                .on_click(on(|pill, cx| preferences::open(&pill.home, cx)))
                .into_any_element(),
            End::Hide => Self::grows("hide", IconName::X, grown, quiet)
                .muted()
                .tooltip(language.pick("Hide", "Masquer"), keys)
                .on_click(on(|pill, cx| {
                    pill.home.update(cx, |home, cx| home.hide(cx))
                }))
                .into_any_element(),
            End::Retry => Button::new("retry")
                .icon(IconName::ArrowClockwise)
                .label(language.pick("Try again", "Réessayer"))
                .variant(ButtonVariant::Secondary)
                .size(ButtonSize::Sm)
                .on_click(on(|pill, cx| pill.home.read(cx).tell(Command::Anew)))
                .into_any_element(),
            End::No => Button::new("no")
                .label(language.pick("No", "Non"))
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Sm)
                .on_click(on(|pill, cx| pill.answers(Answer::Deny, cx)))
                .into_any_element(),
            End::Yes => Button::new("yes")
                .label(language.pick("Yes", "Oui"))
                .variant(ButtonVariant::Accent)
                .size(ButtonSize::Sm)
                .on_click(on(|pill, cx| pill.answers(Answer::Allow, cx)))
                .into_any_element(),
        }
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

    /// The field to write in, in the bar.
    fn field(
        &self,
        pops: &card::Pops,
        shown: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let language = self.home.read(cx).language();
        let empty = self.composer.read(cx).text().trim().is_empty();
        self.composer.update(cx, |composer, cx| {
            composer.set_placeholder(
                language.pick("What do you want done?", "Que voulez-vous faire ?"),
                cx,
            );
        });
        let focus = self.composer.focus_handle(cx);
        if pops.live && !focus.is_focused(window) {
            window.focus(&focus, cx);
        }
        let live = pops.live;
        // At the foot of the bar, as that makes room for one more line.
        let foot = self.face.borrow_mut().bar.high(pops.now) - 32.;
        div()
            .id(if live { "field" } else { "field-gone" })
            .relative()
            .w(px(bar::CARD))
            .min_h(px(bar::HIGH))
            .pl(px(bar::TO_WORDS))
            .pr(px(40.))
            .py(px(4.))
            .opacity(shown)
            .text_size(px(tokens::TEXT_SM))
            .line_height(px(18.))
            .child(Self::keeps(div().py(px(5.)).child(self.composer.clone()), None, cx))
            .child(
                div().absolute().right(px(4.)).top(px(foot)).child(
                    pops.pressed(
                        0,
                        Button::new("send")
                            .icon(if empty {
                                IconName::X
                            } else {
                                IconName::ArrowUp
                            })
                            .variant(if empty {
                                ButtonVariant::Ghost
                            } else {
                                ButtonVariant::Primary
                            })
                            .size(ButtonSize::Sm)
                            .tooltip(
                                if empty {
                                    language.pick("Close", "Fermer")
                                } else {
                                    language.pick("Send", "Envoyer")
                                },
                                Some(if empty { "Esc" } else { "Enter" }),
                            )
                            .on_click(cx.listener(move |pill, _, _, cx| {
                                if live {
                                    pill.send(cx);
                                }
                            })),
                    ),
                ),
            )
            .into_any_element()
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
                        Button::new(("away", id))
                            .icon(IconName::X)
                            .variant(ButtonVariant::Ghost)
                            .size(ButtonSize::Sm)
                            .muted()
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
        self.sees(now, cx);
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
            face.words.says(text, show.says.unsure, now, window, cx);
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
                    // Apart from the bar, where a press opens the field.
                    .occlude()
                    .flex()
                    .opacity((shown * opacity).clamp(0., 1.))
                    .child(button)
                    .into_any_element()
            })
            .collect();
        let mut cards = self.cards(still, now, window, cx);
        let mut notes = self.notes(still, now, cx);
        let holds = cx.listener(|pill, _, _, cx| {
            if let Way::Held(hold) = &mut pill.way {
                hold.opens = true;
                pill.home.read(cx).ball.borrow_mut().orb.is_pushed();
            }
        });
        let clicks = cx.listener(|pill: &mut Self, _: &gpui::ClickEvent, _, cx| {
            if pill.show.card.is_none() {
                pill.write(true, cx);
            }
        });
        let ink = Ink {
            color: colors.ink.into(),
            unsure: colors.ink_3.into(),
        };
        let quiet = Ink {
            color: colors.ink_3.into(),
            unsure: colors.ink_3.into(),
        };
        let mark = if writes {
            IconName::TextAa
        } else {
            IconName::SpeakerHigh
        };
        let mark_color = Hsla::from(colors.ink_2);
        let field = show.card == Some(show::Card::Writes);
        let lively = self.lively;
        let frames = self.frames.0.clone();
        let taken = cx.entity().downgrade();
        let let_go = taken.clone();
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
                let high: Vec<f32> = cards
                    .iter_mut()
                    .map(|card| f32::from(measured(card, Some(bar::CARD), window, cx).height))
                    .collect();
                let card = face
                    .pieces
                    .0
                    .iter()
                    .zip(&high)
                    .find(|(piece, _)| !piece.gone)
                    .map(|(_, high)| *high);
                let holds_now = Holds {
                    ball: ball.is_home(now),
                    words: face.words.width(),
                    leads: show.leads,
                    since: face.since.width(),
                    mark: show.mark,
                    ends: face.row.measured(&wide, still, now),
                    apart: matches!(show.ends.first(), Some(End::Retry | End::Switch)),
                    card: card.filter(|_| !field),
                    field: card.filter(|_| field),
                    about,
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
                    .size_full()
                    .rounded(radius)
                    .bg(colors.surface)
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
                window.with_content_mask(Some(ContentMask { bounds: within }), |window| {
                    let (left, top, right) = shape.inside();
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
                (surface, ends, cards, notes, cover, shape, within)
            },
            move |bounds,
                  (mut surface, mut ends, mut cards, mut notes, cover, shape, within),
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
                    if marked * there > 0.01 {
                        let middle = bounds.origin + point(px(x), px(y));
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
                    || lively && ball.is_in_bar()
                    || ball.moves()
                    || face.bar.moves()
                    || face.row.moves()
                    || face.words.moves()
                    || face.since.moves()
                    || face.pieces.moves(still, now)
                    || face
                        .notes
                        .iter()
                        .any(|note| note.gone || note.shown.moves() || note.under.moves());
                if moves {
                    window.request_animation_frame();
                }
            },
        )
        .size_full();
        div()
            .size_full()
            .font_family(family)
            .text_color(colors.ink)
            .on_key_down(cx.listener(|pill, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    if matches!(pill.way, Way::Held(_)) || pill.escapes {
                        // It is put back where it was: see `held`.
                    } else if pill.writing {
                        pill.write(false, cx);
                    } else {
                        pill.home.read(cx).tell(Command::Stop);
                    }
                }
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
