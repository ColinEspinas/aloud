//! Pictures of the application in the states that matter, for its look to
//! be checked with no microphone, voice or agent.

#[cfg(windows)]
mod drag;
mod edges;
mod film;
#[cfg(target_os = "macos")]
mod held;
mod voices;
mod writing;

#[cfg(windows)]
pub use drag::tried as dragged;

pub use voices::tried as chosen;
pub use writing::tried as written;

use crate::{
    ball::{Says, Seat},
    home::Home,
    native::Screen,
    orb::{Cast, Mood, Orb},
    overlay::{Overlay, Told},
    preferences::Preferences,
};
use agents::Ask;
use conversation::{
    Settings, Status,
    engine::{Agent, Pointer, Shown},
    settings::{Orb as Kind, Voice},
    writing::Written,
};
use fndn::{ActiveTheme as _, Mode};
use gpui::{
    App, AppContext as _, AsyncApp, Bounds, Context, Entity, IntoElement, ParentElement as _, QuitMode,
    Render, Styled as _, Window, WindowBackgroundAppearance, WindowBounds, WindowHandle,
    WindowOptions, canvas, div, point, px, size,
};
use screen::{
    machine::{Area, Point as Spot},
    marks::{Color, Mark, Shape},
    quiet::Quiet,
};
use serde_json::json;
use speech::Language;
use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    rc::Rc,
    time::{Duration, Instant},
};

/// What the window has to settle its size and draw.
const SETTLE: Duration = Duration::from_millis(500);

pub fn take(folder: PathBuf) {
    gpui_platform::application()
        .with_assets(fndn::Assets)
        .run(move |cx| {
            fndn::init(cx);
            // Between two pictures, no window is open.
            cx.set_quit_mode(QuitMode::Explicit);
            cx.spawn(async move |cx| {
                let only = std::env::args().skip_while(|argument| argument != "--pictures").nth(2);
                let taken = match only.as_deref() {
                    Some("voices") => voices::all(&folder, cx).await,
                    _ => all(&folder, cx).await,
                };
                if let Err(error) = taken {
                    log::error!("pictures: {error:#}");
                }
                cx.update(|cx| cx.quit());
            })
            .detach();
        });
}

/// The list of a select, open, with the pointer on one of its rows.
async fn list(folder: &Path, cx: &mut AsyncApp) -> anyhow::Result<()> {
    use gpui::{Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput};
    let mut settings = Settings::default();
    settings.manner.speaker = 7;
    let home = cx.new(|_| Home::still(settings, Shown::default()));
    let window = cx
        .update(|cx| {
            cx.open_window(options(640., 900.), |window, cx| {
                cx.new(|cx| Preferences::new(home, window, cx))
            })
        })
        .await?;
    cx.background_executor().timer(SETTLE).await;
    let wide = window.update(cx, |_, window, _| window.viewport_size().width)?;
    let trigger = point(wide / 2. + px(140.), px(175.));
    let any: gpui::AnyWindowHandle = window.into();
    let send = |event: PlatformInput, cx: &mut AsyncApp| {
        any.update(cx, |_, window, cx| {
            // A hidden window isn't drawn by itself.
            window.draw(cx).clear(cx);
            window.dispatch_event(event, cx);
            window.simulate_next_frame(cx);
            window.refresh();
            window.draw(cx).clear(cx);
        })
    };
    let moved = |position| {
        PlatformInput::MouseMove(MouseMoveEvent {
            position,
            pressed_button: None,
            modifiers: Modifiers::default(),
        })
    };
    send(moved(trigger), cx)?;
    send(
        PlatformInput::MouseDown(MouseDownEvent {
            button: MouseButton::Left,
            position: trigger,
            modifiers: Modifiers::default(),
            click_count: 1,
            first_mouse: false,
        }),
        cx,
    )?;
    send(
        PlatformInput::MouseUp(MouseUpEvent {
            button: MouseButton::Left,
            position: trigger,
            modifiers: Modifiers::default(),
            click_count: 1,
        }),
        cx,
    )?;
    cx.background_executor().timer(SETTLE).await;
    // From the first row to the eighth.
    for row in [0, 1, 2, 3, 4, 5, 6, 7, 7, 7, 7] {
        let below = 22. + 4. + 30. * (row as f32 + 0.5);
        send(moved(point(trigger.x, trigger.y + px(below))), cx)?;
        cx.background_executor().timer(Duration::from_millis(60)).await;
    }
    write(&folder.join("list.png"), window, cx).await
}

/// What a Mac asks the user, at its first start and halfway.
async fn permissions(folder: &Path, cx: &mut AsyncApp) -> anyhow::Result<()> {
    use crate::permissions::{Known, Permissions};
    let known = |allowed, asked| Known { allowed, asked };
    let pictures = [
        ("first", Language::English, Mode::Light, [known(false, false); 3]),
        (
            "halfway",
            Language::French,
            Mode::Dark,
            [known(true, true), known(false, true), known(false, false)],
        ),
        ("done", Language::English, Mode::Light, [known(true, true); 3]),
    ];
    for (name, language, mode, states) in pictures {
        cx.update(|cx| fndn::Theme::set_mode(mode, cx));
        let window = cx
            .update(move |cx| {
                cx.open_window(options(560., 560.), move |_, cx| {
                    cx.new(move |_| Permissions::still(PathBuf::new(), language, false, states))
                })
            })
            .await?;
        // Windows gives one that isn't shown a size of its own.
        window.update(cx, |_, window, _| window.resize(size(px(560.), px(560.))))?;
        write(&folder.join(format!("permissions-{name}.png")), window, cx).await?;
    }
    Ok(())
}

/// The four companions in each of their moods, small as in the pill and
/// larger.
struct Companions(Rc<RefCell<Vec<Orb>>>);

const MOODS: [Mood; 10] = [
    Mood::Waits,
    Mood::Listens,
    Mood::Thinks,
    Mood::Works,
    Mood::Speaks,
    Mood::Asks,
    Mood::Pleased,
    Mood::Tidies,
    Mood::Wrong,
    Mood::Sleeps,
];

impl Companions {
    fn new() -> Self {
        let kinds = [Kind::Drop, Kind::Veil, Kind::Mochi, Kind::Nebula];
        let all = kinds.iter().flat_map(|kind| MOODS.map(|mood| (*kind, mood)));
        let start = Instant::now();
        let all = all.map(|(kind, mood)| {
            let mut orb = Orb::new(kind);
            for frame in 0..150 {
                match frame {
                    0 => orb.feels(Mood::Waits),
                    80 => orb.feels(mood),
                    _ => {}
                }
                orb.hears(0.5, 0.5);
                orb.lives(start + Duration::from_millis(16) * frame);
            }
            orb
        });
        Self(Rc::new(RefCell::new(all.collect())))
    }
}

impl Render for Companions {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let orbs = self.0.clone();
        let paint = move |_, (), window: &mut Window, cx: &mut App| {
            for (at, orb) in orbs.borrow_mut().iter_mut().enumerate() {
                let (row, column) = ((at / MOODS.len()) as f32, (at % MOODS.len()) as f32);
                let x = 60. + 110. * column;
                for (y, across) in [(56., 56.), (130., 28.)] {
                    let middle = point(px(x), px(y + 170. * row));
                    orb.paint(Cast { middle, across, pull: (0., 0.), opacity: 1. }, window, cx);
                }
            }
        };
        div().size_full().bg(cx.theme().colors().canvas).child(canvas(|_, _, _| {}, paint).size_full())
    }
}

async fn all(folder: &Path, cx: &mut AsyncApp) -> anyhow::Result<()> {
    std::fs::create_dir_all(folder)?;
    let only = |part: &str| std::env::args().any(|argument| argument == part);
    if only("--edges") {
        return edges::all(folder, cx).await;
    }
    if only("--voices") {
        return voices::all(folder, cx).await;
    }
    writing::all(folder, cx).await?;
    if only("--writing") {
        return Ok(());
    }
    voices::all(folder, cx).await?;
    for (name, mode) in [("companions-light.png", Mode::Light), ("companions-dark.png", Mode::Dark)] {
        cx.update(|cx| fndn::Theme::set_mode(mode, cx));
        let window = cx
            .update(|cx| cx.open_window(options(1110., 680.), |_, cx| cx.new(|_| Companions::new())))
            .await?;
        write(&folder.join(name), window, cx).await?;
    }
    list(folder, cx).await?;
    over_the_screen(folder, cx).await?;
    permissions(folder, cx).await?;
    costs(folder, cx).await?;

    film::all(folder, cx).await?;
    edges::all(folder, cx).await?;
    for (name, language, mode, voice) in [
        ("settings-en.png", Language::English, Mode::Light, Voice::Computer),
        ("settings-fr.png", Language::French, Mode::Dark, Voice::Computer),
    ] {
        let mut settings = Settings {
            voice,
            theme: theme(mode),
            ..Settings::default()
        };
        settings.manner.language = language;
        cx.update(|cx| fndn::Theme::set_mode(mode, cx));
        let home = cx.new(|_| {
            Home::still(
                settings,
                Shown {
                    agent: Agent::Ready,
                    options: vec![agents::ConfigOption {
                        id: "model".into(),
                        name: "Model".into(),
                        category: Some("model".into()),
                        current: "opus".into(),
                        choices: vec![("opus".into(), "Opus".into())],
                    }],
                    ..Shown::default()
                },
            )
        });
        let window = cx
            .update(|cx| {
                cx.open_window(options(640., 1500.), |window, cx| {
                    cx.new(|cx| Preferences::new(home, window, cx))
                })
            })
            .await?;
        // Its cards further down, a window's height after the other.
        for page in 1..=3 {
            let any: gpui::AnyWindowHandle = window.into();
            // The companions come in as it is drawn.
            for _ in 0..60 {
                cx.background_executor().timer(Duration::from_millis(30)).await;
                any.update(cx, |_, window, cx| {
                    window.refresh();
                    window.draw(cx).clear(cx);
                })?;
            }
            let picture = any.update(cx, |_, window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
                let picture = window.render_to_image();
                window.dispatch_event(
                    gpui::PlatformInput::Scroll(gpui::ScrollEvent {
                        position: point(px(100.), px(100.)),
                        delta: gpui::ScrollDelta::Pixels(point(px(0.), px(-760.))),
                        ..Default::default()
                    }),
                    cx,
                );
                picture
            })??;
            picture.save(folder.join(format!("{page}-{name}")))?;
        }
    }
    Ok(())
}

fn theme(mode: Mode) -> String {
    match mode {
        Mode::Light => "light",
        Mode::Dark => "dark",
    }
    .into()
}

/// Never shown.
fn options(width: f32, height: f32) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            point(px(0.), px(0.)),
            size(px(width), px(height)),
        ))),
        titlebar: None,
        focus: false,
        show: false,
        window_background: WindowBackgroundAppearance::Transparent,
        ..WindowOptions::default()
    }
}

async fn write<V: Render>(
    file: &Path,
    window: WindowHandle<V>,
    cx: &mut AsyncApp,
) -> anyhow::Result<()> {
    cx.background_executor().timer(SETTLE).await;
    // What arrives has: a hidden window isn't drawn again by itself.
    let any: gpui::AnyWindowHandle = window.into();
    any.update(cx, |_, window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    })?;
    window
        .update(cx, |_, window, _| window.render_to_image())??
        .save(file)?;
    window.update(cx, |_, window, _| window.remove_window())?;
    Ok(())
}

/// The windows as the user has them, for a few seconds, with nothing that
/// listens nor acts: the agent works, draws, answers beside things, then all
/// of it leaves.
pub fn live(seconds: u64) {
    gpui_platform::application()
        .with_assets(fndn::Assets)
        .run(move |cx| {
            fndn::init(cx);
            crate::awake::stay(cx);
            #[cfg(target_os = "macos")]
            if let Ok(how) = std::env::var("ALOUD_HELD")
                && seconds > 0
            {
                held::watch(how);
            }
            cx.set_quit_mode(QuitMode::Explicit);
            let home = cx.new(|_| Home::still(Settings::default(), Shown::default()));
            crate::overlay::open(&home, cx);
            crate::pill::open(home.clone(), cx);
            cx.spawn(async move |cx| {
                let told = |home: &Entity<Home>, change: fn(&mut Shown), cx: &mut AsyncApp| {
                    home.update(cx, |home, cx| {
                        change(&mut home.shown);
                        fit(&mut home.shown);
                        cx.notify();
                    });
                };
                let steps: [fn(&mut Shown); 8] = [
                    |shown| {
                        shown.agent = Agent::Ready;
                        shown.view.status = Status::Working;
                        shown.doing = Some("Pressing “Notifications”".into());
                        shown.pointer = Some(goes(300, 300, 1));
                    },
                    |shown| shown.pointer = Some(goes(2900, 900, 2)),
                    // From one screen to the other.
                    |shown| shown.pointer = Some(goes(3800, 500, 3)),
                    // The card opens as the ball comes home.
                    |shown| {
                        let question = json!({ "question": "Delete these two issues for good?" });
                        let ask = Ask { tool: String::new(), input: question, kind: "other".into(), name: String::new() };
                        shown.view.status = Status::Asking;
                        shown.view.asked = Some((ask, false));
                    },
                    |shown| {
                        shown.view.status = Status::Working;
                        shown.view.asked = None;
                        shown.pointer = Some(goes(1500, 700, 4));
                    },
                    |shown| {
                        (shown.pointer, shown.doing) = (None, None);
                        shown.marks = marks();
                    },
                    |shown| {
                        shown.marks.clear();
                        shown.view.status = Status::Speaking;
                        shown.view.written = answered(6000 - 1);
                    },
                    |shown| {
                        shown.view.status = Status::Listening;
                        shown.view.written = None;
                    },
                ];
                let step = Duration::from_secs(seconds) / steps.len() as u32;
                // The bar takes its place first.
                cx.background_executor().timer(Duration::from_secs(1)).await;
                if seconds == 0 {
                    // It only rests, for what that costs to be measured.
                    let rests = |shown: &mut Shown| {
                        shown.agent = Agent::Ready;
                        shown.view.status = Status::Listening;
                    };
                    told(&home, rests, cx);
                    for _ in 0..90 {
                        log::debug!("rests: the pointer is at {:?}", crate::native::pointer());
                        cx.background_executor().timer(Duration::from_secs(1)).await;
                    }
                    return cx.update(|cx| cx.quit());
                }
                for (at, change) in steps.into_iter().enumerate() {
                    log::debug!("step {at}");
                    told(&home, change, cx);
                    cx.background_executor().timer(step).await;
                }
                cx.update(|cx| cx.quit());
            })
            .detach();
        });
}

/// Brings what is for a screen of 3440 by 1440 to the one there is, when it
/// is the only one and is smaller.
fn fit(shown: &mut Shown) {
    let screens = crate::native::screens();
    let [screen] = screens.as_slice() else { return };
    let whole = screen.whole;
    let to = |at: i32, of: i32, side: i32| if side < of { at * side / of } else { at };
    // Those of the second screen, on the only one.
    let across = |x: i32| to(x % 3440, 3440, whole.width).min(whole.width - 60);
    let down = |y: i32| to(y, 1440, whole.height).min(whole.height - 60);
    if let Some(pointer) = &mut shown.pointer {
        pointer.at = Spot { x: across(pointer.at.x), y: down(pointer.at.y) };
    }
    for mark in &mut shown.marks {
        if let Shape::Circle(area)
        | Shape::Box(area)
        | Shape::Highlight(area)
        | Shape::Arrow(area)
        | Shape::Note(Some(area)) = &mut mark.shape
        {
            (area.x, area.y) = (across(area.x), down(area.y));
        }
    }
}

fn goes(x: i32, y: i32, moves: u64) -> Pointer {
    Pointer { at: Spot { x, y }, over: Duration::from_millis(550), onto: None, moves, presses: 0 }
}

/// How long the sheet of a whole screen takes to be drawn, while all of it
/// moves, and once nothing does.
async fn costs(folder: &Path, cx: &mut AsyncApp) -> anyhow::Result<()> {
    let whole = Area { x: 0, y: 0, width: 3440, height: 1439 };
    let screen = Screen { whole, free: whole, scale: 1.25, known: 0 };
    let home = cx.new(|_| Home::still(Settings::default(), Shown::default()));
    let sheet = home.clone();
    let window = cx
        .update(|cx| {
            cx.open_window(options(2752., 1151.), move |_, cx| {
                cx.new(move |_| Overlay::alone(sheet, screen))
            })
        })
        .await?;
    cx.background_executor().timer(SETTLE).await;
    let any: gpui::AnyWindowHandle = window.into();
    let start = Instant::now();
    let shown = Told { marks: marks(), ..Told::default() };
    let mut costs = String::new();
    for (name, told, from) in [
        ("marks drawn and words that come", shown.clone(), 0u64),
        ("all of it there", shown, 6000),
        ("all of it leaves", Told::default(), 7000),
    ] {
        let mut took = Vec::new();
        let frames = if from == 7000 { 40 } else { 600 };
        for frame in 0..frames {
            let now = start + Duration::from_millis(from) + Duration::from_micros(6100 * frame);
            window.update(cx, |over, window, cx| over.lives(&told, now, window, cx))?;
            let begun = Instant::now();
            any.update(cx, |_, window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
            })?;
            took.push(begun.elapsed().as_secs_f32() * 1000.);
        }
        took.sort_by(f32::total_cmp);
        let at = |share: f32| took[((took.len() - 1) as f32 * share) as usize];
        costs += &format!(
            "{name}: {:.2} ms a frame, {:.2} for the slowest in a hundred, {:.2} at most\n",
            at(0.5),
            at(0.99),
            at(1.)
        );
    }
    window.update(cx, |_, window, _| window.remove_window())?;
    std::fs::write(folder.join("costs.txt"), costs)?;
    Ok(())
}

fn marks() -> Vec<Mark> {
    let area = |x, y, width, height| Area {
        x,
        y,
        width,
        height,
    };
    [
        (Shape::Circle(area(1180, 360, 110, 34)), "The button is here", Color::Orange),
        (Shape::Box(area(1420, 350, 240, 60)), "", Color::Blue),
        (Shape::Highlight(area(1180, 530, 320, 22)), "", Color::Yellow),
        (Shape::Arrow(area(1760, 370, 60, 30)), "Then press this one", Color::Red),
        (
            Shape::Note(Some(area(1520, 730, 120, 22))),
            "Three of the five rows are late. The oldest is from March, and nobody was told of it.",
            Color::Orange,
        ),
    ]
    .into_iter()
    .zip(1..)
    .map(|((shape, text, color), id)| Mark {
        id,
        shape,
        text: text.into(),
        color,
    })
    .collect()
}

/// A page of an application, for what is drawn over it to be over something.
struct Page {
    over: Entity<Overlay>,
}

/// Where its rows are: their top, how high they are, and their titles with
/// how wide those are.
const ROWS: i32 = 118;
const HIGH: i32 = 37;
const TITLES: [(&str, i32); 5] = [
    ("Add retry to webhook delivery", 192),
    ("Usage alerts fire twice for one project", 238),
    ("Dark mode: chart tooltips are unreadable on the usage page", 366),
    ("Invite teammates from the project page", 236),
    ("Keyboard shortcut to switch environments", 262),
];

impl Render for Page {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let colors = theme.colors();
        let at = |x: i32, y: i32| div().absolute().left(px(x as f32)).top(px(y as f32));
        div()
            .relative()
            .size_full()
            .bg(colors.page)
            .font_family(theme.font_family())
            .text_size(px(13.))
            .line_height(px(20.))
            .text_color(colors.ink)
            .children(TITLES.iter().zip(0..).map(|((title, _), row)| {
                let y = ROWS + HIGH * row;
                div()
                    .child(at(0, y - 9).w_full().h(px(1.)).bg(colors.line))
                    .child(at(60, y).text_color(colors.ink_2).child(format!("WEB-{}", 482 - row)))
                    .child(at(130, y).child(*title))
            }))
            .child(
                at(600, 66)
                    .w(px(90.))
                    .h(px(30.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(colors.line_strong)
                    .bg(colors.surface)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child("New issue"),
            )
            .child(div().absolute().inset_0().child(self.over.clone()))
    }
}

fn title(row: usize) -> Area {
    let (x, y) = (130, ROWS + HIGH * row as i32);
    Area { x, y, width: TITLES[row].1, height: 20 }
}

/// What is told from an instant on, in milliseconds.
type Story = Vec<(u64, Told)>;

fn stories() -> Vec<(&'static str, Story, Vec<u64>)> {
    let mark = |id, shape, text: &str| Mark { id, shape, text: text.into(), color: Color::Blue };
    let drawn = vec![
        mark(1, Shape::Circle(Area { x: 600, y: 66, width: 90, height: 30 }), "It starts here"),
        mark(2, Shape::Highlight(title(1)), ""),
        mark(
            3,
            Shape::Arrow(title(3)),
            "**Due yesterday**\nLucas has it. Nobody has touched it since Monday.",
        ),
    ];
    let shows = |marks: &[Mark]| Told { marks: marks.to_vec(), ..Told::default() };
    let answers = vec![
        mark(1, Shape::Note(Some(title(0))), "Waiting for your review, due Friday."),
        mark(2, Shape::Note(Some(title(1))), "The pressing one: due yesterday, Lucas is on it."),
        mark(
            3,
            Shape::Note(Some(title(2))),
            "Then this, if there’s time. [The retry guide](https://example.com) helps.",
        ),
        mark(4, Shape::Note(Some(title(3))), "This one and the tooltips haven’t been started."),
    ];
    let under = |x: i32, y: i32| Told {
        user: Some((x as f32, y as f32)),
        ..shows(&answers)
    };
    let goes = |x, y, moves, presses| Told {
        pointer: Some(Pointer {
            at: Spot { x, y },
            over: Duration::from_millis(550),
            onto: None,
            moves,
            presses,
        }),
        ..Told::default()
    };
    let both = |x, y, moves, marks: &[Mark]| Told { marks: marks.to_vec(), ..goes(x, y, moves, 0) };
    let mut near = answers[..2].to_vec();
    near.push(mark(
        5,
        Shape::Note(Some(Area { x: 130, y: 300, width: 262, height: 20 })),
        "This one can wait: nobody has asked for it since the summer.",
    ));
    vec![
        (
            "marks",
            vec![(0, shows(&drawn)), (5000, Told::default())],
            vec![250, 500, 700, 900, 1120, 1500, 1800, 2300, 2550, 2750, 2900, 4600, 5060, 5110, 5180],
        ),
        (
            "notes",
            (1..=4)
                .map(|count| (900 * (count as u64 - 1), shows(&answers[..count])))
                // On the number of the first one, then on the last.
                .chain([(4600, under(337, 128)), (6000, under(470, 239)), (7400, Told::default())])
                .collect(),
            vec![
                340, 420, 520, 700, 1500, 2150, 2200, 2300, 2500, 4400, 4680, 4760, 5400, 6250, 7000, 7060,
                7440, 7500,
            ],
        ),
        (
            "works",
            vec![
                (0, goes(200, 128, 1, 0)),
                (1500, goes(640, 82, 2, 0)),
                (2300, goes(640, 82, 2, 1)),
                (3000, goes(180, 240, 3, 1)),
                (3200, goes(560, 300, 4, 1)),
                (4400, Told::default()),
            ],
            vec![
                120, 240, 360, 500, 620, 900, 1540, 1600, 1700, 1800, 2310, 2360, 2450, 3150, 3300, 3500, 4460,
                4600,
            ],
        ),
        (
            "answers",
            vec![
                (0, goes(200, 128, 1, 0)),
                // Said before the answer, then during it, and near it.
                (700, both(200, 128, 1, &answers[..1])),
                (1400, shows(&answers[..1])),
                (2600, shows(&near)),
                (6400, both(640, 82, 2, &near)),
                (7600, shows(&near)),
                (9000, Told::default()),
            ],
            vec![
                640, 1200, 1480, 1560, 1640, 1720, 1900, 2560, 3300, 4600, 6040, 6120, 6300, 6700, 7300, 7680, 7760,
                7840, 8400, 9060, 9460, 9600, 9760, 10000,
            ],
        ),
    ]
}

/// What is written meanwhile, in the film with answers: two of them, that come
/// word by word.
fn answered(at: u64) -> Option<Written> {
    let (answer, since, until, text) = match at {
        1400..6000 => (
            1,
            1400,
            6000,
            "Four issues are open. The pressing one is the usage alerts that fire twice: it was due yesterday, and Lucas is on it.",
        ),
        7600..9400 => (2, 7600, 9400, "Done: it’s open, and assigned to you."),
        _ => return None,
    };
    let words = usize::try_from((at - since) / 60).unwrap_or(0) + 1;
    let end = text.match_indices(' ').nth(words).map_or(text.len(), |(end, _)| end);
    let going = end < text.len() && at < until;
    Some(Written { answer, text: text[..end].into(), going, more: 0, since: None })
}

/// What the agent draws, over a page: films of it, a picture for each of some
/// instants, side by side.
async fn over_the_screen(folder: &Path, cx: &mut AsyncApp) -> anyhow::Result<()> {
    const STEP: u64 = 8;
    for mode in [Mode::Light, Mode::Dark] {
        cx.update(|cx| fndn::Theme::set_mode(mode, cx));
        for (name, story, instants) in stories() {
            let writes = name == "answers";
            let (wide, tall) = if writes { (1180, 640) } else { (760, 400) };
            let whole = Area { x: 0, y: 0, width: wide, height: tall };
            let screen = Screen { whole, free: whole, scale: 1., known: 0 };
            let settings = Settings { writes, ..Settings::default() };
            let home = cx.new(|_| Home::still(settings, Shown::default()));
            home.update(cx, |home, _| {
                let under = if mode == Mode::Light { [250; 3] } else { [18; 3] };
                let area = Area { x: 40, y: 320, width: 720, height: 300 };
                home.shown.room = Some(Quiet { area, calm: true, under });
                let mut ball = home.ball.borrow_mut();
                ball.bar_is((wide as f32 / 2., 30.), 28.);
                // There is none: the sheet draws all of the ball.
                ball.bar_is_away(true);
                ball.orb.feels(crate::orb::Mood::Works);
            });
            let over = cx.new(|_| Overlay::alone(home.clone(), screen));
            let page = over.clone();
            let window = cx
                .update(|cx| {
                    cx.open_window(options(wide as f32, tall as f32), move |_, cx| {
                        cx.new(move |_| Page { over: page })
                    })
                })
                .await?;
            cx.background_executor().timer(SETTLE).await;
            let any: gpui::AnyWindowHandle = window.into();
            let start = Instant::now();
            let mut pictures = Vec::new();
            let last = instants.last().copied().unwrap_or_default();
            for at in (0..=last).step_by(STEP as usize) {
                let told = story.iter().rfind(|(from, _)| *from <= at).map(|(_, told)| told);
                let told = told.cloned().unwrap_or_default();
                let now = start + Duration::from_millis(at);
                let shoots = instants.iter().any(|wanted| (at..at + STEP).contains(wanted));
                let picture = any.update(cx, |_, window, cx| {
                    let ball = home.read(cx).ball.clone();
                    ball.borrow_mut().says = Says {
                        text: match told.pointer.map_or(0, |pointer| pointer.moves) {
                            0 => "",
                            1 => "Opening the backlog",
                            2 => "Opening the new issue",
                            _ => "Reading the page",
                        }
                        .into(),
                        shimmers: true,
                        ..Says::default()
                    };
                    let written = home.read(cx).written;
                    let seat = match (written, told.pointer) {
                        (Some((at, across)), _) => Seat::Writing(at, across),
                        (_, Some(pointer)) => Seat::Pointer((pointer.at.x as f32, pointer.at.y as f32)),
                        _ => Seat::Bar,
                    };
                    let follows = matches!(ball.borrow().seat(), Seat::Pointer(_));
                    if !(follows && matches!(seat, Seat::Pointer(_))) {
                        ball.borrow_mut().goes_to(seat, now);
                    }
                    if writes {
                        home.update(cx, |home, _| home.shown.view.written = answered(at));
                    }
                    over.update(cx, |over, cx| over.lives(&told, now, window, cx));
                    window.refresh();
                    window.draw(cx).clear(cx);
                    shoots.then(|| (window.render_to_image(), window.scale_factor()))
                })?;
                if let Some((picture, scale)) = picture {
                    // The window is as large as the system wants it.
                    let side = |points: i32| (points as f32 * scale) as u32;
                    let mut picture = picture?;
                    let page = image::imageops::crop(&mut picture, 0, 0, side(wide), side(tall));
                    pictures.push(page.to_image());
                }
            }
            window.update(cx, |_, window, _| window.remove_window())?;
            let theme = if mode == Mode::Light { "light" } else { "dark" };
            side_by_side(&pictures, if writes { 2 } else { 3 })?.save(folder.join(format!("film-{name}-{theme}.png")))?;
        }
    }
    cx.update(|cx| fndn::Theme::set_mode(Mode::Light, cx));
    Ok(())
}

fn side_by_side(pictures: &[image::RgbaImage], across: u32) -> anyhow::Result<image::RgbaImage> {
    let first = pictures.first().ok_or_else(|| anyhow::anyhow!("no picture was taken"))?;
    let (wide, tall) = (first.width() + 6, first.height() + 6);
    let rows = u32::try_from(pictures.len())?.div_ceil(across);
    let gray = image::Rgba([128, 128, 128, 255]);
    let mut all = image::RgbaImage::from_pixel(wide * across, tall * rows, gray);
    for (picture, at) in pictures.iter().zip(0u32..) {
        let (x, y) = (at % across * wide, at / across * tall);
        image::imageops::replace(&mut all, picture, x.into(), y.into());
    }
    Ok(all)
}
