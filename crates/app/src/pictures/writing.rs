//! What is answered in writing, over what may be under it, and as it comes.

use super::options;
use crate::{
    home::Home,
    native::Screen,
    orb::Cast,
    overlay::{Overlay, answer::Answer},
};
use conversation::{
    Command, Settings,
    engine::{Agent, Shown},
    writing::Written,
};
use fndn::Mode;
use gpui::{
    AppContext as _, AsyncApp, Context, Entity, IntoElement, ObjectFit, ParentElement as _, Render,
    RenderImage, Styled as _, StyledImage as _, Window, WindowHandle, canvas, div, img, point, px,
};
use image::{Frame, RgbaImage, imageops};
use screen::{machine::Area, quiet::Quiet};
use speech::Language;
use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

const WIDE: f32 = 860.;
const HIGH: f32 = 520.;
const SHORT: &str = "Four issues are open. The pressing one is the usage alerts that fire twice: it was due yesterday.";
const LONG: &str = "Four issues are open. The webhook retries are waiting for your review, due Friday. The pressing one is the usage alerts that fire twice: it was due yesterday, and Lucas is on it. The dark mode tooltips and the invitations haven’t been started. If you only do one thing today, review the webhooks: they hold back the release, and Daniel has already answered your two questions.";
const LIST: &str = "Three things for this afternoon:\n\n1. Review the [webhook retries](https://example.com/pull/482), due Friday.\n2. Answer Daniel’s two questions about the limits, he can’t go on without them.\n3. Merge the `usage_alerts` fix.";
const CODE: &str = "The test expects the end of the text, not its last letter:\n\n```rust\nlet end = text.len();\nassert_eq!(parse(text).end, end);\n```\n\nShall I change it?";
const FRENCH: &str = "Quatre tickets sont ouverts. Le plus urgent : les alertes d’usage, qui partent deux fois ! Il devait être fait hier, et Lucas s’en occupe. Les reprises des webhooks attendent votre relecture, pour vendredi. Les infobulles du mode sombre et les invitations n’ont pas été commencées. Voulez-vous que je prépare un résumé pour Daniel ? Il l’attend avant sa réunion de seize heures, avec la liste de ce qui reste.";

#[derive(Clone, Copy, PartialEq)]
enum Ground {
    White,
    Black,
    /// It begins in the sky, or among the leaves.
    Photo,
    Leaves,
}

/// The answer over something, at the time that is said.
struct Stage {
    home: Entity<Home>,
    answer: Answer,
    ground: Ground,
    photo: Arc<RenderImage>,
    now: Instant,
    ball: Option<((f32, f32), f32)>,
}

impl Render for Stage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let answer = self.answer.render(&self.home.clone(), self.now, window, cx);
        let (home, ball) = (self.home.clone(), self.ball);
        let ground = div().relative().size_full().font_family(cx_font(cx));
        let ground = match self.ground {
            Ground::White => ground.bg(gpui::white()),
            Ground::Black => ground.bg(gpui::rgb(0x0b_0c_0e)),
            Ground::Photo | Ground::Leaves => {
                let (large, up) = if self.ground == Ground::Leaves {
                    (2.8, 1.9)
                } else {
                    (1., 0.)
                };
                let photo = img(self.photo.clone())
                    .absolute()
                    .w(px(WIDE * large))
                    .h(px(HIGH * large));
                ground.child(photo.top(px(-up * HIGH)).object_fit(ObjectFit::Fill))
            }
        };
        ground.children(answer).child(
            canvas(
                |_, _, _| {},
                move |_, (), window, cx| {
                    if let Some(((x, y), across)) = ball {
                        let ball = home.read(cx).ball.clone();
                        let middle = point(px(x), px(y));
                        let cast = Cast {
                            middle,
                            across,
                            pull: (0., 0.),
                            opacity: 1.,
                        };
                        ball.borrow_mut().orb.paint(cast, window, cx);
                    }
                },
            )
            .absolute()
            .size_full(),
        )
    }
}

fn cx_font(cx: &gpui::App) -> gpui::SharedString {
    use fndn::ActiveTheme as _;
    cx.theme().font_family()
}

/// Hills under a sky, with leaves that are light and dark by turns.
fn photo() -> Arc<RenderImage> {
    let (wide, high) = (WIDE as u32, HIGH as u32);
    let mut dice = 7u32;
    let mut noise = move || {
        dice = dice.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (dice >> 24) as f32 / 255.
    };
    let picture = RgbaImage::from_fn(wide, high, |x, y| {
        let (x, y) = (x as f32, y as f32);
        let hill =
            |high: f32, long: f32, much: f32| high + (x / long).sin() * much + (x / 37.).sin() * 6.;
        let grain = noise();
        let [r, g, b] = if y > hill(330., 130., 40.) {
            let leaf = ((x / 7.).sin() * (y / 5.).cos() * 60. + grain * 70.).abs();
            [40. + leaf * 1.3, 70. + leaf * 1.4, 30. + leaf * 0.5]
        } else if y > hill(210., 210., 60.) {
            [90. + grain * 40., 110. + grain * 40., 130. + grain * 40.]
        } else {
            [235. - y * 0.3, 190. - y * 0.1, 160. + y * 0.2]
        };
        image::Rgba([b as u8, g as u8, r as u8, 255])
    });
    Arc::new(RenderImage::new([Frame::new(picture)]))
}

struct Case {
    name: &'static str,
    text: &'static str,
    ground: Ground,
    /// The place found is calm, or there is none that is.
    bare: bool,
    language: Language,
    held: bool,
    opened: bool,
}

const fn case(name: &'static str, text: &'static str, ground: Ground) -> Case {
    Case {
        name,
        text,
        ground,
        bare: true,
        language: Language::English,
        held: false,
        opened: false,
    }
}

async fn stage(case: &Case, cx: &mut AsyncApp) -> anyhow::Result<WindowHandle<Stage>> {
    let mode = if case.ground == Ground::Black {
        Mode::Dark
    } else {
        Mode::Light
    };
    cx.update(|cx| fndn::Theme::set_mode(mode, cx));
    let mut settings = Settings {
        writes: true,
        ..Settings::default()
    };
    settings.manner.language = case.language;
    let room = Quiet {
        area: Area {
            x: 60,
            y: 40,
            width: 700,
            height: 236,
        },
        calm: case.bare,
        under: match case.ground {
            Ground::White => [255, 255, 255],
            Ground::Black => [11, 12, 14],
            Ground::Photo => [205, 178, 180],
            Ground::Leaves => [88, 122, 47],
        },
    };
    let home = cx.new(|_| {
        Home::still(
            settings,
            Shown {
                room: Some(room),
                ..Shown::default()
            },
        )
    });
    let whole = Area {
        x: 0,
        y: 0,
        width: WIDE as i32,
        height: HIGH as i32,
    };
    let screen = Screen {
        whole,
        free: whole,
        scale: 1.,
        known: 0,
    };
    let ground = case.ground;
    let window = cx
        .update(|cx| {
            cx.open_window(options(WIDE, HIGH), move |_, cx| {
                cx.new(move |_| Stage {
                    home,
                    answer: Answer::new(screen),
                    ground,
                    photo: photo(),
                    now: Instant::now(),
                    ball: None,
                })
            })
        })
        .await?;
    // It takes its size.
    cx.background_executor().timer(super::SETTLE).await;
    Ok(window)
}

/// It as it is at `now`, with that much written.
fn at(
    window: WindowHandle<Stage>,
    now: Instant,
    written: Option<Written>,
    pointer: Option<(f32, f32)>,
    cx: &mut AsyncApp,
) -> anyhow::Result<RgbaImage> {
    window.update(cx, |stage, _, cx| {
        stage.now = now;
        stage
            .home
            .update(cx, |home, _| home.shown.view.written = written);
        let wants = stage.answer.look(stage.home.read(cx), pointer, now);
        stage.ball = wants.ball;
        cx.notify();
    })?;
    let any: gpui::AnyWindowHandle = window.into();
    any.update(cx, |_, window, cx| {
        window.refresh();
        let since = Instant::now();
        window.draw(cx).clear(cx);
        TOOK.with_borrow_mut(|took| took.push(since.elapsed()));
        window.render_to_image()
    })?
}

thread_local! {
    /// How long each frame took to be drawn.
    static TOOK: std::cell::RefCell<Vec<Duration>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn written(text: &str, going: bool, more: u32) -> Option<Written> {
    Some(Written {
        answer: 1,
        text: text.into(),
        going,
        more,
        since: None,
    })
}

pub async fn all(folder: &Path, cx: &mut AsyncApp) -> anyhow::Result<()> {
    use Ground::{Black, Leaves, Photo, White};
    let cases = [
        case("short", SHORT, White),
        case("long", LONG, White),
        Case {
            opened: true,
            ..case("opened", LONG, White)
        },
        case("list", LIST, White),
        case("list-photo", LIST, Photo),
        case("code", CODE, White),
        case("code-dark", CODE, Black),
        Case {
            bare: false,
            ..case(
                "code-first",
                "```rust\nlet a = 1;\nprintln!(\"{a}\");\n```\n\nPut it in `fn main()`, then run it.",
                White,
            )
        },
        case("photo", LONG, Photo),
        case("leaves", LIST, Leaves),
        Case {
            language: Language::French,
            ..case("french-dark", FRENCH, Black)
        },
        Case {
            held: true,
            ..case("held", LIST, White)
        },
        Case {
            held: true,
            ..case("held-photo", LONG, Photo)
        },
        Case {
            bare: false,
            ..case("surface", LIST, Photo)
        },
        Case {
            bare: false,
            ..case("surface-dark", LONG, Black)
        },
    ];
    for case in cases {
        let window = stage(&case, cx).await?;
        let start = Instant::now();
        let later = |seconds: f32| start + Duration::from_secs_f32(seconds);
        let pointer = case.held.then_some((300., 120.));
        let more = |on: bool| u32::from(on && case.opened);
        at(window, start, written(case.text, false, 0), None, cx)?;
        for step in 1..30u8 {
            let when = f32::from(step) * 0.2;
            at(
                window,
                later(when),
                written(case.text, false, more(step > 25)),
                pointer,
                cx,
            )?;
        }
        let picture = at(
            window,
            later(7.),
            written(case.text, false, more(true)),
            pointer,
            cx,
        )?;
        picture.save(folder.join(format!("writing-{}.png", case.name)))?;
        window.update(cx, |_, window, _| window.remove_window())?;
    }
    // The agent paused after what was taken for its last word.
    let window = stage(&case("resumes", "", Photo), cx).await?;
    let start = Instant::now();
    for step in 0..30u8 {
        let now = start + Duration::from_millis(50) * step.into();
        let text = if step < 12 {
            "It is 144."
        } else {
            "It is 144.5, exactly."
        };
        at(window, now, written(text, true, 0), None, cx)?;
        if [11, 13, 29].contains(&step) {
            let picture = at(window, now, written(text, true, 0), None, cx)?;
            picture.save(folder.join(format!("writing-resumes-{step}.png")))?;
        }
    }
    window.update(cx, |_, window, _| window.remove_window())?;
    // And on the number that begins a list.
    let window = stage(&case("numbered", "", Photo), cx).await?;
    let start = Instant::now();
    for step in 0..40u8 {
        let now = start + Duration::from_millis(50) * step.into();
        let text = if step < 12 {
            "1"
        } else {
            "1. Boil fresh water.\n2. Pour it over the tea."
        };
        at(window, now, written(text, true, 0), None, cx)?;
        if [11, 13, 39].contains(&step) {
            let picture = at(window, now, written(text, true, 0), None, cx)?;
            picture.save(folder.join(format!("writing-numbered-{step}.png")))?;
        }
    }
    window.update(cx, |_, window, _| window.remove_window())?;
    for (case, going) in [
        (case("film-comes", LONG, White), false),
        (case("film-photo", SHORT, Photo), false),
        (
            Case {
                bare: false,
                ..case("film-surface", SHORT, White)
            },
            false,
        ),
        (
            Case {
                held: true,
                ..case("film-held", SHORT, White)
            },
            false,
        ),
        (case("film-goes", SHORT, White), true),
    ] {
        film(&case, going, folder, cx).await?;
    }
    Ok(())
}

/// Twelve moments of it, one under the other: as the agent writes it, or as
/// it goes.
async fn film(case: &Case, goes: bool, folder: &Path, cx: &mut AsyncApp) -> anyhow::Result<()> {
    const FRAMES: u32 = 12;
    let window = stage(case, cx).await?;
    let start = Instant::now();
    TOOK.take();
    let mut strip: Option<RgbaImage> = None;
    let (apart, from) = match (goes, case.held) {
        (true, _) => (30, 6000),
        (_, true) => (35, 5000),
        _ => (90, 0),
    };
    // What comes before the first of them, for what follows from it.
    for before in (0..from).step_by(100) {
        let now = start + Duration::from_millis(before);
        at(window, now, written(case.text, false, 0), None, cx)?;
    }
    let mut frame = 0;
    for tick in 0..=(FRAMES - 1) * apart / 5 {
        let gone = u64::from(tick) * 5;
        let now = start + Duration::from_millis(from + gone);
        // Some sixty letters every tenth of a second, by six.
        let shown = ((gone as usize / 10 + 1) * 6).min(case.text.len());
        let shown = (0..=shown)
            .rev()
            .find(|at| case.text.is_char_boundary(*at))
            .unwrap_or(0);
        let written = match (goes, case.held) {
            (true, _) => None,
            (_, true) => written(case.text, false, 0),
            _ => written(&case.text[..shown], shown < case.text.len(), 0),
        };
        let pointer = case.held.then_some((300., 90.));
        let picture = at(window, now, written, pointer, cx)?;
        if tick * 5 % apart != 0 {
            continue;
        }
        let high = picture.height() * 48 / 100;
        let strip = strip.get_or_insert_with(|| RgbaImage::new(picture.width(), high * FRAMES));
        let part = imageops::crop_imm(&picture, 0, 0, picture.width(), high).to_image();
        imageops::replace(strip, &part, 0, i64::from(high * frame));
        frame += 1;
    }
    let mut took: Vec<(Duration, usize)> = TOOK.take().into_iter().zip(0..).collect();
    took.sort_unstable();
    took.reverse();
    println!(
        "{}: half within {:?}, the longest {:?}",
        case.name,
        took[took.len() / 2].0,
        &took[..5]
    );
    if let Some(strip) = strip {
        strip.save(folder.join(format!("writing-{}.png", case.name)))?;
    }
    window.update(cx, |_, window, _| window.remove_window())?;
    Ok(())
}

/// The application itself, with its own folder and nothing that listens, is
/// told `requests` one after the other: when the first word of each answer
/// is drawn, how often the sheet is, and pictures of it.
pub fn tried(folder: PathBuf, requests: Vec<String>) {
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
            let settings = crate::home::settings(&start.folder);
            let home = match Home::open(&start, settings, cx) {
                Ok(home) => home,
                Err(error) => {
                    log::error!("it could not start: {error:#}");
                    return cx.quit();
                }
            };
            crate::overlay::open(&home, cx);
            cx.spawn(async move |cx| {
                if let Err(error) = asked(&home, &folder, requests, cx).await {
                    log::error!("{error:#}");
                }
                cx.update(|cx| cx.quit());
            })
            .detach();
        });
}

async fn asked(
    home: &Entity<Home>,
    folder: &Path,
    requests: Vec<String>,
    cx: &mut AsyncApp,
) -> anyhow::Result<()> {
    let moment = |cx: &AsyncApp| cx.background_executor().timer(Duration::from_millis(5));
    let started = Instant::now();
    while cx.read_entity(home, |home, _| home.shown.agent != Agent::Ready) {
        anyhow::ensure!(
            started.elapsed() < Duration::from_secs(60),
            "the agent isn't ready"
        );
        moment(cx).await;
    }
    // A sheet that moves tells it at each frame.
    let frames: Rc<RefCell<Vec<Instant>>> = Rc::default();
    let sheets = cx.update(|cx| cx.windows());
    for sheet in sheets
        .iter()
        .filter_map(|sheet| sheet.downcast::<Overlay>())
    {
        let frames = frames.clone();
        cx.update(|cx| {
            let sheet = sheet.entity(cx)?;
            cx.observe(&sheet, move |_, _| frames.borrow_mut().push(Instant::now()))
                .detach();
            anyhow::Ok(())
        })?;
    }
    for (at, request) in requests.into_iter().enumerate() {
        frames.borrow_mut().clear();
        log::info!("> {request}");
        let before = cx.read_entity(home, |home, _| {
            home.tell(Command::Tell(request));
            home.shown
                .view
                .written
                .as_ref()
                .map(|written| written.answer)
        });
        let asked = Instant::now();
        let (mut first, mut ended) = (None, None);
        // What the agent's first pieces are, and when they come.
        let mut pieces: Vec<(Duration, String)> = Vec::new();
        while ended.is_none_or(|ended: Instant| ended.elapsed() < Duration::from_millis(1500)) {
            anyhow::ensure!(
                asked.elapsed() < Duration::from_secs(60),
                "there is no answer"
            );
            let written = cx.read_entity(home, |home, _| home.shown.view.written.clone());
            let written = written.filter(|written| Some(written.answer) != before);
            if let Some(written) = &written {
                let since = *first.get_or_insert_with(|| asked.elapsed());
                if pieces.len() < 6 && pieces.last().is_none_or(|(_, text)| *text != written.text) {
                    pieces.push((asked.elapsed() - since, written.text.clone()));
                }
            }
            if written.is_some_and(|written| !written.going) {
                ended.get_or_insert_with(Instant::now);
            }
            moment(cx).await;
        }
        log::info!("its first pieces: {pieces:?}");
        let written = cx.read_entity(home, |home, _| home.shown.view.written.clone());
        log::info!(
            "first word after {first:?}: {:?}",
            written.map(|written| written.text)
        );
        let mut between: Vec<Duration> = frames
            .borrow()
            .windows(2)
            .map(|two| two[1] - two[0])
            // Those further apart are of two motions.
            .filter(|between| *between < Duration::from_millis(60))
            .collect();
        between.sort_unstable();
        if let Some(last) = between.len().checked_sub(1) {
            let share = |of: usize| between[last * of / 100];
            log::info!(
                "{} frames: half within {:?}, 95 in 100 within {:?}, all within {:?}",
                between.len(),
                share(50),
                share(95),
                share(100)
            );
        }
        for (sheet, window) in cx.update(|cx| cx.windows()).into_iter().enumerate() {
            let picture = window.update(cx, |_, window, _| window.render_to_image())??;
            picture.save(folder.join(format!("answer-{at}-{sheet}.png")))?;
        }
    }
    Ok(())
}
