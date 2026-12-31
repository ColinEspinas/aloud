//! The page of one of before: the notes of a meeting, or a conversation.

mod naming;

use super::{
    field::{self, boxed},
    markdown::{self, Block, Rich, Set},
    side::titled,
    when,
};
use crate::{home::Home, preferences::companion::Companion};
use conversation::{
    Command,
    library::{Library, Of, Said, Who, Whole},
    notes::By,
    under_way::Notes,
};
use fndn::{
    ActiveTheme as _, AlertDialog, Button, ButtonSize, ButtonVariant, EmptyState, EmptyStateSize,
    IconName, ScrollArea, SegmentedControl, TextField, focus, tokens,
};
use gpui::{
    AnyElement, App, AppContext as _, ClipboardItem, Context, Entity, EventEmitter, FocusHandle,
    Focusable as _, FontWeight, InteractiveElement as _, IntoElement, KeyDownEvent, ListAlignment,
    ListOffset, ListState, MouseButton, ParentElement as _, Render, Role, ScrollHandle,
    SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, Task, Window, div,
    list, point, prelude::FluentBuilder as _, px,
};
use jiff::Zoned;
use speech::Language;
use std::{
    fs, io,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
    time::Duration,
};

/// The room at the sides of a page.
const SIDES: f32 = 28.;
/// The text of the notes, and of what was said.
const NOTES: Set = Set {
    size: 13.5,
    line: 21.,
};
const SAID: Set = Set {
    size: 13.,
    line: 19.,
};
/// The widest a line of text is: past it, its next one is hard to find.
const WIDEST: f32 = 760.;
/// How long a button says that it did what it does.
const SAYS: Duration = Duration::from_millis(1500);
/// How far an arrow scrolls.
const STEP: f32 = 48.;
/// The room for who said it: "You" and "Others" fit, and a name that is
/// longer has more, up to a point.
const NAMED: (f32, f32) = (48., 120.);

/// What someone said, ready to be drawn.
struct Line {
    at: SharedString,
    who: SharedString,
    is_user: bool,
    /// Nobody said yet that it is them.
    maybe: bool,
    /// Who it is, when that can be changed, and whether this is the first they
    /// said.
    by: Option<By>,
    first: bool,
    /// As it is told to a screen reader.
    told: SharedString,
    words: Vec<Block>,
}

/// One of before, read.
struct Here {
    whole: Whole,
    notes: Vec<Block>,
    said: Vec<Line>,
}

enum Read {
    /// It is being read: nothing is said of so little a wait.
    Waits,
    Gone,
    Here(Arc<Here>),
}

pub enum EntryEvent {
    /// Its title is another.
    Named(String),
    Deleted,
}

/// The conversation about some notes, once the user asked something of them.
#[derive(Default)]
enum Talks {
    #[default]
    Nowhere,
    /// It takes the place of that one, and nothing was said in it yet.
    Begins(Option<String>),
    In(String),
}

impl Talks {
    /// The conversation going on is `now`.
    fn follows(&mut self, now: Option<&str>) {
        if let (Self::Begins(before), Some(now)) = (&self, now)
            && before.as_deref() != Some(now)
        {
            *self = Self::In(now.into());
        }
    }

    fn goes_on(&self, now: Option<&str>) -> bool {
        match self {
            Self::Nowhere => false,
            Self::Begins(_) => true,
            Self::In(it) => now == Some(it.as_str()),
        }
    }
}

pub struct Before {
    home: Entity<Home>,
    library: Library,
    pub id: String,
    read: Read,
    /// What was said, rather than the notes.
    said: bool,
    /// The line that was looked for, until it is shown.
    wanted: Option<String>,
    rows: ListState,
    /// How many times names were changed in what is kept, when it was read.
    renamed: u64,
    scroll: ScrollHandle,
    keys: FocusHandle,
    naming: Option<naming::Naming>,
    /// The title, while it is changed, and what ends that.
    title: Option<(Entity<TextField>, Subscription)>,
    asks: Entity<TextField>,
    talks: Talks,
    companion: Entity<Companion>,
    deleting: bool,
    /// What was just done with it says so.
    copied: Option<Task<()>>,
    problem: Option<SharedString>,
    reading: Option<Task<()>>,
}

impl EventEmitter<EntryEvent> for Before {}

impl Before {
    pub fn new(
        home: Entity<Home>,
        library: Library,
        id: String,
        wanted: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let asks = cx.new(|cx| TextField::new(window, cx));
        cx.observe(&asks, |_, _, cx| cx.notify()).detach();
        // The one going on becomes longer.
        cx.observe(&home, |this, home, cx| {
            let shown = &home.read(cx).shown;
            this.talks
                .follows(shown.goes_on.as_ref().map(|entry| entry.id.as_str()));
            let renamed = std::mem::replace(&mut this.renamed, shown.renamed) != shown.renamed;
            let all = shown.goes_on.iter().chain(&shown.earlier);
            let last = all
                .filter(|entry| entry.id == this.id)
                .map(|entry| entry.last)
                .max();
            if let Read::Here(here) = &this.read
                && (renamed || last.is_some_and(|last| here.whole.entry.last < last))
            {
                this.reads(cx);
            }
            cx.notify();
        })
        .detach();
        let companion = cx.new(|cx| Companion::new(home.clone(), 26., cx));
        let renamed = home.read(cx).shown.renamed;
        let mut before = Self {
            home,
            library,
            id,
            read: Read::Waits,
            said: false,
            wanted,
            rows: ListState::new(0, ListAlignment::Top, px(400.)),
            renamed,
            scroll: ScrollHandle::new(),
            keys: cx.focus_handle().tab_stop(true),
            naming: None,
            title: None,
            asks,
            talks: Talks::default(),
            companion,
            deleting: false,
            copied: None,
            problem: None,
            reading: None,
        };
        before.reads(cx);
        before
    }

    /// Shows what was looked for in it.
    pub fn wants(&mut self, line: Option<String>, cx: &mut Context<Self>) {
        self.wanted = line;
        self.shows_wanted();
        cx.notify();
    }

    /// Its title is being changed.
    #[cfg(feature = "pictures")]
    pub fn is_renaming(&self) -> bool {
        self.title.is_some()
    }

    /// Asks for what was said, rather than the notes.
    #[cfg(feature = "pictures")]
    pub fn still(&mut self, said: bool, deleting: bool, cx: &mut Context<Self>) {
        (self.said, self.deleting) = (said, deleting);
        cx.notify();
    }

    fn reads(&mut self, cx: &mut Context<Self>) {
        let (library, id, l) = (
            self.library.clone(),
            self.id.clone(),
            self.home.read(cx).language(),
        );
        self.reading = Some(cx.spawn(async move |this, cx| {
            let read = cx
                .background_executor()
                .spawn(async move { library.read(&id).map(|whole| Arc::new(Here::new(whole, l))) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.is_read(read);
                cx.notify();
            });
        }));
    }

    fn is_read(&mut self, read: Option<Arc<Here>>) {
        let Some(here) = read else {
            self.read = Read::Gone;
            return;
        };
        // Its lines are cut elsewhere once names have more room.
        if let Read::Here(was) = &self.read
            && named(&was.said) != named(&here.said)
        {
            self.rows.remeasure();
        }
        let count = here.said.len();
        // What is added to it doesn't move what is read.
        match self.rows.item_count() {
            before if before > 0 && before <= count => {
                self.rows.splice(before - 1..before, count - before + 1)
            }
            _ => self.rows.reset(count),
        }
        self.read = Read::Here(here);
        self.shows_wanted();
    }

    fn shows_wanted(&mut self) {
        let Read::Here(here) = &self.read else {
            return;
        };
        let Some(wanted) = self.wanted.take() else {
            return;
        };
        if let Some(at) = here.finds(&wanted) {
            self.said = true;
            self.rows.scroll_to(ListOffset {
                item_ix: at.saturating_sub(1),
                offset_in_item: px(0.),
            });
        }
    }

    /// Says for a moment that it is copied.
    fn copies(&mut self, cx: &mut Context<Self>) {
        let Read::Here(here) = &self.read else {
            return;
        };
        let text = if self.shows_notes() {
            markdown::plain(&here.whole.notes)
        } else {
            here.told()
        };
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.copied = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAYS).await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                this.copied = None;
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn saves(&mut self, cx: &mut Context<Self>) {
        let Read::Here(here) = &self.read else {
            return;
        };
        let l = self.home.read(cx).language();
        let text = here.whole_text(l);
        let name = format!("{}.md", file_name(&titled(&here.whole.entry, l)));
        let folder = dirs::document_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_default();
        let chosen = cx.prompt_for_new_path(&folder, Some(&name));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = chosen.await else {
                return;
            };
            let written = cx
                .background_executor()
                .spawn(async move { fs::write(path, text) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.problem = written.err().map(|error| {
                    log::warn!("window: it couldn't be saved: {error}");
                    l.pick(
                        "It couldn't be saved there.",
                        "L'enregistrement a échoué à cet endroit.",
                    )
                    .into()
                });
                cx.notify();
            });
        })
        .detach();
    }

    fn deletes(&mut self, cx: &mut Context<Self>) {
        self.deleting = false;
        // It may be the one going on: the engine deletes it, and what the
        // agent keeps of it.
        self.home.read(cx).tell(Command::Delete(self.id.clone()));
        cx.emit(EntryEvent::Deleted);
        cx.notify();
    }

    fn renames(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Read::Here(here) = &self.read else {
            return;
        };
        let (title, l) = (
            here.whole.entry.title.clone(),
            self.home.read(cx).language(),
        );
        let field = cx.new(|cx| {
            let mut field = TextField::new(window, cx).placeholder(l.pick("Title", "Titre"));
            field.set_text(title, cx);
            field.select_all(cx);
            field
        });
        let keys = field.focus_handle(cx);
        window.focus(&keys, cx);
        let left = cx.on_blur(&keys, window, |this, window, cx| {
            this.is_renamed(true, window, cx)
        });
        self.title = Some((field, left));
        cx.notify();
    }

    /// Its title is what was written, or what it was.
    fn is_renamed(&mut self, keeps: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some((field, _)) = self.title.take() else {
            return;
        };
        // The keys go back to the title, when they are still there.
        if field.focus_handle(cx).is_focused(window) {
            window.focus(&self.keys, cx);
        }
        cx.notify();
        let title = field.read(cx).text().trim().to_string();
        let (Read::Here(here), l) = (&self.read, self.home.read(cx).language()) else {
            return;
        };
        if !keeps || title.is_empty() || title == here.whole.entry.title {
            return;
        }
        let renamed = Command::Rename(self.id.clone(), title.clone());
        self.home.read(cx).tell(renamed);
        let mut whole = here.whole.clone();
        whole.entry.title.clone_from(&title);
        self.read = Read::Here(Arc::new(Here::new(whole, l)));
        cx.emit(EntryEvent::Named(title));
    }

    /// The task of a line of the notes is done, or not.
    fn ticks(&mut self, line: usize, done: bool, cx: &mut Context<Self>) {
        let (Read::Here(here), l) = (&self.read, self.home.read(cx).language()) else {
            return;
        };
        let place = self.library.place(&self.id);
        match keeps_tick(&place, &here.whole.notes, line, done) {
            Ok(notes) => {
                let whole = Whole {
                    notes,
                    ..here.whole.clone()
                };
                self.read = Read::Here(Arc::new(Here::new(whole, l)));
            }
            Err(error) => log::warn!("window: a task couldn't be ticked: {error}"),
        }
        cx.notify();
    }

    fn asks(&mut self, cx: &mut Context<Self>) {
        let question = self.asks.read(cx).text().trim().to_string();
        if question.is_empty() {
            return;
        }
        let home = self.home.read(cx);
        let now = home.shown.goes_on.as_ref().map(|entry| entry.id.as_str());
        // Another conversation begins, that knows these notes: what is asked
        // next goes on in it.
        if !self.talks.goes_on(now) {
            self.talks = Talks::Begins(now.map(String::from));
            home.tell(Command::GoOn(self.id.clone()));
        }
        home.tell(Command::Tell(question));
        self.asks.update(cx, |field, cx| field.set_text("", cx));
        cx.notify();
    }

    /// Whether its notes are shown, rather than what was said.
    fn shows_notes(&self) -> bool {
        match &self.read {
            Read::Here(here) => !here.notes.is_empty() && (!self.said || here.said.is_empty()),
            _ => false,
        }
    }

    /// The keys scroll what is read.
    fn on_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        // What is written in the panel goes through here.
        if event.keystroke.modifiers.modified() || self.is_naming() {
            return;
        }
        let notes = self.shows_notes();
        let high = if notes {
            self.scroll.bounds().size.height
        } else {
            self.rows.viewport_bounds().size.height
        };
        let far = match event.keystroke.key.as_str() {
            "down" => px(STEP),
            "up" => px(-STEP),
            "pagedown" | "space" => high - px(STEP),
            "pageup" => px(STEP) - high,
            "home" => px(-1e6),
            "end" => px(1e6),
            _ => return,
        };
        if notes {
            let (offset, most) = (self.scroll.offset(), self.scroll.max_offset().y);
            self.scroll
                .set_offset(point(offset.x, (offset.y - far).clamp(-most, px(0.))));
        } else {
            self.rows.scroll_by(far);
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn head(
        &self,
        here: &Here,
        l: Language,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let entry = &here.whole.entry;
        let colors = cx.theme().colors();
        let title = match &self.title {
            Some((field, _)) => div()
                .id("title-field")
                .relative()
                // A field has no width of its own: it takes the line's.
                .self_stretch()
                .flex()
                .items_center()
                .h(px(28.))
                .mx(px(-6.))
                .px(px(6.))
                .rounded(px(tokens::RADIUS_CHIP))
                .bg(colors.field)
                .text_size(px(tokens::TEXT_XL))
                .font_weight(FontWeight::SEMIBOLD)
                .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                    let keeps = match event.keystroke.key.as_str() {
                        "enter" => true,
                        "escape" => false,
                        _ => return,
                    };
                    this.is_renamed(keeps, window, cx);
                    cx.stop_propagation();
                }))
                .child(div().flex_1().min_w_0().child(field.clone()))
                .into_any_element(),
            None => {
                let this = cx.entity().downgrade();
                let button = div()
                    .id("title")
                    .role(Role::Heading)
                    .aria_label(titled(entry, l))
                    .aria_description(l.pick("Press to change it", "Appuyez pour le changer"));
                let button =
                    focus::pressable(button, &"title".into(), tokens::RADIUS_CHIP, window, cx);
                focus::read(button, move |window, cx| {
                    let _ = this.update(cx, |this, cx| this.renames(window, cx));
                })
                // Its room to be pressed isn't seen before it is.
                .mx(px(-6.))
                .px(px(6.))
                .max_w_full()
                .rounded(px(tokens::RADIUS_CHIP))
                .cursor_text()
                .hover(|title| title.bg(colors.hover))
                .on_click(cx.listener(|this, _, window, cx| this.renames(window, cx)))
                .child(heading(titled(entry, l), "title-words"))
                .into_any_element()
            }
        };
        // The one going on needs no going on with.
        let on = self.home.read(cx).shown.goes_on.as_ref();
        let conversation = entry.of == Of::Conversation && on.is_none_or(|on| on.id != entry.id);
        let both = !here.notes.is_empty() && !here.said.is_empty();
        let this = cx.entity().downgrade();
        let shown = both.then(|| {
            SegmentedControl::new("shown", usize::from(self.said))
                .small()
                .hug()
                .named(l.pick("What is shown", "Ce qui est affiché"))
                .option(l.pick("Notes", "Notes"))
                .option(l.pick("What was said", "Ce qui a été dit"))
                .on_change(move |to, _, cx| {
                    let _ = this.update(cx, |this, cx| {
                        this.said = to == 1;
                        cx.notify();
                    });
                })
        });
        let round = |id: &'static str, icon, name| {
            Button::new(id)
                .icon(icon)
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Sm)
                .muted()
                .tooltip(name, None::<SharedString>)
        };
        let (icon, name) = match self.copied {
            Some(_) => (IconName::Check, l.pick("Copied", "Copié")),
            None => (IconName::CopySimple, l.pick("Copy", "Copier")),
        };
        let now = Zoned::now();
        div()
            .flex()
            // In a small window, what can be done with it goes under it.
            .flex_wrap()
            .items_center()
            .gap(px(tokens::SPACE_3))
            .px(px(SIDES))
            .pt(px(tokens::SPACE_5))
            .pb(px(tokens::SPACE_1))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_start()
                    .flex_1()
                    .min_w(px(220.))
                    .child(title)
                    .child(under(when::lasted(entry.began, entry.last, &now, l), cx)),
            )
            .children(shown)
            .when(conversation, |head| {
                head.child(
                    Button::new("go-on")
                        .label(l.pick("Go on with it", "La reprendre"))
                        .size(ButtonSize::Sm)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.home.read(cx).tell(Command::GoOn(this.id.clone()));
                        })),
                )
            })
            .child(
                div()
                    .flex()
                    .child(
                        round("copy", icon, name)
                            .on_click(cx.listener(|this, _, _, cx| this.copies(cx))),
                    )
                    .child(
                        round(
                            "save",
                            IconName::DownloadSimple,
                            l.pick("Save as a file", "Enregistrer dans un fichier"),
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.saves(cx))),
                    )
                    .child(
                        round("delete", IconName::Trash, l.pick("Delete", "Supprimer")).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.deleting = true;
                                cx.notify();
                            }),
                        ),
                    ),
            )
            .into_any_element()
    }

    /// The region that is read, and that the keys scroll.
    fn region(
        &self,
        name: &'static str,
        content: ScrollArea,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let accent = cx.theme().colors().accent;
        let ringed = focus::shows(&self.keys, window);
        div()
            .id("read")
            .role(Role::Group)
            .aria_label(name)
            .track_focus(&self.keys)
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .on_key_down(cx.listener(|this, event, _, cx| this.on_key(event, cx)))
            .relative()
            .flex_1()
            .min_h_0()
            .mt(px(tokens::SPACE_2))
            .child(content.fill())
            .when(ringed, |region| {
                region.child(
                    div().absolute().inset_0().p(px(2.)).child(
                        div()
                            .relative()
                            .size_full()
                            .child(focus::inset_ring(tokens::RADIUS_CONTROL, accent)),
                    ),
                )
            })
            .into_any_element()
    }

    fn notes(
        &self,
        here: &Here,
        l: Language,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let this = cx.entity().downgrade();
        let ticks: markdown::Ticks = Rc::new(move |line, done, _, cx| {
            let _ = this.update(cx, |this, cx| this.ticks(line, done, cx));
        });
        let wrote = wrote(&here.jotted(), l, cx);
        let page = div().id("notes").size_full().overflow_y_scroll().child(
            div()
                .flex()
                .flex_col()
                .max_w(px(WIDEST + 2. * SIDES))
                .px(px(SIDES))
                .pt(px(tokens::SPACE_1))
                .pb(px(tokens::SPACE_4))
                .text_size(px(NOTES.size))
                .line_height(px(NOTES.line))
                .child(markdown::draw(
                    "notes",
                    &here.notes,
                    NOTES,
                    Some(ticks),
                    window,
                    cx,
                ))
                .children(wrote)
                .child(focus::keep_in_view(&self.scroll)),
        );
        let area = ScrollArea::element("notes-area", page).tracking(&self.scroll);
        self.region(l.pick("Notes", "Notes"), area, window, cx)
    }

    fn lines(
        &self,
        here: &Arc<Here>,
        l: Language,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (here, last) = (here.clone(), here.said.len().saturating_sub(1));
        let (named, meeting) = (named(&here.said), here.whole.entry.of == Of::Meeting);
        let rows = list(
            self.rows.clone(),
            cx.processor(move |this, at: usize, window, cx| match here.said.get(at) {
                Some(line) => {
                    let mut name = who(line, cx);
                    if line.by.is_some() && meeting {
                        name = this.pressed_name(at, line, name, window, cx);
                    }
                    said(at, line, name, named, at == last, window, cx)
                }
                None => div().into_any_element(),
            }),
        )
        .size_full();
        let area = ScrollArea::rows("said-area", rows, &self.rows);
        self.region(
            l.pick("What was said", "Ce qui a été dit"),
            area,
            window,
            cx,
        )
    }

    /// The bar to ask about it.
    fn foot(&self, l: Language, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let words = l.pick(
            "Ask about it, or say it: “write to Lina what she has to do”",
            "Posez une question, ou dites : « écrivez à Lina ce qu'elle a à faire »",
        );
        self.asks
            .update(cx, |field, cx| field.set_placeholder(crate::words::hint(words), cx));
        let send = Button::new("ask")
            .icon(IconName::ArrowUp)
            .variant(ButtonVariant::Primary)
            .size(ButtonSize::Sm)
            .tooltip(l.pick("Send", "Envoyer"), None::<SharedString>)
            .on_click(cx.listener(|this, _, _, cx| this.asks(cx)))
            .into_any_element();
        let orb = self.companion.clone().into_any_element();
        div()
            .id("foot")
            .flex_none()
            .mx(px(SIDES))
            .mt(px(tokens::SPACE_3))
            .mb(px(tokens::SPACE_5))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "enter" && !event.keystroke.modifiers.modified() {
                    this.asks(cx);
                    cx.stop_propagation();
                }
            }))
            .child(boxed(
                "ask-field",
                &self.asks,
                words,
                field::Kind::Foot,
                [Some(orb), Some(send)],
                window,
                cx,
            ))
            .into_any_element()
    }

    fn asks_to_delete(&self, of: Of, l: Language, cx: &mut Context<Self>) -> AlertDialog {
        let (yes, no) = (cx.entity().downgrade(), cx.entity().downgrade());
        AlertDialog::new("delete-it", self.deleting)
            .title(match of {
                Of::Meeting => l.pick("Delete these notes?", "Supprimer ces notes ?"),
                Of::Conversation => l.pick(
                    "Delete this conversation?",
                    "Supprimer cette conversation ?",
                ),
            })
            .description(match of {
                Of::Meeting => l.pick(
                    "The notes and all that was said leave this computer for good.",
                    "Les notes et tout ce qui a été dit quittent cet ordinateur pour de bon.",
                ),
                Of::Conversation => l.pick(
                    "All that was said leaves this computer for good.",
                    "Tout ce qui a été dit quitte cet ordinateur pour de bon.",
                ),
            })
            .action(l.pick("Delete", "Supprimer"))
            .cancel(l.pick("Cancel", "Annuler"))
            .danger()
            .on_action(move |_, cx| {
                let _ = yes.update(cx, |this, cx| this.deletes(cx));
            })
            .on_cancel(move |_, cx| {
                let _ = no.update(cx, |this, cx| {
                    this.deleting = false;
                    cx.notify();
                });
            })
    }
}

impl Render for Before {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = self.home.read(cx).language();
        let page = div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0();
        let here = match &self.read {
            Read::Waits => return page,
            Read::Gone => {
                return page.items_center().justify_center().child(
                    EmptyState::new(l.pick("It isn't here any more", "Ce n'est plus là"))
                        .size(EmptyStateSize::Block),
                );
            }
            Read::Here(here) => here.clone(),
        };
        let red = cx.theme().colors().red;
        let of = here.whole.entry.of;
        let body = if self.shows_notes() {
            self.notes(&here, l, window, cx)
        } else if here.said.is_empty() {
            div()
                .flex()
                .flex_1()
                .items_center()
                .justify_center()
                .child(
                    EmptyState::new(l.pick("Nothing was said", "Rien n'a été dit"))
                        .size(EmptyStateSize::Block),
                )
                .into_any_element()
        } else {
            self.lines(&here, l, window, cx)
        };
        page.child(self.head(&here, l, window, cx))
            .children(self.problem.clone().map(|problem| {
                div()
                    .id("problem")
                    .role(Role::Alert)
                    .aria_label(problem.clone())
                    .px(px(SIDES))
                    .text_size(px(tokens::TEXT_SM))
                    .text_color(red)
                    .child(problem)
            }))
            .child(body)
            .when(of == Of::Meeting, |page| {
                page.child(self.foot(l, window, cx))
            })
            .child(self.asks_to_delete(of, l, cx))
    }
}

/// What was just written down while notes are taken, and what the user did of
/// it.
pub fn written(notes: &Notes, l: Language, window: &mut Window, cx: &mut App) -> AnyElement {
    let colors = cx.theme().colors();
    let deaf = notes.deaf.then(|| {
        let words = l.pick(
            "I hear the call, but no words",
            "J'entends l'appel, mais aucun mot",
        );
        div().mx(px(SIDES)).text_color(colors.red).child(words)
    });
    let wrote = wrote(&notes.wrote.join(" · "), l, cx);
    let lines: Vec<_> = notes
        .said
        .iter()
        .map(|said| {
            Line::new(
                &Said {
                    at: said.at,
                    who: said.by.who(),
                    text: said.text.clone(),
                },
                l,
            )
        })
        .collect();
    let (last, named) = (lines.len().saturating_sub(1), named(&lines));
    let lines: Vec<_> = lines
        .iter()
        .enumerate()
        .map(|(at, line)| {
            let name = who(line, cx);
            said(at, line, name, named, at == last, window, cx)
        })
        .collect();
    div()
        .id("written")
        .role(Role::List)
        .aria_label(l.pick("What was said", "Ce qui a été dit"))
        .mx(px(-SIDES))
        .children(deaf)
        .children(lines)
        .child(div().px(px(SIDES)).children(wrote))
        .into_any_element()
}

/// What the user wrote during it, when they did.
fn wrote(jotted: &str, l: Language, cx: &App) -> Option<AnyElement> {
    if jotted.is_empty() {
        return None;
    }
    let part = div()
        .mt(px(tokens::SPACE_4))
        .child(
            div()
                .text_size(px(tokens::TEXT_SM))
                .font_weight(FontWeight::SEMIBOLD)
                .mb(px(6.))
                .child(l.pick("What you wrote", "Ce que vous avez écrit")),
        )
        .child(
            div()
                .text_color(cx.theme().colors().ink_2)
                .child(jotted.to_string()),
        );
    Some(part.into_any_element())
}

/// The room that the longest name among those of `lines` takes.
fn named(lines: &[Line]) -> f32 {
    let longest = lines.iter().map(|line| line.who.chars().count()).max().unwrap_or(0);
    (longest as f32 * 8.).clamp(NAMED.0, NAMED.1)
}

/// Who said it, as their name is written.
fn who(line: &Line, cx: &App) -> AnyElement {
    let colors = cx.theme().colors();
    let (weight, ink) = match (line.is_user, line.maybe) {
        (true, _) => (FontWeight::MEDIUM, colors.accent),
        (_, true) => (FontWeight::NORMAL, colors.ink_3),
        _ => (FontWeight::MEDIUM, colors.ink_2),
    };
    div().truncate().font_weight(weight).text_color(ink).child(line.who.clone()).into_any_element()
}

/// What someone said, on its line: when, who, and what.
fn said(
    at: usize,
    line: &Line,
    name: AnyElement,
    named: f32,
    last: bool,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let colors = cx.theme().colors();
    div()
        .id(at)
        .role(Role::ListItem)
        .aria_label(line.told.clone())
        .flex()
        .items_start()
        .w_full()
        .max_w(px(WIDEST + 2. * SIDES))
        .px(px(SIDES))
        .pb(px(if last { tokens::SPACE_4 } else { 10. }))
        .text_size(px(SAID.size))
        .line_height(px(SAID.line))
        .child(
            div()
                .flex_none()
                .w(px(38.))
                .text_size(px(tokens::TEXT_XS))
                .text_color(colors.ink_3)
                .child(line.at.clone()),
        )
        .child(
            div()
                .flex_none()
                .w(px(named))
                .pr(px(tokens::SPACE_1))
                .child(name),
        )
        .child(div().flex_1().min_w_0().child(markdown::draw(
            &format!("said-{at}"),
            &line.words,
            SAID,
            None,
            window,
            cx,
        )))
        .into_any_element()
}

impl Here {
    fn new(whole: Whole, l: Language) -> Self {
        let mut said: Vec<Line> = whole.said.iter().map(|said| Line::new(said, l)).collect();
        for at in 0..said.len() {
            said[at].first = !said[..at].iter().any(|line| line.who == said[at].who);
        }
        Self { notes: markdown::read(&whole.notes), said, whole }
    }

    /// Which line has `words`, as they were found: cut at its ends.
    fn finds(&self, words: &str) -> Option<usize> {
        let words = words.trim_matches(['…', ' ']);
        let on_one = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
        let words = on_one(words);
        (!words.is_empty()).then(|| {
            self.whole
                .said
                .iter()
                .position(|said| on_one(&said.text).contains(&words))
        })?
    }

    /// What the user wrote, on one line.
    fn jotted(&self) -> String {
        self.whole
            .jotted
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .collect::<Vec<_>>()
            .join(" · ")
    }

    /// All that was said, for someone to read.
    fn told(&self) -> String {
        let lines = self.whole.said.iter().zip(&self.said);
        lines
            .map(|(said, line)| format!("{}  {}: {}", line.at, line.who, plain(said)))
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// All of it, for a file.
    fn whole_text(&self, l: Language) -> String {
        let entry = &self.whole.entry;
        let mut text = format!(
            "# {}\n\n{}\n",
            titled(entry, l),
            when::dated(entry.began, entry.last, l)
        );
        let mut part = |name: &str, words: &str| {
            if !words.trim().is_empty() {
                let name = if name.is_empty() {
                    String::new()
                } else {
                    format!("## {name}\n\n")
                };
                text.push_str(&format!("\n{name}{}\n", words.trim()));
            }
        };
        part("", &self.whole.notes);
        part(
            l.pick("What you wrote", "Ce que vous avez écrit"),
            &self.whole.jotted,
        );
        // Alone, what was said needs no name.
        let alone = self.whole.notes.trim().is_empty() && self.whole.jotted.trim().is_empty();
        let said = self.whole.said.iter().zip(&self.said);
        let said = said
            .map(|(said, line)| format!("**{}** {}  \n{}", line.who, line.at, said.text.trim()));
        part(
            if alone {
                ""
            } else {
                l.pick("What was said", "Ce qui a été dit")
            },
            &said.collect::<Vec<_>>().join("\n\n"),
        );
        text
    }
}

/// What the agent said has marks; what people say has none.
fn plain(said: &Said) -> String {
    if said.who == Who::Aloud {
        markdown::plain(&said.text)
    } else {
        said.text.clone()
    }
}

impl Line {
    fn new(said: &Said, l: Language) -> Self {
        let (at, who) = (when::hour(said.at), name(&said.who, l));
        let words = match said.who {
            Who::Aloud => markdown::read(&said.text),
            _ => vec![Block::Text(Rich {
                text: said.text.clone(),
                ..Rich::default()
            })],
        };
        Self {
            told: format!("{at}, {who}: {}", plain(said)).into(),
            at: at.into(),
            who: who.into(),
            is_user: said.who == Who::User,
            maybe: matches!(By::of(&said.who), By::Maybe(_)),
            by: matches!(said.who, Who::Other(_)).then(|| By::of(&said.who)),
            first: false,
            words,
        }
    }
}

/// Who said it, in the user's language.
fn name(who: &Who, l: Language) -> String {
    match who {
        Who::Aloud => crate::words::NAME.into(),
        who => By::of(who).shown(l),
    }
}

/// Ticks the task of `line` in the notes kept in `place`, which were `shown`,
/// and gives what they are then. They may have changed since: a task that
/// isn't there any more ticks no other.
fn keeps_tick(place: &Path, shown: &str, line: usize, done: bool) -> io::Result<String> {
    let file = place.join("notes.md");
    let kept = fs::read_to_string(&file)?;
    if kept.lines().nth(line) != shown.lines().nth(line) {
        return Ok(kept);
    }
    let notes = markdown::ticked(&kept, line, done);
    let partial: PathBuf = place.join("notes.partial");
    fs::write(&partial, &notes)?;
    fs::rename(partial, file)?;
    Ok(notes)
}

/// `title` as the name of a file, on any system.
fn file_name(title: &str) -> String {
    let name: String = title
        .chars()
        .map(|letter| {
            if letter.is_control() || "\\/:*?\"<>|".contains(letter) {
                ' '
            } else {
                letter
            }
        })
        .collect();
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    let name: String = name.trim_matches('.').chars().take(80).collect();
    if name.trim().is_empty() {
        crate::words::NAME.into()
    } else {
        name.trim().into()
    }
}

/// The name of a page.
pub fn heading(text: String, id: &'static str) -> AnyElement {
    div()
        .id(id)
        .text_size(px(tokens::TEXT_XL))
        .line_height(px(28.))
        .font_weight(FontWeight::SEMIBOLD)
        .truncate()
        .child(text)
        .into_any_element()
}

/// What is under it.
pub fn under(text: String, cx: &App) -> AnyElement {
    div()
        .mt(px(2.))
        .text_size(px(tokens::TEXT_SM))
        .line_height(px(20.))
        .text_color(cx.theme().colors().ink_2)
        .child(text)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use conversation::library::Entry;
    use std::time::SystemTime;

    fn whole(of: Of, notes: &str, said: &[(Who, &str)]) -> Whole {
        let at = SystemTime::now();
        Whole {
            entry: Entry {
                id: "20261223-114600".into(),
                of,
                title: "The opening".into(),
                began: at,
                last: at,
            },
            said: said
                .iter()
                .map(|(who, text)| Said {
                    at,
                    who: who.clone(),
                    text: (*text).into(),
                })
                .collect(),
            notes: notes.into(),
            jotted: "chairs: rent!\n\nask Tom about the lights\n".into(),
        }
    }

    #[test]
    fn a_ticked_task_is_kept_and_what_changed_since_isnt_lost() {
        let place = std::env::temp_dir().join(format!("aloud-ticks-{}", std::process::id()));
        fs::create_dir_all(&place).expect("it is there");
        let notes = "Hello\n- [ ] One\n- [ ] Two\n";
        fs::write(place.join("notes.md"), notes).expect("it is there");
        let done = keeps_tick(&place, notes, 2, true).expect("it is there");
        assert_eq!(done, "Hello\n- [ ] One\n- [x] Two\n");
        // The agent added a line after them, then one before.
        fs::write(place.join("notes.md"), format!("{done}More\n")).expect("it is there");
        assert_eq!(
            keeps_tick(&place, &done, 1, true).expect("it is there"),
            "Hello\n- [x] One\n- [x] Two\nMore\n"
        );
        fs::write(
            place.join("notes.md"),
            notes.replace("Hello\n", "Hello\n- [ ] Zero\n"),
        )
        .expect("it is there");
        assert_eq!(
            keeps_tick(&place, notes, 1, true).expect("it is there"),
            "Hello\n- [ ] Zero\n- [ ] One\n- [ ] Two\n"
        );
        fs::remove_dir_all(place).expect("it is there");
    }

    #[test]
    fn whoever_spoke_has_their_name_or_a_number_in_the_users_language() {
        let who = [
            Who::User,
            Who::Other("Others".into()),
            Who::Other("Voice 12".into()),
            Who::Other("Lina?".into()),
            Who::Other("Tom".into()),
            Who::Aloud,
        ];
        let said = who.map(|who| (who, "Yes."));
        let of = |l| {
            let here = Here::new(whole(Of::Meeting, "", &said), l);
            let maybe: Vec<bool> = here.said.iter().map(|line| line.maybe).collect();
            assert_eq!(maybe, [false, false, false, true, false, false]);
            assert!(here.said[0].is_user && !here.said[1].is_user);
            assert!((NAMED.0..NAMED.1).contains(&named(&here.said)) && named(&here.said[..2]) == NAMED.0);
            here.said.iter().map(|line| line.who.to_string()).collect::<Vec<_>>()
        };
        assert_eq!(of(Language::English), ["You", "Others", "Voice 12", "Lina?", "Tom", "Aloud"]);
        assert_eq!(of(Language::French), ["Vous", "Autres", "Voix 12", "Lina?", "Tom", "Aloud"]);
    }

    #[test]
    fn what_was_looked_for_is_found_in_what_was_said() {
        let here = Here::new(
            whole(
                Of::Meeting,
                "",
                &[
                    (Who::User, "Hello."),
                    (Who::Other("Lina".into()), "We rent\nthe chairs, all sixty."),
                ],
            ),
            Language::English,
        );
        assert_eq!(here.finds("…rent the chairs, all…"), Some(1));
        assert_eq!(here.finds("the lights"), None);
        assert_eq!(here.finds("…"), None);
    }

    #[test]
    fn all_of_it_goes_in_a_file_and_on_the_clipboard_without_marks() {
        let said = [
            (Who::User, "Who does the *poster*?"),
            (Who::Aloud, "**Nobody** yet."),
        ];
        let here = Here::new(
            whole(Of::Meeting, "## To do\n- [ ] The poster", &said),
            Language::French,
        );
        let text = here.whole_text(Language::French);
        assert!(text.starts_with("# The opening\n\n"));
        let parts = [
            "## To do\n- [ ] The poster",
            "## Ce que vous avez écrit\n\nchairs: rent!",
            "## Ce qui a été dit\n\n**Vous**",
        ];
        let at: Vec<usize> = parts
            .iter()
            .map(|part| text.find(part).expect(part))
            .collect();
        assert!(at.is_sorted());
        let told = here.told();
        assert!(
            told.contains("Vous: Who does the *poster*?") && told.ends_with("Aloud: Nobody yet."),
            "{told}"
        );
        assert_eq!(here.jotted(), "chairs: rent! · ask Tom about the lights");
    }

    #[test]
    fn a_title_is_the_name_of_a_file_on_any_system() {
        assert_eq!(file_name("Budget: May/June?"), "Budget May June");
        assert_eq!(file_name("..."), "Aloud");
        assert_eq!(file_name(&"é".repeat(200)).chars().count(), 80);
    }

    #[test]
    fn what_is_asked_about_notes_goes_on_in_one_conversation() {
        let mut talks = Talks::Nowhere;
        assert!(!talks.goes_on(Some("a")));
        talks = Talks::Begins(Some("a".into()));
        // Nothing was said in it yet, then something was.
        for now in [Some("a"), None, Some("b")] {
            talks.follows(now);
            assert!(talks.goes_on(now));
        }
        talks.follows(Some("c"));
        assert!(!talks.goes_on(Some("c")), "the user went elsewhere");
        assert!(talks.goes_on(Some("b")), "and came back");
    }
}
