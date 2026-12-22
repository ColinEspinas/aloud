//! The pill over the other windows: what is happening, in a few words, and
//! under it what waits for the user.
//!
//! Its window is larger than what it shows, and never changes size: the
//! pill grows with its words, and a card opens under it, without the window
//! being drawn twice at two sizes. Everywhere else in it, the pointer goes
//! through to the windows under.

mod approval;
mod setup;
mod written;

use crate::{
    home::Home,
    native::{self, Native, Screen},
    preferences, words,
};
use conversation::{
    Command, Status,
    engine::Agent,
    settings::{Place, Reading},
    talk::By,
};
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, Icon, IconName, ScrollArea, Shape, Spinner,
    TextArea, TextAreaEvent, elevation,
    motion::{Timing, follow},
    tokens,
};
use gpui::{
    AnyElement, App, AppContext as _, Bounds, Context, Div, Entity, Focusable as _, FontWeight,
    InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton, ParentElement as _, Pixels,
    Render, ScrollHandle, SharedString, StatefulInteractiveElement as _, Styled as _, Task,
    TextRun, Window, WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions, canvas,
    div, point, prelude::FluentBuilder as _, px, size,
};
use screen::{
    machine::{Area, Point as Spot},
    marks::Shape as Drawn,
};
use speech::models::Model;
use std::{cell::RefCell, rc::Rc, time::Duration};

/// The window, and the room left in it around what it shows, for its shadow.
const WIDTH: f32 = 400.;
const TALL: f32 = 520.;
const AROUND: f32 = 16.;
/// From the edges of the screen.
const EDGE: f32 = 8.;
const HEIGHT: f32 = 40.;
/// The most room the words take, and the width of a card.
const WORDS: f32 = 240.;
const CARD: f32 = 336.;
/// The room a written answer takes: it scrolls.
const TALLEST: f32 = 280.;
/// The bars of the sound, and how often they are looked at.
const BARS: [f32; 5] = [0.5, 0.8, 1., 0.7, 0.45];
const BAR_STEPS: f32 = 16.;
/// What a microphone hears of a quiet room.
const QUIET: f32 = 0.12;
const LOOK: Duration = Duration::from_millis(40);
/// How often, while the pointer is near.
const CLOSE_LOOK: Duration = Duration::from_millis(12);
/// How far the pointer goes before the pill goes with it.
const HELD: i32 = 5;
/// How long what the application tells is shown, and an answer once it is
/// over: the time to read it.
const TOLD: Duration = Duration::from_secs(12);
fn read_in(text: &str) -> Duration {
    Duration::from_millis((text.chars().count() as u64 * 60).clamp(8_000, 40_000))
}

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
        loop {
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
            let wait = if wish.close { CLOSE_LOOK } else { LOOK };
            cx.background_executor().timer(wait).await;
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
    /// The pointer is near.
    close: bool,
}

/// The pill, held by the pointer.
struct Hold {
    /// Where the pointer took it, and where the window was then.
    from: Spot,
    window: Area,
    moved: bool,
}

pub struct Pill {
    home: Entity<Home>,
    composer: Entity<TextArea>,
    /// Of the command asked for, and of an answer.
    reading: ScrollHandle,
    answered: ScrollHandle,
    /// How loud what is heard or said is, in steps.
    level: f32,
    /// The user wants the tool asked for to be allowed from now on.
    always: bool,
    /// The pointer is on the pill.
    over: bool,
    /// The user writes.
    writing: bool,
    keyboard: Option<bool>,
    hold: Option<Hold>,
    /// The screens, looked at now and then, and which one it is on.
    screens: Vec<Screen>,
    screen: usize,
    /// What it shows, as last drawn: the rest lets the pointer through.
    shapes: Rc<RefCell<Vec<Bounds<Pixels>>>>,
    /// What the application last told, until it is read.
    told: Option<SharedString>,
    /// How many times it told something.
    tellings: usize,
    /// The answer put away: it isn't shown again.
    put_away: Option<String>,
    leaving: Option<Task<()>>,
    looks: usize,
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
        let mut pill = Self {
            home,
            composer,
            reading: ScrollHandle::new(),
            answered: ScrollHandle::new(),
            level: 0.,
            always: false,
            over: false,
            writing: false,
            keyboard: None,
            hold: None,
            screens: Vec::new(),
            screen: 0,
            shapes: Rc::default(),
            told: None,
            tellings: 0,
            put_away: None,
            leaving: None,
            looks: 0,
        };
        pill.follow(cx);
        pill
    }

    /// Takes in that the conversation changed.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let home = self.home.read(cx);
        let view = &home.shown.view;
        if view.asked.is_none() {
            self.always = false;
        } else if home.hidden {
            // It waits for the user, who couldn't know of it.
            let home = self.home.clone();
            cx.defer(move |cx| home.update(cx, |home, cx| home.show(cx)));
        }
        let home = self.home.read(cx);
        let view = &home.shown.view;
        let notices: Vec<&str> = view
            .lines
            .iter()
            .filter(|line| line.by == By::Notice)
            .map(|line| line.text.as_str())
            .collect();
        if notices.len() > self.tellings
            && let Some(last) = notices.last()
        {
            self.told = Some(last.to_string().into());
            cx.spawn(async move |pill, cx| {
                cx.background_executor().timer(TOLD).await;
                let _ = pill.update(cx, |pill: &mut Self, cx| {
                    pill.told = None;
                    cx.notify();
                });
            })
            .detach();
        }
        self.tellings = notices.len();
        // An answer that is over stays for as long as it takes to read.
        let rests = matches!(view.status, Status::Listening | Status::Muted);
        match self.answer(cx) {
            Some(answer) if rests => {
                if self.leaving.is_none() {
                    self.leaving = Some(cx.spawn(async move |pill, cx| {
                        cx.background_executor().timer(read_in(&answer)).await;
                        let _ = pill.update(cx, |pill: &mut Self, cx| {
                            // Not while the user is on it.
                            if !pill.over {
                                pill.put_away = Some(answer);
                            }
                            pill.leaving = None;
                            cx.notify();
                        });
                    }));
                }
            }
            _ => self.leaving = None,
        }
        cx.notify();
    }

    /// The answer to read, when there is one.
    fn answer(&self, cx: &App) -> Option<String> {
        let home = self.home.read(cx);
        let silent = home.settings.reading == Reading::Nothing;
        written::answer(&home.shown.view.lines, silent)
            .filter(|answer| self.put_away.as_ref() != Some(answer))
    }

    /// Looks at the sound, and at the pointer: what the window is to be.
    fn look(&mut self, native: Option<Native>, cx: &mut Context<Self>) -> Wish {
        self.looks = self.looks.wrapping_add(1);
        let home = self.home.read(cx);
        let hidden = home.hidden;
        let (heard, said) = home.levels();
        let level = match home.shown.view.status {
            Status::Speaking => said,
            Status::Hearing | Status::Listening | Status::Asking => heard,
            _ => 0.,
        };
        // A quiet room draws nothing. It falls slower than it rises.
        let level = ((level - QUIET) / (1. - QUIET)).clamp(0., 1.).max(self.level - 0.12);
        let level = (level * BAR_STEPS).floor() / BAR_STEPS;
        if (level - self.level).abs() > f32::EPSILON && !hidden {
            self.level = level;
            cx.notify();
        }
        if hidden {
            // Started again from the desktop, it comes back.
            if self.looks.is_multiple_of(10) {
                self.home.update(cx, |home, cx| home.answer_the_door(cx));
            }
            return Wish {
                place: None,
                passes: true,
                shown: false,
                keyboard: self.keyboard.take(),
                close: false,
            };
        }

        let area = native.and_then(Native::area);
        let pointer = native::pointer();
        if self.screens.is_empty() || self.looks.is_multiple_of(25) || self.hold.is_some() {
            self.screens = native::screens();
        }
        let mut goes = None;
        if let (Some(hold), Some(at)) = (&mut self.hold, pointer) {
            let by = (at.x - hold.from.x, at.y - hold.from.y);
            hold.moved |= by.0.abs().max(by.1.abs()) >= HELD;
            let moved = hold.moved;
            let window = Area {
                x: hold.window.x + by.0,
                y: hold.window.y + by.1,
                ..hold.window
            };
            if !native::pressing() {
                self.hold = None;
                if moved {
                    self.let_go(window, cx);
                } else {
                    self.write(true, cx);
                }
            } else if moved {
                goes = Some(window);
            }
        }
        let screen = self.screens.get(self.screen).or(self.screens.first()).copied();
        if self.hold.is_none()
            && let Some(screen) = screen
        {
            // Another place was chosen, another scale, a screen went away.
            let wanted = placed(self.home.read(cx).settings.place, &screen);
            goes = (area != Some(wanted)).then_some(wanted);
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
            self.shapes
                .borrow()
                .iter()
                .any(|shape| shape.dilate(px(by)).contains(&at))
        };
        let inside = near(0.) && !screen::borrows_pointer();
        let over = (inside || self.hold.is_some()) && !self.writing;
        if over != self.over {
            self.over = over;
            cx.notify();
        }
        Wish {
            place: goes,
            passes: !inside && self.hold.is_none(),
            shown: true,
            keyboard: self.keyboard.take(),
            close: self.hold.is_some() || near(120.),
        }
    }

    /// The user let go of the pill: it goes to the nearest of its places.
    fn let_go(&mut self, window: Area, cx: &mut Context<Self>) {
        let screens = &self.screens;
        let middle = Spot {
            x: window.x + window.width / 2,
            y: window.y + window.height / 8,
        };
        let nearest = (0..screens.len()).min_by_key(|at| {
            let at = screens[*at].whole.nearest(middle);
            i64::from(at.x - middle.x).pow(2) + i64::from(at.y - middle.y).pow(2)
        });
        let Some(at) = nearest else { return };
        let free = screens[at].free;
        self.screen = at;
        let place = match (middle.x - free.x) * 3 / free.width.max(1) {
            ..=0 => Place::Left,
            1 => Place::Middle,
            _ => Place::Right,
        };
        self.home
            .update(cx, |home, cx| home.change(|settings| settings.place = place, cx));
    }

    /// Opens the field to write in, or closes it.
    fn write(&mut self, writing: bool, cx: &mut Context<Self>) {
        if self.writing != writing {
            self.writing = writing;
            self.keyboard = Some(writing);
            cx.notify();
        }
    }

    fn send(&mut self, cx: &mut Context<Self>) {
        let text = self.composer.read(cx).text().trim().to_string();
        if !text.is_empty() {
            self.composer.update(cx, |composer, cx| composer.set_text("", cx));
            self.home.read(cx).tell(Command::Tell(text));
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

    /// Whether nothing goes on until the user does what is asked under it.
    /// A voice that is to come isn't that: another speaks until then.
    fn waits(&self, cx: &Context<Self>) -> bool {
        let shown = &self.home.read(cx).shown;
        let hears = ![Model::Recogniser, Model::Activity]
            .iter()
            .any(|model| shown.missing.contains(model));
        self.step(cx).is_some_and(|step| step.action.is_some())
            && !(hears && shown.agent == Agent::Ready)
    }

    fn mark(&self, status: Status, waits: bool, cx: &App) -> AnyElement {
        let colors = cx.theme().colors();
        if waits {
            return Icon::new(IconName::WarningCircle)
                .size(px(16.))
                .color(colors.orange)
                .into_any_element();
        }
        let color = match status {
            Status::Starting | Status::Thinking | Status::Working => {
                return Spinner::new("busy").size(px(16.)).into_any_element();
            }
            Status::Muted => {
                return Icon::new(IconName::MicrophoneSlash)
                    .size(px(16.))
                    .color(colors.ink_3)
                    .into_any_element();
            }
            Status::Yielding => {
                return Icon::new(IconName::HandPointing)
                    .size(px(16.))
                    .color(colors.ink_2)
                    .into_any_element();
            }
            Status::Hearing | Status::Speaking => colors.accent,
            Status::Asking => colors.orange,
            Status::Listening => colors.ink_3,
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .size(px(18.))
            .children(BARS.map(|share| {
                div()
                    .w(px(2.))
                    .h(px(4. + 14. * self.level * share))
                    .rounded(px(1.))
                    .bg(color)
            }))
            .into_any_element()
    }

    /// What the pill says, and whether it is the end of it that matters.
    fn label(&self, waits: bool, cx: &App) -> (String, bool) {
        let home = self.home.read(cx);
        let language = home.language();
        let shown = &home.shown;
        let view = &shown.view;
        let status = words::status(view.status, language).to_string();
        if waits {
            return (language.pick("Setup needed", "À configurer").into(), false);
        }
        match view.status {
            // The words as they are heard.
            Status::Hearing => match view.lines.last() {
                Some(line) if line.by == By::User && !line.text.trim().is_empty() => {
                    (line.text.trim().to_string(), true)
                }
                _ => (status, false),
            },
            Status::Speaking => (shown.saying.clone().unwrap_or(status), false),
            Status::Working | Status::Thinking if view.compacting => {
                (words::compacting(language).into(), false)
            }
            Status::Working | Status::Thinking => {
                let tool = view
                    .lines
                    .iter()
                    .rev()
                    .find(|line| line.by == By::Tool && line.going)
                    .map(|line| words::tool(&line.text));
                (shown.doing.clone().or(tool).unwrap_or(status), false)
            }
            _ => (status, false),
        }
    }

    fn button(id: &'static str, icon: IconName) -> Button {
        Button::new(id)
            .icon(icon)
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::Sm)
            .shape(Shape::Rounded)
            .muted()
    }

    fn pill(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        let family = cx.theme().font_family();
        let home = self.home.read(cx);
        let language = home.language();
        let status = home.shown.view.status;
        let muted = home.shown.muted;
        let shortcut = (!home.settings.shortcut.is_empty())
            .then(|| words::keys(&home.settings.shortcut));
        let waits = self.waits(cx);
        let busy = self.busy(cx);
        let (label, end_matters) = self.label(waits, cx);
        let measured = |text: &str| {
            let mut style = window.text_style();
            style.font_family.clone_from(&family);
            style.font_weight = FontWeight::MEDIUM;
            let run = TextRun {
                len: text.len(),
                font: style.font(),
                color: colors.ink.into(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let text: SharedString = text.to_string().into();
            f32::from(
                window
                    .text_system()
                    .shape_line(text, px(tokens::TEXT_SM), &[run], None)
                    .width(),
            )
        };
        let label = fitted(&label.replace('\n', " "), WORDS, end_matters, measured);
        let wide = measured(&label).ceil().min(WORDS) + 1.;

        let mut buttons: Vec<AnyElement> = Vec::new();
        if busy {
            buttons.push(
                Self::button("stop", IconName::Stop)
                    .tooltip(
                        language.pick("Stop", "Arrêter"),
                        Some(language.pick("Esc twice", "Échap deux fois")),
                    )
                    .on_click(cx.listener(|pill, _, _, cx| {
                        pill.home.read(cx).tell(Command::Stop);
                    }))
                    .into_any_element(),
            );
        }
        if !busy || self.over {
            buttons.push(
                Self::button(
                    "microphone",
                    if muted {
                        IconName::MicrophoneSlash
                    } else {
                        IconName::Microphone
                    },
                )
                .tooltip(
                    if muted {
                        language.pick("Turn the microphone on", "Activer le micro")
                    } else {
                        language.pick("Turn the microphone off", "Couper le micro")
                    },
                    shortcut.clone(),
                )
                .on_click(cx.listener(|pill, _, _, cx| {
                    pill.home.update(cx, |home, _| home.toggle_microphone());
                }))
                .into_any_element(),
            );
        }
        if self.over {
            buttons.push(
                Self::button("settings", IconName::Gear)
                    .tooltip(language.pick("Settings", "Réglages"), None::<String>)
                    .on_click(cx.listener(|pill, _, _, cx| preferences::open(&pill.home, cx)))
                    .into_any_element(),
            );
            buttons.push(
                Self::button("hide", IconName::X)
                    .tooltip(language.pick("Hide", "Masquer"), shortcut)
                    .on_click(cx.listener(|pill, _, _, cx| {
                        pill.home.update(cx, |home, cx| home.hide(cx));
                    }))
                    .into_any_element(),
            );
        }
        let count = buttons.len() as f32;
        let width = tokens::SPACE_3 + 18. + tokens::SPACE_2 + wide + tokens::SPACE_2
            + count * 28.
            + (count - 1.) * 2.
            + 6.;
        let width = follow("width", width, Timing::MOVE, window, cx);
        self.surface(px(HEIGHT / 2.), cx)
            .flex()
            .items_center()
            .h(px(HEIGHT))
            .w(px(width))
            .pr(px(6.))
            .gap(px(tokens::SPACE_2))
            .child(
                div()
                    .id("words")
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .items_center()
                    .pl(px(tokens::SPACE_3))
                    .gap(px(tokens::SPACE_2))
                    .overflow_hidden()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|pill, _, window, _| {
                            if let (Some(from), Some(area)) =
                                (native::pointer(), Native::of(window).and_then(Native::area))
                            {
                                pill.hold = Some(Hold {
                                    from,
                                    window: area,
                                    moved: false,
                                });
                            }
                        }),
                    )
                    .when(!cfg!(windows), |words| {
                        words.on_click(cx.listener(|pill, _, _, cx| pill.write(true, cx)))
                    })
                    .child(self.mark(status, waits, cx))
                    .child(
                        div()
                            .flex_none()
                            .whitespace_nowrap()
                            .text_size(px(tokens::TEXT_SM))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(colors.ink)
                            .child(label),
                    ),
            )
            .child(div().flex().flex_none().gap(px(2.)).children(buttons))
            .into_any_element()
    }

    fn composer(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let language = self.home.read(cx).language();
        let empty = self.composer.read(cx).text().trim().is_empty();
        self.composer.update(cx, |composer, cx| {
            composer.set_placeholder(
                language.pick("What do you want done?", "Que voulez-vous faire ?"),
                cx,
            );
        });
        let focus = self.composer.focus_handle(cx);
        if !focus.is_focused(window) {
            window.focus(&focus, cx);
        }
        let width = follow("width", CARD, Timing::MOVE, window, cx);
        self.surface(px(HEIGHT / 2.), cx)
            .flex()
            .items_end()
            .w(px(width))
            .min_h(px(HEIGHT))
            .pl(px(tokens::SPACE_4))
            .pr(px(6.))
            .py(px(6.))
            .gap(px(tokens::SPACE_2))
            .text_size(px(tokens::TEXT_SM))
            .line_height(px(18.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .py(px(5.))
                    .child(self.composer.clone()),
            )
            .child(
                Button::new("send")
                    .icon(if empty { IconName::X } else { IconName::ArrowUp })
                    .variant(if empty {
                        ButtonVariant::Ghost
                    } else {
                        ButtonVariant::Primary
                    })
                    .size(ButtonSize::Sm)
                    .shape(Shape::Rounded)
                    .tooltip(
                        if empty {
                            language.pick("Close", "Fermer")
                        } else {
                            language.pick("Send", "Envoyer")
                        },
                        Some(if empty { "Esc" } else { "Enter" }),
                    )
                    .on_click(cx.listener(|pill, _, _, cx| pill.send(cx))),
            )
            .into_any_element()
    }

    /// Something that floats: the pointer is its own.
    fn surface(&self, radius: Pixels, cx: &App) -> Div {
        let theme = cx.theme();
        let shapes = self.shapes.clone();
        div()
            .relative()
            .flex_none()
            .rounded(radius)
            .bg(theme.colors().surface)
            .shadow(elevation(theme.shadows().raised))
            .child(
                canvas(
                    move |bounds, _, _| shapes.borrow_mut().push(bounds),
                    |_, (), _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
    }

    fn card(&self, inside: AnyElement, cx: &App) -> AnyElement {
        self.surface(px(tokens::RADIUS_WINDOW), cx)
            .w(px(CARD))
            .child(inside)
            .into_any_element()
    }

    /// Words with a button that puts them away.
    fn told(
        &self,
        id: &'static str,
        inside: impl IntoElement,
        away: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let language = self.home.read(cx).language();
        let body = div()
            .flex()
            .items_start()
            .gap(px(tokens::SPACE_2))
            .p(px(6.))
            .pl(px(tokens::SPACE_3))
            .text_size(px(tokens::TEXT_SM))
            .line_height(px(19.5))
            .child(div().flex_1().min_w_0().py(px(4.)).child(inside))
            .child(
                Self::button(id, IconName::X)
                    .tooltip(language.pick("Close", "Fermer"), None::<String>)
                    .on_click(cx.listener(move |pill, _, _, cx| {
                        away(pill, cx);
                        cx.notify();
                    })),
            )
            .into_any_element();
        self.card(body, cx)
    }

    /// The notes the agent wrote that are about no place in particular.
    fn notes(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let notes: Vec<(u64, String)> = self
            .home
            .read(cx)
            .shown
            .marks
            .iter()
            .filter(|mark| mark.shape == Drawn::Note(None))
            .map(|mark| (mark.id, mark.text.clone()))
            .collect();
        // What fits: the last ones.
        let from = notes.len().saturating_sub(3);
        notes[from..]
            .iter()
            .map(|(id, text)| {
                let id = *id;
                let text = written::shown(text, cx);
                self.told(
                    "note",
                    text,
                    move |pill, cx| pill.home.read(cx).tell(Command::Unmark(Some(id))),
                    cx,
                )
            })
            .enumerate()
            .map(|(at, note)| div().id(("note", at)).child(note).into_any_element())
            .collect()
    }

    fn cards(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut cards = Vec::new();
        if let Some(setup) = self.setup(cx) {
            cards.push(self.card(setup, cx));
        }
        if let Some(approval) = self.approval(cx) {
            cards.push(self.card(approval, cx));
        }
        if let Some(told) = self.told.clone() {
            cards.push(self.told("told", told, |pill, _| pill.told = None, cx));
        }
        if let Some(answer) = self.answer(cx) {
            let text = div()
                .id("answer")
                .max_h(px(TALLEST))
                .overflow_y_scroll()
                .track_scroll(&self.answered)
                .child(written::shown(&answer, cx));
            let text = ScrollArea::element("answer-area", text).tracking(&self.answered);
            cards.push(self.told(
                "answered",
                text,
                move |pill, _| pill.put_away = Some(answer.clone()),
                cx,
            ));
        }
        cards.extend(self.notes(cx));
        cards
    }
}

/// `text`, cut to take no more than `most`: at its beginning when its end
/// is what matters.
fn fitted(text: &str, most: f32, end_matters: bool, width: impl Fn(&str) -> f32) -> String {
    if width(text) <= most {
        return text.to_string();
    }
    let letters: Vec<char> = text.chars().collect();
    let cut = |kept: usize| -> String {
        if end_matters {
            let end: String = letters[letters.len() - kept..].iter().collect();
            format!("…{}", end.trim_start())
        } else {
            let start: String = letters[..kept].iter().collect();
            format!("{}…", start.trim_end())
        }
    };
    // The most letters that fit.
    let (mut fits, mut too_many) = (0, letters.len());
    while too_many - fits > 1 {
        let middle = usize::midpoint(fits, too_many);
        if width(&cut(middle)) <= most {
            fits = middle;
        } else {
            too_many = middle;
        }
    }
    cut(fits)
}

/// Where the window goes for the pill to be at `place` of `screen`.
fn placed(place: Place, screen: &Screen) -> Area {
    let long = |points: f32| (points * screen.scale).round() as i32;
    let free = screen.free;
    let (width, height) = (long(WIDTH), long(TALL));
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

impl Render for Pill {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (colors, family) = (theme.colors(), theme.font_family());
        let place = self.home.read(cx).settings.place;
        self.shapes.borrow_mut().clear();
        let first = if self.writing {
            self.composer(window, cx)
        } else {
            self.pill(window, cx)
        };
        let cards = self.cards(cx);
        div()
            .size_full()
            .flex()
            .flex_col()
            .map(|all| match place {
                Place::Left => all.items_start(),
                Place::Middle => all.items_center(),
                Place::Right => all.items_end(),
            })
            .gap(px(tokens::SPACE_2))
            .p(px(AROUND))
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
            .child(first)
            .children(cards)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_cut_where_they_matter_least() {
        let width = |text: &str| text.chars().count() as f32;
        assert_eq!(fitted("Open the settings", 20., true, width), "Open the settings");
        assert_eq!(fitted("Open the settings", 9., true, width), "…settings");
        assert_eq!(fitted("Open the settings", 9., false, width), "Open the…");
        assert_eq!(fitted("éééé", 3., true, width), "…éé");
    }

    #[test]
    fn the_pill_stays_on_its_screen() {
        let screen = Screen {
            whole: Area { x: 3440, y: -206, width: 1920, height: 1080 },
            free: Area { x: 3440, y: -206, width: 1920, height: 1040 },
            scale: 1.,
        };
        let left = placed(Place::Left, &screen);
        assert_eq!(left.x as f32 + AROUND, 3440. + EDGE);
        assert_eq!(left.y as f32 + AROUND, -206. + EDGE);
        let right = placed(Place::Right, &screen);
        assert_eq!((right.x + right.width) as f32 - AROUND, 5360. - EDGE);
        let middle = placed(Place::Middle, &screen);
        assert_eq!(middle.x + middle.width / 2, 3440 + 960);
        let sharper = placed(Place::Middle, &Screen { scale: 1.25, ..screen });
        assert_eq!(sharper.width, 500);
    }
}
