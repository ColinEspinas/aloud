//! What the user does themselves, one step after the other.

use super::{aside::Form, *};
use crate::under_way::What;
use std::sync::Mutex;

const FORM: [(&str, &str); 4] =
    [("button", "Share"), ("button", "People"), ("button", "Send"), ("button", "Close")];

/// The agent answers each message with the next of these.
fn learns(answers: &[&str]) -> (Tried, Arc<Form>) {
    let answers = Mutex::new(answers.iter().map(|answer| answer.to_string()).collect::<VecDeque<_>>());
    let mut tried = Tried::new(move |_, line| {
        prompted(line, || {
            let said = answers.lock().expect("not poisoned").pop_front().expect("no more is asked of it");
            vec![writes(&said), answer(line, json!({ "stopReason": "end_turn" }))]
        })
    });
    let form = Arc::new(Form::new("Album", &FORM));
    let told = tried.running.told.clone();
    let happened = move |happened| drop(told.send(Input::Screen(happened)));
    tried.running.machine = Some(form.clone());
    tried.running.doer = Some(Doer::start(form.clone(), happened).expect("it starts"));
    tried.running.take(Input::Command(Command::Tell("Show me how to share it, I'll do it.".into())));
    (tried, form)
}

/// The user presses what is there, themselves.
fn clicks(form: &Form, name: &str) {
    let area = form.parts.lock().expect("not poisoned").iter().find(|part| part.name == name).expect("there").area;
    let mut clicked = form.clicked.lock().expect("not poisoned");
    *clicked = (clicked.0 + 1, area.middle());
}

fn shown(running: &Running) -> Option<UnderWay> {
    running.next.under_way.first().cloned()
}

fn is_at(step: &str) -> impl Fn(&Running) -> bool {
    move |running| shown(running).is_some_and(|one| one.now == step)
}

#[test]
fn a_lesson_goes_at_the_pace_of_who_learns() {
    let (mut tried, form) = learns(&[
        "/teach #1 \"Click Share\" 1/3 \"Share the album\"\n/teach #2 \"Then People\" 2/3\n",
        "Not that one: close it first.\n/teach #2 \"Then People\" 2/3\n/teach #3 \"And Send\" 3/3\n/done",
    ]);
    tried.lives(is_at("Click Share"));
    let first = shown(&tried.running).expect("shown");
    assert_eq!((&first.what, first.name.as_str(), first.far), (&What::Lesson, "Share the album", Some((1, 3))));
    // It listens, and is at nothing itself: the user is.
    assert_eq!((tried.running.talk.status(), tried.running.next.doing.clone()), (Status::Listening, None));
    assert!(tried.running.talk.works() && tried.running.next.marks.len() == 1);
    clicks(&form, "Share");
    tried.lives(is_at("Then People"));
    let second = shown(&tried.running).expect("shown");
    assert_eq!((second.id, second.name.as_str(), second.far), (first.id, "Share the album", Some((2, 3))));

    clicks(&form, "Close");
    tried.lives(|running| shown(running).is_some_and(|one| one.now.is_empty()));
    assert!(tried.running.talk.status() != Status::Listening);
    tried.lives(is_at("Then People"));
    let told = tried.given().1;
    assert!(told.contains("the user pressed \"Close\" instead"), "{told}");
    clicks(&form, "People");
    tried.lives(is_at("And Send"));
    clicks(&form, "Send");
    tried.lives(|running| running.next.under_way.is_empty() && running.next.marks.is_empty());
    assert!(!tried.running.talk.works());
    // Each is said once, in its turn.
    let said: Vec<String> = tried.lines(By::Agent).iter().map(|said| said.trim().to_string()).collect();
    assert_eq!(said, ["Click Share", "Then People", "Not that one: close it first.", "And Send"]);
}

#[test]
fn a_lesson_never_goes_back_when_the_agent_counts_again() {
    let (mut tried, form) = learns(&[
        "/teach #1 \"Click Share\" 1/2 \"Share the album\"\n/teach #2 \"Then People\" 2/2\n",
        "/teach #3 \"And Send\" 1/2 \"Send it\"\n/teach #4 \"And Close\" 2/2\n/done",
    ]);
    for (step, name, far) in
        [("Click Share", "Share", (1, 2)), ("Then People", "People", (2, 2)), ("And Send", "Send", (3, 4)), ("And Close", "Close", (4, 4))]
    {
        tried.lives(is_at(step));
        let one = shown(&tried.running).expect("shown");
        assert_eq!((one.name.as_str(), one.far), ("Share the album", Some(far)), "{step}");
        clicks(&form, name);
    }
    tried.lives(|running| running.next.under_way.is_empty());
}

#[test]
fn a_step_can_be_left_to_it_and_a_lesson_stopped() {
    let (mut tried, form) = learns(&["/teach #2 \"Click People\" 1/2\n/teach #1 \"Then Share\" 2/2\n/done"]);
    tried.lives(is_at("Click People"));
    let id = shown(&tried.running).expect("shown").id;
    // Of something else, nothing is done.
    tried.running.take(Input::Command(Command::DoIt(id + 1)));
    tried.running.take(Input::Command(Command::DoIt(id)));
    tried.lives(is_at("Then Share"));
    assert_eq!(*form.pressed.lock().expect("not poisoned"), ["People"]);
    tried.running.take(Input::Command(Command::End(id)));
    // What is drawn goes a moment after it.
    tried.lives(|running| running.next.under_way.is_empty() && !running.talk.works() && running.next.marks.is_empty());
    assert_eq!(form.pressed.lock().expect("not poisoned").len(), 1);
}
