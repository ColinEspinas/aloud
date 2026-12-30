//! The side of the window: what is looked for or asked, what is under way,
//! what was before, and the settings.

use super::{
    Page,
    field::{self, boxed},
    when,
};
use crate::{home::Home, updating::Status};
use conversation::{
    Command,
    library::{Entry, Finder, Library, Of},
    under_way::{Stands, UnderWay, What},
};
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, Icon, IconName, ScrollArea, TextField,
    TextFieldEvent, focus,
    motion::{self, faded},
    tokens,
};
use gpui::{
    AnyElement, AppContext as _, Context, Entity, EventEmitter, FocusHandle, Focusable as _,
    InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton, ParentElement as _, Render,
    Role, ScrollStrategy, SharedString, StatefulInteractiveElement as _, Styled as _, Task,
    UniformListScrollHandle, Window, div, prelude::FluentBuilder as _, px, uniform_list,
};
use jiff::Zoned;
use speech::Language;
use std::{
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, SystemTime},
};

pub const WIDE: f32 = 252.;
const ROW: f32 = 32.;
/// One that is found by what was said in it, which stands under its name.
const TWO_LINES: f32 = 48.;
/// How much of the side what is under way may take, when there is a lot.
const MOST_UNDER_WAY: f32 = 5. * ROW;
/// How long the user stops writing before what they wrote is looked for.
const LOOKED_AFTER: Duration = Duration::from_millis(80);

/// One of before, in the words it is shown with.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub id: String,
    of: Of,
    title: SharedString,
    day: SharedString,
    /// Where the words looked for were said.
    line: Option<SharedString>,
}

/// The title of `entry`, or what it is until it has one.
pub fn titled(entry: &Entry, l: Language) -> String {
    match (entry.title.trim(), entry.of) {
        ("", Of::Meeting) => l.pick("Notes", "Notes").into(),
        ("", Of::Conversation) => l.pick("A conversation", "Une conversation").into(),
        (title, _) => title.into(),
    }
}

impl Row {
    fn new(entry: &Entry, line: Option<String>, now: &Zoned, l: Language) -> Self {
        Self {
            id: entry.id.clone(),
            of: entry.of,
            title: titled(entry, l).into(),
            day: when::day(entry.last, now, l).into(),
            line: line.map(|line| line.replace('\n', " ").into()),
        }
    }
}

pub enum SideEvent {
    /// To another page, and to what was looked for in it.
    Goes(Page, Option<String>),
    /// Something was asked: the voice, or the pill, answers.
    Asked,
}

pub struct Side {
    home: Entity<Home>,
    finder: Arc<Mutex<Finder>>,
    library: Library,
    field: Entity<TextField>,
    /// What is shown beside it.
    on: Page,
    /// All there is, the newest first; nothing until it was read once.
    rows: Option<Arc<[Row]>>,
    /// Those that have the words written, while there are some.
    found: Option<Arc<[Row]>>,
    /// The one the keys are on.
    at: Option<usize>,
    keys: FocusHandle,
    scroll: UniformListScrollHandle,
    looking: Option<Task<()>>,
    reading: Option<Task<()>>,
    /// The last ones the engine told of: others mean that something was kept.
    known: Vec<Entry>,
    /// The one going on, and its title.
    goes_on: Option<(String, String)>,
    /// How long notes have been taken is counted.
    counts: Option<Task<()>>,
}

impl EventEmitter<SideEvent> for Side {}

impl Side {
    pub fn new(home: Entity<Home>, on: Page, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let field = cx.new(|cx| TextField::new(window, cx));
        cx.subscribe(&field, |this, _, event, cx| {
            if matches!(event, TextFieldEvent::Changed) {
                this.looks(cx);
            }
        })
        .detach();
        cx.observe(&home, |this, home, cx| {
            let shown = &home.read(cx).shown;
            // The one going on is one of them once it has a title.
            let on = shown
                .goes_on
                .as_ref()
                .map(|entry| (entry.id.clone(), entry.title.clone()));
            if shown.earlier != this.known || on != this.goes_on {
                this.known.clone_from(&shown.earlier);
                this.goes_on = on;
                this.has_last_ones(cx);
                this.reads(cx);
            }
            cx.notify();
        })
        .detach();
        // What was said meanwhile, and the day, may have changed.
        cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                this.reads(cx);
            }
        })
        .detach();
        // What there is to look in is read once the user is about to: with a
        // lot of it, that takes a few seconds.
        cx.on_focus(&field.focus_handle(cx), window, |this, _, cx| {
            let finder = this.finder.clone();
            cx.background_executor()
                .spawn(async move {
                    finder
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .find("");
                })
                .detach();
        })
        .detach();
        let library = Library::of(&home.read(cx).folder());
        let known = home.read(cx).shown.earlier.clone();
        let mut side = Self {
            finder: Arc::new(Mutex::new(Finder::new(library.clone()))),
            library,
            field,
            on,
            rows: None,
            found: None,
            at: None,
            keys: cx.focus_handle().tab_stop(true),
            scroll: UniformListScrollHandle::new(),
            looking: None,
            reading: None,
            known,
            goes_on: None,
            counts: None,
            home,
        };
        side.has_last_ones(cx);
        side.reads(cx);
        side
    }

    /// Until all there is was read, the last ones the engine told of stand for
    /// it: a long list takes a while.
    fn has_last_ones(&mut self, cx: &Context<Self>) {
        if self.rows.is_some() {
            return;
        }
        let home = self.home.read(cx);
        let last = last_ones(home.shown.goes_on.as_ref(), &home.shown.earlier);
        if last.is_empty() {
            return;
        }
        let (now, l) = (Zoned::now(), home.language());
        self.rows = Some(
            last.iter()
                .map(|entry| Row::new(entry, None, &now, l))
                .collect(),
        );
    }

    pub fn library(&self) -> &Library {
        &self.library
    }

    /// `page` is shown beside it.
    pub fn is_on(&mut self, page: Page, cx: &mut Context<Self>) {
        self.on = page;
        // The keys go on from the one they opened, and from no other.
        if self.at.is_some() && self.at != self.chosen(&self.shown()) {
            self.at = None;
        }
        cx.notify();
    }

    /// Where the keys go first.
    pub fn first_keys(&self, cx: &gpui::App) -> FocusHandle {
        self.field.focus_handle(cx)
    }

    /// The newest of before.
    pub fn newest(&self) -> Option<&str> {
        self.rows.as_ref()?.first().map(|row| row.id.as_str())
    }

    /// Whether it knows what there is, and that there is nothing.
    pub fn is_empty(&self) -> bool {
        self.rows.as_ref().is_some_and(|rows| rows.is_empty())
    }

    /// `id` has another title.
    pub fn is_named(&mut self, id: &str, title: &str, cx: &mut Context<Self>) {
        for rows in [&mut self.rows, &mut self.found] {
            *rows = rows.as_ref().map(|rows| {
                let named = |row: &Row| {
                    let mut row = row.clone();
                    if row.id == id {
                        row.title = title.to_string().into();
                    }
                    row
                };
                rows.iter().map(named).collect()
            });
        }
        cx.notify();
    }

    /// `id` was deleted.
    pub fn is_without(&mut self, id: &str, cx: &mut Context<Self>) {
        for rows in [&mut self.rows, &mut self.found] {
            *rows = rows
                .as_ref()
                .map(|rows| rows.iter().filter(|row| row.id != id).cloned().collect());
        }
        self.at = None;
        cx.notify();
    }

    /// Reads what there is.
    pub fn reads(&mut self, cx: &mut Context<Self>) {
        let (library, l) = (self.library.clone(), self.home.read(cx).language());
        self.reading = Some(cx.spawn(async move |this, cx| {
            let rows = cx
                .background_executor()
                .spawn(async move {
                    let now = Zoned::now();
                    library
                        .list()
                        .iter()
                        .map(|entry| Row::new(entry, None, &now, l))
                        .collect::<Arc<[Row]>>()
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.rows.as_ref() != Some(&rows) {
                    this.rows = Some(rows);
                    cx.notify();
                }
                if this.found.is_some() {
                    this.looks(cx);
                }
            });
        }));
    }

    /// Looks for what is written.
    fn looks(&mut self, cx: &mut Context<Self>) {
        self.at = None;
        let words = self.field.read(cx).text().trim().to_string();
        cx.notify();
        if words.is_empty() {
            (self.looking, self.found) = (None, None);
            return;
        }
        let (finder, l) = (self.finder.clone(), self.home.read(cx).language());
        self.looking = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(LOOKED_AFTER).await;
            let rows = cx
                .background_executor()
                .spawn(async move {
                    let now = Zoned::now();
                    let found = finder
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .find(&words);
                    found
                        .into_iter()
                        .map(|found| {
                            let line = found.line.map(|line| near(&line, &words));
                            Row::new(&found.entry, line, &now, l)
                        })
                        .collect::<Arc<[Row]>>()
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.found = Some(rows);
                this.scroll.scroll_to_item(0, ScrollStrategy::Top);
                cx.notify();
            });
        }));
    }

    /// How many there are, as far as it knows.
    #[cfg(feature = "pictures")]
    pub fn how_many(&self) -> usize {
        self.rows.as_ref().map_or(0, |rows| rows.len())
    }

    /// Has `words` written, as the user would.
    #[cfg(feature = "pictures")]
    pub fn writes(&mut self, words: &str, cx: &mut Context<Self>) {
        self.field
            .update(cx, |field, cx| field.set_text(words.to_string(), cx));
        self.looks(cx);
    }

    fn shown(&self) -> Arc<[Row]> {
        self.found
            .as_ref()
            .or(self.rows.as_ref())
            .cloned()
            .unwrap_or_default()
    }

    /// The one that is shown beside, in `rows`.
    fn chosen(&self, rows: &[Row]) -> Option<usize> {
        match &self.on {
            Page::Entry(id) => rows.iter().position(|row| row.id == *id),
            _ => None,
        }
    }

    fn opens(&mut self, at: usize, cx: &mut Context<Self>) {
        if let Some(row) = self.shown().get(at) {
            let line = row.line.as_ref().map(|line| line.to_string());
            cx.emit(SideEvent::Goes(Page::Entry(row.id.clone()), line));
        }
    }

    /// Asks the agent what is written.
    fn asks(&mut self, cx: &mut Context<Self>) {
        let words = self.field.read(cx).text().trim().to_string();
        if words.is_empty() {
            return;
        }
        self.home.read(cx).tell(Command::Tell(words));
        self.clears(cx);
        cx.emit(SideEvent::Asked);
    }

    fn clears(&mut self, cx: &mut Context<Self>) {
        self.field.update(cx, |field, cx| field.set_text("", cx));
        (self.found, self.looking, self.at) = (None, None, None);
        cx.notify();
    }

    /// The keys go through the list, from the field and from the list itself.
    fn on_key(&mut self, writes: bool, event: &KeyDownEvent, cx: &mut Context<Self>) {
        if event.keystroke.modifiers.modified() {
            return;
        }
        let key = event.keystroke.key.as_str();
        let rows = self.shown();
        // A page of them, less one to know where one was.
        let page = (self.scroll.0.borrow().base_handle.bounds().size.height / px(ROW)) as usize;
        let last = rows.len().checked_sub(1);
        // From the list, the keys begin at what is shown.
        let at = self.at.or_else(|| self.chosen(&rows).filter(|_| !writes));
        let to = match (key, last) {
            ("escape", _) if writes && !self.field.read(cx).text().is_empty() => {
                self.clears(cx);
                return cx.stop_propagation();
            }
            ("enter", _) if writes && self.at.is_none() => {
                let words = self.field.read(cx).text();
                if !words.trim().is_empty() {
                    if is_question(words)
                        || self.found.as_ref().is_some_and(|found| found.is_empty())
                    {
                        self.asks(cx);
                    } else {
                        self.opens(0, cx);
                    }
                }
                return cx.stop_propagation();
            }
            ("enter", Some(_)) => {
                self.opens(at.unwrap_or(0), cx);
                return cx.stop_propagation();
            }
            ("space", Some(_)) if !writes => {
                self.opens(at.unwrap_or(0), cx);
                return cx.stop_propagation();
            }
            ("down", Some(last)) => at.map_or(0, |at| (at + 1).min(last)),
            // Back to what is written.
            ("up", Some(_)) if writes && matches!(at, None | Some(0)) => {
                self.at = None;
                cx.notify();
                return cx.stop_propagation();
            }
            ("up", Some(_)) => at.map_or(0, |at| at.saturating_sub(1)),
            ("pagedown", Some(last)) => at.map_or(0, |at| (at + page.max(2) - 1).min(last)),
            ("pageup", Some(_)) => at.map_or(0, |at| at.saturating_sub(page.max(2) - 1)),
            ("home", Some(_)) if !writes => 0,
            ("end", Some(last)) if !writes => last,
            _ => return,
        };
        self.at = Some(to);
        self.scroll.scroll_to_item(to, ScrollStrategy::Nearest);
        cx.stop_propagation();
        cx.notify();
    }

    fn search(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let l = self.home.read(cx).language();
        let words = l.pick("Search, or ask", "Chercher, ou demander");
        self.field
            .update(cx, |field, cx| field.set_placeholder(crate::words::hint(words), cx));
        let colors = cx.theme().colors();
        let glass = Icon::new(IconName::MagnifyingGlass)
            .size(px(15.))
            .color(colors.ink_3)
            .into_any_element();
        let written = !self.field.read(cx).text().is_empty();
        let clear = written.then(|| {
            Button::new("clear")
                .icon(IconName::X)
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Xs)
                .tab_stop(false)
                .tooltip(l.pick("Clear", "Effacer"), None::<SharedString>)
                .on_click(cx.listener(|this, _, window, cx| {
                    this.clears(cx);
                    window.focus(&this.field.focus_handle(cx), cx);
                }))
                .into_any_element()
        });
        div()
            .id("search")
            .mb(px(tokens::SPACE_1))
            .on_key_down(cx.listener(|this, event, _, cx| this.on_key(true, event, cx)))
            .child(boxed(
                "search-field",
                &self.field,
                words,
                field::Kind::Side,
                [Some(glass), clear],
                window,
                cx,
            ))
            .into_any_element()
    }

    fn label(&self, text: &'static str, cx: &Context<Self>) -> gpui::Div {
        div()
            .flex_none()
            .px(px(10.))
            .pt(px(tokens::SPACE_2))
            .pb(px(2.))
            .text_size(px(tokens::TEXT_XS))
            .line_height(px(17.))
            .text_color(cx.theme().colors().ink_3)
            .child(text)
    }

    fn under_way(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let home = self.home.read(cx);
        let (l, all) = (home.language(), home.shown.under_way.clone());
        if all.is_empty() {
            return None;
        }
        let rows: Vec<_> = all
            .iter()
            .map(|one| self.going(one, l, window, cx))
            .collect();
        let list = div()
            .id("under-way")
            .role(Role::List)
            .aria_label(l.pick("Under way", "En cours"))
            .max_h(px(MOST_UNDER_WAY))
            .overflow_y_scroll()
            .children(rows);
        Some(
            div()
                .flex()
                .flex_col()
                .flex_none()
                .child(self.label(l.pick("Under way", "En cours"), cx))
                .child(ScrollArea::element("under-way-area", list))
                .into_any_element(),
        )
    }

    /// One of what is under way: it opens, and ends.
    fn going(
        &self,
        one: &UnderWay,
        l: Language,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors();
        let id = one.id;
        let (icon, meta) = (icon_of(one, cx), meta_of(one, l));
        let (hovered, on_hover) = motion::hover(("going-hover", id as usize), window, cx);
        let end_keys = focus::handle(&("end", id as usize).into(), true, window, cx);
        // What ends it takes the place of how far it is.
        let ends = if focus::shows(&end_keys, window) {
            1.
        } else {
            hovered
        };
        let on = self.on == Page::UnderWay(id);
        let row_id = ("going", id as usize).into();
        let opens =
            cx.listener(move |_, _: &(), _, cx| cx.emit(SideEvent::Goes(Page::UnderWay(id), None)));
        let opens =
            std::rc::Rc::new(move |window: &mut Window, cx: &mut gpui::App| opens(&(), window, cx));
        let read = opens.clone();
        let row = focus::pressable(
            div()
                .id(("going", id as usize))
                .role(Role::Button)
                .aria_label(format!("{} {meta}", one.name).trim().to_string()),
            &row_id,
            tokens::RADIUS_CONTROL,
            window,
            cx,
        );
        let row = focus::read(row, move |window, cx| read(window, cx))
            .flex()
            .items_center()
            .gap(px(tokens::SPACE_2))
            .h(px(ROW))
            .px(px(10.))
            .rounded(px(tokens::RADIUS_CONTROL))
            .bg(if on {
                colors.hover_2
            } else {
                faded(colors.hover, hovered)
            })
            .text_color(colors.ink)
            .cursor_pointer()
            .on_click(move |_, window, cx| opens(window, cx))
            .child(icon)
            .child(div().flex_1().min_w_0().truncate().child(one.name.clone()))
            .child(
                div()
                    .flex_none()
                    .text_size(px(tokens::TEXT_XS))
                    .text_color(if matches!(one.stands, Stands::Failed) {
                        colors.red
                    } else {
                        colors.ink_3
                    })
                    .opacity(1. - ends)
                    .child(meta),
            );
        let end = end_button(("end", id as usize), one, l).map(|end| {
            div()
                .absolute()
                .right(px(tokens::SPACE_1))
                .top(px(tokens::SPACE_1))
                .opacity(ends)
                .child(end.keys(&end_keys).size(ButtonSize::Xs).on_click(
                    cx.listener(move |this, _, _, cx| this.home.read(cx).tell(Command::End(id))),
                ))
        });
        div()
            .id(("going-row", id as usize))
            .role(Role::ListItem)
            .relative()
            .on_hover(on_hover)
            .child(row)
            .children(end)
            .into_any_element()
    }

    fn earlier(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let l = self.home.read(cx).language();
        let colors = cx.theme().colors();
        let rows = self.shown();
        let written = self
            .found
            .is_some()
            .then(|| self.field.read(cx).text().to_string());
        let name = match &written {
            Some(words) if is_question(words) => {
                l.pick("Enter asks about it", "Entrée pose la question")
            }
            Some(_) => l.pick("Found", "Trouvé"),
            None => l.pick("Earlier", "Plus tôt"),
        };
        let named = !rows.is_empty() || self.found.is_some();
        let list = if rows.is_empty() {
            let words = match (&written, &self.rows) {
                // Not before it was read.
                (_, None) => "",
                (Some(_), _) => l.pick(
                    "Nothing was said about it. Enter asks.",
                    "Rien n'a été dit là-dessus. Entrée pour le demander.",
                ),
                // The page beside it says so.
                (None, _) => "",
            };
            div()
                .flex_1()
                .px(px(10.))
                .py(px(tokens::SPACE_1))
                .line_height(px(18.))
                .text_color(colors.ink_2)
                .child(words)
                .into_any_element()
        } else {
            let high = if rows.iter().any(|row| row.line.is_some()) {
                TWO_LINES
            } else {
                ROW
            };
            let (count, ringed) = (rows.len(), focus::shows(&self.keys, window));
            let list = uniform_list(
                "before",
                count,
                cx.processor(move |this, range: std::ops::Range<usize>, window, cx| {
                    let rows = this.shown();
                    let chosen = this.chosen(&rows);
                    range
                        .filter_map(|at| rows.get(at).map(|row| (at, row)))
                        .map(|(at, row)| {
                            this.row(at, row, (high, count, chosen, ringed), window, cx)
                        })
                        .collect::<Vec<_>>()
                }),
            )
            .size_full();
            div()
                .id("before-list")
                .role(Role::ListBox)
                .aria_label(name)
                .track_focus(&self.keys)
                .on_key_down(cx.listener(|this, event, _, cx| this.on_key(false, event, cx)))
                .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                .flex_1()
                .min_h_0()
                // To the edge of the side, where the bar is.
                .mr(px(-tokens::SPACE_2))
                .child(
                    ScrollArea::list("before-area", list)
                        .tracking_list(&self.scroll)
                        .fill(),
                )
                .into_any_element()
        };
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .when(named, |earlier| earlier.child(self.label(name, cx)))
            .child(list)
            .into_any_element()
    }

    fn row(
        &self,
        at: usize,
        row: &Row,
        (high, count, chosen, ringed): (f32, usize, Option<usize>, bool),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors();
        let icon = match row.of {
            Of::Meeting => IconName::NotePencil,
            Of::Conversation => IconName::ChatCircle,
        };
        let on = chosen == Some(at);
        // The keys begin where one is.
        let keyed = self.at == Some(at) || self.at.is_none() && ringed && chosen.unwrap_or(0) == at;
        let (hovered, on_hover) =
            motion::hover(SharedString::from(format!("row-{}", row.id)), window, cx);
        let fill = if on || keyed {
            colors.hover_2
        } else {
            faded(colors.hover, hovered)
        };
        let words = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .child(div().truncate().child(row.title.clone()))
            .children(row.line.clone().map(|line| {
                div()
                    .truncate()
                    .text_size(px(tokens::TEXT_XS))
                    .line_height(px(16.))
                    .text_color(colors.ink_2)
                    .child(line)
            }));
        div()
            .id(SharedString::from(row.id.clone()))
            .role(Role::ListBoxOption)
            .aria_label(format!("{}, {}", row.title, row.day))
            .when_some(row.line.clone(), |one, line| one.aria_description(line))
            .aria_selected(on)
            .aria_position_in_set(at + 1)
            .aria_size_of_set(count)
            .when(keyed, |one| one.aria_active_descendant())
            .h(px(high))
            .w_full()
            // The list goes on under the bar.
            .pr(px(tokens::SPACE_2))
            .child(
                div()
                    .relative()
                    .flex()
                    .items_center()
                    .gap(px(tokens::SPACE_2))
                    .size_full()
                    .px(px(10.))
                    .rounded(px(tokens::RADIUS_CONTROL))
                    .bg(fill)
                    .line_height(px(18.))
                    .child(leads(icon, cx))
                    .child(words)
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(tokens::TEXT_XS))
                            .text_color(colors.ink_3)
                            .child(row.day.clone()),
                    )
                    .when(ringed && keyed, |one| {
                        one.child(focus::inset_ring(tokens::RADIUS_CONTROL, colors.accent))
                    }),
            )
            .cursor_pointer()
            .on_hover(on_hover)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.at = None;
                this.opens(at, cx);
            }))
            .into_any_element()
    }

    /// The version that is ready, and what has it take the place of this one.
    fn update(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let home = self.home.read(cx);
        let Status::Ready(version) = home.update else { return None };
        let l = home.language();
        let home = self.home.clone();
        let restart = Button::new("restart-to-update")
            .label(l.pick("Restart", "Redémarrer"))
            .size(ButtonSize::Sm)
            .on_click(move |_, _, cx| home.update(cx, Home::updates_now));
        let row = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(tokens::SPACE_2))
            .mt(px(tokens::SPACE_1))
            .h(px(40.))
            .pl(px(10.))
            .child(leads(IconName::ArrowUp, cx))
            .child(div().flex_1().min_w_0().truncate().child(format!("Version {version}")))
            .child(restart);
        Some(row.into_any_element())
    }

    fn settings(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let l = self.home.read(cx).language();
        let colors = cx.theme().colors();
        let on = self.on == Page::Settings;
        let (hovered, on_hover) = motion::hover("settings-hover", window, cx);
        let name = l.pick("Settings", "Réglages");
        let row = focus::pressable(
            div()
                .id("to-settings")
                .role(Role::Button)
                .aria_label(name)
                .aria_selected(on),
            &"to-settings".into(),
            tokens::RADIUS_CONTROL,
            window,
            cx,
        );
        let this = cx.entity().downgrade();
        focus::read(row, move |_, cx| {
            let _ = this.update(cx, |_, cx| cx.emit(SideEvent::Goes(Page::Settings, None)));
        })
        .flex()
        .flex_none()
        .items_center()
        .gap(px(tokens::SPACE_2))
        .mt(px(tokens::SPACE_1))
        .h(px(ROW))
        .px(px(10.))
        .rounded(px(tokens::RADIUS_CONTROL))
        .bg(if on {
            colors.hover_2
        } else {
            faded(colors.hover, hovered)
        })
        .text_color(colors.ink)
        .cursor_pointer()
        .on_hover(on_hover)
        .on_click(cx.listener(|_, _, _, cx| cx.emit(SideEvent::Goes(Page::Settings, None))))
        .child(leads(IconName::GearSix, cx))
        .child(name)
        .into_any_element()
    }
}

impl Render for Side {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let takes_notes = self
            .home
            .read(cx)
            .shown
            .under_way
            .iter()
            .any(|one| matches!(one.what, What::Notes { .. }));
        self.counts = takes_notes.then(|| again(cx));
        let colors = cx.theme().colors();
        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(WIDE))
            .h_full()
            .p(px(10.))
            .border_r_1()
            .border_color(colors.line)
            .bg(colors.inset)
            .text_size(px(tokens::TEXT_SM))
            .text_color(colors.ink)
            .child(self.search(window, cx))
            .children(self.under_way(window, cx))
            .child(self.earlier(window, cx))
            .children(self.update(cx))
            .child(self.settings(window, cx))
    }
}

/// Has what is shown drawn again in a second.
pub fn again<T: 'static>(cx: &mut Context<T>) -> Task<()> {
    cx.spawn(async move |this, cx| {
        cx.background_executor().timer(Duration::from_secs(1)).await;
        let _ = this.update(cx, |_, cx| cx.notify());
    })
}

/// The one going on among those before it, the newest first, each once.
fn last_ones<'a>(goes_on: Option<&'a Entry>, earlier: &'a [Entry]) -> Vec<&'a Entry> {
    let others = earlier
        .iter()
        .filter(|entry| goes_on.is_none_or(|on| on.id != entry.id));
    let mut last: Vec<_> = goes_on.into_iter().chain(others).collect();
    last.sort_by_key(|entry| std::cmp::Reverse(entry.last));
    last
}

/// What leads a row, in the middle of its room.
fn leads(icon: IconName, cx: &gpui::App) -> AnyElement {
    div()
        .flex()
        .flex_none()
        .justify_center()
        .w(px(16.))
        .child(
            Icon::new(icon)
                .size(px(15.))
                .color(cx.theme().colors().ink_2),
        )
        .into_any_element()
}

/// What one of what is under way begins with. Notes have the red of what
/// records.
pub fn icon_of(one: &UnderWay, cx: &gpui::App) -> AnyElement {
    let icon = match one.what {
        What::Behind { .. } => IconName::AppWindow,
        What::Watch => IconName::Eye,
        What::Reminder { .. } => IconName::Clock,
        What::Lesson => IconName::CursorClick,
        What::Notes { .. } => {
            let dot = div()
                .size(px(8.))
                .rounded_full()
                .bg(cx.theme().colors().red);
            return div()
                .flex()
                .flex_none()
                .justify_center()
                .w(px(16.))
                .child(dot)
                .into_any_element();
        }
    };
    leads(icon, cx)
}

/// How far it is, or where it stands, in a word or two.
pub fn meta_of(one: &UnderWay, l: Language) -> String {
    match (one.stands, one.far, &one.what) {
        (Stands::Asks, ..) => l.pick("Waits for you", "Vous attend").into(),
        (Stands::GivesWay, ..) => l.pick("Paused", "En pause").into(),
        (Stands::Ends, ..) => String::new(),
        (Stands::Done, ..) => l.pick("Done", "Fini").into(),
        (Stands::Failed, ..) => l.pick("Failed", "Échec").into(),
        (Stands::Goes, Some((at, of)), _) => {
            l.pick(format!("{at} of {of}"), format!("{at} sur {of}"))
        }
        (Stands::Goes, None, What::Reminder { at }) => when::hour(*at),
        (Stands::Goes, None, What::Notes { since }) => when::counted(*since, SystemTime::now()),
        (Stands::Goes, None, _) => String::new(),
    }
}

/// What ends it: work stops, what is waited for is forgotten. Notes that are
/// being written have nothing left to end.
pub fn end_button(id: impl Into<gpui::ElementId>, one: &UnderWay, l: Language) -> Option<Button> {
    if one.stands == Stands::Ends {
        return None;
    }
    let waits = matches!(one.what, What::Watch | What::Reminder { .. });
    let over = matches!(one.stands, Stands::Done | Stands::Failed);
    let (icon, name) = match (over, waits) {
        (true, _) => (IconName::X, l.pick("Put away", "Ranger")),
        (_, true) => (IconName::X, l.pick("Forget", "Oublier")),
        _ => (IconName::StopFill, l.pick("Stop", "Arrêter")),
    };
    let button = Button::new(id)
        .icon(icon)
        .variant(ButtonVariant::Ghost)
        .muted()
        .tooltip(name, None::<SharedString>);
    Some(button)
}

/// `line` from a little before the first of `words` that is in it: there is
/// room for few of them, and that one is what is looked for.
fn near(line: &str, words: &str) -> String {
    /// How many letters may come before it.
    const BEFORE: usize = 16;
    let low = line.to_lowercase();
    let at = words
        .to_lowercase()
        .split_whitespace()
        .filter_map(|word| low.find(word))
        .min();
    // Where a letter in capitals is longer than its small one, the two differ.
    let Some(at) = at.filter(|at| low.len() == line.len() && line.is_char_boundary(*at)) else {
        return line.into();
    };
    let begins = line[..at]
        .char_indices()
        .rev()
        .take(BEFORE)
        .filter(|(_, letter)| letter.is_whitespace())
        .last()
        .map_or(at, |(at, _)| at + 1);
    if line[..at].chars().count() <= BEFORE {
        return line.into();
    }
    format!("…{}", &line[begins..])
}

/// Whether `words` ask something, rather than name what is looked for.
pub fn is_question(words: &str) -> bool {
    const BEGIN: [&str; 38] = [
        "who",
        "what",
        "what's",
        "when",
        "where",
        "why",
        "how",
        "which",
        "did",
        "does",
        "do",
        "is",
        "are",
        "was",
        "were",
        "can",
        "could",
        "should",
        "qui",
        "que",
        "qu'est-ce",
        "quoi",
        "quand",
        "où",
        "pourquoi",
        "comment",
        "combien",
        "quel",
        "quelle",
        "quels",
        "quelles",
        "est-ce",
        "ai-je",
        "avons-nous",
        "a-t-on",
        "a-t-il",
        "a-t-elle",
        "dis-moi",
    ];
    let words = words.trim();
    if words.ends_with('?') {
        return words.len() > 1;
    }
    let lowered = words.to_lowercase().replace('’', "'");
    let mut each = lowered.split_whitespace();
    // "What" alone may be the beginning of a name.
    each.next().is_some_and(|first| BEGIN.contains(&first)) && each.count() >= 2
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_is_told_from_what_is_looked_for() {
        for words in [
            "What did I promise Lina?",
            "who does the poster",
            "Qu’est-ce que j’ai promis à Lina",
            "où en est le budget",
            "the budget?",
            "Combien coûtent les chaises ?",
        ] {
            assert!(is_question(words), "{words}");
        }
        for words in [
            "invoices",
            "what",
            "Who's who",
            "la maison d'août",
            "?",
            "",
            "whatever we said",
            "Quelle maison",
        ] {
            assert!(!is_question(words), "{words}");
        }
    }

    #[test]
    fn the_one_going_on_is_once_among_the_last_ones_the_newest_first() {
        let entry = |id: &str, last: u64| Entry {
            id: id.into(),
            of: Of::Conversation,
            title: id.into(),
            began: SystemTime::UNIX_EPOCH,
            last: SystemTime::UNIX_EPOCH + Duration::from_secs(last),
        };
        let ids = |goes_on: Option<&Entry>, earlier: &[Entry]| -> Vec<String> {
            last_ones(goes_on, earlier)
                .iter()
                .map(|entry| entry.id.clone())
                .collect()
        };
        let earlier = [entry("b", 20), entry("a", 10)];
        assert_eq!(ids(Some(&entry("c", 30)), &earlier), ["c", "b", "a"]);
        // It went on with an earlier one, which isn't there twice.
        assert_eq!(ids(Some(&entry("a", 40)), &earlier), ["a", "b"]);
        // Notes were made while it went on.
        assert_eq!(ids(Some(&entry("c", 15)), &earlier), ["b", "c", "a"]);
        assert_eq!(ids(None, &earlier), ["b", "a"]);
        assert!(ids(None, &[]).is_empty());
    }

    #[test]
    fn the_words_looked_for_are_at_the_start_of_the_line() {
        let line = "…I'll wait for Friday before I order the chairs, all sixty.";
        assert_eq!(near(line, "Chairs"), "…I order the chairs, all sixty.");
        assert_eq!(
            near(line, "sixty chairs"),
            "…I order the chairs, all sixty."
        );
        assert_eq!(
            near("The chairs are rented.", "chairs"),
            "The chairs are rented."
        );
        assert_eq!(
            near("L'après-midi de l'été prochain", "prochain"),
            "…de l'été prochain"
        );
        // Found another way: with an accent, or by its beginning.
        assert_eq!(near(line, "chaïrs"), line);
    }

    #[test]
    fn what_is_under_way_says_how_far_it_is() {
        let one = |what, far, stands| UnderWay {
            id: 1,
            what,
            name: String::new(),
            now: String::new(),
            far,
            stands,
        };
        let behind = || What::Behind {
            window: "A form".into(),
        };
        let said = |one: UnderWay| {
            (
                meta_of(&one, Language::English),
                meta_of(&one, Language::French),
            )
        };
        assert_eq!(
            said(one(behind(), Some((4, 6)), Stands::Goes)),
            ("4 of 6".into(), "4 sur 6".into())
        );
        assert_eq!(
            said(one(What::Watch, None, Stands::Goes)),
            (String::new(), String::new())
        );
        assert_eq!(
            said(one(behind(), Some((4, 6)), Stands::Asks)).0,
            "Waits for you"
        );
        assert_eq!(said(one(behind(), None, Stands::Failed)).1, "Échec");
        // Notes that are being written have nothing left to end.
        let notes = What::Notes {
            since: SystemTime::now(),
        };
        let written = one(notes, None, Stands::Ends);
        assert!(end_button("end", &written, Language::English).is_none());
        assert_eq!(said(written).0, "");
    }

    #[test]
    fn one_without_a_name_still_says_what_it_is() {
        let entry = Entry {
            id: "20261223-114600".into(),
            of: Of::Meeting,
            title: " ".into(),
            began: SystemTime::now(),
            last: SystemTime::now(),
        };
        let row = Row::new(
            &entry,
            Some("two\nlines".into()),
            &Zoned::now(),
            Language::English,
        );
        assert_eq!((row.title.as_ref(), row.day.as_ref()), ("Notes", "Today"));
        assert_eq!(row.line.as_deref(), Some("two lines"));
    }
}
