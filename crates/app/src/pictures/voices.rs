//! The voice in the settings, and the window it is chosen in.

use super::{options, theme, write};
use crate::{
    choice::Choice,
    home::Home,
    preferences::{
        Preferences,
        picker::{Account, Need},
    },
};
use conversation::{
    Settings,
    engine::{Getting, Knows, Other, Shown},
    people::May,
    voice::How,
};
use fndn::{Mode, focus};
use gpui::{
    AppContext as _, AsyncApp, Context, Entity, FocusHandle, InteractiveElement as _, IntoElement,
    KeyDownEvent, KeyUpEvent, Keystroke, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ParentElement as _, PlatformInput, Render, Styled as _, Window, div, point, px, size,
};
use speech::{
    Language,
    models::Model,
    voices::{Failure, elevenlabs::Offered},
};
use std::{
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

/// The user's voice, and those of three others.
fn known() -> Shown {
    let days = |days: u64| SystemTime::now() - Duration::from_secs(days * 24 * 3600);
    let one = |id, name: Option<&str>, may, since| {
        Other { id, name: name.map(Into::into), may, since: days(since), heard: days(0) }
    };
    let people = vec![one(1, Some("Lina"), May::Ask, 0), one(2, Some("Tom"), May::BeNamed, 24), one(3, None, May::Ask, 0)];
    Shown { knows: Knows { how: Some(How::Reading), people, ..Knows::default() }, ..Look::default().shown }
}

/// One picture: what there is, and what the user looks at.
struct Look {
    name: &'static str,
    language: Language,
    mode: Mode,
    /// The window is open on these voices.
    need: Option<Need>,
    /// The voice heard, and how much of it was.
    playing: Option<(Choice, f32)>,
    /// The voice asked for, that isn't here yet.
    wanted: Option<Choice>,
    /// The row the keys are on.
    pointed: Option<usize>,
    account: Account,
    height: f32,
    shown: Shown,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            name: "",
            language: Language::English,
            mode: Mode::Light,
            need: Some(Need::Computer),
            playing: None,
            wanted: None,
            pointed: None,
            account: Account::Unknown,
            height: 720.,
            shown: Shown {
                there: vec![Model::Voice, Model::French],
                card: true,
                natural_comes: true,
                ..Shown::default()
            },
        }
    }
}

fn offered(name: &str, category: &str) -> Offered {
    Offered {
        id: name.into(),
        name: name.into(),
        category: category.into(),
        about: String::new(),
        preview: Some("https://example.com/voice.mp3".into()),
    }
}

fn looks() -> Vec<Look> {
    let french = || Look { language: Language::French, ..Look::default() };
    let shown = || Look::default().shown;
    let coming = |models: Vec<Model>, part| Some(Getting { models, part });
    let weighs = vec![Model::Natural, Model::NaturalCodec];
    let but_program = || vec![Model::Voice, Model::French, Model::NaturalProgram];
    let account = || Account::Known(vec![
        offered("Charlotte", "premade"),
        offered("George", "premade"),
        offered("My voice", "cloned"),
    ]);
    vec![
        Look { name: "page", need: None, ..Look::default() },
        Look { name: "page-playing", need: None, playing: Some((Choice::Light(0), 0.4)), ..Look::default() },
        Look { name: "known", need: None, height: 460., shown: known(), ..Look::default() },
        Look { name: "knownfr", need: None, height: 480., mode: Mode::Dark, shown: known(), ..french() },
        Look { name: "light", ..Look::default() },
        Look { name: "playing", playing: Some((Choice::Light(1), 0.42)), ..Look::default() },
        Look { name: "keys", pointed: Some(9), ..Look::default() },
        Look { name: "lightfr", ..french() },
        Look { name: "dark", mode: Mode::Dark, ..french() },
        Look {
            name: "fabien",
            wanted: Some(Choice::France(1)),
            shown: Shown {
                there: vec![Model::Voice],
                getting: coming(vec![Model::French], 0.42),
                ..shown()
            },
            ..french()
        },
        Look {
            name: "card",
            need: Some(Need::Card),
            shown: Shown { there: but_program(), ..shown() },
            ..Look::default()
        },
        Look {
            name: "cardfr",
            need: Some(Need::Card),
            shown: Shown { there: but_program(), ..shown() },
            ..french()
        },
        Look {
            name: "getting",
            need: Some(Need::Card),
            wanted: Some(Choice::Natural(0)),
            shown: Shown { there: but_program(), getting: coming(weighs, 0.38), ..shown() },
            ..Look::default()
        },
        Look {
            name: "failed",
            mode: Mode::Dark,
            need: Some(Need::Card),
            shown: Shown {
                there: but_program(),
                failed_to_get: Some("Le téléchargement s'est arrêté.".into()),
                ..shown()
            },
            ..french()
        },
        Look {
            name: "nocard",
            need: Some(Need::Card),
            shown: Shown { card: false, ..shown() },
            ..Look::default()
        },
        Look { name: "eleven", need: Some(Need::Account), ..Look::default() },
        Look { name: "key", need: Some(Need::Account), account: account(), ..Look::default() },
        Look {
            name: "key-dark",
            mode: Mode::Dark,
            need: Some(Need::Account),
            account: account(),
            ..french()
        },
        Look {
            name: "refused",
            need: Some(Need::Account),
            account: Account::Failed(Failure::Key),
            ..Look::default()
        },
        Look { name: "small", height: 460., need: Some(Need::Account), account: account(), ..Look::default() },
    ]
}

pub async fn all(folder: &Path, cx: &mut AsyncApp) -> anyhow::Result<()> {
    for look in looks() {
        let (name, height) = (look.name, look.height);
        let mut settings = Settings { theme: theme(look.mode), ..Settings::default() };
        settings.manner.language = look.language;
        cx.update(|cx| fndn::Theme::set_mode(look.mode, cx));
        let home = cx.new(|_| Home::still(settings, look.shown.clone()));
        let of_page = home.clone();
        let window = cx
            .update(|cx| {
                cx.open_window(options(640., height), |window, cx| {
                    cx.new(|cx| Preferences::new(of_page, window, cx))
                })
            })
            .await?;
        // Windows gives one that isn't shown a size of its own.
        window.update(cx, |_, window, _| window.resize(size(px(640.), px(height))))?;
        cx.background_executor().timer(Duration::from_millis(50)).await;
        window.update(cx, |page, window, cx| {
            // The pointer of the user may be where the window is, and it
            // isn't in the picture.
            let away = MouseMoveEvent {
                position: point(px(-9.), px(-9.)),
                pressed_button: None,
                modifiers: Modifiers::default(),
            };
            window.defer(cx, |window, cx| {
                window.dispatch_event(PlatformInput::MouseMove(away), cx);
            });
            if !look.shown.knows.people.is_empty() {
                page.goes_to_voices(true, window, cx);
            }
            page.picker.update(cx, |picker, cx| {
                home.update(cx, |home, cx| {
                    if !matches!(look.account, Account::Unknown) {
                        home.key = "a key".into();
                    }
                    if let Some(wanted) = look.wanted {
                        home.choose(wanted, look.language, cx);
                    }
                });
                picker.account = look.account;
                picker.still(look.need, look.playing, look.pointed, cx);
            });
        })?;
        // The rows rise as they are drawn, and a hidden window isn't by
        // itself.
        let any: gpui::AnyWindowHandle = window.into();
        for frame in 0..40 {
            cx.background_executor().timer(Duration::from_millis(15)).await;
            // What has the keys is seen once one was pressed.
            if frame == 10 && look.pointed.is_some() {
                let keystroke = Keystroke::parse("end")?;
                let end = KeyDownEvent { keystroke, is_held: false, prefer_character_input: false };
                any.update(cx, |_, window, cx| {
                    window.dispatch_event(PlatformInput::KeyDown(end), cx);
                })?;
            }
            any.update(cx, |_, window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
            })?;
        }
        write(&folder.join(format!("voices-{name}.png")), window, cx).await?;
    }
    Ok(())
}

/// Chooses voices as the user would, with clicks and keys, in a window that
/// isn't shown and with an engine that has no sound, and tells what came of
/// it. The French voices of `folder` are downloaded.
pub fn tried(folder: PathBuf) {
    gpui_platform::application()
        .with_assets(fndn::Assets)
        .run(move |cx| {
            fndn::init(cx);
            cx.set_quit_mode(gpui::QuitMode::Explicit);
            let start = crate::home::Start {
                folder: folder.clone(),
                trying: true,
                silent: true,
                was: crate::updating::Was::default(),
                kept: crate::updating::Kept::of(&folder, true),
            };
            let home = match Home::open(&start, Settings::default(), cx) {
                Ok(home) => home,
                Err(error) => {
                    log::error!("it could not start: {error:#}");
                    return cx.quit();
                }
            };
            cx.spawn(async move |cx| {
                match chooses(&home, &folder, cx).await {
                    Ok(()) => log::info!("all of it works"),
                    Err(error) => log::error!("{error:#}"),
                }
                cx.update(|cx| cx.quit());
            })
            .detach();
        });
}

/// The page of the settings without the window it is in, which is what gives
/// the keyboard from a control to the next.
struct Alone {
    settings: Entity<Preferences>,
    keys: FocusHandle,
}

impl Render for Alone {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let keys = self.keys.clone();
        div()
            .size_full()
            .track_focus(&self.keys)
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                if let Some(forward) = focus::tabbed(event) {
                    focus::cycle(&keys, forward, window, cx);
                    cx.stop_propagation();
                }
            })
            .child(self.settings.clone())
    }
}

/// The window, and the hands of the user.
struct Hands {
    page: gpui::WindowHandle<Alone>,
}

impl Hands {
    async fn open(home: &Entity<Home>, cx: &mut AsyncApp) -> anyhow::Result<Self> {
        let home = home.clone();
        let page = cx
            .update(|cx| {
                cx.open_window(options(640., 720.), |window, cx| {
                    let settings = cx.new(|cx| Preferences::new(home, window, cx));
                    let keys = cx.focus_handle();
                    window.focus(&keys, cx);
                    cx.new(|_| Alone { settings, keys })
                })
            })
            .await?;
        page.update(cx, |_, window, _| window.resize(size(px(640.), px(720.))))?;
        let hands = Self { page };
        hands.wait(300, cx).await?;
        Ok(hands)
    }

    /// Time passes, and the window is drawn all along.
    async fn wait(&self, milliseconds: u64, cx: &mut AsyncApp) -> anyhow::Result<()> {
        let any: gpui::AnyWindowHandle = self.page.into();
        for _ in 0..milliseconds.div_ceil(20) {
            cx.background_executor().timer(Duration::from_millis(20)).await;
            any.update(cx, |_, window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
            })?;
        }
        Ok(())
    }

    async fn send(&self, events: Vec<PlatformInput>, cx: &mut AsyncApp) -> anyhow::Result<()> {
        let any: gpui::AnyWindowHandle = self.page.into();
        for event in events {
            any.update(cx, |_, window, cx| {
                window.draw(cx).clear(cx);
                window.dispatch_event(event, cx);
            })?;
        }
        self.wait(400, cx).await
    }

    async fn point(&self, x: f32, y: f32, cx: &mut AsyncApp) -> anyhow::Result<()> {
        let moved = MouseMoveEvent {
            position: point(px(x), px(y)),
            pressed_button: None,
            modifiers: Modifiers::default(),
        };
        self.send(vec![PlatformInput::MouseMove(moved)], cx).await
    }

    async fn click(&self, x: f32, y: f32, cx: &mut AsyncApp) -> anyhow::Result<()> {
        let (position, button) = (point(px(x), px(y)), MouseButton::Left);
        let modifiers = Modifiers::default();
        let events = vec![
            PlatformInput::MouseMove(MouseMoveEvent { position, pressed_button: None, modifiers }),
            PlatformInput::MouseDown(MouseDownEvent {
                button,
                position,
                modifiers,
                click_count: 1,
                first_mouse: false,
            }),
            PlatformInput::MouseUp(MouseUpEvent { button, position, modifiers, click_count: 1 }),
        ];
        self.send(events, cx).await
    }

    async fn key(&self, key: &'static str, cx: &mut AsyncApp) -> anyhow::Result<()> {
        let keystroke = Keystroke::parse(key)?;
        let down = KeyDownEvent {
            keystroke: keystroke.clone(),
            is_held: false,
            prefer_character_input: false,
        };
        let events = vec![PlatformInput::KeyDown(down), PlatformInput::KeyUp(KeyUpEvent { keystroke })];
        self.send(events, cx).await
    }

    fn sees(&self, what: &str, wanted: &str, cx: &mut AsyncApp) -> anyhow::Result<()> {
        let seen = self.page.update(cx, |page, _, cx| page.settings.read(cx).picker.read(cx).told(cx))?;
        log::info!("{what}: {seen}");
        anyhow::ensure!(seen == wanted, "{what}: {seen}, and not {wanted}");
        Ok(())
    }
}

async fn chooses(home: &Entity<Home>, folder: &Path, cx: &mut AsyncApp) -> anyhow::Result<()> {
    // Where things are, as the pictures have them.
    const CHANGE: (f32, f32) = (570., 87.);
    const PLAY: f32 = 134.;
    const NAME: f32 = 250.;
    const FRENCH: (f32, f32) = (487., 258.);
    let line = |at: usize| 310. + 45.6 * at as f32;
    let speaker = |cx: &mut AsyncApp| {
        cx.read_entity(home, |home, _| {
            Language::ALL.map(|l| Choice::of(&home.settings, l).known().map_or("", |known| known.name))
        })
    };
    let hands = Hands::open(home, cx).await?;
    hands.sees("closed", "closed", cx)?;
    hands.click(CHANGE.0, CHANGE.1, cx).await?;
    hands.sees("“Change” pressed", "Computer English", cx)?;
    // A voice is heard, stopped, heard to its end; another takes its place.
    hands.click(PLAY, line(1), cx).await?;
    hands.sees("the second heard", "Computer English, Lily is heard", cx)?;
    hands.click(PLAY, line(1), cx).await?;
    hands.sees("pressed again", "Computer English", cx)?;
    hands.click(PLAY, line(1), cx).await?;
    hands.click(PLAY, line(2), cx).await?;
    hands.sees("then the third", "Computer English, Jessica is heard", cx)?;
    anyhow::ensure!(speaker(cx)[0] == "Sarah", "hearing one isn't choosing it");
    hands.wait(5500, cx).await?;
    hands.sees("its end", "Computer English", cx)?;
    // The pointer chooses.
    hands.click(NAME, line(3), cx).await?;
    // Where no voice is there yet, it comes first.
    let asked = std::time::Instant::now();
    while speaker(cx)[0] != "Olivia" && asked.elapsed() < Duration::from_secs(120) {
        hands.wait(100, cx).await?;
    }
    anyhow::ensure!(speaker(cx) == ["Olivia", "Estelle"], "a row chooses: {:?}", speaker(cx));
    // The keys go on from there.
    hands.key("down", cx).await?;
    hands.sees("down", "Computer English, on 4", cx)?;
    hands.key("space", cx).await?;
    hands.sees("space", "Computer English, on 4, Emily is heard", cx)?;
    hands.key("enter", cx).await?;
    anyhow::ensure!(speaker(cx)[0] == "Emily", "Enter chooses");
    hands.key("end", cx).await?;
    hands.key("down", cx).await?;
    hands.sees("end", "Computer English, on 9, Emily is heard", cx)?;
    // The keys go through the controls and come back.
    for _ in 0..4 {
        hands.key("tab", cx).await?;
    }
    hands.key("home", cx).await?;
    hands.sees("around with Tab", "Computer English, on 0", cx)?;
    // In French, one that isn't here: the settings are closed meanwhile.
    hands.click(FRENCH.0, FRENCH.1, cx).await?;
    hands.sees("French", "Computer French", cx)?;
    hands.click(NAME, line(1) + 26., cx).await?;
    let wants = |cx: &mut AsyncApp| {
        cx.read_entity(home, |home, _| (home.wanted(Language::French).cloned(), home.shown.getting.clone()))
    };
    log::info!("Fabien asked for: {:?}", wants(cx));
    anyhow::ensure!(wants(cx).0 == Some(Choice::France(1)), "Fabien is wanted");
    anyhow::ensure!(speaker(cx)[1] == "Estelle", "Estelle speaks until then");
    hands.wait(1500, cx).await?;
    log::info!("a while later: {:?}", wants(cx));
    hands.key("escape", cx).await?;
    hands.sees("Escape", "closed", cx)?;
    hands.page.update(cx, |_, window, _| window.remove_window())?;
    let asked = std::time::Instant::now();
    while speaker(cx)[1] != "Fabien" {
        anyhow::ensure!(asked.elapsed() < Duration::from_secs(240), "{:?}", wants(cx));
        let failed = cx.read_entity(home, |home, _| home.shown.failed_to_get.clone());
        anyhow::ensure!(failed.is_none(), "it didn't come: {failed:?}");
        cx.background_executor().timer(Duration::from_millis(100)).await;
    }
    log::info!("Fabien speaks {:.0?} later, with no window open", asked.elapsed());
    anyhow::ensure!(speaker(cx) == ["Emily", "Fabien"], "the other language is left as it was");
    // Open again: what is chosen is seen, and ElevenLabs asks for its key.
    let hands = Hands::open(home, cx).await?;
    hands.click(CHANGE.0, CHANGE.1, cx).await?;
    hands.key("shift-tab", cx).await?;
    hands.key("shift-tab", cx).await?;
    hands.key("left", cx).await?;
    hands.sees("the arrows, on the tabs", "Account English, asks for a key", cx)?;
    hands.key("right", cx).await?;
    hands.sees("and around", "Computer English", cx)?;
    hands.click(455., 148., cx).await?;
    hands.key("escape", cx).await?;
    hands.sees("Escape, from where the voices were", "closed", cx)?;
    // Opened with the keys while the pointer rests where another voice will
    // be: Enter is for the one that was chosen, until the pointer moves.
    // Escape gives the keys back to “Change”.
    hands.page.update(cx, |_, window, _| window.remove_window())?;
    let hands = Hands::open(home, cx).await?;
    hands.point(NAME, line(2), cx).await?;
    hands.key("tab", cx).await?;
    hands.key("tab", cx).await?;
    hands.key("enter", cx).await?;
    hands.sees("“Change” reached with Tab, and Enter", "Computer English", cx)?;
    hands.key("escape", cx).await?;
    hands.sees("Escape again", "closed", cx)?;
    hands.key("enter", cx).await?;
    hands.sees("and Enter again", "Computer English", cx)?;
    hands.key("enter", cx).await?;
    anyhow::ensure!(speaker(cx)[0] == "Emily", "a pointer that rests chose {}", speaker(cx)[0]);
    hands.point(NAME, line(1) + 4., cx).await?;
    hands.click(NAME, line(1), cx).await?;
    anyhow::ensure!(speaker(cx)[0] != "Emily", "the pointer chooses again");
    hands.page.update(cx, |_, window, _| window.remove_window())?;
    let (offered, card) = cx.read_entity(home, |home, _| (home.shown.natural_comes, home.shown.card));
    log::info!("the voices of a graphics card are offered: {offered}, and can speak here: {card}");
    let hands = Hands::open(home, cx).await?;
    hands.click(CHANGE.0, CHANGE.1, cx).await?;
    write(&folder.join("chosen.png"), hands.page, cx).await?;
    // And on the screen, as the user opens it: a Mac nobody is at.
    #[cfg(target_os = "macos")]
    {
        cx.update(|cx| crate::window::open(home, crate::window::Page::Settings, cx));
        cx.background_executor().timer(Duration::from_secs(2)).await;
        let opened = cx.update(|cx| cx.windows().iter().find_map(|window| window.downcast::<crate::window::Main>()));
        let page = opened.ok_or_else(|| anyhow::anyhow!("the settings didn't open"))?;
        let picker = page.update(cx, |page, _, cx| page.settings.read(cx).picker.clone())?;
        picker.update(cx, |picker, cx| picker.still(Some(Need::Computer), None, None, cx));
        log::info!("on the screen");
        cx.background_executor().timer(Duration::from_secs(5)).await;
    }
    Ok(())
}
