//! The trial itself, once on the hidden desktop.

use crate::{
    counted, desk, sees, serves, works,
    ui::{self, ASKS, App, BEGAN, EDITORS, OURS, Sign, Tried, Ui, WAYS, WEB, Way},
};
use std::{
    cell::Cell,
    fs::File,
    io::Write as _,
    path::{Path, PathBuf},
    sync::mpsc::channel,
    thread::sleep,
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::{HWND, RECT},
    System::{DataExchange::GetClipboardSequenceNumber, Variant::VARIANT},
    UI::{
        Accessibility::{
            TreeScope_Descendants, UIA_IsKeyboardFocusablePropertyId, UIA_IsOffscreenPropertyId,
        },
        HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext},
        WindowsAndMessaging::*,
    },
};

#[derive(Clone, Copy, PartialEq)]
enum State {
    Behind,
    Covered,
    Minimised,
}

const STATES: [(State, &str); 3] =
    [(State::Behind, "behind"), (State::Covered, "covered"), (State::Minimised, "minimised")];

/// What came of one try.
struct Came {
    app: String,
    state: &'static str,
    what: String,
    way: String,
    worked: bool,
    took: Duration,
    /// What it did besides, that the user might feel.
    besides: Vec<String>,
}

struct Trial {
    told: File,
    came: Vec<Came>,
    turn: usize,
    user: HWND,
}

pub fn run(folder: &Path, given: &[String]) {
    // SAFETY: it says how this program counts.
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    counted::begin(ui::ours);
    let given: Vec<(&str, PathBuf)> = given
        .iter()
        .filter_map(|one| one.split_once('='))
        .map(|(name, path)| (name, PathBuf::from(path)))
        .collect();
    let shelf = given.iter().find(|(name, _)| *name == "shelf").map(|(_, path)| path.clone());
    // `works=yes` tries the doer itself; `works=wakes`, with pages given the
    // keyboard of their own application.
    let works = given.iter().find(|(name, _)| *name == "works").map(|(_, how)| how.ends_with("wakes"));
    let program = std::env::current_exe().expect("this program");
    let job = desk::Job::new();
    let user = desk::start(&job, &program, &["--user", &folder.join("user.log").display().to_string()], &[])
        .expect("the user's window");
    let user = window_of("The user is here", Some(user.id), 5).expect("the user's window");
    let mut trial = Trial {
        told: File::create(folder.join("trial.txt")).expect("a file to write in"),
        came: Vec::new(),
        turn: 0,
        user,
    };
    // Its own window is tried when no other is given.
    let mut all: Vec<(&str, PathBuf)> =
        given.iter().filter(|(name, _)| !matches!(*name, "shelf" | "works")).cloned().collect();
    if all.is_empty() {
        all.push(("plain", program.clone()));
    }
    // SAFETY: it only gives a number.
    let clipboard = unsafe { GetClipboardSequenceNumber() };
    for (name, path) in all {
        let book = folder.join(format!("{name}.log"));
        let started = match name {
            "plain" => desk::start(&job, &path, &["--plain", &book.display().to_string()], &[]),
            "forms" | "wpf" | "wpf-soft" | "winui" => {
                desk::start(&job, &path, &[&book.display().to_string(), if name.ends_with("-soft") { "soft" } else { "" }], &[])
            }
            _ => {
                let mut page = serves::begin(File::create(&book).expect("a file"), shelf.clone());
                if shelf.is_some() {
                    page.push_str("shelf/editors.html");
                }
                browser(&job, name, &path, folder, &page)
            }
        };
        let Some(started) = started else { continue };
        let web = !matches!(name, "plain" | "forms" | "wpf" | "wpf-soft" | "winui");
        let title = if web { "Trial page".to_string() } else { format!("Trial {}", name.trim_end_matches("-soft")) };
        match works {
            Some(wakes) => trial.works(name, &title, book, web, folder, wakes),
            None => trial.with(name, &title, book, web, folder, shelf.is_some()),
        }
        started.end();
        sleep(Duration::from_millis(500));
    }
    // SAFETY: it only gives a number.
    let now = unsafe { GetClipboardSequenceNumber() };
    let user = std::fs::read_to_string(folder.join("user.log")).unwrap_or_default();
    trial.say(&format!("\nthe user's window wrote, all along: {:?}", user.lines().collect::<Vec<_>>()));
    trial.say(&format!("the clipboard changed {} times meanwhile", now.wrapping_sub(clipboard)));
    trial.table();
}

fn browser(job: &desk::Job, name: &str, path: &Path, folder: &Path, page: &str) -> Option<desk::Started> {
    let profile = folder.join(format!("profile-{name}"));
    std::fs::create_dir_all(&profile).ok()?;
    if name == "electron" {
        let made = folder.join("electron");
        std::fs::create_dir_all(&made).ok()?;
        std::fs::write(made.join("main.js"), include_str!("apps/electron.js")).ok()?;
        std::fs::write(made.join("package.json"), r#"{"name":"trial","main":"main.js"}"#).ok()?;
        let (made, profile) = (made.display().to_string(), profile.display().to_string());
        // Electron starts nothing when something follows the address of a page.
        return desk::start(job, path, &[&made, &profile, page], &[]);
    }
    if name == "firefox" {
        return desk::start(job, path, &["-no-remote", "-profile", &profile.display().to_string(), page], &[]);
    }
    desk::start(
        job,
        path,
        &[
            &format!("--user-data-dir={}", profile.display()),
            "--no-first-run",
            "--no-default-browser-check",
            "--disable-sync",
            "--disable-background-networking",
            "--disable-component-update",
            // On a desktop nobody sees, they take themselves for covered, and
            // hide their pages: these are to be tried partly in sight first,
            // and hidden once minimised.
            if name.contains("-asis") { "--no-pings" } else { "--disable-features=CalculateNativeWinOcclusion" },
            "--mute-audio",
            "--window-position=40,40",
            "--window-size=860,900",
            page,
        ],
        &[],
    )
}

fn window_of(title: &str, process: Option<u32>, seconds: u64) -> Option<HWND> {
    let until = Instant::now() + Duration::from_secs(seconds);
    loop {
        let found = ui::windows().into_iter().find(|window| {
            ui::title_of(*window).starts_with(title)
                && process.is_none_or(|process| ui::process_of(*window) == process)
        });
        if found.is_some() || Instant::now() > until {
            return found;
        }
        sleep(Duration::from_millis(50));
    }
}

/// What is carried to the thread that does it.
struct Carried<T>(T);
// SAFETY: the windows are only named by their numbers, and what Windows gives
// for those who can't see is shared by every thread.
unsafe impl<T> Send for Carried<T> {}

impl Trial {
    fn say(&mut self, what: &str) {
        let _ = writeln!(self.told, "{what}");
    }

    fn works(&mut self, name: &str, title: &str, book: PathBuf, web: bool, folder: &Path, wakes: bool) {
        self.say(&format!("\n== {name}, by the doer{}", if wakes { ", woken" } else { "" }));
        let Some(top) = window_of(title, None, 40) else {
            return self.say("its window never came");
        };
        sleep(Duration::from_millis(1500));
        // SAFETY: it only gives a number.
        let thread = unsafe { GetWindowThreadProcessId(top, None) };
        let app = App { name: name.into(), top, process: ui::process_of(top), thread, book, web, read: Cell::new(0) };
        self.put(&app, State::Behind);
        works::run(&app, folder, &works::How { wakes, sleeps: true, users: None, until: None, only: &[] }, &mut |line| self.say(line));
    }

    fn with(
        &mut self,
        name: &str,
        title: &str,
        book: PathBuf,
        web: bool,
        folder: &Path,
        editors: bool,
    ) {
        self.say(&format!("\n== {name}"));
        let start = Instant::now();
        let Some(top) = window_of(title, None, 40) else {
            return self.say("its window never came");
        };
        self.say(&format!("its window came in {:?}", start.elapsed()));
        // SAFETY: it only gives a number.
        let thread = unsafe { GetWindowThreadProcessId(top, None) };
        let app = App {
            name: name.into(),
            top,
            process: ui::process_of(top),
            thread,
            book,
            web,
            read: Cell::new(0),
        };
        sleep(Duration::from_millis(1500));
        let opened = app.news();
        let woke = app.awake() || opened.iter().any(|line| line.contains("activated") || line.starts_with('!'));
        self.say(&format!("opened to stay behind: {}, wrote {opened:?}", if woke { "it woke up" } else { "it slept on" }));
        // Seen, then out of sight before anything asks what is in it.
        if name.ends_with("-late") {
            // SAFETY: it only moves a window of the trial.
            let _ = unsafe { ShowWindowAsync(top, SW_SHOWMINNOACTIVE) };
            sleep(Duration::from_millis(3000));
            self.say(&format!("minimised before it was asked anything, wrote {:?}", app.news()));
        }
        let ui = Ui::new(true);
        let start = Instant::now();
        let first = ui.find(&app, "Save", &[windows::Win32::UI::Accessibility::UIA_ButtonControlTypeId]);
        self.say(&format!("its first button is told after {:?}: {}", start.elapsed(), first.is_ok()));
        for (state, called) in STATES {
            self.put(&app, state);
            app.send_to_sleep();
            sleep(Duration::from_millis(400));
            self.say(&format!("\n-- {name}, {called}: wrote {:?}", app.news()));
            self.see(&ui, &app, called, folder, "before");
            if web && editors {
                for way in EDITORS.iter().flatten() {
                    let _ = self.try_one(&ui, &app, called, way);
                }
                self.see(&ui, &app, called, folder, "after");
                continue;
            }
            for way in WAYS.iter().chain(if web { WEB } else { &[] }) {
                let _ = self.try_one(&ui, &app, called, way);
            }
            // The same through what gives the keyboard first, as it does when
            // it isn't told not to.
            if state == State::Behind {
                let loud = Ui::new(false);
                for way in WAYS.iter().filter(|way| matches!(way.way, "Invoke" | "Value" | "Toggle" | "Select")) {
                    self.turn += 1;
                    self.try_named(&loud, &app, called, way, &format!("{}, focus left as it comes", way.way));
                }
            }
            self.see(&ui, &app, called, folder, "after");
            for (asks, answers) in ASKS {
                if self.try_one(&ui, &app, called, asks) {
                    self.see(&ui, &app, called, folder, "asking");
                }
                if !self.try_one(&ui, &app, called, answers) {
                    // For the next to find it as it was.
                    self.try_named(&ui, &app, called, &ASKS[0].1, "BM_CLICK posted, to get out of it");
                }
            }
        }
        self.bring_back(&ui, &app, folder);
    }

    /// Brings a minimised window back under the others, for it to be seen by
    /// the agent and not to be in the user's way.
    fn bring_back(&mut self, ui: &Ui, app: &App, folder: &Path) {
        app.news();
        let start = Instant::now();
        // SAFETY: it only moves a window of the trial.
        unsafe {
            let _ = ShowWindow(app.top, SW_SHOWNOACTIVATE);
            let _ = SetWindowPos(app.top, Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE);
        }
        ui::settle(app.top);
        let took = start.elapsed();
        sleep(Duration::from_millis(500));
        let order: Vec<String> = ui::windows().into_iter().map(ui::title_of).collect();
        self.say(&format!("\nbrought back under the others in {took:?}: awake {}, {order:?}, wrote {:?}", app.awake(), app.news()));
        self.see(ui, app, "brought back", folder, "brought back");
    }

    /// Puts the window where it is tried from.
    fn put(&mut self, app: &App, state: State) {
        // SAFETY: each only moves a window of the trial.
        unsafe {
            if state == State::Minimised {
                let _ = ShowWindowAsync(app.top, SW_SHOWMINNOACTIVE);
            } else {
                let _ = ShowWindowAsync(app.top, SW_SHOWNOACTIVATE);
            }
            sleep(Duration::from_millis(500));
            let mut rect = RECT::default();
            let _ = GetWindowRect(app.top, &mut rect);
            let over = match state {
                // Beside it, in front.
                State::Behind => (1000, 40, 700, 500),
                _ => (rect.left.max(0) - 20, rect.top.max(0) - 20, 1200, 1100),
            };
            let _ = SetWindowPos(self.user, None, over.0, over.1, over.2, over.3, SWP_NOACTIVATE | SWP_NOZORDER);
            // Windows raises no window for a program that isn't in front, but
            // lets it lower one.
            let _ = SetWindowPos(app.top, Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE);
        }
        sleep(Duration::from_millis(300));
        let order: Vec<String> = ui::windows().into_iter().map(ui::title_of).collect();
        self.say(&format!("from the front to the back: {order:?}"));
    }

    fn see(&mut self, ui: &Ui, app: &App, state: &'static str, folder: &Path, when: &str) {
        if app.web {
            let all = std::fs::read_to_string(&app.book).unwrap_or_default();
            let last = all.lines().rfind(|line| line.starts_with("each second")).unwrap_or_default();
            self.say(&format!("{when}: the page, {last}"));
        }
        let start = Instant::now();
        // SAFETY: every object is counted.
        let parts = unsafe {
            let count = |offscreen: bool| {
                let focusable = ui.automation.CreatePropertyCondition(UIA_IsKeyboardFocusablePropertyId, &VARIANT::from(true))?;
                let seen = ui.automation.CreatePropertyCondition(UIA_IsOffscreenPropertyId, &VARIANT::from(offscreen))?;
                let both = ui.automation.CreateAndCondition(&focusable, &seen)?;
                ui.automation.ElementFromHandle(app.top)?.FindAll(TreeScope_Descendants, &both)?.Length()
            };
            (count(false), count(true))
        };
        let read = start.elapsed();
        self.say(&format!("{when}: parts said to be in sight {:?}, out of sight {:?}, in {read:?}", parts.0.ok(), parts.1.ok()));
        let start = Instant::now();
        let printed = sees::printed(app.top);
        let took = start.elapsed();
        let again = sees::printed(app.top);
        match &printed {
            Some(picture) => {
                let (lit, orange) = picture.told();
                let moves = again.map_or(0, |again| again.differs(picture));
                self.say(&format!("{when}: printed {}x{} in {took:?}: {lit} % drawn, the surface {}, {moves} pixels differ in a second one", picture.width, picture.height, if orange { "seen" } else { "missing" }));
                picture.save(&folder.join(format!("{}-{state}-{when}-printed.bmp", app.name)));
                self.came.push(Came { app: app.name.clone(), state, what: format!("a picture, {when}"), way: "PrintWindow".into(), worked: orange, took, besides: Vec::new() });
            }
            None => self.say(&format!("{when}: it can't be printed")),
        }
        if when == "after" {
            match sees::captured(app.top) {
                Ok((picture, took)) => {
                    let (lit, orange) = picture.told();
                    self.say(&format!("{when}: captured {}x{} in {took:?}: {lit} % drawn, the surface {}", picture.width, picture.height, if orange { "seen" } else { "missing" }));
                    self.came.push(Came { app: app.name.clone(), state, what: "a picture, after".into(), way: "Graphics.Capture".into(), worked: orange, took, besides: Vec::new() });
                }
                Err(why) => {
                    self.say(&format!("{when}: captured: {why}"));
                    self.came.push(Came { app: app.name.clone(), state, what: "a picture, after".into(), way: "Graphics.Capture".into(), worked: false, took: Duration::ZERO, besides: vec![why] });
                }
            }
        }
    }

    fn try_one(&mut self, ui: &Ui, app: &App, state: &'static str, way: &Way) -> bool {
        self.turn += 1;
        self.try_named(ui, app, state, way, way.way)
    }

    fn try_named(&mut self, ui: &Ui, app: &App, state: &'static str, way: &Way, called: &str) -> bool {
        app.send_to_sleep();
        sleep(Duration::from_millis(40));
        app.news();
        if let Ok(mut ours) = OURS.lock() {
            ours.clear();
        }
        if let Ok(mut began) = BEGAN.lock() {
            *began = None;
        }
        let start = Instant::now();
        // It may wait for a question to be answered: it isn't waited for.
        let (answer, answered) = channel();
        let carried = Carried((ui.automation.clone(), App { name: app.name.clone(), book: app.book.clone(), read: Cell::new(app.read.get()), ..*app }));
        let (does, turn) = (way.does, self.turn);
        std::thread::spawn(move || {
            let carried = carried;
            let Carried((automation, app)) = carried;
            let done: Tried = does(&Ui { automation }, &app, turn);
            let _ = answer.send(Carried(done));
        });
        let done = match answered.recv_timeout(Duration::from_secs(5)) {
            Ok(Carried(done)) => done,
            Err(_) => Err("it never came back".into()),
        };
        let returned = start.elapsed();
        // What was looked for before it was found isn't counted.
        let start = BEGAN.lock().ok().and_then(|began| *began).unwrap_or(start);
        let mut news = Vec::new();
        let (worked, took, said) = match done {
            Err(why) => (false, start.elapsed(), why),
            Ok(Sign::Seen(worked, said)) => (worked, start.elapsed(), said),
            Ok(Sign::Says(wanted, part)) => {
                let until = Instant::now() + Duration::from_millis(1200);
                loop {
                    news.extend(app.news());
                    if news.iter().any(|line| line.starts_with(&wanted)) {
                        break (true, start.elapsed(), String::new());
                    }
                    if Instant::now() > until {
                        if part.is_some_and(|(part, text)| ui::holds(&part, &text)) {
                            break (false, start.elapsed(), "it shows it, and the application wasn't told".into());
                        }
                        break (false, start.elapsed(), format!("“{wanted}” never came"));
                    }
                    sleep(Duration::from_millis(3));
                }
            }
        };
        sleep(Duration::from_millis(120));
        news.extend(app.news());
        let mut besides = Vec::new();
        if app.awake() {
            besides.push("woke up".to_string());
        }
        let order = ui::windows();
        let place = |window: HWND| order.iter().position(|one| *one == window).unwrap_or(usize::MAX);
        if place(app.top) < place(self.user) {
            besides.push("rose over the user's".to_string());
            // SAFETY: it only moves a window of the trial.
            unsafe {
                let _ = SetWindowPos(app.top, Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE);
            }
        }
        // SAFETY: it only looks at the window.
        if state == "minimised" && !unsafe { IsIconic(app.top) }.as_bool() {
            besides.push("came back from the bar".to_string());
            self.put(app, State::Minimised);
        }
        besides.extend(news.iter().filter(|line| line.starts_with('!')).map(|line| format!("it {}", line.trim_start_matches('!'))));
        if let Ok(mut ours) = OURS.lock() {
            besides.append(&mut ours);
        }
        if said.contains("wasn't told") {
            besides.push(said.clone());
        }
        besides.sort();
        besides.dedup();
        news.retain(|line| !line.starts_with("each second") && !line.starts_with('!'));
        self.say(&format!(
            "{} {} [{called}] {:.0} ms (back after {:.0}){}{}  | {}",
            if worked { "yes" } else { "NO " },
            way.what,
            took.as_secs_f64() * 1000.,
            returned.as_secs_f64() * 1000.,
            if said.is_empty() { String::new() } else { format!(": {said}") },
            if besides.is_empty() { String::new() } else { format!("  !! {}", besides.join(", ")) },
            news.join(" ; "),
        ));
        self.came.push(Came {
            app: app.name.clone(),
            state,
            what: way.what.into(),
            way: called.into(),
            worked,
            took,
            besides,
        });
        // Nothing left open for the next one.
        // SAFETY: it only closes what is open.
        unsafe {
            let _ = PostMessageW(Some(app.top), WM_CANCELMODE, Default::default(), Default::default());
        }
        worked
    }

    /// One line for each way, one column for each application, a letter for
    /// each state.
    fn table(&mut self) {
        let mut apps: Vec<String> = Vec::new();
        let mut ways: Vec<(String, String)> = Vec::new();
        for came in &self.came {
            if !apps.contains(&came.app) {
                apps.push(came.app.clone());
            }
            let way = (came.what.clone(), came.way.clone());
            if !ways.contains(&way) {
                ways.push(way);
            }
        }
        let mut lines = vec![
            "\n== behind / covered / minimised: ms, or - when it didn't work; S: it shows it and the application wasn't told; w: it woke up; R: it rose; F: it asked for the front; P: pointer or keyboard; C: clipboard".to_string(),
            format!("| what | way | {} |", apps.join(" | ")),
        ];
        for (what, way) in ways {
            let cells: Vec<String> = apps
                .iter()
                .map(|app| {
                    let one = |state: &str| {
                        self.came
                            .iter()
                            .find(|came| &came.app == app && came.state == state && came.what == what && came.way == way)
                            .map_or("·".to_string(), |came| {
                                let besides = came.besides.join(" ");
                                let mut cell = if came.worked { format!("{:.0}", came.took.as_secs_f64() * 1000.) } else { "-".into() };
                                for (sign, said) in [("S", "wasn't told"), ("w", "woke"), ("R", "rose"), ("F", "front"), ("P", "pointer"), ("C", "clipboard"), ("B", "came back from")] {
                                    if besides.contains(said) {
                                        cell.push_str(sign);
                                    }
                                }
                                cell
                            })
                    };
                    STATES.map(|(_, state)| one(state)).join(" / ")
                })
                .collect();
            lines.push(format!("| {what} | {way} | {} |", cells.join(" | ")));
        }
        for line in lines {
            self.say(&line);
        }
    }
}
