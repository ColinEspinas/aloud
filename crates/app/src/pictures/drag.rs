//! The pill dragged about the screens by a pointer that isn't the user's, and
//! what is measured of it: how far it is from the pointer at each frame of the
//! screen, how long it takes to land, and that nothing was pressed.
//!
//! To be run where the user doesn't see it: on a desktop of its own.

use crate::{
    home::Home,
    native::{self, Native, Screen, tried::{self, Hand}},
    pill::{self, Pill},
};
use conversation::{
    Line, Settings, Status, View,
    engine::{Agent, Shown},
    settings::Place,
    talk::By,
    under_way::{News, Then},
};
use gpui::{AppContext as _, AsyncApp, Entity, QuitMode, WindowHandle};
use screen::machine::{Area, Point};
use std::{
    fmt::Write as _,
    path::PathBuf,
    sync::{Arc, Mutex, PoisonError, atomic::{AtomicBool, Ordering}},
    time::{Duration, Instant},
};

/// What is seen at a frame of the screen.
#[derive(Clone, Copy)]
struct Seen {
    at: Instant,
    hand: Hand,
    window: Area,
}

/// Looks at the window at each frame, from its own thread.
struct Watch {
    seen: Arc<Mutex<Vec<Seen>>>,
    /// When it was moved, looked at all the time.
    moves: Arc<Mutex<Vec<Instant>>>,
    over: Arc<AtomicBool>,
}

impl Watch {
    fn new(native: Native) -> Self {
        let (seen, over) = (Arc::new(Mutex::new(Vec::new())), Arc::new(AtomicBool::new(false)));
        let (kept, ends) = (seen.clone(), over.clone());
        std::thread::spawn(move || {
            while !ends.load(Ordering::Relaxed) {
                // SAFETY: it only waits for the next frame.
                let _ = unsafe { windows::Win32::Graphics::Dwm::DwmFlush() };
                if let (Some(hand), Some(window)) = (tried::hand(), native.area()) {
                    let one = Seen { at: Instant::now(), hand, window };
                    kept.lock().unwrap_or_else(PoisonError::into_inner).push(one);
                }
            }
        });
        let moves = Arc::new(Mutex::new(Vec::new()));
        let (kept, ends) = (moves.clone(), over.clone());
        std::thread::spawn(move || {
            let mut was = native.area();
            while !ends.load(Ordering::Relaxed) {
                let is = native.area();
                if is != was {
                    was = is;
                    kept.lock().unwrap_or_else(PoisonError::into_inner).push(Instant::now());
                }
                std::thread::sleep(Duration::from_micros(200));
            }
        });
        Self { seen, moves, over }
    }

    /// The time between two moves of the window, in milliseconds, from the
    /// shortest to the longest.
    fn paces(&self) -> Vec<f32> {
        let moves = std::mem::take(&mut *self.moves.lock().unwrap_or_else(PoisonError::into_inner));
        let mut paces: Vec<f32> =
            moves.windows(2).map(|pair| (pair[1] - pair[0]).as_secs_f32() * 1000.).collect();
        paces.sort_by(f32::total_cmp);
        paces
    }

    fn takes(&self) -> Vec<Seen> {
        std::mem::take(&mut *self.seen.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.over.store(true, Ordering::Relaxed);
    }
}

/// How it is held on its way, and let go of.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Ends {
    /// The hand stops first.
    Stops,
    /// Thrown.
    Throws,
    /// The key that puts it back, before the button is up.
    Escapes,
}

struct Trial {
    name: &'static str,
    /// The part of the bar it is taken by.
    by: (f32, f32),
    to: Point,
    /// How long it is held, in milliseconds.
    long: u64,
    ends: Ends,
    lands: (usize, Place),
}

struct Trials {
    home: Entity<Home>,
    window: WindowHandle<Pill>,
    native: Native,
    watch: Watch,
    screens: Vec<Screen>,
    told: String,
    wrong: usize,
}

async fn waits(millis: u64, cx: &AsyncApp) {
    cx.background_executor().timer(Duration::from_millis(millis)).await;
}

impl Trials {
    fn says(&mut self, line: &str) {
        log::info!("drag: {line}");
        let _ = writeln!(self.told, "{line}");
    }

    fn checks(&mut self, what: &str, is: bool) {
        self.wrong += usize::from(!is);
        self.says(&format!("  {} {what}", if is { "ok   " } else { "WRONG" }));
    }

    fn hand(&self, at: Point, presses: bool, escapes: bool) {
        tried::is(Some(Hand { at, presses, escapes }));
    }

    /// The point of the desktop at that part of the bar.
    fn point(&self, by: (f32, f32), cx: &mut AsyncApp) -> anyhow::Result<Point> {
        let (bar, scale) =
            self.window.update(cx, |pill, window, _| (pill.bar(), window.scale_factor()))?;
        let bar = bar.ok_or_else(|| anyhow::anyhow!("no bar is drawn"))?;
        let area = self.native.area().ok_or_else(|| anyhow::anyhow!("no window"))?;
        let along = |from: i32, at: gpui::Pixels, long: gpui::Pixels, by: f32| {
            from + ((f32::from(at) + f32::from(long) * by) * scale).round() as i32
        };
        Ok(Point {
            x: along(area.x, bar.origin.x, bar.size.width, by.0),
            y: along(area.y, bar.origin.y, bar.size.height, by.1),
        })
    }

    /// The pointer comes on the bar, whose buttons come out, then to that part
    /// of it.
    async fn comes(&self, by: (f32, f32), cx: &mut AsyncApp) -> anyhow::Result<Point> {
        let middle = self.point((0.5, 0.5), cx)?;
        self.hand(middle, false, false);
        self.native.is_told(None, middle);
        waits(900, cx).await;
        let at = self.point(by, cx)?;
        self.hand(at, false, false);
        self.native.is_told(None, at);
        waits(60, cx).await;
        Ok(at)
    }

    async fn drags(&mut self, trial: &Trial, cx: &mut AsyncApp) -> anyhow::Result<()> {
        self.says(trial.name);
        let from = self.comes(trial.by, cx).await?;
        let windows = cx.update(|cx| cx.windows().len());
        let (writes, was) = cx.read_entity(&self.home, |home, _| {
            (home.settings.writes, home.settings.clone())
        });
        let card = self.window.update(cx, |pill, _, cx| pill.state(cx).1)?;
        self.watch.takes();
        self.watch.paces();
        let taken = self.native.area().expect("a window");
        let mut by = (from.x - taken.x, from.y - taken.y);
        self.hand(from, true, false);
        self.native.is_told(Some(true), from);
        let start = Instant::now();
        let over = Duration::from_millis(trial.long);
        let (ends, to, native) = (trial.ends, trial.to, self.native);
        // On a curve that speeds up, then slows down unless it is thrown.
        let at = move |share: f32| {
            let eased = match ends {
                Ends::Throws => share * share,
                _ => share * share * (3. - 2. * share),
            };
            let (x, y) = ((to.x - from.x) as f32, (to.y - from.y) as f32);
            let bow = (share * std::f32::consts::PI).sin() * 0.08;
            Point {
                x: from.x + (x * eased - y * bow) as i32,
                y: from.y + (y * eased + x * bow) as i32,
            }
        };
        // As often as a good mouse tells of it, whatever the application does.
        let hand = std::thread::spawn(move || {
            while start.elapsed() < over {
                let there = at(start.elapsed().as_secs_f32() / over.as_secs_f32());
                tried::is(Some(Hand { at: there, presses: true, escapes: false }));
                native.is_told(None, there);
                std::thread::sleep(Duration::from_millis(1));
            }
        });
        let mut sizes = Vec::new();
        while !hand.is_finished() {
            sizes.push(self.window.update(cx, |pill, window, _| {
                (pill.bar().map(|bar| bar.size), window.scale_factor())
            })?);
            waits(1, cx).await;
        }
        self.hand(trial.to, true, false);
        if trial.ends != Ends::Throws {
            waits(160, cx).await;
        }
        let holds = self.point(trial.by, cx)?;
        let paces = self.watch.paces();
        let mut held = self.watch.takes();
        if !native::spans() && trial.ends != Ends::Escapes {
            // Its window was cut, once: from then on, how far it is from how
            // it is at the end.
            let last = *held.last().expect("a frame");
            by = (last.hand.at.x - last.window.x, last.hand.at.y - last.window.y);
            held.retain(|seen| {
                (seen.window.width, seen.window.height) == (last.window.width, last.window.height)
            });
        }
        if trial.ends == Ends::Escapes {
            self.hand(trial.to, true, true);
            waits(400, cx).await;
            self.hand(trial.to, true, false);
            held.extend(self.watch.takes().into_iter().take(1));
        }
        let up = Instant::now();
        self.hand(trial.to, false, false);
        self.native.is_told(Some(false), trial.to);
        waits(1200, cx).await;
        let after = self.watch.takes();

        // Held: how far what was taken is from the pointer, and how much later
        // it is there. The first two frames are before the press is seen.
        let far = |seen: &Seen| {
            let x = (seen.window.x + by.0 - seen.hand.at.x) as f32;
            let y = (seen.window.y + by.1 - seen.hand.at.y) as f32;
            x.hypot(y)
        };
        let mut fars: Vec<f32> = held.iter().map(far).collect();
        // The hand is still at the end.
        let rests = fars.last().copied().unwrap_or(f32::NAN);
        let mut late = Vec::new();
        for pair in held.windows(2) {
            let [before, seen] = pair else { continue };
            let went = f32::hypot(
                (seen.hand.at.x - before.hand.at.x) as f32,
                (seen.hand.at.y - before.hand.at.y) as f32,
            );
            let speed = went / (seen.at - before.at).as_secs_f32();
            if speed > 300. {
                late.push(far(seen) / speed * 1000.);
            }
        }
        let steps: Vec<f32> = held
            .windows(2)
            .map(|pair| f32::hypot(
                (pair[1].window.x - pair[0].window.x) as f32,
                (pair[1].window.y - pair[0].window.y) as f32,
            ))
            .collect();
        let stuck = held
            .windows(2)
            .zip(&steps)
            .filter(|(pair, step)| {
                **step == 0. && f32::hypot(
                    (pair[1].hand.at.x - pair[0].hand.at.x) as f32,
                    (pair[1].hand.at.y - pair[0].hand.at.y) as f32,
                ) > 4.
            })
            .count();
        fars.sort_by(f32::total_cmp);
        late.sort_by(f32::total_cmp);
        let of = |all: &[f32], share: f32| {
            all.get(((all.len().max(1) - 1) as f32 * share) as usize).copied().unwrap_or(f32::NAN)
        };
        self.says(&format!(
            "  held {} frames: {:.1} px from the pointer, {:.1} for 95 in 100, {:.1} at most; {:.1} px once the hand is still",
            held.len(), of(&fars, 0.5), of(&fars, 0.95), of(&fars, 1.), rests
        ));
        self.says(&format!(
            "  moved {} times: {:.1} ms between two, {:.1} for 95 in 100, {:.1} at most",
            paces.len(), of(&paces, 0.5), of(&paces, 0.95), of(&paces, 1.)
        ));
        self.says(&format!(
            "  later than the pointer by {:.1} ms, {:.1} for 95 in 100, {:.1} at most; {} frames where it didn't move though the hand did",
            of(&late, 0.5), of(&late, 0.95), of(&late, 1.), stuck
        ));
        if trial.ends != Ends::Escapes {
            // As it is lifted, it is a point and a half larger on each side.
            let off = f32::hypot((holds.x - trial.to.x) as f32, (holds.y - trial.to.y) as f32);
            if trial.ends != Ends::Throws {
                self.checks(&format!("the pointer is on what it took: {off:.1} px"), rests < 0.5 && off < 3.);
            }
            let first = sizes[0];
            let same = sizes.iter().filter(|(size, scale)| {
                let (Some(size), Some(first)) = (size, first.0) else { return false };
                // Lifted, it is three points larger.
                *scale == sizes[0].1 && (size.height - first.height).abs() < gpui::px(3.1)
            });
            let same = same.count() == sizes.len();
            self.checks("it is as large all along", same);
        }

        // Let go of: when it is within a pixel of its place for good.
        if let Some(last) = after.last() {
            let near = |seen: &&Seen| {
                (seen.window.x - last.window.x).abs() <= 1 && (seen.window.y - last.window.y).abs() <= 1
            };
            let lands = after.iter().rev().take_while(near).last();
            if let Some(lands) = lands {
                let took = lands.at.saturating_duration_since(up).as_millis();
                self.says(&format!("  settled {took} ms after it was let go of"));
                self.checks("it settles within 0.8 s", took < 800);
            }
        }
        let (on, place, rests) = self.window.update(cx, |pill, _, _| pill.rests_at())?;
        self.checks(
            &format!("it is at {:?} of screen {}, for {:?} of screen {}", place, on, trial.lands.1, trial.lands.0),
            (on, place) == trial.lands && rests,
        );
        let screen = self.screens[on];
        let after = self.window.update(cx, |pill, window, _| (pill.bar(), window.scale_factor()))?;
        self.checks("it is drawn for its screen", after.1 == screen.scale);
        let middle = self.point((0.5, 0.5), cx)?;
        self.checks("it is on its screen", screen.free.has(middle));
        let (hidden, settings) =
            cx.read_entity(&self.home, |home, _| (home.hidden, home.settings.clone()));
        let nothing = windows == cx.update(|cx| cx.windows().len())
            && !hidden
            && settings.writes == writes
            && settings.theme == was.theme;
        let is = self.window.update(cx, |pill, _, cx| pill.state(cx).1)?;
        self.checks("nothing was pressed", nothing && is == card);
        Ok(())
    }

    /// Pressed and let go of within reach of a click.
    async fn clicks(&mut self, by: (f32, f32), cx: &mut AsyncApp) -> anyhow::Result<()> {
        let at = self.comes(by, cx).await?;
        self.hand(at, true, false);
        self.native.is_told(Some(true), at);
        waits(40, cx).await;
        let near = Point { x: at.x + 2, y: at.y + 2 };
        self.hand(near, true, false);
        self.native.is_told(None, near);
        waits(50, cx).await;
        self.hand(near, false, false);
        self.native.is_told(Some(false), near);
        waits(700, cx).await;
        Ok(())
    }

    async fn all(&mut self, cx: &mut AsyncApp) -> anyhow::Result<()> {
        let screens = self.screens.clone();
        let first = screens[0].free;
        let there = |on: usize, x: f32, y: f32| {
            let free = screens[on.min(screens.len() - 1)].free;
            Point {
                x: free.x + (free.width as f32 * x) as i32,
                y: free.y + (free.height as f32 * y) as i32,
            }
        };
        let trial = |name, by, to, long, ends, lands| Trial { name, by, to, long, ends, lands };
        self.says(&format!("screens: {screens:?}"));
        let last = screens.len() - 1;
        // The ball is at the left of the bar, the buttons at its right.
        let mut trials = vec![
            trial("by its ball, to the bottom", (0.1, 0.5), there(0, 0.5, 0.8), 900, Ends::Stops, (0, Place::Bottom)),
            trial("by a button, thrown to the left", (0.93, 0.5), there(0, 0.3, 0.72), 260, Ends::Throws, (0, Place::Left)),
            trial("by its words, to a corner", (0.3, 0.6), there(0, 0.9, 0.1), 700, Ends::Stops, (0, Place::TopRight)),
            trial("put back", (0.75, 0.4), there(0, 0.4, 0.6), 500, Ends::Escapes, (0, Place::TopRight)),
            trial("in a flick", (0.5, 0.5), Point { x: first.x + first.width - 160, y: first.y + 480 }, 60, Ends::Throws, (0, Place::Right)),
        ];
        if last > 0 {
            trials.extend([
                trial("to the other screen", (0.1, 0.5), there(1, 0.5, 0.8), 1100, Ends::Stops, (1, Place::Bottom)),
                trial("by a button, back to the first", (0.93, 0.5), there(0, 0.55, 0.1), 900, Ends::Stops, (0, Place::Top)),
                trial("thrown to the other screen", (0.5, 0.5), there(1, 0.4, 0.5), 700, Ends::Throws, (1, Place::Right)),
                trial("slowly over the edge between them", (0.2, 0.5), there(0, 0.98, 0.5), 1600, Ends::Stops, (0, Place::Right)),
            ]);
        }
        for trial in &trials {
            self.drags(trial, cx).await?;
        }

        self.says("a click that slips");
        let was = self.window.update(cx, |pill, _, _| pill.rests_at())?;
        self.clicks((0.06, 0.5), cx).await?;
        let field = self.window.update(cx, |pill, _, cx| pill.state(cx).1)?;
        self.checks("on the bar, it opens the card", field);
        self.window.update(cx, |pill, _, cx| pill.closes(cx))?;
        waits(700, cx).await;
        self.clicks((0.9, 0.5), cx).await?;
        // The news it was about is gone: only the ball is left.
        let wide = self.window.update(cx, |pill, _, _| pill.bar())?.map(|bar| f32::from(bar.size.width));
        self.checks("on its button, it presses it", wide.is_some_and(|wide| wide < 40.));
        self.checks("the bar stays", self.window.update(cx, |pill, _, _| pill.rests_at())? == was);
        waits(1500, cx).await;

        // A card is held by what it says, and by the button that closes it.
        self.home.update(cx, |home, cx| {
            home.shown.view.lines = vec![Line::new(By::Notice, "The voice can't be reached for now.")];
            cx.notify();
        });
        waits(900, cx).await;
        for trial in [
            trial("a card, by its words", (0.5, 0.5), there(0, 0.5, 0.85), 700, Ends::Stops, (0, Place::Bottom)),
            trial("a card, by the button that closes it", (0.94, 0.4), there(0, 0.08, 0.5), 700, Ends::Stops, (0, Place::Left)),
        ] {
            self.drags(&trial, cx).await?;
        }
        self.home.update(cx, |home, cx| {
            home.shown.view.lines.clear();
            cx.notify();
        });
        waits(900, cx).await;

        if last > 0 {
            self.says("as on a Mac, where a window is on one screen at a time");
            tried::ON_ONE.store(true, Ordering::Relaxed);
            for trial in [
                trial("to the other screen", (0.1, 0.5), there(1, 0.4, 0.8), 1000, Ends::Stops, (1, Place::Bottom)),
                trial("and back", (0.5, 0.5), there(0, 0.5, 0.2), 1000, Ends::Stops, (0, Place::Top)),
            ] {
                self.drags(&trial, cx).await?;
            }
            tried::ON_ONE.store(false, Ordering::Relaxed);
            let window = self.native.area().expect("a window");
            self.checks("its window is whole again", window.width > 1000);

            self.says("another place is chosen in the settings");
            self.home.update(cx, |home, _| home.settings.puts(Place::BottomRight, &screens[1].name()));
            waits(1500, cx).await;
            self.checks("it goes to where it is told", self.window.update(cx, |pill, _, _| pill.rests_at())? == (1, Place::BottomRight, true));
        }
        Ok(())
    }
}

pub fn tried(folder: PathBuf) {
    gpui_platform::application().with_assets(fndn::Assets).run(move |cx| {
        fndn::init(cx);
        cx.set_quit_mode(QuitMode::Explicit);
        let shown = Shown {
            agent: Agent::Ready,
            view: View { status: Status::Listening, ..View::default() },
            // Something to say, with a button at its end.
            news: Some(News { id: 1, text: "I'll remember that you like it".into(), then: Then::Undo }),
            ..Shown::default()
        };
        let home = cx.new(|_| Home::still(Settings::default(), shown));
        tried::is(Some(Hand { at: Point { x: 900, y: 700 }, presses: false, escapes: false }));
        pill::open(home.clone(), cx);
        cx.spawn(async move |cx| {
            // It arrives first.
            waits(2000, cx).await;
            let window = cx.update(|cx| {
                cx.windows().into_iter().find_map(|window| window.downcast::<Pill>())
            });
            let native = window.and_then(|window| {
                window.update(cx, |_, window, _| Native::of(window)).ok().flatten()
            });
            let (Some(window), Some(native)) = (window, native) else {
                log::error!("drag: the pill isn't there");
                cx.update(|cx| cx.quit());
                return;
            };
            let watch = Watch::new(native);
            let screens = native::screens();
            let mut trials = Trials { home, window, native, watch, screens, told: String::new(), wrong: 0 };
            if let Err(error) = trials.all(cx).await {
                trials.says(&format!("stopped: {error:#}"));
                trials.wrong += 1;
            }
            let wrong = trials.wrong;
            trials.says(&format!("{wrong} wrong"));
            let _ = std::fs::write(folder.join("drag.txt"), &trials.told);
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}
