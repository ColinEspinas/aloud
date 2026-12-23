//! What the windows share: the conversation, the settings, and where they
//! are kept.

use crate::{
    ball::{Ball, Decides, Spot},
    secret::Secret,
    shortcut::{Does, Refused, Shortcuts, same},
};
use conversation::{
    Command, Engine, Settings,
    engine::{Places, Shown},
};
use fndn::{Mode, Theme};
use futures::{StreamExt as _, channel::mpsc::unbounded};
use gpui::{App, AppContext as _, Context, Entity};
use speech::Language;
use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    rc::Rc,
    time::{Duration, Instant},
};

/// How the application is started.
#[derive(Clone, Debug)]
pub struct Start {
    /// Where it keeps everything.
    pub folder: PathBuf,
    /// A copy for trying: nothing is kept with the system, and no key is
    /// taken from the keyboard.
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
    shortcuts: Option<Shortcuts>,
    /// Why the shortcuts chosen aren't used, in the order of [`Does`].
    pub refused: [Option<Refused>; 2],
    /// How many times the user had said how they want to be answered.
    switched: u64,
    /// The key couldn't be kept.
    pub key_lost: bool,
    /// The pill is put away, and the microphone with it: the shortcut brings
    /// it back, and starting the application again.
    pub hidden: bool,
    /// The microphone was on when the pill was put away.
    listened: bool,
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

impl Home {
    pub fn open(
        start: &Start,
        settings: Settings,
        cx: &mut App,
    ) -> anyhow::Result<Entity<Self>> {
        let file = start.folder.join(SETTINGS);
        let secret = Secret {
            kept: !start.trying,
        };
        let key = secret.read();
        let (changed, mut changes) = unbounded();
        let engine = Engine::start(
            settings.clone(),
            key.clone(),
            Places {
                models: start.folder.join("models"),
                agents: start.folder.join("agents"),
                resumes: start.resumes.clone(),
            },
            !start.silent,
            screen::this_computer(),
            move || {
                let _ = changed.unbounded_send(());
            },
        )?;
        let (shortcuts, presses) = if start.trying {
            (None, None)
        } else {
            let (shortcuts, presses) = Shortcuts::new();
            (Some(shortcuts), Some(presses))
        };
        let home = cx.new(|cx: &mut Context<Self>| {
            cx.spawn(async move |home, cx| {
                while changes.next().await.is_some() {
                    // However many there were, they are shown once.
                    while changes.try_recv().is_ok() {}
                    let read = home.update(cx, |home: &mut Self, cx| {
                        if let Some(engine) = &home.engine {
                            home.shown = engine.shown();
                            home.follow_what_was_said(cx);
                            cx.notify();
                        }
                    });
                    if read.is_err() {
                        break;
                    }
                }
            })
            .detach();
            if let Some(mut presses) = presses {
                cx.spawn(async move |home, cx| {
                    while let Some(number) = presses.next().await {
                        let pressed = home.update(cx, |home: &mut Self, cx| home.pressed(number, cx));
                        if pressed.is_err() {
                            break;
                        }
                    }
                })
                .detach();
            }
            Self::with(settings, Some(engine), secret, key, file, shortcuts)
        });
        home.update(cx, |home, cx| {
            Does::ALL.into_iter().for_each(|does| home.take_shortcut(does));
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
        shortcuts: Option<Shortcuts>,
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
            shortcuts,
            refused: [None; 2],
            switched: 0,
            key_lost: false,
            hidden: false,
            listened: false,
        }
    }

    /// One that only shows what it is given.
    #[cfg(feature = "pictures")]
    pub fn still(settings: Settings, shown: Shown) -> Self {
        let mut home = Self::with(
            settings,
            None,
            Secret { kept: false },
            String::new(),
            PathBuf::new(),
            None,
        );
        home.shown = shown;
        home
    }

    pub fn language(&self) -> Language {
        self.settings.manner.language
    }

    /// Where everything is kept.
    pub fn folder(&self) -> PathBuf {
        self.file.parent().map(Path::to_path_buf).unwrap_or_default()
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
        self.tell(Command::Mute(!self.shown.muted));
    }

    fn pressed(&mut self, number: u32, cx: &mut Context<Self>) {
        match self.shortcuts.as_ref().and_then(|used| used.does(number)) {
            Some(Does::Microphone) if self.hidden => self.come_back(cx),
            Some(Does::Microphone) => self.toggle_microphone(),
            Some(Does::Writing) => self.writes(!self.settings.writes, cx),
            None => {}
        }
    }

    /// Answers in writing from now on, or aloud. A pill put away stays so.
    pub fn writes(&mut self, writes: bool, cx: &mut Context<Self>) {
        self.change(|settings| settings.writes = writes, cx);
    }

    /// The user may say how they want to be answered: the settings follow.
    fn follow_what_was_said(&mut self, cx: &mut Context<Self>) {
        let (times, writes) = self.shown.switched;
        if std::mem::replace(&mut self.switched, times) != times {
            self.writes(writes, cx);
        }
    }

    /// Puts the pill away: nothing is heard while it can't be seen.
    pub fn hide(&mut self, cx: &mut Context<Self>) {
        self.hidden = true;
        self.listened = !self.shown.muted;
        self.tell(Command::Mute(true));
        let _ = std::fs::remove_file(self.file.with_file_name(DOOR));
        cx.notify();
    }

    /// Shows the pill, which has something for the user: the microphone
    /// stays off.
    pub fn show(&mut self, cx: &mut Context<Self>) {
        self.hidden = false;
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
            self.come_back(cx);
        }
    }

    /// Changes the settings, keeps them and follows them.
    pub fn change(&mut self, change: impl FnOnce(&mut Settings), cx: &mut Context<Self>) {
        let before = self.settings.clone();
        change(&mut self.settings);
        if self.settings == before {
            return;
        }
        if self.engine.is_some()
            && let Err(error) = self.settings.write(&self.file)
        {
            log::warn!("settings: they couldn't be kept: {error}");
        }
        for does in Does::ALL {
            if keys_of(&before, does) != keys_of(&self.settings, does) {
                self.take_shortcut(does);
            }
        }
        if before.theme != self.settings.theme {
            self.apply_theme(cx);
        }
        self.ball.borrow_mut().orb.is_made_of(self.settings.orb);
        self.tell(Command::Settings(Box::new(self.settings.clone())));
        cx.notify();
    }

    pub fn set_key(&mut self, key: &str, cx: &mut Context<Self>) {
        self.key = key.trim().to_string();
        self.key_lost = !self.secret.keep(&self.key);
        self.tell(Command::Key(self.key.clone()));
        cx.notify();
    }

    fn take_shortcut(&mut self, does: Does) {
        let keys = keys_of(&self.settings, does);
        if let Some(shortcuts) = &mut self.shortcuts {
            self.refused[does as usize] = shortcuts.set(does, keys).err();
        }
    }

    /// Uses `keys` for that, unless the other shortcut is the same: the one
    /// there was is then kept.
    pub fn use_shortcut(&mut self, does: Does, keys: &str, cx: &mut Context<Self>) {
        let taken = Does::ALL
            .into_iter()
            .any(|other| other != does && same(keys_of(&self.settings, other), keys));
        if taken {
            self.refused[does as usize] = Some(Refused::Same);
            cx.notify();
            return;
        }
        self.refused[does as usize] = None;
        self.change(
            |settings| match does {
                Does::Microphone => settings.shortcut = keys.into(),
                Does::Writing => settings.writes_shortcut = keys.into(),
            },
            cx,
        );
    }

    pub fn apply_theme(&self, cx: &mut App) {
        apply_theme(&self.settings, cx);
    }
}

fn keys_of(settings: &Settings, does: Does) -> &str {
    match does {
        Does::Microphone => &settings.shortcut,
        Does::Writing => &settings.writes_shortcut,
    }
}
