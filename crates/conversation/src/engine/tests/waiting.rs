//! What the user is to be told later: at its time, once it is written in a
//! window, and once an agent says that it has come.

use super::{aside::Form, *};
use crate::{
    under_way::{Stands, Then, What},
    waits::{self, Kept, Waited},
};
use std::time::SystemTime;

/// The first program is the conversation's, and does what `first` says; the
/// one that is asked about a window answers `whether`. There is one window,
/// called "Export".
fn with_window(first: &'static str, whether: &'static str) -> (Tried, Arc<Form>) {
    let mut tried = Tried::new(move |program, line| {
        prompted(line, || {
            let said = if program == 1 { first } else { whether };
            vec![writes(said), answer(line, json!({ "stopReason": "end_turn" }))]
        })
    });
    let form = Arc::new(Form::new("Export", &[("field", "Exporting"), ("button", "Cancel")]));
    let machine: Arc<dyn Machine> = form.clone();
    tried.running.machine = Some(machine.clone());
    let alone = machine.clone();
    tried.running.only = Box::new(move |_| Some(alone.clone()));
    // What does the steps of the first is there, for the agent to have some.
    let told = tried.running.told.clone();
    let happened = move |happened| drop(told.send(Input::Screen(happened)));
    tried.running.doer = Some(Doer::start(machine, happened).expect("it starts"));
    (tried, form)
}

fn names(tried: &Tried) -> Vec<(String, Stands)> {
    tried.running.next.under_way.iter().map(|one| (one.name.clone(), one.stands)).collect()
}

fn kept(tried: &Tried) -> Vec<Kept> {
    waits::read(&waits::file(tried.folder.path()))
}

#[test]
fn a_reminder_is_told_at_its_time_and_is_kept_until_then() {
    let (mut tried, _) = with_window("I'll remind you.\n/remind 1s \"Call Lina\"\n/done", "");
    tried.asks_for("Remind me to call Lina.");
    assert_eq!(names(&tried), [("Call Lina".to_string(), Stands::Goes)]);
    assert!(matches!(tried.running.next.under_way[0].what, What::Reminder { .. }));
    assert_eq!(kept(&tried).len(), 1);
    tried.lives(|running| running.next.news.is_some());
    let news = tried.running.next.news.clone().expect("told");
    assert_eq!((news.text.as_str(), news.then), ("Reminder: Call Lina", Then::Nothing));
    assert_eq!(tried.lines(By::Agent).last().map(String::as_str), Some("Reminder: Call Lina"));
    // Told, it is no longer kept, and leaves the list with the next request.
    assert!(kept(&tried).is_empty());
    assert_eq!(names(&tried), [("Call Lina".to_string(), Stands::Done)]);
}

#[test]
fn a_reminder_missed_while_it_was_closed_is_told_when_it_starts() {
    let (mut tried, _) = with_window("", "");
    let file = waits::file(tried.folder.path());
    let hour = |at: SystemTime| Kept { say: "Call Lina".into(), what: Waited::Clock(at), goes_on: false };
    let later = SystemTime::now() + Duration::from_secs(3600);
    waits::write(&file, &[hour(SystemTime::UNIX_EPOCH), hour(later)]).expect("written");
    tried.running.takes_up_waits();
    tried.lives(|running| running.next.news.is_some());
    let text = tried.running.next.news.clone().expect("told").text;
    assert!(text.starts_with("Reminder for 1970-01-01 ") && text.ends_with(": Call Lina"), "{text}");
    // The other goes on.
    assert_eq!((names(&tried).len(), kept(&tried)), (1, vec![hour(later)]));
}

#[test]
fn it_is_told_once_what_was_written_isn_t_any_more() {
    let (mut tried, form) =
        with_window("I'll tell you.\n/when \"Export\" lacks \"Exporting\" \"The export is over\"\n/done", "");
    tried.asks_for("Tell me when the export is over.");
    assert_eq!(names(&tried), [("When the export is over".to_string(), Stands::Goes)]);
    std::thread::sleep(Duration::from_millis(300));
    assert!(tried.running.next.news.is_none());
    form.parts.lock().expect("not poisoned")[0].name = "Finished".into();
    tried.lives(|running| running.next.news.is_some());
    let news = tried.running.next.news.clone().expect("told");
    assert_eq!((news.text.as_str(), news.then), ("The export is over", Then::ShowMe));
    // No agent was asked about it.
    assert_eq!(*tried.fake.programs.borrow(), 1);
}

#[test]
fn what_became_still_is_looked_at_by_an_agent_that_has_nothing_else() {
    let (mut tried, _) = with_window(
        "I'll tell you.\n/when \"Export\" still \"The export is over\"\n/done",
        "The export stopped: the disk is full.",
    );
    tried.asks_for("Tell me when the export is over.");
    tried.lives(|running| running.next.news.is_some());
    let news = tried.running.next.news.clone().expect("told");
    assert_eq!((news.text.as_str(), news.then), ("The export stopped: the disk is full.", Then::ShowMe));
    let (program, given) = tried.given();
    assert!(program == 2 && given.ends_with("<waits>The export is over</waits>") && given.contains("in front: \"Export\""), "{given}");
    let started = tried.last("session/new").expect("started").1;
    assert_eq!(started.pointer("/_meta/claudeCode/options/tools"), Some(&json!([])));
}

#[test]
fn it_goes_on_when_the_agent_says_that_it_hasn_t_come() {
    let (mut tried, _) = with_window("/when \"Export\" still \"It is over\"\n/done", "No.");
    tried.asks_for("Tell me when it is over.");
    let programs = tried.fake.programs.clone();
    tried.lives(|_| *programs.borrow() == 2);
    let end = Instant::now() + Duration::from_secs(2);
    tried.lives(|_| Instant::now() > end);
    assert_eq!((names(&tried).len(), names(&tried)[0].1), (1, Stands::Goes));
    assert!(tried.running.next.news.is_none());
}

#[test]
fn what_can_t_be_waited_for_is_told_to_the_agent_and_the_rest_ends_by_its_name() {
    let (mut tried, _) = with_window("", "");
    let does = |tried: &mut Tried, line: &str| {
        match screen::script::Splitter::default().push(&format!("{line}\n")).pop() {
            Some(Part::Do(Step::Own(step))) => tried.running.does_aside(step),
            other => panic!("{other:?}"),
        }
        tried.running.own.told.pop()
    };
    for (line, why) in [
        ("/when \"Import\" closes \"It is closed\"", "there is no such window"),
        ("/when \"Export\" has \"Exporting\" \"It is over\"", "written there already"),
        ("/when \"Export\" lacks \"100 %\" \"It is over\"", "isn't written there now"),
        ("/when program \"ffmpeg\" \"It is over\"", "can't be watched here"),
        ("/remind yesterday \"Call Lina\"", "isn't a time to come"),
    ] {
        let told = does(&mut tried, line).expect("it is told");
        assert!(told.contains(why), "{line}: {told}");
    }
    assert_eq!(does(&mut tried, "/remind 1h \"Call Lina\""), None);
    assert_eq!(does(&mut tried, "/end \"call Lina\""), None);
    assert!(kept(&tried).is_empty());
    for number in 0..waits::MOST {
        assert_eq!(does(&mut tried, &format!("/remind 1h \"{number}\"")), None);
    }
    assert!(does(&mut tried, "/remind 1h \"One more\"").is_some());
}

#[test]
fn the_agent_goes_on_once_what_it_waits_for_has_come() {
    let mut tried = Tried::new(|_, line| {
        prompted(line, || {
            let said = told(line);
            let says = if said.contains("Tell Lina") {
                "I'll tell her then.\n/when \"Export\" lacks \"Exporting\" then \"write to Lina\"\n/remind 1h then \"look again\"\n/done"
            } else {
                "It is over: I told her."
            };
            vec![writes(says), answer(line, json!({ "stopReason": "end_turn" }))]
        })
    });
    let form = Arc::new(Form::new("Export", &[("field", "Exporting"), ("button", "Cancel")]));
    let machine: Arc<dyn Machine> = form.clone();
    tried.running.machine = Some(machine.clone());
    let told = tried.running.told.clone();
    let happened = move |happened| drop(told.send(Input::Screen(happened)));
    tried.running.doer = Some(Doer::start(machine, happened).expect("it starts"));
    tried.asks_for("Tell Lina when the export is over.");
    assert_eq!(names(&tried).iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>(), ["Write to Lina", "Look again"]);
    let before = tried.running.request.clone();
    // They ask for something else meanwhile: it allows nothing here.
    tried.asks_for("What time is it?");
    assert_ne!(tried.running.request, before);

    form.parts.lock().expect("not poisoned")[0].name = "Finished".into();
    let count = tried.asked(1).len();
    let written = tried.fake.written.clone();
    tried.lives(move |running| written.borrow().len() > count && !running.talk.works());
    let (program, given) = tried.given();
    assert_eq!(program, 1);
    assert!(given.contains("Nobody said anything") && given.contains("\"write to Lina\"") && !given.contains("<user>"), "{given}");
    assert!(given.contains("\"Export\""), "it sees the screen: {given}");
    assert_eq!(tried.running.request, before, "what they had asked for then");
    assert_eq!(tried.lines(By::Agent).last().map(String::as_str), Some("It is over: I told her."));
    // They are told by the agent, and said nothing.
    assert!(tried.running.next.news.is_none());
    assert_eq!(tried.lines(By::User).len(), 2);
    assert_eq!(names(&tried).len(), 1);
}
