//! An agent that gives no sign, that the computer slept over, or that goes on
//! by itself.

use super::{aside::Form, *};

/// The agent says something nobody asked for.
fn by_itself(tried: &mut Tried, says: Vec<Does>) {
    let run = tried.running.runs;
    for does in says {
        let Does::Says(line) = does else { continue };
        tried.running.take(Input::Agent(run, Said_::Line(line.to_string())));
    }
}

fn over(used: u64) -> Does {
    let of = json!({ "_claude/origin": { "kind": "task-notification" } });
    update("s1", json!({ "sessionUpdate": "usage_update", "used": used, "size": 1_000_000, "cost": { "amount": 0.1 }, "_meta": of }))
}

/// Nobody says anything for `long`.
fn passes(tried: &mut Tried, long: u64) {
    let end = Instant::now() + Duration::from_millis(long);
    tried.lives(move |_| Instant::now() > end);
}

/// Nobody says anything for long enough to be told something.
fn falls_silent(tried: &mut Tried) {
    tried.lives(|running| running.is_calm(Instant::now()));
}

fn asks_time(line: &Value) -> bool {
    line["method"] == "session/prompt" && told(line).contains("time")
}

#[test]
fn one_that_gives_no_sign_is_started_again_and_asked_again() {
    let mut tried = Tried::new(|program, line| {
        prompted(line, || if program < 3 && asks_time(line) { Vec::new() } else { whole(line) })
    });
    tried.says("Hello.");
    tried.says("What time is it?");
    // They wait, and say more: that is no sign of it.
    tried.running.goes_on_alive(Instant::now());
    assert_eq!(*tried.fake.programs.borrow(), 2);
    tried.settles();
    assert_eq!(tried.asked(2), ["initialize", "session/resume", "session/prompt"]);
    assert!(tried.given().1.ends_with("What time is it?"));
    let written = tried.running.talk.view().written.expect("written").text;
    assert_eq!(written.trim(), "Claude isn't answering. I'm asking it again.");
    // The second is let more time.
    tried.running.goes_on_alive(Instant::now());
    assert_eq!(*tried.fake.programs.borrow(), 2);
    std::thread::sleep(Duration::from_millis(400));
    tried.running.goes_on_alive(Instant::now());
    tried.settles();
    assert_eq!(*tried.fake.programs.borrow(), 3);
    let written = tried.running.talk.view().written.expect("written").text;
    assert!(written.contains("Your internet connection may be down") && written.ends_with("All right."), "{written}");
    assert_eq!(tried.lines(By::User), ["Hello.", "What time is it?"]);
    assert_eq!(tried.lines(By::Agent), ["All right.", "All right."]);
    assert!(!tried.running.talk.works() && tried.running.alive_waits().is_none());
    // It answered: the next time is the first again.
    assert_eq!(tried.running.alive.tries, 0);
}

#[test]
fn it_isn_t_taken_for_gone_while_the_user_speaks_or_is_away() {
    let mut tried = Tried::new(|_, line| prompted(line, || if asks_time(line) { Vec::new() } else { whole(line) }));
    tried.says("Hello.");
    tried.says("What time is it?");
    tried.running.take(Input::Heard(Heard::Started));
    tried.running.goes_on_alive(Instant::now());
    assert_eq!(*tried.fake.programs.borrow(), 1);
    tried.running.take(Input::Heard(Heard::Said { text: String::new(), deciphered_in: Duration::ZERO }));
    // The computer sleeps, wakes by itself, and sleeps again.
    tried.running.notices_sleep(Duration::from_secs(3600), Duration::from_secs(60));
    tried.running.goes_on_alive(Instant::now());
    assert_eq!(*tried.fake.programs.borrow(), 1);
}

#[test]
fn one_the_computer_slept_over_is_started_again_once_the_user_is_back() {
    let mut tried = Tried::new(|_, line| prompted(line, || whole(line)));
    let form = Arc::new(Form::new("Export", &[("field", "Exporting")]));
    tried.running.machine = Some(form.clone());
    tried.says("Hello.");
    // A moment longer than it waited is no sleep.
    tried.running.notices_sleep(Duration::from_secs(65), Duration::from_secs(60));
    assert!(!tried.running.is_left());
    tried.running.notices_sleep(Duration::from_secs(5 * 3600), Duration::from_secs(60));
    tried.running.goes_on_alive(Instant::now());
    assert_eq!((*tried.fake.programs.borrow(), tried.running.is_left()), (1, true));
    // Back, they begin to speak.
    tried.running.take(Input::Heard(Heard::Started));
    tried.running.goes_on_alive(Instant::now());
    assert_eq!((*tried.fake.programs.borrow(), tried.running.is_left()), (2, false));
    tried.running.take(Input::Heard(Heard::Said { text: "What time is it?".into(), deciphered_in: Duration::ZERO }));
    tried.settles();
    assert_eq!(tried.asked(2), ["initialize", "session/resume", "session/prompt"]);
    assert_eq!(tried.lines(By::Agent), ["All right.", "All right."]);
    // Nobody is told of it.
    assert_eq!(tried.lines(By::Notice), Vec::<String>::new());
}

#[test]
fn what_it_was_asked_before_a_sleep_is_asked_again() {
    let mut tried = Tried::new(|program, line| {
        prompted(line, || if program == 1 && asks_time(line) { Vec::new() } else { whole(line) })
    });
    let form = Arc::new(Form::new("Export", &[("field", "Exporting")]));
    tried.running.machine = Some(form.clone());
    tried.says("Hello.");
    tried.says("What time is it?");
    tried.running.notices_sleep(Duration::from_secs(3600), Duration::from_secs(60));
    tried.running.goes_on_alive(Instant::now());
    assert_eq!(*tried.fake.programs.borrow(), 1);
    *form.rests.lock().expect("not poisoned") = Point { x: 40, y: 12 };
    tried.running.goes_on_alive(Instant::now());
    tried.settles();
    assert_eq!(tried.asked(2), ["initialize", "session/resume", "session/prompt"]);
    assert_eq!(tried.lines(By::Agent), ["All right.", "All right."]);
}

#[test]
fn what_it_goes_on_with_by_itself_is_told_once_nobody_speaks() {
    let mut tried = Tried::new(|_, line| prompted(line, || whole(line)));
    tried.says("Build it.");
    falls_silent(&mut tried);
    // At once in a silence.
    by_itself(&mut tried, vec![writes("It is"), writes(" built.")]);
    assert!(tried.running.talk.listens());
    by_itself(&mut tried, vec![over(100)]);
    assert!(!tried.running.talk.works());
    assert_eq!(tried.lines(By::Agent), ["All right.", "It is built."]);
    // And not over what they say, which is of something else.
    tried.running.take(Input::Heard(Heard::Started));
    by_itself(&mut tried, vec![writes("The tests pass."), over(200)]);
    passes(&mut tried, 300);
    assert_eq!(tried.lines(By::Agent).len(), 2);
    tried.running.take(Input::Heard(Heard::Said { text: String::new(), deciphered_in: Duration::ZERO }));
    passes(&mut tried, 300);
    assert_eq!(tried.lines(By::Agent).len(), 2);
    tried.lives(|running| running.talk.view().lines.iter().any(|line| line.text == "The tests pass."));
    assert!(!tried.running.talk.works());
}

#[test]
fn what_they_ask_comes_before_what_it_said_by_itself() {
    let mut tried = Tried::new(|_, line| prompted(line, || whole(line)));
    tried.says("Build it.");
    tried.running.take(Input::Heard(Heard::Started));
    by_itself(&mut tried, vec![writes("It is built.\n/type \"done\"\n"), over(100)]);
    tried.running.take(Input::Heard(Heard::Said { text: "What time is it?".into(), deciphered_in: Duration::ZERO }));
    tried.settles();
    assert_eq!(tried.lines(By::Agent), ["All right.", "All right."]);
    tried.lives(|running| running.next.news.is_some());
    let news = tried.running.next.news.clone().expect("told").text;
    assert!(news.starts_with("It is built."), "{news}");
}

#[test]
fn what_they_say_while_it_goes_on_by_itself_is_answered_at_once() {
    let mut tried = Tried::new(|_, line| prompted(line, || whole(line)));
    tried.says("Build it.");
    falls_silent(&mut tried);
    // It uses a tool, that isn't stopped.
    let tool = json!({ "sessionUpdate": "tool_call", "toolCallId": "t", "title": "cat", "kind": "execute", "status": "pending" });
    by_itself(&mut tried, vec![update("s1", tool)]);
    tried.says("What time is it?");
    assert_eq!(tried.asked(1), ["initialize", "session/new", "session/prompt", "session/prompt"]);
    assert!(tried.given().1.contains("<user>What time is it?</user>"));
    assert_eq!(tried.lines(By::Agent), ["All right.", "All right."]);
    assert!(!tried.running.talk.works());
    // It only talks: it is cut off.
    falls_silent(&mut tried);
    by_itself(&mut tried, vec![writes("It is built, and")]);
    tried.says("And in Rome?");
    assert_eq!(tried.asked(1)[4..], ["session/cancel", "session/prompt"]);
    assert!(!tried.running.talk.works());
}

#[test]
fn a_program_that_ends_while_it_goes_on_by_itself_leaves_nothing_under_way() {
    let mut tried = Tried::new(|_, line| prompted(line, || whole(line)));
    tried.says("Build it.");
    falls_silent(&mut tried);
    by_itself(&mut tried, vec![writes("It is")]);
    let run = tried.running.runs;
    tried.running.take(Input::Agent(run, Said_::Ended(String::new())));
    tried.settles();
    assert_eq!(tried.running.next.agent, Agent::Ready);
    assert!(!tried.running.talk.works());
}

/// One that the agent sent, which is now `state`.
fn sent_is(state: &str) -> Does {
    update("s1", json!({ "sessionUpdate": "subagent_update", "sessionId": "a1", "title": "Write a story", "state": { "state": state } }))
}

fn sent_asks(id: u64) -> Does {
    let options = json!([{ "optionId": "y", "kind": "allow_once" }, { "optionId": "n", "kind": "reject_once" }]);
    let call = json!({ "toolCallId": format!("t{id}"), "title": "Write b.txt", "kind": "edit" });
    let params = json!({ "sessionId": "a1", "toolCall": call, "options": options });
    Does::Says(json!({ "jsonrpc": "2.0", "id": id, "method": "session/request_permission", "params": params }))
}

/// Has a story written by one that the agent sends, and goes on.
fn sends(line: &Value) -> Vec<Does> {
    match line["method"].as_str() {
        Some("session/prompt") if told(line).contains("story") => {
            let mut does = vec![sent_is("running")];
            does.extend(whole(line));
            does
        }
        Some("session/prompt") => whole(line),
        _ => Vec::new(),
    }
}

/// The answer that the request `id` was given.
fn answered(tried: &Tried, id: u64) -> Option<Value> {
    let written = tried.fake.written.borrow();
    written.iter().find(|(_, line)| line["id"] == id && line.get("method").is_none()).map(|(_, line)| line["result"]["outcome"].clone())
}

#[test]
fn what_one_it_sent_asks_is_asked_until_it_is_answered() {
    let mut tried = Tried::new(|_, line| sends(line));
    tried.says("Have a story written.");
    assert_eq!(tried.lines(By::Tool), ["Write a story"]);
    assert!(!tried.running.talk.works());
    by_itself(&mut tried, vec![sent_asks(70), sent_asks(71)]);
    tried.lives(|running| running.talk.asks());
    // They ask something else, and it is asked again after.
    tried.says("What time is it?");
    assert_eq!(tried.lines(By::Agent), ["All right.", "All right."]);
    assert_eq!(answered(&tried, 70), None);
    tried.lives(|running| running.talk.asks());
    tried.running.take(Input::Command(Command::Answer(Answer::Allow)));
    assert_eq!(answered(&tried, 70).expect("answered")["optionId"], "y");
    // It is done before the other is answered.
    by_itself(&mut tried, vec![sent_is("idle")]);
    passes(&mut tried, 1500);
    assert_eq!((tried.running.talk.asks(), answered(&tried, 71)), (false, None));
}

#[test]
fn a_stop_ends_what_it_left_and_shows_nothing_of_it() {
    let mut tried = Tried::new(|_, line| {
        prompted(line, || match told(line) {
            // It goes on talking.
            text if text.contains("story") => vec![sent_is("running"), writes("It is being written. Meanwhile")],
            text if text.contains("the user stopped you") => vec![writes("I ended it.")],
            _ => whole(line),
        })
    });
    let stops = |tried: &Tried| tried.fake.written.borrow().iter().filter(|(_, line)| told(line).contains("the user stopped you")).count();
    tried.says("Have a story written.");
    tried.running.take(Input::Command(Command::Stop));
    let cancelled = tried.fake.written.borrow().iter().rev().find(|(_, line)| line["method"] == "session/prompt").map(|(_, line)| line["id"].clone());
    by_itself(&mut tried, vec![answer(&json!({ "id": cancelled }), json!({ "stopReason": "cancelled" }))]);
    tried.lives(move |running| running.talk.works());
    assert_eq!(stops(&tried), 1);
    assert!(!tried.given().1.contains("<user>"));
    tried.settles();
    assert!(!tried.lines(By::Agent).iter().any(|line| line.contains("ended")));
    let status = tried.running.talk.status();
    assert!(!matches!(status, Status::Thinking | Status::Speaking | Status::Working), "{status:?}");
    // Stopped once more, it still ends it.
    tried.running.take(Input::Command(Command::Stop));
    assert_eq!(tried.asked(1).iter().filter(|name| *name == "session/cancel").count(), 1);
    // What they ask meanwhile is answered at once.
    tried.says("What time is it?");
    assert!(tried.asked(1).ends_with(&["session/cancel".into()]));
}

#[test]
fn a_stop_is_only_of_what_it_was_doing() {
    let mut tried = Tried::new(|_, line| match line["method"].as_str() {
        Some("session/prompt") if told(line).contains("mail") => vec![writes("Reading.")],
        _ => sends(line),
    });
    tried.says("Have a story written.");
    tried.says("Read my mail.");
    tried.running.take(Input::Command(Command::Stop));
    passes(&mut tried, 1500);
    assert!(!tried.given().1.contains("the user stopped you"), "the story goes on");
    let ids: Vec<Value> = tried.fake.written.borrow().iter().filter(|(_, line)| line["method"] == "session/prompt").map(|(_, line)| line["id"].clone()).collect();
    by_itself(&mut tried, vec![answer(&json!({ "id": ids[1] }), json!({ "stopReason": "cancelled" }))]);
    passes(&mut tried, 1500);
    assert!(!tried.running.talk.works());
    // With nothing else under way, it is the story they mean.
    tried.says("Stop.");
    tried.lives(|running| running.talk.works() || running.alive.ends);
    passes(&mut tried, 300);
    assert!(tried.given().1.contains("the user stopped you"));
}
