//! The one window, over made-up conversations and meetings: beside the boards
//! it was drawn on, then in what they don't show.

use super::{SETTLE, options, theme};
use crate::{
    home::Home,
    preferences::dialogs::Which,
    window::{Main, Page},
};
use conversation::{
    Command, Settings,
    engine::{Agent, Shown},
    library::{Entry, Library, Of, Who},
    notes::By,
    settings::Listens,
    under_way::{Notes, Peek, Said, Stands, UnderWay, What},
};
use fndn::Mode;
use gpui::{
    AnyWindowHandle, AppContext as _, AsyncApp, KeyDownEvent, KeyUpEvent, Keystroke, Modifiers,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput, ScrollDelta,
    ScrollEvent, WindowHandle, point, px,
};
use jiff::{ToSpan as _, Zoned, civil::Time};
use speech::Language;
use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime},
};
#[cfg(windows)]
use {crate::native::Native, screen::machine::Area};

/// Where the rest is unfolded, in the settings as they open.
const MORE: f32 = 718.;

const OPENING: &str = "20261223-114600";
const INVOICES: &str = "20261223-091200";
const TOWN_HALL: &str = "20261222-093000";
/// Those of the boards.
const ALL: [(&str, Of, i64, &str, &str); 5] = [
    (OPENING, Of::Meeting, 0, "The opening", "L'ouverture"),
    (
        INVOICES,
        Of::Conversation,
        0,
        "The invoices of May",
        "Les factures de mai",
    ),
    (
        "20261222-201500",
        Of::Conversation,
        1,
        "A house for August",
        "Une maison pour août",
    ),
    (
        TOWN_HALL,
        Of::Meeting,
        1,
        "Call with the town hall",
        "Appel avec la mairie",
    ),
    (
        "20261221-101500",
        Of::Meeting,
        2,
        "Lecture: soil and water",
        "Cours : le sol et l'eau",
    ),
];

const NOTES: [&str; 2] = [
    "The opening stays on the 14th if the budget is approved. The answer from the town hall comes on Friday; nothing is ordered before then.\n\n## Decided\n\n- Opening on 14 June, from 6 pm.\n- The chairs are rented, not bought.\n\n## To do\n\n- [ ] Ask the town hall about the budget · you, Friday\n- [ ] Order sixty chairs · Lina, after Friday\n- [ ] Make the poster · nobody yet\n",
    "L'ouverture reste au 14 si le budget est accepté. La mairie répond vendredi ; rien n'est commandé avant.\n\n## Décidé\n\n- Ouverture le 14 juin, à partir de 18 h.\n- Les chaises sont louées, pas achetées.\n\n## À faire\n\n- [ ] Demander à la mairie pour le budget · vous, vendredi\n- [ ] Commander soixante chaises · Lina, après vendredi\n- [ ] Faire l'affiche · personne encore\n",
];
const WROTE: [&str; 2] = [
    "chairs: rent!\nask Tom about the lights\n",
    "chaises : louer !\ndemander à Tom pour les lumières\n",
];
const SAID: [&[(&str, &str, &str)]; 2] = [
    &[
        (
            "11:58",
            "Lina",
            "So we keep the opening on the fourteenth, if the budget goes through.",
        ),
        (
            "12:06",
            "You",
            "It should. I'll have the answer from the town hall on Friday.",
        ),
        (
            "12:13",
            "Lina",
            "Then I'll wait for Friday before I order the chairs.",
        ),
        ("12:19", "Tom?", "I can see to the lights, if someone lends me a ladder."),
        ("12:20", "Voice 3", "And who does the poster?"),
    ],
    &[
        (
            "11:58",
            "Lina",
            "Donc on garde l'ouverture le quatorze, si le budget passe.",
        ),
        (
            "12:06",
            "You",
            "Il devrait. J'aurai la réponse de la mairie vendredi.",
        ),
        (
            "12:13",
            "Lina",
            "Alors j'attends vendredi pour commander les chaises.",
        ),
        (
            "12:19",
            "Tom?",
            "Je peux m'occuper des lumières, si on me prête une échelle.",
        ),
        ("12:20", "Voice 3", "Et qui fait l'affiche ?"),
    ],
];
const TALK: [&[(&str, &str, &str)]; 2] = [
    &[
        ("09:12", "You", "How much did we pay in May?"),
        (
            "09:12",
            "Aloud",
            "**1,284 euros**, in three invoices:\n\n- The printer: 540\n- [The hosting](https://example.org/invoices): 120\n- The lights: 624\n\nThe last one isn't paid yet.",
        ),
        ("09:14", "You", "When is it due?"),
        (
            "09:14",
            "Aloud",
            "On 30 June. Its file is `lights-may.pdf`, in your documents.",
        ),
        ("09:15", "You", "Remind me on the 28th."),
        (
            "09:15",
            "Aloud",
            "Done: I'll tell you on 28 June, in the morning.",
        ),
    ],
    &[
        ("09:12", "You", "Combien avons-nous payé en mai ?"),
        (
            "09:12",
            "Aloud",
            "**1 284 euros**, en trois factures :\n\n- L'imprimeur : 540\n- [L'hébergement](https://example.org/factures) : 120\n- Les lumières : 624\n\nLa dernière n'est pas encore payée.",
        ),
        ("09:14", "You", "Pour quand est-elle ?"),
        (
            "09:14",
            "Aloud",
            "Le 30 juin. Son fichier est `lumieres-mai.pdf`, dans vos documents.",
        ),
        ("09:15", "You", "Rappelez-le-moi le 28."),
        (
            "09:15",
            "Aloud",
            "C'est fait : je vous le dirai le 28 juin au matin.",
        ),
    ],
];

fn at(day: i64, hour: &str) -> anyhow::Result<SystemTime> {
    let day = Zoned::now().checked_sub(day.days())?;
    Ok(day
        .with()
        .time(hour.parse::<Time>()?)
        .build()?
        .timestamp()
        .into())
}

/// A folder for what is kept, with nothing of a picture that wasn't finished.
pub fn kept(folder: &Path, name: &str) -> anyhow::Result<PathBuf> {
    let kept = folder.join(format!("kept-{name}"));
    if kept.exists() {
        fs::remove_dir_all(&kept)?;
    }
    fs::create_dir_all(&kept)?;
    Ok(kept)
}

/// Writes one of before, as the application keeps it.
fn write_one(
    folder: &Path,
    entry: &Entry,
    said: &str,
    notes: Option<(&str, &str)>,
) -> anyhow::Result<()> {
    let place = folder.join("before").join(&entry.id);
    fs::create_dir_all(&place)?;
    fs::write(place.join("about.json"), serde_json::to_vec(entry)?)?;
    fs::write(place.join("said.txt"), said)?;
    if let Some((notes, wrote)) = notes {
        fs::write(place.join("notes.md"), notes)?;
        fs::write(place.join("jotted.txt"), wrote)?;
    }
    Ok(())
}

fn lines(day: i64, said: &[(&str, &str, &str)]) -> anyhow::Result<String> {
    let date = Zoned::now().checked_sub(day.days())?.date();
    let line = |(hour, who, text): &(&str, &str, &str)| {
        format!(
            "{date} {hour}:00  {who}: {}\n",
            text.replace('\n', "\n    ")
        )
    };
    Ok(said.iter().map(line).collect())
}

/// Those of the boards, in the language of `l`.
pub fn write_all(folder: &Path, l: Language) -> anyhow::Result<()> {
    let l = l as usize;
    for (id, of, day, english, french) in ALL {
        let (began, last) = match id {
            OPENING => ("11:46", "12:20"),
            INVOICES => ("09:12", "09:15"),
            TOWN_HALL => ("09:30", "10:05"),
            _ => ("14:30", "15:05"),
        };
        let entry = Entry {
            id: id.into(),
            of,
            title: [english, french][l].into(),
            began: at(day, began)?,
            last: at(day, last)?,
        };
        let said = if of == Of::Meeting { SAID[l] } else { TALK[l] };
        let notes = (of == Of::Meeting).then_some((NOTES[l], WROTE[l]));
        write_one(folder, &entry, &lines(day, said)?, notes)?;
    }
    Ok(())
}

fn under_way(l: Language) -> Vec<UnderWay> {
    let one = |id, what, english: &str, french: &str, far| UnderWay {
        id,
        what,
        name: l.pick(english, french).into(),
        now: String::new(),
        far,
        stands: Stands::Goes,
    };
    let window = l
        .pick("Registration, Firefox", "Inscription, Firefox")
        .into();
    let now = l
        .pick("Writing the doctor's name", "Écrit le nom du médecin")
        .into();
    vec![
        UnderWay {
            now,
            ..one(
                1,
                What::Behind { window },
                "Filling in the form",
                "Remplit le formulaire",
                Some((4, 6)),
            )
        },
        one(
            2,
            What::Watch,
            "When the export is over",
            "Quand l'export est fini",
            None,
        ),
    ]
}

/// What it sees of a window: a page with a few lines.
fn peek() -> Peek {
    let (wide, high) = (640_u32, 400_u32);
    let mut pixels = Vec::with_capacity((wide * high * 4) as usize);
    for y in 0..high {
        for x in 0..wide {
            let line = y > 60 && y % 44 < 24 && (60..580).contains(&x);
            let shade = if y < 36 {
                225
            } else if line {
                236
            } else {
                252
            };
            pixels.extend_from_slice(&[shade, shade, shade, 255]);
        }
    }
    Peek {
        id: 1,
        wide,
        high,
        pixels: pixels.into(),
    }
}

/// What the user looks at.
enum Look {
    Page(Page),
    Said(&'static str),
    Deletes(&'static str),
    Finds(&'static str),
    Dialog(Which),
    /// What it remembers, with a secret written over a line.
    Secret(&'static str),
    Voices,
    /// Those it knows, the user's or not yet.
    Yours(bool),
    /// The settings, with the rest unfolded, that far down.
    More(f32),
    Unfolded,
    Empty,
    Notes,
}

pub async fn all(folder: &Path, cx: &mut AsyncApp) -> anyhow::Result<()> {
    use {Language::*, Mode::*};
    const USUAL: (f32, f32) = (1060., 512.);
    const TALL: (f32, f32) = (1060., 798.);
    let entry = |id: &str| Look::Page(Page::Entry(id.into()));
    let settings = || Look::Page(Page::Settings);
    let looks = vec![
        ("notes-en", English, Light, USUAL, entry(OPENING)),
        ("notes-fr-dark", French, Dark, USUAL, entry(OPENING)),
        ("said-en", English, Light, USUAL, Look::Said(OPENING)),
        ("said-fr-dark", French, Dark, USUAL, Look::Said(OPENING)),
        ("conversation-en", English, Light, USUAL, entry(INVOICES)),
        ("conversation-fr-dark", French, Dark, USUAL, entry(INVOICES)),
        ("search-en", English, Light, USUAL, Look::Finds("chairs")),
        (
            "search-nothing-fr",
            French,
            Light,
            USUAL,
            Look::Finds("bateau"),
        ),
        ("delete-en", English, Light, USUAL, Look::Deletes(OPENING)),
        (
            "under-way-en",
            English,
            Light,
            USUAL,
            Look::Page(Page::UnderWay(1)),
        ),
        ("taking-notes-en", English, Light, USUAL, Look::Notes),
        ("settings-en", English, Light, TALL, settings()),
        ("settings-fr-dark", French, Dark, TALL, settings()),
        ("more-en", English, Light, TALL, Look::More(330.)),
        ("more-fr-dark", French, Dark, TALL, Look::More(2000.)),
        (
            "remembers-en",
            English,
            Light,
            TALL,
            Look::Dialog(Which::Remembers),
        ),
        (
            "remembers-secret-fr",
            French,
            Dark,
            TALL,
            Look::Secret("Mon mot de passe est tournesol"),
        ),
        ("agent-fr", French, Light, TALL, Look::Dialog(Which::Agent)),
        ("voices-en", English, Light, TALL, Look::Voices),
        ("update-side-en", English, Light, USUAL, entry(OPENING)),
        ("update-side-fr-dark", French, Dark, USUAL, entry(OPENING)),
        ("update-settings-en", English, Light, TALL, Look::More(3000.)),
        ("update-settings-fr-dark", French, Dark, TALL, Look::More(3000.)),
        ("yours-en", English, Light, USUAL, Look::Yours(true)),
        ("yours-fr-dark", French, Dark, USUAL, Look::Yours(false)),
        ("empty-en", English, Light, USUAL, Look::Empty),
        // Half of a screen at 100 %, then one at 200 %.
        (
            "small-notes-fr",
            French,
            Light,
            (640., 520.),
            entry(OPENING),
        ),
        (
            "small-side-en",
            English,
            Light,
            (640., 520.),
            Look::Unfolded,
        ),
        ("small-settings-fr", French, Dark, (640., 798.), settings()),
        // A small screen, at 150 and at 200 %.
        ("150-notes-fr", French, Light, (900., 560.), entry(OPENING)),
        ("150-settings-en", English, Dark, (900., 560.), settings()),
        ("200-notes-en", English, Dark, (900., 500.), entry(OPENING)),
        ("200-settings-fr", French, Light, (900., 500.), settings()),
        (
            "least-settings-en",
            English,
            Light,
            (480., 420.),
            settings(),
        ),
        (
            "least-notes-en",
            English,
            Light,
            (480., 420.),
            entry(OPENING),
        ),
    ];
    let only = std::env::args()
        .skip_while(|argument| argument != "--pictures")
        .nth(3);
    for (name, language, mode, size, look) in looks {
        if only.as_deref().is_some_and(|only| !name.contains(only)) {
            continue;
        }
        one(folder, name, (language, mode, size), look, cx).await?;
    }
    if only.as_deref().is_none_or(|only| only == "keys") {
        keys(folder, cx).await?;
    }
    if only.as_deref().is_none_or(|only| only == "names") {
        names(folder, cx).await?;
    }
    if only.as_deref().is_none_or(|only| only == "thousand") {
        a_thousand(folder, cx).await?;
    }
    Ok(())
}

fn settings(language: Language, mode: Mode) -> Settings {
    let mut settings = Settings {
        theme: theme(mode),
        private: vec![language.pick("My bank", "Ma banque").into()],
        style: language
            .pick(
                "Warm and direct, short answers",
                "Chaleureux et direct, réponses courtes",
            )
            .into(),
        ..Settings::default()
    };
    settings.manner.language = language;
    settings
}

fn shown(l: Language) -> Shown {
    let remembers = [
        ("I use Firefox.", "J'utilise Firefox."),
        ("Lina is my sister.", "Lina est ma sœur."),
        ("I live in Nîmes.", "J'habite à Nîmes."),
    ];
    Shown {
        agent: Agent::Ready,
        options: vec![
            agents::ConfigOption {
                id: "model".into(),
                name: "Model".into(),
                category: Some("model".into()),
                current: "opus".into(),
                choices: vec![
                    ("opus".into(), "Opus".into()),
                    ("haiku".into(), "Haiku".into()),
                ],
            },
            agents::ConfigOption {
                id: "effort".into(),
                name: "Effort".into(),
                category: Some("thought_level".into()),
                current: "medium".into(),
                choices: vec![
                    ("low".into(), "Low".into()),
                    ("medium".into(), "Medium".into()),
                ],
            },
        ],
        under_way: under_way(l),
        remembers: remembers
            .map(|(english, french)| l.pick(english, french).to_string())
            .into(),
        ..Shown::default()
    }
}

type Shot = (Language, Mode, (f32, f32));

async fn one(
    folder: &Path,
    name: &str,
    (language, mode, size): Shot,
    look: Look,
    cx: &mut AsyncApp,
) -> anyhow::Result<()> {
    let kept = kept(folder, name)?;
    if !matches!(look, Look::Empty) {
        write_all(&kept, language)?;
    }
    cx.update(|cx| fndn::Theme::set_mode(mode, cx));
    let (mut settings, mut shown) = (settings(language, mode), shown(language));
    match &look {
        Look::Empty => shown.under_way.clear(),
        Look::Yours(true) => shown.knows.how = Some(conversation::voice::How::Talking),
        Look::Page(Page::UnderWay(_)) => shown.peek = Some(peek()),
        // The name it wakes at is beside the choice.
        Look::More(_) if language == Language::English => settings.listens = Listens::Named,
        Look::Notes => {
            let since = SystemTime::now() - Duration::from_secs(761);
            shown.under_way = vec![UnderWay {
                id: 1,
                what: What::Notes { since },
                name: "Taking notes".into(),
                now: String::new(),
                far: None,
                stands: Stands::Goes,
            }];
            let said = |(hour, who, text): &(&str, &str, &str)| {
                anyhow::Ok(Said {
                    at: at(0, hour)?,
                    by: if *who == "You" { By::You } else { By::of(&Who::Other((*who).into())) },
                    text: (*text).into(),
                })
            };
            shown.notes = Some(Notes {
                said: SAID[0].iter().map(said).collect::<Result<_, _>>()?,
                wrote: WROTE[0].lines().map(Into::into).collect(),
                ..Notes::default()
            });
        }
        _ => {}
    }
    let page = match &look {
        Look::Page(page) => page.clone(),
        Look::Said(id) | Look::Deletes(id) => Page::Entry((*id).into()),
        Look::Dialog(_) | Look::Secret(_) | Look::Voices | Look::Yours(_) | Look::More(_) => Page::Settings,
        Look::Notes => Page::UnderWay(1),
        Look::Finds(_) | Look::Unfolded | Look::Empty => Page::Left,
    };
    let hands = Hands::open(&kept, settings, shown, page, size, cx).await?;
    if name.contains("update") {
        let version = updater::Version::read("0.2.0").expect("a version");
        hands.has(crate::updating::Status::Ready(version), cx)?;
    }
    #[cfg(windows)]
    if let Some(percent) = name
        .split('-')
        .next()
        .and_then(|percent| percent.parse::<f32>().ok())
    {
        let scale = percent / 100.;
        let far = |length: f32| (length * scale).round() as i32;
        let area = Area {
            x: 0,
            y: 0,
            width: far(size.0),
            height: far(size.1),
        };
        // The window takes it once nothing holds the application.
        let native = hands.window.update(cx, |_, window, _| Native::of(window))?;
        if let Some(native) = native {
            native.is_drawn_for(scale, area);
        }
    }
    hands.wait(700, cx).await?;
    hands.window.update(cx, |main, _, cx| match &look {
        Look::Said(_) | Look::Deletes(_) => {
            if let Some(entry) = main.entry() {
                let said = matches!(look, Look::Said(_));
                entry.update(cx, |entry, cx| entry.still(said, !said, cx));
            }
        }
        Look::Finds(words) => main.still(Some(words), false, cx),
        Look::Unfolded => main.still(None, true, cx),
        Look::Dialog(which) => {
            main.settings
                .update(cx, |settings, cx| settings.still(Some(*which), cx));
        }
        Look::Secret(_) => {
            main.settings.update(cx, |settings, cx| {
                settings.still(Some(Which::Remembers), cx)
            });
        }
        Look::Yours(_) => {
            main.settings.update(cx, |settings, cx| settings.still_at_voices(true, cx));
        }
        Look::Voices => {
            let picker = main.settings.read(cx).picker.clone();
            let need = crate::preferences::picker::Need::Computer;
            picker.update(cx, |picker, cx| picker.still(Some(need), None, None, cx));
        }
        _ => {}
    })?;
    hands.wait(1400, cx).await?;
    if let Look::Secret(words) = look {
        hands.window.update(cx, |main, _, cx| {
            main.settings
                .update(cx, |settings, cx| settings.writes(1, words, cx));
        })?;
        hands.wait(200, cx).await?;
    }
    if let Look::More(far) = look {
        hands.click(320., MORE, cx).await?;
        hands.scroll(size.0 - 200., 300., far, cx).await?;
        hands.wait(400, cx).await?;
    }
    hands
        .shoot(&folder.join(format!("window-{name}.png")), cx)
        .await?;
    hands.closes(cx)?;
    // What it was made of stays with no picture.
    fs::remove_dir_all(&kept)?;
    Ok(())
}

/// The window, and the hands of the user.
struct Hands {
    window: WindowHandle<Main>,
}

impl Hands {
    async fn open(
        kept: &Path,
        settings: Settings,
        shown: Shown,
        page: Page,
        size: (f32, f32),
        cx: &mut AsyncApp,
    ) -> anyhow::Result<Self> {
        let home = cx.new(|_| Home::still_in(kept, settings, shown));
        let window = cx
            .update(|cx| {
                cx.open_window(options(size.0, size.1), |window, cx| {
                    cx.new(|cx| Main::new(home, page, window, cx))
                })
            })
            .await?;
        // One that is hidden takes the size it wants as it opens.
        window.update(cx, |_, window, _| {
            window.resize(gpui::size(px(size.0), px(size.1)))
        })?;
        Ok(Self { window })
    }

    /// It is how it is with new versions.
    fn has(&self, update: crate::updating::Status, cx: &mut AsyncApp) -> anyhow::Result<()> {
        self.window.update(cx, |main, _, cx| main.home.update(cx, |home, cx| {
            home.update = update;
            cx.notify();
        }))?;
        Ok(())
    }

    /// Time passes, and the window is drawn all along: a hidden one isn't by
    /// itself.
    async fn wait(&self, milliseconds: u64, cx: &mut AsyncApp) -> anyhow::Result<()> {
        let any: AnyWindowHandle = self.window.into();
        for _ in 0..milliseconds.div_ceil(20) {
            cx.background_executor()
                .timer(Duration::from_millis(20))
                .await;
            any.update(cx, |_, window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
            })?;
        }
        Ok(())
    }

    /// How long the window takes to answer `event` and be drawn again.
    fn sends(&self, event: PlatformInput, cx: &mut AsyncApp) -> anyhow::Result<Duration> {
        let any: AnyWindowHandle = self.window.into();
        let began = Instant::now();
        any.update(cx, |_, window, cx| {
            window.dispatch_event(event, cx);
            window.refresh();
            window.draw(cx).clear(cx);
        })?;
        Ok(began.elapsed())
    }

    async fn scroll(
        &self,
        x: f32,
        y: f32,
        far: f32,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<Duration> {
        let position = point(px(x), px(y));
        let moved = MouseMoveEvent {
            position,
            pressed_button: None,
            modifiers: Modifiers::default(),
        };
        self.sends(PlatformInput::MouseMove(moved), cx)?;
        let scrolled = ScrollEvent {
            position,
            delta: ScrollDelta::Pixels(point(px(0.), px(-far))),
            ..ScrollEvent::default()
        };
        self.sends(PlatformInput::Scroll(scrolled), cx)
    }

    async fn click(&self, x: f32, y: f32, cx: &mut AsyncApp) -> anyhow::Result<()> {
        let (position, button, modifiers) =
            (point(px(x), px(y)), MouseButton::Left, Modifiers::default());
        self.sends(
            PlatformInput::MouseMove(MouseMoveEvent {
                position,
                pressed_button: None,
                modifiers,
            }),
            cx,
        )?;
        let down = MouseDownEvent {
            button,
            position,
            modifiers,
            click_count: 1,
            first_mouse: false,
        };
        self.sends(PlatformInput::MouseDown(down), cx)?;
        let up = MouseUpEvent {
            button,
            position,
            modifiers,
            click_count: 1,
        };
        self.sends(PlatformInput::MouseUp(up), cx)?;
        self.wait(300, cx).await
    }

    async fn key(&self, key: &'static str, cx: &mut AsyncApp) -> anyhow::Result<Duration> {
        let keystroke = Keystroke::parse(key)?;
        let down = KeyDownEvent {
            keystroke: keystroke.clone(),
            is_held: false,
            prefer_character_input: false,
        };
        let took = self.sends(PlatformInput::KeyDown(down), cx)?;
        self.sends(PlatformInput::KeyUp(KeyUpEvent { keystroke }), cx)?;
        self.wait(120, cx).await?;
        Ok(took)
    }

    fn page(&self, cx: &mut AsyncApp) -> anyhow::Result<Page> {
        self.window.update(cx, |main, _, _| main.page().clone())
    }

    fn renames(&self, cx: &mut AsyncApp) -> anyhow::Result<bool> {
        self.window.update(cx, |main, _, cx| {
            main.entry()
                .is_some_and(|entry| entry.read(cx).is_renaming())
        })
    }

    /// Someone's name is being changed.
    fn names(&self, cx: &mut AsyncApp) -> anyhow::Result<bool> {
        self.window.update(cx, |main, _, cx| main.entry().is_some_and(|entry| entry.read(cx).is_naming()))
    }

    fn types_name(&self, name: &str, cx: &mut AsyncApp) -> anyhow::Result<()> {
        self.window.update(cx, |main, _, cx| {
            let entry = main.entry().expect("the notes");
            entry.update(cx, |entry, cx| entry.types_name(name, cx));
        })
    }

    /// What the engine was told since.
    fn told(&self, cx: &mut AsyncApp) -> anyhow::Result<Vec<Command>> {
        self.window.update(cx, |main, _, cx| main.home.read(cx).told.take())
    }

    /// It was told of just this name, and does as the engine does.
    async fn does(
        &self,
        kept: &Path,
        (from, to): (&By, Option<By>),
        l: Language,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        let told = self.told(cx)?;
        let just = matches!(&told[..], [Command::Names(id, was, is)] if id == OPENING && was == from && *is == to);
        anyhow::ensure!(just, "it isn't told only that {from:?} is {to:?}: {}", told.len());
        Library::of(kept).calls(OPENING, from, &to.expect("a name"), l)?;
        self.window.update(cx, |main, _, cx| main.home.update(cx, |home, cx| {
            home.shown.renamed += 1;
            cx.notify();
        }))?;
        self.wait(400, cx).await
    }

    async fn shoot(&self, file: &Path, cx: &mut AsyncApp) -> anyhow::Result<()> {
        cx.background_executor().timer(SETTLE).await;
        self.wait(40, cx).await?;
        self.window
            .update(cx, |_, window, _| window.render_to_image())??
            .save(file)?;
        Ok(())
    }

    fn closes(&self, cx: &mut AsyncApp) -> anyhow::Result<()> {
        self.window
            .update(cx, |_, window, _| window.remove_window())
    }
}

/// Goes through the window with the keys alone, and tells what came of it.
pub async fn keys(folder: &Path, cx: &mut AsyncApp) -> anyhow::Result<()> {
    let kept = kept(folder, "keys")?;
    write_all(&kept, Language::English)?;
    cx.update(|cx| fndn::Theme::set_mode(Mode::Light, cx));
    let l = Language::English;
    let hands = Hands::open(
        &kept,
        settings(l, Mode::Light),
        shown(l),
        Page::Left,
        (1060., 700.),
        cx,
    )
    .await?;
    hands.wait(700, cx).await?;
    let on = |id: &str| Page::Entry(id.into());
    // What there is is read from the disk, which a busy machine takes its time
    // for.
    for _ in 0..20 {
        if hands.page(cx)? != Page::Left {
            break;
        }
        hands.wait(200, cx).await?;
    }
    anyhow::ensure!(hands.page(cx)? == on(OPENING), "it opens on the newest");
    // The search, then the two that are under way with what ends each, then
    // the list.
    hands.key("tab", cx).await?;
    hands.shoot(&folder.join("keys-search.png"), cx).await?;
    hands.key("down", cx).await?;
    hands.key("down", cx).await?;
    hands.key("enter", cx).await?;
    hands.wait(300, cx).await?;
    anyhow::ensure!(
        hands.page(cx)? == on(INVOICES),
        "the arrows go from the search to the list: {:?}",
        hands.page(cx)?
    );
    for _ in 0..5 {
        hands.key("tab", cx).await?;
    }
    hands.key("down", cx).await?;
    hands.shoot(&folder.join("keys-list.png"), cx).await?;
    hands.key("enter", cx).await?;
    anyhow::ensure!(
        hands.page(cx)? == on(ALL[2].0),
        "and in the list itself: {:?}",
        hands.page(cx)?
    );
    hands.key("tab", cx).await?;
    hands.key("enter", cx).await?;
    anyhow::ensure!(
        hands.page(cx)? == Page::Settings,
        "the settings are after it: {:?}",
        hands.page(cx)?
    );
    hands.wait(300, cx).await?;
    hands.key("tab", cx).await?;
    hands.shoot(&folder.join("keys-settings.png"), cx).await?;
    // A name is found, and Enter opens it.
    hands.closes(cx)?;
    let hands = Hands::open(
        &kept,
        settings(l, Mode::Light),
        shown(l),
        Page::Settings,
        (1060., 700.),
        cx,
    )
    .await?;
    hands.wait(500, cx).await?;
    hands.key("tab", cx).await?;
    hands
        .window
        .update(cx, |main, _, cx| main.still(Some("august"), false, cx))?;
    hands.wait(600, cx).await?;
    hands.key("enter", cx).await?;
    anyhow::ensure!(
        hands.page(cx)? == on(ALL[2].0),
        "a name written opens it: {:?}",
        hands.page(cx)?
    );
    // Its title is changed in place, and Escape leaves it as it was.
    hands.click(330., 34., cx).await?;
    // The field is as wide as the line: the pointer goes about in it.
    hands.click(620., 34., cx).await?;
    anyhow::ensure!(hands.renames(cx)?, "the pointer goes about in the title");
    hands.shoot(&folder.join("keys-title.png"), cx).await?;
    hands.key("escape", cx).await?;
    anyhow::ensure!(!hands.renames(cx)?, "Escape leaves the title");
    // A task is ticked, and the file has it.
    hands.closes(cx)?;
    let hands = Hands::open(
        &kept,
        settings(l, Mode::Light),
        shown(l),
        on(OPENING),
        (1060., 512.),
        cx,
    )
    .await?;
    hands.wait(700, cx).await?;
    hands.click(290., 293., cx).await?;
    hands.shoot(&folder.join("keys-ticked.png"), cx).await?;
    let notes = fs::read_to_string(kept.join("before").join(OPENING).join("notes.md"))?;
    anyhow::ensure!(
        notes.contains("- [x] Order sixty chairs"),
        "a click ticks the second task:\n{notes}"
    );
    hands.closes(cx)?;
    sees_all(folder, &kept, cx).await?;
    fs::remove_dir_all(&kept)?;
    log::info!("window: the keys and the pointer go through it");
    Ok(())
}

/// Changes who said what in notes that are over, with the pointer then with
/// the keys, and tells what came of it.
async fn names(folder: &Path, cx: &mut AsyncApp) -> anyhow::Result<()> {
    /// Where the names are, and the lines of Tom and of the third voice.
    const NAME: f32 = 328.;
    const TOM: f32 = 178.;
    const THIRD: f32 = 206.;
    for (l, mode, tag) in [(Language::English, Mode::Light, "en"), (Language::French, Mode::Dark, "fr-dark")] {
        let kept = kept(folder, "names")?;
        write_all(&kept, l)?;
        cx.update(|cx| fndn::Theme::set_mode(mode, cx));
        let page = Page::Entry(OPENING.into());
        let hands = Hands::open(&kept, settings(l, mode), shown(l), page, (1060., 512.), cx).await?;
        hands.wait(700, cx).await?;
        hands.window.update(cx, |main, _, cx| {
            main.entry().expect("the notes").update(cx, |entry, cx| entry.still(true, false, cx));
        })?;
        hands.wait(400, cx).await?;
        let shot = |name: &str| folder.join(format!("names-{name}-{tag}.png"));
        // The user's own name isn't pressed, and Escape changes nothing.
        hands.click(NAME, 120., cx).await?;
        anyhow::ensure!(!hands.names(cx)?, "the user is who they are");
        hands.click(NAME, THIRD, cx).await?;
        anyhow::ensure!(hands.names(cx)?, "a press asks who it was");
        hands.shoot(&shot("number"), cx).await?;
        hands.key("escape", cx).await?;
        anyhow::ensure!(!hands.names(cx)?, "Escape leaves it");
        // Nor does a press elsewhere, when nothing was written.
        hands.click(NAME, TOM, cx).await?;
        hands.shoot(&shot("maybe"), cx).await?;
        hands.click(800., 330., cx).await?;
        anyhow::ensure!(!hands.names(cx)? && hands.told(cx)?.is_empty(), "nothing was said of him");
        // What was written is kept, and is everywhere.
        hands.click(NAME, TOM, cx).await?;
        hands.types_name("Milo", cx)?;
        hands.key("enter", cx).await?;
        let (tom, third) = (By::Maybe("Tom".into()), By::Voice(3));
        let is = |name: &str| Some(By::Named(name.into()));
        hands.does(&kept, (&tom, is("Milo")), l, cx).await?;
        hands.click(NAME, THIRD, cx).await?;
        hands.types_name("Nora", cx)?;
        hands.click(800., 330., cx).await?;
        hands.does(&kept, (&third, is("Nora")), l, cx).await?;
        hands.shoot(&shot("after"), cx).await?;
        // One of those who were there: the first of them is Lina.
        hands.click(NAME, THIRD, cx).await?;
        hands.click(NAME + 30., THIRD + 75., cx).await?;
        hands.does(&kept, (&By::Named("Nora".into()), is("Lina")), l, cx).await?;
        // With the keys: from what is read to the names in it, once for each. The
        // second is Milo.
        hands.click(800., 330., cx).await?;
        hands.window.update(cx, |main, window, cx| {
            main.entry().expect("the notes").update(cx, |entry, cx| entry.takes_keys(window, cx));
        })?;
        hands.key("tab", cx).await?;
        hands.key("tab", cx).await?;
        hands.shoot(&shot("keys"), cx).await?;
        hands.key("enter", cx).await?;
        anyhow::ensure!(hands.names(cx)?, "Enter presses it");
        // Around the panel and back to the field, then to "Someone else".
        for key in ["tab", "tab", "tab", "tab", "tab", "enter"] {
            hands.key(key, cx).await?;
        }
        hands.wait(200, cx).await?;
        hands.shoot(&shot("someone-else"), cx).await?;
        let told = hands.told(cx)?;
        let nobody = matches!(&told[..], [Command::Names(_, was, None)] if *was == By::Named("Milo".into()));
        anyhow::ensure!(nobody, "with the keys, it was someone else than Milo: {}", told.len());
        hands.closes(cx)?;
        fs::remove_dir_all(&kept)?;
    }
    log::warn!("window: names are changed with the pointer and with the keys");
    Ok(())
}

/// "See all" leads to the list, also in a window too small to have it beside
/// the page, and from the settings.
async fn sees_all(folder: &Path, kept: &Path, cx: &mut AsyncApp) -> anyhow::Result<()> {
    let l = Language::English;
    for (size, over) in [((640., 520.), true), ((1060., 700.), false)] {
        let hands = Hands::open(kept, settings(l, Mode::Light), shown(l), Page::All, size, cx).await?;
        let unfolded = |cx: &mut AsyncApp| hands.window.update(cx, |main, _, _| main.is_unfolded());
        let goes = |page: Page, cx: &mut AsyncApp| {
            hands.window.update(cx, |main, window, cx| main.goes(page, None, window, cx))
        };
        // A hidden one has the size it was given once it is drawn.
        hands.wait(600, cx).await?;
        hands.window.update(cx, |main, window, cx| main.lists_early(window, cx))?;
        hands.wait(400, cx).await?;
        let page = hands.page(cx)?;
        anyhow::ensure!(matches!(page, Page::Entry(_)), "the newest is beside the list: {page:?}");
        anyhow::ensure!(unfolded(cx)? == over, "the list stays, {size:?}");
        if over {
            hands.shoot(&folder.join("see-all-small.png"), cx).await?;
        }
        goes(Page::Settings, cx)?;
        hands.wait(400, cx).await?;
        anyhow::ensure!(!unfolded(cx)?, "the settings are seen, {size:?}");
        goes(Page::All, cx)?;
        hands.wait(400, cx).await?;
        let page = hands.page(cx)?;
        anyhow::ensure!(matches!(page, Page::Entry(_)), "it leaves the settings: {page:?}");
        anyhow::ensure!(unfolded(cx)? == over, "the list is there again, {size:?}");
        hands.closes(cx)?;
    }
    Ok(())
}

/// A thousand of them, and a conversation of a thousand lines: how long the
/// slowest frame takes as they scroll.
async fn a_thousand(folder: &Path, cx: &mut AsyncApp) -> anyhow::Result<()> {
    let kept = kept(folder, "thousand")?;
    let words = "We could put the chairs along the wall and leave the door free. ".repeat(3);
    let long: Vec<(&str, &str, &str)> = (0..1000)
        .map(|line| {
            (
                "10:00",
                if line % 2 == 0 { "You" } else { "Aloud" },
                words.as_str(),
            )
        })
        .collect();
    let mut earlier = Vec::new();
    for number in 0..1000_i64 {
        let began = at(number / 4, "10:00")?;
        let entry = Entry {
            id: format!("20260101-{number:06}"),
            of: if number % 3 == 0 {
                Of::Meeting
            } else {
                Of::Conversation
            },
            title: format!("The one of number {number}"),
            began,
            last: began,
        };
        let said = lines(number / 4, if number == 0 { &long } else { &long[..6] })?;
        write_one(&kept, &entry, &said, None)?;
        // As many as the engine tells of.
        if earlier.len() < 20 {
            earlier.push(entry);
        }
    }
    let l = Language::English;
    let shown = Shown {
        earlier,
        ..shown(l)
    };
    let opened = Instant::now();
    let hands = Hands::open(
        &kept,
        settings(l, Mode::Light),
        shown,
        Page::Left,
        (1060., 700.),
        cx,
    )
    .await?;
    let how_many = |cx: &mut AsyncApp| hands.window.update(cx, |main, _, cx| main.how_many(cx));
    let first = opened.elapsed();
    anyhow::ensure!(how_many(cx)? >= 20, "the last ones are there at once");
    log::info!("window: the last ones are listed {first:.0?} after it opens");
    while how_many(cx)? < 1000 {
        anyhow::ensure!(
            opened.elapsed() < Duration::from_secs(20),
            "it reads for ever"
        );
        hands.wait(20, cx).await?;
    }
    log::info!(
        "window: a thousand are listed {:.0?} after it opens",
        opened.elapsed()
    );
    hands.wait(800, cx).await?;
    for (what, x) in [("the list", 120.), ("what was said", 700.)] {
        let mut took = Vec::new();
        for turn in 0..240 {
            took.push(
                hands
                    .scroll(x, 400., if turn < 160 { 220. } else { -400. }, cx)
                    .await?,
            );
        }
        took.sort_unstable();
        log::info!(
            "window: {what} scrolls in {:.1?}, {:.1?} for 99 of 100, {:.1?} at most ({})",
            took[took.len() / 2],
            took[took.len() * 99 / 100],
            took[took.len() - 1],
            if cfg!(debug_assertions) {
                "not optimised"
            } else {
                "optimised"
            },
        );
    }
    hands.shoot(&folder.join("window-thousand.png"), cx).await?;
    hands.closes(cx)?;
    fs::remove_dir_all(&kept)?;
    Ok(())
}
