//! The bar as it moves: drawn at instants that are told to it, each state
//! once it settled, and what goes from one to the next picture by picture.

use super::{SETTLE, options};
use crate::{
    home::Home,
    native::{Native, Screen},
    overlay::{Overlay, Told},
    pill::Pill,
};
use agents::{Answer, Ask};
use conversation::{
    Line, Settings, Status, View,
    engine::{Agent, Pointer, Shown},
    settings::{Orb as Kind, Place},
    talk::By,
};
use fndn::Mode;
use gpui::{
    AppContext as _, AsyncApp, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, PlatformInput, point, px,
};
use image::{Rgba, RgbaImage};
use screen::{
    machine::{Area, Point as Pixel},
    marks::{Color, Mark, Shape},
};
use serde_json::json;
use speech::{Language, models::Model};
use std::{
    path::Path,
    time::{Duration, Instant},
};

/// The window of the bar, which is what is seen of the screen.
pub const WIDE: f32 = 1040.;
pub const HIGH: f32 = 620.;
/// Between two pictures of a film as it is worked out.
const FRAME: u64 = 8;

/// What goes on from some instant on, in milliseconds.
#[derive(Clone)]
pub struct Step {
    pub from: u64,
    pub shown: Shown,
    pub over: bool,
    /// What is in the field of the one card, which is open then, and what is
    /// looked at there.
    pub writing: Option<&'static str>,
    pub opened: Option<u64>,
    pub hidden: bool,
    pub writes: Option<bool>,
    /// In the user's hand.
    pub held: bool,
}

pub fn step(from: u64, shown: Shown) -> Step {
    Step {
        from,
        shown,
        over: false,
        writing: None,
        opened: None,
        hidden: false,
        writes: None,
        held: false,
    }
}

pub struct Scene {
    pub name: &'static str,
    writes: bool,
    /// What the ball is made of.
    pub kind: Kind,
    pub place: Place,
    /// How large the screen draws, when it isn't as this one does.
    pub scale: Option<f32>,
    steps: Vec<Step>,
    /// When it is looked at.
    looks: Vec<u64>,
    /// From when to when it is looked at sixty times a second instead.
    video: Option<(u64, u64)>,
}

impl Scene {
    /// When it is worked out, and whether it is looked at then.
    fn instants(&self) -> Vec<(Duration, bool)> {
        if let Some((from, to)) = self.video {
            let frame = |at: u64| Duration::from_nanos(at * 1_000_000_000 / 60);
            return (0..to * 60 / 1000).map(|at| (frame(at), frame(at) >= Duration::from_millis(from))).collect();
        }
        let last = self.looks.iter().max().copied().unwrap_or(0);
        let looks = |time: u64| self.looks.iter().any(|look| look / FRAME == time / FRAME);
        (0..=last).step_by(FRAME as usize).map(|time| (Duration::from_millis(time), looks(time))).collect()
    }
}

pub fn scene(name: &'static str, steps: Vec<Step>, looks: Vec<u64>) -> Scene {
    Scene {
        name,
        writes: false,
        kind: Kind::default(),
        place: Place::Top,
        scale: None,
        steps,
        looks,
        video: None,
    }
}

/// The same for a video, that begins and ends there.
pub fn video(name: &'static str, steps: Vec<Step>, from: u64, to: u64) -> Scene {
    Scene { video: Some((from, to)), ..scene(name, steps, Vec::new()) }
}

/// What is looked at of the window: from its left, its top, how wide, how
/// high.
pub type Part = (f32, f32, f32, f32);

/// What could be a screen.
fn desk(mode: Mode) -> [u8; 3] {
    match mode {
        Mode::Light => [240, 241, 243],
        Mode::Dark => [24, 25, 27],
    }
}

/// What is seen of a window there.
pub fn on_desk(picture: &mut RgbaImage, mode: Mode) {
    let desk = desk(mode);
    for pixel in picture.pixels_mut() {
        *pixel = laid(*pixel, desk);
    }
}

fn laid(Rgba([red, green, blue, alpha]): Rgba<u8>, desk: [u8; 3]) -> Rgba<u8> {
    let under = 255 - u32::from(alpha);
    // What a transparent window hands out has its share taken.
    let on = |color: u8, desk: u8| (u32::from(color) + u32::from(desk) * under / 255).min(255) as u8;
    Rgba([on(red, desk[0]), on(green, desk[1]), on(blue, desk[2]), 255])
}

/// Pictures side by side, on what could be a screen.
pub fn sheet(pictures: &[RgbaImage], columns: usize, mode: Mode) -> RgbaImage {
    let desk = desk(mode);
    let page = match mode {
        Mode::Light => [251, 251, 252],
        Mode::Dark => [12, 12, 14],
    };
    const APART: u32 = 10;
    let mut rows = Vec::new();
    for row in pictures.chunks(columns) {
        rows.push(row.iter().map(RgbaImage::height).max().unwrap_or(0));
    }
    let across = pictures.iter().map(RgbaImage::width).max().unwrap_or(0) + APART;
    let [red, green, blue] = page;
    let mut all = RgbaImage::from_pixel(
        across * columns.min(pictures.len()) as u32 + APART,
        rows.iter().map(|row| row + APART).sum::<u32>() + APART,
        Rgba([red, green, blue, 255]),
    );
    for (at, picture) in pictures.iter().enumerate() {
        let left = APART + (at % columns) as u32 * across;
        let top = APART
            + rows[..at / columns]
                .iter()
                .map(|row| row + APART)
                .sum::<u32>();
        for (x, y, pixel) in picture.enumerate_pixels() {
            all.put_pixel(left + x, top + y, laid(*pixel, desk));
        }
    }
    all
}

fn over(under: &mut RgbaImage, picture: &RgbaImage) {
    for (to, from) in under.pixels_mut().zip(picture.pixels()) {
        let left = 255 - u32::from(from.0[3]);
        for (to, from) in to.0.iter_mut().zip(from.0) {
            *to = (u32::from(from) + u32::from(*to) * left / 255).min(255) as u8;
        }
    }
}

/// The screen that is seen.
pub fn whole(scale: f32) -> Screen {
    let long = |points: f32| (points * scale) as i32;
    let whole = Area {
        x: 0,
        y: 0,
        width: long(WIDE),
        height: long(HIGH),
    };
    Screen {
        whole,
        free: whole,
        scale,
        known: 0,
    }
}

/// Plays a scene, and hands out what is seen of it at the instants asked
/// for.
pub async fn play(
    scene: &Scene,
    language: Language,
    mode: Mode,
    part: Part,
    cx: &mut AsyncApp,
) -> anyhow::Result<Vec<RgbaImage>> {
    let mut pictures = Vec::new();
    let keeps = |picture| {
        pictures.push(picture);
        Ok(())
    };
    plays(scene, language, mode, part, keeps, cx).await?;
    Ok(pictures)
}

/// The same, each picture handed out as it comes: a video has too many to hold
/// them all.
pub async fn plays(
    scene: &Scene,
    language: Language,
    mode: Mode,
    part: Part,
    mut each: impl FnMut(RgbaImage) -> anyhow::Result<()>,
    cx: &mut AsyncApp,
) -> anyhow::Result<()> {
    let mut settings = Settings {
        theme: super::theme(mode),
        writes: scene.writes,
        orb: scene.kind,
        place: scene.place,
        ..Settings::default()
    };
    settings.manner.language = language;
    cx.update(|cx| fndn::Theme::set_mode(mode, cx));
    let home = cx.new(|_| Home::still(settings, scene.steps[0].shown.clone()));
    let start = Instant::now();
    let bar = {
        let home = home.clone();
        cx.update(|cx| {
            cx.open_window(options(WIDE, HIGH), |window, cx| {
                cx.new(|cx| Pill::new(home, window, cx))
            })
        })
        .await?
    };
    let sheet = {
        let home = home.clone();
        cx.update(|cx| {
            cx.open_window(options(WIDE, HIGH), move |window, cx| {
                let screen = whole(window.scale_factor());
                cx.new(|_| Overlay::alone(home, screen))
            })
        })
        .await?
    };
    // Hidden, a window isn't given the size asked for.
    for window in [bar.into(), sheet.into()] {
        let window: gpui::AnyWindowHandle = window;
        let (native, scale) = window.update(cx, |_, window, _| {
            (Native::of(window), window.scale_factor())
        })?;
        if let Some(native) = native {
            #[cfg(windows)]
            let scale = scene.scale.inspect(|scale| native.is_drawn_for(*scale, whole(*scale).whole)).unwrap_or(scale);
            native.place(whole(scale).whole);
        }
    }
    cx.background_executor().timer(SETTLE / 10).await;
    let (mut took, mut longest) = (Duration::ZERO, Duration::ZERO);
    let mut steps = scene.steps.iter().peekable();
    let mut is: Option<&Step> = None;
    let instants = scene.instants();
    for (time, looks) in &instants {
        let now = start + *time;
        while let Some(next) = steps.next_if(|step| Duration::from_millis(step.from) <= *time) {
            is = Some(next);
            home.update(cx, |home, _| {
                home.shown = next.shown.clone();
                home.hidden = next.hidden;
                home.settings.writes = next.writes.unwrap_or(home.settings.writes);
            });
        }
        let step = is.expect("a scene begins at once");
        let (over_it, writing) = (step.over, step.writing);
        bar.update(cx, |pill, window, cx| {
            let screen = whole(window.scale_factor());
            pill.stands(now, over_it, writing, step.opened, screen, cx);
            pill.lifts(step.held, now);
            window.refresh();
        })?;
        let told = Told {
            pointer: step.shown.pointer,
            marks: step.shown.marks.clone(),
            user: None,
        };
        sheet.update(cx, |sheet, window, cx| {
            sheet.lives(&told, now, window, cx);
            window.refresh();
        })?;
        let mut drawn = Vec::new();
        for window in [sheet.into(), bar.into()] {
            let window: gpui::AnyWindowHandle = window;
            let picture = window.update(cx, |_, window, cx| {
                let since = Instant::now();
                window.draw(cx).clear(cx);
                let once = since.elapsed();
                took += once;
                longest = longest.max(once);
                let scale = window.scale_factor();
                looks.then(|| window.render_to_image().map(|picture| (picture, scale)))
            })?;
            drawn.extend(picture.transpose()?);
        }
        if let [(sheet, scale), (bar, _)] = &mut drawn[..] {
            over(sheet, bar);
            let long = |points: f32| (points * *scale) as u32;
            let (x, y, wide, high) = part;
            let part = image::imageops::crop_imm(sheet, long(x), long(y), long(wide), long(high));
            each(part.to_image())?;
        }
    }
    log::info!(
        "{}: {:.2} ms for both windows, {:.1} ms at most for one",
        scene.name,
        took.as_secs_f32() * 1000. / instants.len() as f32,
        longest.as_secs_f32() * 1000.,
    );
    bar.update(cx, |_, window, _| window.remove_window())?;
    sheet.update(cx, |_, window, _| window.remove_window())?;
    Ok(())
}

/// Checks that what is drawn is pressed where it is seen: the bar draws by
/// itself what it holds.
async fn presses(folder: &Path, cx: &mut AsyncApp) -> anyhow::Result<()> {
    let mut told = Tells::is(Status::Listening);
    told.view.lines = vec![Line::new(By::Notice, "No network.")];
    let home = cx.new(|_| Home::still(Settings::default(), Tells::is(Status::Listening)));
    let bar = {
        let home = home.clone();
        cx.update(|cx| {
            cx.open_window(options(WIDE, HIGH), |window, cx| {
                cx.new(|cx| Pill::new(home, window, cx))
            })
        })
        .await?
    };
    let any: gpui::AnyWindowHandle = bar.into();
    let (native, scale) = any.update(cx, |_, window, _| {
        (Native::of(window), window.scale_factor())
    })?;
    let screen = whole(scale);
    if let Some(native) = native {
        native.place(screen.whole);
    }
    let draws = |over: bool, writing: Option<&'static str>, cx: &mut AsyncApp| {
        bar.update(cx, |pill, window, cx| {
            if writing.is_none() || pill.state(cx).2.is_empty() {
                pill.stands(Instant::now(), over, writing, None, screen, cx);
            }
            window.refresh();
        })?;
        any.update(cx, |_, window, cx| window.draw(cx).clear(cx))
    };
    for _ in 0..60 {
        draws(false, None, cx)?;
        cx.background_executor()
            .timer(Duration::from_millis(16))
            .await;
    }
    let press = |x: f32, y: f32, cx: &mut AsyncApp| -> anyhow::Result<bool> {
        let position = point(px(x), px(y));
        let modifiers = Modifiers::default();
        let button = MouseButton::Left;
        let mut held = false;
        for event in [
            PlatformInput::MouseMove(MouseMoveEvent {
                position,
                pressed_button: None,
                modifiers,
            }),
            PlatformInput::MouseDown(MouseDownEvent {
                button,
                position,
                modifiers,
                click_count: 1,
                first_mouse: false,
            }),
            PlatformInput::MouseUp(MouseUpEvent {
                button,
                position,
                modifiers,
                click_count: 1,
            }),
        ] {
            any.update(cx, |_, window, cx| {
                window.dispatch_event(event, cx);
                window.refresh();
                window.draw(cx).clear(cx);
            })?;
            held |= bar.update(cx, |pill, _, cx| pill.state(cx).0)?;
        }
        bar.update(cx, |pill, _, cx| pill.lets_go(cx))?;
        Ok(held)
    };
    // The ball, alone, opens the one card, and closes it.
    let opens = |cx: &mut AsyncApp| bar.update(cx, |pill, _, cx| pill.state(cx).1);
    let rests = async |over: bool, writing: Option<&'static str>, cx: &mut AsyncApp| -> anyhow::Result<()> {
        for _ in 0..60 {
            draws(over, writing, cx)?;
            cx.background_executor().timer(Duration::from_millis(16)).await;
        }
        Ok(())
    };
    // Under the pointer the microphone is beside it, and is a button of its own.
    rests(true, None, cx).await?;
    let held = press(534., 42., cx)?;
    anyhow::ensure!(!held && !opens(cx)?, "the microphone isn't where it is seen");
    // What is asked is answered where its answers are seen, the same whatever
    // there is to read, and once it could be: not by a press meant for what was
    // there before. While the user writes, it is over that, which stays.
    let tells = Tells(Language::English);
    let run = json!({ "command": "cargo test --package parser", "description": "Run the parser's tests" });
    let run = tells.asks("", run, "execute", true);
    let (no, yes) = (520. + 372. / 2. - 72., 520. + 372. / 2. - 26.);
    for (asked, writing) in [(tells.small(), None), (tells.grave(), None), (run.clone(), None), (run, Some("Half a"))] {
        home.update(cx, |home, _| home.shown = Tells::is(Status::Listening));
        rests(false, writing, cx).await?;
        home.update(cx, |home, _| home.shown = asked);
        bar.update(cx, |pill, _, _| pill.answers.set(None))?;
        let start = Instant::now();
        for (until, x, answer) in [(320, yes, None), (1500, yes, Some(Answer::Allow)), (1600, no, Some(Answer::Deny))] {
            for at in (0..=until).step_by(8) {
                bar.update(cx, |pill, window, cx| {
                    pill.stands(start + Duration::from_millis(at), false, writing, None, screen, cx);
                    window.refresh();
                })?;
                any.update(cx, |_, window, cx| window.draw(cx).clear(cx))?;
            }
            let held = press(x, 42., cx)?;
            let is = bar.update(cx, |pill, _, _| pill.answers.get())?;
            anyhow::ensure!(!held && is == answer, "at {until} ms, pressing {x} answers {is:?}");
        }
        let written = bar.update(cx, |pill, _, cx| pill.state(cx).2)?;
        anyhow::ensure!(written == writing.unwrap_or_default(), "what was written is lost: {written:?}");
    }
    // The ball opens the field under it too, with what was begun in it.
    home.update(cx, |home, _| home.shown = tells.small());
    rests(false, None, cx).await?;
    press(520. - 372. / 2. + 18., 42., cx)?;
    for key in ["n", "o", "w"] {
        any.update(cx, |_, window, cx| {
            window.draw(cx).clear(cx);
            window.dispatch_keystroke(gpui::Keystroke::parse(key)?, cx);
            anyhow::Ok(())
        })??;
    }
    let written = bar.update(cx, |pill, _, cx| pill.state(cx).2)?;
    anyhow::ensure!(written == "Half anow", "the field doesn't open under a question: {written:?}");
    home.update(cx, |home, _| home.shown = Tells::is(Status::Listening));
    // The card gives room to what answers the user, but not while they write.
    let says = |cx: &mut AsyncApp| {
        home.update(cx, |home, cx| {
            home.shown.view.lines.push(Line::new(By::User, "And tomorrow?"));
            cx.notify();
        });
    };
    rests(false, Some("Half a"), cx).await?;
    says(cx);
    anyhow::ensure!(opens(cx)?, "the card closes on what the user writes");
    bar.update(cx, |pill, _, cx| pill.stands(Instant::now(), false, Some(""), None, screen, cx))?;
    rests(false, Some(""), cx).await?;
    anyhow::ensure!(opens(cx)?, "the card isn't open");
    says(cx);
    anyhow::ensure!(!opens(cx)?, "the answer is behind the card");
    home.update(cx, |home, _| home.shown = Tells::is(Status::Listening));
    rests(false, None, cx).await?;
    let held = press(520., 42., cx)?;
    anyhow::ensure!(held && opens(cx)?, "the ball doesn't open the card");
    for _ in 0..60 {
        draws(false, Some(""), cx)?;
        cx.background_executor()
            .timer(Duration::from_millis(16))
            .await;
    }
    // At its foot: how it answers, and the way out of sight. The card is 372
    // wide, and has the field and its foot.
    let left = 520. - 372. / 2.;
    let held = press(left + 4. + 4. + 28. + 2. + 14., 24. + 36. + 4. + 1. + 4. + 14., cx)?;
    anyhow::ensure!(!held, "a button pressed takes the bar with it");
    let writes = cx.read_entity(&home, |home, _| home.settings.writes);
    anyhow::ensure!(writes, "how it answers isn't chosen where that is seen");
    anyhow::ensure!(opens(cx)?, "the card closes on it");
    press(left + 18., 42., cx)?;
    anyhow::ensure!(!opens(cx)?, "the ball doesn't close the card");
    for _ in 0..60 {
        draws(false, None, cx)?;
        cx.background_executor()
            .timer(Duration::from_millis(16))
            .await;
    }
    press(520., 42., cx)?;
    for _ in 0..60 {
        draws(false, Some(""), cx)?;
        cx.background_executor()
            .timer(Duration::from_millis(16))
            .await;
    }
    let held = press(left + 4. + 4. + 60. + 14., 24. + 36. + 4. + 1. + 4. + 14., cx)?;
    anyhow::ensure!(!held, "hiding it holds it");
    // It has no key here: how it comes back is told before it goes.
    let hidden = cx.read_entity(&home, |home, _| home.hidden || !home.news.is_empty());
    anyhow::ensure!(hidden, "the button that hides it isn't where it is seen");
    home.update(cx, |home, cx| {
        home.come_back(cx);
        home.shown = told;
        cx.notify();
    });
    for _ in 0..60 {
        draws(false, None, cx)?;
        cx.background_executor()
            .timer(Duration::from_millis(16))
            .await;
    }
    let card = bar.update(cx, |pill, _, cx| pill.state(cx).1)?;
    anyhow::ensure!(card, "what the application tells isn't shown");
    let held = press(520. + 178. - 22., 24. + 22., cx)?;
    anyhow::ensure!(!held, "what is in a card holds it");
    draws(false, None, cx)?;
    let card = bar.update(cx, |pill, _, cx| pill.state(cx).1)?;
    anyhow::ensure!(!card, "what is put away stays");
    for _ in 0..40 {
        draws(false, Some(""), cx)?;
        cx.background_executor()
            .timer(Duration::from_millis(16))
            .await;
    }
    let types = |key: &'static str, cx: &mut AsyncApp| {
        let key = gpui::Keystroke::parse(key)?;
        any.update(cx, |_, window, cx| {
            window.dispatch_keystroke(key, cx);
            window.draw(cx).clear(cx);
        })
    };
    for key in ["h", "i"] {
        types(key, cx)?;
    }
    let written = bar.update(cx, |pill, _, cx| pill.state(cx).2)?;
    anyhow::ensure!(
        written == "hi",
        "what is typed doesn't get there: {written:?}"
    );
    let held = press(420., 42., cx)?;
    anyhow::ensure!(!held, "the text is held, and not the bar");
    // At the foot of the card, between its buttons.
    let held = press(540., 24. + 36. + 4. + 1. + 4. + 14., cx)?;
    anyhow::ensure!(held && opens(cx)?, "the bar can't be held");
    types("enter", cx)?;
    let (_, card, written) = bar.update(cx, |pill, _, cx| pill.state(cx))?;
    anyhow::ensure!(!card && written.is_empty(), "what is written isn't sent");
    draws(false, Some(""), cx)?;
    types("escape", cx)?;
    let card = bar.update(cx, |pill, _, cx| pill.state(cx).1)?;
    anyhow::ensure!(!card, "the field doesn't close");
    // Called, it is used with the keys: Enter opens the card, and Tab goes
    // around what is in it, from the field to the way to the window.
    bar.update(cx, |pill, _, cx| pill.takes_keys(cx))?;
    any.update(cx, |_, window, cx| window.blur(cx))?;
    draws(false, None, cx)?;
    types("enter", cx)?;
    let card = bar.update(cx, |pill, _, cx| pill.state(cx).1)?;
    anyhow::ensure!(card, "Enter doesn't open the card");
    for _ in 0..60 {
        draws(false, Some(""), cx)?;
        cx.background_executor().timer(Duration::from_millis(16)).await;
    }
    let mut reached = Vec::new();
    for at in 0..7 {
        types(if at < 6 { "tab" } else { "down" }, cx)?;
        draws(false, Some(""), cx)?;
        reached.push(any.update(cx, |_, window, cx| window.focused(cx))?);
        let picture = any.update(cx, |_, window, _| window.render_to_image())??;
        picture.save(folder.join(format!("keys-{at}.png")))?;
    }
    let each = (0..6).all(|at| reached[at].is_some() && !reached[..at].contains(&reached[at]));
    anyhow::ensure!(each && reached[6] == reached[0], "the keys don't go around what is in the card");
    bar.update(cx, |_, window, _| window.remove_window())?;
    Ok(())
}

/// What is said in one language or the other.
pub struct Tells(pub Language);

impl Tells {
    fn says(&self, english: &'static str, french: &'static str) -> &'static str {
        self.0.pick(english, french)
    }

    pub fn is(status: Status) -> Shown {
        Shown {
            view: View {
                status,
                ..View::default()
            },
            agent: Agent::Ready,
            ..Shown::default()
        }
    }

    fn hears(&self, words: &str) -> Shown {
        let mut shown = Self::is(Status::Hearing);
        let mut line = Line::new(By::User, words);
        line.going = true;
        shown.view.lines = vec![line];
        shown
    }

    fn does(&self, doing: &str, at: Option<(i32, i32)>, moves: u64) -> Shown {
        let mut shown = Self::is(Status::Working);
        shown.doing = Some(doing.into());
        shown.pointer = at.map(|(x, y)| Pointer {
            at: Pixel { x, y },
            over: Duration::from_millis(460),
            onto: None,
            moves,
            presses: 0,
        });
        shown
    }

    pub fn speaks(&self, words: &str) -> Shown {
        let mut shown = Self::is(Status::Speaking);
        shown.saying = Some(words.into());
        shown
    }

    pub fn asks(&self, tool: &str, input: serde_json::Value, kind: &str, lasting: bool) -> Shown {
        let mut shown = Self::is(Status::Asking);
        let ask = Ask {
            tool: tool.into(),
            input,
            kind: kind.into(),
            name: String::new(),
        };
        shown.view.asked = Some((ask, lasting));
        shown
    }

    pub fn grave(&self) -> Shown {
        let words = self.says(
            "Delete these two issues for good?",
            "Supprimer ces deux tickets pour de bon ?",
        );
        self.asks("", json!({ "question": words }), "other", false)
    }

    fn small(&self) -> Shown {
        let words = self.says("Send it as it is?", "L'envoyer comme ça ?");
        self.asks("", json!({ "question": words }), "other", false)
    }

    pub fn states(&self) -> Vec<Scene> {
        let one = |name, shown: Shown| scene(name, vec![step(0, shown)], vec![1600]);
        let over = |name, shown: Shown| {
            let mut scene = scene(
                name,
                vec![step(0, shown.clone()), step(500, shown)],
                vec![2200],
            );
            scene.steps[1].over = true;
            scene
        };
        let writes = |mut scene: Scene| {
            scene.writes = true;
            scene
        };
        let command = "cd parser && ".to_string()
            + &"cargo test --package parser && ".repeat(12)
            + "echo done";
        let mut tidies = Self::is(Status::Thinking);
        tidies.view.compacting = true;
        let mut told = Self::is(Status::Listening);
        told.view.lines = vec![Line::new(
            By::Notice,
            self.says(
                "ElevenLabs can't be reached. The voice of this computer speaks for now.",
                "ElevenLabs est injoignable. La voix de cet ordinateur parle en attendant.",
            ),
        )];
        let mut answered = self.speaks(self.says(
            "Two tests fail. This is the fix.",
            "Deux tests échouent. Voici la correction.",
        ));
        answered.view.lines = vec![
            Line::new(By::User, self.says("What is failing?", "Qu'est-ce qui échoue ?")),
            Line::new(
                By::Agent,
                self.says(
                    "Two tests fail. This is the fix:\n```rust\nlet end = text.len();\n```\nShall I apply it?",
                    "Deux tests échouent. Voici la correction :\n```rust\nlet end = text.len();\n```\nJe l'applique ?",
                ),
            ),
        ];
        let mut noted = Self::is(Status::Listening);
        noted.marks = vec![Mark {
            id: 1,
            shape: Shape::Note(None),
            text: self
                .says(
                    "Flour, 200 g\nEggs, 3\nMilk, half a litre",
                    "Farine, 200 g\nŒufs, 3\nLait, un demi-litre",
                )
                .into(),
            color: Color::Orange,
        }];
        let mut both = self.grave();
        both.marks.clone_from(&noted.marks);
        let missing = |shown: Shown| Shown {
            agent: Agent::Missing,
            missing: Model::needed(false).to_vec(),
            ..shown
        };
        let terms = Shown {
            missing: Model::needed(true).to_vec(),
            ..Self::is(Status::Listening)
        };
        let comes = Shown {
            coming: Model::needed(true).to_vec(),
            downloading: Some(0.4),
            ..terms.clone()
        };
        let done = {
            let mut asked = self.does(
                self.says("Selecting both issues", "Je sélectionne les deux"),
                None,
                0,
            );
            asked.view.lines = vec![Line::new(By::User, "…")];
            let mut said = self.speaks(self.says("The backlog is empty", "Le backlog est vide"));
            said.view.lines.clone_from(&asked.view.lines);
            let mut over = Self::is(Status::Listening);
            over.view.lines.clone_from(&asked.view.lines);
            scene(
                "done",
                vec![step(0, asked), step(400, said), step(1200, over)],
                vec![2000],
            )
        };
        let field = |name, words: &'static str| {
            let mut scene = scene(name, vec![step(0, Self::is(Status::Listening))], vec![1400]);
            scene.steps[0].writing = Some(words);
            scene
        };
        vec![
            one("waits", Self::is(Status::Listening)),
            one("hears", self.hears(self.says("Delete the two issues in the backlog", "Supprime les deux tickets du backlog"))),
            one("thinks", Self::is(Status::Thinking)),
            one("works", self.does(self.says("Selecting both issues", "Je sélectionne les deux"), Some((400, 100)), 1)),
            one("speaks", self.speaks(self.says("Done, both are gone", "C'est fait, il n'y en a plus"))),
            one("long", self.hears(self.says(
                "Can you open the settings of this page and turn the notifications off for the whole team",
                "Peux-tu ouvrir les réglages de cette page et couper les notifications pour toute l'équipe",
            ))),
            one("asks small", self.small()),
            done,
            scene("tidies", vec![step(0, tidies)], vec![12_600]),
            one("muted", Shown { muted: true, ..Self::is(Status::Muted) }),
            one("wrong", Shown { agent: Agent::Failed(self.says("Claude stopped.", "Claude s'est arrêté.").into()), ..Self::is(Status::Listening) }),
            one("downloads", comes),
            over("over", Self::is(Status::Listening)),
            over("over, busy", self.speaks(self.says("Done, both are gone", "C'est fait, il n'y en a plus"))),
            writes(over("over, writes", Self::is(Status::Listening))),
            writes(one("writes", Self::is(Status::Listening))),
            field("field", ""),
            field("field, words", "Put the meeting of tomorrow at three, and tell everyone about it before noon please"),
            one("asks", self.grave()),
            one("asks to edit", self.asks("Write `notes.md`", json!({ "file_path": "C:\\Users\\me\\Documents\\notes.md" }), "edit", true)),
            one("asks to run", self.asks(&command, json!({ "command": command, "description": "Run the parser's tests" }), "execute", false)),
            one("told", told),
            one("answered", answered),
            one("noted", noted),
            one("asks, noted", both),
            one("missing", missing(Self::is(Status::Starting))),
            one("terms", terms),
        ]
    }

    fn films(&self) -> Vec<(Scene, Part, usize)> {
        let part = (300., 0., 440., 74.);
        let every = |from: u64, by: u64, count: u64| (0..count).map(|at| from + at * by).collect();
        let hears = |from, words: &str| step(from, self.hears(words));
        let over = |from, shown: Shown| Step {
            over: true,
            ..step(from, shown)
        };
        let waits = || Self::is(Status::Listening);
        let works = |doing: &str, at, moves| self.does(doing, Some(at), moves);
        let writes = |from, words| Step {
            writing: Some(words),
            ..step(from, waits())
        };
        let mut beside = self.grave();
        beside.marks = vec![Mark {
            id: 1,
            shape: Shape::Box(Area {
                x: 640,
                y: 110,
                width: 110,
                height: 40,
            }),
            text: String::new(),
            color: Color::Blue,
        }];
        let (tall, whole) = ((270., 0., 500., 210.), (180., 0., 640., 260.));
        vec![
            (
                scene("arrives", vec![step(0, waits())], every(8, 40, 12)),
                part,
                3,
            ),
            (
                scene(
                    "words",
                    vec![
                        step(0, waits()),
                        hears(600, "Delete"),
                        hears(800, "Delete the two"),
                        hears(1000, "Delete the two issues in"),
                        hears(1300, "Delete those two issues in the backlog"),
                        step(1900, Self::is(Status::Thinking)),
                        step(2500, self.speaks("Done, both are gone")),
                    ],
                    [
                        600, 640, 680, 720, 800, 840, 880, 920, 1000, 1040, 1080, 1120, 1300, 1340,
                        1380, 1420, 1460, 1560, 1900, 1940, 1980, 2020, 2100, 2240, 2500, 2540,
                        2580, 2620, 2700, 2900,
                    ]
                    .into(),
                ),
                part,
                3,
            ),
            (
                scene(
                    "over",
                    vec![step(0, waits()), over(600, waits()), step(1500, waits())],
                    [
                        600, 680, 712, 744, 776, 808, 840, 904, 1100, 1504, 1544, 1584, 1624, 1700,
                        1900,
                    ]
                    .into(),
                ),
                part,
                3,
            ),
            (
                scene(
                    "beside",
                    vec![step(0, Self::is(Status::Thinking)), step(700, beside)],
                    [700, 780, 860, 940, 1100, 1800].into(),
                ),
                (100., 0., 640., 210.),
                3,
            ),
            (
                scene(
                    "field",
                    vec![
                        step(0, waits()),
                        writes(600, ""),
                        writes(
                            1300,
                            "Put the meeting of tomorrow at three, and tell everyone about it before noon",
                        ),
                        step(2000, Self::is(Status::Thinking)),
                    ],
                    [
                        600, 640, 680, 720, 800, 1200, 1300, 1340, 1380, 1440, 1540, 1900, 2000,
                        2040, 2080, 2120, 2200, 2400,
                    ]
                    .into(),
                ),
                (270., 0., 500., 110.),
                3,
            ),
            (
                scene(
                    "writes and hides",
                    vec![
                        over(0, waits()),
                        Step {
                            writes: Some(true),
                            ..over(800, waits())
                        },
                        step(1300, waits()),
                        Step {
                            hidden: true,
                            ..step(4200, waits())
                        },
                        step(4700, waits()),
                    ],
                    [
                        800, 840, 880, 960, 1200, 1300, 1340, 1380, 1420, 1480, 1700, 3260, 3320,
                        3380, 3500, 4000, 4200, 4232, 4264, 4296, 4328, 4700, 4780, 4860, 4940,
                        5020, 5300,
                    ]
                    .into(),
                ),
                part,
                3,
            ),
            (
                scene(
                    "asks",
                    vec![
                        step(0, self.speaks("Done, both are gone")),
                        step(700, self.grave()),
                        step(1900, Self::is(Status::Thinking)),
                    ],
                    [
                        700, 732, 764, 796, 828, 860, 900, 940, 1000, 1080, 1180, 1500, 1900, 1932,
                        1964, 1996, 2028, 2060, 2100, 2160, 2300,
                    ]
                    .into(),
                ),
                tall,
                3,
            ),
            (
                scene(
                    "leaves and comes back",
                    vec![
                        step(0, Self::is(Status::Thinking)),
                        step(700, works("Opening the backlog", (330, 90), 1)),
                        step(1900, works("Selecting both issues", (560, 150), 2)),
                        step(3000, self.grave()),
                        step(4200, works("Deleting", (400, 120), 3)),
                        step(5000, self.speaks("Done, both are gone")),
                    ],
                    [
                        700, 780, 860, 940, 980, 1020, 1060, 1100, 1160, 1240, 1320, 1600, 1980,
                        2060, 2140, 2220, 2300, 2700, 3000, 3080, 3160, 3200, 3240, 3280, 3320,
                        3360, 3400, 3460, 3560, 3900, 4200, 4320, 4400, 4440, 4480, 4560, 4660,
                        4800, 5000, 5300, 5700, 5780, 5860, 5920, 5960, 6000, 6060, 6400,
                    ]
                    .into(),
                ),
                whole,
                4,
            ),
        ]
    }
}

/// Each of the balls as the microphone is turned off, for long enough for its
/// head to sink and be up again, then turned on: a folder of frames each, sixty
/// a second.
pub async fn asleep(folder: &Path, cx: &mut AsyncApp) -> anyhow::Result<()> {
    let waits = || Tells::is(Status::Listening);
    let muted = || Shown {
        muted: true,
        ..Tells::is(Status::Muted)
    };
    // With nothing beside it: only its name wakes it.
    let dozes = || Shown {
        dozes: true,
        ..waits()
    };
    let kinds = [
        (Kind::Drop, "drop"),
        (Kind::Veil, "veil"),
        (Kind::Mochi, "mochi"),
        (Kind::Nebula, "nebula"),
    ];
    for (kind, name) in kinds.into_iter().chain([(Kind::Mochi, "dozing")]) {
        for (mode, shade) in [(Mode::Light, "light"), (Mode::Dark, "dark")] {
            let steps = vec![step(0, waits()), step(3000, if name == "dozing" { dozes() } else { muted() }), step(12_500, waits())];
            let mut scene = video("asleep", steps, 1700, 14_700);
            (scene.kind, scene.scale) = (kind, Some(3.));
            let frames = folder.join(format!("asleep-{name}-{shade}"));
            std::fs::create_dir_all(&frames)?;
            let mut at = 0;
            let keeps = |mut picture| {
                on_desk(&mut picture, mode);
                at += 1;
                Ok(picture.save(frames.join(format!("{at:04}.png")))?)
            };
            plays(&scene, Language::English, mode, ((WIDE - 180.) / 2., 0., 180., 62.), keeps, cx).await?;
        }
    }
    Ok(())
}

pub async fn all(folder: &Path, cx: &mut AsyncApp) -> anyhow::Result<()> {
    presses(folder, cx).await?;
    for (name, language, mode) in [
        ("states-en-light.png", Language::English, Mode::Light),
        ("states-en-dark.png", Language::English, Mode::Dark),
        ("states-fr-light.png", Language::French, Mode::Light),
        ("states-fr-dark.png", Language::French, Mode::Dark),
    ] {
        let mut pictures = Vec::new();
        for scene in Tells(language).states() {
            let high = match scene.name {
                "asks to edit" | "asks to run" | "answered" | "missing" | "terms" | "noted"
                | "told" | "asks" => 250.,
                "asks, noted" => 300.,
                "downloads" | "works" | "field" | "field, words" => 150.,
                _ => 74.,
            };
            pictures.extend(play(&scene, language, mode, (300., 0., 440., high), cx).await?);
        }
        sheet(&pictures, 3, mode).save(folder.join(name))?;
    }
    for (scene, part, columns) in Tells(Language::English).films() {
        let pictures = play(&scene, Language::English, Mode::Light, part, cx).await?;
        sheet(&pictures, columns, Mode::Light)
            .save(folder.join(format!("film {}.png", scene.name)))?;
    }
    Ok(())
}
