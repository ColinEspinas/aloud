//! What goes on beside the conversation: done, asked and told as it is, with
//! a window of the tests' own.

use super::*;
use crate::under_way::{Stands, Then, What};
use screen::machine::{Key, Selected, Trouble as Refused};
use std::sync::Mutex;

/// A window with a form, as a computer that has nothing else. What is done to
/// it is kept, and counted.
pub struct Form {
    pub title: String,
    pub parts: Mutex<Vec<Element>>,
    pub pressed: Mutex<Vec<String>>,
    /// The field that has the keyboard, and whether what it holds is chosen.
    keyboard: Mutex<Option<(usize, bool)>>,
    /// The user is in it.
    pub taken: AtomicBool,
    /// It is a page, and the screen is off.
    pub dark: AtomicBool,
    /// How often the user pressed something in it, and where.
    pub clicked: Mutex<(u64, Point)>,
    /// Where the pointer rests.
    pub rests: Mutex<Point>,
    /// What it looks like, before anything is done in it and after.
    pub pictures: Vec<Pixels>,
}

impl Form {
    pub fn new(title: &str, parts: &[(&'static str, &str)]) -> Self {
        let part = |(at, (role, name)): (usize, &(&'static str, &str))| Element {
            role,
            name: (*name).into(),
            value: String::new(),
            area: Area { x: 20, y: 20 + 30 * at as i32, width: 160, height: 20 },
            enabled: true,
        };
        Self {
            title: title.into(),
            parts: Mutex::new(parts.iter().enumerate().map(part).collect()),
            pressed: Mutex::default(),
            keyboard: Mutex::default(),
            taken: AtomicBool::default(),
            dark: AtomicBool::default(),
            clicked: Mutex::default(),
            rests: Mutex::new(Point { x: -1, y: -1 }),
            pictures: Vec::new(),
        }
    }

    pub fn holds(&self, name: &str) -> String {
        let parts = self.parts.lock().expect("not poisoned");
        parts.iter().find(|part| part.name == name).expect("it is there").value.clone()
    }

    fn area(&self) -> Area {
        let (width, height) = self.pictures.first().map_or((400, 300), |picture| (picture.width, picture.height));
        Area { x: 0, y: 0, width: width as i32, height: height as i32 }
    }
}

impl Machine for Form {
    fn displays(&self) -> Vec<Display> {
        vec![Display { area: self.area(), scale: 1. }]
    }
    fn pixels(&self, area: Area) -> Done<Pixels> {
        let parts = self.parts.lock().expect("not poisoned");
        let shade = parts.iter().map(|part| part.value.len()).sum::<usize>() + self.pressed.lock().expect("not poisoned").len();
        if let [before, .., after] = &self.pictures[..] {
            return Ok(screen::picture::cut(if shade == 0 { before } else { after }, self.area(), area));
        }
        let (width, height) = (area.width as u32, area.height as u32);
        Ok(Pixels { width, height, bytes: vec![(shade as u8).wrapping_mul(20); (width * height * 4) as usize] })
    }
    fn pointer(&self) -> Point {
        *self.rests.lock().expect("not poisoned")
    }
    fn frames(&self) -> Vec<Frame> {
        vec![Frame { id: 7, title: self.title.clone(), program: "form".into(), area: self.area(), minimised: false }]
    }
    fn elements(&self, _: isize, _: Area) -> Vec<Element> {
        self.parts.lock().expect("not poisoned").clone()
    }
    fn text(&self, _: isize) -> String {
        String::new()
    }
    fn element_at(&self, at: Point) -> Option<Element> {
        self.parts.lock().expect("not poisoned").iter().find(|part| part.area.has(at)).cloned()
    }
    fn focused(&self) -> Option<Element> {
        let (at, _) = (*self.keyboard.lock().expect("not poisoned"))?;
        Some(self.parts.lock().expect("not poisoned")[at].clone())
    }
    fn selected(&self, _: isize) -> Option<Selected> {
        let (at, all) = (*self.keyboard.lock().expect("not poisoned"))?;
        let value = self.parts.lock().expect("not poisoned")[at].value.clone();
        let (text, before) = if all { (value, String::new()) } else { (String::new(), value) };
        Some(Selected { text, before, writes: true })
    }
    fn select(&self, _: isize, text: &str) -> bool {
        let parts = self.parts.lock().expect("not poisoned");
        let found = parts.iter().position(|part| part.value == text);
        *self.keyboard.lock().expect("not poisoned") = found.map(|at| (at, true));
        found.is_some()
    }
    fn press(&self, at: Point, _: Button, _: u8, _: &[Modifier]) -> Done {
        let mut parts = self.parts.lock().expect("not poisoned");
        let found = parts.iter().position(|part| part.area.has(at)).ok_or(Refused("nothing is there".into()))?;
        let part = &mut parts[found];
        *self.keyboard.lock().expect("not poisoned") = (part.role == "field").then_some((found, false));
        if part.role == "checkbox" {
            part.value = if part.value == "on" { "off".into() } else { "on".into() };
        }
        if part.role != "field" {
            self.pressed.lock().expect("not poisoned").push(part.name.clone());
        }
        Ok(())
    }
    fn hover(&self, _: Point) -> Done {
        Ok(())
    }
    fn drag(&self, _: Point, _: Point, _: &dyn Fn() -> bool) -> Done {
        Ok(())
    }
    fn scroll(&self, _: Point, _: i32, _: i32, _: &dyn Fn() -> bool) -> Done {
        Ok(())
    }
    fn write(&self, text: &str) -> Done {
        let mut keyboard = self.keyboard.lock().expect("not poisoned");
        let (at, all) = keyboard.as_mut().ok_or(Refused("nothing has the keyboard".into()))?;
        let value = &mut self.parts.lock().expect("not poisoned")[*at].value;
        if std::mem::take(all) {
            value.clear();
        }
        value.push_str(text);
        Ok(())
    }
    fn key(&self, chord: &Chord) -> Done {
        if let (Key::Writes('a'), Some((_, all))) = (&chord.key, self.keyboard.lock().expect("not poisoned").as_mut()) {
            *all = true;
        }
        Ok(())
    }
    fn handle(&self, _: isize, _: Handling) -> Done {
        Ok(())
    }
    fn open(&self, _: &str) -> Done<String> {
        Err(Refused("not from here".into()))
    }
    fn give_way(&self) {}
    fn silent(&self) -> Option<screen::machine::Trouble> {
        self.dark.load(Ordering::SeqCst).then(|| screen::machine::Trouble(screen::behind::SCREEN_OFF.into()))
    }
    fn small(&self, wide: u32, high: u32) -> Done<Pixels> {
        self.pixels(Area { x: 0, y: 0, width: wide as i32, height: high as i32 })
    }
    fn gives_way(&self) -> bool {
        self.taken.load(Ordering::SeqCst)
    }
    fn watch(&self, _: bool) {}
    fn hands(&self) -> Hands {
        Hands { since: Some(1000), presses: self.clicked().0 }
    }
    fn clicked(&self) -> (u64, Point) {
        *self.clicked.lock().expect("not poisoned")
    }
    fn stopped(&self) -> bool {
        false
    }
}

/// The user's computer: a window they are in, and those behind it.
#[derive(Default)]
struct Desk {
    behind: Vec<(isize, String)>,
    still: Still,
    brought: Mutex<Vec<isize>>,
    escaped: AtomicBool,
}

impl Machine for Desk {
    fn displays(&self) -> Vec<Display> {
        self.still.displays()
    }
    fn pixels(&self, area: Area) -> Done<Pixels> {
        self.still.pixels(area)
    }
    fn pointer(&self) -> Point {
        self.still.pointer()
    }
    fn frames(&self) -> Vec<Frame> {
        let front = self.still.frames().remove(0);
        let behind = self.behind.iter().map(|(id, title)| Frame { id: *id, title: title.clone(), program: title.clone(), ..front.clone() });
        std::iter::once(front.clone()).chain(behind).collect()
    }
    fn elements(&self, _: isize, _: Area) -> Vec<Element> {
        Vec::new()
    }
    fn text(&self, _: isize) -> String {
        String::new()
    }
    fn element_at(&self, _: Point) -> Option<Element> {
        None
    }
    fn focused(&self) -> Option<Element> {
        None
    }
    fn press(&self, _: Point, _: Button, _: u8, _: &[Modifier]) -> Done {
        Ok(())
    }
    fn hover(&self, _: Point) -> Done {
        Ok(())
    }
    fn drag(&self, _: Point, _: Point, _: &dyn Fn() -> bool) -> Done {
        Ok(())
    }
    fn scroll(&self, _: Point, _: i32, _: i32, _: &dyn Fn() -> bool) -> Done {
        Ok(())
    }
    fn write(&self, _: &str) -> Done {
        Ok(())
    }
    fn key(&self, _: &Chord) -> Done {
        Ok(())
    }
    fn handle(&self, id: isize, handling: Handling) -> Done {
        assert_eq!(handling, Handling::Front);
        self.brought.lock().expect("not poisoned").push(id);
        Ok(())
    }
    fn open(&self, _: &str) -> Done<String> {
        Ok(String::new())
    }
    fn give_way(&self) {}
    fn watch(&self, _: bool) {}
    fn hands(&self) -> Hands {
        Hands::default()
    }
    fn stopped(&self) -> bool {
        self.escaped.swap(false, Ordering::SeqCst)
    }
}

const FORM: [(&str, &str); 3] = [("field", "Doctor"), ("checkbox", "I have read the rules"), ("button", "Send")];
/// The step that has the form of this number filled in.
fn behind(number: usize) -> String {
    format!("On it.\n/behind \"Registration {number}\" \"The form {number}\" \"Doctor: Oka\"\n/done")
}

/// The first program is the conversation's, and does what `first` says of a
/// message; the others are given each a form, and do what `works` says.
fn with_forms(
    forms: usize,
    first: impl Fn(&str) -> String + 'static,
    works: impl Fn(usize, &str) -> String + 'static,
) -> (Tried, Vec<Arc<Form>>, Arc<Desk>) {
    let mut tried = Tried::new(move |program, line| {
        prompted(line, || {
            let given = told(line);
            let said = if program == 1 { first(&given) } else { works(program - 1, &given) };
            if said.is_empty() {
                return Vec::new();
            }
            vec![writes(&said), answer(line, json!({ "stopReason": "end_turn" }))]
        })
    });
    let all: Vec<Arc<Form>> = (1..=forms).map(|number| Arc::new(Form::new(&format!("Registration {number}"), &FORM))).collect();
    let desk = Arc::new(Desk {
        behind: (1..=forms).map(|number| (number as isize * 10, format!("Registration {number}"))).collect(),
        ..Desk::default()
    });
    let given = all.clone();
    tried.running.only = Box::new(move |id| {
        given.get(id as usize / 10 - 1).cloned().map(|form| form as Arc<dyn Machine>)
    });
    tried.running.machine = Some(desk.clone());
    let told = tried.running.told.clone();
    let happened = move |happened| drop(told.send(Input::Screen(happened)));
    tried.running.doer = Some(Doer::start(desk.clone(), happened).expect("it starts"));
    (tried, all, desk)
}

impl Tried {
    /// Lives, with nobody speaking, until it is so.
    pub fn lives(&mut self, so: impl Fn(&Running) -> bool) {
        let end = Instant::now() + Duration::from_secs(20);
        loop {
            while let Ok(input) = self.receiver.recv_timeout(Duration::from_millis(20)) {
                self.running.take(input);
            }
            self.running.goes_on_aside(Instant::now());
            self.running.notice_rest();
            self.running.show();
            if so(&self.running) {
                return;
            }
            assert!(Instant::now() < end, "it never was: {:?} {:?}", self.running.next.under_way, self.running.next.news);
        }
    }

    pub fn asks_for(&mut self, said: &str) {
        self.running.take(Input::Command(Command::Tell(said.into())));
        self.lives(|running| !running.talk.works());
    }

    fn stands(&self) -> Vec<Stands> {
        self.running.next.under_way.iter().map(|one| one.stands).collect()
    }
}

fn asked(running: &Running) -> Option<String> {
    let (ask, _) = running.talk.view().asked?;
    Some(ask.input["question"].as_str()?.to_string())
}

#[test]
fn a_task_is_done_behind_while_the_user_talks_of_something_else() {
    let first = |given: &str| if given.contains("form") && !given.contains("is over") { behind(1) } else { "It is noon.".into() };
    let works = |_: usize, _: &str| "/set #1 \"Oka\"\n/click #2\n/wait 0\nThe form is filled in.\n/done".to_string();
    let (mut tried, forms, desk) = with_forms(1, first, works);
    tried.asks_for("Fill in the form while I finish my mail.");
    // The conversation is free, before anything is done.
    assert!(tried.running.talk.is_quiet() && !tried.running.talk.works());
    let shown = tried.running.next.under_way.clone();
    assert_eq!((shown.len(), shown[0].name.as_str()), (1, "The form 1"));
    assert_eq!(shown[0].what, What::Behind { window: "Registration 1".into() });
    tried.lives(|running| running.next.news.is_some());
    // Its agent has nothing but its task and its window.
    let (program, given) = tried.given();
    assert_eq!(program, 2);
    assert!(given.contains("<task>Doctor: Oka</task>") && given.contains("in front: \"Registration 1\""), "{given}");
    assert!(!given.contains("finish my mail") && !given.contains("Notes"), "{given}");
    let started = tried.last("session/new").expect("started").1;
    assert_eq!(started.pointer("/_meta/claudeCode/options/tools"), Some(&json!([])));
    assert_eq!(started.pointer("/_meta/claudeCode/options/settings/remoteControlAtStartup"), Some(&json!(false)));
    assert_eq!((forms[0].holds("Doctor"), forms[0].holds("I have read the rules")), ("Oka".into(), "on".into()));
    // The user is told, with a button that shows it.
    let news = tried.running.next.news.clone().expect("told");
    assert_eq!((news.text.as_str(), news.then), ("The form is filled in.", Then::ShowMe));
    assert_eq!((tried.stands(), tried.lines(By::Agent).last().cloned()), (vec![Stands::Done], Some("The form is filled in.".into())));
    tried.running.take(Input::Command(Command::ShowMe(news.id)));
    let end = Instant::now() + Duration::from_secs(5);
    while desk.brought.lock().expect("not poisoned").is_empty() && Instant::now() < end {}
    assert_eq!(*desk.brought.lock().expect("not poisoned"), [10]);
    tried.running.show();
    assert_eq!((tried.stands(), tried.running.next.news.clone()), (vec![], None));
    // And the agent of the conversation, with what is said next: once.
    tried.asks_for("What time is it?");
    let (program, given) = tried.given();
    assert!(program == 1 && given.contains("\"The form 1\" is over: The form is filled in.\n<user>What time is it?"), "{given}");
    tried.asks_for("And in Rome?");
    assert!(!tried.given().1.contains("The form"));
}

#[test]
fn two_of_them_ask_one_after_the_other_and_a_yes_goes_to_the_one_that_asked() {
    let first = |given: &str| {
        if given.contains("Both") { format!("{}\n{}", behind(1).replace("/done", ""), behind(2).replace("On it.", "")) } else { "It is noon.".into() }
    };
    let works = |_: usize, given: &str| {
        if given.contains("<task>") { "/click #3".to_string() } else { "It is sent.\n/done".into() }
    };
    let (mut tried, forms, _) = with_forms(2, first, works);
    tried.asks_for("Both, please.");
    tried.lives(|running| running.next.under_way.iter().all(|one| one.stands == Stands::Asks));
    tried.lives(|running| running.next.asks_for.is_some());
    let one = tried.running.next.asks_for.expect("asked");
    let names: Vec<(u64, String)> = tried.running.next.under_way.iter().map(|one| (one.id, one.name.clone())).collect();
    let name = |id: u64| names.iter().find(|(of, _)| *of == id).expect("it is there").1.clone();
    assert_eq!(asked(&tried.running), Some(format!("{}: Can I press Send, in form?", name(one))));
    // What its window looks like goes with it.
    tried.lives(|running| running.next.peek.as_ref().is_some_and(|peek| Some(peek.id) == running.next.asks_for));
    // They ask for something else: that comes first, and it is asked again.
    tried.asks_for("What time is it?");
    assert_eq!(tried.lines(By::Agent).last().map(String::as_str), Some("It is noon."));
    assert!(forms.iter().all(|form| form.pressed.lock().expect("not poisoned").is_empty()));
    tried.lives(|running| running.next.asks_for == Some(one));
    std::thread::sleep(KNOWN);
    tried.running.take(Input::Command(Command::Tell("Yes, go ahead.".into())));
    tried.lives(|running| running.next.asks_for.is_some_and(|asks| asks != one));
    let pressed = |id: u64| {
        let form = usize::from(!name(id).ends_with('1'));
        forms[form].pressed.lock().expect("not poisoned").clone()
    };
    let two = tried.running.next.asks_for.expect("asked");
    tried.lives(|_| pressed(one) == ["Send"]);
    assert_eq!(pressed(two), Vec::<String>::new());
    std::thread::sleep(KNOWN);
    tried.running.take(Input::Command(Command::Tell("No.".into())));
    tried.lives(|running| running.next.under_way.iter().all(|one| one.stands == Stands::Done) && running.next.under_way.len() < 3);
    assert_eq!(pressed(two), Vec::<String>::new());
    // The agent of the second was told no.
    let written = tried.fake.written.borrow();
    assert!(written.iter().any(|(program, line)| *program > 1 && line.to_string().contains("the user said no")));
}

/// Longer than it takes a user to know that they are asked something.
const KNOWN: Duration = Duration::from_millis(650);

#[test]
fn what_is_done_behind_is_stopped_by_saying_so_from_the_list_or_with_escape() {
    let first = |given: &str| match () {
        () if given.contains("Forget") => "/end \"the form 1\"\n/done".into(),
        () if given.contains("again") => behind(1),
        () if given.contains("Never") => "/end \"the export\"\n/done".into(),
        () => format!("{}\n{}", behind(1), "Go on."),
    };
    // Its agent never writes.
    let (mut tried, _, desk) = with_forms(1, first, |_, _| String::new());
    let begins = |tried: &mut Tried| {
        tried.asks_for("Fill it in again.");
        tried.lives(|running| running.talk.behind == 1);
        assert_eq!(tried.stands(), [Stands::Goes]);
    };
    begins(&mut tried);
    // Nothing goes on in front: it is what they mean.
    tried.running.take(Input::Command(Command::Tell("Stop.".into())));
    tried.running.show();
    assert_eq!(tried.stands(), []);
    assert_eq!(tried.running.next.news.as_ref().map(|news| news.text.as_str()), Some("Stopped: The form 1"));
    begins(&mut tried);
    let id = tried.running.next.under_way[0].id;
    tried.running.take(Input::Command(Command::End(id)));
    tried.running.show();
    assert_eq!(tried.stands(), []);
    begins(&mut tried);
    tried.asks_for("Forget the form.");
    assert_eq!(tried.stands(), []);
    begins(&mut tried);
    desk.escaped.store(true, Ordering::SeqCst);
    tried.lives(|running| running.next.under_way.is_empty());
    assert_eq!(tried.running.next.news.as_ref().map(|news| news.text.as_str()), Some("Stopped: The form 1"));
    // One key, or stop while something is said in front, leaves it alone.
    begins(&mut tried);
    tried.running.take(Input::Command(Command::Quiet));
    tried.running.take(Input::Command(Command::Stop));
    tried.running.show();
    assert_eq!(tried.stands(), [Stands::Goes]);
}

#[test]
fn what_it_was_about_to_do_isn_t_told_as_what_came_of_it() {
    let first = |given: &str| if given.contains("form while") { behind(1) } else { "I see.".into() };
    let works = |_: usize, _: &str| "The rules aren't read yet, so I'll tick that.\n/click #2\n/done".to_string();
    let (mut tried, _, _) = with_forms(1, first, works);
    tried.asks_for("Fill in the form while I finish my mail.");
    tried.lives(|running| running.next.news.is_some());
    assert_eq!(tried.running.next.news.as_ref().map(|news| news.text.as_str()), Some("The form 1: it's done."));
}

#[test]
fn a_page_isn_t_worked_in_with_the_screen_off_and_the_user_is_told_why() {
    let first = |given: &str| if given.contains("form while") || given.contains("again") { behind(1) } else { "I see.".into() };
    let (mut tried, forms, _) = with_forms(1, first, |_, _| "/set #1 \"Oka\"\n/look".into());
    // From the start: its agent isn't even asked.
    forms[0].dark.store(true, Ordering::SeqCst);
    tried.asks_for("Fill in the form while I finish my mail.");
    tried.lives(|running| running.next.news.is_some());
    let said = "The form 1: the page only shows with the screen on.";
    assert_eq!(tried.running.next.news.as_ref().map(|news| news.text.as_str()), Some(said));
    assert_eq!((tried.stands(), tried.given().0), (vec![Stands::Failed], 1));
    // In the middle of it.
    forms[0].dark.store(false, Ordering::SeqCst);
    tried.asks_for("Try again.");
    tried.lives(|_| forms[0].holds("Doctor") == "Oka");
    forms[0].dark.store(true, Ordering::SeqCst);
    tried.lives(|running| running.next.under_way.iter().all(|one| one.stands == Stands::Failed));
}

#[test]
fn what_can_t_be_done_behind_is_told_to_the_agent() {
    let first = |given: &str| match () {
        () if given.contains("wasn't done") => "I can't.\n/done".into(),
        () if given.contains("fourth") => behind(4),
        () if given.contains("bank") => "/behind \"My bank\" \"The bank\" \"Pay\"\n/done".into(),
        () => format!("{}\n{}\n{}", behind(1), behind(2), behind(3)).replace("/done", ""),
    };
    let (mut tried, _, _) = with_forms(4, first, |_, _| String::new());
    tried.asks_for("Pay at the bank.");
    assert!(tried.given().1.contains("/behind \\\"The bank\\\" wasn't done: there is no such window")
        || tried.given().1.contains("/behind \"The bank\" wasn't done: there is no such window"), "{}", tried.given().1);
    tried.asks_for("All three.");
    assert_eq!(tried.stands().len(), 3);
    tried.asks_for("And the fourth.");
    assert_eq!(tried.stands().len(), 3);
    let told = tried.fake.written.borrow().iter().any(|(_, line)| line.to_string().contains("three are under way"));
    assert!(told);
}

#[test]
fn what_isn_t_to_be_looked_at_is_kept_at_once_and_can_be_undone() {
    let (mut tried, _, _) = with_forms(1, |_| String::new(), |_, _| String::new());
    // The settings of the window follow.
    let kept = |tried: &Tried| {
        let told = tried.running.next.set.last().map(|(_, values)| values["private"].clone());
        (told.expect("told"), tried.running.settings.private.clone())
    };
    tried.running.take(Input::Command(Command::Tell("Don't look at this.".into())));
    tried.running.show();
    // The agent doesn't hear of it.
    assert!(tried.last("session/prompt").is_none());
    let news = tried.running.next.news.clone().expect("told");
    assert_eq!((news.text.as_str(), news.then), ("I don't look at Notes any more.", Then::Undo));
    assert_eq!(kept(&tried), (json!(["Notes"]), vec!["Notes".to_string()]));
    tried.running.take(Input::Command(Command::Undo(news.id)));
    tried.running.show();
    assert_eq!((kept(&tried), tried.running.next.news.clone()), ((json!([]), Vec::new()), None));
}

/// The picture kept in `file`, a bitmap of four bytes a pixel.
fn bitmap(file: &Path) -> Pixels {
    let bytes = std::fs::read(file).expect("the picture");
    let number = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().expect("four"));
    let (from, width, height) = (number(10) as usize, number(18), number(22));
    // The last line comes first.
    let lines = bytes[from..].chunks_exact(width as usize * 4).take(height as usize).rev();
    Pixels { width, height, bytes: lines.flatten().copied().collect() }
}

/// What a small task costs, and how long it takes: a form filled in by the
/// real Claude, which is given what it is in the application. In
/// `ALOUD_TRIAL`: the folder of the agents, and one with `form-0.bmp`, the
/// form, and `form-1.bmp`, the same filled in.
#[test]
#[ignore = "talks with Claude: two short sessions with its smallest model"]
fn a_small_task_with_the_real_agent() {
    let trial = std::env::var("ALOUD_TRIAL").expect("ALOUD_TRIAL");
    let (agents_in, pictures) = trial.split_once('|').expect("two folders");
    agents::installed_in(agents_in.into());
    let program = AgentKind::ClaudeCode.find().expect("Claude's adapter");
    let folder = tempfile::tempdir().expect("a folder");
    let settings = Settings::default();
    for bare in [true, false] {
        let places = [
            ("field", "Name of the child", 200, 55, 300, 30),
            ("field", "Doctor", 200, 105, 300, 30),
            ("field", "First lesson", 200, 155, 300, 30),
            ("field", "Phone of a parent", 200, 205, 300, 30),
            ("checkbox", "I have read the rules", 20, 257, 190, 24),
            ("button", "Register", 20, 310, 120, 34),
        ];
        let mut form = Form::new("Swimming lessons - Registration", &places.map(|place| (place.0, place.1)));
        for (part, place) in form.parts.get_mut().expect("not poisoned").iter_mut().zip(places) {
            part.area = Area { x: place.2, y: place.3, width: place.4, height: place.5 };
        }
        form.pictures = [0, 1].map(|n| bitmap(&Path::new(pictures).join(format!("form-{n}.bmp")))).into();
        let form = Arc::new(form);
        let setup = Setup {
            folder: folder.path().into(),
            instructions: beside::instructions(&settings),
            options: vec![("model".into(), "haiku".into())],
            bare,
            ..Setup::default()
        };
        let began = Instant::now();
        let (session, hearing) =
            Session::start(&agents::System, AgentKind::ClaudeCode, &program, &setup).expect("it starts");
        let (told, happens) = channel();
        let mut beside = Beside::new(Arc::new(move |_, happened| drop(told.send(happened))));
        beside
            .begin(crate::beside::Begins {
                id: 1,
                window: form.frames().remove(0),
                machine: form.clone(),
                session,
                hearing,
                name: "Filling in the form".into(),
                task: "Register Mina Okafor for swimming lessons: her doctor is Dr Okafor, the first lesson the \
                       user wants is Tuesday 12 January, and they have read the rules. Fill in all of it, but don't \
                       press Register: the user does it."
                    .into(),
                request: Request::default(),
                manners: doer::Manners { pace: doer::Pace::Fast, ..doer::Manners::default() },
                language: speech::Language::English,
            })
            .expect("it begins");
        println!("\nbare: {bare}");
        let over = loop {
            let happened = happens.recv_timeout(Duration::from_secs(90)).expect("it goes on");
            let at = began.elapsed().as_millis();
            match &happened {
                beside::Happened::Agent(agents::Heard::Line(line)) => {
                    let line: Value = serde_json::from_str(line).unwrap_or_default();
                    if let Some(count) = line.pointer("/result/_meta/quota/token_count") {
                        println!("{at:>6} answered: {count}");
                    }
                    if let Some(said) = line.pointer("/params/update/content/text") {
                        println!("{at:>6} {said}");
                    }
                    if line.get("error").is_some() || line.pointer("/result/sessionId").is_some() {
                        println!("{at:>6} {}", line.to_string().chars().take(160).collect::<String>());
                    }
                }
                beside::Happened::Agent(agents::Heard::Ended(why)) => println!("{at:>6} ended: {why}"),
                beside::Happened::Screen(doer::Happened::Finished(outcome)) => {
                    let next = outcome.next.as_ref().map(|(told, _)| told);
                    println!("{at:>6} finished: {next:?}");
                }
                _ => {}
            }
            if let Some(over) = beside.take(1, happened) {
                println!("{at:>6} over: {over:?}");
                break over;
            }
        };
        assert!(!over.failed);
        assert_eq!(form.holds("Doctor"), "Dr Okafor");
        assert_eq!((form.holds("Phone of a parent"), form.holds("I have read the rules")), (String::new(), "on".into()));
        assert_eq!(*form.pressed.lock().expect("not poisoned"), ["I have read the rules"]);
    }
}

/// The screen is the form, and the conversation's agent answers `said`.
fn with_form(said: &'static str) -> (Tried, Arc<Form>) {
    let mut tried = Tried::new(move |_, line| {
        prompted(line, || vec![writes(said), answer(line, json!({ "stopReason": "end_turn" }))])
    });
    let form = Arc::new(Form::new("Letter", &[("field", "Text"), ("button", "Close")]));
    let machine: Arc<dyn Machine> = form.clone();
    tried.running.machine = Some(machine.clone());
    let told = tried.running.told.clone();
    let happened = move |happened| drop(told.send(Input::Screen(happened)));
    tried.running.doer = Some(Doer::start(machine, happened).expect("it starts"));
    (tried, form)
}

#[test]
fn the_agent_is_told_that_they_are_in_a_call_while_they_are() {
    let (mut tried, _form) = with_form("Ten to nine.");
    for (at, in_call) in [true, false].into_iter().enumerate() {
        tried.running.next.in_call = in_call;
        tried.says("What time is it?");
        tried.lives(|running| running.talk.view().lines.iter().filter(|line| line.by == By::Agent).count() == at + 1);
        assert_eq!(tried.given().1.contains("The user is in a call"), in_call);
    }
}

#[test]
fn what_they_say_after_type_is_written_at_their_cursor_without_the_agent() {
    let (mut tried, form) = with_form("");
    form.press(Point { x: 30, y: 30 }, Button::Left, 1, &[]).expect("pressed");
    tried.says("Type: Hello Lina, I'll be there at nine.");
    tried.lives(|_| form.holds("Text") == "Hello Lina, I'll be there at nine.");
    assert!(tried.last("session/prompt").is_none(), "the agent isn't asked");
    assert_eq!(tried.running.next.news, None);
    assert_eq!(tried.lines(By::User), ["Type: Hello Lina, I'll be there at nine."]);
}

#[test]
fn what_replaces_what_they_selected_can_be_undone() {
    let (mut tried, form) = with_form("Here.\n/type \"Come at nine.\"\n/done");
    let long = "I was wondering whether you could perhaps come at nine.";
    form.parts.lock().expect("not poisoned")[0].value = long.into();
    *form.keyboard.lock().expect("not poisoned") = Some((0, true));
    tried.asks_for("Make this shorter.");
    let (_, given) = tried.given();
    assert!(given.contains(&format!("selected by the user: “{long}”\n")), "{given}");
    tried.lives(|running| running.next.news.is_some());
    assert_eq!(form.holds("Text"), "Come at nine.");
    let news = tried.running.next.news.clone().expect("told");
    assert_eq!((news.text.as_str(), news.then), ("Replaced", Then::Undo));
    tried.running.take(Input::Command(Command::Undo(news.id)));
    tried.lives(|_| form.holds("Text") == long);
    assert_eq!(tried.running.next.news, None);
    // What they had changed since is left alone.
    tried.running.replaced(screen::doer::Replaced { window: 7, before: long.into(), after: "Come at nine.".into() });
    let id = tried.running.next.news.clone().expect("told").id;
    tried.running.take(Input::Command(Command::Undo(id)));
    tried.lives(|running| running.next.news.is_some());
    assert!(tried.running.next.news.clone().expect("told").text.starts_with("The text has changed since."));
    assert_eq!(form.holds("Text"), long);
}
