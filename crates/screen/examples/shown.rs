//! What a desktop nobody sees can't tell of the work in a window behind: on a
//! screen, does the front change, and does the window worked in ever have the
//! keyboard of the user? Does a page that is wholly covered still answer?
//!
//! The window that is in front when it begins stays there, whoever's it is:
//! Windows doesn't let this program bring one of its own. Those of the trial
//! are put over it, without going to them.
//!
//! It opens windows of its own on the user's visible screen, for less than
//! five minutes: it is for them to start, while they leave the computer alone.
//!
//!   shown <a new folder> chrome=… plain forms=… wpf=… winui=…
//!
//! So it only says what it would do. To do it, `--really=<how many arguments
//! there are before it>,<the most seconds it lasts>`: one that was lost on the
//! way starts nothing. With `--hidden=` instead, all goes on a desktop nobody
//! sees, to try the program itself, and `--hand=<seconds>` pretends that a
//! hand moved then.
//!
//! - It doesn't begin unless the session is open, nothing fills the screen,
//!   and nobody has touched the computer for four minutes.
//! - A key, a press or a move of the pointer ends it at once, and all that it
//!   opened with it. So do a window of the trial that stays in front, and the
//!   end of the time it was given, 280 seconds at most.
//! - It presses no key and moves no pointer: what would is taken out of it. It
//!   takes no picture of the screen, only of its own windows, and writes the
//!   title of no other. The clipboard is left alone.
//! - The window that was in front is in front at the end.
//! - A screen that is off isn't lit. One that is on is kept on while a page is
//!   worked in, as Aloud does.

#[cfg(not(windows))]
fn main() {
    println!("this is for Windows");
}

#[cfg(windows)]
#[path = "behind/counted.rs"]
mod counted;
#[cfg(windows)]
#[allow(dead_code)]
#[path = "behind/desk.rs"]
mod desk;
#[cfg(windows)]
#[path = "behind/plain.rs"]
mod plain;
#[cfg(windows)]
#[allow(dead_code)]
#[path = "behind/sees.rs"]
mod sees;
#[cfg(windows)]
#[path = "behind/serves.rs"]
mod serves;
#[cfg(windows)]
#[allow(dead_code)]
#[path = "behind/ui.rs"]
mod ui;
#[cfg(windows)]
#[allow(dead_code)]
#[path = "behind/works.rs"]
mod works;

#[cfg(windows)]
fn main() {
    shown::main();
}

#[cfg(windows)]
mod shown {
    use crate::{
        counted, desk, plain, sees, serves,
        ui::{self, App},
        works::{self, How},
    };
    use std::{
        cell::Cell,
        ffi::c_void,
        fs::File,
        io::Write as _,
        path::{Path, PathBuf},
        sync::{
            Mutex, OnceLock, PoisonError,
            atomic::Ordering,
        },
        thread::sleep,
        time::{Duration, Instant},
    };
    use windows::Win32::{
        Foundation::{HANDLE, HWND, POINT, RECT},
        System::{
            DataExchange::GetClipboardSequenceNumber,
            Power::{
                DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS, HPOWERNOTIFY, POWERBROADCAST_SETTING,
                PowerSettingRegisterNotification, PowerSettingUnregisterNotification,
            },
            StationsAndDesktops::{
                CloseDesktop, DESKTOP_CONTROL_FLAGS, DESKTOP_READOBJECTS, GetUserObjectInformationW,
                OpenInputDesktop, UOI_NAME,
            },
            SystemInformation::GetTickCount,
            SystemServices::GUID_CONSOLE_DISPLAY_STATE,
        },
        UI::{
            Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO},
            Shell::{QUNS_ACCEPTS_NOTIFICATIONS, QUNS_QUIET_TIME, SHQueryUserNotificationState},
            WindowsAndMessaging::*,
        },
    };

    const KNOWN: [&str; 5] = ["plain", "forms", "wpf", "winui", "chrome"];
    /// How long nobody must have touched the computer.
    const ALONE: Duration = Duration::from_secs(240);
    /// The longest it lasts.
    const MOST: Duration = Duration::from_secs(280);
    /// Of that, what each kind of window has.
    const SHARE_OF_PAGES: Duration = Duration::from_secs(80);
    const SHARE: Duration = Duration::from_secs(36);
    /// Said by the program that watches to the one it starts, in its
    /// environment: this one does nothing when it is started alone.
    const TOLD: &str = "ALOUD_SHOWN";

    /// When somebody last touched the computer.
    fn touched() -> u32 {
        let mut last = LASTINPUTINFO {
            cbSize: size_of::<LASTINPUTINFO>() as u32,
            dwTime: 0,
        };
        // SAFETY: the time is written to during the call only.
        let _ = unsafe { GetLastInputInfo(&mut last) };
        last.dwTime
    }

    fn alone_for() -> Duration {
        // SAFETY: it only gives a number.
        Duration::from_millis(u64::from(unsafe { GetTickCount() }.wrapping_sub(touched())))
    }

    /// Whether the user's own desktop is what is seen: another is when the
    /// session is locked.
    fn is_open() -> bool {
        let mut name = [0_u16; 64];
        // SAFETY: the name is written within the buffer given, and what is
        // opened is closed.
        unsafe {
            let Ok(desk) = OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, DESKTOP_READOBJECTS) else {
                return false;
            };
            let told = GetUserObjectInformationW(
                HANDLE(desk.0),
                UOI_NAME,
                Some(name.as_mut_ptr().cast()),
                size_of_val(&name) as u32,
                None,
            );
            let _ = CloseDesktop(desk);
            told.is_ok() && String::from_utf16_lossy(&name).trim_end_matches('\0') == "Default"
        }
    }

    /// Why it isn't the time for it.
    fn not_now() -> Option<String> {
        if !is_open() {
            return Some("the session is locked".into());
        }
        // SAFETY: it only gives a number.
        let state = unsafe { SHQueryUserNotificationState() };
        if !state.is_ok_and(|state| [QUNS_ACCEPTS_NOTIFICATIONS, QUNS_QUIET_TIME].contains(&state)) {
            return Some("something fills the screen, or the computer is asleep".into());
        }
        let alone = alone_for();
        (alone < ALONE).then(|| {
            format!("somebody touched the computer {} s ago: it takes {} s alone", alone.as_secs(), ALONE.as_secs())
        })
    }

    #[derive(Clone, Copy, PartialEq)]
    enum Where {
        /// Nothing is started.
        Said,
        Hidden,
        Shown,
    }

    struct Asked {
        folder: PathBuf,
        /// As they were given.
        all: Vec<String>,
        place: Where,
        most: Duration,
        hand: Option<Duration>,
    }

    /// What is asked, whole, or why nothing is started.
    fn asked(arguments: &[String]) -> Result<Asked, String> {
        let (mut place, mut hand, mut said, mut most) = (Where::Said, None, None, MOST);
        let mut all: Vec<String> = Vec::new();
        for one in arguments {
            let number = |text: &str| text.parse::<usize>().map_err(|_| format!("{one}: a number is wanted"));
            let starts = [("--really=", Where::Shown), ("--hidden=", Where::Hidden)];
            if said.is_none()
                && let Some((told, there)) = starts.iter().find_map(|(name, there)| Some((one.strip_prefix(name)?, *there)))
            {
                let (count, seconds) = told.split_once(',').ok_or(format!("{one}: how many, then how long"))?;
                (place, said) = (there, Some(number(count)?));
                most = Duration::from_secs(number(seconds)? as u64);
                if most > MOST {
                    return Err(format!("{one}: {} s is the most", MOST.as_secs()));
                }
            } else if let Some(seconds) = one.strip_prefix("--hand=") {
                hand = Some(Duration::from_secs(number(seconds)? as u64));
            } else if one.starts_with('-') || said.is_some() {
                return Err(format!("{one} isn't understood there"));
            } else {
                all.push(one.clone());
            }
        }
        if let Some(said) = said
            && said != all.len()
        {
            return Err(format!("{said} arguments were announced, and {} came", all.len()));
        }
        let [folder, programs @ ..] = &all[..] else {
            return Err("a new folder is needed, then what is tried".into());
        };
        let folder = PathBuf::from(folder);
        if !folder.is_absolute() || folder.exists() || !folder.parent().is_some_and(Path::is_dir) {
            return Err(format!("{}: a new folder is needed, by its whole path", folder.display()));
        }
        if programs.is_empty() {
            return Err("nothing is said of what is tried".into());
        }
        for one in programs {
            let (name, path) = one.split_once('=').unwrap_or((one, ""));
            let there = if name == "plain" { path.is_empty() } else { Path::new(path).is_file() };
            if !KNOWN.contains(&name) || !there {
                return Err(format!("{one}: it isn't one of {}, or it isn't there", KNOWN.join(", ")));
            }
        }
        if hand.is_some() && place == Where::Shown {
            return Err("a hand is only pretended on the hidden desktop".into());
        }
        Ok(Asked { folder, all, place, most, hand })
    }

    pub fn main() {
        let arguments: Vec<String> = std::env::args().skip(1).collect();
        // Started by the one that watches, on the desktop it chose.
        if std::env::var_os(TOLD).is_some() {
            if desk::here() == "Default" {
                desk::SHOWN.store(true, Ordering::SeqCst);
            }
            return match (arguments.first().map(String::as_str), arguments.get(1)) {
                (Some("--user"), Some(book)) => plain::the_user(Path::new(book)),
                (Some("--plain"), Some(book)) => plain::the_window(Path::new(book)),
                (Some("--trial"), Some(folder)) => trial(Path::new(folder), &arguments[2..]),
                _ => {}
            };
        }
        let asked = match asked(&arguments) {
            Ok(asked) => asked,
            Err(why) => {
                println!("nothing is started: {why}");
                std::process::exit(2);
            }
        };
        let screen = match asked.place {
            Where::Hidden => "on a desktop nobody sees",
            _ => "on the visible screen",
        };
        println!("{screen}, which is {} now, for {} s at most, one after the other:", lit(), asked.most.as_secs());
        println!("  a window that covers them, all along; the one in front stays in front");
        asked.all[1..].iter().for_each(|one| println!("  {one}"));
        println!("all that is written goes in {}", asked.folder.display());
        let not_now = not_now().filter(|_| asked.place != Where::Hidden);
        if let Some(why) = &not_now {
            println!("it isn't the time for it: {why}");
        }
        if asked.place == Where::Said {
            return println!("nothing is started: for that, add --really={},<the most seconds>", asked.all.len());
        }
        if not_now.is_some() {
            println!("nothing is started");
            std::process::exit(3);
        }
        watch(&asked);
    }

    /// Starts the trial, and ends all of it: at its end, at a hand that moves,
    /// or when the time is up.
    fn watch(asked: &Asked) {
        std::fs::create_dir(&asked.folder).expect("the folder");
        let shown = asked.place == Where::Shown;
        if shown {
            desk::SHOWN.store(true, Ordering::SeqCst);
        } else {
            desk::make();
        }
        let pointer = || {
            let mut at = POINT::default();
            // SAFETY: the place is written to during the call only.
            let _ = unsafe { GetCursorPos(&mut at) };
            (at.x, at.y)
        };
        // SAFETY: each only gives a number.
        let (theirs, copied) = unsafe { (GetForegroundWindow(), GetClipboardSequenceNumber()) };
        let (at, last, began) = (pointer(), touched(), Instant::now());
        let job = desk::Job::new();
        let program = std::env::current_exe().expect("this program");
        let folder = asked.folder.display().to_string();
        let mut given = vec!["--trial", &folder];
        given.extend(asked.all[1..].iter().map(String::as_str));
        let trial = desk::start(&job, &program, &given, &[(TOLD, "1")]).expect("the trial");
        let ended = loop {
            if trial.ends_within(20).is_some() {
                break "it was done".to_string();
            }
            let hand = if shown { touched() != last } else { asked.hand.is_some_and(|when| began.elapsed() > when) };
            if hand {
                break format!("a hand moved, after {} s", began.elapsed().as_secs());
            }
            if began.elapsed() > asked.most {
                break "the time was up".into();
            }
        };
        // All that was started goes with it.
        drop(job);
        let closed = Instant::now();
        sleep(Duration::from_millis(300));
        let mut told = format!("ended: {ended}, {} s in all\n", (closed - began).as_secs_f32());
        if shown {
            // SAFETY: a window that is gone is refused.
            unsafe {
                if GetForegroundWindow() != theirs {
                    let _ = SetForegroundWindow(theirs);
                    sleep(Duration::from_millis(200));
                }
                let back = GetForegroundWindow() == theirs;
                told += &format!("the window that was in front is in front again: {back}\n");
            }
            told += &format!("the pointer is where it was: {}\n", pointer() == at);
        }
        // SAFETY: it only gives a number.
        let now = unsafe { GetClipboardSequenceNumber() };
        told += &format!("the clipboard changed {} times\n", now.wrapping_sub(copied));
        let left = std::fs::read_to_string(asked.folder.join("started.txt")).unwrap_or_default();
        let left: Vec<&str> = left.lines().filter(|id| runs(id.parse().unwrap_or(0))).collect();
        told += &format!("still running of what was started, {:?} after: {left:?}\n", closed.elapsed());
        let _ = std::fs::write(asked.folder.join("end.txt"), &told);
        println!("{}", std::fs::read_to_string(asked.folder.join("trial.txt")).unwrap_or_default());
        println!("{told}");
    }

    fn runs(process: u32) -> bool {
        use windows::Win32::{
            Foundation::{CloseHandle, STILL_ACTIVE},
            System::Threading::{GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
        };
        // SAFETY: what is opened is closed.
        unsafe {
            let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process) else {
                return false;
            };
            let mut code = 0;
            let _ = GetExitCodeProcess(process, &mut code);
            let _ = CloseHandle(process);
            code == STILL_ACTIVE.0 as u32
        }
    }

    static BOOK: Mutex<Option<File>> = Mutex::new(None);
    static BEGAN: Mutex<Option<Instant>> = Mutex::new(None);

    fn say(what: &str) {
        let began = *BEGAN.lock().unwrap_or_else(PoisonError::into_inner);
        let at = began.map(|began| began.elapsed().as_secs_f32()).unwrap_or_default();
        if let Some(book) = BOOK.lock().unwrap_or_else(PoisonError::into_inner).as_mut() {
            let _ = writeln!(book, "[{at:7.2}] {what}");
        }
    }

    /// What the crate says of what it does: a window sent back, above all.
    struct Log;

    impl log::Log for Log {
        fn enabled(&self, about: &log::Metadata) -> bool {
            about.level() <= log::Level::Info
        }
        fn log(&self, record: &log::Record) {
            if self.enabled(record.metadata()) {
                say(&format!("log: {}", record.args()));
            }
        }
        fn flush(&self) {}
    }

    /// Whose window it is. No other than the trial's is named.
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Whose {
        Nobody,
        Desktop,
        Another,
        Trial,
    }

    static JOB: OnceLock<desk::Job> = OnceLock::new();

    fn whose(window: HWND) -> Whose {
        if window.is_invalid() {
            return Whose::Nobody;
        }
        let process = ui::process_of(window);
        // SAFETY: it only gives the window of the desktop.
        if unsafe { GetShellWindow() } == window {
            Whose::Desktop
        } else if process == std::process::id() || JOB.get().is_some_and(|job| job.has(process)) {
            Whose::Trial
        } else {
            Whose::Another
        }
    }

    /// The window in front, and the one that has the keyboard of the user.
    fn in_front() -> (HWND, HWND) {
        let mut info = GUITHREADINFO {
            cbSize: size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: each only looks at windows, and what is told is written to
        // during the call only. The first is about whichever is in front.
        unsafe {
            let told = GetGUIThreadInfo(0, &mut info).is_ok();
            (GetForegroundWindow(), if told { info.hwndFocus } else { HWND::default() })
        }
    }

    /// What was seen of the front since the last time it was told.
    #[derive(Default)]
    struct Followed {
        looks: u32,
        longest: Duration,
        changes: u32,
        trials: u32,
    }

    static FOLLOWED: Mutex<Option<Followed>> = Mutex::new(None);

    /// Writes down each time another window is in front, or that one of the
    /// trial's has the keyboard: some come and go in less than a blink.
    fn follow() {
        let mut before = None;
        let (mut since, mut last) = (Instant::now(), Instant::now());
        loop {
            sleep(Duration::from_millis(1));
            let (front, keyboard) = in_front();
            let now = (front.0 as isize, whose(front), whose(keyboard));
            let is_trials = now.1 == Whose::Trial || now.2 == Whose::Trial;
            if let Some(told) = FOLLOWED.lock().unwrap_or_else(PoisonError::into_inner).as_mut() {
                told.looks += 1;
                told.longest = told.longest.max(last.elapsed());
                told.changes += u32::from(before.is_some_and(|before| before != now));
                told.trials += u32::from(is_trials);
            }
            last = Instant::now();
            if before != Some(now) {
                let name = if now.1 == Whose::Trial { ui::title_of(front) } else { String::new() };
                say(&format!(
                    "FRONT, after {:?}: {:?} {name}, the keyboard: {:?}",
                    since.elapsed(),
                    now.1,
                    now.2
                ));
                (before, since) = (Some(now), Instant::now());
            } else if is_trials && since.elapsed() > Duration::from_secs(1) {
                // It is given back by the program that watches.
                say("a window of the trial stays in front: it ends here");
                std::process::exit(4);
            }
        }
    }

    /// What came of the front since this was last asked.
    fn front_so_far() {
        let told = FOLLOWED.lock().unwrap_or_else(PoisonError::into_inner).replace(Followed::default());
        if let Some(told) = told {
            say(&format!(
                "THE FRONT, looked at {} times, at most {:?} apart: it changed {} times, the trial's had it or the keyboard {} times",
                told.looks, told.longest, told.changes, told.trials
            ));
        }
    }

    /// Whether the screen is lit: a page may take a dark one for a covered
    /// window.
    fn lit() -> String {
        static LIT: Mutex<Option<u32>> = Mutex::new(None);
        unsafe extern "system" fn told(_: *const c_void, _: u32, setting: *const c_void) -> u32 {
            // SAFETY: Windows gives one that lives for the time of the call,
            // of one number for this setting.
            let state = unsafe { *(*setting.cast::<POWERBROADCAST_SETTING>()).Data.as_ptr().cast::<u32>() };
            *LIT.lock().unwrap_or_else(PoisonError::into_inner) = Some(state);
            0
        }
        let asked = DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS {
            Callback: Some(told),
            Context: std::ptr::null_mut(),
        };
        let mut handle = std::ptr::null_mut();
        // SAFETY: what is given outlives the call, and it is ended with it.
        unsafe {
            let _ = PowerSettingRegisterNotification(
                &GUID_CONSOLE_DISPLAY_STATE,
                DEVICE_NOTIFY_CALLBACK,
                HANDLE((&raw const asked).cast_mut().cast()),
                &mut handle,
            );
            sleep(Duration::from_millis(100));
            if !handle.is_null() {
                let _ = PowerSettingUnregisterNotification(HPOWERNOTIFY(handle as isize));
            }
        }
        match *LIT.lock().unwrap_or_else(PoisonError::into_inner) {
            Some(0) => "dark".into(),
            Some(1) => "lit".into(),
            Some(2) => "dimmed".into(),
            other => format!("not known ({other:?})"),
        }
    }


    /// A window the trial opened: no other is looked for by its name.
    fn window_of(title: &str, not: &[HWND], seconds: u64) -> Option<HWND> {
        let until = Instant::now() + Duration::from_secs(seconds);
        loop {
            let found = ui::windows().into_iter().find(|window| {
                ui::title_of(*window).starts_with(title) && !not.contains(window) && whose(*window) == Whose::Trial
            });
            if found.is_some() || Instant::now() > until {
                return found;
            }
            sleep(Duration::from_millis(50));
        }
    }

    /// Puts `window` over all, without going to it. `stays`: over those that
    /// are always over the rest too.
    fn over_all(window: HWND, stays: bool) {
        let still = SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE;
        // SAFETY: it only moves a window of the trial.
        unsafe {
            let _ = SetWindowPos(window, Some(HWND_TOPMOST), 0, 0, 0, 0, still);
            if !stays {
                let _ = SetWindowPos(window, Some(HWND_NOTOPMOST), 0, 0, 0, 0, still);
            }
        }
    }

    /// `cover` is over `works`, and both over the user's own, which stays in
    /// front. Whether `works` is seen, where `cover` leaves it.
    fn arrange(cover: HWND, works: HWND) {
        let seen = |window: HWND, right: bool| {
            let mut rect = RECT::default();
            // SAFETY: it only looks for windows.
            unsafe {
                let _ = GetWindowRect(window, &mut rect);
                let at = POINT { x: if right { rect.right - 60 } else { rect.left + 60 }, y: rect.bottom - 40 };
                GetAncestor(WindowFromPoint(at), GA_ROOT) == window
            }
        };
        let mut stays = false;
        loop {
            over_all(works, stays);
            over_all(cover, stays);
            sleep(Duration::from_millis(400));
            let (one, other) = (seen(works, false), seen(cover, true));
            say(&format!("the window is seen: {one}, what covers it is seen: {other}, always over the rest: {stays}"));
            // Windows may keep them under the one in front.
            if stays || other {
                return;
            }
            stays = true;
        }
    }

    fn place(window: HWND, at: (i32, i32, i32, i32)) {
        let stays = SWP_NOACTIVATE | SWP_NOZORDER;
        // SAFETY: it only moves a window of the trial.
        let _ = unsafe { SetWindowPos(window, None, at.0, at.1, at.2, at.3, stays) };
    }

    const BESIDE: (i32, i32, i32, i32) = (1000, 40, 700, 500);
    const OVER: (i32, i32, i32, i32) = (20, 20, 1200, 1000);

    fn the_app(name: &str, top: HWND, book: PathBuf) -> App {
        // SAFETY: it only gives a number.
        let thread = unsafe { GetWindowThreadProcessId(top, None) };
        let app = App {
            name: name.into(),
            top,
            process: ui::process_of(top),
            thread,
            book,
            web: name.starts_with("chrome"),
            read: Cell::new(0),
        };
        app.news();
        app
    }

    /// What the page last said of itself: whether it is drawn, and seen.
    fn page(book: &Path) -> String {
        let all = std::fs::read_to_string(book).unwrap_or_default();
        all.lines().rfind(|line| line.starts_with("each second")).unwrap_or("nothing").to_string()
    }

    struct Trial {
        folder: PathBuf,
        job: &'static desk::Job,
        cover: HWND,
        /// When the share of what is tried is over.
        until: Cell<Instant>,
    }

    impl Trial {
        fn start(&self, program: &Path, given: &[&str]) -> Option<desk::Started> {
            let started = desk::start(self.job, program, given, &[(TOLD, "1")])?;
            if let Ok(mut all) = File::options().append(true).create(true).open(self.folder.join("started.txt")) {
                let _ = writeln!(all, "{}", started.id);
            }
            Some(started)
        }

        fn is_over(&self) -> bool {
            Instant::now() > self.until.get()
        }

        fn works(&self, app: &App, cover: HWND, only: &[&str]) {
            let before = works::stays_lit();
            let how = How {
                wakes: true,
                sleeps: false,
                users: Some(cover),
                until: Some(self.until.get()),
                only,
            };
            works::run(app, &self.folder, &how, &mut |line| say(line));
            sleep(Duration::from_millis(50));
            say(&format!("the screen was asked to stay on before: {before}, and once it is over: {}", works::stays_lit()));
            if only.is_empty() {
                say(&match sees::captured(app.top) {
                    Ok((picture, took)) => {
                        let (drawn, surface) = picture.told();
                        let surface = if surface { "seen" } else { "missing" };
                        format!("the other way to see it: {drawn} % drawn, the surface {surface}, in {took:?}")
                    }
                    Err(why) => format!("the other way to see it is refused: {why}"),
                });
            }
            // What comes to the front by itself may take its time.
            sleep(Duration::from_millis(1500));
            front_so_far();
        }

        fn page(&self, name: &str) -> (String, PathBuf) {
            let book = self.folder.join(format!("{name}.log"));
            (serves::begin(File::create(&book).expect("a file"), None), book)
        }

        fn chrome(&self, path: &Path, profile: &str, page: &str) -> Option<desk::Started> {
            let profile = self.folder.join(format!("profile-{profile}"));
            std::fs::create_dir_all(&profile).ok()?;
            let profile = format!("--user-data-dir={}", profile.display());
            let mut given = vec![
                profile.as_str(),
                "--no-first-run",
                "--no-default-browser-check",
                "--disable-sync",
                "--disable-background-networking",
                "--disable-component-update",
                "--mute-audio",
                "--new-window",
                "--window-position=40,40",
                "--window-size=860,900",
            ];
            // On a desktop nobody sees, it takes all its windows for covered.
            if !desk::SHOWN.load(Ordering::SeqCst) {
                given.push("--disable-features=CalculateNativeWinOcclusion");
            }
            given.push(page);
            self.start(path, &given)
        }

        fn window(&self, name: &str, path: &Path) {
            say(&format!("== {name}"));
            let book = self.folder.join(format!("{name}.log"));
            let given = book.display().to_string();
            let own = std::env::current_exe().expect("this program");
            let started = match name {
                "plain" => self.start(&own, &["--plain", &given]),
                _ => self.start(path, &[&given]),
            };
            let Some(top) = window_of(&format!("Trial {name}"), &[], 15) else {
                return say("its window never came");
            };
            sleep(Duration::from_millis(1000));
            let app = the_app(name, top, book);
            place(self.cover, BESIDE);
            arrange(self.cover, top);
            self.works(&app, self.cover, &[]);
            started.inspect(desk::Started::end);
        }

        fn browser(&self, path: &Path) {
            say("== chrome, seen");
            let (address, book) = self.page("chrome");
            let started = self.chrome(path, "one", &address);
            let Some(top) = window_of("Trial page", &[], 25) else {
                return say("its window never came");
            };
            sleep(Duration::from_millis(1500));
            let app = the_app("chrome", top, book.clone());
            place(self.cover, BESIDE);
            arrange(self.cover, top);
            sleep(Duration::from_millis(1200));
            say(&format!("the page, {}", page(&book)));
            self.works(&app, self.cover, &[]);

            say("== chrome, wholly covered since");
            place(self.cover, OVER);
            sleep(Duration::from_millis(3500));
            say(&format!("the page, {}", page(&book)));
            self.works(&app, self.cover, works::A_FEW);
            say(&format!("the page, {}", page(&book)));

            say("== chrome, another of its windows over it");
            let (other, others) = self.page("chrome-user");
            let _second = self.chrome(path, "one", &other);
            if let Some(over) = window_of("Trial page", &[top], 15) {
                sleep(Duration::from_millis(1500));
                place(over, (940, 60, 700, 700));
                arrange(over, top);
                let theirs = the_app("chrome-user", over, others);
                self.works(&app, over, works::A_FEW);
                let wrote: Vec<String> =
                    theirs.news().into_iter().filter(|line| !line.starts_with("each second")).collect();
                say(&format!("the page over it wrote meanwhile {wrote:?}"));
            } else {
                say("its other window never came");
            }
            started.inspect(desk::Started::end);
            sleep(Duration::from_millis(500));
            if self.is_over() {
                return say("its share of the time is over");
            }

            say("== chrome, covered before it was asked anything");
            place(self.cover, OVER);
            let (address, book) = self.page("chrome-late");
            let started = self.chrome(path, "late", &address);
            let Some(top) = window_of("Trial page", &[], 25) else {
                return say("its window never came");
            };
            arrange(self.cover, top);
            sleep(Duration::from_millis(4000));
            say(&format!("the page, {}", page(&book)));
            let app = the_app("chrome-late", top, book.clone());
            self.works(&app, self.cover, works::A_FEW);
            say("-- a strip of it is seen");
            place(self.cover, (120, 20, 1200, 1000));
            sleep(Duration::from_millis(2500));
            say(&format!("the page, {}", page(&book)));
            self.works(&app, self.cover, works::A_FEW);
            started.inspect(desk::Started::end);
        }
    }

    fn trial(folder: &Path, given: &[String]) {
        *BOOK.lock().unwrap_or_else(PoisonError::into_inner) = File::create(folder.join("trial.txt")).ok();
        *BEGAN.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
        // Neither the pointer, nor a key, nor the clipboard, whatever happens.
        // The front is only given back, to the one that had it.
        counted::but_the_front(say);
        let _ = log::set_logger(&Log).map(|()| log::set_max_level(log::LevelFilter::Info));
        let own = std::env::current_exe().expect("this program");
        let mut trial = Trial {
            folder: folder.to_path_buf(),
            job: JOB.get_or_init(desk::Job::new),
            cover: HWND::default(),
            until: Cell::new(Instant::now()),
        };
        say(&format!("the screen is {}", lit()));
        std::thread::spawn(follow);
        let book = folder.join("cover.log").display().to_string();
        let _cover = trial.start(&own, &["--user", &book]);
        let Some(cover) = window_of("The user is here", &[], 10) else {
            return say("the window that covers never came");
        };
        trial.cover = cover;
        say(&format!("what covers is known for one of the trial's: {:?}", whose(cover)));
        sleep(Duration::from_millis(500));
        front_so_far();
        for one in given {
            let (name, path) = one.split_once('=').unwrap_or((one, ""));
            let share = if name == "chrome" { SHARE_OF_PAGES } else { SHARE };
            trial.until.set(Instant::now() + share);
            match name {
                "chrome" => trial.browser(Path::new(path)),
                name => trial.window(name, Path::new(path)),
            }
        }
        say(&format!("the screen is {}", lit()));
    }
}
