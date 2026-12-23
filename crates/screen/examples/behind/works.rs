//! The real thing: the doer, at work in a window that isn't in front, by the
//! steps an agent writes. What the application writes down tells whether it
//! was done.

use crate::{sees::Picture, ui::{self, App}};
use screen::{
    behind::WAKES_PAGES,
    doer::{Doer, Happened, Manners, Outcome, Pace},
    leave::Request,
    machine::Machine,
    risk::Question,
    script::{Part, Splitter},
    view::View,
};
use std::{
    path::Path,
    sync::{
        Arc,
        atomic::Ordering,
        mpsc::{Receiver, channel},
    },
    thread::sleep,
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::HWND,
    System::Power::{CallNtPowerInformation, ES_DISPLAY_REQUIRED, SystemExecutionState},
};

/// What is done, with the name and the role of what it is done to between
/// braces, and what the application writes once it is.
pub const STEPS: &[(&str, &str, &str)] = &[
    ("write in a field", "/set {field Name} \"Élodie 👋\"", "name=Élodie 👋"),
    ("write over it", "/set {field Name} \"Milo\"", "name=Milo"),
    ("write at the end of it", "/click {field Name}\n/type \" Arden\"", "name=Milo Arden"),
    (
        "write a long text",
        "/set {field Notes} \"He is allergic to nuts, and has to be home by six on Wednesdays. Thank you, Lina.\"",
        "notes=He is allergic to nuts, and has to be home by six on Wednesdays. Thank you, Lina.",
    ),
    ("tick", "/click {checkbox Round corners}", "corners on"),
    ("choose", "/click {option Red}", "colour red"),
    ("choose in a list", "/set {list box Size} \"Medium\"", "size=Medium"),
    ("write a letter", "/set {field Letter} \"Dear Lina\"", "letter=Dear Lina"),
    ("press a button", "/click {button Save}", "save"),
    ("Enter in a field", "/click {field Name}\n/key enter", "save"),
    ("a shortcut", "/key ctrl+s", "shortcut save"),
    ("scroll", "/scroll {item Line 2} down 5", ""),
    ("choose a line", "/click {item Line}", "line="),
    ("a menu", "/click {menu item File}", "menu open"),
    ("a button that asks", "/click {button Ask}", "dialog open"),
    ("its answer", "/click {button Keep}", "keep"),
    ("a right click", "/click {button Save} right", ""),
];

/// Those that tell whether a window answers.
#[allow(dead_code)]
pub const A_FEW: &[&str] =
    &["write in a field", "write over it", "write a letter", "press a button", "Enter in a field"];

/// How the window is tried.
pub struct How<'a> {
    /// Pages are given the keyboard of their own application.
    pub wakes: bool,
    /// The keyboard is taken from it before each step, as when the user goes
    /// elsewhere: not where they really are elsewhere.
    pub sleeps: bool,
    /// The window the user is in, when it isn't the one made for that.
    pub users: Option<HWND>,
    /// When its share of the time is over.
    pub until: Option<Instant>,
    /// Only these steps, when there are any.
    pub only: &'a [&'a str],
}

/// Whether a program asks for the screen to stay on: this one does while it
/// works in a page.
pub fn stays_lit() -> bool {
    let mut state = 0_u32;
    // SAFETY: the number is written to during the call only.
    let told = unsafe {
        CallNtPowerInformation(SystemExecutionState, None, 0, Some((&raw mut state).cast()), 4)
    };
    told.is_ok() && state & ES_DISPLAY_REQUIRED.0 != 0
}

struct Work {
    doer: Doer,
    happened: Receiver<Happened>,
    view: Option<View>,
}

impl Work {
    /// `message` with the numbers of what it names, when it is all there.
    fn named(&self, message: &str) -> Option<String> {
        let mut said = String::new();
        let mut left = message;
        while let Some((before, after)) = left.split_once('{') {
            let (wanted, after) = after.split_once('}')?;
            let found = self.view.as_ref()?.elements.iter().find(|one| {
                // One of several lines is a document in some.
                let role = if one.element.role == "document" { "field" } else { one.element.role };
                wanted.strip_prefix(role).is_some_and(|name| {
                    let name = name.trim();
                    one.element.name == name || name == "Line" && one.element.name.starts_with("Line ")
                })
            })?;
            said.push_str(before);
            said.push_str(&format!("#{}", found.number));
            left = after;
        }
        said.push_str(left);
        Some(said)
    }

    /// What came of it, and what was asked.
    fn does(&mut self, message: &str) -> (Option<Outcome>, Vec<String>) {
        let mut splitter = Splitter::default();
        let mut parts = splitter.push(message);
        parts.extend(splitter.finish());
        for part in parts {
            if let Part::Do(step) = part {
                self.doer.step(step);
            }
        }
        self.doer.finish();
        let mut asked = Vec::new();
        loop {
            match self.happened.recv_timeout(Duration::from_secs(20)) {
                Ok(Happened::Asks(question)) => {
                    // No window comes up on a desktop nobody sees.
                    let comes_up = matches!(question, Question::Front(_));
                    asked.push(format!("{question:?}"));
                    self.doer.answer(!comes_up);
                }
                Ok(Happened::Finished(outcome)) => {
                    if let Some((_, view)) = &outcome.next {
                        self.view = Some(view.clone());
                    }
                    return (Some(*outcome), asked);
                }
                Ok(_) => {}
                Err(_) => return (None, asked),
            }
        }
    }
}

fn saved(pixels: screen::machine::Done<screen::machine::Pixels>, to: &Path) -> String {
    match pixels {
        Ok(pixels) => {
            let picture = Picture {
                width: pixels.width as i32,
                height: pixels.height as i32,
                bytes: pixels.bytes,
            };
            picture.save(to);
            format!("{}x{}", picture.width, picture.height)
        }
        Err(why) => why.0,
    }
}

pub fn run(app: &App, folder: &Path, how: &How, say: &mut dyn FnMut(&str)) {
    WAKES_PAGES.store(how.wakes, Ordering::SeqCst);
    let Some(machine) = screen::only(app.top.0 as isize) else {
        return say("no such window");
    };
    // Those of the trial only: the others are nobody's business.
    let order = || {
        let all = ui::windows().into_iter().map(|one| (ui::process_of(one), ui::title_of(one)));
        all.filter(|(process, title)| {
            title == "The user is here" || *process == app.process && !title.is_empty()
        })
        .map(|(_, title)| title)
        .collect::<Vec<_>>()
    };
    say(&format!("from the front to the back: {:?}", order()));
    say(&format!("its windows: {:?}", machine.frames().into_iter().map(|frame| (frame.title, frame.area)).collect::<Vec<_>>()));
    let (tell, happened) = channel();
    let doer = Doer::start(machine.clone() as Arc<dyn Machine>, move |what| {
        let _ = tell.send(what);
    })
    .expect("the doer");
    doer.manners(Manners { pace: Pace::Fast, ..Manners::default() });
    doer.begin(Request::default());
    let mut work = Work { doer, happened, view: None };
    let start = Instant::now();
    let (seen, _) = work.does("/look");
    match seen.and_then(|seen| seen.next) {
        Some((told, _)) => say(&format!("seen in {:?}:\n{told}", start.elapsed())),
        None => say("it can't be seen"),
    }
    if let Some(display) = machine.displays().first()
        && let Ok(pixels) = machine.pixels(display.area)
    {
        let whole = Picture {
            width: pixels.width as i32,
            height: pixels.height as i32,
            bytes: pixels.bytes,
        };
        let (drawn, surface) = whole.told();
        say(&format!("its picture: {drawn} % drawn, the surface {}", if surface { "seen" } else { "missing" }));
    }
    say(&format!("the screen is asked to stay on: {}", stays_lit()));
    for (what, message, sign) in STEPS.iter().filter(|(what, ..)| how.only.is_empty() || how.only.contains(what)) {
        let Some(said) = work.named(message) else {
            say(&format!("--  {what}: {message} isn't on its screen"));
            continue;
        };
        if how.until.is_some_and(|until| Instant::now() > until) {
            return say("its share of the time is over");
        }
        app.news();
        if how.sleeps {
            app.send_to_sleep();
        }
        let start = Instant::now();
        let (outcome, asked) = work.does(&said);
        let took = start.elapsed();
        let mut wrote = app.news();
        let until = Instant::now() + Duration::from_millis(1200);
        let came = |wrote: &[String]| !sign.is_empty() && wrote.iter().any(|line| line.contains(sign));
        while !came(&wrote) && Instant::now() < until {
            sleep(Duration::from_millis(20));
            wrote.extend(app.news());
        }
        let told = outcome.and_then(|outcome| outcome.next).map(|(told, _)| told).unwrap_or_default();
        let came_of_it = told.split("<screen>").next().unwrap_or_default().trim().replace('\n', " ");
        let verdict = if came(&wrote) {
            "yes"
        } else if came_of_it.contains("needs the window in front") {
            "FRONT"
        } else if sign.is_empty() && !came_of_it.contains("wasn't done") {
            "done"
        } else {
            "NO "
        };
        if verdict == "NO " {
            say(&format!("    it was: {said}\n{told}"));
        }
        wrote.retain(|line| !line.starts_with("each second"));
        let written: String = wrote.join(" ; ").chars().take(150).collect();
        let all = ui::windows();
        let at = |which: &dyn Fn(HWND) -> bool| all.iter().position(|one| which(*one));
        let users = at(&|one| how.users.map_or_else(|| ui::title_of(one) == "The user is here", |users| one == users));
        let over = at(&|one| one == app.top) < users;
        say(&format!(
            "{verdict} {what} {} ms{}{} | {came_of_it} | {written}{}",
            took.as_millis(),
            if app.awake() { ", woke" } else { "" },
            if over { ", OVER THE USER'S" } else { "" },
            if asked.is_empty() { String::new() } else { format!(" | asked {asked:?}") },
        ));
        if *what == "a button that asks" {
            let to = |which: &str| folder.join(format!("{}-{which}.bmp", app.name));
            say(&format!("small {}", saved(machine.small(360, 240), &to("small"))));
            say(&format!("about {}", saved(machine.about(560, 160), &to("about"))));
        }
    }
    say(&format!("from the front to the back: {:?}", order()));
}
