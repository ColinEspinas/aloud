//! What the agent shows over the screen: its own pointer, and what it draws
//! to explain something.
//!
//! A clear window over each screen where there is something, which the
//! user's pointer goes through, except on the words it is on: they can be
//! put away.

mod answer;
mod lines;

use self::answer::Answer;
use crate::{
    home::Home,
    native::{self, Native, Screen},
    words,
};
use conversation::{Command, engine::Pointer};
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, IconName, Shape as Form, elevation,
    motion::{Timing, follow_from},
    tokens,
};
use gpui::{
    AnyElement, App, AppContext as _, AsyncApp, Bounds, Context, Entity, Font, FontWeight, Hsla,
    IntoElement, LineCap, LineJoin, ParentElement as _, PathBuilder, PathStyle, Pixels, Point,
    Render, Size, StrokeOptions, Styled as _, TextRun, Window, WindowBackgroundAppearance,
    WindowBounds, WindowHandle, WindowKind, WindowOptions, canvas, div, fill, point,
    prelude::FluentBuilder as _, px, rgb, size,
};
use screen::{
    machine::{Area, Point as Spot},
    marks::{Color, Mark, Shape},
};
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

const LOOK: Duration = Duration::from_millis(40);
/// While something is shown.
const CLOSE_LOOK: Duration = Duration::from_millis(16);
/// How long a line takes to be drawn, and the ring of a press to go.
const DRAWN: Duration = Duration::from_millis(420);
const RING: Duration = Duration::from_millis(450);
const THICK: f32 = 3.5;
/// The most width of the words beside something.
const WORDS: f32 = 260.;
const LINE: f32 = 19.5;
/// The room left at the top of the screen, for the pill, and at its edges.
const TOP: f32 = 60.;
const EDGE: f32 = 8.;

/// The agent's pointer as it goes, for every screen.
#[derive(Clone, Copy, Debug)]
struct Going {
    from: Spot,
    to: Spot,
    since: Instant,
    over: Duration,
    moves: u64,
    presses: u64,
    pressed: Option<Instant>,
}

impl Going {
    /// Where it is in the pixels of the desktop, and whether it still goes.
    fn at(&self, now: Instant) -> ((f32, f32), bool) {
        let gone = now.saturating_duration_since(self.since);
        let share = if gone >= self.over {
            1.
        } else {
            tokens::EASING_MOVE.ease(gone.as_secs_f32() / self.over.as_secs_f32())
        };
        let between = |from: i32, to: i32| from as f32 + (to - from) as f32 * share;
        (
            (
                between(self.from.x, self.to.x),
                between(self.from.y, self.to.y),
            ),
            share < 1.,
        )
    }

    /// Follows what the engine tells. It sets off from where it is, or from
    /// the user's own pointer when it only appears.
    fn follow(was: Option<Self>, told: Pointer, now: Instant) -> Self {
        let mut going = was.unwrap_or_else(|| Self {
            from: native::pointer().unwrap_or(told.at),
            to: told.at,
            since: now,
            over: told.over,
            moves: told.moves,
            presses: told.presses,
            pressed: None,
        });
        if going.moves != told.moves {
            let ((x, y), _) = going.at(now);
            going.from = Spot {
                x: x.round() as i32,
                y: y.round() as i32,
            };
            going.to = told.at;
            going.since = now;
            going.over = told.over;
            going.moves = told.moves;
        }
        if going.presses != told.presses {
            going.presses = told.presses;
            going.pressed = Some(now);
        }
        going
    }
}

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

pub fn open(home: &Entity<Home>, cx: &mut App) {
    let home = home.clone();
    cx.spawn(async move |cx| {
        let mut sheets: Vec<Sheet> = Vec::new();
        let mut going: Option<Going> = None;
        let mut marks: Vec<(Mark, Instant)> = Vec::new();
        let mut pressing = false;
        loop {
            let (told, drawn) = cx.read_entity(&home, |home, _| {
                (home.shown.pointer, home.shown.marks.clone())
            });
            let now = Instant::now();
            going = told.map(|told| Going::follow(going, told, now));
            marks = drawn
                .into_iter()
                .map(|mark| {
                    let since = marks
                        .iter()
                        .find(|(known, _)| known.id == mark.id)
                        .map_or(now, |(_, since)| *since);
                    (mark, since)
                })
                .collect();

            let needed = going.is_some() || marks.iter().any(|(mark, _)| place_of(mark).is_some());
            if needed || sheets.iter().any(|sheet| sheet.shown) {
                let screens = native::screens();
                sheets.retain(|sheet| {
                    let stays = screens.contains(&sheet.screen);
                    if !stays {
                        let _ = sheet.window.update(cx, |_, window, _| window.remove_window());
                    }
                    stays
                });
                for screen in screens {
                    let shows = marks.iter().any(|(mark, _)| is_on(mark, &screen))
                        || going.is_some_and(|going| {
                            let ((x, y), goes) = going.at(now);
                            let at = Spot {
                                x: x as i32,
                                y: y as i32,
                            };
                            screen.whole.has(at) || goes && screen.whole.has(going.to)
                        });
                    let known = sheets.iter().position(|sheet| sheet.screen == screen);
                    let at = match known {
                        Some(at) => at,
                        None if shows => match sheet(&home, screen, cx).await {
                            Ok(sheet) => {
                                sheets.push(sheet);
                                sheets.len() - 1
                            }
                            Err(error) => {
                                log::warn!("nothing can be drawn over the screen: {error:#}");
                                return;
                            }
                        },
                        None => continue,
                    };
                    let sheet = &mut sheets[at];
                    let looked = sheet.window.update(cx, |overlay, _, cx| {
                        overlay.look(going, &marks, cx)
                    });
                    let Ok(on_words) = looked else { return };
                    // Before it shows, so that what it held isn't seen.
                    if sheet.shown != shows {
                        sheet.shown = shows;
                        sheet.native.show(shows);
                    }
                    if sheet.passes == on_words {
                        sheet.passes = !on_words;
                        sheet.native.passes(!on_words);
                    }
                }
            }
            // What the user was shown to press is of no use once pressed.
            let pressed = native::pressing() && !screen::borrows_pointer();
            if pressed
                && !pressing
                && let Some(at) = native::pointer()
                && !sheets.iter().any(|sheet| sheet.shown && !sheet.passes)
            {
                for (mark, _) in &marks {
                    let shows = !matches!(mark.shape, Shape::Note(_) | Shape::Path(_));
                    if shows && place_of(mark).is_some_and(|area| area.has(at)) {
                        cx.read_entity(&home, |home, _| {
                            home.tell(Command::Unmark(Some(mark.id)));
                        });
                    }
                }
            }
            pressing = pressed;
            let wait = if needed { CLOSE_LOOK } else { LOOK };
            cx.background_executor().timer(wait).await;
        }
    })
    .detach();
}

async fn sheet(home: &Entity<Home>, screen: Screen, cx: &mut AsyncApp) -> anyhow::Result<Sheet> {
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            Point::default(),
            size(px(320.), px(240.)),
        ))),
        titlebar: None,
        kind: WindowKind::PopUp,
        focus: false,
        show: false,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        // It is never the active window, and moves as smoothly as one.
        inactive_frame_interval: None,
        ..Default::default()
    };
    let home = home.clone();
    let window = cx
        .update(|cx| {
            cx.open_window(options, move |window, cx| {
                window.set_window_title(words::NAME);
                cx.new(move |_| Overlay::new(home, screen))
            })
        })
        .await?;
    let native = window
        .update(cx, |_, window, _| Native::of(window))?
        .ok_or_else(|| anyhow::anyhow!("the system has no window for it"))?;
    native.float();
    native.passes(true);
    let place = cover(&screen);
    native.place(place);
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
    going: Option<Going>,
    marks: Vec<(Mark, Instant)>,
    /// Where the words are, by the number of what they are about.
    words: HashMap<u64, Bounds<Pixels>>,
    /// Those the user's pointer is on.
    over: Option<u64>,
}

impl Overlay {
    pub fn new(home: Entity<Home>, screen: Screen) -> Self {
        Self {
            home,
            screen,
            answer: Answer::new(screen),
            going: None,
            marks: Vec::new(),
            words: HashMap::new(),
            over: None,
        }
    }

    /// As it is once all of it is drawn.
    #[cfg(feature = "pictures")]
    pub fn still(mut self, at: Spot, marks: Vec<Mark>) -> Self {
        let before = Instant::now() - Duration::from_secs(5);
        self.going = Some(Going {
            from: at,
            to: at,
            since: before,
            over: Duration::ZERO,
            moves: 0,
            presses: 0,
            pressed: None,
        });
        self.over = marks.last().map(|mark| mark.id);
        self.marks = marks.into_iter().map(|mark| (mark, before)).collect();
        self
    }

    /// Takes in what there is to show. Whether the user's pointer is on some
    /// words.
    fn look(
        &mut self,
        going: Option<Going>,
        marks: &[(Mark, Instant)],
        cx: &mut Context<Self>,
    ) -> bool {
        let here: Vec<(Mark, Instant)> = marks
            .iter()
            .filter(|(mark, _)| is_on(mark, &self.screen))
            .cloned()
            .collect();
        let told = |going: &Option<Going>| going.map(|going| (going.moves, going.presses));
        let over = (!screen::borrows_pointer())
            .then(native::pointer)
            .flatten()
            .map(|at| self.here(at.x as f32, at.y as f32))
            .and_then(|at| {
                self.words
                    .iter()
                    .find(|(_, place)| place.contains(&at))
                    .map(|(id, _)| *id)
            });
        if here != self.marks || told(&going) != told(&self.going) || over != self.over {
            self.words
                .retain(|id, _| here.iter().any(|(mark, _)| mark.id == *id));
            (self.marks, self.over) = (here, over);
            cx.notify();
        }
        self.going = going;
        let pointer = (!screen::borrows_pointer())
            .then(native::pointer)
            .flatten()
            .map(|at| (at.x as f32, at.y as f32));
        let wants = self.answer.look(self.home.read(cx), pointer, Instant::now());
        if wants.changed {
            cx.notify();
        }
        self.over.is_some() || wants.held
    }

    /// A place of the desktop, in the points of this window.
    fn here(&self, x: f32, y: f32) -> Point<Pixels> {
        point(
            px((x - self.screen.whole.x as f32) / self.screen.scale),
            px((y - self.screen.whole.y as f32) / self.screen.scale),
        )
    }

    fn area(&self, area: Area) -> Bounds<Pixels> {
        Bounds::from_corners(
            self.here(area.x as f32, area.y as f32),
            self.here((area.x + area.width) as f32, (area.y + area.height) as f32),
        )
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

    fn note(
        &self,
        mark: &Mark,
        place: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let (colors, shadows) = (theme.colors(), theme.shadows());
        let language = self.home.read(cx).language();
        let shown = follow_from(("note", mark.id), 0., 1., Timing::POPUP, window, cx);
        let id = mark.id;
        div()
            .absolute()
            .left(place.origin.x)
            .top(place.origin.y)
            .w(place.size.width)
            .min_h(place.size.height)
            .opacity(shown)
            .px(px(tokens::SPACE_3))
            .py(px(tokens::SPACE_2))
            .rounded(px(tokens::RADIUS_CARD))
            .bg(colors.surface)
            .shadow(elevation(shadows.raised))
            .text_size(px(tokens::TEXT_SM))
            .line_height(px(LINE))
            .text_color(colors.ink)
            .child(mark.text.clone())
            .when(self.over == Some(id), |note| {
                note.child(
                    div()
                        .absolute()
                        .top(px(4.))
                        .right(px(4.))
                        .rounded(px(tokens::RADIUS_CONTROL))
                        .bg(colors.surface)
                        .child(
                            Button::new(("away", id))
                                .icon(IconName::X)
                                .variant(ButtonVariant::Secondary)
                                .size(ButtonSize::Sm)
                                .shape(Form::Rounded)
                                .tooltip(language.pick("Remove", "Retirer"), None::<String>)
                                .on_click(cx.listener(move |overlay, _, _, cx| {
                                    overlay.home.read(cx).tell(Command::Unmark(Some(id)));
                                })),
                        ),
                )
            })
            .into_any_element()
    }
}

/// The room the words of a note take.
fn measured(text: &str, font: Font, color: Hsla, window: &Window) -> Size<Pixels> {
    let run = TextRun {
        len: text.len(),
        font,
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let around = size(px(2. * tokens::SPACE_3), px(2. * tokens::SPACE_2));
    let most = px(WORDS) - around.width;
    let lines = window
        .text_system()
        .shape_text(
            text.to_string().into(),
            px(tokens::TEXT_SM),
            &[run],
            Some(most),
            None,
        )
        .unwrap_or_default();
    let (mut width, mut height) = (px(0.), px(0.));
    for line in &lines {
        let line = line.size(px(LINE));
        width = width.max(line.width);
        height += line.height;
    }
    size(
        px(f32::from(width).ceil() + 1.) + around.width,
        height.max(px(LINE)) + around.height,
    )
}

fn stroke(line: &[Point<Pixels>], thick: f32, color: Hsla, window: &mut Window) {
    let Some((first, rest)) = line.split_first() else {
        return;
    };
    let mut path = PathBuilder::default().with_style(PathStyle::Stroke(StrokeOptions {
        line_width: thick,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..StrokeOptions::default()
    }));
    path.move_to(*first);
    for at in rest {
        path.line_to(*at);
    }
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

/// A line that is seen on anything: with a light edge.
fn drawn(line: &[Point<Pixels>], color: Hsla, window: &mut Window) {
    stroke(line, THICK + 2.5, gpui::white().opacity(0.85), window);
    stroke(line, THICK, color, window);
}

/// What is painted, of the shapes and of the pointer.
enum Painted {
    Line(Vec<Point<Pixels>>, Hsla),
    Wash(Bounds<Pixels>, Hsla),
    Ring(Point<Pixels>, f32, Hsla),
    Pointer(Point<Pixels>, Hsla),
}

impl Render for Overlay {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = Instant::now();
        let theme = cx.theme();
        let (accent, ink) = (theme.colors().accent.into(), theme.colors().ink.into());
        let family = theme.font_family();
        let still = theme.reduced_motion();
        let room = {
            let free = self.area(self.screen.free);
            Bounds::from_corners(
                free.origin + point(px(EDGE), px(TOP)),
                free.bottom_right() - point(px(EDGE), px(EDGE)),
            )
        };
        let mut painted = Vec::new();
        let mut moving = false;
        let mut notes: Vec<(Mark, Bounds<Pixels>)> = Vec::new();
        let mut taken: Vec<Bounds<Pixels>> = Vec::new();
        let font = Font {
            family: family.clone(),
            weight: FontWeight::NORMAL,
            ..window.text_style().font()
        };
        for (mark, since) in &self.marks {
            let share = now.saturating_duration_since(*since).as_secs_f32() / DRAWN.as_secs_f32();
            let share = if still || share >= 1. {
                1.
            } else {
                moving = true;
                tokens::EASING_OUT_STRONG.ease(share)
            };
            let color = Self::color(mark.color, cx);
            let about = match &mark.shape {
                Shape::Circle(area) => {
                    let line = lines::circle(self.area(*area));
                    let about = lines::around(&line);
                    painted.push(Painted::Line(lines::begun(&line, share), color));
                    Some(about)
                }
                Shape::Box(area) => {
                    let line = lines::frame(self.area(*area));
                    let about = lines::around(&line);
                    painted.push(Painted::Line(lines::begun(&line, share), color));
                    Some(about)
                }
                Shape::Highlight(area) => {
                    let about = self.area(*area).dilate(px(2.));
                    let mut wash = about;
                    wash.size.width *= share;
                    painted.push(Painted::Wash(wash, color.opacity(0.32)));
                    Some(about)
                }
                Shape::Arrow(area) => {
                    let (shaft, head) = lines::arrow(self.area(*area), room);
                    // The words are at its tail.
                    let tail = Bounds::new(shaft[0], Size::default());
                    taken.push(lines::around(&shaft));
                    painted.push(Painted::Line(lines::begun(&shaft, share), color));
                    if share >= 1. {
                        painted.push(Painted::Line(head, color));
                    }
                    Some(tail)
                }
                Shape::Path(points) => {
                    let line: Vec<_> = points
                        .iter()
                        .map(|at| self.here(at.x as f32, at.y as f32))
                        .collect();
                    let about = lines::around(&line);
                    painted.push(Painted::Line(lines::begun(&line, share), color));
                    Some(about)
                }
                Shape::Note(area) => area.map(|area| self.area(area)),
            };
            let Some(about) = about else { continue };
            taken.push(about);
            if !mark.text.trim().is_empty() {
                let words = measured(&mark.text, font.clone(), ink, window);
                let place = lines::beside(about, words, room, &taken);
                taken.push(place);
                notes.push((mark.clone(), place));
            }
        }
        self.words = notes.iter().map(|(mark, place)| (mark.id, *place)).collect();
        if let Some(going) = &self.going {
            let ((x, y), goes) = going.at(now);
            let at = self.here(x, y);
            if let Some(pressed) = going.pressed {
                let share =
                    now.saturating_duration_since(pressed).as_secs_f32() / RING.as_secs_f32();
                if share < 1. {
                    moving = true;
                    painted.push(Painted::Ring(at, share, accent));
                }
            }
            painted.push(Painted::Pointer(at, accent));
            moving |= goes;
        }
        if moving {
            window.request_animation_frame();
        }
        let notes: Vec<AnyElement> = notes
            .iter()
            .map(|(mark, place)| self.note(mark, *place, window, cx))
            .collect();
        let answer = self.answer.render(&self.home.clone(), now, window, cx);
        // The pointer is over the words.
        let above = painted.split_off(
            painted
                .iter()
                .position(|painted| matches!(painted, Painted::Ring(..) | Painted::Pointer(..)))
                .unwrap_or(painted.len()),
        );
        div()
            .relative()
            .size_full()
            .font_family(family)
            .child(paint(painted))
            .children(notes)
            .children(answer)
            .child(paint(above))
    }
}

fn paint(painted: Vec<Painted>) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |_, (), window, _| {
            for painted in painted {
                match painted {
                    Painted::Line(line, color) => drawn(&line, color, window),
                    Painted::Wash(area, color) => {
                        window.paint_quad(fill(area, color).corner_radii(px(3.)));
                    }
                    Painted::Ring(at, share, color) => {
                        let out = tokens::EASING_OUT_STRONG.ease(share);
                        window.paint_quad(
                            fill(lines::dot(at, 4. + 18. * out), color.opacity(0.4 * (1. - share)))
                                .corner_radii(px(4. + 18. * out)),
                        );
                    }
                    Painted::Pointer(tip, color) => {
                        let mut line = lines::pointer(tip);
                        line.push(line[0]);
                        stroke(&line, 5., gpui::white(), window);
                        let mut inside = PathBuilder::fill();
                        inside.add_polygon(&line, true);
                        if let Ok(inside) = inside.build() {
                            window.paint_path(inside, color);
                        }
                        stroke(&line, 1.5, color, window);
                    }
                }
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pointer_turns_from_where_it_has_got_to() {
        let now = Instant::now();
        let told = Pointer {
            at: Spot { x: 100, y: 0 },
            over: Duration::from_millis(100),
            moves: 1,
            presses: 0,
        };
        let mut going = Going::follow(None, told, now);
        going.from = Spot { x: 0, y: 0 };
        assert_eq!(going.at(now + Duration::from_millis(100)), ((100., 0.), false));
        let halfway = now + Duration::from_millis(50);
        let ((x, _), goes) = going.at(halfway);
        assert!(goes && x > 0. && x < 100.);
        let back = Pointer {
            at: Spot { x: 0, y: 0 },
            moves: 2,
            presses: 1,
            ..told
        };
        let turned = Going::follow(Some(going), back, halfway);
        let ((from, _), _) = turned.at(halfway);
        assert!((from - x).abs() <= 0.5);
        assert_eq!(turned.pressed, Some(halfway));
    }

    #[test]
    fn a_mark_is_drawn_on_one_screen() {
        let screen = |x| Screen {
            whole: Area { x, y: 0, width: 1000, height: 600 },
            free: Area { x, y: 0, width: 1000, height: 560 },
            scale: 1.,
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
