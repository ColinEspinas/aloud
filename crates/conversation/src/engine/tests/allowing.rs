//! What the user has to allow first: asked for when it is needed, and gone on
//! with.

use super::{aside::Form, *};
use crate::{
    acting::NEEDS,
    engine::allowing::{NOT_THE_WINDOWS, WINDOWS_FIRST, Waiting},
};
use screen::{access::Lets, machine::Trouble as Refused};
use std::sync::Mutex;

/// A form on a system that asks the user first.
struct Asks {
    form: Form,
    microphone: Mutex<Lets>,
    acting: Mutex<Lets>,
    screen: Mutex<Lets>,
    /// What the system asked, and what they answer it.
    asked: Mutex<Vec<Need>>,
    answers: Lets,
}

impl Asks {
    fn new(acting: Lets, screen: Lets) -> Self {
        Self {
            form: Form::new("Registration", &[("field", "Doctor"), ("button", "Next")]),
            microphone: Mutex::new(Lets::NotYet),
            acting: Mutex::new(acting),
            screen: Mutex::new(screen),
            asked: Mutex::default(),
            answers: Lets::Yes,
        }
    }

    fn of(&self, need: Need) -> &Mutex<Lets> {
        match need {
            Need::Microphone => &self.microphone,
            Need::Acting => &self.acting,
            Need::Screen => &self.screen,
        }
    }

    fn asked(&self) -> Vec<Need> {
        self.asked.lock().expect("not poisoned").clone()
    }

    fn acts(&self) -> Done {
        if self.lets(Need::Acting) == Lets::Yes { Ok(()) } else { Err(Refused("it isn't allowed".into())) }
    }
}

impl Machine for Asks {
    fn lets(&self, need: Need) -> Lets {
        *self.of(need).lock().expect("not poisoned")
    }
    fn has_asked(&self, need: Need) {
        self.asked.lock().expect("not poisoned").push(need);
        // The screen only counts from the next start.
        if need != Need::Screen {
            *self.of(need).lock().expect("not poisoned") = self.answers;
        }
    }
    fn displays(&self) -> Vec<Display> {
        self.form.displays()
    }
    fn pixels(&self, area: Area) -> Done<Pixels> {
        if self.lets(Need::Screen) != Lets::Yes {
            return Err(Refused("it isn't allowed".into()));
        }
        self.form.pixels(area)
    }
    fn pointer(&self) -> Point {
        self.form.pointer()
    }
    fn frames(&self) -> Vec<Frame> {
        self.form.frames()
    }
    fn elements(&self, id: isize, area: Area) -> Vec<Element> {
        self.acts().map(|()| self.form.elements(id, area)).unwrap_or_default()
    }
    fn text(&self, _: isize) -> String {
        self.acts().map(|()| "Registration of the patients for the visits of this spring".into()).unwrap_or_default()
    }
    fn element_at(&self, at: Point) -> Option<Element> {
        self.acts().ok().and_then(|()| self.form.element_at(at))
    }
    fn focused(&self) -> Option<Element> {
        self.acts().ok().and_then(|()| self.form.focused())
    }
    fn press(&self, at: Point, button: Button, times: u8, held: &[Modifier]) -> Done {
        self.acts()?;
        self.form.press(at, button, times, held)
    }
    fn hover(&self, _: Point) -> Done {
        self.acts()
    }
    fn drag(&self, _: Point, _: Point, _: &dyn Fn() -> bool) -> Done {
        self.acts()
    }
    fn scroll(&self, _: Point, _: i32, _: i32, _: &dyn Fn() -> bool) -> Done {
        self.acts()
    }
    fn write(&self, text: &str) -> Done {
        self.acts()?;
        self.form.write(text)
    }
    fn key(&self, chord: &Chord) -> Done {
        self.acts()?;
        self.form.key(chord)
    }
    fn handle(&self, _: isize, _: Handling) -> Done {
        self.acts()
    }
    fn open(&self, what: &str) -> Done<String> {
        Ok(what.into())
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

/// An agent that looks until it sees what there is, or its picture for a
/// photo.
fn looks(_: usize, line: &Value) -> Vec<Does> {
    prompted(line, || {
        let given = told(line);
        let sees = given.contains("#2 button") && !given.contains("in this photo");
        let said = if sees { "It is there.\n/done" } else { "/look\n" };
        vec![writes(said), answer(line, json!({ "stopReason": "end_turn" }))]
    })
}

impl Tried {
    fn on(machine: &Arc<Asks>, prompted: impl FnMut(usize, &Value) -> Vec<Does> + 'static, before: impl Fn(&Path) -> Option<String>) -> Self {
        let mut tried = Self::with(prompted, before);
        tried.running.machine = Some(machine.clone());
        let told = tried.running.told.clone();
        let happened = move |happened| drop(told.send(Input::Screen(happened)));
        tried.running.doer = Some(Doer::start(machine.clone(), happened).expect("it starts"));
        tried
    }

    fn needs(&self) -> Option<String> {
        let (ask, _) = self.running.talk.view().asked?;
        Some(ask.input[NEEDS].as_str()?.to_string())
    }

    /// Asked for something, until the application asks the user.
    fn is_asked(&mut self, said: &str) {
        self.running.take(Input::Command(Command::Tell(said.into())));
        self.until(|running| running.talk.asks());
    }

    fn is_answered(&mut self, answer: Answer) {
        self.running.take(Input::Command(Command::Answer(answer)));
        self.lives(|running| !running.talk.works());
    }

    fn waits(&self) -> bool {
        self.folder.path().join("waiting.json").exists()
    }

    fn listens(&mut self) {
        self.running.notices_ear(Instant::now());
        self.settles();
        self.running.notices_ear(Instant::now());
    }
}

#[test]
fn the_agent_is_told_that_it_is_one_question_away_and_the_step_goes_on() {
    let machine = Arc::new(Asks::new(Lets::NotYet, Lets::NotYet));
    let mut tried = Tried::on(&machine, looks, |_| None);
    tried.is_asked("What is this?");
    let given = tried.given().1;
    assert!(given.contains("write /look before anything else"), "{given}");
    assert!(!given.contains("can't be seen"), "{given}");
    assert_eq!(tried.needs().as_deref(), Some("windows"));
    assert_eq!(machine.asked(), []);
    tried.is_answered(Answer::Allow);
    assert_eq!(machine.asked(), [Need::Acting]);
    let given = tried.given().1;
    assert!(given.contains("#2 button \"Next\""), "{given}");
    assert_eq!(tried.lines(By::Agent).concat().trim(), "It is there.");
    assert!(!tried.waits());
}

#[test]
fn with_all_of_it_allowed_nothing_more_is_told_nor_asked() {
    let machine = Arc::new(Asks::new(Lets::Yes, Lets::Yes));
    let mut tried = Tried::on(&machine, looks, |_| None);
    tried.asks_for("What is this?");
    let given = tried.given().1;
    for words in ["yet", "asked", "doesn't let you", "no picture"] {
        let (_, screen) = given.rsplit_once("<screen>").expect("the screen");
        assert!(!screen.contains(words), "{words}: {screen}");
    }
    assert_eq!(machine.asked(), []);
}

#[test]
fn a_no_is_told_in_a_sentence_and_the_agent_goes_on_without() {
    let machine = Arc::new(Asks::new(Lets::NotYet, Lets::NotYet));
    let mut tried = Tried::on(
        &machine,
        |_, line| {
            prompted(line, || {
                let said = if told(line).contains("the user said no to that") { "Press Next, at the bottom.\n/done" } else { "/click #2\n" };
                vec![writes(said), answer(line, json!({ "stopReason": "end_turn" }))]
            })
        },
        |_| None,
    );
    tried.is_asked("Press Next.");
    tried.is_answered(Answer::Deny);
    let said = tried.lines(By::Agent).join(" ");
    assert_eq!(said.trim(), "All right. I'll tell you how to do it. Press Next, at the bottom.");
    assert_eq!(machine.asked(), []);
    assert_eq!(tried.running.may_use_windows(), Err(NOT_THE_WINDOWS));
    // It may be asked in another conversation.
    tried.running.take(Input::Command(Command::Anew));
    tried.settles();
    assert_eq!(tried.running.may_use_windows(), Err(WINDOWS_FIRST));
    tried.is_asked("Press Next.");
    assert_eq!(tried.needs().as_deref(), Some("windows"));
}

/// The user has just let the screen be seen, which waits for another start:
/// what the application left behind.
fn left_waiting() -> (String, Vec<u8>) {
    let machine = Arc::new(Asks::new(Lets::Yes, Lets::NotYet));
    let mut tried = Tried::on(&machine, looks, |_| None);
    tried.is_asked("What is in this photo?");
    assert_eq!(tried.needs().as_deref(), Some("screen"));
    assert!(!tried.waits());
    tried.running.take(Input::Command(Command::Answer(Answer::Allow)));
    // Before the system is asked: it may end the application at any time.
    assert!(tried.waits());
    tried.until(|running| running.next.doing.is_some());
    assert!(tried.waits());
    let kept = std::fs::read(tried.folder.path().join("waiting.json")).expect("kept");
    let past = std::fs::read_to_string(kept::file(tried.folder.path())).expect("kept");
    // What they say instead takes its place.
    tried.running.take(Input::Command(Command::Stop));
    tried.settles();
    assert!(!tried.waits());
    (past, kept)
}

fn started_again(screen: Lets, past: &str, kept: &[u8], after: Duration) -> (Option<Waiting>, bool) {
    let folder = tempfile::tempdir().expect("a folder");
    std::fs::write(kept::file(folder.path()), past).expect("written");
    std::fs::write(folder.path().join("waiting.json"), kept).expect("written");
    let machine = Asks::new(Lets::Yes, screen);
    let taken = Waiting::take(folder.path(), Some(&machine), SystemTime::now() + after);
    (taken, folder.path().join("waiting.json").exists())
}

#[test]
fn what_waited_for_the_application_to_start_again_is_gone_on_with() {
    let (past, kept) = left_waiting();
    let (waited, still) = started_again(Lets::Yes, &past, &kept, Duration::from_secs(40));
    let waited = waited.expect("it is gone on with");
    assert_eq!((waited.said.as_str(), waited.session.as_str()), ("What is in this photo?", "s1"));
    // Once only.
    assert!(!still);
    let machine = Arc::new(Asks::new(Lets::Yes, Lets::Yes));
    let done = |_: usize, line: &Value| {
        prompted(line, || vec![writes("A cat."), answer(line, json!({ "stopReason": "end_turn" }))])
    };
    let mut tried = Tried::on(&machine, done, move |folder| {
        std::fs::write(kept::file(folder), &past).expect("written");
        Some("s1".into())
    });
    tried.running.goes_on_with(waited, Instant::now());
    tried.lives(|running| !running.talk.works());
    assert_eq!(tried.asked(1), ["initialize", "session/resume", "session/prompt"]);
    let given = tried.given().1;
    assert!(given.contains("The user has just let you see their screen"), "{given}");
    assert!(given.contains("<screen>") && given.ends_with("<user>What is in this photo?</user>"), "{given}");
    assert_eq!(tried.lines(By::Agent), ["A cat."]);
}

#[test]
fn nothing_starts_by_surprise() {
    let (past, kept) = left_waiting();
    let day = Duration::from_secs(24 * 3600);
    for (screen, kept, after) in [
        (Lets::NotYet, &kept[..], Duration::ZERO),
        (Lets::No, &kept[..], Duration::ZERO),
        (Lets::Yes, &kept[..], day),
        (Lets::Yes, b"{}", Duration::ZERO),
        (Lets::Yes, b"", Duration::ZERO),
    ] {
        let (waited, still) = started_again(screen, &past, kept, after);
        assert_eq!((waited, still), (None, false), "{screen:?} {after:?}");
    }
}

#[test]
fn it_starts_without_the_microphone_and_is_written_to() {
    let machine = Arc::new(Asks { answers: Lets::No, ..Asks::new(Lets::NotYet, Lets::NotYet) });
    let mut tried = Tried::on(&machine, |_, line| prompted(line, || whole(line)), |_| None);
    tried.running.settings.writes = false;
    tried.running.asks_to_hear(Instant::now());
    assert_eq!(tried.needs().as_deref(), Some("microphone"));
    // Nothing is asked of the system before the user has said yes here.
    tried.listens();
    assert_eq!((tried.needs().is_some(), machine.asked()), (true, vec![]));
    tried.running.take(Input::Command(Command::Answer(Answer::Deny)));
    tried.listens();
    assert_eq!(machine.asked(), []);
    let news = tried.running.next.news.as_ref().map(|news| news.text.clone());
    assert_eq!(news.as_deref(), Some("You can write to me instead"));
    // Nothing is to be downloaded to hear nobody, and it answers in writing.
    assert_eq!(tried.running.missing(), []);
    assert!(tried.running.next.muted && tried.running.writes());
    assert!(tried.running.next.is_among_others());
    tried.says("Hello.");
    assert_eq!(tried.lines(By::Agent), ["All right."]);
    // It isn't asked at the next start, and pressing the microphone asks it.
    tried.running.asks_to_hear(Instant::now());
    assert_eq!(tried.needs(), None);
    tried.running.take(Input::Command(Command::Mute(false)));
    assert_eq!(machine.asked(), [Need::Microphone]);
    assert!(tried.running.next.muted);
    // They say no to the system too: they write still.
    tried.listens();
    assert!(tried.running.is_by_hand() && tried.running.next.muted);
}

#[test]
fn the_microphone_is_opened_once_it_is_allowed() {
    let machine = Arc::new(Asks::new(Lets::NotYet, Lets::NotYet));
    let mut tried = Tried::on(&machine, |_, line| prompted(line, || whole(line)), |_| None);
    tried.running.asks_to_hear(Instant::now());
    tried.running.take(Input::Command(Command::Answer(Answer::Allow)));
    assert_eq!(machine.asked(), [Need::Microphone]);
    let news = tried.running.next.news.as_ref().map(|news| news.text.clone());
    assert_eq!(news.as_deref(), Some("macOS asks you too"));
    tried.listens();
    assert!(!tried.running.is_by_hand() && !tried.running.next.muted);
    // What it takes to understand them is needed from now on.
    assert!(!tried.running.missing().is_empty());
    // Who wrote before is heard once it is allowed in the settings of the
    // system, when they press it.
    *machine.microphone.lock().expect("not poisoned") = Lets::No;
    tried.running.may_be_heard(false, Instant::now());
    *machine.microphone.lock().expect("not poisoned") = Lets::Yes;
    tried.listens();
    assert!(!tried.running.is_by_hand() && tried.running.next.muted);
    assert_eq!(machine.asked(), [Need::Microphone]);
}

#[test]
fn what_goes_on_beside_waits_for_the_windows_to_be_allowed() {
    let machine = Arc::new(Asks::new(Lets::NotYet, Lets::NotYet));
    let mut tried = Tried::on(
        &machine,
        |_, line| {
            prompted(line, || {
                let given = told(line);
                let said = if given.contains("Tell me when") {
                    "/when \"Registration\" has \"Sent\" say \"It is sent.\"\n"
                } else {
                    "I can't yet."
                };
                vec![writes(said), answer(line, json!({ "stopReason": "end_turn" }))]
            })
        },
        |_| None,
    );
    tried.asks_for("Tell me when it is sent.");
    let given = tried.given().1;
    assert!(given.contains("write /look, which asks them, then this again"), "{given}");
}
