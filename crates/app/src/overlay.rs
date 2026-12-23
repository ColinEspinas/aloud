//! What the agent shows over the screen: its own pointer, what it draws to
//! explain something, its words beside things, and the ball when it is out of
//! its bar.
//!
//! A clear window over each screen where there is something, which the
//! user's pointer goes through, except on the words it is on: they can be
//! copied, opened and put away.

pub mod answer;
mod doing;
mod hand;
mod lines;
mod note;
mod surface;

use self::{
    answer::Answer,
    doing::Doing,
    hand::{Drawn, Hand, Strokes, area_here, here, room},
    note::{Around, Note},
};
use crate::{
    awake::{Coming, Frames, over_the_others},
    ball::{self, LIGHT, Seat, Spot as Middle},
    home::Home,
    legible,
    native::{self, Native, Screen},
    orb::Cast,
    pill, words,
};
use conversation::{Command, Settings, Status, engine::Pointer};
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, IconName, Shape as Form, elevation, tokens,
};
use futures::{FutureExt as _, StreamExt as _, channel::mpsc::unbounded};
use gpui::{
    AnyElement, App, AppContext as _, AsyncApp, Bounds, ClipboardItem, Context, Entity, Hsla,
    InteractiveElement as _, IntoElement, ParentElement as _, Path, Pixels, Point, Render,
    StatefulInteractiveElement as _, Styled as _, Window, WindowBounds,
    WindowHandle, WindowOptions, canvas, div, px, rgb, size,
};
use screen::{
    machine::Area,
    marks::{Color, Mark, Shape},
};
use std::{
    cell::RefCell,
    collections::HashMap,
    rc::Rc,
    time::{Duration, Instant},
};

const LOOK: Duration = Duration::from_millis(40);
/// While something is shown.
const CLOSE_LOOK: Duration = Duration::from_millis(16);
/// A look that late means that something held the application up.
const LATE: Duration = Duration::from_millis(250);
/// A sheet stays that long once it is empty.
const LAST: Duration = Duration::from_millis(60);
/// A line, and its edge, which has it seen on anything.
const THICK: f32 = 3.;
const EDGE: f32 = 6.5;
/// How much of its color a highlight has.
const WASH: f32 = 0.26;
/// What the words keep free around the pill.
const BESIDE_PILL: f32 = 8.;
/// Where the ball sits once there, from the tip of the pointer.
const SITS: Point<Pixels> = Point { x: px(24.), y: px(32.) };

/// The window over a screen.
struct Sheet {
    screen: Screen,
    window: WindowHandle<Overlay>,
    native: Native,
    shown: bool,
    passes: bool,
}

/// Over the whole screen but a line of it: an application that covers a
/// screen is taken for a film or a game, and what is under isn't drawn the
/// same way any more.
fn cover(screen: &Screen) -> Area {
    Area {
        height: screen.whole.height - 1,
        ..screen.whole
    }
}

/// What `mark` is about, when it has a place.
fn place_of(mark: &Mark) -> Option<Area> {
    match &mark.shape {
        Shape::Circle(area) | Shape::Box(area) | Shape::Highlight(area) | Shape::Arrow(area) => {
            Some(*area)
        }
        Shape::Note(area) => *area,
        Shape::Path(points) => {
            let xs = points.iter().map(|at| at.x);
            let ys = points.iter().map(|at| at.y);
            let (x, y) = (xs.clone().min()?, ys.clone().min()?);
            Some(Area {
                x,
                y,
                width: xs.max()? - x + 1,
                height: ys.max()? - y + 1,
            })
        }
    }
}

/// Whether `mark` is drawn on that screen: the one its middle is on.
fn is_on(mark: &Mark, screen: &Screen) -> bool {
    place_of(mark).is_some_and(|area| screen.whole.has(area.middle()))
}

/// What there is to show, as it is told at each look.
#[derive(Clone, Default)]
pub struct Told {
    pub pointer: Option<Pointer>,
    pub marks: Vec<Mark>,
    /// Where the user's own pointer is.
    pub user: Option<Middle>,
}

/// What a sheet answers when it is told.
#[derive(Clone, Copy, Debug, Default)]
struct Looked {
    /// There is something on it.
    shows: bool,
    /// The user's pointer is on some words.
    held: bool,
    /// Where what is written there wants the ball, and how wide.
    ball: Option<(Middle, f32)>,
}

pub fn open(home: &Entity<Home>, cx: &mut App) {
    let home = home.clone();
    // What changes is looked at right away.
    let (told, mut tells) = unbounded();
    cx.observe(&home, move |_, _| {
        let _ = told.unbounded_send(());
    })
    .detach();
    cx.spawn(async move |cx| {
        let hand = Rc::new(RefCell::new(Hand::new()));
        let mut sheets: Vec<Sheet> = Vec::new();
        let (mut ready, mut pressing) = (false, false);
        let mut due = Instant::now();
        loop {
            let late = Instant::now().saturating_duration_since(due);
            if late > LATE {
                log::info!("overlay: held up for {} ms", late.as_millis());
            }
            let (mut told, ball, status, writes) = cx.read_entity(&home, |home, cx| {
                hand.borrow_mut().keeps_still(cx.theme().reduced_motion());
                let shown = &home.shown;
                (
                    Told {
                        pointer: shown.pointer,
                        marks: shown.marks.clone(),
                        user: None,
                    },
                    home.ball.clone(),
                    shown.view.status,
                    home.is_written(),
                )
            });
            told.user = (!screen::borrows_pointer())
                .then(native::pointer)
                .flatten()
                .map(|at| (at.x as f32, at.y as f32));
            let now = Instant::now();
            let placed = told.marks.iter().any(|mark| place_of(mark).is_some());
            let shown = told.pointer.is_some()
                || placed
                || ball.borrow().is_out()
                || hand.borrow().moves(now)
                || sheets.iter().any(|sheet| sheet.shown);
            let needed = shown || writes;
            // The windows take a moment to be made: they are before there is
            // something to show, once the user has asked for something.
            ready |= needed || matches!(status, Status::Thinking | Status::Working);
            if ready {
                let screens = native::screens();
                sheets.retain(|sheet| {
                    let stays = screens.contains(&sheet.screen);
                    if !stays {
                        let _ = sheet.window.update(cx, |_, window, _| window.remove_window());
                    }
                    stays
                });
                for screen in &screens {
                    if sheets.iter().any(|sheet| sheet.screen == *screen) {
                        continue;
                    }
                    match sheet(&home, *screen, &hand, cx).await {
                        Ok(sheet) => sheets.push(sheet),
                        Err(error) => {
                            log::warn!("nothing can be drawn over the screen: {error:#}");
                            return;
                        }
                    }
                }
                if needed {
                    let at_home = ball.borrow_mut().place_now(now).0;
                    let at_home = cx.read_entity(&home, |home, _| {
                        home_of(at_home, &home.settings, &screens)
                    });
                    hand.borrow_mut().look(told.pointer, &told.marks, &screens, at_home, now);
                }
            }
            let mut writing = None;
            if needed {
                for sheet in &mut sheets {
                    let looked = sheet
                        .window
                        .update(cx, |overlay, window, cx| overlay.look(&told, now, window, cx));
                    let Ok(looked) = looked else { return };
                    writing = writing.or(looked.ball);
                    // Before it shows, so that what it held isn't seen.
                    if sheet.shown != looked.shows {
                        sheet.shown = looked.shows;
                        log::debug!("overlay: shown, {}", looked.shows);
                        sheet.native.show(looked.shows);
                    }
                    if sheet.passes == looked.held {
                        sheet.passes = !looked.held;
                        sheet.native.passes(!looked.held);
                    }
                }
            }
            // The bar decides where the ball goes.
            if needed {
                cx.update_entity(&home, |home, _| home.written = writing);
            }
            // What the user was shown to press is of no use once pressed.
            let pressed = native::pressing() && !screen::borrows_pointer();
            if pressed
                && !pressing
                && let Some(at) = native::pointer()
                && !sheets.iter().any(|sheet| sheet.shown && !sheet.passes)
            {
                for id in hand.borrow().shows_at(at) {
                    cx.read_entity(&home, |home, _| home.tell(Command::Unmark(Some(id))));
                }
            }
            pressing = pressed;
            let wait = if shown { CLOSE_LOOK } else { LOOK };
            due = Instant::now() + wait;
            let mut timer = cx.background_executor().timer(wait).fuse();
            futures::select_biased! {
                () = timer => {}
                _ = tells.next() => while tells.try_recv().is_ok() {},
            }
        }
    })
    .detach();
}

/// Where the ball is, for the pointer to come out of it: before the bar has
/// told of its place, where that one will be.
fn home_of(ball: Middle, settings: &Settings, screens: &[Screen]) -> Middle {
    if ball != (0., 0.) {
        return ball;
    }
    pill::home(settings, screens).unwrap_or(ball)
}

async fn sheet(
    home: &Entity<Home>,
    screen: Screen,
    hand: &Rc<RefCell<Hand>>,
    cx: &mut AsyncApp,
) -> anyhow::Result<Sheet> {
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            Point::default(),
            size(px(320.), px(240.)),
        ))),
        show: false,
        is_movable: false,
        ..over_the_others()
    };
    let (home, hand) = (home.clone(), hand.clone());
    let window = cx
        .update(|cx| {
            cx.open_window(options, move |window, cx| {
                window.set_window_title(words::NAME);
                cx.new(move |_| Overlay::new(home, screen, hand))
            })
        })
        .await?;
    log::debug!("overlay: a window is made");
    let native = window
        .update(cx, |_, window, _| Native::of(window))?
        .ok_or_else(|| anyhow::anyhow!("the system has no window for it"))?;
    native.float();
    log::debug!("overlay: it floats");
    native.passes(true);
    let place = cover(&screen);
    native.place(place);
    log::debug!("overlay: it covers {place:?}, {:?}", native.area());
    // Its scale became that of its screen, and its size with it.
    if native.area() != Some(place) {
        native.place(place);
    }
    Ok(Sheet {
        screen,
        window,
        native,
        shown: false,
        passes: true,
    })
}

pub struct Overlay {
    home: Entity<Home>,
    screen: Screen,
    /// What is answered in writing.
    answer: Answer,
    hand: Rc<RefCell<Hand>>,
    /// The words of the marks that are on this screen.
    notes: Vec<Note>,
    doing: Doing,
    /// The lines that are whole, with their edge, by the number of the mark:
    /// they are the same at each frame.
    whole: HashMap<u64, (Shape, Option<[Path; 2]>)>,
    /// Where the engine wants the pointer: what is there is about to be
    /// pressed.
    target: Option<Bounds<Pixels>>,
    /// It moved the last time it was looked at.
    moved: bool,
    /// When it was last drawn.
    drawn: Option<Instant>,
    frames: Frames,
    /// How the words of an answer come.
    coming: Coming,
    /// Until when it stays though nothing is on it any more: it is drawn once
    /// more, for its last picture not to be what it shows first the next time.
    ends: Option<Instant>,
    /// When it is drawn, for a picture.
    clock: Option<Instant>,
}

impl Overlay {
    fn new(home: Entity<Home>, screen: Screen, hand: Rc<RefCell<Hand>>) -> Self {
        Self {
            home,
            screen,
            answer: Answer::new(screen),
            hand,
            notes: Vec::new(),
            doing: Doing::new(),
            whole: HashMap::new(),
            target: None,
            moved: false,
            drawn: None,
            frames: Frames::of("overlay"),
            coming: Coming::of("overlay"),
            ends: None,
            clock: None,
        }
    }

    /// One of its own, for a picture, over a screen that doesn't exist.
    #[cfg(feature = "pictures")]
    pub fn alone(home: Entity<Home>, screen: Screen) -> Self {
        Self::new(home, screen, Rc::new(RefCell::new(Hand::new())))
    }

    /// Lives the instant `now`, for the picture that is taken of it.
    #[cfg(feature = "pictures")]
    pub fn lives(&mut self, told: &Told, now: Instant, window: &mut Window, cx: &mut Context<Self>) {
        self.clock = Some(now);
        let ball = self.home.read(cx).ball.borrow_mut().place_now(now).0;
        let still = cx.theme().reduced_motion();
        {
            let mut hand = self.hand.borrow_mut();
            hand.keeps_still(still);
            let home = home_of(ball, &self.home.read(cx).settings, &[self.screen]);
            hand.look(told.pointer, &told.marks, &[self.screen], home, now);
        }
        let looked = self.look(told, now, window, cx);
        self.home.update(cx, |home, _| home.written = looked.ball);
    }

    /// Takes in what there is to show.
    fn look(
        &mut self,
        told: &Told,
        now: Instant,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Looked {
        self.coming.tells(Instant::now(), cx);
        // The notes keep out of what is written: it is known first.
        let wants = self.answer.look(self.home.read(cx), told.user, now);
        let user = told.user.map(|at| here(&self.screen, at));
        let mut changed = self.sets_notes(user, now, window, cx);
        let ball = self.home.read(cx).ball.clone();
        let mut ball = ball.borrow_mut();
        let (middle, out) = (ball.place_now(now).0, ball.is_out());
        // It may go from one screen to another: the next one is ready.
        let comes = out && ball.moves();
        let over = out && self.has(middle, ball.reach(now));
        self.target = told.pointer.map(|pointer| {
            let place = |x: i32, y: i32| here(&self.screen, (x as f32, y as f32));
            // Of a whole page, only where it presses matters.
            let clear = |onto: &Area| (4..900).contains(&onto.width) && (4..300).contains(&onto.height);
            match pointer.onto.filter(clear) {
                Some(onto) => Bounds::from_corners(
                    place(onto.x, onto.y),
                    place(onto.x + onto.width, onto.y + onto.height),
                ),
                None => Bounds::centered_at(place(pointer.at.x, pointer.at.y), size(px(80.), px(26.))),
            }
        });

        // The words are where the work is, once the ball is.
        let there = ball.tells(now) && self.has(middle, 0.);
        let says = there.then_some(&ball.says);
        changed |= self.doing.says(says, now, window, cx);
        drop(ball);

        let hand = self.hand.borrow();
        let hand_is_here = hand.is_on(&self.screen, now);
        let moves = over && self.ball_moves(cx)
            || hand_is_here && hand.moves(now)
            || self.moves(now);
        let breathes = over && self.drawn.is_none_or(|at| now >= at + self.ball_rests(cx));
        if changed || wants.changed || moves || self.moved || breathes {
            cx.notify();
        }
        self.moved = moves;
        let shows = hand_is_here
            || over
            || comes
            || wants.shows
            || !self.notes.is_empty()
            || self.doing.is_seen();
        if shows {
            self.ends = Some(now + LAST);
        } else if self.ends.is_some() {
            cx.notify();
            self.ends = self.ends.filter(|ends| now < *ends);
        }
        Looked {
            shows: self.ends.is_some(),
            held: self.notes.iter().any(Note::is_held) || wants.held,
            ball: wants.ball,
        }
    }

    /// Whether `at` is on this screen, or that near it, in the pixels of the
    /// desktop.
    fn has(&self, (x, y): Middle, near: f32) -> bool {
        let whole = self.screen.whole;
        x >= whole.x as f32 - near
            && y >= whole.y as f32 - near
            && x < (whole.x + whole.width) as f32 + near
            && y < (whole.y + whole.height) as f32 + near
    }

    /// How long the ball can stay as it is drawn.
    fn ball_rests(&self, cx: &App) -> Duration {
        self.home.read(cx).ball.borrow().orb.rests().unwrap_or(LOOK)
    }

    /// Whether the ball is to be drawn at the next frame.
    fn ball_moves(&self, cx: &App) -> bool {
        self.home.read(cx).ball.borrow().moves() || self.ball_rests(cx).is_zero()
    }

    fn moves(&self, now: Instant) -> bool {
        self.doing.moves() || self.notes.iter().any(|note| note.moves(now))
    }

    /// Has the words of each mark come, stay and go with it.
    fn sets_notes(
        &mut self,
        user: Option<Point<Pixels>>,
        now: Instant,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let hand = self.hand.clone();
        let mut hand = hand.borrow_mut();
        let screen = self.screen;
        let mine = |drawn: &&Drawn| drawn.screen == screen;
        let before = self.notes.len();
        self.notes.retain(|note| hand.drawn.iter().any(|drawn| drawn.mark.id == note.id));
        // One that went with what it is about has other lines.
        self.whole.retain(|id, (shape, _)| {
            hand.drawn.iter().any(|drawn| drawn.mark.id == *id && drawn.mark.shape == *shape)
        });
        let mut changed = self.notes.len() != before;

        // What the words keep off: all that is drawn, or will be, and what
        // it is about.
        let mut things: Vec<Bounds<Pixels>> = Vec::new();
        for drawn in hand.drawn.iter().filter(mine).filter(|drawn| drawn.leaves().is_none()) {
            things.push(drawn.strokes.around());
            things.extend(place_of(&drawn.mark).map(|area| area_here(&screen, area)));
        }
        // And the pill, wherever it is.
        if let Some([left, top, right, bottom]) = self.home.read(cx).ball.borrow().covered() {
            let pill = Bounds::from_corners(here(&screen, (left, top)), here(&screen, (right, bottom)));
            let whole = area_here(&screen, screen.whole);
            things.extend(whole.intersects(&pill).then(|| pill.dilate(px(BESIDE_PILL))));
        }
        // The answers, that fold when there are many.
        let said: Vec<u64> = hand
            .drawn
            .iter()
            .filter(|drawn| matches!(drawn.mark.shape, Shape::Note(_)))
            .filter(|drawn| drawn.leaves().is_none() && drawn.speaks() <= now)
            .map(|drawn| drawn.mark.id)
            .collect();
        let room = room(&screen);
        let written = hand.drawn.iter().any(|drawn| mine(&drawn));
        let written = written.then(|| self.answer.takes(self.home.read(cx))).flatten();
        for drawn in hand.drawn.iter().filter(mine) {
            let (id, text) = (drawn.mark.id, drawn.mark.text.trim());
            let known = self.notes.iter().position(|note| note.id == id);
            if let (Some(leaves), Some(at)) = (drawn.leaves(), known) {
                self.notes[at].goes(leaves);
            }
            if text.is_empty() || drawn.leaves().is_some() || drawn.speaks() > now {
                continue;
            }
            let about = match &drawn.strokes {
                // The words are at its tail.
                Strokes::Arrow(shaft) => Bounds::new(shaft.at(0.), size(px(0.), px(0.))),
                strokes => strokes.around(),
            };
            let others = self.notes.iter().filter(|note| note.id != id).map(Note::takes);
            let taken: Vec<_> = things.iter().copied().chain(others).collect();
            let around = Around { room, taken: &taken, written, scale: window.scale_factor() };
            if let Some(at) = known {
                let note = &mut self.notes[at];
                let more = note.says(text, now, window, cx);
                changed |= more | note.makes_room(about, &around, now);
            } else {
                let comes = drawn.speaks();
                self.notes.push(Note::new(&drawn.mark, about, &around, comes, window, cx));
                changed = true;
            }
        }
        // One at a time is under the user's pointer: the one held, else the
        // last to have come.
        let under = user.and_then(|at| {
            let is = |note: &Note| note.is_under(at);
            self.notes
                .iter()
                .rposition(|note| note.is_held() && is(note))
                .or_else(|| self.notes.iter().rposition(is))
        });
        let taken: Vec<_> =
            things.iter().copied().chain(self.notes.iter().map(Note::takes)).collect();
        let around = Around { room, taken: &taken, written, scale: window.scale_factor() };
        for (at, note) in self.notes.iter_mut().enumerate() {
            let was = note.is_held();
            let held = note.holds(under == Some(at), &around, now);
            hand.holds(note.id, held);
            changed |= was != held;
            if let Some(order) = said.iter().position(|id| *id == note.id) {
                changed |= note.is_one_of(order + 1, said.len(), now);
            }
        }
        changed
    }

    fn color(color: Color, cx: &App) -> Hsla {
        let colors = cx.theme().colors();
        match color {
            Color::Orange => colors.orange.into(),
            Color::Red => colors.red.into(),
            Color::Green => colors.green.into(),
            Color::Blue => colors.accent.into(),
            // fndn has neither.
            Color::Yellow => rgb(0xf2_c1_1d).into(),
            Color::Purple => rgb(0x9b_6b_f0).into(),
        }
    }

    /// The buttons of a note under the user's pointer, and its links.
    fn hold(&mut self, at: usize, now: Instant, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let note = &mut self.notes[at];
        let shown = note.buttons(now);
        if shown < 0.004 {
            return Vec::new();
        }
        let id = note.id;
        let place = note.buttons_at;
        let copied = note.was_copied(now);
        let language = self.home.read(cx).language();
        let theme = cx.theme();
        let (surface, shadow) = (theme.colors().surface, elevation(theme.shadows().overlay));
        let (icon, copy) = if copied {
            (IconName::Check, language.pick("Copied", "Copié"))
        } else {
            (IconName::Copy, language.pick("Copy", "Copier"))
        };
        let this = cx.entity();
        let buttons = div()
            .absolute()
            .left(place.origin.x)
            .top(place.origin.y)
            .h(place.size.height)
            .flex()
            .items_center()
            .gap(px(2.))
            .p(px(tokens::SPACE_1))
            .rounded(px(tokens::RADIUS_PILL))
            .bg(surface)
            .shadow(shadow)
            .opacity(shown)
            .child(
                // How wide it is, for the pointer to be on it.
                canvas(
                    move |bounds, _, cx| {
                        this.update(cx, |overlay, _| {
                            let note = overlay.notes.iter_mut().find(|note| note.id == id);
                            if let Some(note) = note {
                                note.buttons_at.size.width = bounds.size.width;
                            }
                        });
                    },
                    |_, (), _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .child(
                Button::new(("copy", id))
                    .icon(icon)
                    .label(copy)
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Sm)
                    .shape(Form::Pill)
                    .on_click(cx.listener(move |overlay, _, _, cx| overlay.copies(id, cx))),
            )
            .child(
                legible::quiet(Button::new(("away", id)), theme)
                    .icon(IconName::X)
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Sm)
                    .shape(Form::Pill)
                    .tooltip(language.pick("Close", "Fermer"), None::<String>)
                    .on_click(cx.listener(move |overlay, _, _, cx| overlay.closes(id, cx))),
            )
            .into_any_element();
        let links = self.notes[at].links().into_iter().enumerate().map(|(order, (area, link))| {
            div()
                .id(("link", id * 1000 + order as u64))
                .absolute()
                .left(area.origin.x)
                .top(area.origin.y)
                .w(area.size.width)
                .h(area.size.height)
                .cursor_pointer()
                .on_click(move |_, _, cx| cx.open_url(&link))
                .into_any_element()
        });
        std::iter::once(buttons).chain(links).collect()
    }

    fn copies(&mut self, id: u64, cx: &mut Context<Self>) {
        let now = self.now();
        if let Some(note) = self.notes.iter_mut().find(|note| note.id == id) {
            cx.write_to_clipboard(ClipboardItem::new_string(note.text().replace("**", "")));
            note.is_copied(now);
            cx.notify();
        }
    }

    fn closes(&mut self, id: u64, cx: &mut Context<Self>) {
        let now = self.now();
        self.hand.borrow_mut().puts_one_away(id, now);
        if let Some(note) = self.notes.iter_mut().find(|note| note.id == id) {
            note.goes(now);
        }
        self.home.read(cx).tell(Command::Unmark(Some(id)));
        cx.notify();
    }

    fn now(&self) -> Instant {
        self.clock.unwrap_or_else(Instant::now)
    }

    /// The lines, as much as there is of them.
    fn paint_marks(&mut self, now: Instant, window: &mut Window, cx: &mut App) {
        let hand = self.hand.clone();
        let hand = hand.borrow();
        let edge = Hsla::from(cx.theme().colors().surface).opacity(0.92);
        for drawn in hand.drawn.iter().filter(|drawn| drawn.screen == self.screen) {
            let seen = drawn.seen(now);
            let color = Self::color(drawn.mark.color, cx);
            let shown = seen.opacity;
            let line = |line: &[Point<Pixels>], window: &mut Window| {
                for (thick, color) in [(EDGE, edge), (THICK, color)] {
                    if let Some(path) = surface::pen(line, thick) {
                        window.paint_path(path, color.opacity(shown));
                    }
                }
            };
            if let Strokes::Wash(area) = &drawn.strokes {
                let mut area = *area;
                area.origin.x += area.size.width * seen.from;
                area.size.width *= seen.to - seen.from;
                if area.size.width > px(0.1) {
                    let straight = surface::Turn { around: area.origin, size: 1., tilt: 0. };
                    surface::fill(area, 5., color.opacity(WASH * shown), &straight, window);
                }
                continue;
            }
            let (Strokes::Line(trace) | Strokes::Arrow(trace)) = &drawn.strokes else {
                continue;
            };
            if seen.to - seen.from < 0.004 {
                continue;
            }
            if seen.from == 0. && seen.to == 1. {
                // It is the same until it leaves.
                let (_, whole) = self.whole.entry(drawn.mark.id).or_insert_with(|| {
                    let all = trace.between(0., 1.);
                    let lines = [EDGE, THICK].map(|thick| surface::pen(&all, thick));
                    let [around, inside] = lines;
                    (drawn.mark.shape.clone(), around.zip(inside).map(<[Path; 2]>::from))
                });
                if let Some([around, inside]) = whole {
                    window.paint_path(around.clone(), edge.opacity(shown));
                    window.paint_path(inside.clone(), color.opacity(shown));
                }
            } else {
                line(&trace.between(seen.from, seen.to), window);
            }
            if seen.head > 0.02 && matches!(drawn.strokes, Strokes::Arrow(_)) {
                line(&lines::head(&trace.between(0., 1.), seen.head), window);
            }
        }
    }

    fn paint_notes(&mut self, now: Instant, window: &mut Window, cx: &mut App) {
        // The one held is over the others.
        for held in [false, true] {
            for note in self.notes.iter_mut().filter(|note| note.is_held() == held) {
                note.paint(now, window, cx);
            }
        }
    }

    /// What is over all the rest: what the agent does, the ball, and its
    /// pointer.
    fn paint_above(&mut self, now: Instant, window: &mut Window, cx: &mut App) {
        let hand = self.hand.clone();
        let mut hand = hand.borrow_mut();
        let pointer = hand.pointer(now);
        let ball = self.home.read(cx).ball.clone();
        let mut ball = ball.borrow_mut();
        let (middle, across) = ball.place_now(now);
        let has = ball.is_out() && self.has(middle, across * LIGHT);
        let middle = here(&self.screen, middle);
        if self.doing.is_seen() {
            if matches!(ball.seat(), Seat::Pointer(_)) {
                let screen = self.screen;
                let mut avoids: Vec<_> = hand
                    .drawn
                    .iter()
                    .filter(|drawn| drawn.screen == screen)
                    .filter_map(|drawn| place_of(&drawn.mark))
                    .map(|area| area_here(&screen, area))
                    .collect();
                avoids.extend(self.notes.iter().map(Note::takes));
                avoids.extend(self.target);
                let stops = self.target.map_or(middle, |target| target.center() + SITS);
                let room = area_here(&screen, screen.free);
                self.doing.follows(middle, stops, room, &avoids, now);
            }
            self.doing.paint(now, window, cx);
        }
        if has {
            // Asked for its place this way, it knows that a sheet draws it:
            // the bar can stop.
            let is = ball.at(now);
            let share = ball.sheet_share(now);
            ball.orb.lives(now);
            let cast = Cast {
                middle: here(&self.screen, is.middle),
                across: is.across / self.screen.scale,
                pull: is.pull,
                opacity: 1.,
            };
            ball.orb.paint_share(cast, share, window, cx);
            ball.dot.paint(cast, share, now, window, cx);
        }
        let accent = Hsla::from(cx.theme().colors().accent);
        if let Some((at, share)) = hand.ring(now) {
            let out = tokens::EASING_OUT_STRONG.ease(share);
            let around = lines::circle_at(here(&self.screen, at), 4. + 13. * out);
            if let Some(path) = surface::pen(&around, 2.) {
                window.paint_path(path, accent.opacity(0.7 * (1. - share)));
            }
        }
        if let Some(pointer) = pointer {
            let line = lines::pointer(here(&self.screen, pointer.at), pointer.size);
            let mut around = line.clone();
            around.extend(line.first().copied());
            // Dark with a light edge on both themes: it is told from the
            // user's own, and seen on anything.
            if let Some(edge) = surface::pen(&around, 2.6) {
                window.paint_path(edge, gpui::white().opacity(pointer.opacity));
            }
            if let Some(inside) = surface::inside(&line) {
                let ink = Hsla::from(tokens::LIGHT.ink);
                window.paint_path(inside, ink.opacity(pointer.opacity));
            }
        }
    }

    /// Has the ball go along with the pointer, and the pointer come out of
    /// the ball. Whether the ball is on this screen.
    fn leads(&self, now: Instant, cx: &mut App) -> bool {
        let ball = self.home.read(cx).ball.clone();
        let mut ball = ball.borrow_mut();
        let mut hand = self.hand.borrow_mut();
        hand.settle(now);
        if let Some(at) = hand.leads(now) {
            // The bar decides whether the ball goes there. Once it does, it
            // follows at each frame.
            self.home.update(cx, |home, _| home.pointer_is(at, now));
            if matches!(ball.seat(), Seat::Pointer(_)) {
                ball.goes_to(Seat::Pointer(at), now);
            }
        }
        let middle = ball.place_now(now).0;
        if middle != (0., 0.) {
            hand.is_at_home(middle);
        }
        ball.is_out() && self.has(middle, ball.reach(now))
    }
}

impl Render for Overlay {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = {
            let Area { x, y, .. } = self.screen.whole;
            let mut ball = self.home.read(cx).ball.borrow_mut();
            ball.begins(ball::Window::Sheet(x, y), self.now())
        };
        let out = self.leads(now, cx);
        self.drawn = Some(now);
        let began = Instant::now();
        self.frames.drawn(began);
        let hand_moves = {
            let hand = self.hand.borrow();
            hand.is_on(&self.screen, now) && hand.moves(now)
        };
        if out && self.ball_moves(cx) || hand_moves || self.moves(now) {
            window.request_animation_frame();
        }
        let family = cx.theme().font_family();
        let mut held = Vec::new();
        for at in 0..self.notes.len() {
            held.extend(self.hold(at, now, cx));
        }
        let answer = self.answer.render(&self.home.clone(), now, window, cx);
        let coming = self.answer.words_come().then(|| self.coming.clone());
        let this = cx.entity();
        let painted = |paint: fn(&mut Self, Instant, &mut Window, &mut App)| {
            let this = this.clone();
            canvas(
                |_, _, _| {},
                move |_, (), window, cx| {
                    this.update(cx, |overlay, cx| paint(overlay, now, window, cx));
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full()
        };
        div()
            .relative()
            .size_full()
            .font_family(family)
            .child(painted(Self::paint_marks))
            .child(painted(Self::paint_notes))
            .children(held)
            .children(answer)
            .child(painted(Self::paint_above))
            .children(coming.map(|coming| canvas(|_, _, _| {}, move |_, (), _, cx| coming.drew(began, cx))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use screen::machine::Point as Spot;

    #[test]
    fn a_mark_is_drawn_on_one_screen() {
        let screen = |x| Screen {
            whole: Area { x, y: 0, width: 1000, height: 600 },
            free: Area { x, y: 0, width: 1000, height: 560 },
            scale: 1.,
            known: x as u64,
        };
        let mark = |shape| Mark {
            id: 1,
            shape,
            text: String::new(),
            color: Color::Orange,
        };
        let across = mark(Shape::Circle(Area { x: 900, y: 10, width: 150, height: 20 }));
        assert!(is_on(&across, &screen(0)) && !is_on(&across, &screen(1000)));
        // Under the pill, not on a screen.
        assert!(!is_on(&mark(Shape::Note(None)), &screen(0)));
        let path = mark(Shape::Path(vec![Spot { x: 1200, y: 5 }, Spot { x: 1100, y: 50 }]));
        assert!(is_on(&path, &screen(1000)));
    }
}
