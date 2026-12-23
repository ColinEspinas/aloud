//! What the windows share: the conversation, the settings, and where they
//! are kept.

use crate::{
    ball::{Ball, Decides, Spot},
    choice::Choice,
    native,
    secret::Secret,
    words,
};
use conversation::{
    Command, Engine, Settings,
    engine::{Places, Shown},
    own,
    settings::Place,
};
use fndn::{Mode, Theme};
use futures::{StreamExt as _, channel::mpsc::unbounded};
use gpui::{App, AppContext as _, Context, Entity};
use screen::{
    access::{self, Need},
    key::{self, Key, Press, Watching},
};
use speech::{Language, models::Model};
use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

/// How the application is started.
#[derive(Clone, Debug)]
pub struct Start {
    /// Where it keeps everything.
    pub folder: PathBuf,
    /// A copy for trying: nothing is kept with the system, and the key isn't
    /// watched.
    pub trying: bool,
    /// With neither microphone nor speakers.
    pub silent: bool,
    /// The conversation to go on with, by the id the agent gave it.
    pub resumes: Option<String>,
}

pub struct Home {
    engine: Option<Engine>,
    /// The ball, which the windows draw between them.
    pub ball: Rc<RefCell<Ball>>,
    /// Which seat the ball takes.
    pub decides: RefCell<Decides>,
    /// Where a written answer wants the ball, and how wide, as the sheet it
    /// is on tells.
    pub written: Option<(Spot, f32)>,
    /// Where the agent's pointer is drawn, and when that was told.
    pointer: Option<(Spot, Instant)>,
    pub shown: Shown,
    pub settings: Settings,
    pub key: String,
    secret: Secret,
    file: PathBuf,
    /// The key the user talks with, watched from any program.
    watching: Option<Watching>,
    /// What the application had to tell, in the order it did.
    pub news: Vec<String>,
    /// The last of the settings changed by saying it that these have.
    set: u64,
    /// The key couldn't be kept.
    pub key_lost: bool,
    /// The voices the user chose for each language that aren't here yet: they
    /// speak once they are, whether the settings are still open or not.
    wanted: Vec<(Language, Choice)>,
    /// The pill is put away, and the microphone with it: the key brings it
    /// back, and starting the application again.
    pub hidden: bool,
    /// The pill is held, or was just put back: the key that does so is for it.
    pub held: bool,
    /// The microphone was on when the pill was put away.
    listened: bool,
    /// When the pill, which the user put away, is: once they read how it
    /// comes back. That is told once.
    leaves: Option<Instant>,
    told_how: bool,
    /// The pill is to take the keyboard.
    pub called: bool,
    /// The folder of the settings is gone: the agent works in the user's own.
    pub folder_gone: bool,
    /// How many conversations the user began after the first.
    pub begun: u32,
}

/// The settings kept in `folder`, or those of a first start.
pub fn settings(folder: &Path) -> Settings {
    let file = folder.join(SETTINGS);
    let first = !file.exists();
    let mut settings = Settings::read(&file);
    if first && sys_locale::get_locale().is_some_and(|locale| locale.starts_with("fr")) {
        settings.manner.language = Language::French;
    }
    settings
}

/// The languages the computer is set to, among those it speaks.
fn languages() -> Vec<Language> {
    let of = |locale: String| match locale.get(..2) {
        Some("en") => Some(Language::English),
        Some("fr") => Some(Language::French),
        _ => None,
    };
    sys_locale::get_locales().filter_map(of).collect()
}

pub fn apply_theme(settings: &Settings, cx: &mut App) {
    let mode = match settings.theme.as_str() {
        "light" => Mode::Light,
        "dark" => Mode::Dark,
        _ => Mode::from(cx.window_appearance()),
    };
    Theme::set_mode(mode, cx);
    cx.refresh_windows();
}

const SETTINGS: &str = "settings.json";

/// What a second copy leaves in the folder for the first one to show itself.
pub const DOOR: &str = "show";

/// How long how the pill comes back can be read, before it goes.
const LEAVES: Duration = Duration::from_secs(6);

impl Home {
    pub fn open(
        start: &Start,
        settings: Settings,
        cx: &mut App,
    ) -> anyhow::Result<Entity<Self>> {
        let file = start.folder.join(SETTINGS);
        let secret = Secret::key(!start.trying);
        let key = secret.read();
        let (changed, mut changes) = unbounded();
        let engine = Engine::start(
            settings.clone(),
            key.clone(),
            Places {
                home: start.folder.clone(),
                models: start.folder.join("models"),
                agents: start.folder.join("agents"),
                resumes: start.resumes.clone(),
                voice: (!start.trying).then(|| Arc::new(Secret::voice()) as Arc<_>),
                languages: languages(),
            },
            !start.silent,
            screen::this_computer(),
            move || {
                let _ = changed.unbounded_send(());
            },
        )?;
        let (pressed, mut presses) = unbounded();
        let watching = (!start.trying).then(|| {
            key::watch(move |press| {
                let _ = pressed.unbounded_send(press);
            })
        });
        let home = cx.new(|cx: &mut Context<Self>| {
            cx.spawn(async move |home, cx| {
                while changes.next().await.is_some() {
                    // However many there were, they are shown once.
                    while changes.try_recv().is_ok() {}
                    let read = home.update(cx, |home: &mut Self, cx| {
                        if let Some(engine) = &home.engine {
                            home.shown = engine.shown();
                            if home.shown.starts_again {
                                native::starts_again(cx);
                            }
                            home.follow_what_was_said(cx);
                            home.follow_what_came(cx);
                            cx.notify();
                        }
                    });
                    if read.is_err() {
                        break;
                    }
                }
            })
            .detach();
            cx.spawn(async move |home, cx| {
                while let Some(press) = presses.next().await {
                    let pressed = home.update(cx, |home: &mut Self, cx| home.pressed(press, cx));
                    if pressed.is_err() {
                        break;
                    }
                }
            })
            .detach();
            if let Some(folder) = settings.folder.clone() {
                // One of a network may take long to answer.
                let looked = cx.background_spawn(async move { (!folder.is_dir(), folder) });
                cx.spawn(async move |home, cx| {
                    let (gone, folder) = looked.await;
                    let _ = home.update(cx, |home: &mut Self, cx| {
                        if gone && home.settings.folder.as_ref() == Some(&folder) {
                            home.folder_gone = true;
                            home.news.push(words::folder_gone(
                                &folder.display().to_string(),
                                home.settings.agent().name(),
                                home.language(),
                            ));
                            cx.notify();
                        }
                    });
                })
                .detach();
            }
            Self::with(settings, Some(engine), secret, key, file, watching)
        });
        // One left while nothing ran would be answered for no one.
        let _ = std::fs::remove_file(start.folder.join(DOOR));
        home.update(cx, |home, cx| {
            home.watch_key();
            home.apply_theme(cx);
        });
        Ok(home)
    }

    fn with(
        settings: Settings,
        engine: Option<Engine>,
        secret: Secret,
        key: String,
        file: PathBuf,
        watching: Option<Watching>,
    ) -> Self {
        Self {
            engine,
            ball: Rc::new(RefCell::new(Ball::new(settings.orb))),
            decides: RefCell::default(),
            written: None,
            pointer: None,
            shown: Shown::default(),
            settings,
            key,
            secret,
            file,
            watching,
            news: Vec::new(),
            set: 0,
            key_lost: false,
            wanted: Vec::new(),
            hidden: false,
            held: false,
            listened: false,
            leaves: None,
            told_how: false,
            called: false,
            folder_gone: false,
            begun: 0,
        }
    }

    /// One that only shows what it is given.
    #[cfg(feature = "pictures")]
    pub fn still(settings: Settings, shown: Shown) -> Self {
        let mut home = Self::with(
            settings,
            None,
            Secret::key(false),
            String::new(),
            PathBuf::new(),
            None,
        );
        home.shown = shown;
        home
    }

    /// The same, with what is kept in `folder`.
    #[cfg(feature = "pictures")]
    pub fn still_in(folder: &Path, settings: Settings, shown: Shown) -> Self {
        let mut home = Self::still(settings, shown);
        home.file = folder.join(SETTINGS);
        home
    }

    pub fn language(&self) -> Language {
        self.settings.manner.language
    }

    /// Where everything is kept.
    pub fn folder(&self) -> PathBuf {
        self.file.parent().map(Path::to_path_buf).unwrap_or_default()
    }

    /// Starts a new conversation.
    pub fn begins(&mut self, cx: &mut Context<Self>) {
        self.tell(Command::Anew);
        self.begun += 1;
        cx.notify();
    }

    pub fn tell(&self, command: Command) {
        if let Some(engine) = &self.engine {
            engine.tell(command);
        }
    }

    /// How loud the microphone and the voice are.
    pub fn levels(&self) -> (f32, f32) {
        self.engine.as_ref().map_or((0., 0.), Engine::levels)
    }

    /// Told by the sheet that draws the agent's pointer, each time it does:
    /// the ball goes with it.
    pub fn pointer_is(&mut self, at: Spot, now: Instant) {
        self.pointer = Some((at, now));
    }

    /// Where it is, when a sheet told of it a moment ago.
    pub fn pointer(&self, now: Instant) -> Option<Spot> {
        const FRESH: Duration = Duration::from_millis(120);
        self.pointer
            .filter(|(_, told)| now.saturating_duration_since(*told) < FRESH)
            .map(|(at, _)| at)
    }

    pub fn toggle_microphone(&mut self) {
        // Who listens again wants the pill there.
        self.leaves = None;
        self.tell(Command::Mute(!self.shown.muted));
    }

    /// The user does that with their key.
    fn pressed(&mut self, press: Press, cx: &mut Context<Self>) {
        match press {
            Press::Down => self.tell(Command::Pressing(true)),
            Press::Dropped => self.tell(Command::Pressing(false)),
            Press::Held => {
                // Who talks to it sees that they are heard. It isn't muted any
                // less after.
                if self.hidden || self.leaves.is_some() {
                    self.show(cx);
                }
                self.tell(Command::Held(true));
            }
            Press::LetGo => self.tell(Command::Held(false)),
            Press::Pressed => {
                self.tell(Command::Pressing(false));
                if self.hidden {
                    self.come_back(cx);
                } else {
                    self.leaves = None;
                    self.tell(Command::Quiet);
                }
            }
        }
    }

    /// Whether the answers are written now: among others too, who would hear
    /// them.
    pub fn is_written(&self) -> bool {
        self.settings.writes || self.shown.is_among_others()
    }

    /// Answers in writing from now on, or aloud. A pill put away stays so.
    pub fn writes(&mut self, writes: bool, cx: &mut Context<Self>) {
        self.change(|settings| settings.writes = writes, cx);
    }

    /// The user may change a setting by saying it: these follow.
    fn follow_what_was_said(&mut self, cx: &mut Context<Self>) {
        for (number, values) in std::mem::take(&mut self.shown.set) {
            if number > self.set {
                self.set = number;
                self.change(|settings| *settings = own::changed(settings, &values), cx);
            }
        }
        // Notes are taken once they have said that the others know: they
        // aren't asked again.
        if self.shown.notes.is_some() && !self.settings.told_others {
            self.change(|settings| settings.told_others = true, cx);
        }
    }

    /// The key, as the user's keyboard has it, when there is one and it works.
    pub fn one_key(&self) -> Option<&'static str> {
        let works = self.watching.is_some() && access::has(Need::Acting);
        let name = words::one_key(&self.settings.key, self.language());
        (works && !name.is_empty()).then_some(name)
    }

    /// The user puts the pill away: nothing is heard while it can't be seen.
    /// When no key brings it back, what does is told before it goes.
    pub fn hide(&mut self, cx: &mut Context<Self>) {
        if self.leaves.is_none() {
            self.listened = !self.shown.muted;
        }
        self.tell(Command::Mute(true));
        if self.one_key().is_some() || std::mem::replace(&mut self.told_how, true) {
            self.goes_away(cx);
        } else {
            self.leaves = Some(Instant::now() + LEAVES);
            self.news.push(words::comes_back(self.language()).into());
            cx.notify();
        }
    }

    fn goes_away(&mut self, cx: &mut Context<Self>) {
        (self.hidden, self.leaves) = (true, None);
        let _ = std::fs::remove_file(self.file.with_file_name(DOOR));
        cx.notify();
    }

    /// Has the pill go, once how it comes back was read.
    pub fn leaves(&mut self, now: Instant, cx: &mut Context<Self>) {
        if self.leaves.is_some_and(|at| now >= at) {
            self.goes_away(cx);
        }
    }

    /// Shows the pill, which has something for the user: the microphone
    /// stays off.
    pub fn show(&mut self, cx: &mut Context<Self>) {
        (self.hidden, self.leaves) = (false, None);
        cx.notify();
    }

    /// The user wants the pill again, as it was.
    pub fn come_back(&mut self, cx: &mut Context<Self>) {
        if self.listened {
            self.tell(Command::Mute(false));
        }
        self.show(cx);
    }

    /// Whether the user started the application again to see it.
    pub fn answer_the_door(&mut self, cx: &mut Context<Self>) {
        if std::fs::remove_file(self.file.with_file_name(DOOR)).is_ok() {
            self.is_called(cx);
        }
    }

    /// The user started the application again, or pressed its picture in the
    /// Dock: a pill that was put away comes back, one that is there takes the
    /// keyboard. That is how it is reached without a mouse.
    pub fn is_called(&mut self, cx: &mut Context<Self>) {
        if self.hidden || self.leaves.is_some() {
            self.come_back(cx);
        } else {
            self.called = true;
        }
    }

    /// Changes the settings, keeps them and follows them.
    pub fn change(&mut self, change: impl FnOnce(&mut Settings), cx: &mut Context<Self>) {
        let before = self.settings.clone();
        change(&mut self.settings);
        if self.settings == before {
            return;
        }
        self.keeps();
        self.folder_gone &= before.folder == self.settings.folder;
        if before.theme != self.settings.theme {
            self.apply_theme(cx);
        }
        if before.key != self.settings.key {
            self.watch_key();
        }
        self.ball.borrow_mut().orb.is_made_of(self.settings.orb);
        self.tell(Command::Settings(Box::new(self.settings.clone())));
        cx.notify();
    }

    /// The pill was put there. It is kept later, by `keeps`: that would hold
    /// it up on its way.
    pub fn puts(&mut self, place: Place, screen: &str, cx: &mut Context<Self>) {
        self.settings.puts(place, screen);
        // It may be asked to go elsewhere by saying it.
        self.tell(Command::Settings(Box::new(self.settings.clone())));
        cx.notify();
    }

    /// Keeps the settings.
    pub fn keeps(&self) {
        if self.engine.is_some()
            && let Err(error) = self.settings.write(&self.file)
        {
            log::warn!("settings: they couldn't be kept: {error}");
        }
    }

    /// Has `choice` speak `language`: now when it can, or once what it needs
    /// is downloaded, which this asks for.
    pub fn choose(&mut self, choice: Choice, language: Language, cx: &mut Context<Self>) {
        self.wanted.retain(|(other, _)| *other != language);
        let missing: Vec<Model> = choice
            .needs()
            .iter()
            .copied()
            .filter(|model| !self.shown.there.contains(model))
            .collect();
        if missing.is_empty() {
            self.change(|settings| choice.speaks(language, settings), cx);
        } else {
            self.shown.failed_to_get = None;
            self.wanted.push((language, choice));
            self.tell(Command::Get(missing));
        }
        cx.notify();
    }

    /// The voice the user chose for `language`, while it isn't here yet.
    pub fn wanted(&self, language: Language) -> Option<&Choice> {
        self.wanted
            .iter()
            .find_map(|(of, choice)| (*of == language).then_some(choice))
    }

    /// The voices that waited for what they need speak, once it is here.
    fn follow_what_came(&mut self, cx: &mut Context<Self>) {
        let there = &self.shown.there;
        let (come, wait) = std::mem::take(&mut self.wanted)
            .into_iter()
            .partition(|(_, choice)| choice.needs().iter().all(|model| there.contains(model)));
        self.wanted = wait;
        let come: Vec<(Language, Choice)> = come;
        for (language, choice) in come {
            self.change(|settings| choice.speaks(language, settings), cx);
        }
    }

    pub fn set_key(&mut self, key: &str, cx: &mut Context<Self>) {
        self.key = key.trim().to_string();
        self.key_lost = !self.secret.keep(&self.key);
        self.tell(Command::Key(self.key.clone()));
        cx.notify();
    }

    /// Watches the key of the settings from now on.
    fn watch_key(&self) {
        if let Some(watching) = &self.watching {
            watching.set(Key::named(&self.settings.key));
        }
    }

    pub fn apply_theme(&self, cx: &mut App) {
        apply_theme(&self.settings, cx);
    }
}
