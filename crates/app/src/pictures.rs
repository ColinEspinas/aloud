//! Pictures of the application in the states that matter, for its look to
//! be checked with no microphone, voice or agent.

use crate::{
    home::Home, native::Screen, overlay::Overlay, pill::Pill, preferences::Preferences,
};
use agents::Ask;
use conversation::{
    Line, Settings, Status, View,
    engine::{Agent, Pointer, Shown},
    settings::Voice,
    talk::By,
};
use fndn::Mode;
use gpui::{
    AppContext as _, AsyncApp, Bounds, QuitMode, Render, WindowBackgroundAppearance, WindowBounds,
    WindowHandle, WindowOptions, point, px, size,
};
use screen::{
    machine::{Area, Point as Spot},
    marks::{Color, Mark, Shape},
};
use serde_json::json;
use speech::{Language, models::Model};
use std::{
    path::{Path, PathBuf},
    time::Duration,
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
                if let Err(error) = all(&folder, cx).await {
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
    for (name, language, mode, states) in [
        ("first", Language::English, Mode::Light, [known(false, false); 3]),
        (
            "halfway",
            Language::French,
            Mode::Dark,
            [known(true, true), known(false, true), known(false, false)],
        ),
        ("done", Language::English, Mode::Light, [known(true, true); 3]),
    ] {
        cx.update(|cx| fndn::Theme::set_mode(mode, cx));
        let window = cx
            .update(|cx| {
                cx.open_window(options(560., 560.), |_, cx| {
                    cx.new(|_| Permissions::still(PathBuf::new(), language, false, states))
                })
            })
            .await?;
        write(&folder.join(format!("permissions-{name}.png")), window, cx).await?;
    }
    Ok(())
}

async fn all(folder: &Path, cx: &mut AsyncApp) -> anyhow::Result<()> {
    std::fs::create_dir_all(folder)?;
    list(folder, cx).await?;
    over_the_screen(folder, cx).await?;
    permissions(folder, cx).await?;

    for (name, language, mode, shown) in pills() {
        let mut settings = Settings::default();
        settings.manner.language = language;
        settings.theme = theme(mode);
        cx.update(|cx| fndn::Theme::set_mode(mode, cx));
        let home = cx.new(|_| Home::still(settings, shown));
        let window = cx
            .update(|cx| {
                cx.open_window(options(400., 520.), |window, cx| {
                    cx.new(|cx| Pill::new(home, window, cx))
                })
            })
            .await?;
        write(&folder.join(name), window, cx).await?;
    }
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
        for page in 1..=2 {
            cx.background_executor().timer(SETTLE).await;
            let any: gpui::AnyWindowHandle = window.into();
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
        write(&folder.join(name), window, cx).await?;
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

/// The windows as the user has them, on their screen for a few seconds, with
/// nothing that listens nor acts.
pub fn live(seconds: u64) {
    gpui_platform::application()
        .with_assets(fndn::Assets)
        .run(move |cx| {
            fndn::init(cx);
            cx.set_quit_mode(QuitMode::Explicit);
            let pointer = |at, moves, presses| {
                Some(Pointer {
                    at,
                    over: Duration::from_millis(500),
                    moves,
                    presses,
                })
            };
            let shown = Shown {
                view: View {
                    status: Status::Working,
                    ..View::default()
                },
                agent: Agent::Ready,
                doing: Some("Pressing “Notifications”".into()),
                marks: marks(),
                pointer: pointer(Spot { x: 300, y: 300 }, 1, 0),
                ..Shown::default()
            };
            let home = cx.new(|_| Home::still(Settings::default(), shown));
            crate::overlay::open(&home, cx);
            crate::pill::open(home.clone(), cx);
            cx.spawn(async move |cx| {
                let wait = |cx: &AsyncApp, share: f32| {
                    cx.background_executor()
                        .timer(Duration::from_secs(seconds).mul_f32(share))
                };
                wait(cx, 0.4).await;
                let went = pointer(Spot { x: 900, y: 420 }, 2, 0);
                home.update(cx, |home, cx| {
                    home.shown.pointer = went;
                    home.shown.view.status = Status::Listening;
                    cx.notify();
                });
                wait(cx, 0.3).await;
                home.update(cx, |home, cx| {
                    home.shown.pointer = None;
                    home.shown.marks.clear();
                    cx.notify();
                });
                wait(cx, 0.3).await;
                cx.update(|cx| cx.quit());
            })
            .detach();
        });
}

fn marks() -> Vec<Mark> {
    let area = |x, y, width, height| Area {
        x,
        y,
        width,
        height,
    };
    [
        (Shape::Circle(area(180, 160, 110, 34)), "The button is here", Color::Orange),
        (Shape::Box(area(420, 150, 240, 60)), "", Color::Blue),
        (Shape::Highlight(area(180, 330, 320, 22)), "", Color::Yellow),
        (Shape::Arrow(area(760, 170, 60, 30)), "Then press this one", Color::Red),
        (
            Shape::Note(Some(area(520, 330, 120, 22))),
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

/// What the agent draws, over a page.
async fn over_the_screen(folder: &Path, cx: &mut AsyncApp) -> anyhow::Result<()> {
    let marks = marks();
    let whole = Area {
        x: 0,
        y: 0,
        width: 1000,
        height: 600,
    };
    let screen = Screen {
        whole,
        free: whole,
        scale: 1.,
    };
    let home = cx.new(|_| Home::still(Settings::default(), Shown::default()));
    let window = cx
        .update(|cx| {
            cx.open_window(options(1000., 600.), move |_, cx| {
                cx.new(move |_| Overlay::new(home, screen).still(Spot { x: 610, y: 230 }, marks))
            })
        })
        .await?;
    write(&folder.join("overlay.png"), window, cx).await
}

fn pills() -> Vec<(&'static str, Language, Mode, Shown)> {
    let ready = |status: Status, lines: Vec<Line>| Shown {
        view: View {
            status,
            lines,
            ..View::default()
        },
        agent: Agent::Ready,
        ..Shown::default()
    };
    let mut running = Line::new(By::Tool, "Run `cargo test`");
    running.going = true;
    let talk = vec![
        Line::new(By::User, "What is failing in the parser?"),
        Line::new(By::Agent, "Let me run its tests."),
        Line::new(By::Tool, "Read parser.rs"),
        running,
    ];
    let french = vec![
        Line::new(By::User, "Ajoute une note sur la réunion de demain."),
        Line::new(By::Agent, "Je l'ajoute à vos notes."),
    ];
    let mut asking = ready(Status::Asking, french);
    asking.view.asked = Some((
        Ask {
            tool: "Write `notes.md`".into(),
            input: json!({ "file_path": "C:\\Users\\me\\Documents\\notes.md" }),
            kind: "edit".into(),
        },
        true,
    ));
    let command = "cd my_dir && ".to_string() + &"cargo test --package parser && ".repeat(24) + "echo done";
    let mut running_a_command = ready(Status::Asking, talk[..2].to_vec());
    running_a_command.view.asked = Some((
        Ask {
            tool: command.clone(),
            input: json!({ "command": command, "description": "Run the parser's tests" }),
            kind: "execute".into(),
        },
        false,
    ));
    let mut answered = talk[..2].to_vec();
    answered.push(Line::new(
        By::Agent,
        "Two tests fail. This is the fix:\n```rust\nlet end = text.len();\n```\nShall I apply it?",
    ));
    answered.push(Line::new(By::Notice, "ElevenLabs can't be reached. The voice of this computer speaks for now."));
    let mut hearing = Line::new(
        By::User,
        "Can you open the settings of this page and turn the notifications off",
    );
    hearing.going = true;
    let mut doing = ready(Status::Working, talk);
    doing.doing = Some("Pressing “Notifications”".into());
    let mut saying = ready(Status::Speaking, answered);
    saying.saying = Some("Two tests fail. This is the fix.".into());
    let mut noted = ready(Status::Muted, Vec::new());
    noted.marks = vec![Mark {
        id: 1,
        shape: Shape::Note(None),
        text: "Flour, 200 g\nEggs, 3\nMilk, half a litre".into(),
        color: Color::Orange,
    }];
    vec![
        ("listening-en-light.png", Language::English, Mode::Light, ready(Status::Listening, Vec::new())),
        ("hearing-en-dark.png", Language::English, Mode::Dark, ready(Status::Hearing, vec![hearing])),
        ("working-en-light.png", Language::English, Mode::Light, doing),
        ("speaking-en-dark.png", Language::English, Mode::Dark, saying),
        ("note-fr-light.png", Language::French, Mode::Light, noted),
        ("asking-fr-light.png", Language::French, Mode::Light, asking),
        ("command-en-dark.png", Language::English, Mode::Dark, running_a_command),
        (
            "install-en-dark.png",
            Language::English,
            Mode::Dark,
            Shown {
                agent: Agent::Missing,
                missing: Model::needed(false).to_vec(),
                ..Shown::default()
            },
        ),
        (
            "terms-fr-light.png",
            Language::French,
            Mode::Light,
            Shown {
                agent: Agent::Ready,
                missing: Model::needed(true).to_vec(),
                ..Shown::default()
            },
        ),
        (
            "download-fr-light.png",
            Language::French,
            Mode::Light,
            Shown {
                agent: Agent::Ready,
                missing: Model::needed(true).to_vec(),
                coming: Model::needed(true).to_vec(),
                downloading: Some(0.4),
                ..Shown::default()
            },
        ),
    ]
}
