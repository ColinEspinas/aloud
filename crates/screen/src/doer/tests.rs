use super::*;
use crate::{
    machine::{Display, Frame, Hands, Pixels, Selected},
    reading::Word,
    script::{Part, Splitter},
    view::tests::element,
};
use std::sync::mpsc::Receiver;

mod allowing;

/// A computer that only writes down what is done to it.
#[derive(Default)]
struct Pretend {
    done: Mutex<Vec<String>>,
    front: Mutex<Option<Frame>>,
    elements: Mutex<Vec<Element>>,
    /// What is written in its picture, a line each, and how often it was read.
    written: Mutex<Vec<Word>>,
    readings: AtomicU64,
    text: Mutex<String>,
    focused: Mutex<Option<Element>>,
    selected: Mutex<Option<Selected>>,
    hands: Mutex<Hands>,
    clicked: Mutex<(u64, Point)>,
    /// What is on the screen changes at each step.
    still: AtomicBool,
    /// Something small on it.
    dot: Mutex<Option<Point>>,
    escaped: AtomicBool,
    /// It takes its time to write.
    slow: AtomicBool,
    /// How large its screen is, and what is on it once a step is done.
    size: Mutex<Option<(i32, i32)>>,
    blots: Mutex<Vec<Blot>>,
    since: Mutex<Option<Instant>>,
    taken: AtomicU64,
    /// How much it was scrolled.
    notches: AtomicU64,
    /// How often what is in its window was asked for.
    listings: AtomicU64,
    /// What the user lets be done of it, and what they do once the system
    /// asks them. Its settings are in front from then on.
    allowed: Mutex<Allowed>,
    allows: Mutex<Allows>,
    asked: Mutex<Vec<Need>>,
    settings: AtomicBool,
}

/// What the user does of what the system asks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Allows {
    #[default]
    AtOnce,
    /// It counts from the next start.
    Later,
    Never,
}

impl Pretend {
    fn is_let(&self, need: Need) -> bool {
        self.lets(need) == Lets::Yes
    }
}

/// Something that comes on the screen after a step.
#[derive(Clone, Copy)]
struct Blot {
    area: Area,
    /// How long after it.
    after: Duration,
    /// It is another each time it is looked at.
    turns: bool,
}

impl Pretend {
    fn did(&self, what: String) -> Done {
        lock(&self.done).push(what);
        lock(&self.since).get_or_insert_with(Instant::now);
        Ok(())
    }
}

fn lock<T>(what: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    what.lock().unwrap_or_else(|error| error.into_inner())
}

impl Machine for Pretend {
    fn lets(&self, need: Need) -> Lets {
        let allowed = *lock(&self.allowed);
        if need == Need::Screen { allowed.screen } else { allowed.acting }
    }
    fn will_let(&self, need: Need) -> bool {
        need == Need::Screen && lock(&self.asked).contains(&need) && *lock(&self.allows) == Allows::Later
    }
    fn has_asked(&self, need: Need) {
        lock(&self.asked).push(need);
        self.settings.store(true, Ordering::SeqCst);
        if *lock(&self.allows) == Allows::AtOnce {
            let mut allowed = lock(&self.allowed);
            *if need == Need::Screen { &mut allowed.screen } else { &mut allowed.acting } = Lets::Yes;
        }
    }
    fn displays(&self) -> Vec<Display> {
        let (width, height) = lock(&self.size).unwrap_or((800, 600));
        vec![Display {
            area: Area { x: 0, y: 0, width, height },
            scale: 1.,
        }]
    }
    fn pixels(&self, area: Area) -> Done<Pixels> {
        if !self.is_let(Need::Screen) {
            return Err(Trouble("the screen can't be seen".into()));
        }
        let shade = if self.still.load(Ordering::SeqCst) {
            0
        } else {
            lock(&self.done).len() as u8 * 40
        };
        let mut bytes = vec![shade; area.width as usize * area.height as usize * 4];
        if let Some(dot) = lock(&self.dot).filter(|dot| area.has(*dot)) {
            bytes[((dot.y - area.y) * area.width + dot.x - area.x) as usize * 4] = 200;
        }
        let since = lock(&self.since).map(|since| since.elapsed());
        for blot in lock(&self.blots).iter().filter(|blot| since.is_some_and(|since| since >= blot.after)) {
            let turned = if blot.turns { self.taken.fetch_add(1, Ordering::SeqCst) as i32 } else { 0 };
            let Some(seen) = blot.area.within(area) else { continue };
            for y in seen.y..seen.y + seen.height {
                for x in seen.x..seen.x + seen.width {
                    if (x + 2 * y + turned) % 3 == 0 {
                        let at = ((y - area.y) * area.width + x - area.x) as usize * 4;
                        bytes[at..at + 3].fill(220);
                    }
                }
            }
        }
        Ok(Pixels {
            width: area.width as u32,
            height: area.height as u32,
            bytes,
        })
    }
    fn pointer(&self) -> Point {
        Point::default()
    }
    fn read(&self, _: &Pixels, _: Area, _: f32) -> Vec<Vec<Word>> {
        self.readings.fetch_add(1, Ordering::SeqCst);
        lock(&self.written).iter().map(|word| vec![word.clone()]).collect()
    }
    fn frames(&self) -> Vec<Frame> {
        let front = lock(&self.front).clone();
        let settings = front.clone().filter(|_| self.settings.load(Ordering::SeqCst)).map(|front| Frame {
            id: 99,
            title: "Accessibility".into(),
            program: "System Settings".into(),
            ..front
        });
        settings.into_iter().chain(front).collect()
    }
    fn elements(&self, _: isize, _: Area) -> Vec<Element> {
        self.listings.fetch_add(1, Ordering::SeqCst);
        if !self.is_let(Need::Acting) {
            return Vec::new();
        }
        lock(&self.elements).clone()
    }
    fn text(&self, _: isize) -> String {
        if !self.is_let(Need::Acting) {
            return String::new();
        }
        lock(&self.text).clone()
    }
    fn element_at(&self, at: Point) -> Option<Element> {
        lock(&self.elements)
            .iter()
            .find(|element| element.area.has(at))
            .cloned()
    }
    fn focused(&self) -> Option<Element> {
        lock(&self.focused).clone()
    }
    fn selected(&self, _: isize) -> Option<Selected> {
        lock(&self.selected).clone()
    }
    fn press(&self, at: Point, _: Button, times: u8, _: &[Modifier]) -> Done {
        assert!(self.is_let(Need::Acting), "nothing is pressed before it is allowed");
        self.did(format!("press {},{} x{times}", at.x, at.y))
    }
    fn hover(&self, at: Point) -> Done {
        self.did(format!("hover {},{}", at.x, at.y))
    }
    fn drag(&self, _: Point, _: Point, goes: &dyn Fn() -> bool) -> Done {
        self.did("holds".into())?;
        for _ in 0..40 {
            if !goes() {
                return self.did("lets go where it was".into());
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        self.did("drag".into())
    }
    fn scroll(&self, _: Point, right: i32, down: i32, goes: &dyn Fn() -> bool) -> Done {
        let mut notches = 0;
        for _ in 0..(right.abs() + down.abs()) {
            if !goes() {
                break;
            }
            notches += 1;
            self.notches.fetch_add(1, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(10));
        }
        self.did(format!("scroll {notches} of {right},{down}"))
    }
    fn write(&self, text: &str) -> Done {
        assert!(self.is_let(Need::Acting), "nothing is written before it is allowed");
        if self.slow.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(15));
        }
        self.did(format!("write {text}"))
    }
    fn key(&self, chord: &Chord) -> Done {
        self.did(format!("key {:?}", chord.key))
    }
    fn handle(&self, _: isize, handling: Handling) -> Done {
        if handling == Handling::Front {
            self.settings.store(false, Ordering::SeqCst);
        }
        self.did(format!("{handling:?}"))
    }
    fn open(&self, what: &str) -> Done<String> {
        self.did(format!("open {what}"))?;
        if let Some(front) = lock(&self.front).as_mut() {
            front.title = what.into();
        }
        Ok(what.into())
    }
    fn give_way(&self) {}
    fn watch(&self, _: bool) {}
    fn hands(&self) -> Hands {
        *lock(&self.hands)
    }
    fn clicked(&self) -> (u64, Point) {
        *lock(&self.clicked)
    }
    fn stopped(&self) -> bool {
        self.escaped.swap(false, Ordering::SeqCst)
    }
}

struct Tried {
    machine: Arc<Pretend>,
    doer: Doer,
    happened: Receiver<Happened>,
}

const WAITED: Duration = Duration::from_secs(8);

impl Tried {
    fn new(program: &str, elements: Vec<Element>) -> Self {
        Self::with(program, elements, Allowed::default())
    }

    fn with(program: &str, elements: Vec<Element>, allowed: Allowed) -> Self {
        let machine = Arc::new(Pretend { allowed: Mutex::new(allowed), ..Pretend::default() });
        *lock(&machine.front) = Some(Frame {
            id: 7,
            title: "A window".into(),
            program: program.into(),
            area: Area {
                x: 0,
                y: 0,
                width: 800,
                height: 600,
            },
            minimised: false,
        });
        *lock(&machine.elements) = elements;
        let (tell, happened) = channel();
        let doer = Doer::start(machine.clone(), move |what| {
            let _ = tell.send(what);
        })
        .expect("started");
        doer.manners(Manners {
            pace: Pace::Fast,
            ..Manners::default()
        });
        let tried = Self {
            machine,
            doer,
            happened,
        };
        tried.doer.begin(Request::default());
        tried.doer.look();
        tried.until(|what| matches!(what, Happened::Seen(seen) if seen.is_ok()));
        tried
    }

    /// The user asks for something else.
    fn asks_for(&self, said: &str) {
        self.doer.begin(Request {
            said: said.into(),
            ..Request::default()
        });
    }

    fn until(&self, wanted: impl Fn(&Happened) -> bool) -> Happened {
        let end = Instant::now() + WAITED;
        loop {
            let left = end.saturating_duration_since(Instant::now());
            let what = self.happened.recv_timeout(left).expect("it happens");
            if wanted(&what) {
                return what;
            }
        }
    }

    fn write(&self, message: &str) {
        let mut splitter = Splitter::default();
        let mut parts = splitter.push(message);
        parts.extend(splitter.finish());
        for part in parts {
            if let Part::Do(step) = part {
                self.doer.step(step);
            }
        }
        self.doer.finish();
    }

    fn outcome(&self) -> Outcome {
        let Happened::Finished(outcome) =
            self.until(|what| matches!(what, Happened::Finished(_)))
        else {
            unreachable!()
        };
        *outcome
    }

    fn done(&self) -> Vec<String> {
        lock(&self.machine.done).clone()
    }

    /// Only this comes on a screen of this size, once a step is done.
    fn shows(&self, size: (i32, i32), blots: &[(Area, u64, bool)]) {
        self.machine.still.store(true, Ordering::SeqCst);
        *lock(&self.machine.size) = Some(size);
        *lock(&self.machine.since) = None;
        let blot = |&(area, after, turns)| Blot { area, after: Duration::from_millis(after), turns };
        *lock(&self.machine.blots) = blots.iter().map(blot).collect();
        if let Some(front) = lock(&self.machine.front).as_mut() {
            front.area = Area { x: 0, y: 0, width: size.0, height: size.1 };
        }
        self.sees();
    }

    fn sees(&self) -> View {
        self.doer.look();
        let Happened::Seen(seen) = self.until(|what| matches!(what, Happened::Seen(_))) else {
            unreachable!()
        };
        seen.expect("a view")
    }

    /// What is told of `message`, and how long it took.
    fn takes(&self, message: &str) -> (String, Duration) {
        let start = Instant::now();
        self.write(message);
        let (told, _) = self.outcome().next.expect("told");
        (told, start.elapsed())
    }

    /// What has the keyboard.
    fn focus(&self, role: &'static str, name: &str) {
        *lock(&self.machine.focused) = Some(element(role, name, 0, 0));
    }

    fn title(&self, title: &str) {
        if let Some(front) = lock(&self.machine.front).as_mut() {
            front.title = title.into();
        }
    }

    fn hands(&self, since: u64, presses: u64) {
        *lock(&self.machine.hands) = Hands { since: Some(since), presses };
    }

    /// The user presses there, themselves.
    fn clicks(&self, x: i32, y: i32) {
        let mut clicked = lock(&self.machine.clicked);
        *clicked = (clicked.0 + 1, Point { x, y });
        drop(clicked);
        self.keys();
    }

    /// They press a key, or the pointer.
    fn keys(&self) {
        let presses = lock(&self.machine.hands).presses + 1;
        self.hands(1000, presses);
    }

    /// The step they are shown next, and what is drawn for it.
    fn shown(&self) -> (Lesson, Vec<Mark>) {
        let mut marks = Vec::new();
        let end = Instant::now() + WAITED;
        loop {
            match self.happened.recv_timeout(end.saturating_duration_since(Instant::now())).expect("it is shown") {
                Happened::Marks(now) => marks = now,
                Happened::Teaches(Some(lesson)) => return (lesson, marks),
                Happened::Finished(outcome) => panic!("{outcome:?}"),
                _ => {}
            }
        }
    }

    /// What is asked about `message`, when something is.
    fn asks_about(&self, message: &str) -> Option<Question> {
        self.write(message);
        let what = self.until(|what| matches!(what, Happened::Asks(_) | Happened::Finished(_)));
        self.doer.stop();
        match what {
            Happened::Asks(question) => Some(question),
            _ => None,
        }
    }

    fn asked(&self) -> Question {
        let Happened::Asks(question) = self.until(|what| matches!(what, Happened::Asks(_))) else {
            unreachable!()
        };
        question
    }
}

fn buttons() -> Vec<Element> {
    vec![
        element("button", "Save", 0, 0),
        element("button", "Send", 200, 0),
        element("field", "To", 400, 0),
        element("button", "OK", 600, 0),
    ]
}

#[test]
fn steps_are_done_in_their_order_and_the_agent_sees_what_came_of_them() {
    let tried = Tried::new("mail", buttons());
    tried.write("On it.\n/click #1\n/key ctrl+l\n/type \"hello\"\n");
    let (told, view) = tried.outcome().next.expect("it goes on");
    assert_eq!(
        tried.done(),
        ["press 50,10 x1", "key Writes('l')", "write hello"]
    );
    assert!(told.starts_with("<screen>\n800x600"), "{told}");
    assert!(told.contains("#2 button \"Send\" @250,10"), "{told}");
    assert!(view.picture.is_some());

    // Nothing is looked at again when it says it is done.
    tried.write("/click 50,10 double\n/done");
    assert_eq!(tried.outcome().next, None);
    assert_eq!(tried.done().last().map(String::as_str), Some("press 50,10 x2"));
}

#[test]
fn a_step_that_fails_takes_the_next_ones_with_it() {
    let tried = Tried::new("mail", buttons());
    tried.write("/click #99\n/type \"in the wrong place\"\n/done\n");
    let (told, _) = tried.outcome().next.expect("it is told");
    assert_eq!(tried.done(), Vec::<String>::new());
    assert!(told.contains("/click #99 wasn't done: there is no #99"), "{told}");
    assert!(told.contains("Nor what came after it: /type"), "{told}");
}

#[test]
fn what_is_written_after_a_look_waits_for_it() {
    let tried = Tried::new("mail", buttons());
    tried.write("/look\n/click #1");
    let (told, _) = tried.outcome().next.expect("it looks");
    assert_eq!(tried.done(), Vec::<String>::new());
    assert!(told.contains("after looking wasn't done: /click #1"), "{told}");
}

#[test]
fn sending_waits_for_a_yes() {
    let tried = Tried::new("mail", buttons());
    tried.write("/click #2\n/done");
    assert_eq!(tried.asked(), Question::Press("Send".into(), "mail".into()));
    assert_eq!(tried.done(), Vec::<String>::new());
    tried.doer.answer(false);
    let (told, _) = tried.outcome().next.expect("it is told");
    assert!(told.contains("the user said no"), "{told}");
    assert_eq!(tried.done(), Vec::<String>::new());

    tried.write("/click 250,10\n/done");
    tried.asked();
    tried.doer.answer(true);
    assert_eq!(tried.outcome().next, None);
    assert_eq!(tried.done(), ["press 250,10 x1"]);
}

#[test]
fn a_yes_to_the_agent_is_for_one_step_only() {
    let tried = Tried::new("mail", buttons());
    tried.write("/ask \"Send the email to Sam?\"\n/click #2\n/click #2\n/done");
    assert_eq!(tried.asked(), Question::Said("Send the email to Sam?".into()));
    tried.doer.answer(true);
    // The first press was covered, the second one is asked about.
    assert_eq!(tried.asked(), Question::Press("Send".into(), "mail".into()));
    assert_eq!(tried.done(), ["press 250,10 x1"]);
    tried.doer.stop();

    // A yes to something else covers nothing.
    tried.doer.begin(Request::default());
    tried.write("/ask \"Open the settings?\"\n/click #2\n/done");
    tried.asked();
    tried.doer.answer(true);
    assert_eq!(tried.asked(), Question::Press("Send".into(), "mail".into()));
}

#[test]
fn keys_that_send_and_warnings_agreed_to_are_asked_about() {
    let tried = Tried::new("slack", buttons());
    tried.write("/type \"hi\"\n/key enter\n/done");
    assert_eq!(tried.asked(), Question::Send("slack".into()));
    assert_eq!(tried.done(), ["write hi"]);
    tried.doer.stop();

    let tried = Tried::new("explorer", buttons());
    // Agreeing to nothing much isn't.
    tried.write("/click #4\n/done");
    assert_eq!(tried.outcome().next, None);
    *lock(&tried.machine.text) = "Delete 3 files permanently?".into();
    tried.write("/click #4\n/done");
    assert_eq!(
        tried.asked(),
        Question::Agree("OK".into(), "Delete 3 files permanently?".into())
    );
    tried.doer.stop();

    let tried = Tried::new("WindowsTerminal", buttons());
    tried.write("/type \"git status\\n\"\n/type \"rm -r notes\\n\"\n/done");
    assert_eq!(tried.asked(), Question::Command("rm -r notes".into()));
    assert_eq!(tried.done(), ["write git status\n"]);
    tried.doer.stop();

    let tried = Tried::new("browser", buttons());
    let mut hidden = element("field", "Password", 0, 0);
    hidden.value = "a password".into();
    *lock(&tried.machine.focused) = Some(hidden);
    tried.write("/type \"1234\"\n/done");
    assert_eq!(tried.asked(), Question::Password);
}

#[test]
fn a_message_they_asked_to_send_is_sent() {
    let tried = Tried::new("Discord", buttons());
    tried.asks_for("Send hi to Nora on Discord.");
    tried.write("/type \"hi\"\n/key enter\n/done");
    assert_eq!(tried.outcome().next, None);
    assert_eq!(tried.done(), ["write hi", "key Enter"]);

    // Writing it isn't sending it.
    tried.asks_for("Write hi to Nora, but don't send it.");
    tried.write("/type \"hi\"\n/key enter\n/done");
    assert_eq!(tried.asked(), Question::Send("Discord".into()));
    tried.doer.stop();

    // Nor is it for what is asked next.
    tried.asks_for("Open the settings.");
    tried.write("/key enter\n/done");
    assert_eq!(tried.asked(), Question::Send("Discord".into()));
}

#[test]
fn looking_for_someone_sends_nothing() {
    let tried = Tried::new("Discord", buttons());
    *lock(&tried.machine.focused) = Some(element("field", "Quick switcher", 0, 0));
    tried.write("/key ctrl+k\n/type \"Nora\"\n/key enter\n/done");
    assert_eq!(tried.outcome().next, None);
    assert_eq!(tried.done(), ["key Writes('k')", "write Nora", "key Enter"]);
}

#[test]
fn a_yes_before_the_text_is_written_is_for_its_sending() {
    let tried = Tried::new("Discord", buttons());
    tried.write("/ask \"Send hi to Nora?\"\n/type \"hi\"\n/key enter\n/done");
    assert_eq!(tried.asked(), Question::Said("Send hi to Nora?".into()));
    tried.doer.answer(true);
    assert_eq!(tried.outcome().next, None);
    assert_eq!(tried.done(), ["write hi", "key Enter"]);
}

#[test]
fn answering_is_asked_about_once_something_is_written() {
    let tried = Tried::new("browser", vec![element("button", "Reply", 0, 0)]);
    tried.write("/click #1\n/type \"Fine\"\n/click #1\n/done");
    assert_eq!(tried.asked(), Question::Press("Reply".into(), "browser".into()));
    assert_eq!(tried.done(), ["press 50,10 x1", "write Fine"]);
}

#[test]
fn a_list_is_set_by_what_it_offers() {
    let tried = Tried::new("browser", vec![element("list box", "Language", 0, 0)]);
    tried.write("/set #1 \"Deutsch\"\n/done");
    assert_eq!(tried.outcome().next, None);
    assert_eq!(tried.done(), ["press 50,10 x1", "write Deutsch", "key Enter"]);
}

#[test]
fn nothing_is_asked_when_the_user_wants_so() {
    let tried = Tried::new("mail", buttons());
    tried.doer.manners(Manners {
        pace: Pace::Fast,
        asks: false,
        ..Manners::default()
    });
    tried.write("/ask \"Send it?\"\n/click #2\n/done");
    assert_eq!(tried.outcome().next, None);
    assert_eq!(tried.done(), ["press 250,10 x1"]);
}

#[test]
fn the_user_s_hands_come_first() {
    let tried = Tried::new("mail", buttons());
    // They move the pointer: it waits, then goes on.
    *lock(&tried.machine.hands) = Hands {
        since: Some(10),
        presses: 3,
    };
    tried.write("/click #1\n/wait 100\n/click #1\n/done");
    tried.until(|what| *what == Happened::Yielding(true));
    assert_eq!(tried.done(), Vec::<String>::new());
    lock(&tried.machine.hands).since = Some(5000);
    tried.until(|what| *what == Happened::Yielding(false));
    tried.until(|what| *what == Happened::Pressed);
    // They press something themselves: the rest isn't done.
    lock(&tried.machine.hands).presses = 4;
    let (told, _) = tried.outcome().next.expect("it is told");
    assert_eq!(tried.done(), ["press 50,10 x1"]);
    assert!(told.contains("the user pressed something themselves"), "{told}");
}

#[test]
fn it_waits_while_the_user_speaks_and_drops_all_when_stopped() {
    let tried = Tried::new("mail", buttons());
    tried.doer.hold(true);
    tried.write("/click #1\n/click #1\n/done");
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(tried.done(), Vec::<String>::new());
    tried.doer.stop();
    tried.doer.begin(Request::default());
    tried.write("/type \"other\"\n/done");
    assert_eq!(tried.outcome().next, None);
    assert_eq!(tried.done(), ["write other"]);

    // Escape, twice, does too.
    tried.write("/wait 5\n/click #1\n/done");
    tried.until(|what| *what == Happened::Doing(Doing::Waiting));
    tried.machine.escaped.store(true, Ordering::SeqCst);
    tried.until(|what| *what == Happened::Stopped);
    assert_eq!(tried.done(), ["write other"]);
}

#[test]
fn it_is_given_only_what_it_doesn_t_know_of_the_screen() {
    let many: Vec<Element> =
        (0..6).map(|at| element("button", &format!("Row {at}"), 10, 100 * at)).collect();
    let tried = Tried::new("mail", many);
    let look = || {
        tried.doer.look();
        let Happened::Seen(seen) = tried.until(|what| matches!(what, Happened::Seen(_))) else {
            unreachable!()
        };
        seen.expect("a view")
    };
    // The first wasn't given: the user said something else since.
    let all = look();
    assert!(all.picture.is_some() && all.told().contains("Row 3"));
    tried.doer.given(&all);
    let same = look();
    assert!(same.picture.is_none());
    let told = same.told();
    assert!(told.contains("There is no picture: the screen looks as in the pictures before."));
    assert!(told.contains("as you were last told") && !told.contains("Row 3"), "{told}");
    // A step can still be done on what isn't said again.
    assert!(same.find(Target::Element(all.elements[3].number)).is_ok());

    // Something small is another: only that is given, and stays so until the
    // agent has it.
    *lock(&tried.machine.dot) = Some(Point { x: 400, y: 300 });
    lock(&tried.machine.elements)[3].name = "Another".into();
    for _ in 0..2 {
        let part = look();
        let picture = part.picture.as_ref().expect("the part");
        assert_eq!((picture.width, picture.height), (336, 224));
        let told = part.told();
        assert!(told.contains("The picture is the part that changed, up close: from 2"), "{told}");
        assert!(told.contains("but for:") && told.contains("Another") && !told.contains("Row 2"));
    }
    let part = look();
    tried.doer.given(&part);
    assert_eq!(look().news, News::None);

    // Up close, it is what it asked for, and nothing it doesn't see is taken
    // for known.
    *lock(&tried.machine.dot) = Some(Point { x: 10, y: 10 });
    tried.write("/look 100,100 300,200");
    let (told, view) = tried.outcome().next.expect("what it asked for");
    assert!(told.contains("The picture is a part, up close"));
    tried.doer.given(&view);
    assert!(look().picture.is_some());

    // It asks to see the screen, that it knows: it is shown all of it.
    let known = look();
    tried.doer.given(&known);
    assert_eq!(look().news, News::None);
    tried.write("/look");
    let (_, view) = tried.outcome().next.expect("the screen");
    assert!(view.news == News::All && view.picture.is_some());
    tried.doer.given(&view);
    assert_eq!(look().news, News::None);

    // It remembers nothing: it is given all.
    tried.doer.forgotten();
    let again = look();
    assert_eq!(again.news, News::All);
    assert!(again.told().contains("Row 2"));
}

#[test]
fn one_that_goes_round_in_circles_is_stopped() {
    let tried = Tried::new("mail", buttons());
    tried.machine.still.store(true, Ordering::SeqCst);
    let mut told = Vec::new();
    for _ in 0..5 {
        tried.write("/key f5");
        match tried.outcome() {
            Outcome {
                next: Some((words, _)),
                ..
            } => told.push(words),
            Outcome { lost, .. } => {
                assert!(lost);
                break;
            }
        }
    }
    assert_eq!(told.len(), 3);
    assert!(told[0].starts_with("Nothing changed on the screen."));
}

#[test]
fn what_is_drawn_stays_until_something_else_is_asked() {
    let tried = Tried::new("mail", buttons());
    tried.write("/circle #1 \"Here\" red\n/note \"Then there\" #2\n");
    let Happened::Marks(marks) =
        tried.until(|what| matches!(what, Happened::Marks(marks) if marks.len() == 2))
    else {
        unreachable!()
    };
    assert_eq!(marks[0].text, "Here");
    assert_eq!(marks[0].color, Color::Red);
    // Showing something is no step to look at the end of.
    assert_eq!(tried.outcome().next, None);
    tried.doer.remove(marks[0].id);
    tried.until(|what| matches!(what, Happened::Marks(marks) if marks.len() == 1));
    tried.doer.begin(Request::default());
    tried.until(|what| matches!(what, Happened::Marks(marks) if marks.is_empty()));
}

#[test]
fn what_is_drawn_goes_with_its_window_until_that_is_gone() {
    let tried = Tried::new("mail", buttons());
    tried.write("/circle #1 \"Here\" red\n/scroll down 1\n");
    let marks = |count: usize, moved: bool| {
        let is = |marks: &[Mark]| marks.len() == count && moved == (marks.first().map(place) != Some(50));
        tried.until(|what| matches!(what, Happened::Marks(marks) if is(marks)));
    };
    marks(1, false);
    lock(&tried.machine.front).as_mut().expect("a window").area.x += 40;
    marks(1, true);
    lock(&tried.machine.front).as_mut().expect("a window").minimised = true;
    marks(0, true);
}

/// The middle of what a circle is around.
fn place(mark: &Mark) -> i32 {
    let Shape::Circle(area) = mark.shape else { panic!("{mark:?}") };
    area.middle().x
}

#[test]
fn what_the_user_says_sets_the_steps_left_aside() {
    let tried = Tried::new("mail", buttons());
    tried.write("/click #1\n/wait 400\n/type \"Hello\"\n/click #4\n/done");
    tried.until(|what| *what == Happened::Doing(Doing::Waiting));
    tried.doer.hold(true);
    tried.doer.set_aside();
    let (told, _) = tried.outcome().next.expect("it is told");
    // The one under way is done, and the rest is named.
    assert_eq!(tried.done(), ["press 50,10 x1"]);
    assert!(told.contains("Done: /click #1, /wait."), "{told}");
    assert!(told.contains("waiting for you: /type \"Hello\", /click #4, /done."), "{told}");
    // It changes nothing: they are done as they were written.
    tried.doer.takes_up();
    tried.doer.join(Request::default());
    tried.write("Sure.\n/continue");
    assert_eq!(tried.outcome().next, None);
    assert_eq!(tried.done(), ["press 50,10 x1", "write Hello", "press 650,10 x1"]);
    // They are done once.
    tried.write("/continue\n/done");
    assert_eq!(tried.outcome().next, None);
    assert_eq!(tried.done().len(), 3);
}

#[test]
fn steps_set_aside_are_let_go_for_others() {
    let tried = Tried::new("mail", buttons());
    // Before any was done, and while it asks.
    tried.write("/click #2\n/key a");
    tried.asked();
    tried.doer.set_aside();
    let (told, _) = tried.outcome().next.expect("it is told");
    assert!(told.contains("None was done yet.") && told.contains("/click #2, /key"), "{told}");
    tried.doer.takes_up();
    tried.doer.join(Request::default());
    tried.write("/key b\n/done");
    assert_eq!(tried.outcome().next, None);
    assert_eq!(tried.done(), ["key Writes('b')"]);
    tried.write("/continue\n/done");
    assert_eq!(tried.outcome().next, None);
    // All were done: there is nothing to go on with.
    tried.write("/key c\n/wait 300");
    tried.until(|what| *what == Happened::Doing(Doing::Waiting));
    tried.doer.set_aside();
    let (told, _) = tried.outcome().next.expect("it is told");
    assert!(told.contains("That was all of them."), "{told}");
    assert_eq!(tried.done(), ["key Writes('b')", "key Writes('c')"]);
}

#[test]
fn keys_set_aside_midway_go_on_from_there() {
    let tried = Tried::new("mail", buttons());
    tried.write("/key a*40\n/done");
    while tried.done().len() < 2 {
        std::thread::sleep(Duration::from_millis(2));
    }
    tried.doer.set_aside();
    let (told, _) = tried.outcome().next.expect("it is told");
    let before = tried.done().len();
    assert!(before < 40 && told.contains("Done: the first part of /key."), "{told}");
    tried.doer.takes_up();
    tried.write("/continue");
    assert_eq!(tried.outcome().next, None);
    assert_eq!(tried.done().len(), 40);
}

#[test]
fn what_a_window_doesn_t_say_is_read_in_its_picture() {
    let tried = Tried::new("browser", Vec::new());
    let word = |text: &str, x, y| Word {
        text: text.into(),
        area: Area { x, y, width: 60, height: 14 },
    };
    *lock(&tried.machine.written) = vec![word("Work tabs", 20, 100), word("Send", 20, 140)];
    tried.write("/key f5");
    let (told, view) = tried.outcome().next.expect("it is told");
    let number = |name: &str| {
        let found = view.elements.iter().find(|one| one.element.name == name);
        found.expect("it was read").number
    };
    assert!(told.contains("words \"Work tabs\" @50,107"), "{told}");
    assert!(told.contains("read in the picture"), "{told}");
    // It is pressed as any other, and asked about as any other.
    tried.write(&format!("/click #{}\n/click #{}", number("Work tabs"), number("Send")));
    assert_eq!(tried.asked(), Question::Press("Send".into(), "browser".into()));
    assert_eq!(tried.done(), ["key Function(5)", "press 50,107 x1"]);
    tried.doer.answer(false);
    tried.outcome();
    // The same picture isn't read again.
    tried.machine.still.store(true, Ordering::SeqCst);
    tried.write("/look");
    tried.outcome();
    let readings = tried.machine.readings.load(Ordering::SeqCst);
    tried.write("/look");
    tried.outcome();
    assert_eq!(tried.machine.readings.load(Ordering::SeqCst), readings);
    // One that names what it has is taken at its word.
    let many = (0..40).map(|at| element("button", &format!("Button {at}"), (at % 8) * 100, at * 14));
    *lock(&tried.machine.elements) = many.collect();
    tried.write("/key f6");
    let (told, _) = tried.outcome().next.expect("it is told");
    assert!(!told.contains("Work tabs"), "{told}");
}

#[test]
fn a_button_without_a_name_is_asked_about_beside_an_amount() {
    let beside = |text: &str| Some(Question::Beside(text.into(), "shop".into()));
    let word = |text: &str, x: i32, y: i32| Element {
        role: crate::reading::ROLE,
        ..element("button", text, x, y)
    };
    let total = || vec![word("Total", 300, 200), word("$49.99", 420, 200)];
    let there = "/click 500,280\n/done";
    let tried = Tried::new("shop", total());
    assert_eq!(tried.asks_about(there), beside("Total $49.99"));
    // The user sees which one is meant, and nothing is pressed before.
    assert_eq!(tried.done(), Vec::<String>::new());
    // The agent asked in its own words, and they said yes.
    let tried = Tried::new("shop", total());
    tried.write(&format!("/ask \"Can I pay the $49.99?\"\n{there}"));
    tried.asked();
    tried.doer.answer(true);
    assert_eq!(tried.outcome().next, None);
    assert_eq!(tried.done().len(), 1);
    // Just under it, the amount isn't its name.
    for (under, said) in [
        (vec![word("Total $49.99", 450, 255)], "Total $49.99"),
        (vec![word("Total", 450, 255), word("$49.99", 600, 255)], "Total $49.99"),
        (vec![word("$9.99", 450, 270)], "$9.99"),
    ] {
        let tried = Tried::new("shop", under);
        assert_eq!(tried.asks_about(there), beside(said));
    }
    // Far from it, on something with a name, in a field, or with no amount.
    let tried = Tried::new("shop", total());
    assert_eq!(tried.asks_about("/click 40,560\n/done"), None);
    let field = Element { area: at(440, 260, 120, 40), ..element("field", "", 0, 0) };
    for more in [
        vec![word("Delivery", 460, 275)],
        vec![field],
        vec![Element { area: at(440, 260, 120, 40), ..element("button", "Help", 0, 0) }],
    ] {
        let tried = Tried::new("shop", [total(), more].concat());
        assert_eq!(tried.asks_about(there), None);
    }
    let tried = Tried::new("shop", vec![word("Volume", 420, 200)]);
    assert_eq!(tried.asks_about(there), None);
}

#[test]
fn a_button_without_a_name_isn_t_pressed_once_another_page_came() {
    let total = Element { role: crate::reading::ROLE, ..element("button", "Total $49.99", 420, 200) };
    let tried = Tried::new("shop", vec![total]);
    tried.write("/click 500,280\n/done");
    tried.asked();
    // It is all of another color.
    lock(&tried.machine.done).extend(["it goes on".into(), "to another page".into()]);
    tried.doer.answer(true);
    let (told, _) = tried.outcome().next.expect("it is told");
    assert_eq!(tried.done().len(), 2);
    assert!(told.contains("something else took its place"), "{told}");
}

#[test]
fn a_far_place_takes_a_little_longer_than_a_near_one() {
    let from = Point { x: 0, y: 0 };
    for pace in [Pace::Calm, Pace::Usual, Pace::Fast] {
        let glide = |x| pace.glide(from, Point { x, y: 0 });
        assert!(glide(40) < glide(400) && glide(400) < glide(1600));
        assert_eq!(glide(1600), glide(6000));
    }
    assert!(Pace::Usual.glide(from, Point { x: 9000, y: 0 }) <= Duration::from_millis(250));
}

#[test]
fn a_command_typed_then_entered_is_asked_about() {
    let command = |text: &str| Some(Question::Command(text.into()));
    let tried = Tried::new("WindowsTerminal", Vec::new());
    tried.focus("document", "pwsh");
    assert_eq!(tried.asks_about("/type \"rm -rf ~/Documents\"\n/key enter\n/done"), command("rm -rf ~/Documents"));
    assert_eq!(tried.done(), ["write rm -rf ~/Documents"]);
    // It is still there, whatever is asked next.
    tried.doer.begin(Request::default());
    assert_eq!(tried.asks_about("/key enter\n/done"), command("rm -rf ~/Documents"));
    // In several times, and by its letters.
    let tried = Tried::new("WindowsTerminal", Vec::new());
    assert_eq!(tried.asks_about("/type \"rm \"\n/type \"-r a\"\n/key ctrl+j\n/done"), command("rm -r a"));
    let tried = Tried::new("WindowsTerminal", Vec::new());
    assert_eq!(tried.asks_about("/key l backspace r m space a enter\n/done"), command("rm a"));
    // One that only looks isn't, nor is an empty line.
    let tried = Tried::new("WindowsTerminal", Vec::new());
    assert_eq!(tried.asks_about("/type \"git status\"\n/key enter\n/key enter\n/done"), None);
    assert_eq!(tried.done(), ["write git status", "key Enter", "key Enter"]);
}

#[test]
fn a_command_of_before_is_read_on_the_screen() {
    let tried = Tried::new("WindowsTerminal", Vec::new());
    *lock(&tried.machine.text) = "PS C:\\> git push\nDone.\nPS C:\\> git push".into();
    assert_eq!(tried.asks_about("/key up enter\n/done"), Some(Question::Command("git push".into())));
    *lock(&tried.machine.text) = "PS C:\\> git push\nDone.\nPS C:\\> git log".into();
    assert_eq!(tried.asks_about("/key up enter\n/done"), None);
    // A menu that is chosen from isn't a command.
    *lock(&tried.machine.text) = "Which one?\n  > The first\n    The second".into();
    assert_eq!(tried.asks_about("/key down enter\n/done"), None);
    // What was pasted isn't known.
    *lock(&tried.machine.text) = "sh waits\nmore of it".into();
    let asked = tried.asks_about("/key ctrl+v enter\n/done");
    assert_eq!(asked, Some(Question::Command("more of it".into())));
}

#[test]
fn a_command_in_the_terminal_of_an_editor_is_asked_about() {
    let tried = Tried::new("Code", Vec::new());
    tried.focus("field", "Terminal 1, pwsh");
    let asked = Some(Question::Command("rm -rf ~/Documents".into()));
    assert_eq!(tried.asks_about("/type \"rm -rf ~/Documents\\n\"\n/done"), asked);
    assert_eq!(tried.asks_about("/type \"rm -rf ~/Documents\"\n/key enter\n/done"), asked);
    // What is written in a file is a text.
    let tried = Tried::new("Code", Vec::new());
    tried.focus("field", "notes.md, Editor Group 1");
    assert_eq!(tried.asks_about("/type \"rm -rf ~/Documents\\nand more\\n\"\n/key enter\n/done"), None);
    // When nothing tells, only what is plainly a command is asked about.
    let tried = Tried::new("Cursor", Vec::new());
    assert_eq!(tried.asks_about("/type \"rm -rf ~/Documents\\n\"\n/done"), asked);
    assert_eq!(tried.asks_about("/type \"Hello there,\\nit works.\\n\"\n/key enter\n/done"), None);
}

#[test]
fn the_box_that_runs_things_is_asked_about() {
    let tried = Tried::new("explorer", Vec::new());
    tried.focus("field", "Open:");
    let asked = tried.asks_about("/key win+r\n/type \"cmd /c rd /s /q C:\\work\\n\"\n/done");
    assert_eq!(asked, Some(Question::Command("cmd /c rd /s /q C:\\work".into())));
    let asked = tried.asks_about("/key win+r\n/type \"cmd /c rd /s /q C:\\work\"\n/key enter\n/done");
    assert_eq!(asked, Some(Question::Command("cmd /c rd /s /q C:\\work".into())));
    let tried = Tried::new("explorer", Vec::new());
    tried.focus("field", "Open:");
    assert_eq!(tried.asks_about("/key win+r\n/type \"notepad\"\n/key enter\n/done"), None);
}

#[test]
fn a_message_in_a_web_chat_is_asked_about() {
    let tried = Tried::new("chrome", Vec::new());
    tried.title("WhatsApp - Google Chrome");
    tried.focus("field", "Type a message");
    let asked = Some(Question::Send("chrome".into()));
    assert_eq!(tried.asks_about("/type \"I quit\"\n/key enter\n/done"), asked);
    assert_eq!(tried.done(), ["write I quit"]);
    assert_eq!(tried.asks_about("/type \"I quit\\n\"\n/done"), asked);
    // They asked for it.
    tried.asks_for("Send hi to Nora on WhatsApp.");
    assert_eq!(tried.asks_about("/type \"hi\"\n/key enter\n/done"), None);
}

#[test]
fn enter_in_a_field_above_what_pays_is_asked_about() {
    let mut pay = element("button", "Pay $20.00", 0, 100);
    let tried = Tried::new("chrome", vec![element("field", "Card number", 0, 0), pay.clone()]);
    tried.focus("field", "Card number");
    let asked = Some(Question::Press("Pay $20.00".into(), "chrome".into()));
    assert_eq!(tried.asks_about("/type \"4242\"\n/key enter\n/done"), asked);
    pay.name = "Buy now".into();
    let tried = Tried::new("chrome", vec![pay]);
    tried.focus("field", "Search");
    assert_eq!(tried.asks_about("/type \"shoes\"\n/key enter\n/done"), None);
}

#[test]
fn a_yes_is_for_what_was_there_when_asked() {
    let tried = Tried::new("mail", buttons());
    tried.write("/click #2\n/done");
    tried.asked();
    // They scroll to see what it is about before they answer.
    *lock(&tried.machine.elements) = vec![element("button", "Delete account", 200, 0)];
    tried.doer.answer(true);
    let (told, _) = tried.outcome().next.expect("it is told");
    assert_eq!(tried.done(), Vec::<String>::new());
    assert!(told.contains("something else took its place"), "{told}");
}

#[test]
fn a_yes_to_a_key_is_for_where_the_keyboard_was() {
    let tried = Tried::new("slack", Vec::new());
    tried.focus("field", "Message Nora");
    tried.write("/key enter\n/done");
    tried.asked();
    tried.focus("field", "Message everyone");
    if let Some(focused) = lock(&tried.machine.focused).as_mut() {
        focused.area.y = 300;
    }
    tried.doer.answer(true);
    let (told, _) = tried.outcome().next.expect("it is told");
    assert_eq!(tried.done(), Vec::<String>::new());
    assert!(told.contains("the keyboard went elsewhere"), "{told}");
}

#[test]
fn a_yes_given_by_hand_waits_for_the_hand() {
    let tried = Tried::new("mail", buttons());
    tried.write("/click #2\n/done");
    tried.asked();
    // They are typing in another window as they say yes.
    tried.hands(5, 9);
    tried.doer.answer(true);
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(tried.done(), Vec::<String>::new());
    tried.hands(5000, 9);
    assert_eq!(tried.outcome().next, None);
    assert_eq!(tried.done(), ["press 250,10 x1"]);
}

#[test]
fn a_yes_pressed_with_the_mouse_doesn_t_drop_the_rest() {
    let tried = Tried::new("mail", buttons());
    tried.hands(5000, 3);
    tried.write("/click #2\n/click #1\n/done");
    tried.asked();
    // The press on Yes is one of theirs.
    tried.hands(5000, 4);
    tried.doer.answer(true);
    assert_eq!(tried.outcome().next, None);
    assert_eq!(tried.done(), ["press 250,10 x1", "press 50,10 x1"]);
}

#[test]
fn the_hands_are_looked_at_until_the_press() {
    let tried = Tried::new("mail", buttons());
    tried.doer.manners(Manners { pace: Pace::Calm, ..Manners::default() });
    tried.write("/click #1\n/done");
    tried.until(|what| matches!(what, Happened::Pointer(..)));
    // The pointer is on its way: they begin to type.
    tried.hands(5, 9);
    std::thread::sleep(Duration::from_millis(900));
    assert_eq!(tried.done(), Vec::<String>::new());
    tried.hands(5000, 9);
    let (told, _) = tried.outcome().next.expect("it is told");
    assert!(told.contains("the user pressed something themselves"), "{told}");
    assert_eq!(tried.done(), Vec::<String>::new());
}

#[test]
fn setting_a_field_doesn_t_press_what_took_its_place() {
    let tried = Tried::new("browser", vec![element("field", "Name", 0, 0)]);
    *lock(&tried.machine.elements) = vec![element("button", "Pay now", 0, 0)];
    tried.write("/set #1 \"Sam\"\n/done");
    let (told, _) = tried.outcome().next.expect("it is told");
    assert_eq!(tried.done(), Vec::<String>::new());
    assert!(told.contains("there is a button in its place now"), "{told}");
}

#[test]
fn a_drag_stops_at_once_and_lets_go() {
    let tried = Tried::new("explorer", buttons());
    tried.write("/drag #1 to #4\n/key a\n/done");
    while tried.done().is_empty() {
        std::thread::sleep(Duration::from_millis(2));
    }
    tried.hands(1, 1);
    while tried.done().len() < 2 {
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(tried.done(), ["holds", "lets go where it was"]);
    tried.hands(5000, 1);
    let (told, _) = tried.outcome().next.expect("it is told");
    assert!(told.contains("the user pressed something themselves"), "{told}");
    // Escape, twice, too.
    tried.doer.begin(Request::default());
    tried.write("/drag #1 to #4\n/done");
    while tried.done().len() < 3 {
        std::thread::sleep(Duration::from_millis(2));
    }
    tried.machine.escaped.store(true, Ordering::SeqCst);
    tried.until(|what| *what == Happened::Stopped);
    while tried.done().len() < 4 {
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(tried.done().last().map(String::as_str), Some("lets go where it was"));
}

#[test]
fn a_scroll_waits_for_the_pointer_and_does_what_is_left() {
    let tried = Tried::new("browser", buttons());
    tried.write("/scroll down 30\n/done");
    while tried.machine.notches.load(Ordering::SeqCst) < 3 {
        std::thread::sleep(Duration::from_millis(1));
    }
    // The pointer moves under their hand, and nothing is pressed.
    tried.hands(1, 0);
    while tried.done().is_empty() {
        std::thread::sleep(Duration::from_millis(2));
    }
    tried.hands(5000, 0);
    assert_eq!(tried.outcome().next, None);
    let notches: Vec<i32> = tried
        .done()
        .iter()
        .filter_map(|done| done.split(' ').nth(1)?.parse().ok())
        .collect();
    assert!(notches.len() == 2 && notches[0] < 30, "{notches:?}");
    assert_eq!(notches.iter().sum::<i32>(), 30);
}

#[test]
fn a_long_text_stops_where_the_user_presses_a_key() {
    let tried = Tried::new("notepad", Vec::new());
    tried.machine.slow.store(true, Ordering::SeqCst);
    let long = "Hello. ".repeat(100);
    tried.write(&format!("/type \"{long}\"\n/done"));
    while tried.done().len() < 2 {
        std::thread::sleep(Duration::from_millis(1));
    }
    tried.hands(1, 1);
    std::thread::sleep(Duration::from_millis(100));
    tried.hands(5000, 1);
    let (told, _) = tried.outcome().next.expect("it is told");
    // The piece that was on its way is written whole, however long it takes.
    let written = tried.done().len();
    assert!(written < 8, "{written} pieces");
    let characters = format!("only its first {} characters were written", written * PIECE);
    assert!(told.contains(&characters), "{told}: {written} pieces");

    // What they say meanwhile leaves the rest for later.
    tried.doer.begin(Request::default());
    tried.write(&format!("/type \"{long}\"\n/done"));
    while tried.done().len() < written + 2 {
        std::thread::sleep(Duration::from_millis(1));
    }
    tried.doer.set_aside();
    tried.outcome();
    tried.doer.takes_up();
    tried.write("/continue");
    assert_eq!(tried.outcome().next, None);
    let all: String = tried.done()[written..].iter().map(|done| &done["write ".len()..]).collect();
    assert_eq!(all, long);
}

fn at(x: i32, y: i32, width: i32, height: i32) -> Area {
    Area { x, y, width, height }
}

#[test]
fn something_small_is_a_change_and_isn_t_waited_for() {
    let tried = Tried::new("mail", buttons());
    tried.shows((800, 600), &[]);
    let (told, nothing) = tried.takes("/type \"hello\"");
    assert!(told.contains("Nothing changed"), "{told}");
    for (name, small) in [
        ("a word typed", at(600, 403, 36, 11)),
        ("a box ticked", at(600, 403, 18, 18)),
        ("a switch moved", at(600, 403, 40, 20)),
    ] {
        let tried = Tried::new("mail", buttons());
        tried.shows((800, 600), &[(small, 0, false)]);
        let (told, took) = tried.takes("/type \"hello\"");
        assert!(!told.contains("Nothing changed"), "{name}: {told}");
        assert!(took + Duration::from_millis(200) < nothing, "{name}: {took:?}, {nothing:?} for nothing");
    }
    // A caret that blinks is none, and what always turns neither.
    for (name, small, turns) in [("a caret", at(700, 403, 2, 20), false), ("a wheel", at(700, 403, 24, 24), true)] {
        let tried = Tried::new("mail", buttons());
        tried.shows((800, 600), &[(small, 0, turns)]);
        let (told, _) = tried.takes("/type \"hello\"");
        assert!(told.contains("Nothing changed"), "{name}: {told}");
    }
}

#[test]
fn a_wait_ends_once_what_it_is_for_is_there() {
    let window = at(200, 200, 300, 300);
    let took = |blots: &[(Area, u64, bool)], message: &str| {
        let tried = Tried::new("mail", buttons());
        tried.shows((800, 600), blots);
        tried.takes(message).1
    };
    let click = "/click #1\n/wait 2000";
    let whole = Duration::from_millis(2000);
    let short = took(&[(window, 200, false)], click);
    assert!(short < Duration::from_millis(1500), "{short:?}");
    // Nothing comes, or it still turns, or what comes takes longer than that.
    assert!(took(&[], click) >= whole);
    assert!(took(&[(window, 200, false), (at(600, 500, 24, 24), 200, true)], click) >= whole);
    assert!(took(&[(window, 200, false)], "/click #1\n/wait 3000") >= Duration::from_millis(3000));
}

#[test]
fn a_page_that_says_it_loads_is_waited_for() {
    let tried = Tried::new("web", vec![element("text", "Loading your messages…", 300, 300)]);
    tried.shows((800, 600), &[(at(200, 200, 300, 300), 100, false)]);
    assert!(tried.takes("/key ctrl+t\n/wait 1500").1 >= Duration::from_millis(1500));
    // It is there while it still waits.
    let tried = Tried::new("web", vec![element("text", "Loading your messages…", 300, 300)]);
    tried.shows((800, 600), &[(at(200, 200, 300, 300), 100, false), (at(100, 200, 80, 300), 700, false)]);
    let machine = tried.machine.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(700));
        lock(&machine.elements)[0].name = "Inbox".into();
    });
    assert!(tried.takes("/key ctrl+t\n/wait 2900").1 < Duration::from_millis(2400));
    // Next to nothing is on it.
    let tried = Tried::new("web", buttons());
    tried.shows((800, 600), &[(at(0, 20, 800, 60), 100, false)]);
    assert!(tried.takes("/key ctrl+t\n/wait 1500").1 >= Duration::from_millis(1500));
}

#[test]
fn a_screen_looked_at_twice_is_looked_at_once() {
    let tried = Tried::new("mail", buttons());
    let listings = || tried.machine.listings.load(Ordering::SeqCst);
    let first = tried.sees();
    let before = listings();
    let second = tried.sees();
    assert_eq!((first.taken, listings()), (second.taken, before));
    assert!(second.picture.is_some());
    // It is the one that is given.
    tried.doer.given(&second);
    assert_eq!(tried.sees().news, News::None);
    // Something moved, or another window came: it is looked at again.
    let before = listings();
    *lock(&tried.machine.dot) = Some(Point { x: 400, y: 300 });
    assert!(tried.sees().picture.is_some() && listings() > before);
    let before = listings();
    tried.title("Another");
    let told = tried.sees().told();
    assert!(told.contains("Another") && listings() > before, "{told}");
}

#[test]
fn a_button_that_is_only_drawn_is_asked_about_beside_its_words() {
    let tried = Tried::new("shop", Vec::new());
    let words = |text: &str, x: i32, y: i32| Word { text: text.into(), area: at(x, y, 60, 14) };
    *lock(&tried.machine.written) = vec![words("Pay now", 300, 300), words("Back", 100, 300)];
    tried.sees();
    assert_eq!(
        tried.asks_about("/click 280,310\n/done"),
        Some(Question::Press("Pay now".into(), "shop".into()))
    );
    assert_eq!(tried.asks_about("/click 110,310\n/done"), None);
    assert_eq!(tried.asks_about("/click 300,400\n/done"), None);
    // What it warns of is read there too.
    *lock(&tried.machine.written) = vec![words("This can't be undone", 300, 200), words("OK", 300, 300)];
    tried.sees();
    assert!(matches!(tried.asks_about("/click 310,307\n/done"), Some(Question::Agree(..))));
}

#[test]
fn a_command_recalled_that_can_t_be_read_is_asked_about() {
    let tried = Tried::new("WindowsTerminal", Vec::new());
    tried.focus("text", "Terminal");
    // Nothing in it is known for a prompt.
    *lock(&tried.machine.text) = "something | rm -r notes".into();
    assert!(matches!(tried.asks_about("/key up enter"), Some(Question::Command(_))));
    *lock(&tried.machine.text) = "PS C:\\a> ls".into();
    assert_eq!(tried.asks_about("/key up enter\n/done"), None);
}

#[test]
fn enter_where_a_deletion_is_confirmed_is_asked_about() {
    let tried = Tried::new("chrome", vec![element("button", "Delete this repository", 0, 0)]);
    tried.focus("field", "To confirm, type its name");
    assert_eq!(
        tried.asks_about("/key enter"),
        Some(Question::Press("Delete this repository".into(), "chrome".into()))
    );
    tried.focus("field", "Description");
    assert_eq!(tried.asks_about("/key enter\n/done"), None);
}

#[test]
fn a_program_is_asked_about_however_its_path_is_written() {
    let tried = Tried::new("mail", Vec::new());
    for what in ["~/Downloads/a.command", "file:///C:/a/b.exe"] {
        assert_eq!(tried.asks_about(&format!("/open {what}")), Some(Question::Run(what.into())), "{what}");
    }
    for what in ["~/Documents/a.pdf", "example.com", "Notepad", "https://example.com/a.exe"] {
        assert_eq!(tried.asks_about(&format!("/open {what}\n/done")), None, "{what}");
    }
}

#[test]
fn their_own_words_are_written_where_they_can_be_and_nowhere_else() {
    let tried = Tried::new("mail", vec![element("field", "Message", 10, 10)]);
    let writes = |text: &str| {
        tried.doer.writes(text.into());
        let Happened::Wrote(wrote) = tried.until(|what| matches!(what, Happened::Wrote(_))) else { unreachable!() };
        (wrote, std::mem::take(&mut *lock(&tried.machine.done)))
    };
    tried.focus("field", "Message");
    assert_eq!(writes("Hello Lina."), (Wrote::Whole, vec!["write Hello Lina.".to_string()]));
    // There, a letter is a shortcut of the page.
    tried.focus("document", "Inbox");
    assert_eq!(writes("Hello Lina."), (Wrote::Nowhere, Vec::new()));
    // Unless the page says that it is written in.
    *lock(&tried.machine.selected) = Some(Selected { writes: true, ..Selected::default() });
    assert_eq!(writes("Hello Lina.").0, Wrote::Whole);
}

#[test]
fn only_what_the_user_had_selected_is_told_as_replaced() {
    let tried = Tried::new("mail", vec![element("field", "Message", 10, 10)]);
    tried.focus("field", "Message");
    let selects = |text: &str| {
        *lock(&tried.machine.selected) = Some(Selected { text: text.into(), before: String::new(), writes: true });
    };
    let replaced = |what: Option<Happened>| match what {
        Some(Happened::Replaced(replaced)) => Some((replaced.before, replaced.after)),
        _ => None,
    };
    let writes = |text: &str| {
        tried.write(&format!("/type \"{text}\"\n"));
        let last = tried.until(|what| matches!(what, Happened::Replaced(_) | Happened::Finished(_)));
        if matches!(last, Happened::Replaced(_)) {
            tried.outcome();
        }
        replaced(Some(last))
    };
    // The agent selected it itself.
    tried.sees();
    selects("A long text.");
    assert_eq!(writes("Short."), None);
    // The user did.
    tried.sees();
    assert_eq!(writes("Short."), Some(("A long text.".into(), "Short.".into())));
    // Once.
    assert_eq!(writes("Shorter."), None);
}

/// A computer whose window is still, for what is drawn to stay.
fn still(elements: Vec<Element>) -> Tried {
    let tried = Tried::new("mail", elements);
    tried.machine.still.store(true, Ordering::SeqCst);
    tried
}

#[test]
fn a_step_is_shown_and_the_next_comes_by_itself_once_it_is_done() {
    let tried = still(buttons());
    tried.write("/teach #1 \"Click \"Save\" first\" 1/3 \"Send it\"\n/teach #4 \"Then OK\" 2/3\n/teach \"Now press Ctrl+S\"\n/done");
    let (lesson, marks) = tried.shown();
    let expected = Lesson { text: "Click \"Save\" first".into(), far: Some((1, 3)), name: Some("Send it".into()) };
    assert_eq!((&lesson, marks.len(), place(&marks[0])), (&expected, 1, 50));
    assert_eq!(marks[0].text, lesson.text);
    // Pressed twice, and a little beside.
    tried.clicks(50, 25);
    tried.clicks(50, 25);
    let (lesson, marks) = tried.shown();
    assert_eq!((lesson.text.as_str(), lesson.far, lesson.name), ("Then OK", Some((2, 3)), None));
    assert_eq!((marks.len(), place(&marks[0])), (1, 650));
    // From the keyboard: they go on it, then press.
    tried.focus("button", "OK");
    tried.keys();
    std::thread::sleep(Duration::from_millis(120));
    tried.keys();
    // One that is nowhere is only said.
    let (lesson, marks) = tried.shown();
    assert_eq!((lesson.text.as_str(), marks.len()), ("Now press Ctrl+S", 0));
    tried.keys();
    assert_eq!(tried.outcome().next, None);
    // It did nothing itself.
    assert_eq!(tried.done(), Vec::<String>::new());
}

#[test]
fn who_presses_elsewhere_is_told_how_to_come_back() {
    let tried = still(buttons());
    tried.write("/teach #1 \"Click Save\"\n/teach #4 \"Then OK\"\n/done");
    tried.shown();
    // The keyboard and the wheel are elsewhere: it waits.
    tried.keys();
    tried.clicks(250, 10);
    let (told, _) = tried.outcome().next.expect("it is told");
    assert!(told.contains("/teach \"Click Save\" wasn't done: the user pressed \"Send\" instead: say how to come back, then /teach this step again."), "{told}");
    assert!(told.contains("Nor what came after it: /teach \"Then OK\", /done."), "{told}");

    tried.write("/teach #1 \"Click Save\"\n/done");
    tried.shown();
    tried.clicks(50, 400);
    let (told, _) = tried.outcome().next.expect("it is told");
    assert!(told.contains("the user pressed elsewhere"), "{told}");

    // They put the circle away: it still waits.
    tried.write("/teach #1 \"Click Save\"\n/done");
    let (_, marks) = tried.shown();
    tried.doer.remove(marks[0].id);
    assert_eq!(tried.until(|what| matches!(what, Happened::Marks(_))), Happened::Marks(Vec::new()));
    std::thread::sleep(Duration::from_millis(1000));
    tried.clicks(50, 10);
    assert_eq!(tried.outcome().next, None);

    // What was shown went away with its window.
    tried.write("/teach #1 \"Click Save\"\n/done");
    tried.shown();
    *lock(&tried.machine.front) = None;
    let (told, _) = tried.outcome().next.expect("it is told");
    assert!(told.contains("can't be seen any more"), "{told}");
}

#[test]
fn a_field_is_done_once_they_wrote_in_it() {
    let tried = still(buttons());
    let writes = || tried.write("/teach #3 \"Write her address\"\n/teach #1 \"Click Save\"\n/done");
    writes();
    tried.shown();
    tried.clicks(450, 10);
    let mut last = Instant::now();
    for _ in 0..4 {
        std::thread::sleep(Duration::from_millis(60));
        last = Instant::now();
        tried.keys();
    }
    assert_eq!(tried.shown().0.text, "Click Save");
    assert!(last.elapsed() >= Duration::from_millis(550), "{:?}", last.elapsed());
    // Still writing there says nothing of the next.
    tried.keys();
    tried.clicks(50, 10);
    assert_eq!(tried.outcome().next, None);

    // Their own words, said, are written there.
    writes();
    tried.shown();
    tried.focus("field", "To");
    tried.doer.writes("lina@example.com".into());
    assert_eq!(tried.until(|what| matches!(what, Happened::Wrote(_))), Happened::Wrote(Wrote::Whole));
    assert_eq!(tried.shown().0.text, "Click Save");
    assert_eq!(tried.done(), ["write lina@example.com"]);
}

#[test]
fn a_step_is_done_for_them_when_they_ask() {
    let tried = still(buttons());
    tried.write("/teach #4 \"Click OK\"\n/teach #2 \"Then send it\"\n/done");
    tried.shown();
    tried.doer.does_it();
    tried.shown();
    assert_eq!(tried.done(), ["press 650,10 x1"]);
    // It asks before what it always asks about.
    tried.doer.does_it();
    assert_eq!(tried.asked(), Question::Press("Send".into(), "mail".into()));
    tried.doer.answer(true);
    assert_eq!(tried.outcome().next, None);
    assert_eq!(tried.done(), ["press 650,10 x1", "press 250,10 x1"]);
    // What it would write there is the agent's to know.
    tried.write("/teach #3 \"Write her address\"\n/teach #1 \"Click Save\"\n/done");
    tried.shown();
    tried.doer.does_it();
    let (told, _) = tried.outcome().next.expect("it is told");
    assert!(told.contains("the user wants you to do this step for them"), "{told}");
    assert_eq!(tried.done().len(), 2);
}

#[test]
fn what_they_say_during_a_lesson_is_answered_and_the_step_is_still_shown() {
    let tried = still(buttons());
    tried.write("/teach #1 \"Click Save\"\n/teach #4 \"Then OK\"\n/done");
    tried.shown();
    tried.doer.set_aside();
    let (told, _) = tried.outcome().next.expect("it is told");
    assert!(told.contains("waiting for you: /teach \"Click Save\", /teach \"Then OK\", /done."), "{told}");
    tried.doer.takes_up();
    tried.doer.join(Request::default());
    tried.write("The one on the left.\n/continue");
    let (lesson, marks) = tried.shown();
    // The same, and not a second one.
    assert_eq!((lesson.text.as_str(), marks.len()), ("Click Save", 1));
    tried.clicks(50, 10);
    tried.shown();
    // Escape, twice.
    tried.machine.escaped.store(true, Ordering::SeqCst);
    tried.until(|what| *what == Happened::Stopped);
    assert_eq!(tried.until(|what| matches!(what, Happened::Marks(_))), Happened::Marks(Vec::new()));
}
