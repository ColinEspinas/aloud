//! Tries on this Mac all that is done for the agent there: opens TextEdit,
//! writes in it, reads it back, presses, drags, scrolls, looks. It says what
//! worked and what didn't, and leaves pictures of the screen in the folder
//! given.
//!
//! It takes the pointer and the keyboard: it is for a Mac nobody is at, such
//! as the one that builds the application.

#[cfg(not(target_os = "macos"))]
fn main() {
    println!("this is for a Mac");
}

#[cfg(target_os = "macos")]
fn main() {
    let done = std::thread::spawn(|| {
        // Some things are asked on the first thread, which is served below.
        std::thread::sleep(std::time::Duration::from_millis(200));
        let failed = std::panic::catch_unwind(trial::all).unwrap_or(1);
        println!("{}", if failed == 0 { "ALL WORKED" } else { "SOME FAILED" });
        std::process::exit(i32::from(failed != 0));
    });
    objc2_core_foundation::CFRunLoop::run();
    let _ = done.join();
}

#[cfg(target_os = "macos")]
mod trial {
    use screen::{
        access::{self, Need},
        machine::{Area, Button, Chord, Element, Frame, Handling, Key, Machine, Modifier, Point},
    };
    use std::{
        path::PathBuf,
        process::Command,
        thread::sleep,
        time::{Duration, Instant},
    };

    struct Trial {
        computer: std::sync::Arc<dyn Machine>,
        folder: PathBuf,
        failed: usize,
        pictures: usize,
    }

    fn moment(milliseconds: u64) {
        sleep(Duration::from_millis(milliseconds));
    }

    fn chord(held: &[Modifier], key: Key) -> Chord {
        Chord { held: held.to_vec(), key }
    }

    fn command(letter: char) -> Chord {
        chord(&[Modifier::System], Key::Writes(letter))
    }

    fn copied() -> String {
        let told = Command::new("pbpaste").env("LANG", "en_US.UTF-8").output();
        told.map(|told| String::from_utf8_lossy(&told.stdout).into_owned()).unwrap_or_default()
    }

    /// What `look` gives, as soon as it gives something.
    fn soon<T>(seconds: u64, look: impl Fn() -> Option<T>) -> Option<T> {
        let until = Instant::now() + Duration::from_secs(seconds);
        loop {
            if let Some(found) = look() {
                return Some(found);
            }
            if Instant::now() > until {
                return None;
            }
            moment(100);
        }
    }

    impl Trial {
        fn says(&mut self, what: &str, worked: bool, told: impl std::fmt::Display) {
            println!("{} {what}: {told}", if worked { "ok    " } else { "FAILED" });
            self.failed += usize::from(!worked);
        }

        fn front(&self, program: &str) -> Option<Frame> {
            soon(15, || {
                let front = self.computer.frames().into_iter().find(|frame| !frame.minimised)?;
                (front.program == program && front.id > 0).then_some(front)
            })
        }

        fn element(&self, frame: &Frame, role: &str, name: &str) -> Option<Element> {
            let all = self.computer.elements(frame.id, self.whole());
            all.into_iter().find(|found| found.role == role && found.name == name)
        }

        fn whole(&self) -> Area {
            self.computer.displays()[0].area
        }

        fn picture(&mut self, name: &str) {
            let start = Instant::now();
            match self.computer.pixels(self.whole()) {
                Ok(pixels) => {
                    let took = start.elapsed();
                    let lit = pixels.bytes.chunks(4).filter(|one| one[..3] != [0, 0, 0]).count();
                    let share = lit * 100 / (pixels.bytes.len() / 4).max(1);
                    self.pictures += 1;
                    let mut file = b"BM".to_vec();
                    let size = 54 + pixels.bytes.len() as u32;
                    file.extend(size.to_le_bytes());
                    file.extend([0; 4]);
                    file.extend(54_u32.to_le_bytes());
                    file.extend(40_u32.to_le_bytes());
                    file.extend((pixels.width as i32).to_le_bytes());
                    file.extend((-(pixels.height as i32)).to_le_bytes());
                    file.extend(1_u16.to_le_bytes());
                    file.extend(32_u16.to_le_bytes());
                    file.extend([0; 24]);
                    file.extend(&pixels.bytes);
                    let to = self.folder.join(format!("{:02}-{name}.bmp", self.pictures));
                    let _ = std::fs::write(&to, file);
                    self.says(
                        &format!("a picture ({name})"),
                        share > 5,
                        format!("{}x{} in {took:?}, {share}% lit", pixels.width, pixels.height),
                    );
                }
                Err(error) => self.says(&format!("a picture ({name})"), false, error),
            }
        }

        fn key(&mut self, chord: Chord) {
            if let Err(error) = self.computer.key(&chord) {
                self.says(&format!("{chord:?}"), false, error);
            }
            moment(250);
        }
    }

    pub fn all() -> usize {
        let Some(computer) = screen::this_computer() else {
            println!("FAILED nothing can be done here");
            return 1;
        };
        let folder = PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| "trial".into()));
        let _ = std::fs::create_dir_all(&folder);
        let mut trial = Trial { computer: computer.clone(), folder, failed: 0, pictures: 0 };
        for need in Need::ALL {
            println!("       {need:?} is allowed: {}", access::has(need));
        }
        println!("       {:?}", computer.displays());
        println!("       pointer at {:?}", computer.pointer());
        for frame in computer.frames() {
            println!("       {frame:?}");
        }
        trial.picture("before");
        text_edit(&mut trial);
        windows(&mut trial);
        calculator(&mut trial);
        browser(&mut trial);
        hands(&mut trial);
        println!("{} failed", trial.failed);
        trial.failed
    }

    fn text_edit(trial: &mut Trial) {
        let computer = trial.computer.clone();
        let opened = computer.open("textedit");
        trial.says("open TextEdit", opened.is_ok(), format!("{opened:?}"));
        moment(2500);
        trial.key(command('n'));
        let Some(frame) = trial.front("TextEdit") else {
            let frames = computer.frames();
            trial.picture("no-textedit");
            return trial.says("TextEdit in front", false, format!("{frames:?}"));
        };
        trial.says("TextEdit in front", true, format!("{frame:?}"));
        let focused = soon(3, || computer.focused());
        trial.says(
            "the keyboard is in the text",
            focused.as_ref().is_some_and(|field| field.role == "field"),
            format!("{focused:?}"),
        );
        let start = Instant::now();
        let written = computer.write("Aloud was here: é à ç œ € 😀 done.\nSecond line, with words.");
        moment(500);
        let read = computer.text(frame.id);
        trial.says(
            "write and read back",
            written.is_ok() && read.contains("é à ç œ € 😀 done") && read.contains("Second line"),
            format!("{written:?} in {:?}, read {read:?}", start.elapsed()),
        );
        trial.picture("written");
        trial.key(command('a'));
        trial.key(command('c'));
        let all = copied();
        trial.says("cmd+a and cmd+c", all.contains("Second line"), format!("{all:?}"));

        let start = Instant::now();
        let elements = computer.elements(frame.id, trial.whole());
        let took = start.elapsed();
        trial.says(
            "elements",
            elements.len() > 5,
            format!("{} in {took:?}", elements.len()),
        );
        for element in elements.iter().take(40) {
            println!("       {element:?}");
        }
        let format = elements.iter().find(|one| one.role == "menu item" && one.name == "Format");
        if let Some(menu) = format {
            let pressed = computer.press(menu.area.middle(), Button::Left, 1, &[]);
            moment(600);
            let open = trial.element(&frame, "menu item", "Font");
            trial.says("press a menu", pressed.is_ok() && open.is_some(), format!("{open:?}"));
            trial.picture("menu");
            trial.key(chord(&[], Key::Escape));
            trial.key(chord(&[], Key::Escape));
        } else {
            trial.says("press a menu", false, "there is no menu called Format");
        }

        let field = trial.computer.elements(frame.id, trial.whole());
        let Some(field) = field.into_iter().find(|one| one.role == "field") else {
            return trial.says("the text's place", false, "no field");
        };
        // In the first line of the text.
        let word = Point { x: field.area.x + 22, y: field.area.y + 10 };
        let before = computer.pointer();
        let pressed = computer.press(word, Button::Left, 2, &[]);
        moment(300);
        trial.key(command('c'));
        trial.says("press twice", copied() == "Aloud", format!("{pressed:?}, {:?}", copied()));
        let after = computer.pointer();
        trial.says("the pointer is put back", before == after, format!("{before:?} {after:?}"));
        let at = computer.element_at(word);
        trial.says(
            "what is at a place",
            at.as_ref().is_some_and(|at| at.role == "field"),
            format!("{at:?}"),
        );
        let dragged = computer.drag(
            Point { x: field.area.x + 8, y: word.y },
            Point { x: field.area.x + 120, y: word.y },
        );
        moment(300);
        trial.key(command('c'));
        trial.says(
            "drag over words",
            dragged.is_ok() && copied().starts_with("Aloud was"),
            format!("{dragged:?}, {:?}", copied()),
        );
        let menu = computer.press(word, Button::Right, 1, &[]);
        moment(500);
        trial.picture("right");
        trial.says("press the right button", menu.is_ok(), format!("{menu:?}"));
        trial.key(chord(&[], Key::Escape));

        trial.key(chord(&[Modifier::System], Key::Down));
        let lines: String = (1..120).map(|line| format!("\nline {line}")).collect();
        let _ = computer.write(&lines);
        moment(700);
        let was = computer.pixels(frame.area).ok();
        let scrolled = computer.scroll(frame.area.middle(), 0, -20);
        moment(700);
        let is = computer.pixels(frame.area).ok();
        trial.says("scroll", scrolled.is_ok() && was.is_some() && was != is, format!("{scrolled:?}"));
        trial.picture("scrolled");
    }

    fn windows(trial: &mut Trial) {
        let computer = trial.computer.clone();
        let Some(frame) = trial.front("TextEdit") else { return };
        let done = computer.handle(frame.id, Handling::Minimise);
        let away = soon(6, || {
            computer.frames().into_iter().find(|one| one.id == frame.id && one.minimised)
        });
        trial.says("minimise", done.is_ok() && away.is_some(), format!("{done:?}, {away:?}"));
        let done = computer.handle(frame.id, Handling::Restore);
        moment(1200);
        let back = trial.front("TextEdit");
        trial.says("restore", done.is_ok() && back.is_some(), format!("{done:?}, {back:?}"));
        let done = computer.handle(frame.id, Handling::Maximise);
        moment(800);
        let large = trial.front("TextEdit").map(|frame| frame.area);
        trial.says(
            "maximise",
            large.is_some_and(|area| area.width >= trial.whole().width - 10),
            format!("{done:?}, {large:?}"),
        );
        trial.picture("maximised");
    }

    fn calculator(trial: &mut Trial) {
        let computer = trial.computer.clone();
        let opened = computer.open("Calculator");
        let Some(frame) = trial.front("Calculator") else {
            return trial.says("open the Calculator", false, format!("{opened:?}"));
        };
        moment(1200);
        let elements = computer.elements(frame.id, trial.whole());
        for element in elements.iter().filter(|one| one.role == "button").take(30) {
            println!("       {element:?}");
        }
        let button = |names: &[&str]| {
            elements.iter().find(|one| {
                one.role == "button" && names.iter().any(|name| one.name.eq_ignore_ascii_case(name))
            })
        };
        let keys = [
            button(&["7", "seven"]),
            button(&["add", "+", "plus"]),
            button(&["5", "five"]),
            button(&["equals", "="]),
        ];
        for key in keys.into_iter().flatten() {
            let pressed = computer.press(key.area.middle(), Button::Left, 1, &[]);
            if let Err(error) = pressed {
                trial.says("press a button", false, error);
            }
            moment(300);
        }
        let read = computer.text(frame.id);
        trial.says("press buttons, 7 + 5", read.contains("12"), format!("{read:?}"));
        trial.picture("calculator");
        let front = computer.handle(frame.id, Handling::Close);
        trial.says("close", front.is_ok(), format!("{front:?}"));
        moment(500);
        let text = computer.frames().into_iter().find(|one| one.program == "TextEdit");
        if let Some(text) = text {
            let front = computer.handle(text.id, Handling::Front);
            let there = trial.front("TextEdit");
            trial.says("bring to the front", there.is_some(), format!("{front:?}"));
        }
    }

    fn browser(trial: &mut Trial) {
        let computer = trial.computer.clone();
        let opened = computer.open("https://example.com");
        trial.says("open an address", opened.is_ok(), format!("{opened:?}"));
        let link = soon(25, || {
            let front = computer.frames().into_iter().find(|frame| !frame.minimised)?;
            let elements = computer.elements(front.id, trial.whole());
            elements.into_iter().find(|one| one.role == "link")
        });
        trial.says("a link in a page", link.is_some(), format!("{link:?}"));
        trial.picture("browser");
    }

    /// The presses made for the agent aren't the user's, and others are.
    fn hands(trial: &mut Trial) {
        use objc2_core_graphics::{CGEvent, CGEventTapLocation};
        let computer = trial.computer.clone();
        computer.watch(true);
        moment(500);
        let before = computer.hands().presses;
        trial.key(chord(&[], Key::Right));
        let ours = computer.hands().presses;
        trial.says("its own presses aren't the user's", before == ours, format!("{before} {ours}"));
        for _ in 0..2 {
            for down in [true, false] {
                let escape = CGEvent::new_keyboard_event(None, 53, down);
                CGEvent::post(CGEventTapLocation::HIDEventTap, escape.as_deref());
                moment(30);
            }
        }
        moment(300);
        let stopped = computer.stopped();
        trial.says("Escape twice stops", stopped, computer.hands().presses);
        computer.watch(false);
    }
}
