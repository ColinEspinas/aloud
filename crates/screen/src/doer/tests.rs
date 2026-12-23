use super::*;
use crate::{
    machine::{Display, Frame, Hands, Pixels},
    reading::Word,
    script::{Part, Splitter},
    view::tests::element,
};
use std::sync::mpsc::Receiver;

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
    hands: Mutex<Hands>,
    /// What is on the screen changes at each step.
    still: AtomicBool,
    /// Something small on it.
    dot: Mutex<Option<Point>>,
    escaped: AtomicBool,
}

impl Pretend {
    fn did(&self, what: String) -> Done {
        lock(&self.done).push(what);
        Ok(())
    }
}

fn lock<T>(what: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    what.lock().unwrap_or_else(|error| error.into_inner())
}

impl Machine for Pretend {
    fn displays(&self) -> Vec<Display> {
        vec![Display {
            area: Area {
                x: 0,
                y: 0,
                width: 800,
                height: 600,
            },
            scale: 1.,
        }]
    }
    fn pixels(&self, area: Area) -> Done<Pixels> {
        let shade = if self.still.load(Ordering::SeqCst) {
            0
        } else {
            lock(&self.done).len() as u8 * 40
        };
        let mut bytes = vec![shade; area.width as usize * area.height as usize * 4];
        if let Some(dot) = lock(&self.dot).filter(|dot| area.has(*dot)) {
            bytes[((dot.y - area.y) * area.width + dot.x - area.x) as usize * 4] = 200;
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
        lock(&self.front).clone().into_iter().collect()
    }
    fn elements(&self, _: isize, _: Area) -> Vec<Element> {
        lock(&self.elements).clone()
    }
    fn text(&self, _: isize) -> String {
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
    fn press(&self, at: Point, _: Button, times: u8, _: &[Modifier]) -> Done {
        self.did(format!("press {},{} x{times}", at.x, at.y))
    }
    fn hover(&self, at: Point) -> Done {
        self.did(format!("hover {},{}", at.x, at.y))
    }
    fn drag(&self, _: Point, _: Point) -> Done {
        self.did("drag".into())
    }
    fn scroll(&self, _: Point, right: i32, down: i32) -> Done {
        self.did(format!("scroll {right},{down}"))
    }
    fn write(&self, text: &str) -> Done {
        self.did(format!("write {text}"))
    }
    fn key(&self, chord: &Chord) -> Done {
        self.did(format!("key {:?}", chord.key))
    }
    fn handle(&self, _: isize, handling: Handling) -> Done {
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
        let machine = Arc::new(Pretend::default());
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
fn a_far_place_takes_a_little_longer_than_a_near_one() {
    let from = Point { x: 0, y: 0 };
    for pace in [Pace::Calm, Pace::Usual, Pace::Fast] {
        let glide = |x| pace.glide(from, Point { x, y: 0 });
        assert!(glide(40) < glide(400) && glide(400) < glide(1600));
        assert_eq!(glide(1600), glide(6000));
    }
    assert!(Pace::Usual.glide(from, Point { x: 9000, y: 0 }) <= Duration::from_millis(250));
}
