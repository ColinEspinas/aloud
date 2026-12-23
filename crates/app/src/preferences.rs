//! The window of the settings.

mod companions;
pub mod row;

use crate::{
    home::Home,
    permissions,
    shortcut::{Does, Refused},
    words,
};
use agents::AgentKind;
use conversation::{
    Command, Settings,
    engine::{Agent, elevenlabs_voices},
    settings::{Asks, Pace, Place, Reading, Voice},
};
use fndn::{
    ActiveTheme as _, Alert, AlertTone, Button, ButtonSize, Card, PasswordInput, ScrollArea,
    SegmentedControl, Select, Spinner, Switch, TextArea, TextAreaEvent, TextField, tokens,
};
use gpui::{
    AnyElement, App, AppContext as _, Bounds, Context, Entity, Global, InteractiveElement as _,
    IntoElement, ParentElement as _, PathPromptOptions, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Task, TitlebarOptions, Window, WindowBounds,
    WindowHandle, WindowOptions, div, prelude::FluentBuilder as _, px, size,
};
use companions::Companions;
use row::SettingRow;
use speech::{
    Language,
    audio::{Device, microphones, speakers},
    voices::{
        Failure,
        elevenlabs::{MODELS, Offered},
        local::{FRENCH, SPEAKERS},
    },
};
use std::time::Duration;

const WIDTH: f32 = 640.;
const HEIGHT: f32 = 720.;
/// The width of a field at the end of a row.
const FIELD: f32 = 220.;
const SPEEDS: [f32; 5] = [0.8, 0.9, 1.05, 1.15, 1.2];
/// How even the voice of ElevenLabs is, and how long the user may pause.
const EVEN: [f32; 3] = [0.3, 0.5, 0.8];
const PATIENCE: [u64; 3] = [300, 400, 900];

/// The width past which a row is harder to follow from end to end.
const WIDEST: f32 = 720.;

/// Which of `values` is the nearest to `value`: a file of settings may
/// hold any.
fn nearest(values: &[f32], value: f32) -> Option<usize> {
    let far = |at: &usize| (values[*at] - value).abs();
    (0..values.len()).min_by(|a, b| far(a).total_cmp(&far(b)))
}

const KEPT_AFTER: Duration = Duration::from_millis(700);

struct Opened(WindowHandle<Preferences>);

impl Global for Opened {}

/// Opens the settings, or brings them forward.
pub fn open(home: &Entity<Home>, cx: &mut App) {
    if let Some(window) = cx.try_global::<Opened>().map(|opened| opened.0)
        && window
            .update(cx, |_, window, _| window.activate_window())
            .is_ok()
    {
        cx.activate(true);
        return;
    }
    let language = home.read(cx).language();
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(WIDTH), px(HEIGHT)),
            cx,
        ))),
        titlebar: Some(TitlebarOptions {
            title: Some(
                format!("{} – {}", words::NAME, language.pick("Settings", "Réglages")).into(),
            ),
            ..Default::default()
        }),
        window_min_size: Some(size(px(480.), px(400.))),
        ..Default::default()
    };
    let home = home.clone();
    let opening = cx.open_window(options, |window, cx| {
        cx.new(|cx| Preferences::new(home, window, cx))
    });
    cx.spawn(async move |cx| match opening.await {
        // From the pill, which leaves the program the user is in the active
        // one, it would come behind it on macOS.
        Ok(window) => cx.update(|cx| {
            cx.set_global(Opened(window));
            cx.activate(true);
        }),
        Err(error) => log::warn!("settings: their window couldn't be opened: {error}"),
    })
    .detach();
}

/// The voices of the user's ElevenLabs account.
pub enum Voices {
    Unknown,
    Asked,
    Known(Vec<Offered>),
    Failed(Failure),
}

pub struct Preferences {
    home: Entity<Home>,
    key: Entity<TextField>,
    style: Entity<TextArea>,
    companions: Entity<Companions>,
    pub voices: Voices,
    /// The personality is kept once the user stops writing it.
    keeping: Option<Task<()>>,
    microphones: Vec<Device>,
    speakers: Vec<Device>,
}

impl Preferences {
    pub fn new(home: Entity<Home>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let kept = home.read(cx).settings.style.clone();
        let key = cx.new(|cx| TextField::new(window, cx).masked(true));
        let style = cx.new(|cx| {
            let mut area = TextArea::new(window, cx).most_lines(4);
            area.set_text(kept, cx);
            area
        });
        cx.subscribe(&style, |this, area, event, cx| {
            if matches!(event, TextAreaEvent::Changed) {
                let area = area.clone();
                this.keeping = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(KEPT_AFTER).await;
                    let _ = this.update(cx, |this: &mut Self, cx| {
                        let text = area.read(cx).text().to_string();
                        this.change(cx, |settings| settings.style = text);
                    });
                }));
            }
        })
        .detach();
        cx.observe(&key, |_, _, cx| cx.notify()).detach();
        cx.observe(&home, |_, _, cx| cx.notify()).detach();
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
        let companions = cx.new(|cx| Companions::new(home.clone(), cx));
        let mut this = Self {
            home,
            key,
            style,
            companions,
            voices: Voices::Unknown,
            keeping: None,
            microphones: Vec::new(),
            speakers: Vec::new(),
        };
        if this.home.read(cx).settings.voice == Voice::ElevenLabs {
            this.ask_voices(cx);
        }
        this
    }

    fn change(&self, cx: &mut Context<Self>, change: impl FnOnce(&mut Settings)) {
        self.home.update(cx, |home, cx| home.change(change, cx));
    }

    fn ask_voices(&mut self, cx: &mut Context<Self>) {
        let key = self.home.read(cx).key.clone();
        if key.is_empty() {
            self.voices = Voices::Unknown;
            return;
        }
        self.voices = Voices::Asked;
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_executor()
                .spawn(async move { elevenlabs_voices(&key) })
                .await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                this.voices = match found {
                    Ok(voices) => {
                        // One of them speaks as soon as they are known.
                        if this.home.read(cx).settings.manner.elevenlabs_voice.is_empty()
                            && let Some(first) = voices.first()
                        {
                            let id = first.id.clone();
                            this.change(cx, |settings| settings.manner.elevenlabs_voice = id);
                        }
                        Voices::Known(voices)
                    }
                    Err(why) => Voices::Failed(why),
                };
                cx.notify();
            });
        })
        .detach();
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
        let this = cx.entity().downgrade();
        options
            .into_iter()
            .fold(
                Select::new(id, selected.unwrap_or(usize::MAX), px(FIELD)),
                Select::option,
            )
            .on_change(move |at, _, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.change(cx, |settings| chosen(settings, at));
                });
            })
    }

    /// The keys of a shortcut, among those offered and the one there is.
    fn shortcut(&self, does: Does, used: &str, l: Language) -> Select {
        let mut offered: Vec<String> = does.offered().map(Into::into).to_vec();
        if !offered.iter().any(|keys| keys == used) {
            offered.insert(0, used.into());
        }
        let id = match does {
            Does::Microphone => "shortcut",
            Does::Writing => "writes-shortcut",
        };
        let home = self.home.clone();
        let selected = offered.iter().position(|keys| keys == used);
        offered
            .iter()
            .map(|keys| match keys.as_str() {
                "" => l.pick("None", "Aucun").to_string(),
                keys => words::keys(keys),
            })
            .fold(
                Select::new(id, selected.unwrap_or(usize::MAX), px(FIELD)),
                |select, keys| select.option(SharedString::from(keys)),
            )
            .on_change(move |at, _, cx| {
                home.update(cx, |home, cx| home.use_shortcut(does, &offered[at], cx));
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
                SegmentedControl::new(id, selected.unwrap_or_default()).segment_width(px(92.)),
                |control, option| control.option(*option),
            )
            .on_change(move |at, _, cx| {
                let _ = this.update(cx, |this, cx| {
                    let was = this.home.read(cx).settings.voice;
                    this.change(cx, |settings| chosen(settings, at));
                    if this.home.read(cx).settings.voice != was {
                        this.ask_voices(cx);
                    }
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

    fn voice(&self, cx: &mut Context<Self>) -> AnyElement {
        let home = self.home.read(cx);
        let l = home.language();
        let settings = home.settings.clone();
        let manner = &settings.manner;
        let eleven = settings.voice == Voice::ElevenLabs;
        let named = |label: &str| SharedString::from(label.to_string());

        let provider = self.segments(
            "provider",
            &[l.pick("Computer", "Ordinateur"), "ElevenLabs"],
            Some(usize::from(eleven)),
            cx,
            |settings, at| {
                settings.voice = [Voice::Computer, Voice::ElevenLabs][at];
            },
        );
        let speed = self.select(
            "speed",
            SPEEDS.map(|speed| {
                named(&match speed {
                    1.05 => l.pick("Normal", "Normal").to_string(),
                    _ => format!("{speed}×"),
                })
            }),
            nearest(&SPEEDS, manner.speed),
            cx,
            |settings, at| settings.manner.speed = SPEEDS[at],
        );
        let reading = self.segments(
            "reading",
            &[
                l.pick("Short", "Court"),
                l.pick("Longer", "Plus long"),
            ],
            Some(settings.reading as usize),
            cx,
            |settings, at| {
                settings.reading = [Reading::Short, Reading::Everything][at];
            },
        );
        let writes = self.switch("writes", settings.writes, cx, |settings, on| {
            settings.writes = on;
        });
        let listen = {
            let home = self.home.clone();
            Button::new("try")
                .label(l.pick("Listen", "Écouter"))
                .size(ButtonSize::Md)
                .on_click(move |_, _, cx| {
                    let home = home.read(cx);
                    home.tell(Command::Try(
                        home.language()
                            .pick(
                                "Hello. This is how I sound when I talk with you.",
                                "Bonjour. Voici ma voix quand je parle avec vous.",
                            )
                            .to_string(),
                    ));
                })
        };
        let colors = cx.theme().colors();
        let mut rows = vec![SettingRow::new(
            l.pick("Who speaks", "Qui parle"),
            l.pick(
                "The computer's voices are free and work offline. ElevenLabs uses your account.",
                "Les voix de l'ordinateur sont gratuites et marchent hors ligne. ElevenLabs utilise votre compte.",
            ),
            provider,
        )];
        if eleven {
            rows.push(self.key_row(l, cx));
            let (voices, problem) = match &self.voices {
                Voices::Known(voices) => (voices.as_slice(), None),
                Voices::Unknown => (&[][..], None),
                Voices::Asked => (&[][..], None),
                Voices::Failed(why) => (
                    &[][..],
                    Some(match why {
                        Failure::Key => l.pick(
                            "ElevenLabs refused the key.",
                            "ElevenLabs a refusé la clé.",
                        ),
                        Failure::Credits => l.pick(
                            "The account has no credits left.",
                            "Le compte n'a plus de crédits.",
                        ),
                        Failure::Unreachable => l.pick(
                            "ElevenLabs can't be reached.",
                            "ElevenLabs est injoignable.",
                        ),
                        Failure::Other(why) => why,
                    }),
                ),
            };
            if !voices.is_empty() || problem.is_some() {
                let ids: Vec<String> = voices.iter().map(|voice| voice.id.clone()).collect();
                let selected = ids.iter().position(|id| *id == manner.elevenlabs_voice);
                let select = self.select(
                    "elevenlabs-voice",
                    voices.iter().map(|voice| named(&voice.name)),
                    selected,
                    cx,
                    move |settings, at| settings.manner.elevenlabs_voice.clone_from(&ids[at]),
                );
                let about = selected
                    .map(|at| voices[at].about.clone())
                    .unwrap_or_default();
                rows.push(
                    SettingRow::new(
                        l.pick("Voice", "Voix"),
                        if about.is_empty() {
                            l.pick(
                                "The voices of your account, the ones you cloned included.",
                                "Les voix de votre compte, dont celles que vous avez clonées.",
                            )
                            .to_string()
                        } else {
                            about
                        },
                        div()
                            .flex()
                            .gap(px(tokens::SPACE_2))
                            .child(select)
                            .child(listen),
                    )
                    .problem(problem),
                );
            }
            if matches!(self.voices, Voices::Asked) {
                rows.push(SettingRow::named(
                    l.pick("Voice", "Voix"),
                    div()
                        .flex()
                        .items_center()
                        .gap(px(tokens::SPACE_2))
                        .text_size(px(tokens::TEXT_SM))
                        .text_color(colors.ink_2)
                        .child(Spinner::new("voices").size(px(14.)))
                        .child(l.pick("Loading your voices", "Chargement de vos voix")),
                ));
            }
            let model = self.select(
                "elevenlabs-model",
                MODELS.iter().map(|(_, name)| named(name)),
                MODELS
                    .iter()
                    .position(|(id, _)| *id == manner.elevenlabs_model),
                cx,
                |settings, at| settings.manner.elevenlabs_model = MODELS[at].0.into(),
            );
            rows.push(SettingRow::new(
                l.pick("Voice model", "Modèle de voix"),
                l.pick(
                    "The first answers soonest.",
                    "Le premier répond le plus vite.",
                ),
                model,
            ));
            let even = self.segments(
                "stability",
                &[
                    l.pick("Lively", "Vive"),
                    l.pick("Balanced", "Équilibrée"),
                    l.pick("Even", "Posée"),
                ],
                nearest(&EVEN, manner.stability),
                cx,
                |settings, at| settings.manner.stability = EVEN[at],
            );
            rows.push(SettingRow::named(l.pick("Expression", "Expression"), even));
        } else {
            // Each language has its own: those of France come first in French.
            let french = l == Language::French;
            let from_france = FRENCH.iter().filter(|_| french).map(|name| named(name));
            let select = self.select(
                "speaker",
                from_france.chain(
                    (1..=SPEAKERS).map(|at| named(&format!("{} {at}", l.pick("Voice", "Voix")))),
                ),
                usize::try_from(if french { manner.in_french } else { manner.speaker }).ok(),
                cx,
                move |settings, at| {
                    let at = i32::try_from(at).unwrap_or_default();
                    if french {
                        settings.manner.in_french = at;
                    } else {
                        settings.manner.speaker = at;
                    }
                },
            );
            let control = div()
                .flex()
                .gap(px(tokens::SPACE_2))
                .child(select)
                .child(listen);
            rows.push(if french {
                SettingRow::new(
                    "Voix",
                    "Estelle et Fabien parlent un français de France.",
                    control,
                )
            } else {
                SettingRow::named("Voice", control)
            });
        }
        // Those have the pace of who recorded them.
        if eleven || manner.from_france().is_none() {
            rows.push(SettingRow::named(l.pick("Speed", "Vitesse"), speed));
        }
        rows.push(SettingRow::new(
            l.pick("Answer in writing", "Répondre par écrit"),
            l.pick(
                "You still talk. Answers are written on the screen instead of said.",
                "Vous parlez toujours. Les réponses s'écrivent à l'écran au lieu d'être dites.",
            ),
            writes,
        ));
        rows.push(SettingRow::new(
            l.pick("Answers", "Réponses"),
            l.pick(
                "How much is said, aloud or in writing.",
                "Ce qui est dit, à voix haute ou par écrit.",
            ),
            reading,
        ));
        self.style.update(cx, |area, cx| {
            area.set_placeholder(
                l.pick(
                    "For example: warm and direct, a little dry humour, no small talk",
                    "Par exemple : chaleureux et direct, un peu d'humour, sans bavardage",
                ),
                cx,
            );
        });
        rows.push(
            SettingRow::new(
                l.pick("Personality", "Personnalité"),
                l.pick(
                    "How you want to be talked to. It applies from the next conversation.",
                    "Comment vous voulez qu'on vous parle. S'applique à la prochaine conversation.",
                ),
                div()
                    .w_full()
                    .px(px(10.))
                    .py(px(tokens::SPACE_2))
                    .min_h(px(56.))
                    .border_1()
                    .border_color(colors.line)
                    .rounded(px(tokens::RADIUS_CONTROL))
                    .bg(colors.field)
                    .text_size(px(tokens::TEXT_MD))
                    .child(self.style.clone()),
            )
            .tall(),
        );
        card(l.pick("Voice", "Voix"), rows)
    }

    fn key_row(&self, l: Language, cx: &mut Context<Self>) -> SettingRow {
        let home = self.home.read(cx);
        let (kept, lost) = (!home.key.is_empty(), home.key_lost);
        let this = cx.entity().downgrade();
        let control = if kept {
            div().child(
                Button::new("forget-key")
                    .label(l.pick("Remove the key", "Retirer la clé"))
                    .size(ButtonSize::Md)
                    .on_click(move |_, _, cx| {
                        let _ = this.update(cx, |this, cx| {
                            this.home.update(cx, |home, cx| home.set_key("", cx));
                            this.voices = Voices::Unknown;
                        });
                    }),
            )
        } else {
            let empty = self.key.read(cx).text().trim().is_empty();
            div()
                .flex()
                .gap(px(tokens::SPACE_2))
                .child(
                    div()
                        .w(px(FIELD))
                        .child(PasswordInput::new("key", self.key.clone())),
                )
                .child(
                    Button::new("keep-key")
                        .label(l.pick("Save", "Enregistrer"))
                        .size(ButtonSize::Md)
                        .disabled(empty)
                        .on_click(move |_, _, cx| {
                            let _ = this.update(cx, |this, cx| {
                                let key = this.key.read(cx).text().to_string();
                                this.key.update(cx, |field, cx| field.set_text("", cx));
                                this.home.update(cx, |home, cx| home.set_key(&key, cx));
                                this.ask_voices(cx);
                                cx.notify();
                            });
                        }),
                )
        };
        SettingRow::new(
            l.pick("ElevenLabs API key", "Clé API ElevenLabs"),
            if kept {
                l.pick(
                    "Kept by your system, not in a file.",
                    "Gardée par votre système, pas dans un fichier.",
                )
            } else {
                l.pick(
                    "Make one at elevenlabs.io, under Developers.",
                    "À créer sur elevenlabs.io, dans Developers.",
                )
            },
            control,
        )
        .problem(lost.then(|| {
            l.pick(
                "The system didn't keep the key: it works until you quit.",
                "Le système n'a pas gardé la clé : elle marche jusqu'à la fermeture.",
            )
        }))
    }

    fn listening(&self, cx: &mut Context<Self>) -> AnyElement {
        let home = self.home.read(cx);
        let l = home.language();
        let settings = home.settings.clone();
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
        let speakers = self.select("speakers", names, Some(selected), cx, move |settings, at| {
            settings.speakers.clone_from(&ids[at]);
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
        let interrupts = self.switch(
            "interrupts",
            settings.interruptible,
            cx,
            |settings, on| settings.interruptible = on,
        );
        let from_start = self.switch(
            "from-start",
            !settings.starts_muted,
            cx,
            |settings, on| settings.starts_muted = !on,
        );
        let rows = vec![
            SettingRow::named(l.pick("Microphone", "Micro"), microphone),
            SettingRow::new(
                l.pick("Listen from the start", "Écouter dès l'ouverture"),
                l.pick(
                    "Otherwise the microphone is off until you turn it on.",
                    "Sinon, le micro est coupé jusqu'à ce que vous l'activiez.",
                ),
                from_start,
            ),
            SettingRow::named(l.pick("Speakers", "Haut-parleurs"), speakers),
            SettingRow::new(
                l.pick("Your pauses", "Vos pauses"),
                l.pick(
                    "How long you can be silent before it answers.",
                    "Le silence que vous pouvez laisser avant la réponse.",
                ),
                patience,
            ),
            SettingRow::new(
                l.pick("Talk over the voice", "Couper la voix"),
                l.pick(
                    "It stops as soon as you speak.",
                    "Elle s'arrête dès que vous parlez.",
                ),
                interrupts,
            ),
        ];
        card(l.pick("Listening", "Écoute"), rows)
    }

    fn screen(&self, cx: &mut Context<Self>) -> AnyElement {
        let home = self.home.read(cx);
        let l = home.language();
        let settings = home.settings.clone();
        let folder = home.folder();
        let acts = self.switch("acts", settings.acts, cx, |settings, on| settings.acts = on);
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
        let about = match settings.asks {
            Asks::Risky => l.pick(
                "Before a command that changes, sends, installs or deletes something. Your yes holds for the rest of the task, for nothing riskier. Reading never asks.",
                "Avant une commande qui change, envoie, installe ou supprime quelque chose. Votre oui vaut pour le reste de la tâche, pour rien de plus risqué. Lire ne demande jamais rien.",
            ),
            Asks::Always => l.pick(
                "Before every command and every change to a file, too.",
                "Avant chaque commande et chaque changement de fichier, aussi.",
            ),
            Asks::Never => l.pick("Nothing is asked.", "Rien n'est demandé."),
        };
        let warning = (settings.asks == Asks::Never).then(|| {
            l.pick(
                "It can send, buy and delete without your yes.",
                "Il peut envoyer, acheter et supprimer sans votre accord.",
            )
        });
        let mut rows = vec![SettingRow::new(
            l.pick("See and act", "Voir et agir"),
            l.pick(
                "It sees your screens, points, types and draws on them. While it works, pictures of the screen are sent to the agent.",
                "Il voit vos écrans, y pointe, y écrit et y dessine. Pendant qu'il travaille, des images de l'écran sont envoyées à l'agent.",
            ),
            acts,
        )];
        rows.push(
            SettingRow::new(l.pick("Ask me first", "Me demander avant"), about, asks)
                .problem(warning),
        );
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
        if screen::access::ASKED {
            rows.push(SettingRow::new(
                l.pick("Permissions of macOS", "Autorisations de macOS"),
                l.pick(
                    "The microphone, the screen, and acting in the other applications.",
                    "Le microphone, l'écran, et agir dans les autres applications.",
                ),
                Button::new("permissions")
                    .label(l.pick("Look at them", "Les voir"))
                    .size(ButtonSize::Md)
                    .on_click(move |_, _, cx| permissions::open(folder.clone(), l, true, cx)),
            ));
        }
        card(l.pick("On your screen", "Sur votre écran"), rows)
    }

    fn agent(&self, cx: &mut Context<Self>) -> AnyElement {
        let home = self.home.read(cx);
        let l = home.language();
        let settings = home.settings.clone();
        let shown = home.shown.clone();
        let kind = settings.agent();
        let agent = self.select(
            "agent",
            AgentKind::ALL.map(|kind| kind.name().into()),
            AgentKind::ALL.iter().position(|other| *other == kind),
            cx,
            |settings, at| settings.agent = AgentKind::ALL[at].id().into(),
        );
        let state = match &shown.agent {
            Agent::Ready => l.pick("Ready", "Prêt"),
            Agent::Starting => l.pick("Starting", "Démarrage"),
            Agent::Missing => l.pick(
                "Not installed. The pill at the top of the screen installs it.",
                "Pas installé. La pastille en haut de l'écran l'installe.",
            ),
            Agent::Installing(_) => l.pick("Installing", "Installation"),
            Agent::SignedOut | Agent::SigningIn => l.pick("Signed out", "Déconnecté"),
            Agent::Failed(_) => l.pick("Can't be used", "Inutilisable"),
        };
        let mut rows = vec![SettingRow::new(l.pick("Agent", "Agent"), state, agent)];
        // When the user is asked is chosen above, for whichever agent.
        let asks = |option: &&agents::ConfigOption| {
            !(option.category.as_deref() == Some("mode")
                && option.choices.iter().any(|(id, _)| id == "default"))
        };
        for option in shown.options.iter().filter(asks) {
            let (name, hint) = match (option.category.as_deref(), option.id.as_str()) {
                (Some("model"), _) => (l.pick("Model", "Modèle").to_string(), None),
                (Some("thought_level"), _) => (
                    l.pick("Effort", "Effort").to_string(),
                    Some(
                        l.pick(
                            "More takes longer to answer.",
                            "Plus il est haut, plus la réponse est longue à venir.",
                        )
                        .to_string(),
                    ),
                ),
                (Some("mode"), _) => (
                    l.pick("Permissions", "Autorisations").to_string(),
                    None,
                ),
                _ => (option.name.clone(), None),
            };
            let (id, agent) = (option.id.clone(), settings.agent.clone());
            let values: Vec<String> = option.choices.iter().map(|(v, _)| v.clone()).collect();
            let select = self.select(
                SharedString::from(format!("option-{id}")),
                option.choices.iter().map(|(_, name)| name.clone().into()),
                values.iter().position(|value| *value == option.current),
                cx,
                move |settings, at| {
                    settings
                        .options
                        .entry(agent.clone())
                        .or_default()
                        .insert(id.clone(), values[at].clone());
                },
            );
            rows.push(match hint {
                Some(hint) => SettingRow::new(name, hint, select),
                None => SettingRow::named(name, select),
            });
        }
        let folder = settings
            .folder
            .as_ref()
            .map_or_else(
                || l.pick("Your home folder", "Votre dossier personnel").to_string(),
                |folder| folder.display().to_string(),
            );
        let this = cx.entity().downgrade();
        rows.push(SettingRow::new(
            l.pick("Folder it works in", "Dossier de travail"),
            folder,
            Button::new("folder")
                .label(l.pick("Choose", "Choisir"))
                .size(ButtonSize::Md)
                .on_click(move |_, _, cx| {
                    let chosen = cx.prompt_for_paths(PathPromptOptions {
                        files: false,
                        directories: true,
                        multiple: false,
                        prompt: None,
                    });
                    let this = this.clone();
                    cx.spawn(async move |cx| {
                        if let Ok(Ok(Some(mut paths))) = chosen.await
                            && let Some(folder) = paths.pop()
                        {
                            let _ = this.update(cx, |this, cx| {
                                this.change(cx, |settings| settings.folder = Some(folder));
                            });
                        }
                    })
                    .detach();
                }),
        ));
        let aloud = self.switch("aloud", settings.approves_aloud, cx, |settings, on| {
            settings.approves_aloud = on;
        });
        rows.push(SettingRow::new(
            l.pick("Allow by voice", "Autoriser à la voix"),
            l.pick(
                "A plain yes or no answers what it asks. Anything longer never allows it.",
                "Un simple oui ou non répond à sa demande. Une phrase plus longue n'autorise jamais rien.",
            ),
            aloud,
        ));
        card(l.pick("Agent", "Agent"), rows)
    }

    fn general(&self, cx: &mut Context<Self>) -> AnyElement {
        let home = self.home.read(cx);
        let l = home.language();
        let settings = home.settings.clone();
        let refused = home.refused;
        let language = self.segments(
            "language",
            &["English", "Français"],
            Some(settings.manner.language as usize),
            cx,
            |settings, at| settings.manner.language = Language::ALL[at],
        );
        let microphone = self.shortcut(Does::Microphone, &settings.shortcut, l);
        let writing = self.shortcut(Does::Writing, &settings.writes_shortcut, l);
        let problem = |does: Does| {
            refused[does as usize].map(|refused| match refused {
                Refused::Taken => l.pick(
                    "Another program uses this shortcut. Choose another.",
                    "Un autre programme utilise ce raccourci. Choisissez-en un autre.",
                ),
                Refused::Same => l.pick(
                    "The other shortcut has these keys. Choose others.",
                    "L'autre raccourci a déjà ces touches. Choisissez-en d'autres.",
                ),
            })
        };
        const THEMES: [&str; 3] = ["system", "light", "dark"];
        let theme = self.segments(
            "theme",
            &[
                l.pick("System", "Système"),
                l.pick("Light", "Clair"),
                l.pick("Dark", "Sombre"),
            ],
            THEMES.iter().position(|theme| *theme == settings.theme).or(Some(0)),
            cx,
            |settings, at| settings.theme = THEMES[at].into(),
        );
        let place = self.segments(
            "place",
            &[
                l.pick("Left", "Gauche"),
                l.pick("Middle", "Milieu"),
                l.pick("Right", "Droite"),
            ],
            Some(settings.place as usize),
            cx,
            |settings, at| settings.place = [Place::Left, Place::Middle, Place::Right][at],
        );
        let rows = vec![
            SettingRow::new(
                l.pick("Language", "Langue"),
                l.pick(
                    "Of the application and of the voice.",
                    "De l'application et de la voix.",
                ),
                language,
            ),
            SettingRow::new(
                l.pick("Microphone shortcut", "Raccourci du micro"),
                l.pick(
                    "Turns it on and off from any program, and brings the pill back.",
                    "L'active et le coupe depuis tout programme, et fait revenir la pastille.",
                ),
                microphone,
            )
            .problem(problem(Does::Microphone)),
            SettingRow::new(
                l.pick("Writing shortcut", "Raccourci de l'écrit"),
                l.pick(
                    "Changes between answers aloud and in writing, from any program.",
                    "Passe des réponses à voix haute à l'écrit et inversement, depuis tout programme.",
                ),
                writing,
            )
            .problem(problem(Does::Writing)),
            SettingRow::named(l.pick("Appearance", "Apparence"), theme),
            SettingRow::new(
                l.pick("Companion", "Compagnon"),
                l.pick(
                    "It lives in the pill, and shows what is going on.",
                    "Il vit dans la pastille, et montre ce qui se passe.",
                ),
                self.companions.clone(),
            )
            .tall(),
            SettingRow::new(
                l.pick("Place of the pill", "Place de la pastille"),
                l.pick(
                    "At the top of the screen. You can also drag it.",
                    "En haut de l'écran. Vous pouvez aussi la déplacer.",
                ),
                place,
            ),
            SettingRow::named(
                l.pick("Conversation", "Conversation"),
                Button::new("anew")
                    .label(l.pick("Start a new one", "En commencer une autre"))
                    .size(ButtonSize::Md)
                    .on_click({
                        let home = self.home.clone();
                        move |_, _, cx| home.read(cx).tell(Command::Anew)
                    }),
            ),
            SettingRow::named(
                words::NAME,
                Button::new("quit")
                    .label(l.pick("Quit", "Quitter"))
                    .size(ButtonSize::Md)
                    .on_click(|_, _, cx| cx.quit()),
            ),
        ];
        card(l.pick("General", "Général"), rows)
    }
}

fn card(title: &'static str, rows: Vec<SettingRow>) -> AnyElement {
    let last = rows.len().saturating_sub(1);
    rows.into_iter()
        .enumerate()
        .fold(Card::new().title(title), |card, (at, row)| {
            card.child(row.divided(at < last))
        })
        .into_any_element()
}

impl Render for Preferences {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (colors, family) = (theme.colors(), theme.font_family());
        let problem = self.home.read(cx).shown.devices.clone();
        let page = div().id("page").size_full().overflow_y_scroll().child(
            div()
                .flex()
                .flex_col()
                .w_full()
                .max_w(px(WIDEST))
                .mx_auto()
                .gap(px(tokens::SPACE_4))
                .p(px(tokens::SPACE_4))
                .when_some(problem, |page, problem| {
                    page.child(Alert::new(AlertTone::Orange).title(problem))
                })
                .child(self.voice(cx))
                .child(self.listening(cx))
                .child(self.screen(cx))
                .child(self.agent(cx))
                .child(self.general(cx)),
        );
        div()
            .size_full()
            .bg(colors.canvas)
            .font_family(family)
            .text_size(px(tokens::TEXT_MD))
            .text_color(colors.ink)
            .child(ScrollArea::element("page-area", page).fill())
    }
}
