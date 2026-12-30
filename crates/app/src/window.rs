//! The one window of Aloud: what is under way and what was before at its
//! side, and beside it what is looked at, or the settings.

mod entry;
pub mod field;
mod going;
mod markdown;
mod place;
mod side;
pub mod when;

pub use self::side::titled;

use crate::{home::Home, preferences::Preferences, words};
use conversation::library::Library;
use entry::{Before, EntryEvent};
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, Elevated as _, EmptyState, EmptyStateSize,
    IconName, elevation, focus,
    motion::{self, Timing, faded},
    tokens,
};
use going::Going;
use gpui::{
    AnimationExt as _, AnyElement, App, AppContext as _, Context, Entity, FocusHandle, Global,
    InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton, ParentElement as _, Render,
    Role, SharedString, StatefulInteractiveElement as _, Styled as _, Task, TitlebarOptions,
    Window, WindowBounds, WindowHandle, WindowOptions, div, prelude::FluentBuilder as _, px,
};
use side::{Side, SideEvent};
use std::time::Duration;

/// What the window shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Page {
    /// What it was left on.
    Left,
    /// All there is of before, in the side: what is beside it isn't what
    /// was asked for, but never the settings.
    All,
    Settings,
    /// One of before, by its id: a conversation, or a meeting.
    Entry(String),
    /// One of what is under way, by its number.
    UnderWay(u64),
}

struct Opened(WindowHandle<Main>);

impl Global for Opened {}

/// Whether it is opened.
pub fn is_open(cx: &mut App) -> bool {
    let opened = cx.try_global::<Opened>().map(|opened| opened.0);
    opened.is_some_and(|window| window.update(cx, |_, _, _| ()).is_ok())
}

/// The one that is open.
#[cfg(feature = "pictures")]
pub fn opened(cx: &App) -> Option<WindowHandle<Main>> {
    cx.try_global::<Opened>().map(|opened| opened.0)
}

/// How long it is let be moved before where it is is written.
const KEPT_AFTER: Duration = Duration::from_millis(500);
/// Narrower than this, the side is folded: it opens over the page.
const FOLDS: f32 = 720.;

/// Opens the window on `page`, where it was left, or brings it forward.
pub fn open(home: &Entity<Home>, page: Page, cx: &mut App) {
    if let Some(window) = cx.try_global::<Opened>().map(|opened| opened.0)
        && window
            .update(cx, |main, window, cx| {
                main.goes(page.clone(), None, window, cx);
                window.activate_window();
            })
            .is_ok()
    {
        cx.activate(true);
        return;
    }
    let folder = home.read(cx).folder();
    let left = place::read(&folder);
    // The main screen first: it is where the window goes without another.
    let main = cx.primary_display().map(|display| display.id());
    let mut displays = cx.displays();
    displays.sort_by_key(|display| Some(display.id()) != main);
    let screens: Vec<place::Screen> = displays
        .iter()
        .map(|display| place::Screen {
            name: display.uuid().ok().map(|name| name.to_string()),
            all: display.bounds(),
            free: display.visible_bounds(),
        })
        .collect();
    let (at, bounds) = place::opens(left.as_ref(), &screens);
    let options = WindowOptions {
        window_bounds: Some(bounds),
        display_id: at.map(|at| displays[at].id()),
        titlebar: Some(TitlebarOptions {
            title: Some(words::NAME.into()),
            ..Default::default()
        }),
        window_min_size: Some(place::LEAST),
        ..Default::default()
    };
    let lists = page == Page::All;
    let page = match page {
        // It may have been deleted since.
        Page::Left | Page::All => left.map(|left| left.page).filter(|page| match page {
            Page::Entry(id) => Library::of(&folder).place(id).exists(),
            _ => !lists,
        }),
        page => Some(page),
    };
    let (home, page) = (home.clone(), page.unwrap_or(Page::Left));
    #[cfg(target_os = "macos")]
    crate::menus::opens(cx);
    let opening = cx.open_window(options, move |window, cx| {
        cx.new(|cx| {
            let mut main = Main::new(home, page, window, cx);
            if lists {
                main.lists(window, cx);
            }
            main
        })
    });
    cx.spawn(async move |cx| match opening.await {
        // From the pill, which leaves the program the user is in the active
        // one, it would come behind it on macOS.
        Ok(window) => cx.update(|cx| {
            #[cfg(target_os = "macos")]
            crate::menus::opened(Some(window.window_id()), cx);
            cx.set_global(Opened(window));
            cx.activate(true);
        }),
        Err(error) => {
            log::warn!("window: it couldn't be opened: {error}");
            #[cfg(target_os = "macos")]
            cx.update(|cx| crate::menus::opened(None, cx));
        }
    })
    .detach();
}

/// What is beside the side.
enum Beside {
    /// Nothing yet: what there is is being read, or there is nothing.
    Nothing,
    Settings,
    Entry(Entity<Before>),
    Going(Entity<Going>),
}

pub struct Main {
    pub home: Entity<Home>,
    page: Page,
    beside: Beside,
    side: Entity<Side>,
    pub settings: Entity<Preferences>,
    /// In a small window, the side is over the page.
    unfolded: bool,
    /// What has the keys while none of its controls does.
    keys: FocusHandle,
    /// Where it is is written once it is let go of.
    keeping: Option<Task<()>>,
}

impl Main {
    pub fn new(
        home: Entity<Home>,
        page: Page,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let settings = cx.new(|cx| Preferences::new(home.clone(), window, cx));
        let side = cx.new(|cx| Side::new(home.clone(), Page::Left, window, cx));
        cx.subscribe_in(&side, window, |this, _, event, window, cx| match event {
            SideEvent::Goes(page, line) => this.goes(page.clone(), line.clone(), window, cx),
            SideEvent::Asked => this.folds(window, cx),
        })
        .detach();
        // Once it is known what there is, the newest is shown.
        cx.observe_in(&side, window, |this, side, window, cx| {
            if this.page == Page::Left
                && let Some(newest) = side.read(cx).newest().map(String::from)
            {
                let unfolded = this.unfolded;
                this.goes(Page::Entry(newest), None, window, cx);
                // It comes by itself: the side the user looks at stays.
                if unfolded {
                    this.unfolds(window, cx);
                }
            }
            cx.notify();
        })
        .detach();
        cx.observe(&home, |_, _, cx| cx.notify()).detach();
        cx.observe_window_bounds(window, |this, window, cx| this.is_moved(window, cx))
            .detach();
        let keys = cx.focus_handle();
        window.focus(&keys, cx);
        let mut main = Self {
            home,
            page: Page::Left,
            beside: Beside::Nothing,
            side,
            settings,
            unfolded: false,
            keys,
            keeping: None,
        };
        main.goes(page, None, window, cx);
        main
    }

    /// Shows `page`, and in it the `line` that was looked for.
    pub fn goes(
        &mut self,
        page: Page,
        line: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match page {
            Page::Left => return,
            Page::All => return self.lists(window, cx),
            _ => self.folds(window, cx),
        }
        if page == self.page {
            if let (Beside::Entry(entry), true) = (&self.beside, line.is_some()) {
                entry.update(cx, |entry, cx| entry.wants(line, cx));
            }
            return;
        }
        self.beside = match &page {
            Page::Settings => Beside::Settings,
            Page::UnderWay(id) => {
                Beside::Going(cx.new(|cx| Going::new(self.home.clone(), *id, cx)))
            }
            Page::Entry(id) => {
                let library = self.side.read(cx).library().clone();
                let entry = cx.new(|cx| {
                    Before::new(self.home.clone(), library, id.clone(), line, window, cx)
                });
                cx.subscribe_in(&entry, window, |this, entry, event, window, cx| {
                    let id = entry.read(cx).id.clone();
                    this.side.update(cx, |side, cx| match event {
                        EntryEvent::Named(title) => side.is_named(&id, title, cx),
                        EntryEvent::Deleted => side.is_without(&id, cx),
                    });
                    if matches!(event, EntryEvent::Deleted) {
                        this.is_left(window, cx);
                    }
                })
                .detach();
                Beside::Entry(entry)
            }
            Page::Left | Page::All => Beside::Nothing,
        };
        self.page = page.clone();
        self.side.update(cx, |side, cx| side.is_on(page, cx));
        self.is_moved(window, cx);
        cx.notify();
    }

    /// Shows all there is of before: a small window has the side over the
    /// page for it.
    fn lists(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.page == Page::Settings {
            self.is_left(window, cx);
        }
        if window.viewport_size().width < px(FOLDS) {
            return self.unfolds(window, cx);
        }
        // One that is opening may not have its size yet: a large one folds it
        // as it is drawn.
        self.unfolded = true;
        cx.notify();
    }

    /// What was shown is gone: the newest is, if there is one.
    fn is_left(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.page = Page::Left;
        self.beside = Beside::Nothing;
        window.focus(&self.keys, cx);
        if let Some(newest) = self.side.read(cx).newest().map(String::from) {
            self.goes(Page::Entry(newest), None, window, cx);
        }
        self.is_moved(window, cx);
        cx.notify();
    }

    /// The side as the pictures have it.
    #[cfg(feature = "pictures")]
    pub fn still(&mut self, search: Option<&str>, unfolded: bool, cx: &mut Context<Self>) {
        self.unfolded = unfolded;
        if let Some(words) = search {
            self.side.update(cx, |side, cx| side.writes(words, cx));
        }
        cx.notify();
    }

    /// How many of before are listed.
    #[cfg(feature = "pictures")]
    pub fn how_many(&self, cx: &gpui::App) -> usize {
        self.side.read(cx).how_many()
    }

    /// All of before is asked for while it is still being read.
    #[cfg(feature = "pictures")]
    pub fn lists_early(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.page = Page::Left;
        self.beside = Beside::Nothing;
        self.lists(window, cx);
        self.side.update(cx, |_, cx| cx.notify());
    }

    #[cfg(feature = "pictures")]
    pub fn is_unfolded(&self) -> bool {
        self.unfolded
    }

    #[cfg(feature = "pictures")]
    pub fn page(&self) -> &Page {
        &self.page
    }

    #[cfg(feature = "pictures")]
    pub fn entry(&self) -> Option<Entity<Before>> {
        match &self.beside {
            Beside::Entry(entry) => Some(entry.clone()),
            _ => None,
        }
    }

    fn folds(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.unfolded {
            self.unfolded = false;
            window.focus(&self.keys, cx);
            cx.notify();
        }
    }

    fn unfolds(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.unfolded = true;
        let keys = self.side.read(cx).first_keys(cx);
        window.focus(&keys, cx);
        cx.notify();
    }

    /// It is elsewhere, of another size or on another page.
    fn is_moved(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.keeping = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(KEPT_AFTER).await;
            let _ = this.update_in(cx, |this, window, cx| {
                let bounds = window.window_bounds();
                let left = place::Left {
                    bounds: bounds.get_bounds(),
                    screen: window
                        .display(cx)
                        .and_then(|display| display.uuid().ok())
                        .map(|name| name.to_string()),
                    largest: matches!(bounds, WindowBounds::Maximized(_)),
                    page: this.page.clone(),
                };
                place::write(&this.home.read(cx).folder(), &left);
            });
        }));
    }

    fn beside(&self, cx: &mut Context<Self>) -> AnyElement {
        let l = self.home.read(cx).language();
        match &self.beside {
            Beside::Settings => self.settings.clone().into_any_element(),
            Beside::Entry(entry) => entry.clone().into_any_element(),
            Beside::Going(going) => going.clone().into_any_element(),
            Beside::Nothing => div()
                .flex()
                .size_full()
                .items_center()
                .justify_center()
                .p(px(tokens::SPACE_5))
                .when(self.side.read(cx).is_empty(), |page| {
                    page.child(
                        EmptyState::new(l.pick("Nothing here yet", "Rien ici pour l'instant"))
                            .hint(l.pick(
                                "What you talk about, and the notes of your meetings, are found here.",
                                "Vos conversations et les notes de vos réunions se retrouvent ici.",
                            ))
                            .icon(IconName::ChatCircle)
                            .size(EmptyStateSize::Block),
                    )
                })
                .into_any_element(),
        }
    }

    /// The side over the page, in a small window, and what is around it.
    fn over(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let timing = if self.unfolded {
            Timing::MOVE
        } else {
            Timing::FAST_OUT
        };
        let shown = motion::follow(
            "unfolded",
            if self.unfolded { 1. } else { 0. },
            timing,
            window,
            cx,
        );
        if shown <= 0. {
            return None;
        }
        let colors = cx.theme().colors();
        // Less motion: it only fades.
        let away = if cx.theme().reduced_motion() {
            0.
        } else {
            side::WIDE * (1. - shown)
        };
        let shadow = elevation(cx.theme().shadows().overlay);
        Some(
            div()
                .absolute()
                .inset_0()
                .occlude()
                .child(
                    div()
                        .id("around")
                        .absolute()
                        .inset_0()
                        .bg(faded(colors.scrim, shown))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, window, cx| this.folds(window, cx)),
                        ),
                )
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left(px(-away))
                        .opacity(if away > 0. { 1. } else { shown })
                        .occlude()
                        .child(self.side.clone())
                        .elevated(px(0.), shadow),
                )
                .into_any_element(),
        )
    }
}

impl Render for Main {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let small = window.viewport_size().width < px(FOLDS);
        if !small {
            self.unfolded = false;
        }
        let l = self.home.read(cx).language();
        let (family, colors) = (cx.theme().font_family(), cx.theme().colors());
        let (keys, still) = (self.keys.clone(), cx.theme().reduced_motion());
        let settings = self.page == Page::Settings;
        let page = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(self.beside(cx));
        // A page comes in where the other was.
        let page = if still {
            page.into_any_element()
        } else {
            let id = SharedString::from(format!("page-{:?}", self.page));
            page.with_animation(id, Timing::BASE.animation(), |page, part| {
                page.opacity(part)
            })
            .into_any_element()
        };
        let opens = small.then(|| {
            div()
                .flex()
                .flex_none()
                .px(px(tokens::SPACE_3))
                .pt(px(10.))
                .when(settings, |bar| bar.bg(colors.inset))
                .child(
                    Button::new("unfold")
                        .icon(IconName::SidebarSimple)
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::Sm)
                        .muted()
                        .tooltip(
                            l.pick("Show the list", "Afficher la liste"),
                            None::<SharedString>,
                        )
                        .on_click(cx.listener(|this, _, window, cx| this.unfolds(window, cx))),
                )
        });
        div()
            .id("window")
            .role(Role::Group)
            .aria_label(words::NAME)
            .track_focus(&self.keys)
            // Tab goes from control to control.
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                if let Some(forward) = focus::tabbed(event) {
                    focus::cycle(&keys, forward, window, cx);
                    cx.stop_propagation();
                } else if event.keystroke.key == "escape" && this.unfolded {
                    this.folds(window, cx);
                    cx.stop_propagation();
                }
            }))
            .relative()
            .flex()
            .size_full()
            .bg(colors.surface)
            .font_family(family)
            .text_size(px(tokens::TEXT_MD))
            .text_color(colors.ink)
            .when(!small, |window| window.child(self.side.clone()))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .children(opens)
                    .child(page),
            )
            .children(small.then(|| self.over(window, cx)).flatten())
    }
}
