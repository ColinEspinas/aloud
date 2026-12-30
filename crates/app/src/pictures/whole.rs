//! The whole application with the real agent, told in writing what a file says,
//! a line each, and what came of it, written in another. Neither the
//! microphone nor the speakers are used, and nothing is kept with the system.
//!
//! To be run where the user doesn't see it: on a desktop of its own.
//!
//! `aloud --whole <folder>`: `steps.txt` is in it, and its `profile` has the
//! agent's program and the settings.

use crate::{
    home::Home,
    pill::{self, Pill},
    window::{self, Page},
};
use conversation::{Command, Status, engine::{Agent, Shown}};
use agents::Answer;
use gpui::{AppContext as _, AsyncApp, Entity, QuitMode};
use std::{
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
    process::Child,
    time::{Duration, Instant},
};

/// What is told of it, for what changes to be seen.
fn told(shown: &Shown, speed: f32) -> Vec<(&'static str, String)> {
    let view = &shown.view;
    let last = |by: &str| {
        let of = |line: &&conversation::Line| format!("{:?}", line.by).starts_with(by) && !line.going;
        view.lines.iter().rfind(of).map(|line| line.text.replace('\n', " / ")).unwrap_or_default()
    };
    let under_way: Vec<String> = shown
        .under_way
        .iter()
        .map(|one| format!("#{} {:?} “{}” {:?} now “{}” {:?}", one.id, one.what, one.name, one.stands, one.now, one.far))
        .collect();
    vec![
        ("agent", format!("{:?}", shown.agent)),
        ("status", format!("{:?}", view.status)),
        ("said by the user", last("User")),
        ("answer", last("Agent")),
        ("lines", view.lines.len().to_string()),
        ("doing", shown.doing.clone().unwrap_or_default()),
        ("under way", under_way.join(" | ")),
        ("news", format!("{:?}", shown.news)),
        ("asked", format!("{:?} for {:?}", view.asked, shown.asks_for)),
        ("set", format!("{:?}", shown.set)),
        ("speed", speed.to_string()),
        ("remembers", format!("{:?}", shown.remembers)),
        ("notes", format!("{:?}", shown.notes.is_some())),
        ("devices", format!("{:?}", shown.devices)),
        ("earlier", format!("{:?}", shown.earlier.iter().map(|one| &one.title).collect::<Vec<_>>())),
        ("goes on", format!("{:?}", shown.goes_on.as_ref().map(|one| &one.title))),
    ]
}

struct Trial {
    home: Entity<Home>,
    folder: PathBuf,
    began: Instant,
    was: Vec<(&'static str, String)>,
    out: String,
    started: Vec<Child>,
}

impl Trial {
    fn writes(&mut self, line: &str) {
        let _ = writeln!(self.out, "{:7.1} {line}", self.began.elapsed().as_secs_f32());
        let _ = fs::write(self.folder.join("told.txt"), &self.out);
    }

    /// Looks for `limit` at most, until `done`, and answers yes to what is
    /// asked.
    async fn looks(&mut self, limit: f32, done: impl Fn(&Shown) -> bool, cx: &mut AsyncApp) -> bool {
        let (from, mut since) = (Instant::now(), None);
        let mut asked: Option<Instant> = None;
        while from.elapsed().as_secs_f32() < limit {
            cx.background_executor().timer(Duration::from_millis(40)).await;
            let (shown, speed) =
                cx.read_entity(&self.home, |home, _| (home.shown.clone(), home.settings.manner.speed));
            let is = told(&shown, speed);
            for (at, (name, now)) in is.iter().enumerate() {
                if self.was.get(at).is_none_or(|(_, was)| was != now) {
                    self.writes(&format!("  {name}: {now}"));
                }
            }
            self.was = is;
            if shown.view.asked.is_some() {
                // Seen before it is answered.
                if asked.get_or_insert_with(Instant::now).elapsed() > Duration::from_millis(1500) {
                    asked = None;
                    self.writes("yes");
                    let _ = self.shoots("asked", cx);
                    cx.read_entity(&self.home, |home, _| home.tell(Command::Answer(Answer::Allow)));
                    cx.background_executor().timer(Duration::from_millis(300)).await;
                }
                since = None;
            } else if done(&shown) {
                if since.get_or_insert_with(Instant::now).elapsed() > Duration::from_millis(1200) {
                    return true;
                }
            } else {
                since = None;
            }
        }
        false
    }

    fn shoots(&mut self, name: &str, cx: &mut AsyncApp) -> anyhow::Result<()> {
        for window in cx.update(|cx| cx.windows()) {
            let what = match (window.downcast::<Pill>().is_some(), cx.update(|cx| window::opened(cx))) {
                (true, _) => "ball",
                (_, Some(main)) if main.window_id() == window.window_id() => "window",
                _ => continue,
            };
            let picture = window.update(cx, |_, window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
                window.render_to_image()
            })??;
            picture.save(self.folder.join(format!("{name}-{what}.png")))?;
        }
        Ok(())
    }

    async fn goes(&mut self, step: &str, cx: &mut AsyncApp) -> anyhow::Result<()> {
        self.writes(step);
        let (what, rest) = step.split_once(' ').unwrap_or((step, ""));
        let tell = |command: Command, cx: &mut AsyncApp| {
            cx.read_entity(&self.home, |home, _| home.tell(command));
        };
        let rests = |shown: &Shown| {
            // Without what it hears with, it never gets to listen.
            matches!(shown.view.status, Status::Listening | Status::Starting)
                && shown.view.lines.iter().all(|line| !line.going)
        };
        match what {
            ">" => {
                tell(Command::Tell(rest.into()), cx);
                cx.background_executor().timer(Duration::from_millis(400)).await;
                if !self.looks(60., rests, cx).await {
                    self.writes("STILL GOING after 60 s");
                }
            }
            "news" => {
                let came = self.looks(rest.parse()?, |shown| shown.news.is_some(), cx).await;
                self.writes(if came { "news came" } else { "NO NEWS" });
            }
            "over" => {
                let none = |shown: &Shown| shown.under_way.iter().all(|one| !one.goes());
                let over = self.looks(rest.parse()?, none, cx).await;
                self.writes(if over { "nothing is under way" } else { "STILL UNDER WAY" });
            }
            "waits" => {
                self.looks(rest.parse()?, |_| false, cx).await;
            }
            "runs" => {
                let mut words = rest.split('|');
                let program = words.next().unwrap_or_default();
                self.started.push(std::process::Command::new(program).args(words).spawn()?);
                cx.background_executor().timer(Duration::from_secs(2)).await;
            }
            "closes" => {
                for mut started in self.started.drain(..) {
                    let _ = started.kill();
                }
            }
            "does-it" => {
                let lesson = cx.read_entity(&self.home, |home, _| home.shown.under_way.last().map(|one| one.id));
                tell(Command::DoIt(lesson.unwrap_or_default()), cx);
            }
            "anew" => {
                self.home.update(cx, |home, cx| home.begins(cx));
                self.looks(30., |shown| shown.agent == Agent::Ready && shown.view.lines.is_empty(), cx).await;
            }
            "notes" => tell(Command::TakeNotes, cx),
            "goes-on" => {
                let first = cx.read_entity(&self.home, |home, _| home.shown.earlier.first().map(|one| one.id.clone()));
                anyhow::ensure!(first.is_some(), "there is nothing earlier");
                tell(Command::GoOn(first.unwrap_or_default()), cx);
                self.looks(30., |shown| shown.agent == Agent::Ready && rests(shown), cx).await;
            }
            "window" => {
                let page = match rest {
                    "settings" => Page::Settings,
                    "earlier" => {
                        let first = cx.read_entity(&self.home, |home, _| home.shown.earlier.first().map(|one| one.id.clone()));
                        first.map_or(Page::Left, Page::Entry)
                    }
                    _ => Page::Left,
                };
                let home = self.home.clone();
                cx.update(|cx| window::open(&home, page, cx));
                cx.background_executor().timer(Duration::from_millis(1500)).await;
            }
            "shoot" => self.shoots(rest, cx)?,
            _ => anyhow::bail!("no such step: {step}"),
        }
        Ok(())
    }
}

async fn all(trial: &mut Trial, folder: &Path, cx: &mut AsyncApp) -> anyhow::Result<()> {
    let ready = trial.looks(45., |shown| shown.agent == Agent::Ready, cx).await;
    anyhow::ensure!(ready, "the agent isn't ready");
    let steps = fs::read_to_string(folder.join("steps.txt"))?;
    for step in steps.lines().map(str::trim).filter(|step| !step.is_empty()) {
        if let Err(error) = trial.goes(step, cx).await {
            trial.writes(&format!("FAILED: {error:#}"));
        }
    }
    Ok(())
}

pub fn tried(folder: PathBuf) {
    gpui_platform::application().with_assets(fndn::Assets).run(move |cx| {
        fndn::init(cx);
        crate::awake::stay(cx);
        cx.set_quit_mode(QuitMode::Explicit);
        let start = crate::home::Start {
            folder: folder.join("profile"),
            trying: true,
            silent: true,
            was: crate::updating::Was::default(),
            kept: crate::updating::Kept::of(&folder, true),
        };
        let settings = crate::home::settings(&start.folder);
        crate::home::apply_theme(&settings, cx);
        let home = match Home::open(&start, settings, cx) {
            Ok(home) => home,
            Err(error) => {
                log::error!("it could not start: {error:#}");
                return cx.quit();
            }
        };
        crate::overlay::open(&home, cx);
        pill::open(home.clone(), cx);
        cx.spawn(async move |cx| {
            let mut trial = Trial {
                home,
                folder: folder.clone(),
                began: Instant::now(),
                was: Vec::new(),
                out: String::new(),
                started: Vec::new(),
            };
            if let Err(error) = all(&mut trial, &folder, cx).await {
                trial.writes(&format!("FAILED: {error:#}"));
            }
            trial.writes("the end");
            for mut started in trial.started.drain(..) {
                let _ = started.kill();
            }
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}
