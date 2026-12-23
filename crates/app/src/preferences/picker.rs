//! The voice, at the top of the settings, and the window it is chosen in:
//! what each voice is called, what it sounds like, what it needs, and which
//! languages it speaks.

mod wave;

use super::row::SettingRow;
use crate::{choice::Choice, home::Home};
use conversation::{
    Command, Settings, Status,
    engine::{Shown, elevenlabs_voices},
    settings::Voice,
};
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, Dialog, GlideList, Icon,
    IconName, PasswordInput, Progress, ProgressRing, RingSize, ScrollArea, SegmentedControl, Select,
    Spinner, Tag, TagSize, TextField, focus,
    motion::CubicBezier,
    tokens,
};
use gpui::{
    Animation, AnimationExt as _, AnyElement, App, AppContext as _, Context, ElementId, Entity,
    FocusHandle, Focusable as _, FontWeight, InteractiveElement as _, IntoElement, KeyDownEvent,
    MouseButton, ParentElement as _, Render, Role, ScrollHandle, SharedString,
    StatefulInteractiveElement as _, Styled, Task, Toggled, Window, div, point, prelude::FluentBuilder as _,
    px, relative,
};
use speech::{
    Language,
    models::Model,
    samples::{self, Sample},
    voices::{
        Failure,
        elevenlabs::{MODELS, Offered},
        known::{FRANCE, LIGHT, NATURAL},
    },
};
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};
use wave::Wave;

/// A row of the list, and the room around the rows.
const ROW: f32 = 46.;
const AROUND: f32 = 4.;
/// The room the list has, when the window has it.
const LIST: f32 = 336.;
const LEAST_LIST: f32 = 3. * ROW + 2. * AROUND;
/// What the window that holds it has over and under the list, at most.
const BESIDE_LIST: f32 = 332.;
/// What is chosen under the voices of ElevenLabs.
const UNDER_LIST: f32 = 84.;
/// How even the voice of ElevenLabs is.
const EVEN: [f32; 3] = [0.3, 0.5, 0.8];

/// What a voice needs to speak.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Need {
    Computer,
    Card,
    Account,
}

impl Need {
    fn of(choice: &Choice) -> Self {
        match choice {
            Choice::Light(_) | Choice::France(_) => Self::Computer,
            Choice::Natural(_) => Self::Card,
            Choice::ElevenLabs(_) => Self::Account,
        }
    }

    fn icon(self) -> IconName {
        match self {
            Self::Computer => IconName::CpuRegular,
            Self::Card => IconName::GraphicsCardRegular,
            Self::Account => IconName::WalletRegular,
        }
    }
}

/// The voices of the user's ElevenLabs account.
pub enum Account {
    Unknown,
    Asked,
    Known(Vec<Offered>),
    Failed(Failure),
}

/// A recording being heard.
struct Playing {
    choice: Choice,
    language: Language,
    sample: Sample,
    since: Instant,
    /// How much of it was heard, in a picture.
    held: Option<f32>,
    _until: Task<()>,
}

impl Playing {
    fn is(&self, choice: &Choice, language: Language) -> bool {
        self.choice == *choice && self.language == language
    }

    fn wave(&self) -> Wave {
        let age = self.since.elapsed().as_secs_f32();
        let heard = self.held.unwrap_or(age / self.sample.long().max(0.1));
        Wave::new(self.sample.bars, heard.min(1.), age)
    }
}

/// A voice, as the list shows it.
struct Row {
    choice: Choice,
    name: SharedString,
    about: SharedString,
    /// What the rows from this one on have in common.
    group: Option<&'static str>,
}

pub struct Picker {
    home: Entity<Home>,
    key: Entity<TextField>,
    open: bool,
    need: Need,
    /// The language whose voice is being chosen.
    speaks: Language,
    pub account: Account,
    /// The field of the key is there although there is a key.
    changing_key: bool,
    playing: Option<Playing>,
    /// The recordings of the account's voices, by their ids, once asked for:
    /// `None` when one can't be played.
    recordings: HashMap<String, Option<Sample>>,
    /// The recording being waited for, for it to be played.
    awaited: Option<String>,
    /// The row the keys are on.
    pointed: Option<usize>,
    keys: FocusHandle,
    scroll: ScrollHandle,
    /// How many times other rows came: they rise each time.
    turn: usize,
    /// Something was missing for a graphics card to speak.
    lacks: bool,
}

impl Picker {
    pub fn new(home: Entity<Home>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let key = cx.new(|cx| TextField::new(window, cx).masked(true));
        cx.observe(&key, |_, _, cx| cx.notify()).detach();
        cx.observe_in(&home, window, |this, _, window, cx| {
            // The button that got them goes, with the keys it may have.
            let lacks = !natural_missing(&this.home.read(cx).shown).is_empty();
            if std::mem::replace(&mut this.lacks, lacks) && !lacks && this.open {
                window.focus(&this.first_keys(cx), cx);
            }
            cx.notify();
        })
        .detach();
        cx.on_release(|this, cx| {
            if this.playing.is_some() {
                this.home.read(cx).tell(Command::Hush);
            }
        })
        .detach();
        let language = home.read(cx).language();
        let mut this = Self {
            home,
            key,
            open: false,
            need: Need::Computer,
            speaks: language,
            account: Account::Unknown,
            changing_key: false,
            playing: None,
            recordings: HashMap::new(),
            awaited: None,
            pointed: None,
            keys: cx.focus_handle().tab_stop(true),
            scroll: ScrollHandle::new(),
            turn: 0,
            lacks: true,
        };
        if this.home.read(cx).settings.who() == Voice::ElevenLabs {
            this.ask_account(cx);
        }
        this
    }

    fn change(&self, cx: &mut Context<Self>, change: impl FnOnce(&mut Settings)) {
        self.home.update(cx, |home, cx| home.change(change, cx));
    }

    fn show(&mut self, cx: &mut Context<Self>) {
        self.hush(cx);
        let home = self.home.read(cx);
        self.speaks = home.language();
        self.need = Need::of(&Choice::of(&home.settings, self.speaks));
        self.open = true;
        self.changing_key = false;
        self.anew(cx);
    }

    /// Shows it as it would be, for a picture.
    #[cfg(feature = "pictures")]
    pub fn still(
        &mut self,
        need: Option<Need>,
        playing: Option<(Choice, f32)>,
        pointed: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        (self.need, self.open) = (need.unwrap_or(Need::Computer), need.is_some());
        self.turn += 1;
        self.pointed = pointed;
        if let Some(at) = pointed {
            self.reveal(&self.rows(cx), at, LIST);
        }
        self.playing = playing.and_then(|(choice, heard)| {
            let sample = samples::of(choice.known()?.name, self.speaks)?;
            Some(Playing {
                choice,
                language: self.speaks,
                sample,
                since: Instant::now(),
                held: Some(heard),
                _until: Task::ready(()),
            })
        });
        cx.notify();
    }

    /// What it shows, in a few words, for a trial.
    #[cfg(feature = "pictures")]
    pub fn told(&self, cx: &App) -> String {
        if !self.open {
            return "closed".into();
        }
        let mut told = format!("{:?} {:?}", self.need, self.speaks);
        if self.asks_key(cx) {
            told += ", asks for a key";
        }
        if let Some(at) = self.pointed {
            told += &format!(", on {at}");
        }
        if let Some(playing) = &self.playing {
            told += &format!(", {} is heard", self.name(&playing.choice));
        }
        told
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        self.hush(cx);
        self.open = false;
        self.key.update(cx, |field, cx| field.set_text("", cx));
        cx.notify();
    }

    /// Other rows are there: they start from the one chosen.
    fn anew(&mut self, cx: &mut Context<Self>) {
        self.hush(cx);
        self.turn += 1;
        self.pointed = None;
        if self.need == Need::Account && matches!(self.account, Account::Unknown) {
            self.ask_account(cx);
        }
        self.scroll.set_offset(point(px(0.), px(0.)));
        let rows = self.rows(cx);
        if let Some(chosen) = self.chosen(&rows, cx) {
            self.reveal(&rows, chosen, LIST);
        }
        cx.notify();
    }

    /// What the keys begin on.
    fn first_keys(&self, cx: &App) -> FocusHandle {
        if self.asks_key(cx) {
            self.key.focus_handle(cx)
        } else {
            self.keys.clone()
        }
    }

    /// Other rows are there, and what had the keys may be gone with those
    /// there were: the keys would reach nothing.
    fn anew_with_keys(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.anew(cx);
        window.focus(&self.first_keys(cx), cx);
    }

    fn ask_account(&mut self, cx: &mut Context<Self>) {
        let key = self.home.read(cx).key.clone();
        if key.is_empty() {
            self.account = Account::Unknown;
            return;
        }
        self.account = Account::Asked;
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_executor()
                .spawn(async move { elevenlabs_voices(&key) })
                .await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                this.account = match found {
                    Ok(voices) => {
                        // One of them speaks as soon as they are known.
                        if this.home.read(cx).settings.manner.elevenlabs_voice.is_empty()
                            && let Some(first) = voices.first()
                        {
                            let id = first.id.clone();
                            this.change(cx, |settings| settings.manner.elevenlabs_voice = id);
                        }
                        Account::Known(voices)
                    }
                    Err(why) => Account::Failed(why),
                };
                this.turn += 1;
                cx.notify();
            });
        })
        .detach();
    }

    /// Uses the key that was typed.
    fn connect(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let key = self.key.read(cx).text().trim().to_string();
        if key.is_empty() || !self.asks_key(cx) {
            return;
        }
        self.key.update(cx, |field, cx| field.set_text("", cx));
        self.home.update(cx, |home, cx| home.set_key(&key, cx));
        self.changing_key = false;
        self.recordings.clear();
        self.ask_account(cx);
        self.anew_with_keys(window, cx);
    }

    /// Forgets the key: the languages it spoke have a voice of this computer
    /// again.
    fn forget_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.changing_key = false;
        self.account = Account::Unknown;
        self.recordings.clear();
        self.home.update(cx, |home, cx| {
            home.set_key("", cx);
            home.change(
                |settings| {
                    for language in Language::ALL {
                        if settings.voice_for(language) == Voice::ElevenLabs {
                            settings.speaks_with(language, Voice::Computer);
                        }
                    }
                },
                cx,
            );
        });
        self.anew_with_keys(window, cx);
    }

    /// Whether the field of the key takes the place of the voices.
    fn asks_key(&self, cx: &App) -> bool {
        self.need == Need::Account && (self.changing_key || self.home.read(cx).key.is_empty())
    }

    fn offered(&self, id: &str) -> Option<&Offered> {
        match &self.account {
            Account::Known(voices) => voices.iter().find(|voice| voice.id == id),
            _ => None,
        }
    }

    /// The voices there are to choose from.
    fn rows(&self, cx: &App) -> Vec<Row> {
        let l = self.home.read(cx).language();
        let french = self.speaks == Language::French;
        let known = |choice: Choice, group| {
            choice.known().map(|known| Row {
                name: known.name.into(),
                about: known.about(l).into(),
                choice,
                group,
            })
        };
        let first = |at: usize, name| (french && at == 0).then_some(name);
        match self.need {
            Need::Computer => {
                let own = l.pick("French from France", "Français de France");
                let accent = l.pick("French with an accent", "Français avec un accent");
                (0..FRANCE.len())
                    .filter(|_| french)
                    .filter_map(|at| known(Choice::France(at), first(at, own)))
                    .chain(
                        (0..LIGHT.len()).filter_map(|at| known(Choice::Light(at), first(at, accent))),
                    )
                    .collect()
            }
            Need::Card => (0..NATURAL.len())
                .filter_map(|at| known(Choice::Natural(at), None))
                .collect(),
            Need::Account => match &self.account {
                Account::Known(voices) => voices
                    .iter()
                    .map(|voice| Row {
                        name: voice.name.clone().into(),
                        about: about_offered(voice, l),
                        choice: Choice::ElevenLabs(voice.id.clone()),
                        group: None,
                    })
                    .collect(),
                _ => Vec::new(),
            },
        }
    }

    fn chosen(&self, rows: &[Row], cx: &App) -> Option<usize> {
        let chosen = Choice::of(&self.home.read(cx).settings, self.speaks);
        rows.iter().position(|row| row.choice == chosen)
    }

    /// Whether the voices of the list can be chosen, and not only heard.
    fn can_choose(&self, cx: &App) -> bool {
        self.need != Need::Card || self.home.read(cx).shown.card
    }

    fn choose(&mut self, choice: Choice, cx: &mut Context<Self>) {
        if self.can_choose(cx) {
            let speaks = self.speaks;
            self.home.update(cx, |home, cx| home.choose(choice, speaks, cx));
        }
    }

    /// The recording of a voice: `None` when there is none to be had.
    fn can_hear(&self, choice: &Choice, language: Language) -> bool {
        match choice {
            Choice::ElevenLabs(id) => match self.recordings.get(id) {
                Some(recording) => recording.is_some(),
                None => self.offered(id).is_some_and(|voice| voice.preview.is_some()),
            },
            known => known.known().is_some_and(|known| samples::has(known.name, language)),
        }
    }

    /// Has a voice heard, or stops it.
    fn press(&mut self, choice: &Choice, language: Language, cx: &mut Context<Self>) {
        let was = self.playing.as_ref().is_some_and(|playing| playing.is(choice, language));
        self.hush(cx);
        // The agent is talking: it isn't talked over.
        if was || self.home.read(cx).shown.view.status == Status::Speaking {
            return;
        }
        let Choice::ElevenLabs(id) = choice else {
            let sample = choice.known().and_then(|known| samples::of(known.name, language));
            if let Some(sample) = sample {
                self.play(choice.clone(), language, sample, cx);
            }
            return;
        };
        if let Some(recording) = self.recordings.get(id) {
            if let Some(sample) = recording.clone() {
                self.play(choice.clone(), language, sample, cx);
            }
            return;
        }
        let Some(address) = self.offered(id).and_then(|voice| voice.preview.clone()) else {
            return;
        };
        let (id, choice) = (id.clone(), choice.clone());
        self.awaited = Some(id.clone());
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_executor()
                .spawn(async move { samples::at(&address) })
                .await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                this.recordings.insert(id.clone(), found.clone());
                // Something else may have been asked for since.
                if this.awaited.as_ref() == Some(&id) {
                    this.awaited = None;
                    if let Some(sample) = found {
                        this.play(choice, language, sample, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn play(&mut self, choice: Choice, language: Language, sample: Sample, cx: &mut Context<Self>) {
        self.home.read(cx).tell(Command::Hear {
            samples: sample.sound.clone(),
            rate: sample.rate,
        });
        let long = Duration::from_secs_f32(sample.long());
        let until = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(long).await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                this.playing = None;
                cx.notify();
            });
        });
        self.playing = Some(Playing {
            choice,
            language,
            sample,
            since: Instant::now(),
            held: None,
            _until: until,
        });
        cx.notify();
    }

    fn hush(&mut self, cx: &mut Context<Self>) {
        self.awaited = None;
        if self.playing.take().is_some() {
            self.home.read(cx).tell(Command::Hush);
        }
        cx.notify();
    }

    /// Scrolls to the row at `at`, in a list that is `tall`, when it is out
    /// of it.
    fn reveal(&self, rows: &[Row], at: usize, tall: f32) {
        let labels = rows[..=at].iter().filter(|row| row.group.is_some()).count() as f32;
        let top = AROUND + at as f32 * ROW + labels * GlideList::LABEL;
        // What the row is among is seen with it.
        let over = if rows[at].group.is_some() { GlideList::LABEL } else { 0. };
        let offset = self.scroll.offset();
        let y = scrolled(f32::from(offset.y), top - over, top + ROW, tall);
        self.scroll.set_offset(point(offset.x, px(y)));
    }

    fn on_key(&mut self, event: &KeyDownEvent, tall: f32, cx: &mut Context<Self>) {
        let rows = self.rows(cx);
        if rows.is_empty() || event.keystroke.modifiers.modified() {
            return;
        }
        let last = rows.len() - 1;
        let at = self.pointed.or_else(|| self.chosen(&rows, cx)).unwrap_or(0).min(last);
        let to = match event.keystroke.key.as_str() {
            "down" => (at + 1).min(last),
            "up" => at.saturating_sub(1),
            "home" => 0,
            "end" => last,
            "enter" => {
                self.choose(rows[at].choice.clone(), cx);
                at
            }
            "space" => {
                let speaks = self.speaks;
                self.press(&rows[at].choice, speaks, cx);
                at
            }
            _ => return,
        };
        self.pointed = Some(to);
        self.reveal(&rows, to, tall);
        cx.stop_propagation();
        cx.notify();
    }

    fn play_button(
        &self,
        id: impl Into<ElementId>,
        choice: &Choice,
        language: Language,
        name: &str,
        size: ButtonSize,
        cx: &mut Context<Self>,
    ) -> Button {
        let l = self.home.read(cx).language();
        let playing = self.playing.as_ref().is_some_and(|playing| playing.is(choice, language));
        let awaited = matches!(choice, Choice::ElevenLabs(id) if self.awaited.as_ref() == Some(id));
        let speaking = self.home.read(cx).shown.view.status == Status::Speaking;
        let (does, icon) = if playing {
            (l.pick("Stop", "Arrêter"), IconName::StopFill)
        } else {
            (l.pick("Hear", "Écouter"), IconName::PlayFill)
        };
        let (this, choice) = (cx.entity().downgrade(), choice.clone());
        Button::new(id)
            .icon(icon)
            .icon_size(12.)
            .size(size)
            .busy(awaited)
            .disabled(!playing && (speaking || !self.can_hear(&choice, language)))
            .tooltip(format!("{does} {name}"), None::<SharedString>)
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                let _ = this.update(cx, |this, cx| this.press(&choice, language, cx));
            })
    }

    /// The voice that speaks now, and the button to change it.
    fn current(&self, cx: &mut Context<Self>) -> SettingRow {
        let home = self.home.read(cx);
        let l = home.language();
        let choice = Choice::of(&home.settings, l);
        let name = self.name(&choice);
        let problem = (Need::of(&choice) == Need::Account)
            .then(|| self.problem(cx))
            .flatten();
        let speaks = match (
            choice.knows(Language::English),
            choice.knows(Language::French),
        ) {
            (true, true) => l.pick("English and French", "anglais et français"),
            (true, false) => l.pick("English", "anglais"),
            _ => l.pick("French", "français"),
        };
        let playing = self
            .playing
            .as_ref()
            .filter(|playing| !self.open && playing.is(&choice, l));
        let this = cx.entity().downgrade();
        let controls = div()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(
                self.play_button("hear", &choice, l, &name, ButtonSize::Sm, cx)
                    .variant(ButtonVariant::Ghost)
                    .muted(),
            )
            .child(
                Button::new("change-voice")
                    .label(l.pick("Change", "Changer"))
                    .size(ButtonSize::Sm)
                    .on_click(move |_, _, cx| {
                        let _ = this.update(cx, |this, cx| this.show(cx));
                    }),
            );
        SettingRow::new(
            l.pick("Voice", "Voix"),
            format!("{name}, {speaks}"),
            controls,
        )
        .problem(problem)
        .instead(playing.map(Playing::wave))
        .divided(true)
    }

    fn name(&self, choice: &Choice) -> SharedString {
        match choice {
            Choice::ElevenLabs(id) => self
                .offered(id)
                .map_or("ElevenLabs".into(), |voice| voice.name.clone().into()),
            known => known.known().map(|known| known.name).unwrap_or_default().into(),
        }
    }

    /// Why the voices of the account can't be used.
    fn problem(&self, cx: &App) -> Option<SharedString> {
        let home = self.home.read(cx);
        let l = home.language();
        let why = match &self.account {
            Account::Failed(Failure::Key) => {
                l.pick("ElevenLabs refused the key.", "ElevenLabs a refusé la clé.")
            }
            Account::Failed(Failure::Credits) => {
                l.pick("The account has no credits left.", "Le compte n'a plus de crédits.")
            }
            Account::Failed(Failure::Unreachable) => {
                l.pick("ElevenLabs can't be reached.", "ElevenLabs est injoignable.")
            }
            // In its own words, whatever the user's language.
            Account::Failed(Failure::Other(why)) => {
                let told = l.pick(
                    format!("ElevenLabs answered: {why}"),
                    format!("ElevenLabs a répondu : « {why} »"),
                );
                return Some(told.into());
            }
            _ if home.key_lost => l.pick(
                "The system didn't keep the key: it works until you quit.",
                "Le système n'a pas gardé la clé : elle marche jusqu'à la fermeture.",
            ),
            _ => return None,
        };
        Some(why.into())
    }

    /// What the voices of the tab need, said clearly.
    fn what(&self, l: Language, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        let home = self.home.read(cx);
        let shown = &home.shown;
        let (title, text) = match self.need {
            Need::Computer => (
                l.pick("Runs on any computer", "Marche sur tous les ordinateurs"),
                l.pick(
                    "Free. The voice is made on this computer.",
                    "Gratuit. La voix est faite sur cet ordinateur.",
                ),
            ),
            // A Mac has no card apart: its memory is the one of all it does.
            Need::Card if shown.card && cfg!(target_os = "macos") => (
                l.pick("Your Mac can run it", "Votre Mac convient"),
                l.pick(
                    "Free, and the most natural. Uses 3\u{a0}GB of its memory.",
                    "Gratuit, et le plus naturel. Utilise 3\u{a0}Go de sa mémoire.",
                ),
            ),
            Need::Card if cfg!(target_os = "macos") => (
                l.pick(
                    "Needs an Apple chip and 16\u{a0}GB of memory",
                    "Demande une puce Apple et 16\u{a0}Go de mémoire",
                ),
                l.pick(
                    "This Mac can't run these voices. You can still hear them.",
                    "Ce Mac ne peut pas les faire parler. Vous pouvez quand même les écouter.",
                ),
            ),
            Need::Card if shown.card => (
                l.pick("Your graphics card can run it", "Votre carte graphique convient"),
                l.pick(
                    "Free, and the most natural. Uses 3.5\u{a0}GB of the card's memory.",
                    "Gratuit, et le plus naturel. Utilise 3,5\u{a0}Go de sa mémoire.",
                ),
            ),
            Need::Card => (
                l.pick("Needs a graphics card", "Demande une carte graphique"),
                l.pick(
                    "This computer has none that can run these voices. You can still hear them.",
                    "Cet ordinateur n'en a pas qui convienne. Vous pouvez quand même les écouter.",
                ),
            ),
            Need::Account => (
                l.pick("Paid, with your ElevenLabs account", "Payant, avec votre compte ElevenLabs"),
                l.pick(
                    "Uses its credits. What is said is sent to ElevenLabs.",
                    "Utilise ses crédits. Ce qui est dit est envoyé à ElevenLabs.",
                ),
            ),
        };
        let missing: Vec<Model> = natural_missing(shown);
        let button = match self.need {
            Need::Card if shown.card && !missing.is_empty() => {
                let weight = gigabytes(missing.iter().map(|model| model.size()).sum(), l);
                let coming = getting(shown, &Model::NATURAL).is_some();
                let home = self.home.clone();
                Some(
                    Button::new("get-natural")
                        .label(l.pick(format!("Get, {weight}"), format!("Obtenir, {weight}")))
                        .icon(IconName::DownloadSimple)
                        .variant(ButtonVariant::Primary)
                        .size(ButtonSize::Sm)
                        .busy(coming)
                        .on_click(move |_, _, cx| {
                            home.read(cx).tell(Command::Get(missing.clone()));
                        }),
                )
            }
            Need::Account if !self.asks_key(cx) => {
                let this = cx.entity().downgrade();
                Some(
                    Button::new("change-key")
                        .label(l.pick("Change key", "Changer la clé"))
                        .size(ButtonSize::Sm)
                        .on_click(move |_, window, cx| {
                            let _ = this.update(cx, |this, cx| {
                                this.changing_key = true;
                                this.anew_with_keys(window, cx);
                            });
                        }),
                )
            }
            _ => None,
        };
        div()
            .flex()
            .items_center()
            .gap(px(tokens::SPACE_3))
            .rounded(px(tokens::RADIUS_CARD))
            .bg(colors.inset)
            .px(px(tokens::SPACE_3))
            .py(px(10.))
            .child(Icon::new(self.need.icon()).size(px(20.)).color(colors.ink_2))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(
                        div()
                            .text_size(px(tokens::TEXT_SM))
                            .font_weight(FontWeight::MEDIUM)
                            .child(title),
                    )
                    .child(
                        div()
                            .text_size(px(tokens::TEXT_XS))
                            .line_height(relative(1.4))
                            .text_color(colors.ink_2)
                            .child(text),
                    ),
            )
            .children(button)
            .into_any_element()
    }

    /// How far what was asked for is, or why it didn't come.
    fn downloads(&self, l: Language, cx: &mut Context<Self>) -> Option<AnyElement> {
        let colors = cx.theme().colors();
        let home = self.home.read(cx);
        let small = |color| {
            div()
                .px(px(tokens::SPACE_1))
                .text_size(px(tokens::TEXT_XS))
                .text_color(color)
        };
        if let Some(why) = home.shown.failed_to_get.clone().filter(|_| self.need != Need::Account) {
            return Some(small(colors.red).child(why).into_any_element());
        }
        if self.need != Need::Card {
            return None;
        }
        let (part, whole) = getting(&home.shown, &Model::NATURAL)?;
        let speaks = self.name(&Choice::of(&home.settings, l));
        let (done, whole) = (gigabytes_of(part, whole, l), gigabytes(whole, l));
        let far = l.pick(
            format!("{done} of {whole}. {speaks} keeps speaking until then."),
            format!("{done} sur {whole}. {speaks} continue de parler d'ici là."),
        );
        let far = div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .px(px(tokens::SPACE_1))
            .child(Progress::new("natural-comes", Some(part)).named(far.clone()).color(colors.orange))
            .child(small(colors.ink_2).px_0().child(far));
        Some(rise(far, "natural-comes-in".into(), 0, cx))
    }

    /// The field of the key, in place of the voices.
    fn key_form(&self, l: Language, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        let empty = self.key.read(cx).text().trim().is_empty();
        self.key.update(cx, |field, cx| {
            field.set_placeholder(l.pick("ElevenLabs key", "Clé ElevenLabs"), cx);
        });
        let has_one = !self.home.read(cx).key.is_empty();
        let (this, keeps, forgets) =
            (cx.entity().downgrade(), cx.entity().downgrade(), cx.entity().downgrade());
        let form = div()
            .flex()
            .flex_col()
            .gap(px(tokens::SPACE_3))
            .px(px(tokens::SPACE_1))
            .pt(px(tokens::SPACE_1))
            .child(div().text_color(colors.ink_2).child(l.pick(
                "Your key brings the voices of your account, the ones you cloned included. It stays on this computer.",
                "Votre clé donne les voix de votre compte, dont celles que vous avez clonées. Elle reste sur cet ordinateur.",
            )))
            .child(
                div()
                    .flex()
                    .gap(px(tokens::SPACE_2))
                    .child(div().flex_1().min_w_0().child(
                        PasswordInput::new("key", self.key.clone()).labels(
                            l.pick("Show the key", "Montrer la clé"),
                            l.pick("Hide the key", "Cacher la clé"),
                        ),
                    ))
                    .child(
                        Button::new("connect")
                            .label(l.pick("Connect", "Connecter"))
                            .variant(ButtonVariant::Primary)
                            .size(ButtonSize::Md)
                            .disabled(empty)
                            .on_click(move |_, window, cx| {
                                let _ = this.update(cx, |this, cx| this.connect(window, cx));
                            }),
                    ),
            )
            .when(has_one, |form| {
                form.child(
                    div()
                        .flex()
                        .justify_between()
                        .child(
                            Button::new("keep-key")
                                .label(l.pick("Keep the one I have", "Garder celle que j'ai"))
                                .variant(ButtonVariant::Ghost)
                                .size(ButtonSize::Sm)
                                .on_click(move |_, window, cx| {
                                    let _ = keeps.update(cx, |this, cx| {
                                        this.changing_key = false;
                                        this.anew_with_keys(window, cx);
                                    });
                                }),
                        )
                        .child(
                            Button::new("forget-key")
                                .label(l.pick("Remove the key", "Retirer la clé"))
                                .variant(ButtonVariant::DangerOutline)
                                .size(ButtonSize::Sm)
                                .on_click(move |_, window, cx| {
                                    let _ = forgets.update(cx, |this, cx| this.forget_key(window, cx));
                                }),
                        ),
                )
            });
        rise(form, ("key-form", self.turn).into(), 0, cx)
    }

    /// The languages, one of which the voices of the list speak.
    fn speaks(&self, l: Language, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.entity().downgrade();
        let languages = SegmentedControl::new("speaks", usize::from(self.speaks == Language::French))
            .option(l.pick("English", "Anglais"))
            .option(l.pick("French", "Français"))
            .small()
            .segment_width(px(l.pick(60., 65.)))
            .on_change(move |at, _, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.speaks = Language::ALL[at];
                    this.anew(cx);
                });
            });
        named(l.pick("Voices that speak", "Voix qui parlent"), languages, cx)
    }

    /// A row of the list.
    fn row(&self, at: usize, row: &Row, state: &State, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        let l = self.home.read(cx).language();
        let playing = self.playing.as_ref().filter(|playing| playing.is(&row.choice, self.speaks));
        let (chosen, can) = (state.chosen == Some(at), state.can);
        let coming = (state.wanted.as_ref() == Some(&row.choice)).then_some(state.coming).flatten();
        let about = match coming {
            Some((part, whole)) if self.need == Need::Computer => {
                let whole = whole as f32 / 1e6;
                let done = (part * whole).round();
                l.pick(
                    format!("Downloading, {done} of {} MB", whole.round()),
                    format!("Téléchargement, {done} sur {} Mo", whole.round()),
                )
                .into()
            }
            _ => row.about.clone(),
        };
        let line = div().flex().items_center().h(px(wave::HEIGHT));
        let line = match playing {
            Some(playing) => line.child(playing.wave()),
            None => line.child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(px(tokens::TEXT_XS))
                    .text_color(colors.ink_2)
                    .child(about),
            ),
        };
        let play = self
            .play_button(
                ("hear-voice", at),
                &row.choice,
                self.speaks,
                &row.name,
                ButtonSize::Sm,
                cx,
            )
            // The arrows go through the voices, and Space has one heard.
            .tab_stop(false);
        let mark = match coming {
            Some((part, _)) => Some(
                ProgressRing::new(("voice-comes", at), part)
                    .size(RingSize::Sm)
                    .color(colors.accent)
                    .into_any_element(),
            ),
            None if chosen => {
                let check = div().child(Icon::new(IconName::Check).size(px(14.)).color(colors.ink));
                Some(rise(check, format!("chosen-{}", row.name).into(), 0, cx))
            }
            None => None,
        };
        let (this, choice) = (cx.entity().downgrade(), row.choice.clone());
        let element = div()
            .id(("voice", at))
            .role(Role::RadioButton)
            .aria_label(row.name.clone())
            .aria_description(row.about.clone())
            .aria_toggled(if chosen { Toggled::True } else { Toggled::False })
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(tokens::SPACE_3))
            .h(px(ROW))
            .px(px(tokens::SPACE_2))
            .rounded(px(tokens::RADIUS_CHIP))
            .text_color(colors.ink)
            .when(can, |element| {
                element
                    .cursor_pointer()
                    .active(|style| style.bg(colors.hover_2))
                    .on_click(move |_, _, cx| {
                        let _ = this.update(cx, |this, cx| this.choose(choice.clone(), cx));
                    })
            })
            .child(
                div()
                    .flex_none()
                    // A press on it isn't one on the row.
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(play),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(3.))
                    .child(
                        div()
                            .truncate()
                            .text_size(px(tokens::TEXT_SM))
                            // As tall as its letters, but what goes under
                            // the line isn't cut.
                            .line_height(px(tokens::TEXT_SM + 6.))
                            .my(px(-3.))
                            .when(chosen, |name| name.font_weight(FontWeight::MEDIUM))
                            .child(row.name.clone()),
                    )
                    .child(line),
            )
            .child(languages(&row.choice, l))
            .child(div().flex().flex_none().justify_center().w(px(16.)).children(mark))
            .when(state.ringed == Some(at), |element| {
                element.child(focus::inset_ring(tokens::RADIUS_CHIP, colors.accent))
            });
        let wait = u64::try_from(at.min(9)).unwrap_or_default() * 22;
        rise(element, ("rise", self.turn * 1000 + at).into(), wait, cx)
    }

    /// The voices.
    fn list(&self, tall: f32, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let rows = self.rows(cx);
        let home = self.home.read(cx);
        let l = home.language();
        let wanted = home.wanted(self.speaks).cloned();
        let coming = wanted.as_ref().and_then(|wanted| {
            // Asked for, and not begun yet.
            let waits = || {
                let whole = wanted.needs().iter().map(|model| model.size()).sum();
                home.shown.failed_to_get.is_none().then_some((0., whole))
            };
            getting(&home.shown, wanted.needs()).or_else(waits)
        });
        let chosen = self.chosen(&rows, cx);
        let ringed = focus::shows(&self.keys, window)
            .then(|| self.pointed.or(chosen).unwrap_or(0))
            .filter(|at| *at < rows.len());
        let state = State { chosen, wanted, coming, ringed, can: self.can_choose(cx) };
        let this = cx.entity().downgrade();
        let list = GlideList::new(("voices", self.turn), px(ROW));
        let list = match ringed.or(self.pointed) {
            // The pointer takes it, and it follows the pointer again once the
            // keys are put away.
            Some(at) => list.highlighted(Some(at)).on_point(move |at, window, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.pointed = focus::shows(&this.keys, window).then_some(at);
                    cx.notify();
                });
            }),
            None => list,
        };
        let list = rows.iter().enumerate().fold(list, |list, (at, row)| {
            let list = match row.group {
                Some(group) => list.label(group),
                None => list,
            };
            list.row(("voice-slot", at), self.row(at, row, &state, cx))
        });
        let region = div()
            .id("voices-region")
            .role(Role::RadioGroup)
            .aria_label(l.pick("Voices", "Voix"))
            .track_focus(&self.keys)
            .on_key_down(cx.listener(move |this, event, _, cx| this.on_key(event, tall, cx)))
            .h(px(tall))
            .overflow_y_scroll()
            .child(div().p(px(AROUND)).child(list));
        // The rows' own padding brings their buttons under the words above.
        div()
            .mx(px(-tokens::SPACE_2))
            .h(px(tall))
            .child(ScrollArea::element("voices-area", region).tracking(&self.scroll))
            .into_any_element()
    }

    /// What is in the place of the voices while there are none.
    fn no_voices(&self, tall: f32, l: Language, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        let this = cx.entity().downgrade();
        let region = div()
            .id("no-voices")
            .role(Role::Group)
            .track_focus(&self.keys)
            .h(px(tall))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(tokens::SPACE_3))
            .text_color(colors.ink_2);
        match &self.account {
            Account::Failed(_) => region
                .children(self.problem(cx).map(|why| div().text_color(colors.red).child(why)))
                .child(
                    Button::new("ask-again")
                        .label(l.pick("Try again", "Réessayer"))
                        .size(ButtonSize::Sm)
                        .on_click(move |_, _, cx| {
                            let _ = this.update(cx, |this, cx| {
                                this.ask_account(cx);
                                cx.notify();
                            });
                        }),
                )
                .into_any_element(),
            Account::Known(_) => region
                .child(l.pick("This account has no voices.", "Ce compte n'a pas de voix."))
                .into_any_element(),
            _ => region
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(tokens::SPACE_2))
                        .child(Spinner::new("voices-come").size(px(14.)))
                        .child(l.pick("Loading your voices", "Chargement de vos voix")),
                )
                .into_any_element(),
        }
    }

    /// How the voices of ElevenLabs speak.
    fn manners(&self, l: Language, cx: &mut Context<Self>) -> AnyElement {
        let manner = &self.home.read(cx).settings.manner;
        let selected = MODELS.iter().position(|(id, _)| *id == manner.elevenlabs_model);
        let even = (0..EVEN.len())
            .min_by(|a, b| {
                let far = |at: &usize| (EVEN[*at] - manner.stability).abs();
                far(a).total_cmp(&far(b))
            })
            .unwrap_or_default();
        let (this, that) = (cx.entity().downgrade(), cx.entity().downgrade());
        let model = MODELS
            .iter()
            .fold(
                Select::new("elevenlabs-model", selected.unwrap_or(usize::MAX), px(200.)),
                |select, (_, name)| select.option(*name),
            )
            .on_change(move |at, _, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.change(cx, |settings| settings.manner.elevenlabs_model = MODELS[at].0.into());
                });
            });
        let expression = SegmentedControl::new("stability", even)
            .option(l.pick("Lively", "Vive"))
            .option(l.pick("Balanced", "Équilibrée"))
            .option(l.pick("Even", "Posée"))
            .small()
            .on_change(move |at, _, cx| {
                let _ = that.update(cx, |this, cx| {
                    this.change(cx, |settings| settings.manner.stability = EVEN[at]);
                });
            });
        div()
            .flex()
            .flex_col()
            .gap(px(tokens::SPACE_3))
            .child(named(l.pick("Voice model", "Modèle de voix"), model, cx))
            .child(named("Expression", expression, cx))
            .into_any_element()
    }

    fn dialog(&self, window: &mut Window, cx: &mut Context<Self>) -> Dialog {
        let l = self.home.read(cx).language();
        let tabs = self.tabs(cx);
        let this = cx.entity().downgrade();
        let selected = tabs.iter().position(|need| *need == self.need).unwrap_or_default();
        let control = tabs
            .iter()
            .fold(SegmentedControl::new("needs", selected).fill(), |control, need| {
                control.option(match need {
                    Need::Computer => l.pick("Any computer", "Tout ordinateur"),
                    Need::Card => l.pick("Graphics card", "Carte graphique"),
                    Need::Account => "ElevenLabs",
                })
            })
            .on_change(move |at, window, cx| {
                let need = tabs[at];
                let _ = this.update(cx, |this, cx| {
                    // The arrows go on from tab to tab.
                    let gone = [this.key.focus_handle(cx), this.keys.clone()]
                        .iter()
                        .any(|keys| keys.is_focused(window));
                    this.need = need;
                    this.changing_key = false;
                    if gone {
                        this.anew_with_keys(window, cx);
                    } else {
                        this.anew(cx);
                    }
                });
            });
        let body = div()
            .flex()
            .flex_col()
            .gap(px(tokens::SPACE_3))
            .pb(px(tokens::SPACE_4))
            .child(control)
            .child(self.what(l, cx))
            .children(self.downloads(l, cx));
        let asks_key = self.asks_key(cx);
        let body = if asks_key {
            body.child(self.key_form(l, cx))
        } else {
            let manners = self.need == Need::Account && matches!(self.account, Account::Known(_));
            let most = if manners { LIST - UNDER_LIST } else { LIST };
            let room = f32::from(window.viewport_size().height) - BESIDE_LIST - (LIST - most);
            let tall = room.clamp(LEAST_LIST.min(most), most);
            let empty = self.rows(cx).is_empty();
            body.child(self.speaks(l, cx))
                .child(if empty {
                    self.no_voices(tall, l, cx)
                } else {
                    self.list(tall, window, cx)
                })
                .when(manners, |body| body.child(self.manners(l, cx)))
        };
        let (closes, submits) = (cx.entity().downgrade(), cx.entity().downgrade());
        Dialog::new("choose-voice", self.open)
            .title(l.pick("Choose a voice", "Choisir une voix"))
            .close_label(l.pick("Close", "Fermer"))
            .first_focus(&self.first_keys(cx))
            .on_dismiss(move |_, cx| {
                let _ = closes.update(cx, |this, cx| this.close(cx));
            })
            .on_submit(move |window, cx| {
                let _ = submits.update(cx, |this, cx| this.connect(window, cx));
            })
            .child(body)
    }

    /// The kinds of voices there are: those of a graphics card only where
    /// what they need can be had.
    fn tabs(&self, cx: &App) -> Vec<Need> {
        let card = self.home.read(cx).shown.natural_comes || self.need == Need::Card;
        [Need::Computer, Need::Card, Need::Account]
            .into_iter()
            .filter(|need| *need != Need::Card || card)
            .collect()
    }
}

/// What the rows of the list have in common.
struct State {
    chosen: Option<usize>,
    /// The voice that speaks once it is here, and how far it is.
    wanted: Option<Choice>,
    coming: Option<(f32, u64)>,
    /// The row the keys are on, while that is shown.
    ringed: Option<usize>,
    can: bool,
}

/// Where a list that is `tall`, scrolled to `offset`, goes for what is from
/// `top` to `bottom` in it to be seen whole: nowhere when it is.
fn scrolled(offset: f32, top: f32, bottom: f32, tall: f32) -> f32 {
    // Its top is seen from there on, and its bottom until there.
    let (top, bottom) = (AROUND - top, tall - AROUND - bottom);
    offset.min(bottom).max(top)
}

/// How far what `needs` some of these models is, from 0 to 1, and what all
/// of it weighs.
fn getting(shown: &Shown, needs: &[Model]) -> Option<(f32, u64)> {
    let whole = |models: &[Model]| models.iter().map(|model| model.size()).sum();
    let some = |models: &[Model]| models.iter().any(|model| needs.contains(model));
    match (&shown.getting, shown.downloading) {
        (Some(getting), _) if some(&getting.models) => Some((getting.part, whole(&getting.models))),
        (_, Some(part)) if some(&shown.coming) => Some((part, whole(&shown.coming))),
        _ => None,
    }
}

/// What the voices of a graphics card lack.
fn natural_missing(shown: &Shown) -> Vec<Model> {
    Model::NATURAL
        .into_iter()
        .filter(|model| !shown.there.contains(model))
        .collect()
}

/// `bytes` in gigabytes, as a language writes them.
fn gigabytes(bytes: u64, l: Language) -> String {
    format!("{}\u{a0}{}", gigabytes_of(1., bytes, l), l.pick("GB", "Go"))
}

/// The number of gigabytes a part of `whole` is.
fn gigabytes_of(part: f32, whole: u64, l: Language) -> String {
    let number = format!("{:.1}", f64::from(part) * whole as f64 / 1e9);
    l.pick(number.clone(), number.replace('.', ","))
}

/// What a voice of the account is, in a few words.
fn about_offered(voice: &Offered, l: Language) -> SharedString {
    let own = match voice.category.as_str() {
        "cloned" | "professional" => {
            l.pick("Cloned, from your account", "Clonée, de votre compte")
        }
        _ if voice.about.is_empty() => l.pick("From your account", "De votre compte"),
        _ => return voice.about.clone().into(),
    };
    own.into()
}

/// The languages a voice speaks.
fn languages(choice: &Choice, l: Language) -> impl IntoElement {
    let named = [
        (Language::English, l.pick("English", "Anglais")),
        (Language::French, l.pick("French", "Français")),
    ];
    div().flex().flex_none().gap(px(tokens::SPACE_1)).children(
        named
            .into_iter()
            .filter(|(language, _)| choice.knows(*language))
            .map(|(_, name)| Tag::new(name).size(TagSize::Sm)),
    )
}

/// A control at the end of a line, after what it is for.
fn named(name: &'static str, control: impl IntoElement, cx: &App) -> AnyElement {
    div()
        .flex()
        .items_center()
        .justify_between()
        .px(px(tokens::SPACE_1))
        .child(div().text_color(cx.theme().colors().ink_2).child(name))
        .child(control)
        .into_any_element()
}

/// Has `element` come in, rising a little, `wait` milliseconds from now.
fn rise(element: impl Styled + IntoElement + 'static, id: ElementId, wait: u64, cx: &App) -> AnyElement {
    const TAKES: u64 = 260;
    const CURVE: CubicBezier = CubicBezier { x1: 0.2, y1: 0.8, x2: 0.2, y2: 1. };
    if cx.theme().reduced_motion() {
        return element.into_any_element();
    }
    let whole = (wait + TAKES) as f32;
    element
        .relative()
        .with_animation(id, Animation::new(Duration::from_millis(wait + TAKES)), move |element, part| {
            let come = CURVE.ease((part * whole - wait as f32) / TAKES as f32);
            element.opacity(come).top(px(6. * (1. - come)))
        })
        .into_any_element()
}

impl Render for Picker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .child(self.current(cx))
            .child(self.dialog(window, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use conversation::engine::Getting;

    #[test]
    fn the_list_scrolls_only_to_a_row_that_is_out_of_it() {
        let (first, eighth) = ((4., 50.), (326., 372.));
        assert_eq!(scrolled(0., first.0, first.1, 336.), 0.);
        // Below: up to its bottom, and no further.
        assert_eq!(scrolled(0., eighth.0, eighth.1, 336.), 336. - 4. - 372.);
        // Above: down to its top.
        assert_eq!(scrolled(-100., first.0, first.1, 336.), 0.);
        assert_eq!(scrolled(-100., eighth.0, eighth.1, 336.), -100.);
        // One that doesn't fit is seen from its top.
        assert_eq!(scrolled(0., 40., 90., 30.), -36.);
    }

    #[test]
    fn what_comes_is_told_by_what_needs_it() {
        let mut shown = Shown::default();
        assert_eq!(getting(&shown, &Model::NATURAL), None);
        shown.getting = Some(Getting { models: vec![Model::French], part: 0.5 });
        assert_eq!(getting(&shown, &Model::NATURAL), None);
        assert_eq!(getting(&shown, &[Model::French]), Some((0.5, Model::French.size())));
        // What the application needs, which the pill downloads.
        shown.downloading = Some(0.25);
        shown.coming = vec![Model::Voice];
        assert_eq!(getting(&shown, &[Model::Voice]), Some((0.25, Model::Voice.size())));
    }

    #[test]
    fn a_weight_is_written_as_the_language_does() {
        assert_eq!(gigabytes(2_370_598_880, Language::English), "2.4\u{a0}GB");
        assert_eq!(gigabytes(2_370_598_880, Language::French), "2,4\u{a0}Go");
        assert_eq!(gigabytes_of(0.38, 2_370_598_880, Language::French), "0,9");
    }

    #[test]
    fn a_voice_of_the_account_says_what_it_is() {
        let offered = |category: &str, about: &str| Offered {
            id: "id".into(),
            name: "Name".into(),
            category: category.into(),
            about: about.into(),
            preview: None,
        };
        let about = |voice: &Offered| about_offered(voice, Language::English).to_string();
        assert_eq!(about(&offered("cloned", "male")), "Cloned, from your account");
        assert_eq!(about(&offered("premade", "female, young")), "female, young");
        assert_eq!(about(&offered("premade", "")), "From your account");
    }
}
