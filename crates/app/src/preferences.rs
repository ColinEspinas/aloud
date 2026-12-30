//! The settings, a page of the window: the eleven lines that matter, and the
//! rest folded under them.

pub mod companion;
pub mod dialogs;
pub mod picker;
pub mod row;
mod voices;

use crate::{
    home::Home,
    permissions, pill, updating,
    window::field::{self, boxed},
    words,
};
use companion::Companion;
use conversation::{
    Settings,
    engine::Agent,
    settings::{Asks, Listens, Pace, Place, Reading, Voice},
};
use dialogs::Dialogs;
use fndn::{
    ActiveTheme as _, Alert, AlertTone, Button, ButtonSize, ButtonVariant, Card, Collapsible,
    IconName, ScrollArea, SegmentedControl, Select, Switch, Tag, TextField, TextFieldEvent, focus,
    tokens,
};
use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, FocusHandle, Focusable as _, InteractiveElement as _,
    IntoElement, KeyDownEvent, ParentElement as _, PathPromptOptions, Render, Role, ScrollHandle,
    SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, Task, Window, div,
    prelude::FluentBuilder as _, px,
};
use picker::Picker;
use row::SettingRow;
use screen::key::Key;
use speech::{
    Language,
    audio::{Device, microphones, speakers},
};
use std::time::Duration;

/// The width of what is chosen at the end of a line, and of what is written.
const PICK: f32 = 190.;
const MANNER: f32 = 300.;
const SPEEDS: [f32; 5] = [0.8, 0.9, 1.05, 1.15, 1.2];
/// How long the user may pause.
const PATIENCE: [u64; 3] = [300, 400, 900];
const THEMES: [&str; 3] = ["system", "light", "dark"];
const LISTENS: [Listens; 3] = [Listens::Always, Listens::Named, Listens::Held];
/// The width past which a line is harder to follow from end to end.
const WIDEST: f32 = 780.;

/// Which of `values` is the nearest to `value`: a file of settings may
/// hold any.
fn nearest(values: &[f32], value: f32) -> Option<usize> {
    let far = |at: &usize| (values[*at] - value).abs();
    (0..values.len()).min_by(|a, b| far(a).total_cmp(&far(b)))
}

/// The keys on offer, as the settings keep them, the last of them none: not
/// while only the key has it listen, when nothing would be heard.
fn keys_on_offer(listens: Listens) -> Vec<&'static str> {
    let none = (listens != Listens::Held).then_some("");
    Key::offered()
        .iter()
        .map(|key| key.name())
        .chain(none)
        .collect()
}

fn key_name(key: &str, l: Language) -> &'static str {
    match words::one_key(key, l) {
        "" => l.pick("None", "Aucune"),
        name => name,
    }
}

fn on_a_line(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// How what it remembers is told in a line: the first ones, in the user's
/// words, and how many more there are.
fn remembered(lines: &[String], l: Language) -> String {
    let quoted = |line: &String| l.pick(format!("“{line}”"), format!("« {line} »"));
    let first: Vec<String> = lines.iter().take(2).map(quoted).collect();
    let more = match lines.len().saturating_sub(first.len()) {
        0 => String::new(),
        1 => l.pick(" And one more.", " Et une autre.").into(),
        more => l.pick(format!(" And {more} more."), format!(" Et {more} autres.")),
    };
    if first.is_empty() {
        return l
            .pick(
                "Nothing yet. Say “remember that…”",
                "Rien encore. Dites « retenez que… »",
            )
            .into();
    }
    format!("{}{more}", first.join(" "))
}

/// Settings written with a pause are kept once the user stops.
const KEPT_AFTER: Duration = Duration::from_millis(700);

pub struct Preferences {
    home: Entity<Home>,
    pub picker: Entity<Picker>,
    dialogs: Entity<Dialogs>,
    companion: Entity<Companion>,
    manner: Entity<TextField>,
    /// The name it wakes at.
    name: Entity<TextField>,
    /// What it never looks at, while one more is written, and what ends that.
    adds: Option<(Entity<TextField>, Subscription)>,
    /// What is written is kept once the user stops.
    keeping: Option<Task<()>>,
    microphones: Vec<Device>,
    speakers: Vec<Device>,
    scroll: ScrollHandle,
    /// The voices it knows are looked at, instead of the rest.
    at_voices: bool,
    page: FocusHandle,
}

impl Preferences {
    pub fn new(home: Entity<Home>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // It was written on several lines before.
        let kept = on_a_line(&home.read(cx).settings.style);
        let called = home.read(cx).settings.name.clone();
        let mut field = |text: String, cx: &mut Context<Self>| {
            cx.new(|cx| {
                let mut field = TextField::new(window, cx);
                field.set_text(text, cx);
                field.show_start(cx);
                field
            })
        };
        let (manner, name) = (field(kept, cx), field(called, cx));
        for field in [&manner, &name] {
            cx.subscribe(field, |this, _, event, cx| {
                if matches!(event, TextFieldEvent::Changed) {
                    this.keeping = Some(cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(KEPT_AFTER).await;
                        let _ = this.update(cx, |this: &mut Self, cx| this.keeps(cx));
                    }));
                }
            })
            .detach();
        }
        // The window may be closed before that.
        cx.on_release(|this, cx| {
            if this.keeping.is_some() {
                this.keeps(cx);
            }
        })
        .detach();
        cx.observe_in(&home, window, |this, _, window, cx| {
            this.follows(window, cx);
            cx.notify();
        })
        .detach();
        // Asking the system for its devices may wait.
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_executor()
                .spawn(async { (microphones(), speakers()) })
                .await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                (this.microphones, this.speakers) = found;
                cx.notify();
            });
        })
        .detach();
        let dialogs = cx.new(|cx| Dialogs::new(home.clone(), cx));
        cx.observe(&dialogs, |_, _, cx| cx.notify()).detach();
        Self {
            companion: cx.new(|cx| Companion::new(home.clone(), 24., cx)),
            picker: cx.new(|cx| Picker::new(home.clone(), window, cx)),
            dialogs,
            home,
            manner,
            name,
            adds: None,
            keeping: None,
            microphones: Vec::new(),
            speakers: Vec::new(),
            scroll: ScrollHandle::new(),
            at_voices: false,
            page: cx.focus_handle(),
        }
    }

    fn change(&self, cx: &mut Context<Self>, change: impl FnOnce(&mut Settings)) {
        self.home.update(cx, |home, cx| home.change(change, cx));
    }

    /// What is written in its fields may be changed by saying it.
    fn follows(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.keeping.is_some() {
            return;
        }
        let settings = &self.home.read(cx).settings;
        let are = [(self.manner.clone(), on_a_line(&settings.style)), (self.name.clone(), settings.name.clone())];
        for (field, is) in are {
            if field.read(cx).text() != is && !field.focus_handle(cx).is_focused(window) {
                field.update(cx, |field, cx| {
                    field.set_text(is, cx);
                    field.show_start(cx);
                });
            }
        }
    }

    /// Keeps what is written in its fields.
    fn keeps(&mut self, cx: &mut App) {
        self.keeping = None;
        let (manner, name) = (
            self.manner.read(cx).text().to_string(),
            self.name.read(cx).text().trim().to_string(),
        );
        self.home.update(cx, |home, cx| {
            home.change(
                |settings| {
                    // What wasn't touched keeps its lines.
                    if manner != on_a_line(&settings.style) {
                        settings.style = manner;
                    }
                    // It has to be called something.
                    if !name.is_empty() {
                        settings.name = name;
                    }
                },
                cx,
            );
        });
    }

    /// Opens what it remembers, or what the agent is, as the user would.
    #[cfg(feature = "pictures")]
    pub fn still(&mut self, dialog: Option<dialogs::Which>, cx: &mut Context<Self>) {
        self.dialogs
            .update(cx, |dialogs, cx| dialogs.still(dialog, cx));
    }

    /// Opens the voices it knows, as the user would.
    #[cfg(feature = "pictures")]
    pub fn still_at_voices(&mut self, at: bool, cx: &mut Context<Self>) {
        self.at_voices = at;
        cx.notify();
    }

    /// Writes over a line of what it remembers, as the user would.
    #[cfg(feature = "pictures")]
    pub fn writes(&mut self, at: usize, words: &str, cx: &mut Context<Self>) {
        self.dialogs
            .update(cx, |dialogs, cx| dialogs.writes(at, words, cx));
    }

    /// A control that takes one of `options`, whose chosen one is at
    /// `selected`.
    fn select(
        &self,
        id: impl Into<gpui::ElementId>,
        options: impl IntoIterator<Item = SharedString>,
        selected: Option<usize>,
        cx: &mut Context<Self>,
        chosen: impl Fn(&mut Settings, usize) + 'static,
    ) -> Select {
        self.select_of(PICK, id, options, selected, cx, chosen)
    }

    fn select_of(
        &self,
        wide: f32,
        id: impl Into<gpui::ElementId>,
        options: impl IntoIterator<Item = SharedString>,
        selected: Option<usize>,
        cx: &mut Context<Self>,
        chosen: impl Fn(&mut Settings, usize) + 'static,
    ) -> Select {
        let this = cx.entity().downgrade();
        options
            .into_iter()
            .fold(
                Select::new(id, selected.unwrap_or(usize::MAX), px(wide))
                    .small()
                    .subtle(),
                Select::option,
            )
            .on_change(move |at, _, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.change(cx, |settings| chosen(settings, at));
                });
            })
    }

    fn segments(
        &self,
        id: &'static str,
        options: &[&'static str],
        selected: Option<usize>,
        cx: &mut Context<Self>,
        chosen: impl Fn(&mut Settings, usize) + 'static,
    ) -> SegmentedControl {
        debug_assert!(selected.is_some(), "{id} has no choice");
        let this = cx.entity().downgrade();
        options
            .iter()
            .fold(
                SegmentedControl::new(id, selected.unwrap_or_default())
                    .small()
                    .hug(),
                |control, option| control.option(*option),
            )
            .on_change(move |at, _, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.change(cx, |settings| chosen(settings, at));
                });
            })
    }

    fn switch(
        &self,
        id: &'static str,
        on: bool,
        cx: &mut Context<Self>,
        chosen: impl Fn(&mut Settings, bool) + 'static,
    ) -> Switch {
        let this = cx.entity().downgrade();
        Switch::new(id, on).on_change(move |on, _, cx| {
            let _ = this.update(cx, |this, cx| {
                this.change(cx, |settings| chosen(settings, on));
            });
        })
    }

    /// How it talks, and is talked to.
    fn you_and_it(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let home = self.home.read(cx);
        let l = home.language();
        let settings = home.settings.clone();
        let knows = home.shown.knows.clone();
        let answers = self.segments(
            "writes",
            &[
                l.pick("Aloud", "À voix haute"),
                l.pick("In writing", "Par écrit"),
            ],
            Some(usize::from(settings.writes)),
            cx,
            |settings, at| settings.writes = at == 1,
        );
        let named = l.pick(
            format!("When I say “{}”", settings.name),
            format!("Quand je dis « {} »", settings.name),
        );
        let choices = [
            SharedString::from(l.pick("Always", "Toujours")),
            named.into(),
            l.pick("Only while I hold the key", "Quand je tiens la touche")
                .into(),
        ];
        let listens = self.select(
            "listens",
            choices,
            LISTENS
                .iter()
                .position(|listens| *listens == settings.listens),
            cx,
            |settings, at| settings.listens_when(LISTENS[at]),
        );
        // The name is any, and is changed where it is chosen.
        let name = l.pick("Its name", "Son nom");
        self.name
            .update(cx, |field, cx| field.set_placeholder(name, cx));
        let called = (settings.listens == Listens::Named).then(|| {
            div().w(px(96.)).child(boxed(
                "name",
                &self.name,
                name,
                field::Kind::Small,
                [None, None],
                window,
                cx,
            ))
        });
        let listening = l.pick("It listens", "Aloud écoute");
        let keys = keys_on_offer(settings.listens);
        let is = |known: &str| keys.iter().position(|key| *key == known);
        let key = self.select(
            "key",
            keys.iter()
                .map(|key| SharedString::from(key_name(key, l)))
                .collect::<Vec<_>>(),
            // One this system hasn't is none.
            is(&settings.key).or_else(|| is("")),
            cx,
            move |settings, at| settings.key = keys[at].into(),
        );
        let manner = l.pick("Manner", "Manière");
        self.manner.update(cx, |field, cx| {
            field.set_placeholder(
                l.pick(
                    "Warm and direct, short answers",
                    "Chaleureux et direct, réponses courtes",
                ),
                cx,
            );
        });
        let rows = vec![
            SettingRow::named(l.pick("It answers", "Aloud répond"), answers),
            SettingRow::new(
                listening,
                if voices::is_alone(&knows, &settings) {
                    l.pick(
                        "To you. In a call, it goes quiet by itself.",
                        "Vous seul. Pendant un appel, Aloud se tait de lui-même.",
                    )
                } else {
                    l.pick("In a call, it goes quiet by itself.", "Pendant un appel, Aloud se tait de lui-même.")
                },
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(Self::voices_button(l, cx))
                    .children(called)
                    .child(listens.named(listening)),
            ),
            SettingRow::new(
                l.pick("Key", "Touche"),
                l.pick(
                    "Hold it to talk, press it once for quiet. You can do without.",
                    "Tenez-la pour parler, appuyez une fois pour le silence. Vous pouvez vous en passer.",
                ),
                key,
            ),
            SettingRow::named(
                manner,
                div().w(px(MANNER)).max_w_full().child(boxed(
                    "manner",
                    &self.manner,
                    manner,
                    field::Kind::Small,
                    [None, None],
                    window,
                    cx,
                )),
            ),
        ];
        rows_of(
            Card::new()
                .title(l.pick("You and it", "Vous et Aloud"))
                .child(self.picker.clone()),
            rows,
        )
    }

    /// What it may do, see and keep in mind.
    fn what_it_may_do(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let home = self.home.read(cx);
        let l = home.language();
        let (settings, lines) = (home.settings.clone(), home.shown.remembers.clone());
        let (agent, problem) = self.agent(cx);
        let asks = self.segments(
            "asks",
            &[
                l.pick("Important", "Important"),
                l.pick("Always", "Toujours"),
                l.pick("Never", "Jamais"),
            ],
            Some(settings.asks as usize),
            cx,
            |settings, at| settings.asks = [Asks::Risky, Asks::Always, Asks::Never][at],
        );
        let warning = (settings.asks == Asks::Never).then(|| {
            l.pick(
                "It can send, buy and delete without your yes.",
                "Il peut envoyer, acheter et supprimer sans votre accord.",
            )
        });
        let open = |which| {
            let dialogs = self.dialogs.downgrade();
            move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut App| {
                let _ = dialogs.update(cx, |dialogs, cx| dialogs.opens(which, cx));
            }
        };
        let rows = vec![
            SettingRow::new(
                "Agent",
                agent,
                small("change-agent", l.pick("Change", "Changer"))
                    .on_click(open(dialogs::Which::Agent)),
            )
            .problem(problem),
            SettingRow::named(l.pick("It asks first", "Aloud demande avant"), asks)
                .problem(warning),
            SettingRow::new(
                l.pick("It never looks at", "Aloud ne regarde jamais"),
                l.pick(
                    "On the screen. The agent can still open files with its own tools.",
                    "À l'écran. L'agent peut encore ouvrir vos fichiers.",
                ),
                self.private(&settings.private, window, cx),
            ),
            SettingRow::new(
                l.pick("It remembers", "Aloud se souvient"),
                remembered(&lines, l),
                small("see", l.pick("See", "Voir")).on_click(open(dialogs::Which::Remembers)),
            ),
        ];
        rows_of(
            Card::new().title(l.pick("What it may do", "Ce qu'Aloud peut faire")),
            rows,
        )
    }

    /// The agent and its model, and what is wrong with it.
    fn agent(&self, cx: &Context<Self>) -> (String, Option<String>) {
        let home = self.home.read(cx);
        let l = home.language();
        let name = home.settings.agent().name();
        let model = home
            .shown
            .options
            .iter()
            .find(|option| option.category.as_deref() == Some("model"));
        let model =
            model.and_then(|model| model.choices.iter().find(|(id, _)| *id == model.current));
        let about = model.map_or_else(|| name.to_string(), |(_, model)| format!("{name}, {model}"));
        (about, agent_problem(&home.shown.agent, l).map(Into::into))
    }

    /// What it never looks at: two that are always there, and the user's own.
    fn private(
        &self,
        private: &[String],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let l = self.home.read(cx).language();
        let tags = private.iter().enumerate().map(|(at, words)| {
            let name = l.pick(format!("Remove {words}"), format!("Retirer {words}"));
            Tag::new(words.clone())
                .removable(("private", at), name, {
                    let (this, words) = (cx.entity().downgrade(), words.clone());
                    move |_, _, cx| {
                        let _ = this.update(cx, |this, cx| {
                            this.change(cx, |settings| {
                                settings.private.retain(|other| *other != words)
                            });
                        });
                    }
                })
                .into_any_element()
        });
        let tags: Vec<AnyElement> = tags.collect();
        let end = match &self.adds {
            Some((field, _)) => div()
                .id("adding")
                .w(px(170.))
                .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                    let adds = match event.keystroke.key.as_str() {
                        "enter" => true,
                        "escape" => false,
                        _ => return,
                    };
                    this.is_added(adds, window, cx);
                    cx.stop_propagation();
                }))
                .child(boxed(
                    "add-field",
                    field,
                    l.pick("What it never looks at", "Ce qu'Aloud ne regarde jamais"),
                    field::Kind::Small,
                    [None, None],
                    window,
                    cx,
                ))
                .into_any_element(),
            None => Button::new("add")
                .icon(IconName::Plus)
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Sm)
                .muted()
                .tooltip(l.pick("Add", "Ajouter"), None::<SharedString>)
                .on_click(cx.listener(|this, _, window, cx| this.begins_to_add(window, cx)))
                .into_any_element(),
        };
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_end()
            .gap(px(6.))
            .child(Tag::new(l.pick("Passwords", "Mots de passe")))
            .child(Tag::new(l.pick("Private browsing", "Navigation privée")))
            .children(tags)
            .child(end)
    }

    fn begins_to_add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let l = self.home.read(cx).language();
        let field = cx.new(|cx| {
            TextField::new(window, cx).placeholder(l.pick("My bank, Signal…", "Ma banque, Signal…"))
        });
        let keys = field.focus_handle(cx);
        window.focus(&keys, cx);
        let left = cx.on_blur(&keys, window, |this, window, cx| {
            this.is_added(true, window, cx)
        });
        self.adds = Some((field, left));
        cx.notify();
    }

    fn is_added(&mut self, adds: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some((field, _)) = self.adds.take() else {
            return;
        };
        let words = field.read(cx).text().trim().to_string();
        cx.notify();
        if !adds || words.is_empty() {
            return;
        }
        self.change(cx, |settings| {
            if !settings
                .private
                .iter()
                .any(|other| other.to_lowercase() == words.to_lowercase())
            {
                settings.private.push(words);
            }
        });
        // Another may follow.
        if field.focus_handle(cx).is_focused(window) {
            self.begins_to_add(window, cx);
        }
    }

    /// How it looks.
    fn looks(&self, cx: &mut Context<Self>) -> AnyElement {
        let home = self.home.read(cx);
        let l = home.language();
        let settings = home.settings.clone();
        let companion = l.pick("Companion", "Compagnon");
        let which = self.select_of(
            150.,
            "orb",
            companion::KINDS.map(|kind| companion::name(kind, l).into()),
            companion::KINDS
                .iter()
                .position(|kind| *kind == settings.orb),
            cx,
            |settings, at| settings.orb = companion::KINDS[at],
        );
        let language = self.select_of(
            120.,
            "language",
            ["English".into(), "Français".into()],
            Some(settings.manner.language as usize),
            cx,
            |settings, at| settings.manner.language = Language::ALL[at],
        );
        let theme = self.select_of(
            120.,
            "theme",
            [
                l.pick("System", "Système"),
                l.pick("Light", "Clair"),
                l.pick("Dark", "Sombre"),
            ]
            .map(Into::into),
            THEMES
                .iter()
                .position(|theme| *theme == settings.theme)
                .or(Some(0)),
            cx,
            |settings, at| settings.theme = THEMES[at].into(),
        );
        let two = || {
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_end()
                .gap(px(6.))
        };
        let rows = vec![
            SettingRow::named(
                companion,
                two()
                    .child(self.companion.clone())
                    .child(which.named(companion)),
            ),
            SettingRow::named(
                l.pick("Language and appearance", "Langue et apparence"),
                two()
                    .child(language.named(l.pick("Language", "Langue")))
                    .child(theme.named(l.pick("Appearance", "Apparence"))),
            ),
        ];
        rows_of(Card::new(), rows)
    }

    /// The rest, that few change.
    fn more(&self, cx: &mut Context<Self>) -> AnyElement {
        let l = self.home.read(cx).language();
        let more = Collapsible::new("more", l.pick("More", "Plus"))
            .inline()
            .meta(l.pick(
                "Microphone, speakers, pauses, speed, folder, place. Or say it: “speak slower”.",
                "Micro, haut-parleurs, pauses, vitesse, dossier, place. Ou dites-le : « parlez moins vite ».",
            ))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(tokens::SPACE_3))
                    // The hairline of the cards is past what cuts them as they
                    // come.
                    .pt(px(tokens::SPACE_2))
                    .px(px(1.))
                    .pb(px(2.))
                    .child(self.sound(cx))
                    .child(self.acting(cx))
                    .child(self.itself(cx)),
            );
        div().mx(px(-1.)).child(more).into_any_element()
    }

    fn sound(&self, cx: &mut Context<Self>) -> AnyElement {
        let home = self.home.read(cx);
        let l = home.language();
        let settings = home.settings.clone();
        let manner = &settings.manner;
        let devices = |found: &[Device], chosen: &Option<String>| {
            let ids: Vec<Option<String>> = std::iter::once(None)
                .chain(found.iter().map(|device| Some(device.id.clone())))
                .collect();
            let names: Vec<SharedString> = std::iter::once(SharedString::from(
                l.pick("System default", "Par défaut").to_string(),
            ))
            .chain(found.iter().map(|device| device.name.clone().into()))
            .collect();
            let selected = ids.iter().position(|id| id == chosen).unwrap_or(0);
            (ids, names, selected)
        };
        let (ids, names, selected) = devices(&self.microphones, &settings.microphone);
        let microphone = self.select("mic", names, Some(selected), cx, move |settings, at| {
            settings.microphone.clone_from(&ids[at]);
        });
        let (ids, names, selected) = devices(&self.speakers, &settings.speakers);
        let speakers = self.select(
            "speakers",
            names,
            Some(selected),
            cx,
            move |settings, at| {
                settings.speakers.clone_from(&ids[at]);
            },
        );
        let from_start = self.switch("from-start", !settings.starts_muted, cx, |settings, on| {
            settings.starts_muted = !on
        });
        let patience = self.segments(
            "patience",
            &[
                l.pick("Quick", "Vif"),
                l.pick("Normal", "Normal"),
                l.pick("Patient", "Patient"),
            ],
            nearest(&PATIENCE.map(|p| p as f32), settings.patience as f32),
            cx,
            |settings, at| settings.patience = PATIENCE[at],
        );
        let interrupts = self.switch("interrupts", settings.interruptible, cx, |settings, on| {
            settings.interruptible = on
        });
        let reading = self.segments(
            "reading",
            &[l.pick("Short", "Courtes"), l.pick("Longer", "Plus longues")],
            Some(settings.reading as usize),
            cx,
            |settings, at| settings.reading = [Reading::Short, Reading::Everything][at],
        );
        // Those of France have the pace of who recorded them.
        let has_pace = match settings.who() {
            Voice::Computer => manner.from_france().is_none(),
            Voice::Natural => false,
            Voice::ElevenLabs => true,
        };
        let speed = has_pace.then(|| {
            self.select(
                "speed",
                SPEEDS.map(|speed| match speed {
                    1.05 => l.pick("Normal", "Normal").into(),
                    _ => format!("{speed}×").into(),
                }),
                nearest(&SPEEDS, manner.speed),
                cx,
                |settings, at| settings.manner.speed = SPEEDS[at],
            )
        });
        let mut rows = vec![
            SettingRow::named(l.pick("Microphone", "Micro"), microphone),
            SettingRow::named(l.pick("Speakers", "Haut-parleurs"), speakers),
            SettingRow::new(
                l.pick("Listen from the start", "Écouter dès l'ouverture"),
                l.pick(
                    "Otherwise the microphone is off until you turn it on.",
                    "Sinon, le micro est coupé jusqu'à ce que vous l'activiez.",
                ),
                from_start,
            ),
            SettingRow::new(
                l.pick("Your pauses", "Vos pauses"),
                l.pick(
                    "How long you can be silent before it answers.",
                    "Le silence que vous pouvez laisser avant la réponse.",
                ),
                patience,
            ),
            SettingRow::new(
                l.pick("Talk over the voice", "L'interrompre en parlant"),
                l.pick(
                    "It stops as soon as you speak.",
                    "La voix s'arrête dès que vous parlez.",
                ),
                interrupts,
            ),
        ];
        rows.extend(speed.map(|speed| SettingRow::named(l.pick("Speed", "Vitesse"), speed)));
        rows.push(SettingRow::new(
            l.pick("Answers", "Réponses"),
            l.pick(
                "How much is said, aloud or in writing.",
                "Ce qui est dit, à voix haute ou par écrit.",
            ),
            reading,
        ));
        rows_of(Card::new(), rows)
    }

    fn acting(&self, cx: &mut Context<Self>) -> AnyElement {
        let home = self.home.read(cx);
        let l = home.language();
        let (settings, gone) = (home.settings.clone(), home.folder_gone);
        let acts = self.switch("acts", settings.acts, cx, |settings, on| settings.acts = on);
        let mut rows = vec![SettingRow::new(
            l.pick("See and act", "Voir et agir"),
            l.pick(
                "It sees your screens, points, types and draws on them. While it works, pictures of the screen are sent to the agent.",
                "Il voit vos écrans, y pointe, y écrit et y dessine. Pendant qu'il travaille, des images de l'écran sont envoyées à l'agent.",
            ),
            acts,
        )];
        if settings.acts {
            let pace = self.segments(
                "pace",
                &[
                    l.pick("Calm", "Posé"),
                    l.pick("Normal", "Normal"),
                    l.pick("Fast", "Rapide"),
                ],
                Some(settings.pace as usize),
                cx,
                |settings, at| settings.pace = [Pace::Calm, Pace::Usual, Pace::Fast][at],
            );
            rows.push(SettingRow::new(
                l.pick("Pace", "Rythme"),
                l.pick(
                    "How fast its pointer goes. Calm is easier to follow.",
                    "La vitesse de son pointeur. Posé est plus facile à suivre.",
                ),
                pace,
            ));
        }
        let aloud = self.switch("aloud", settings.approves_aloud, cx, |settings, on| {
            settings.approves_aloud = on
        });
        rows.push(SettingRow::new(
            l.pick("Allow by voice", "Autoriser à la voix"),
            l.pick(
                "A plain yes or no answers what it asks. Anything longer never allows it.",
                "Un simple oui ou non répond à sa demande. Une phrase plus longue n'autorise jamais rien.",
            ),
            aloud,
        ));
        let works_in = settings.folder.as_ref().map_or_else(
            || {
                l.pick("Your home folder", "Votre dossier personnel")
                    .to_string()
            },
            |folder| folder.display().to_string(),
        );
        rows.push(
            SettingRow::new(
                l.pick("Folder it works in", "Dossier de travail"),
                works_in,
                small("folder", l.pick("Choose", "Choisir"))
                    .on_click(cx.listener(|this, _, _, cx| this.chooses_folder(cx))),
            )
            .problem(gone.then(|| words::elsewhere(settings.agent().name(), l))),
        );
        if screen::access::ASKED {
            rows.push(SettingRow::new(
                l.pick("Permissions of macOS", "Autorisations de macOS"),
                l.pick(
                    "The microphone, the screen, and acting in the other applications.",
                    "Le microphone, l'écran, et agir dans les autres applications.",
                ),
                small("permissions", l.pick("Look at them", "Les voir"))
                    .on_click(move |_, _, cx| permissions::open(l, None, cx)),
            ));
        }
        rows_of(Card::new(), rows)
    }

    fn chooses_folder(&mut self, cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(mut paths))) = chosen.await
                && let Some(folder) = paths.pop()
            {
                // Their own is followed wherever it is.
                let folder = Some(folder).filter(|it| Some(it) != agents::process::home().as_ref());
                let _ = this.update(cx, |this, cx| {
                    this.change(cx, |settings| settings.folder = folder);
                });
            }
        })
        .detach();
    }

    fn itself(&self, cx: &mut Context<Self>) -> AnyElement {
        let home = self.home.read(cx);
        let (l, updates) = (home.language(), home.settings.updates);
        let is = pill::place(&home.settings);
        let place = self.select(
            "place",
            Place::ALL.map(|place| SharedString::from(words::place(place, l))),
            Place::ALL.iter().position(|place| *place == is),
            cx,
            |settings, at| pill::puts(settings, Place::ALL[at]),
        );
        let rows = vec![
            SettingRow::new(
                l.pick("Place of the pill", "Place de la pastille"),
                l.pick(
                    "The edge or corner of its screen. You can also drag it there, on any screen.",
                    "Le bord ou le coin de son écran. Vous pouvez aussi l'y glisser, sur n'importe quel écran.",
                ),
                place,
            ),
            SettingRow::named(
                "Conversation",
                small("anew", l.pick("Start a new one", "En commencer une autre")).on_click({
                    let home = self.home.clone();
                    move |_, _, cx| home.update(cx, |home, cx| home.begins(cx))
                }),
            ),
            self.version(cx),
            SettingRow::new(
                l.pick("Update by itself", "Mise à jour automatique"),
                l.pick(
                    "New versions are fetched from GitHub, and installed when nothing goes on. The conversation is taken up again.",
                    "Les nouvelles versions sont prises sur GitHub, et installées quand rien n'est en cours. La conversation reprend ensuite.",
                ),
                self.switch("updates", updates, cx, |settings, on| settings.updates = on),
            ),
            SettingRow::named(
                words::NAME,
                small("quit", l.pick("Quit", "Quitter")).on_click(|_, _, cx| crate::native::ends("the settings", cx)),
            ),
        ];
        rows_of(Card::new(), rows)
    }
}

impl Preferences {
    /// Which version it is, how it is with the next, and what can be done now.
    fn version(&self, cx: &mut Context<Self>) -> SettingRow {
        let home = self.home.read(cx);
        let (l, is) = (home.language(), &home.update);
        let notes = updating::notes(is);
        let new = small("what-is-new", l.pick("What's new", "Nouveautés"))
            .variant(ButtonVariant::Ghost)
            .on_click(move |_, _, cx| cx.open_url(&notes));
        let ready = matches!(is, updating::Status::Ready(_));
        let home = self.home.clone();
        let act = if ready {
            small("restart-to-update", l.pick("Restart", "Redémarrer"))
                .on_click(move |_, _, cx| home.update(cx, Home::updates_now))
        } else {
            small("look-for-updates", l.pick("Look now", "Chercher"))
                .disabled(!is.may_look())
                .on_click(move |_, _, cx| home.read(cx).looks_for_updates())
        };
        let can = !matches!(is, updating::Status::Cannot(_));
        SettingRow::new(
            format!("Version {}", env!("CARGO_PKG_VERSION")),
            is.says(self.home.read(cx).settings.updates, l),
            div().flex().flex_none().gap(px(tokens::SPACE_2)).when(can, |both| both.child(new).child(act)),
        )
    }
}

/// Why the agent can't be talked to, in a few words.
fn agent_problem(agent: &Agent, l: Language) -> Option<&'static str> {
    Some(match agent {
        Agent::Ready | Agent::Starting => return None,
        Agent::Missing => l.pick(
            "Not installed. The pill installs it.",
            "Pas installé. La pastille l'installe.",
        ),
        Agent::Installing(_) => l.pick("Installing", "Installation"),
        Agent::SignedOut | Agent::SigningIn => l.pick("Signed out", "Déconnecté"),
        Agent::Failed(_) => l.pick("Can't be used", "Inutilisable"),
    })
}

fn small(id: &'static str, label: &'static str) -> Button {
    Button::new(id).label(label).size(ButtonSize::Sm)
}

fn rows_of(card: Card, rows: Vec<SettingRow>) -> AnyElement {
    let last = rows.len().saturating_sub(1);
    rows.into_iter()
        .enumerate()
        .fold(card, |card, (at, row)| card.child(row.divided(at < last)))
        .into_any_element()
}

impl Render for Preferences {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors();
        let problem = self.home.read(cx).shown.devices.clone();
        let page = div().id("page").size_full().overflow_y_scroll().child(
            div()
                .flex()
                .flex_col()
                .w_full()
                .max_w(px(WIDEST + 2. * tokens::SPACE_5))
                .gap(px(tokens::SPACE_3))
                .p(px(tokens::SPACE_5))
                .when_some(problem, |page, problem| {
                    page.child(Alert::new(AlertTone::Orange).title(problem))
                })
                .map(|page| {
                    if self.at_voices {
                        return page.child(self.voices(cx));
                    }
                    page.child(self.you_and_it(window, cx))
                        .child(self.what_it_may_do(window, cx))
                        .child(self.looks(cx))
                        .child(self.more(cx))
                })
                .child(focus::keep_in_view(&self.scroll)),
        );
        div()
            .id("settings")
            .role(Role::Group)
            .aria_label(self.home.read(cx).language().pick("Settings", "Réglages"))
            .track_focus(&self.page)
            .size_full()
            .bg(colors.inset)
            .font_family(cx.theme().font_family())
            .text_size(px(tokens::TEXT_MD))
            .text_color(colors.ink)
            .child(
                ScrollArea::element("page-area", page)
                    .tracking(&self.scroll)
                    .fill(),
            )
            .child(self.dialogs.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_it_remembers_is_told_in_a_line() {
        let lines = |count: usize| {
            [
                "I use Firefox.",
                "Lina is my sister.",
                "I live in Nîmes.",
                "No meat.",
            ][..count]
                .iter()
                .map(|line| (*line).to_string())
                .collect::<Vec<_>>()
        };
        let said = |count| remembered(&lines(count), Language::English);
        assert_eq!(said(1), "“I use Firefox.”");
        assert_eq!(
            said(3),
            "“I use Firefox.” “Lina is my sister.” And one more."
        );
        assert_eq!(said(4), "“I use Firefox.” “Lina is my sister.” And 2 more.");
        assert_eq!(
            remembered(&lines(3), Language::French),
            "« I use Firefox. » « Lina is my sister. » Et une autre."
        );
        assert!(said(0).starts_with("Nothing yet."));
    }

    #[test]
    fn every_key_offered_has_a_name_in_both_languages() {
        for l in Language::ALL {
            let keys = keys_on_offer(Listens::Always);
            let mut names: Vec<_> = keys.iter().map(|key| key_name(key, l)).collect();
            names.sort_unstable();
            names.dedup();
            assert_eq!(names.len(), keys.len());
        }
        let usual = Settings::default().key;
        assert!(keys_on_offer(Listens::Held).contains(&usual.as_str()));
    }

    #[test]
    fn the_key_can_be_done_without_unless_only_it_has_it_listen() {
        assert!(keys_on_offer(Listens::Always).contains(&""));
        assert!(keys_on_offer(Listens::Named).contains(&""));
        assert!(!keys_on_offer(Listens::Held).contains(&""));
    }
}
