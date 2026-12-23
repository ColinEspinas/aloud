//! The bar over the other windows, the home of the ball: as wide as what
//! there is to say, it becomes the question itself, and folds back around
//! the next words.
//!
//! Its window is larger than what it shows, and never changes size: what
//! moves in it moves by itself, without the window being drawn twice at two
//! sizes. Everywhere else in it, the pointer goes through to the windows
//! under.

mod approval;
mod bar;
mod card;
mod row;
mod setup;
mod show;
mod written;

use self::{
    bar::{Bar, Holds, Room},
    card::Pieces,
    row::Row,
    show::{End, Past, Seen, Show},
};
use crate::{
    awake::Frames,
    ball::{Calls, Spot},
    home::Home,
    motion::{How, Value},
    native::{self, Native, Screen},
    orb::{Cast, Mood},
    preferences,
    saying::{Ink, Saying, Seen as InSight},
    words,
};
use agents::Answer;
use conversation::{Command, Status, settings::Place};
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, Elevated as _, IconName, SegmentedControl,
    TextArea, TextAreaEvent, elevation, tokens,
};
use gpui::{
    AnyElement, App, AppContext as _, AvailableSpace, Bounds, ContentMask, Context, Entity,
    Focusable as _, FontWeight, Hsla, InteractiveElement as _, IntoElement, KeyDownEvent,
    MouseButton, ParentElement as _, Pixels, Render, ScrollHandle, Size,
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

/// The window: room for the bar to step aside, and for a card and its shadow.
const WIDTH: f32 = 1040.;
const TALL: f32 = 620.;
const AROUND: f32 = 24.;
/// From the edges of the screen.
const EDGE: f32 = 12.;
/// Between the bar and the notes under it.
const UNDER: f32 = 8.;
/// How often it is looked at, and while the pointer is near.
const LOOK: Duration = Duration::from_millis(16);
const CLOSE_LOOK: Duration = Duration::from_millis(12);
/// While its window moves.
const HELD_LOOK: Duration = Duration::from_millis(5);
/// While it is put away.
const AWAY_LOOK: Duration = Duration::from_millis(40);
/// Later than this, it is told in the log.
const LATE: Duration = Duration::from_millis(250);
/// How far the pointer goes before the bar goes with it.
const HELD: i32 = 5;
/// How long the buttons stay once the pointer left.
const GRACE: Duration = Duration::from_millis(260);
/// How long the ball asks with all its heart.
const PATIENCE: Duration = Duration::from_secs(20);
/// From how far the ball sees the user's pointer, in its own widths.
const SIGHT: f32 = 16.;
/// What a question is about, around the tip of the pointer.
const ABOUT: (f32, f32) = (52., 18.);

pub fn open(home: Entity<Home>, cx: &mut App) {
    let whole = size(px(WIDTH), px(TALL));
    let screen = cx
        .primary_display()
        .map(|display| display.visible_bounds())
        .unwrap_or_default();
    let place = point(
        screen.origin.x + (screen.size.width - whole.width) / 2.,
        screen.origin.y + px(EDGE - AROUND),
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
            let pill = window.update(cx, |_, _, cx| cx.weak_entity())?;
            Ok((native, pill))
        });
        let (native, pill) = match opened {
            Ok(opened) => opened,
            Err(error) => {
                log::error!("the pill could not be opened: {error:#}");
                cx.update(|cx| cx.quit());
                return;
            }
        };
        if let Some(native) = native {
            native.float();
            native.show(true);
        }
        // From here on, the window is only changed from this loop: between
        // two looks, GPUI is not at work.
        let mut passes = None;
        let mut shown = true;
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
                if let Some(area) = wish.place {
                    native.place(area);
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
            cx.background_executor().timer(wish.wait).await;
        }
    })
    .detach();
}

/// What the window is to be made, once GPUI is done.
struct Wish {
    place: Option<Area>,
    passes: bool,
    shown: bool,
    keyboard: Option<bool>,
    /// Until it is looked at again.
    wait: Duration,
}

/// The bar, held by the pointer.
struct Hold {
    /// Where the pointer took it, and where the window was then.
    from: Pixel,
    window: Area,
    moved: bool,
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
    /// What it shows, as last drawn: the rest lets the pointer through.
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
    frames: Frames,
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
    hold: Option<Hold>,
    /// On which side of its window the bar is, and where the window goes, as
    /// it was let go of or sent elsewhere.
    side: Value,
    glides: Option<(Value, Value, Area)>,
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

fn side(place: Place) -> f32 {
    match place {
        Place::Left => 0.,
        Place::Middle => 0.5,
        Place::Right => 1.,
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
            frames: Frames::of("pill"),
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
            hold: None,
            side: Value::new(side(place)),
            glides: None,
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
        self.sees(now, cx);
    }

    /// Whether it is held, what is in its card, and what was written in it.
    #[cfg(feature = "pictures")]
    pub fn state(&self, cx: &App) -> (bool, bool, String) {
        let text = self.composer.read(cx).text().to_string();
        (self.hold.is_some(), self.show.card.is_some(), text)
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
        let (hidden, place, levels, ball) = {
            let home = self.home.read(cx);
            (
                home.hidden,
                home.settings.place,
                home.levels(),
                home.ball.clone(),
            )
        };
        if self.sees(now, cx) {
            cx.notify();
        }
        let seen = { self.face.borrow_mut().bar.is_seen(now) };
        if !seen {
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
                passes: true,
                shown: false,
                keyboard: self.keyboard.take(),
                wait,
            };
        }

        let area = native.and_then(Native::area);
        let pointer = native::pointer();
        if self.screens.is_empty() || self.looks.is_multiple_of(60) || self.hold.is_some() {
            self.screens = native::screens();
        }
        let mut goes = self.held(pointer, now, cx);
        let screen = self
            .screens
            .get(self.screen)
            .or(self.screens.first())
            .copied();
        if self.hold.is_none()
            && let (Some(screen), Some(area)) = (screen, area)
        {
            // Another place was chosen, another scale, a screen went away.
            goes = self.glides(area, placed(place, &screen), side(place), now, cx);
        }

        let scale = screen.map_or(1., |screen| screen.scale);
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
        let held = self.hold.is_some();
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
        // At rest it breathes, all day: that needs no more than this look.
        // Anything else it does is drawn as often as the screen shows it.
        // So does a question nobody comes to answer.
        let mood = self.show.mood;
        if self.felt.is_none_or(|(felt, _)| felt != mood) {
            self.felt = Some((mood, now));
        }
        let long = self.felt.is_some_and(|(_, since)| now - since > PATIENCE);
        let rests = matches!(mood, Mood::Away | Mood::Waits | Mood::Sleeps)
            || long && matches!(mood, Mood::Asks | Mood::Wrong);
        self.lively = !rests || watched.is_some() || levels.0.max(levels.1) > 0.05;
        if ball.is_in_bar() || ball.moves() {
            cx.notify();
        }
        drop(ball);
        Wish {
            place: goes,
            passes: !inside && !held,
            shown: true,
            keyboard: self.keyboard.take(),
            wait: if held || self.glides.is_some() {
                HELD_LOOK
            } else if near(120.) {
                CLOSE_LOOK
            } else {
                LOOK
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

    /// Goes with the pointer that holds it.
    fn held(
        &mut self,
        pointer: Option<Pixel>,
        now: Instant,
        cx: &mut Context<Self>,
    ) -> Option<Area> {
        let (hold, at) = (self.hold.as_mut()?, pointer?);
        let by = (at.x - hold.from.x, at.y - hold.from.y);
        hold.moved |= by.0.abs().max(by.1.abs()) >= HELD;
        let moved = hold.moved;
        let window = Area {
            x: hold.window.x + by.0,
            y: hold.window.y + by.1,
            ..hold.window
        };
        if native::pressing() {
            return moved.then_some(window);
        }
        self.hold = None;
        if moved {
            self.let_go(at, cx);
        } else if self.show.card.is_none() {
            self.write(true, cx);
        }
        let _ = now;
        None
    }

    /// Where the window goes on its way to `wanted`: it glides there on its
    /// screen, and is at once on another.
    fn glides(
        &mut self,
        area: Area,
        wanted: Area,
        side: f32,
        now: Instant,
        cx: &App,
    ) -> Option<Area> {
        if self.side.target() != side || self.glides.is_some_and(|(.., to)| to != wanted) {
            self.glides = None;
        }
        self.side.go(side, How::FOLD, now);
        if area == wanted {
            self.glides = None;
            return None;
        }
        let same = (area.width, area.height) == (wanted.width, wanted.height);
        if !same || cx.theme().reduced_motion() {
            self.side.set(side);
            self.glides = None;
            return Some(wanted);
        }
        let (x, y, _) = self.glides.get_or_insert_with(|| {
            let (mut x, mut y) = (Value::new(area.x as f32), Value::new(area.y as f32));
            x.go(wanted.x as f32, How::FOLD, now);
            y.go(wanted.y as f32, How::FOLD, now);
            (x, y, wanted)
        });
        Some(Area {
            x: x.value(now).round() as i32,
            y: y.value(now).round() as i32,
            ..wanted
        })
    }

    /// The user let go of the bar: it goes to the nearest of its places.
    fn let_go(&mut self, at: Pixel, cx: &mut Context<Self>) {
        let screens = &self.screens;
        let nearest = (0..screens.len()).min_by_key(|screen| {
            let near = screens[*screen].whole.nearest(at);
            i64::from(near.x - at.x).pow(2) + i64::from(near.y - at.y).pow(2)
        });
        let Some(screen) = nearest else { return };
        let free = screens[screen].free;
        self.screen = screen;
        let place = match (at.x - free.x) * 3 / free.width.max(1) {
            ..=0 => Place::Left,
            1 => Place::Middle,
            _ => Place::Right,
        };
        self.home.update(cx, |home, cx| {
            home.change(|settings| settings.place = place, cx)
        });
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
            End::Stop => Self::grows("stop", IconName::Stop, grown, colors.ink.into())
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
            .child(div().py(px(5.)).occlude().child(self.composer.clone()))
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
        let all: Vec<(u64, String, f32, bool)> = face
            .notes
            .iter_mut()
            .map(|note| {
                (
                    note.id,
                    note.text.clone(),
                    note.shown.value(now),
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
    fn about(&self, origin: Spot, scale: f32, cx: &App) -> Option<(f32, f32, f32)> {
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
            (Some(area), _) => Some((
                x(area.x as f32),
                x((area.x + area.width) as f32),
                y(area.y as f32),
            )),
            (_, Some(pointer)) => {
                let (middle, top) = (x(pointer.at.x as f32), y(pointer.at.y as f32));
                Some((middle - ABOUT.0, middle + ABOUT.0, top - ABOUT.1))
            }
            _ => None,
        }
    }
}

/// Where the window goes for the bar to be at `place` of `screen`.
fn placed(place: Place, screen: &Screen) -> Area {
    let long = |points: f32| (points * screen.scale).round() as i32;
    let free = screen.free;
    let (width, height) = (long(WIDTH).min(free.width), long(TALL));
    // What it shows is this far inside its window.
    let out = long(EDGE - AROUND);
    Area {
        x: match place {
            Place::Left => free.x + out,
            Place::Middle => free.x + (free.width - width) / 2,
            Place::Right => free.x + free.width - width - out,
        },
        y: free.y + out,
        width,
        height,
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
            self.frames.drawn(Instant::now());
            ball.begins(crate::ball::Window::Bar, self.now())
        };
        self.sees(now, cx);
        let show = self.show.clone();
        let theme = cx.theme();
        let (colors, family, still) = (theme.colors(), theme.font_family(), theme.reduced_motion());
        let shadows = theme.shadows();
        // Of the places of the desktop, which aren't everywhere counted in the
        // pixels a window is drawn in.
        let scale = self
            .screens
            .get(self.screen)
            .map_or(1., |screen| screen.scale);
        let native = Native::of(window);
        let area = native.and_then(Native::area);
        let origin = area.map_or((0., 0.), |area| (area.x as f32, area.y as f32));
        let about = self.about(origin, scale, cx);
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
                    // Apart from the bar, which is held anywhere else.
                    .occlude()
                    .flex()
                    .opacity((shown * opacity).clamp(0., 1.))
                    .child(button)
                    .into_any_element()
            })
            .collect();
        let mut cards = self.cards(still, now, window, cx);
        let mut notes = self.notes(still, now, cx);
        let holds = cx.listener(|pill, _, window, cx| {
            if let (Some(from), Some(area)) =
                (native::pointer(), Native::of(window).and_then(Native::area))
            {
                pill.hold = Some(Hold {
                    from,
                    window: area,
                    moved: false,
                });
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
        let side = self.side.value(now);
        let mark = if writes {
            IconName::TextAa
        } else {
            IconName::SpeakerHigh
        };
        let mark_color = Hsla::from(colors.ink_2);
        let field = show.card == Some(show::Card::Writes);
        let glides = self.side.moves() || self.glides.is_some();
        let lively = self.lively;
        let (face, painted) = (self.face.clone(), self.face.clone());
        let painted_ball = ball.clone();

        let all = canvas(
            move |bounds, window, cx| {
                let mut face = face.borrow_mut();
                let face = &mut *face;
                let mut ball = ball.borrow_mut();
                let room = Room {
                    wide: f32::from(bounds.size.width),
                    top: AROUND,
                    around: AROUND,
                    side,
                };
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
                };
                face.bar.holds(&holds_now, &room, now);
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
                    .elevated(radius, elevation(shadows.overlay))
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
                    for (slot, end) in face.row.slots.iter_mut().zip(&mut ends) {
                        let x = shape.left + shape.wide - 4. - slot.reach(now);
                        end.prepaint_at(at(x, shape.top + 4.), window, cx);
                    }
                    for card in &mut cards {
                        card.prepaint_at(within.origin, window, cx);
                    }
                });
                face.shapes.clear();
                face.shapes.push(within);
                let mut top = shape.top + shape.high + UNDER;
                for (note, element) in face.notes.iter_mut().zip(&mut notes) {
                    let long = measured(element, Some(bar::CARD), window, cx);
                    let x = room.around + (room.wide - 2. * room.around - bar::CARD) * room.side;
                    let place = at(x, top + note.under.value(now));
                    element.prepaint_at(place, window, cx);
                    if !note.gone {
                        face.shapes.push(Bounds::new(place, long));
                        top += f32::from(long.height) + UNDER;
                    }
                }
                (surface, ends, cards, notes, shape, within)
            },
            move |bounds,
                  (mut surface, mut ends, mut cards, mut notes, shape, within),
                  window,
                  cx| {
                let mut face = painted.borrow_mut();
                let face = &mut *face;
                let mut ball = painted_ball.borrow_mut();
                for note in &mut notes {
                    note.paint(window, cx);
                }
                surface.paint(window, cx);
                window.with_content_mask(Some(ContentMask { bounds: within }), |window| {
                    let there = shape.line * shape.opacity;
                    let at = |x: f32| within.origin + point(px(x), px((bar::HIGH - 20.) / 2.));
                    // Never under what is at its end.
                    let end = face
                        .row
                        .slots
                        .iter_mut()
                        .map(|slot| slot.reach(now) * slot.now(now).0.min(1.))
                        .fold(0., f32::max);
                    let since = face.since.width();
                    let taken = 4. + end + if end > 0. { 2. } else { 0. };
                    let after = shape.wide - taken - if since > 0. { since + 12. } else { 0. };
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
                        at(shape.wide - taken - reach - if end > 0. { 6. } else { 8. }),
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
                let moves = glides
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
                    if pill.writing {
                        pill.write(false, cx);
                    } else {
                        pill.home.read(cx).tell(Command::Stop);
                    }
                }
            }))
            .child(all)
    }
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
    fn the_bar_stays_on_its_screen() {
        let screen = Screen {
            whole: Area {
                x: 3440,
                y: -206,
                width: 1920,
                height: 1080,
            },
            free: Area {
                x: 3440,
                y: -206,
                width: 1920,
                height: 1040,
            },
            scale: 1.,
        };
        let left = placed(Place::Left, &screen);
        assert_eq!(left.x as f32 + AROUND, 3440. + EDGE);
        assert_eq!(left.y as f32 + AROUND, -206. + EDGE);
        let right = placed(Place::Right, &screen);
        assert_eq!((right.x + right.width) as f32 - AROUND, 5360. - EDGE);
        let middle = placed(Place::Middle, &screen);
        assert_eq!(middle.x + middle.width / 2, 3440 + 960);
        let sharper = placed(
            Place::Middle,
            &Screen {
                scale: 1.25,
                ..screen
            },
        );
        assert_eq!(sharper.width, 1300);
        // Never wider than a small screen.
        let small = Screen {
            free: Area {
                width: 900,
                ..screen.free
            },
            ..screen
        };
        assert_eq!(placed(Place::Middle, &small).width, 900);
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
