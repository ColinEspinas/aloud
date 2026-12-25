//! The conversation with a fake agent, that answers as Claude's adapter
//! does. Without sound, nor screen.

use super::*;
use crate::talk::By;
use agents::{Heard as Said_, Launch, Process};
use futures::channel::mpsc;
use screen::reading::Word;
use screen::machine::{Area, Button, Chord, Display, Done, Element, Frame, Hands, Handling, Machine, Modifier, Pixels, Point};
use serde_json::{Value, json};
use std::{cell::RefCell, io, rc::Rc, sync::atomic::AtomicUsize};

mod alive;
mod allowing;
mod attending;
mod aside;
mod guests;
mod lesson;
mod room;
mod voices;
mod waiting;

/// What the fake agent does with a line it is written.
enum Does {
    Says(Value),
    /// Its program ends.
    Ends,
}

/// What the program numbered does with a line, from 1.
type Answers = Box<dyn FnMut(usize, &Value) -> Vec<Does>>;

/// The fake agent, and all it was written, by the number of its program.
#[derive(Clone)]
struct Fake {
    answers: Rc<RefCell<Answers>>,
    written: Rc<RefCell<Vec<(usize, Value)>>>,
    programs: Rc<RefCell<usize>>,
}

struct Program {
    fake: Fake,
    number: usize,
    says: Option<mpsc::UnboundedSender<Said_>>,
}

impl Runner for Fake {
    fn start(&self, _: &Launch) -> io::Result<(Box<dyn Process>, mpsc::UnboundedReceiver<Said_>)> {
        *self.programs.borrow_mut() += 1;
        let (says, heard) = mpsc::unbounded();
        let program = Program {
            fake: self.clone(),
            number: *self.programs.borrow(),
            says: Some(says),
        };
        Ok((Box::new(program), heard))
    }
}

impl Process for Program {
    fn send(&mut self, line: &str) -> io::Result<()> {
        let line: Value = serde_json::from_str(line)?;
        self.fake.written.borrow_mut().push((self.number, line.clone()));
        let does = (self.fake.answers.borrow_mut())(self.number, &line);
        for does in does {
            let Some(says) = &self.says else { break };
            match does {
                Does::Says(line) => drop(says.unbounded_send(Said_::Line(line.to_string()))),
                Does::Ends => {
                    drop(says.unbounded_send(Said_::Ended(String::new())));
                    self.says = None;
                }
            }
        }
        Ok(())
    }

    fn end(&mut self) {
        self.says = None;
    }
}

fn answer(line: &Value, result: Value) -> Does {
    Does::Says(json!({ "jsonrpc": "2.0", "id": line["id"], "result": result }))
}

fn refuse(line: &Value, code: i64, why: &str) -> Does {
    Does::Says(json!({ "jsonrpc": "2.0", "id": line["id"], "error": { "code": code, "message": why } }))
}

fn update(session: &str, update: Value) -> Does {
    Does::Says(json!({ "jsonrpc": "2.0", "method": "session/update", "params": { "sessionId": session, "update": update } }))
}

fn writes(text: &str) -> Does {
    update("s1", json!({ "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": text } }))
}

/// What an agent that takes a conversation up answers to all but a message.
fn usual(line: &Value) -> Vec<Does> {
    match line["method"].as_str() {
        Some("initialize") => {
            let sessions = json!({ "close": {}, "fork": {}, "resume": {}, "systemPrompt": {} });
            vec![answer(line, json!({ "protocolVersion": 1, "agentCapabilities": { "sessionCapabilities": sessions } }))]
        }
        Some("session/new" | "session/resume") => {
            let commands = json!([{ "name": "compact", "description": "" }]);
            vec![
                answer(line, json!({ "sessionId": "s1" })),
                update("s1", json!({ "sessionUpdate": "available_commands_update", "availableCommands": commands })),
            ]
        }
        _ => Vec::new(),
    }
}

/// The end of an answer, whole.
fn whole(line: &Value) -> Vec<Does> {
    vec![writes("All right."), answer(line, json!({ "stopReason": "end_turn" }))]
}

/// A conversation under way with the fake agent.
struct Tried {
    running: Running,
    receiver: Receiver<Input>,
    fake: Fake,
    folder: tempfile::TempDir,
}

fn settings() -> Settings {
    Settings { writes: true, ..Settings::default() }
}

impl Tried {
    /// Started, the agent answering a message as `prompted` says, given the
    /// number of its program.
    fn new(prompted: impl FnMut(usize, &Value) -> Vec<Does> + 'static) -> Self {
        Self::with(prompted, |_| None)
    }

    /// The same, with what a folder holds before, and the conversation taken
    /// up in it.
    fn with(
        mut prompted: impl FnMut(usize, &Value) -> Vec<Does> + 'static,
        before: impl Fn(&Path) -> Option<String>,
    ) -> Self {
        let folder = tempfile::tempdir().expect("a folder");
        let resumes = before(folder.path());
        let places = Places { home: folder.path().into(), models: folder.path().into(), agents: folder.path().into(), resumes, ..Places::default() };
        let answers: Answers = Box::new(move |program, line| match line["method"].as_str() {
            Some("session/prompt") => prompted(program, line),
            _ => {
                let others = prompted(program, line);
                if others.is_empty() { usual(line) } else { others }
            }
        });
        let fake = Fake {
            answers: Rc::new(RefCell::new(answers)),
            written: Rc::default(),
            programs: Rc::default(),
        };
        let (told, receiver) = channel();
        let mut running = Running {
            runner: Box::new(fake.clone()),
            finds: |_| Some("agent".into()),
            ..Running::new(told, places, settings())
        };
        running.settle();
        running.start_agent();
        let mut tried = Self { running, receiver, fake, folder };
        tried.until(|running| running.next.agent != Agent::Starting);
        tried
    }

    /// Takes in what happens until it is so.
    fn until(&mut self, so: impl Fn(&Running) -> bool) {
        let end = Instant::now() + Duration::from_secs(10);
        while !so(&self.running) {
            let left = end.saturating_duration_since(Instant::now());
            match self.receiver.recv_timeout(left) {
                Ok(input) => self.running.take(input),
                Err(_) => panic!("it never was: {:?} {:?}", self.running.next.agent, self.running.talk.view()),
            }
        }
    }

    /// Takes in what is there, and what comes of it.
    fn settles(&mut self) {
        // Long enough for a computer that is busy: what the program says goes
        // through a thread.
        while let Ok(input) = self.receiver.recv_timeout(Duration::from_millis(400)) {
            self.running.take(input);
        }
    }

    fn says(&mut self, said: &str) {
        self.running.take(Input::Command(Command::Tell(said.into())));
        self.settles();
    }

    /// What the agent's program numbered was asked, by the name of it.
    fn asked(&self, program: usize) -> Vec<String> {
        let written = self.fake.written.borrow();
        let of = written.iter().filter(|(number, _)| *number == program);
        of.filter_map(|(_, line)| Some(line["method"].as_str()?.to_string())).collect()
    }

    /// What it was asked by the last `method`, and by which program.
    fn last(&self, method: &str) -> Option<(usize, Value)> {
        let written = self.fake.written.borrow();
        let mut of = written.iter().filter(|(_, line)| line["method"] == method);
        of.next_back().map(|(number, line)| (*number, line["params"].clone()))
    }

    /// The words of the last message the agent was given, and by which
    /// program.
    fn given(&self) -> (usize, String) {
        let (number, asked) = self.last("session/prompt").expect("a message");
        let parts = asked["prompt"].as_array().expect("its parts").iter();
        (number, parts.filter_map(|part| part["text"].as_str()).collect::<Vec<_>>().join("\n"))
    }

    fn lines(&self, by: By) -> Vec<String> {
        let lines = self.running.talk.view().lines;
        lines.into_iter().filter(|line| line.by == by).map(|line| line.text).collect()
    }
}

#[test]
fn a_conversation_left_for_the_night_is_made_shorter_as_it_is_taken_up() {
    let long = |_: usize, line: &Value| match line["method"].as_str() {
        Some("session/prompt") => {
            let mut says = vec![update("s1", json!({ "sessionUpdate": "usage_update", "used": 70_000, "size": 1_000_000 }))];
            says.extend(whole(line));
            says
        }
        _ => Vec::new(),
    };
    let mut before = Tried::new(long);
    before.says("Read my mail.");
    let file = kept::file(before.folder.path());
    let mut kept: Value = serde_json::from_slice(&std::fs::read(&file).expect("kept")).expect("JSON");
    // The first message was most of it: it is as if there had been others.
    kept["first"] = json!(30_000);
    let written = kept.to_string();
    let taken_up = |written: String| {
        let mut tried = Tried::with(long, move |folder| {
            std::fs::write(kept::file(folder), &written).expect("written");
            Some("s1".into())
        });
        tried.settles();
        tried.running.tidy();
        tried.asked(1)
    };
    assert_eq!(taken_up(written.clone()), ["initialize", "session/resume"]);
    kept["asked"]["secs_since_epoch"] = json!(kept["asked"]["secs_since_epoch"].as_u64().expect("a time") - 8 * 3600);
    assert_eq!(taken_up(kept.to_string()), ["initialize", "session/resume", "session/fork"]);
}

/// Whether `line` is a message, and how it is answered then.
fn prompted(line: &Value, answers: impl FnOnce() -> Vec<Does>) -> Vec<Does> {
    if line["method"] == "session/prompt" { answers() } else { Vec::new() }
}

fn told(line: &Value) -> String {
    line["params"]["prompt"].to_string()
}

#[test]
fn an_agent_that_stops_is_started_again_where_it_was() {
    // Its program ends, or it lost Claude's own.
    for ends in [true, false] {
        let mut tried = Tried::new(move |program, line| {
            prompted(line, || match (program, told(line).contains("time")) {
                (1, true) if ends => vec![writes("It is noon, and"), Does::Ends],
                (1, true) => vec![
                    writes("It is noon, and"),
                    refuse(line, -32603, "The Claude Agent process exited unexpectedly. Please start a new session."),
                ],
                _ => whole(line),
            })
        });
        tried.says("Hello.");
        tried.says("What time is it?");
        assert_eq!(tried.asked(2), ["initialize", "session/resume", "session/prompt"], "{ends}");
        assert_eq!(tried.last("session/resume").expect("asked").1["sessionId"], "s1");
        let (_, given) = tried.given();
        assert!(given.contains("\"It is noon, and\"") && given.ends_with("What time is it?"), "{given}");
        // The user sees an answer that goes on, and nothing else.
        assert_eq!(tried.lines(By::User), ["Hello.", "What time is it?"]);
        assert_eq!(tried.lines(By::Agent), ["All right.", "It is noon, and", "All right."]);
        assert_eq!(tried.lines(By::Notice), Vec::<String>::new());
        assert_eq!(tried.running.next.agent, Agent::Ready);
        assert!(!tried.running.talk.works());
    }
}

#[test]
fn an_agent_that_stops_again_is_for_the_user_to_start() {
    let mut tried = Tried::new(|program, line| {
        prompted(line, || {
            if program < 3 && told(line).contains("time") { vec![Does::Ends] } else { whole(line) }
        })
    });
    tried.says("Hello.");
    tried.says("What time is it?");
    assert_eq!(*tried.fake.programs.borrow(), 2);
    assert_eq!(tried.running.next.agent, Agent::Failed("Claude stopped.".into()));
    assert_eq!(tried.lines(By::Notice), ["Claude stopped."]);
    // They try again: what they asked is answered, in the same conversation.
    tried.running.take(Input::Command(Command::TryAgain));
    tried.settles();
    assert_eq!(tried.asked(3), ["initialize", "session/resume", "session/prompt"]);
    assert!(tried.given().1.ends_with("What time is it?"));
    assert_eq!(tried.lines(By::User), ["Hello.", "What time is it?"]);
    assert_eq!(tried.running.next.agent, Agent::Ready);
    // It answered: one more time is one more try.
    tried.says("And in Rome?");
    assert!(!tried.running.restarted);
}

#[test]
fn an_agent_that_can_t_start_isn_t_started_again() {
    let mut tried = Tried::new(|_, line| {
        if line["method"] == "session/new" { vec![Does::Ends] } else { Vec::new() }
    });
    tried.settles();
    assert_eq!(*tried.fake.programs.borrow(), 1);
    assert_eq!(tried.running.next.agent, Agent::Failed("Claude stopped.".into()));
}

#[test]
fn what_was_stopped_isn_t_asked_again() {
    let mut tried = Tried::new(|program, line| match line["method"].as_str() {
        Some("session/prompt") if program == 1 && told(line).contains("mail") => vec![writes("Reading.")],
        Some("session/prompt") => whole(line),
        // It stops for good.
        Some("session/cancel") => vec![Does::Ends],
        _ => Vec::new(),
    });
    tried.says("Hello.");
    tried.says("Read my mail.");
    tried.running.take(Input::Command(Command::Stop));
    tried.settles();
    assert_eq!(tried.asked(2), ["initialize", "session/resume"]);
    assert!(!tried.running.talk.works());
}

#[test]
fn the_conversation_goes_on_once_signed_in_again() {
    let mut tried = Tried::new(|program, line| {
        prompted(line, || {
            if program == 1 && told(line).contains("time") {
                vec![refuse(line, -32000, "Authentication required")]
            } else {
                whole(line)
            }
        })
    });
    tried.says("Hello.");
    tried.says("What time is it?");
    assert_eq!(tried.running.next.agent, Agent::SignedOut);
    tried.running.take(Input::SignedIn(true));
    tried.settles();
    assert_eq!(tried.asked(2), ["initialize", "session/resume"]);
    assert_eq!(tried.lines(By::User).len(), 2);
}

#[test]
fn the_conversation_outlives_a_change_of_folder_and_not_of_agent() {
    let mut tried = Tried::new(|_, line| prompted(line, || whole(line)));
    tried.says("Hello.");
    let folder = tried.folder.path().join("elsewhere");
    std::fs::create_dir(&folder).expect("a folder");
    let elsewhere = Settings { folder: Some(folder.clone()), ..settings() };
    tried.running.take(Input::Command(Command::Settings(Box::new(elsewhere.clone()))));
    tried.settles();
    let (program, asked) = tried.last("session/resume").expect("taken up");
    assert_eq!((program, &asked["sessionId"], &asked["cwd"]), (2, &json!("s1"), &json!(folder)));
    assert_eq!(tried.lines(By::User), ["Hello."]);
    // The same when it is no longer given the screen.
    let blind = Settings { acts: false, ..elsewhere };
    tried.running.take(Input::Command(Command::Settings(Box::new(blind.clone()))));
    tried.settles();
    assert_eq!(tried.asked(3), ["initialize", "session/resume"]);
    // Another agent knows nothing of it, and it is said.
    let codex = Settings { agent: "codex".into(), ..blind };
    tried.running.take(Input::Command(Command::Settings(Box::new(codex))));
    tried.settles();
    assert_eq!(tried.asked(4), ["initialize", "session/new"]);
    assert_eq!(tried.lines(By::User), Vec::<String>::new());
    assert_eq!(tried.lines(By::Notice), ["Codex starts a new conversation."]);
    // Asked for, a new one needs no telling.
    tried.says("Hello.");
    tried.running.take(Input::Command(Command::Anew));
    tried.settles();
    assert_eq!(tried.asked(5), ["initialize", "session/new"]);
    assert!(tried.running.talk.view().lines.is_empty());
}

#[test]
fn the_user_is_told_when_the_conversation_can_t_be_taken_up() {
    let mut tried = Tried::new(|_, line| match line["method"].as_str() {
        Some("session/prompt") => whole(line),
        Some("session/resume") => vec![refuse(line, -32002, "Resource not found")],
        _ => Vec::new(),
    });
    tried.says("Hello.");
    let moved = Settings { acts: false, ..settings() };
    tried.running.take(Input::Command(Command::Settings(Box::new(moved))));
    tried.settles();
    assert_eq!(tried.asked(2), ["initialize", "session/resume", "session/new"]);
    // It is told what was said: for the user, it goes on.
    assert_eq!(tried.lines(By::Notice), Vec::<String>::new());
    tried.says("And you?");
    let (_, given) = tried.given();
    assert!(given.contains("User: Hello.\nYou: All right.\n") && given.ends_with("And you?"), "{given}");
    // Nothing is known of what was said in one of another day.
    let tried = Tried::with(
        |_, line| match line["method"].as_str() {
            Some("session/resume") => vec![refuse(line, -32002, "Resource not found")],
            _ => prompted(line, || whole(line)),
        },
        |_| Some("s7".into()),
    );
    assert_eq!(tried.lines(By::Notice), ["Claude couldn't take up the conversation, and starts a new one."]);
}

mod own;

#[test]
fn a_sentence_the_microphone_went_in_is_over() {
    let mut tried = Tried::new(|_, line| prompted(line, || whole(line)));
    let (listen, listened) = channel();
    *lock_listen(&tried.running) = Some(listen);
    let gone = || Input::Devices(Happened { microphone: Some(Trouble::Missing), speakers: None });
    tried.running.take(gone());
    assert!(listened.try_recv().is_err());
    tried.running.take(Input::Heard(Heard::Started));
    tried.running.take(gone());
    let told: Vec<bool> = listened.try_iter().filter_map(|listen| match listen {
        Listen::Muted(muted) => Some(muted),
        _ => None,
    }).collect();
    // What is being said is let go of, and it is heard again once there is
    // another.
    assert_eq!(told, [true, false]);
}

fn lock_listen(running: &Running) -> MutexGuard<'_, Option<Sender<Listen>>> {
    running.listen.lock().expect("not poisoned")
}

/// A screen with a window that names nothing, which is read.
#[derive(Default)]
struct Still {
    /// How many times it was read, and what is on it.
    read: AtomicUsize,
    shows: AtomicUsize,
}

const SCREEN: Area = Area { x: 0, y: 0, width: 200, height: 100 };

impl Machine for Still {
    fn displays(&self) -> Vec<Display> {
        vec![Display { area: SCREEN, scale: 1. }]
    }
    fn pixels(&self, area: Area) -> Done<Pixels> {
        let (width, height) = (area.width as u32, area.height as u32);
        let shows = self.shows.load(Ordering::SeqCst) as u8;
        Ok(Pixels { width, height, bytes: vec![shows; (width * height * 4) as usize] })
    }
    fn pointer(&self) -> Point {
        Point { x: 5, y: 5 }
    }
    fn read(&self, _: &Pixels, _: Area, _: f32) -> Vec<Vec<Word>> {
        self.read.fetch_add(1, Ordering::SeqCst);
        let area = Area { x: 20, y: 20, width: 40, height: 12 };
        vec![vec![Word { text: "Teapot".into(), area }]]
    }
    fn frames(&self) -> Vec<Frame> {
        vec![Frame { id: 1, title: "Notes".into(), program: "notes".into(), area: SCREEN, minimised: false }]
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
    fn handle(&self, _: isize, _: Handling) -> Done {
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
        false
    }
}

#[test]
fn the_screen_is_looked_at_from_the_first_word_and_again_when_it_changed() {
    for changes in [false, true] {
        let mut tried = Tried::new(|_, line| prompted(line, || whole(line)));
        let machine = Arc::new(Still::default());
        let told = tried.running.told.clone();
        let happened = move |happened| drop(told.send(Input::Screen(happened)));
        tried.running.doer = Some(Doer::start(machine.clone(), happened).expect("it starts"));
        let heard = |tried: &mut Tried, heard| {
            tried.running.take(Input::Heard(heard));
            // The window that names nothing is waited for a little.
            tried.until(|running| running.looks == 0);
            tried.settles();
        };
        heard(&mut tried, Heard::Started);
        assert_eq!(machine.read.load(Ordering::SeqCst), 1);
        heard(&mut tried, Heard::Partly("What is there?".into()));
        assert_eq!(machine.read.load(Ordering::SeqCst), 1);
        // Nothing leaves before they are done, nor is shown to be done.
        assert_eq!(tried.last("session/prompt"), None);
        assert_eq!(tried.running.next.doing, None);
        machine.shows.store(changes.into(), Ordering::SeqCst);
        heard(&mut tried, Heard::Said { text: "What is there?".into(), deciphered_in: Duration::ZERO });
        assert_eq!(machine.read.load(Ordering::SeqCst), if changes { 2 } else { 1 });
        let (_, given) = tried.given();
        assert!(given.contains("What is there?") && given.contains("Teapot"), "{given}");
        // A noise first taken for words leaves nothing behind it.
        heard(&mut tried, Heard::Started);
        heard(&mut tried, Heard::Partly("Hum".into()));
        heard(&mut tried, Heard::Said { text: String::new(), deciphered_in: Duration::ZERO });
        assert_eq!((tried.running.looks, tried.asked(1).iter().filter(|asked| *asked == "session/prompt").count()), (0, 1));
    }
}

mod noting;
