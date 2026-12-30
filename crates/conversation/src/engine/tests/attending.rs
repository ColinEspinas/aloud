//! When what is said is for it: its key, its name, a call.

use super::*;
use crate::{engine::noting::Happened, library::Library, settings::Listens};
use speech::calls::Call;

/// A conversation, and what its hearing is told.
fn heard_by(listens: Listens, prompted: impl FnMut(usize, &Value) -> Vec<Does> + 'static) -> (Tried, Receiver<Listen>) {
    let mut tried = Tried::new(prompted);
    tried.settles();
    let (listen, told) = channel();
    *tried.running.listen.lock().expect("whole") = Some(listen);
    tried.running.take(Input::Command(Command::Settings(Box::new(Settings { listens, ..settings() }))));
    tried.attends(0.);
    (tried, told)
}

/// The last it was told of: whether to be deaf, and what is for it.
#[derive(Default)]
struct Told {
    deaf: Option<bool>,
    called: Option<hearing::Called>,
    keys: Vec<Key>,
}

fn told(listen: &Receiver<Listen>, before: Told) -> Told {
    listen.try_iter().fold(Told { keys: Vec::new(), ..before }, |mut told, listen| {
        match listen {
            Listen::Muted(deaf) => told.deaf = Some(deaf),
            Listen::Called(called) => told.called = called,
            Listen::Key(key) => told.keys.push(key),
            _ => {}
        }
        told
    })
}

impl Tried {
    /// So many seconds from now.
    fn attends(&mut self, seconds: f32) {
        self.running.attends(Instant::now() + Duration::from_secs_f32(seconds));
    }

    fn is_told(&mut self, command: Command) {
        self.running.take(Input::Command(command));
        self.attends(0.);
    }

    fn is_in_a_call(&mut self, is: bool) {
        let call = is.then(|| Call { program: "zoom.exe".into(), process: Some(7) });
        self.running.take(Input::Noting(Happened::Call(call)));
        self.attends(0.);
    }

    /// Notes are taken from now on.
    fn takes_notes(&mut self) {
        self.running.noting.library = Library::of(self.folder.path());
        self.is_told(Command::TakeNotes);
        assert!(self.running.noting.takes());
    }

    fn hears(&mut self, text: &str) {
        self.running.take(Input::Heard(Heard::Started));
        let text = text.into();
        self.running.take(Input::Heard(Heard::Said { text, deciphered_in: Duration::ZERO }));
        self.settles();
        self.attends(0.);
    }
}

fn answers(_: usize, line: &Value) -> Vec<Does> {
    prompted(line, || whole(line))
}

#[test]
fn pressed_once_it_is_quiet_and_stops_then_listens_again() {
    // It works on what it was asked, and doesn't end.
    let (mut tried, listen) = heard_by(Listens::Always, |_, line| match line["method"].as_str() {
        Some("session/prompt") => vec![writes("I am looking.")],
        _ => Vec::new(),
    });
    tried.hears("Find it.");
    assert!(tried.running.talk.listens());
    tried.is_told(Command::Quiet);
    assert!(tried.running.next.muted && !tried.running.talk.listens());
    assert!(tried.asked(1).contains(&"session/cancel".to_string()));
    let is = told(&listen, Told::default());
    assert_eq!(is.deaf, Some(true));
    tried.is_told(Command::Quiet);
    assert!(!tried.running.next.muted);
    assert_eq!(told(&listen, is).deaf, Some(false));
}

#[test]
fn what_was_said_just_before_it_is_quiet_is_still_answered() {
    let (mut tried, _listen) = heard_by(Listens::Always, answers);
    tried.running.take(Input::Heard(Heard::Started));
    tried.is_told(Command::Quiet);
    // The hearing says it once it is told to be quiet.
    let text = "What time is it?".into();
    tried.running.take(Input::Heard(Heard::Said { text, deciphered_in: Duration::ZERO }));
    tried.settles();
    assert!(tried.given().1.ends_with("What time is it?"));
    assert_eq!(tried.lines(By::Agent), ["All right."]);
    assert!(tried.running.next.muted);
}

#[test]
fn held_the_key_is_heard_whatever_else_it_does() {
    for (listens, quiet) in [(Listens::Always, false), (Listens::Always, true), (Listens::Named, false), (Listens::Held, false)] {
        let (mut tried, listen) = heard_by(listens, answers);
        if quiet {
            tried.is_told(Command::Quiet);
        }
        let is = told(&listen, Told::default());
        assert_eq!(is.deaf, Some(quiet || listens == Listens::Held));
        assert_eq!(is.called.is_some(), listens == Listens::Named);
        for command in [Command::Pressing(true), Command::Held(true)] {
            tried.is_told(command);
        }
        assert!(tried.running.next.held && !tried.running.next.dozes);
        tried.is_told(Command::Held(false));
        assert!(!tried.running.next.held);
        assert_eq!(told(&listen, is).keys, [Key::Down, Key::Held, Key::LetGo]);
        tried.hears("What time is it?");
        assert!(tried.given().1.ends_with("What time is it?"), "{listens:?}");
        assert_eq!(tried.running.next.muted, quiet);
    }
}

#[test]
fn a_shortcut_with_the_key_is_not_held() {
    let (mut tried, listen) = heard_by(Listens::Held, answers);
    for command in [Command::Pressing(true), Command::Held(true), Command::Pressing(false)] {
        tried.is_told(command);
    }
    assert!(!tried.running.next.held && tried.running.next.dozes);
    assert_eq!(told(&listen, Told::default()).keys, [Key::Down, Key::Held, Key::Dropped]);
}

#[test]
fn when_only_the_key_has_it_listen_a_press_stops_it_and_mutes_nothing() {
    let (mut tried, _listen) = heard_by(Listens::Held, |_, line| match line["method"].as_str() {
        Some("session/prompt") => vec![writes("I am looking.")],
        _ => Vec::new(),
    });
    tried.hears("Find it.");
    assert!(tried.running.talk.listens());
    tried.is_told(Command::Quiet);
    assert!(!tried.running.talk.listens() && !tried.running.next.muted);
}

#[test]
fn by_its_name_it_dozes_until_it_is_called_each_time() {
    let (mut tried, listen) = heard_by(Listens::Named, answers);
    let is = told(&listen, Told::default());
    let called = is.called.clone().expect("it dozes");
    assert!(tried.running.next.dozes);
    assert_eq!(called("Allowed, what time is it?").as_deref(), Some("what time is it?"));
    assert_eq!(called("What time is it?"), None);
    assert_eq!(called("Stop."), None, "there is nothing to stop");
    // The hearing tells only of what follows the name: the agent knows of it.
    tried.hears("What time is it?");
    assert!(tried.given().1.ends_with("Aloud, What time is it?"));
    assert_eq!(tried.lines(By::User), ["What time is it?"]);
    assert!(tried.running.next.dozes, "what they say next may be for someone else");
    let is = told(&listen, is);
    assert!(is.called.is_some());
    // Its name alone has it wait for what they want.
    tried.hears("");
    let is = told(&listen, is);
    assert!(is.called.is_none() && !tried.running.next.dozes);
    tried.attends(7.);
    assert!(!tried.running.next.dozes);
    let due = tried.running.attends_at(Instant::now()).expect("it will doze");
    assert!(due > Instant::now() + Duration::from_secs(6));
    tried.attends(9.);
    assert!(tried.running.next.dozes && told(&listen, is).called.is_some());
}

#[test]
fn a_name_whose_end_isn_t_heard_wakes_it_and_the_agent_sees_it() {
    let (mut tried, listen) = heard_by(Listens::Named, answers);
    let called = told(&listen, Told::default()).called.expect("it dozes");
    assert_eq!(called("Allo, quelle heure est-il ?").as_deref(), Some("Allo, quelle heure est-il ?"));
    tried.hears("Allo, quelle heure est-il ?");
    assert!(tried.given().1.ends_with("Allo, quelle heure est-il ?") && !tried.given().1.contains("Aloud, Allo"));
    // Where notes are taken, it is a word like any other.
    tried.takes_notes();
    assert_eq!(called("Allo, quelle heure est-il ?"), None);
    assert!(called("Aloud, quelle heure est-il ?").is_some());
}

/// An agent that takes what is said of a `friend` for someone else's.
fn tells_apart() -> impl FnMut(usize, &Value) -> Vec<Does> + 'static {
    super::own::keeping(|told| {
        let said = told.rsplit('\n').next().unwrap_or_default();
        if said.contains("my friend") { "/aside".into() } else { "All right.".into() }
    })
}

#[test]
fn what_is_said_to_someone_else_leaves_nothing() {
    let (mut tried, _listen) = heard_by(Listens::Always, tells_apart());
    tried.hears("What time is it?");
    let before = tried.running.talk.view().lines;
    tried.hears("You see, my friend, it talks.");
    assert!(tried.given().1.ends_with("You see, my friend, it talks."), "the agent knows of it");
    assert_eq!(tried.running.talk.view().lines, before);
    assert!(!tried.running.talk.works() && tried.running.talk.view().written.is_none_or(|written| !written.going));
    tried.hears("And in Rome?");
    // Nor in what is kept: it was only written there until the agent told.
    tried.running.records();
    let kept = tried.running.own.kept();
    assert_eq!(kept.lines().count(), 4, "{kept}");
    assert!(kept.contains("And in Rome?") && !kept.contains("my friend"), "{kept}");
}

#[test]
fn what_is_written_to_it_or_said_with_its_key_is_for_nobody_else() {
    for key in [true, false] {
        let (mut tried, _listen) = heard_by(Listens::Always, tells_apart());
        if key {
            tried.is_told(Command::Pressing(true));
            tried.is_told(Command::Held(true));
            tried.is_told(Command::Held(false));
            tried.hears("Write to my friend.");
        } else {
            tried.says("Write to my friend.");
        }
        assert_eq!(tried.lines(By::User), ["Write to my friend."], "{key}");
        assert!(tried.given().1.contains("to nobody else: answer it."), "{key}: {}", tried.given().1);
        assert_eq!(tried.lines(By::Agent), ["All right."], "{key}");
    }
}

#[test]
fn what_it_does_is_stopped_without_its_name() {
    let (mut tried, listen) = heard_by(Listens::Named, |_, line| match line["method"].as_str() {
        Some("session/prompt") => vec![writes("I am looking.")],
        _ => Vec::new(),
    });
    tried.hears("Find it.");
    // It has been at it for a while.
    tried.attends(30.);
    let called = told(&listen, Told::default()).called.expect("it dozes");
    assert_eq!(called("Arrête.").as_deref(), Some("Arrête."));
    assert_eq!(called("Stop the server."), None);
}

#[test]
fn in_a_call_it_is_quiet_and_writes_and_comes_back() {
    let mut asked = Value::Null;
    let (mut tried, listen) = heard_by(Listens::Always, move |_, line| match line["method"].as_str() {
        Some("session/prompt") if asked.is_null() => {
            asked = line.clone();
            vec![writes("I am looking.")]
        }
        Some("session/prompt") => whole(line),
        Some("session/cancel") => vec![answer(&asked, json!({ "stopReason": "cancelled" }))],
        _ => Vec::new(),
    });
    tried.is_told(Command::Settings(Box::new(Settings { writes: false, ..Settings::default() })));
    tried.hears("Find it.");
    tried.is_in_a_call(true);
    tried.attends(0.);
    assert!(tried.running.next.muted);
    assert_eq!(told(&listen, Told::default()).deaf, Some(true));
    // What it does goes on, in writing: the others would hear it.
    assert!(tried.running.talk.listens() && !tried.running.talk.reads);
    // The key is for it, and the agent knows that it is read.
    tried.is_told(Command::Held(true));
    tried.is_told(Command::Held(false));
    tried.hears("And this one.");
    assert!(tried.given().1.contains("read, not heard"));
    tried.is_in_a_call(false);
    tried.attends(0.);
    assert!(!tried.running.next.muted && tried.running.talk.reads);
}

/// A conversation whose voice is only written down: what it is given to say.
fn spoken_by(prompted: impl FnMut(usize, &Value) -> Vec<Does> + 'static) -> (Tried, Receiver<Say>) {
    let (mut tried, _) = heard_by(Listens::Always, prompted);
    let (say, said) = channel();
    tried.running.local = Some(say);
    tried.is_told(Command::Settings(Box::new(Settings { writes: false, ..Settings::default() })));
    tried.hears("Good morning.");
    assert!(is_said(&said));
    (tried, said)
}

fn is_said(said: &Receiver<Say>) -> bool {
    said.try_iter().filter(|say| matches!(say, Say::Piece { .. })).count() > 0
}

/// An agent that has its answers spoken, or written, when it is asked to in
/// words of the user's own.
fn switches() -> impl FnMut(usize, &Value) -> Vec<Does> + 'static {
    super::own::keeping(|told| {
        let said = told.rsplit('\n').next().unwrap_or_default();
        match said {
            said if said.contains("hear you") => "Here I am.\n/setting answers spoken".into(),
            said if said.contains("hush") => "All right.\n/setting answers written".into(),
            _ => "It is noon.".into(),
        }
    })
}

#[test]
fn asked_for_aloud_during_a_call_its_answers_are_heard_until_it_ends() {
    type Way<'a> = (&'a str, &'a dyn Fn(&mut Tried));
    let settings = |writes| Command::Settings(Box::new(Settings { writes, ..Settings::default() }));
    let ways: [Way; 4] = [
        ("in words of their own", &|tried| tried.hears("I would like to hear you now.")),
        ("in so many words", &|tried| tried.hears("Answer out loud.")),
        ("with its button", &|tried| tried.is_told(Command::Writes(false))),
        ("in the settings", &|tried| {
            tried.is_told(settings(true));
            tried.is_told(settings(false));
        }),
    ];
    for (way, asks) in ways {
        let (mut tried, said) = spoken_by(switches());
        tried.is_in_a_call(true);
        tried.hears("What time is it?");
        assert!(!is_said(&said) && tried.given().1.contains("read, not heard"), "{way}: the others would hear it");
        asks(&mut tried);
        said.try_iter().for_each(drop);
        // Whatever else happens meanwhile.
        for again in 0..2 {
            tried.attends(1.);
            tried.is_told(settings(false));
            tried.hears("And now?");
            assert!(is_said(&said), "{way}, {again}");
            assert_eq!(tried.given().1.contains("read aloud to the user"), again == 0, "{way}: it is told once");
        }
        assert!(!tried.running.settings.writes && tried.running.next.aloud);
        // It was for that call: the next one has it write again.
        tried.is_in_a_call(false);
        tried.hears("And now?");
        assert!(is_said(&said), "{way}: nobody else is there any more");
        tried.is_in_a_call(true);
        tried.hears("And now?");
        assert!(!is_said(&said) && !tried.running.next.aloud, "{way}: this is another call");
    }
}

#[test]
fn asked_for_aloud_during_a_call_it_writes_again_when_they_say_so_or_take_it_back() {
    let (mut tried, said) = spoken_by(switches());
    tried.is_in_a_call(true);
    for asks in ["I would like to hear you now.", "Answer out loud."] {
        tried.hears(asks);
        assert!(tried.running.next.aloud, "{asks}");
        let id = tried.running.next.news.as_ref().expect("it is told").id;
        tried.is_told(Command::Undo(id));
        said.try_iter().for_each(drop);
        tried.hears("What time is it?");
        assert!(!is_said(&said) && !tried.running.next.aloud, "{asks}");
        assert!(!tried.running.settings.writes, "{asks}: once it is over, it answers as before");
    }
    tried.hears("I would like to hear you now.");
    tried.hears("Now hush, please.");
    said.try_iter().for_each(drop);
    tried.hears("What time is it?");
    assert!(!is_said(&said) && tried.running.settings.writes);
}

#[test]
fn asked_during_a_call_how_it_is_set_the_agent_knows_that_it_writes() {
    let (mut tried, _said) = spoken_by(super::own::keeping(|told| {
        let said = told.rsplit('\n').next().unwrap_or_default();
        if said.contains("set") { "Let me see.\n/setting".into() } else { "All right.".into() }
    }));
    let told = |tried: &mut Tried| {
        tried.hears("How are you set?");
        let told = tried.given().1;
        told.lines().find(|line| line.contains("answers")).unwrap_or(&told).to_string()
    };
    let alone = told(&mut tried);
    tried.is_in_a_call(true);
    let in_a_call = told(&mut tried);
    tried.is_told(Command::Writes(false));
    assert_ne!(alone, in_a_call);
    assert_eq!(told(&mut tried), alone);
}

#[test]
fn asked_for_aloud_while_notes_are_taken_its_answers_are_heard_until_they_end() {
    let (mut tried, said) = spoken_by(switches());
    tried.takes_notes();
    tried.hears("Answer out loud.");
    said.try_iter().for_each(drop);
    tried.hears("What time is it?");
    assert!(is_said(&said) && tried.running.next.aloud);
    // The call they are in from then on is no reason to be quiet again.
    tried.is_in_a_call(true);
    tried.hears("And now?");
    assert!(is_said(&said));
    tried.is_in_a_call(false);
    assert!(!tried.running.noting.takes() && !tried.running.next.aloud && tried.running.talk.reads);
}

/// An agent that does what it is asked of how it listens.
fn sets() -> impl FnMut(usize, &Value) -> Vec<Does> + 'static {
    super::own::keeping(|told| {
        let said = told.rsplit('\n').next().unwrap_or_default();
        let to = match said {
            said if said.contains("my key") => "key",
            said if said.contains("your name") => "name",
            said if said.contains("all the time") => "always",
            _ => return "Yes?".into(),
        };
        format!("All right.\n/setting listens {to}")
    })
}

#[test]
fn asked_to_wait_for_its_name_it_does_once_it_is_done_talking() {
    let (mut tried, listen) = heard_by(Listens::Always, sets());
    tried.hears("Only listen when I say your name.");
    assert_eq!(tried.running.settings.listens, Listens::Named);
    let is = told(&listen, Told::default());
    assert!(tried.running.next.dozes);
    let called = is.called.as_ref().expect("its name is waited for");
    assert_eq!((called("What a day."), called("Aloud, hello.").as_deref()), (None, Some("hello.")));
    // Its answer to the question whether it may is heard without its name.
    tried.hears("Listen to me all the time.");
    assert!(tried.running.talk.asks());
    tried.attends(15.);
    assert!(told(&listen, is).called.is_none() && !tried.running.next.dozes);
    tried.is_told(Command::Answer(Answer::Allow));
    tried.settles();
    assert_eq!(tried.running.settings.listens, Listens::Always);
    tried.attends(60.);
    assert!(!tried.running.next.dozes && told(&listen, Told::default()).called.is_none());
}

#[test]
fn asked_to_wait_for_its_key_it_has_one_and_nothing_else_is_heard() {
    let (mut tried, listen) = heard_by(Listens::Always, sets());
    let none = Settings { key: String::new(), ..settings() };
    tried.is_told(Command::Settings(Box::new(none)));
    tried.hears("Only listen while I hold my key.");
    assert_eq!(tried.running.settings.listens, Listens::Held);
    assert_eq!(tried.running.settings.key, Settings::default().key, "nothing would have it listen");
    assert_eq!(told(&listen, Told::default()).deaf, Some(true));
    assert!(tried.running.next.dozes && !tried.running.next.muted);
    // What was changed is taken back, the key too.
    let id = tried.running.next.news.as_ref().expect("news").id;
    tried.is_told(Command::Undo(id));
    assert_eq!((tried.running.settings.listens, tried.running.settings.key.as_str()), (Listens::Always, ""));
    assert_eq!(told(&listen, Told::default()).deaf, Some(false));
}

#[test]
fn while_notes_are_taken_in_a_room_it_answers_to_its_name_and_in_a_call_it_is_quiet() {
    let (mut tried, listen) = heard_by(Listens::Always, answers);
    tried.is_told(Command::Settings(Box::new(Settings { writes: false, ..Settings::default() })));
    tried.hears("What is on today?");
    assert!(tried.running.talk.reads && tried.given().1.contains("read aloud to the user"));
    // Around a table, or at a lecture: there is no call.
    tried.takes_notes();
    assert!(!tried.running.next.muted && tried.running.next.dozes && !tried.running.talk.reads);
    let is = told(&listen, Told::default());
    assert!(is.deaf != Some(true) && is.called.is_some());
    tried.running.show();
    assert!(tried.running.next.is_among_others());
    tried.hears("What does he mean?");
    assert!(tried.given().1.contains("read, not heard"));
    // A call that comes meanwhile has it quiet.
    tried.is_in_a_call(true);
    assert!(tried.running.next.muted);
    assert_eq!(told(&listen, is).deaf, Some(true));
    tried.is_in_a_call(false);
    assert!(!tried.running.noting.takes() && !tried.running.next.muted && tried.running.talk.reads);
}

#[test]
fn what_is_asked_with_the_key_is_not_for_the_notes() {
    let (mut tried, _listen) = heard_by(Listens::Always, answers);
    tried.takes_notes();
    assert!(!tried.running.noting.aside);
    // From the first word, before it is known to be held, to the last.
    tried.is_told(Command::Pressing(true));
    assert!(tried.running.noting.aside);
    tried.is_told(Command::Held(true));
    tried.is_told(Command::Held(false));
    assert!(tried.running.noting.aside, "the last word is still to come");
    assert!(tried.running.attends_at(Instant::now()).is_some());
    tried.attends(1.);
    assert!(!tried.running.noting.aside);
    // It was a press, or a shortcut of theirs.
    tried.is_told(Command::Pressing(true));
    tried.is_told(Command::Pressing(false));
    assert!(!tried.running.noting.aside);
}

#[test]
fn what_the_user_chose_during_a_call_stays_after_it() {
    let muted = |before: bool, during: &[bool]| {
        let (mut tried, _listen) = heard_by(Listens::Always, answers);
        tried.is_told(Command::Mute(before));
        tried.is_in_a_call(true);
        tried.attends(0.);
        assert!(tried.running.next.muted);
        for muted in during {
            tried.is_told(Command::Mute(*muted));
        }
        tried.is_in_a_call(false);
        tried.attends(0.);
        tried.running.next.muted
    };
    assert!(!muted(false, &[]));
    assert!(muted(true, &[]), "it was quiet already");
    assert!(!muted(false, &[false]));
    assert!(muted(false, &[false, true]));
}
