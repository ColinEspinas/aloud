use super::*;
use agents::OptionKind;
use serde_json::json;

fn said(text: &str) -> Heard {
    Heard::Said {
        text: text.into(),
        deciphered_in: Duration::ZERO,
    }
}

fn text(text: &str) -> Event {
    Event::Said(Said::Text {
        message: "m".into(),
        text: text.into(),
    })
}

fn ended() -> Event {
    Event::Said(Said::Ended {
        failed: false,
        text: String::new(),
        cost_usd: None,
    })
}

fn asks() -> Event {
    Event::Asked(
        Question {
            id: json!(7),
            options: vec![
                ("yes".into(), OptionKind::AllowOnce),
                ("no".into(), OptionKind::RejectOnce),
            ],
        },
        Ask {
            tool: "Write `notes.md`".into(),
            input: json!({}),
            kind: "edit".into(),
            name: String::new(),
        },
    )
}

/// A conversation that is ready, with the clock it is told.
struct Told {
    talk: Talk,
    now: Instant,
}

impl Told {
    fn new() -> Self {
        let now = Instant::now();
        let mut talk = Talk::default();
        assert_eq!(talk.status(), Status::Starting);
        talk.heard(Heard::Ready, now);
        assert_eq!(talk.status(), Status::Listening);
        Self { talk, now }
    }

    fn heard(&mut self, heard: Heard) -> Vec<Act> {
        self.talk.heard(heard, self.now)
    }

    fn agent(&mut self, event: Event) -> Vec<Act> {
        self.talk.agent(event, self.now)
    }

    /// The user says `text`, and the agent begins its answer out loud.
    fn answered(&mut self, asked: &str, answer: &str) -> u64 {
        self.heard(Heard::Started);
        self.heard(said(asked));
        self.agent(text(answer));
        self.talk.sound(self.talk.turn, self.now);
        self.talk.turn
    }
}

fn prompts(acts: &[Act]) -> Vec<&str> {
    acts.iter()
        .filter_map(|act| match act {
            Act::Prompt(text) => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

fn says(acts: &[Act]) -> Vec<&str> {
    acts.iter()
        .filter_map(|act| match act {
            Act::Say { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

#[test]
fn a_question_is_answered_out_loud_as_it_is_written() {
    let mut told = Told::new();
    assert_eq!(told.heard(Heard::Started), [Act::Pause, Act::Warm]);
    assert_eq!(told.talk.status(), Status::Hearing);
    told.heard(Heard::Partly("What is".into()));
    assert_eq!(told.talk.view().lines[0].text, "What is");
    let acts = told.heard(said("What is broken?"));
    assert_eq!(prompts(&acts), ["What is broken?"]);
    assert_eq!(told.talk.status(), Status::Thinking);
    told.now += Duration::from_millis(600);
    // The voice gets ready for a sentence that is being written.
    assert_eq!(told.agent(text("Two tests")), [Act::Warm]);
    assert_eq!(says(&told.agent(text(" fail. Both are"))), ["Two tests fail."]);
    told.now += Duration::from_millis(200);
    told.talk.sound(told.talk.turn, told.now);
    assert_eq!(told.talk.status(), Status::Speaking);
    let acts = told.agent(ended());
    assert_eq!(says(&acts), ["Both are"]);
    assert!(matches!(acts.last(), Some(Act::SaidAll { .. })));
    told.talk.quiet();
    assert_eq!(told.talk.status(), Status::Listening);
    let view = told.talk.view();
    assert_eq!(view.timing.first_word, Some(Duration::from_millis(600)));
    assert_eq!(view.timing.first_sound, Some(Duration::from_millis(800)));
    let lines: Vec<_> = view.lines.iter().map(|l| (l.by, l.text.as_str())).collect();
    assert_eq!(
        lines,
        [
            (By::User, "What is broken?"),
            (By::Agent, "Two tests fail. Both are")
        ]
    );
}

#[test]
fn the_user_cuts_the_voice_and_what_they_say_comes_next() {
    let mut told = Told::new();
    let turn = told.answered("Tell me all.", "It is a long story. It");
    // The voice waits as soon as the user speaks, before it is known what,
    // and is over once there are words.
    assert_eq!(told.heard(Heard::Started)[0], Act::Pause);
    // It isn't cut by someone thinking.
    assert_eq!(told.heard(Heard::Partly("Euh...".into())), []);
    let acts = told.heard(Heard::Partly("Only".into()));
    assert_eq!(acts, [Act::Hush { turn: turn + 1 }]);
    let acts = told.heard(said("Only the end."));
    assert!(acts.contains(&Act::Cancel));
    assert_eq!(acts.last(), Some(&Act::Resume));
    assert!(prompts(&acts).is_empty());
    // The rest of the answer that was cut is let go of.
    assert!(told.agent(text("The end is near. Yes.")).is_empty());
    assert_eq!(told.agent(ended()), [Act::Prompt("Only the end.".into())]);
    assert_eq!(says(&told.agent(text("It works. Bye"))), ["It works."]);
}

#[test]
fn a_request_is_known_to_complete_another() {
    let mut told = Told::new();
    told.answered("Write to Nora.", "It's written. Shall I send it?");
    told.agent(ended());
    told.heard(Heard::Started);
    told.heard(said("Yes."));
    let asked = Follows {
        question: Some("Shall I send it?".into()),
        ..Follows::default()
    };
    assert_eq!(*told.talk.follows(), asked);
    // Cut in on.
    told.agent(text("Sending. Then"));
    told.heard(Heard::Started);
    told.heard(said("To Nora Lindqvist."));
    assert!(told.talk.follows().cut);
    told.agent(ended());
    told.agent(text("Sent."));
    told.agent(ended());
    told.heard(Heard::Started);
    told.heard(said("Open Notepad."));
    assert_eq!(*told.talk.follows(), Follows::default());
    // One that was stopped is over.
    told.heard(Heard::Started);
    told.heard(said("Stop."));
    told.heard(Heard::Started);
    told.heard(said("Open the settings."));
    assert_eq!(*told.talk.follows(), Follows::default());
}

#[test]
fn two_messages_while_the_agent_stops_are_given_together() {
    let mut told = Told::new();
    told.answered("Go.", "Going now. Then");
    told.heard(Heard::Started);
    assert!(told.heard(said("Wait, look at main.")).contains(&Act::Cancel));
    told.heard(Heard::Started);
    // Asked to stop once.
    assert!(!told.heard(said("And at the tests.")).contains(&Act::Cancel));
    assert_eq!(
        told.agent(ended()),
        [Act::Prompt("Wait, look at main.\nAnd at the tests.".into())]
    );
}

#[test]
fn a_cough_changes_nothing_of_what_the_agent_does() {
    let mut told = Told::new();
    told.heard(Heard::Started);
    told.heard(said("Fix it."));
    told.heard(Heard::Started);
    assert_eq!(told.heard(said("")), [Act::Resume]);
    assert_eq!(told.talk.status(), Status::Thinking);
    assert_eq!(told.talk.view().lines.len(), 1);
    // Nor of what the voice says: what comes meanwhile waits with the rest.
    told.agent(text("It is fixed. It"));
    told.talk.sound(told.talk.turn, told.now);
    told.heard(Heard::Started);
    assert_eq!(says(&told.agent(text(" was a typo. Now"))), ["It was a typo."]);
    assert_eq!(told.heard(said(" ")), [Act::Resume]);
    assert_eq!(told.talk.status(), Status::Speaking);
}

#[test]
fn an_answer_is_not_split_by_what_the_user_is_saying() {
    let mut told = Told::new();
    told.answered("Tell me all.", "It is");
    told.heard(Heard::Started);
    told.agent(text(" long."));
    let lines = told.talk.view().lines;
    let lines: Vec<_> = lines.iter().map(|l| (l.by, l.text.as_str(), l.going)).collect();
    assert_eq!(
        lines,
        [
            (By::User, "Tell me all.", false),
            (By::Agent, "It is long.", true),
            (By::User, "", true)
        ]
    );
}

#[test]
fn stop_stops_and_is_not_told_to_the_agent() {
    let mut told = Told::new();
    told.answered("Tell me all.", "It is a long story. It");
    told.heard(Heard::Started);
    let acts = told.heard(said("Stop."));
    assert!(acts.contains(&Act::Cancel));
    assert!(told.agent(ended()).is_empty());
    assert_eq!(told.talk.status(), Status::Listening);
}

#[test]
fn a_tool_is_allowed_out_loud_by_a_plain_yes_alone() {
    let mut told = Told::new();
    told.heard(Heard::Started);
    told.heard(said("Note it all."));
    let acts = told.agent(asks());
    assert_eq!(
        says(&acts),
        ["I need your permission: Write notes.md. Is that all right?"]
    );
    assert_eq!(told.talk.status(), Status::Asking);
    told.now += NOTICED;
    told.heard(Heard::Started);
    let acts = told.heard(said("Yes."));
    assert!(matches!(
        &acts[..],
        [Act::Hush { .. }, Act::Answer(_, Answer::Allow), Act::Resume]
    ));
    // Asked again: anything else is a new message, and allows nothing.
    told.agent(asks());
    told.now += NOTICED;
    told.heard(Heard::Started);
    let acts = told.heard(said("Yes but call it todo."));
    assert!(acts.contains(&Act::Cancel));
    assert!(!acts.iter().any(|act| matches!(act, Act::Answer(..))));
    assert_eq!(told.talk.view().asked, None);
    assert_eq!(
        told.agent(ended()),
        [Act::Prompt("Yes but call it todo.".into())]
    );
}

fn allows(acts: &[Act]) -> bool {
    acts.iter().any(|act| matches!(act, Act::Answer(..)))
}

#[test]
fn a_yes_said_before_the_question_was_heard_allows_nothing() {
    let mut told = Told::new();
    told.heard(Heard::Started);
    told.heard(said("Note it all."));
    // The user was already speaking when it came.
    told.heard(Heard::Started);
    told.agent(asks());
    told.now += NOTICED * 2;
    let acts = told.heard(said("Yes."));
    assert!(!allows(&acts));
    // It is asked again, and the next is an answer.
    assert_eq!(says(&acts).len(), 1);
    assert!(told.talk.view().asked.is_some());
    told.heard(Heard::Started);
    assert!(allows(&told.heard(said("Yes."))));
    // The same for one typed at the moment it came.
    told.agent(asks());
    assert!(!allows(&told.talk.told("yes".into(), told.now)));
    told.now += NOTICED;
    assert!(allows(&told.talk.told("yes".into(), told.now)));
}

/// The agent asks to run `line`.
fn runs(line: &str) -> Event {
    let Event::Asked(question, _) = asks() else { unreachable!() };
    let input = json!({ "command": line });
    Event::Asked(question, Ask { tool: line.into(), input, kind: "execute".into(), name: "Bash".into() })
}

#[test]
fn the_first_yes_counts_however_early_but_to_what_can_t_be_undone() {
    for (line, early) in [("mkdir notes", true), ("git push", true), ("rm -rf notes", false)] {
        for said_as in ["Yes.", "OK", "Oui,"] {
            let mut told = Told::new();
            told.answered("Do it all.", "I am on it.");
            // They were saying it already when the question came.
            told.heard(Heard::Started);
            told.agent(runs(line));
            told.now += Duration::from_millis(300);
            assert_eq!(allows(&told.heard(said(said_as))), early, "{line}: {said_as}");
            // Or said it at the very moment it came.
            told.agent(runs(line));
            told.heard(Heard::Started);
            assert_eq!(allows(&told.heard(said(said_as))), early, "{line}: {said_as}");
            // Once they could know of it, always.
            told.agent(runs(line));
            told.now += NOTICED;
            told.heard(Heard::Started);
            assert!(allows(&told.heard(said(said_as))), "{line}: {said_as}");
        }
    }
    // A no is one whenever it is said.
    let mut told = Told::new();
    told.answered("Do it all.", "I am on it.");
    told.heard(Heard::Started);
    told.agent(runs("rm -rf notes"));
    let acts = told.heard(said("No."));
    assert!(acts.iter().any(|act| matches!(act, Act::Answer(_, Answer::Deny))));
}

#[test]
fn a_yes_before_the_question_is_one_to_it_once() {
    let agreed = |told: &mut Told, line: &str| {
        let Event::Asked(question, ask) = runs(line) else { unreachable!() };
        told.talk.agreed_before(&question, &ask, told.now)
    };
    // To what the agent said it would do: only to what can be put right, and
    // not for long.
    let mut told = Told::new();
    told.answered("Do it all.", "I will make a folder for them.");
    told.heard(Heard::Started);
    told.heard(said("OK."));
    assert!(!agreed(&mut told, "git push") && !agreed(&mut told, "rm -rf notes"));
    assert!(agreed(&mut told, "mkdir notes") && !agreed(&mut told, "mkdir notes"));
    told.heard(Heard::Started);
    told.heard(said("OK."));
    told.now += EARLY * 2;
    assert!(!agreed(&mut told, "mkdir notes"));
    // To what it asked in its own words, whatever it takes to begin.
    let mut told = Told::new();
    told.answered("Do it all.", "Shall I push it?");
    told.agent(ended());
    told.talk.quiet();
    told.heard(Heard::Started);
    told.heard(said("Yes."));
    told.now += EARLY * 3;
    assert!(!agreed(&mut told, "rm -rf notes"));
    assert!(agreed(&mut told, "git push") && !agreed(&mut told, "git push"));
    // They said something else since.
    let mut told = Told::new();
    told.answered("Do it all.", "I will make a folder for them.");
    told.heard(Heard::Started);
    told.heard(said("OK."));
    told.heard(Heard::Started);
    told.heard(said("Call it todo."));
    assert!(!agreed(&mut told, "mkdir notes"));
    // Nor is it one before the agent said anything, nor once it is done.
    let mut told = Told::new();
    told.heard(Heard::Started);
    told.heard(said("Do it all."));
    told.heard(Heard::Started);
    told.heard(said("OK."));
    assert!(!agreed(&mut told, "mkdir notes"));
}

#[test]
fn an_ok_the_voice_said_before_isn_t_heard_in_the_user_s() {
    let mut told = Told::new();
    told.answered("Do it all.", "OK, I will do it. Let me see. ");
    told.agent(runs("mkdir notes"));
    // The voice is at the question, two sentences later.
    told.talk.reaches(2);
    told.now += NOTICED;
    told.heard(Heard::Started);
    assert!(allows(&told.heard(said("OK."))));
    // What it is saying may be.
    told.answered("Do it all.", "OK, I will do it. Let me see. ");
    told.agent(runs("mkdir notes"));
    told.talk.reaches(0);
    told.now += NOTICED;
    told.heard(Heard::Started);
    assert!(!allows(&told.heard(said("OK."))));
}

#[test]
fn what_the_voice_says_itself_allows_nothing() {
    let mut told = Told::new();
    told.answered("Note it all.", "Shall I do it? Yes, go ahead. ");
    told.agent(asks());
    told.talk.reaches(0);
    told.now += NOTICED;
    told.heard(Heard::Started);
    assert!(!allows(&told.heard(said("Yes, go ahead."))));
    // A no is always one.
    told.talk.sound(told.talk.turn, told.now);
    told.heard(Heard::Started);
    assert!(allows(&told.heard(said("No."))));
}

#[test]
fn no_end_of_a_question_answers_it() {
    for language in [Language::English, Language::French] {
        for (tool, input) in [
            ("Write `notes.md`", json!({})),
            ("rm -rf x", json!({ "command": "rm -rf x", "description": "Remove x" })),
            ("rm -rf x", json!({ "command": "rm -rf x" })),
            ("", json!({})),
        ] {
            let ask = Ask { tool: tool.into(), input, kind: String::new(), name: String::new() };
            let question = approval::plain(&asking(&ask, language));
            let words: Vec<&str> = question.split(' ').collect();
            for from in 0..words.len() {
                for to in from + 1..=words.len() {
                    let part = words[from..to].join(" ");
                    assert_eq!(approval::verdict(&part), None, "{part} of {question}");
                }
            }
            assert!(!words.contains(&"rm"), "{question}");
        }
    }
}

#[test]
fn a_command_is_asked_for_by_what_it_is_for() {
    let ask = Ask {
        tool: "rm -rf target".into(),
        input: json!({ "command": "rm -rf target", "description": "Remove the build." }),
        kind: "execute".into(),
        name: "Bash".into(),
    };
    assert_eq!(
        asking(&ask, Language::English),
        "I need your permission to run a command: Remove the build. Is that all right?"
    );
}

#[test]
fn a_yes_is_a_message_when_tools_are_not_allowed_out_loud() {
    let mut told = Told::new();
    told.talk.approves_aloud = false;
    told.heard(Heard::Started);
    told.heard(said("Note it all."));
    told.agent(asks());
    told.now += NOTICED;
    told.heard(Heard::Started);
    assert!(!allows(&told.heard(said("Yes."))));
}

#[test]
fn what_is_said_before_a_tool_is_not_waited_for() {
    let mut told = Told::new();
    told.heard(Heard::Started);
    told.heard(said("Check it."));
    told.agent(text("Let me look"));
    let acts = told.agent(Event::Said(Said::ToolCalled {
        id: "t".into(),
        name: "Read main.rs".into(),
        input: json!({}),
    }));
    assert_eq!(says(&acts), ["Let me look"]);
    told.agent(Event::Said(Said::ToolNamed {
        id: "t".into(),
        name: "Read lib.rs".into(),
    }));
    assert_eq!(told.talk.view().lines[2].text, "Read lib.rs");
    told.talk.quiet();
    assert_eq!(told.talk.status(), Status::Working);
    told.agent(Event::Said(Said::ToolAnswered {
        id: "t".into(),
        failed: true,
        text: String::new(),
    }));
    let line = told.talk.view().lines[2].clone();
    assert!(line.failed && !line.going);
}

#[test]
fn a_voice_that_fails_is_replaced_and_nothing_is_lost() {
    let mut told = Told::new();
    told.heard(Heard::Started);
    told.heard(said("Hello."));
    told.agent(text("Hello there. How are you? Fine"));
    let turn = told.talk.turn;
    let acts = told.talk.voice_failed(turn, &Failure::Unreachable, false);
    assert_eq!(acts[0], Act::FallBack(Failure::Unreachable));
    assert_eq!(says(&acts), ["Hello there.", "How are you?"]);
    // The turn that failed says no more.
    assert!(told.talk.voice_failed(turn, &Failure::Unreachable, false).is_empty());
    let notices = |talk: &Talk| talk.view().lines.iter().filter(|l| l.by == By::Notice).count();
    assert_eq!(notices(&told.talk), 1);
    // It fails the same way at the next answer: said once.
    told.agent(ended());
    told.answered("And now?", "Still here. Yes");
    let turn = told.talk.turn;
    told.talk.voice_failed(turn, &Failure::Unreachable, false);
    assert_eq!(notices(&told.talk), 1);
    // The other voice failing too is not tried again and again.
    let broken = Failure::Other("Broken.".into());
    assert!(told.talk.voice_failed(turn + 1, &broken, true).is_empty());
    assert_eq!(notices(&told.talk), 2);
}

#[test]
fn an_answer_only_written_is_not_said() {
    let mut told = Told::new();
    told.talk.reads = false;
    told.heard(Heard::Started);
    told.heard(said("Hello."));
    assert!(told.agent(text("Hello there. How are you?")).is_empty());
    assert!(told.agent(ended()).is_empty());
    assert_eq!(told.talk.status(), Status::Listening);
}

#[test]
fn an_agent_that_goes_away_says_so() {
    let mut told = Told::new();
    told.heard(Heard::Started);
    told.heard(said("Hello."));
    // Aloud: they may not be looking.
    let acts = told.talk.agent_gone("Claude stopped.".into());
    assert_eq!(says(&acts), ["Claude stopped."]);
    assert!(matches!(acts[..], [Act::Say { .. }, Act::SaidAll { .. }]));
    told.talk.quiet();
    assert_eq!(told.talk.status(), Status::Listening);
    assert!(told.talk.view().lines[1].failed);
    // What it says of itself with nothing asked is the window's to show.
    let failed = Event::Said(Said::Ended {
        failed: true,
        text: "Broken.".into(),
        cost_usd: None,
    });
    assert!(told.agent(failed).is_empty());
    assert_eq!(told.talk.view().lines.len(), 2);
}

/// The user says `words`, from the start to the end of them.
fn speaks(told: &mut Told, words: &str) -> Vec<Act> {
    told.heard(Heard::Started);
    told.heard(said(words))
}

fn tool(id: &str, name: &str) -> Event {
    Event::Said(Said::ToolCalled {
        id: id.into(),
        name: name.into(),
        input: json!({}),
    })
}

/// What the user is told when they speak during a compaction.
const EXCUSE: &str = "One moment, I'm tidying up my memory. I'll answer you right after.";

/// What the user asked is answered late, by an agent that has to compact
/// first: they are told so once they wait, and once only.
#[test]
fn the_user_is_told_why_they_wait() {
    let mut told = Told::new();
    speaks(&mut told, "What's on today?");
    assert!(told.agent(Event::Compacting(true)).is_empty());
    assert!(told.talk.late(told.now).is_empty());
    let due = told.talk.due().expect("a time");
    assert!(due - told.now < Duration::from_secs(2));
    assert_eq!(says(&told.talk.late(due)), [EXCUSE]);
    assert!(told.talk.late(due).is_empty());
    assert!(told.talk.due().is_some_and(|then| then > due), "its end is waited for");
    // "All right" is no other request.
    assert!(prompts(&speaks(&mut told, "Okay.")).is_empty());
    assert!(told.agent(Event::Compacting(false)).is_empty());
    assert_eq!(says(&told.agent(text("Two meetings. At ten"))), ["Two meetings."]);
    // One that ends at once, as when it can't be done, isn't told.
    told.agent(ended());
    speaks(&mut told, "And tomorrow?");
    told.agent(Event::Compacting(true));
    assert!(told.agent(Event::Compacting(false)).is_empty());
    assert_eq!(told.talk.due(), None);
    // While they speak, they wait for nothing.
    told.agent(ended());
    speaks(&mut told, "And tomorrow?");
    told.agent(Event::Compacting(true));
    told.heard(Heard::Started);
    assert!(told.talk.due().is_some_and(|due| due > told.now + Duration::from_secs(60)));
}

/// What happened: each message of the user's stopped the compaction, which
/// the next had to begin again, and none was ever answered. Then each was
/// answered, once the user was on to something else.
#[test]
fn what_is_said_while_the_agent_compacts_does_not_stop_it() {
    let mut told = Told::new();
    assert_eq!(prompts(&speaks(&mut told, "What's on today?")), ["What's on today?"]);
    assert!(told.agent(Event::Compacting(true)).is_empty());
    assert!(told.talk.view().compacting);
    assert_eq!(told.talk.status(), Status::Thinking);
    // They are told why it waits, once.
    let acts = speaks(&mut told, "Hello?");
    assert!(!acts.contains(&Act::Cancel) && prompts(&acts).is_empty());
    assert_eq!(says(&acts), [EXCUSE]);
    for words in ["Are you there?", "And the weather."] {
        let acts = speaks(&mut told, words);
        assert!(!acts.contains(&Act::Cancel) && prompts(&acts).is_empty());
        assert!(says(&acts).is_empty());
        // Said again by the agent, it is the same one.
        told.agent(Event::Compacting(true));
    }
    // What was asked first is old: what is left of its answer isn't said, and
    // the rest is answered, as one message.
    assert_eq!(told.agent(Event::Compacting(false)), [Act::Cancel]);
    assert!(!told.talk.view().compacting);
    assert!(told.agent(text("Two meetings. At ten")).is_empty());
    assert_eq!(
        told.agent(ended()),
        [Act::Prompt("Hello?\nAre you there?\nAnd the weather.".into())]
    );
    assert!(told.talk.follows().waited && !told.talk.follows().midway);
    assert_eq!(says(&told.agent(text("It's sunny. Bye"))), ["It's sunny."]);
    assert!(matches!(told.agent(ended()).last(), Some(Act::SaidAll { .. })));
    assert!(!told.talk.works());
}

/// It ends without a word of it, as the agent begins to answer what is old.
#[test]
fn an_answer_that_comes_too_late_is_not_begun() {
    let mut told = Told::new();
    speaks(&mut told, "What's on today?");
    told.agent(Event::Compacting(true));
    speaks(&mut told, "Never mind, the weather.");
    assert_eq!(told.agent(text("Two meetings. At ten")), [Act::Cancel]);
    // They add to it before the agent has stopped.
    told.heard(Heard::Started);
    assert!(told.agent(ended()).is_empty());
    let acts = told.heard(said("In Nantes."));
    assert_eq!(prompts(&acts), ["Never mind, the weather.\nIn Nantes."]);
    assert!(told.talk.follows().waited);
    // The next is a request as any other.
    told.agent(text("Rain."));
    told.agent(ended());
    speaks(&mut told, "Thank you for that, and tomorrow?");
    assert!(!told.talk.follows().waited);
}

/// A task that was begun isn't an answer: it goes on, and is told.
#[test]
fn a_task_goes_on_after_a_compaction() {
    let mut told = Told::new();
    speaks(&mut told, "Sort my notes.");
    told.agent(tool("t", "Read notes.md"));
    told.agent(Event::Compacting(true));
    let acts = speaks(&mut told, "By date.");
    assert!(!acts.contains(&Act::Cancel) && !acts.contains(&Act::Meanwhile));
    assert_eq!(told.agent(Event::Compacting(false)), [Act::Meanwhile]);
    assert_eq!(told.talk.steers(told.now), Some("By date.".into()));
    assert!(told.talk.listens());
}

#[test]
fn a_compaction_is_stopped_by_the_words_for_it() {
    for words in ["Stop.", "Arrête !"] {
        let mut told = Told::new();
        speaks(&mut told, "Go.");
        told.agent(Event::Compacting(true));
        speaks(&mut told, "Hello?");
        assert!(speaks(&mut told, words).contains(&Act::Cancel));
        assert!(!told.talk.view().compacting);
        // The end of it, told or not, changes nothing, nor does what was on
        // its way.
        told.agent(Event::Compacting(true));
        told.agent(Event::Compacting(false));
        assert!(!told.talk.view().compacting);
        assert!(told.agent(ended()).is_empty());
        assert_eq!(told.talk.status(), Status::Listening);
    }
    // What is said after it is given once the turn is over, and answered.
    let mut told = Told::new();
    speaks(&mut told, "Go.");
    told.agent(Event::Compacting(true));
    assert!(told.talk.stop().contains(&Act::Cancel));
    assert!(says(&speaks(&mut told, "Open Notepad.")).is_empty());
    assert_eq!(told.agent(ended()), [Act::Prompt("Open Notepad.".into())]);
}

#[test]
fn a_compaction_is_left_however_it_ends() {
    // With its turn, whose end is all that is told.
    let mut told = Told::new();
    speaks(&mut told, "Go.");
    told.agent(Event::Compacting(true));
    told.agent(ended());
    assert!(!told.talk.view().compacting);
    assert_eq!(told.talk.status(), Status::Listening);
    // The agent writes, or uses a tool: it is over.
    for event in [text("Here"), tool("t", "Read main.rs")] {
        speaks(&mut told, "Go.");
        told.agent(Event::Compacting(true));
        told.agent(event);
        assert!(!told.talk.view().compacting);
        // What is said then is told at once, as ever.
        assert!(!speaks(&mut told, "Wait.").contains(&Act::Hold));
        told.agent(ended());
        told.agent(ended());
    }
    // The agent is gone, in a turn or not.
    for asked in [true, false] {
        if asked {
            speaks(&mut told, "Go.");
        }
        told.agent(Event::Compacting(true));
        speaks(&mut told, "Hello?");
        let acts = told.talk.agent_gone("Claude stopped.".into());
        assert_eq!(says(&acts), ["Claude stopped."]);
        assert!(matches!(acts.last(), Some(Act::SaidAll { .. })));
        assert!(!told.talk.view().compacting && !told.talk.works());
        told.talk.quiet();
        assert_eq!(told.talk.status(), Status::Listening);
    }
}

#[test]
fn a_compaction_whose_end_is_never_told_is_not_waited_for_for_ever() {
    let mut told = Told::new();
    assert_eq!(told.talk.due(), None);
    told.agent(Event::Compacting(true));
    speaks(&mut told, "Hello?");
    assert!(told.talk.late(told.now).is_empty());
    let due = told.talk.due().expect("a time");
    assert_eq!(told.talk.late(due), [Act::Prompt("Hello?".into())]);
    assert_eq!(told.talk.due(), None);
}

/// Long after a turn, the agent compacts by itself.
#[test]
fn a_compaction_between_two_turns_is_waited_for_too() {
    let mut told = Told::new();
    told.agent(Event::Compacting(true));
    assert_eq!(told.talk.status(), Status::Thinking);
    assert!(told.agent(Event::Compacting(false)).is_empty());
    assert_eq!(told.talk.status(), Status::Listening);
    // With the microphone off, that it is comes first.
    told.talk.muted(true);
    told.agent(Event::Compacting(true));
    assert_eq!(told.talk.status(), Status::Muted);
    told.talk.muted(false);
    assert_eq!(says(&speaks(&mut told, "Hello?")), [EXCUSE]);
    assert_eq!(
        told.agent(Event::Compacting(false)),
        [Act::Prompt("Hello?".into())]
    );
    told.agent(text("Hi."));
    told.agent(ended());
    // It ends while the user is adding to what they said: they are let
    // finish, and nothing they said is stopped.
    told.agent(Event::Compacting(true));
    speaks(&mut told, "Open Notepad.");
    told.heard(Heard::Started);
    assert!(told.agent(Event::Compacting(false)).is_empty());
    let acts = told.heard(said("And write hello."));
    assert!(!acts.contains(&Act::Cancel));
    assert_eq!(prompts(&acts), ["Open Notepad.\nAnd write hello."]);
    told.agent(ended());
    // Or were only coughing.
    told.agent(Event::Compacting(true));
    speaks(&mut told, "Open Notepad.");
    told.heard(Heard::Started);
    told.agent(Event::Compacting(false));
    assert_eq!(prompts(&told.heard(said(""))), ["Open Notepad."]);
    told.agent(ended());
    // Asked to stop, it is.
    told.agent(Event::Compacting(true));
    speaks(&mut told, "Hello?");
    assert!(told.talk.stop().contains(&Act::Cancel));
    assert_eq!(told.talk.status(), Status::Listening);
    assert!(told.agent(Event::Compacting(false)).is_empty());
}

#[test]
fn the_excuse_is_in_the_user_s_language_and_not_said_when_nothing_is() {
    let mut told = Told::new();
    told.talk.language = Language::French;
    told.agent(Event::Compacting(true));
    assert_eq!(
        says(&speaks(&mut told, "Allô ?")),
        ["Un instant, je range ma mémoire. Je vous réponds juste après."]
    );
    // Another time, it is said again.
    told.agent(Event::Compacting(false));
    told.agent(ended());
    told.agent(Event::Compacting(true));
    assert_eq!(says(&speaks(&mut told, "Allô ?")).len(), 1);
    let mut told = Told::new();
    told.talk.reads = false;
    told.agent(Event::Compacting(true));
    let acts = speaks(&mut told, "Hello?");
    assert!(says(&acts).is_empty());
    assert!(told.talk.works() && told.talk.view().compacting);
}

/// What the agent writes to do without knowing what the user said since is
/// not done: it may be not to.
#[test]
fn what_is_kept_comes_before_the_steps_written_without_it() {
    let mut told = Told::new();
    speaks(&mut told, "Send it to Nora.");
    told.agent(Event::Compacting(true));
    assert!(speaks(&mut told, "No, to Marc.").contains(&Act::Hold));
    told.agent(text("Sending."));
    assert_eq!(prompts(&told.agent(ended())), ["No, to Marc."]);
    told.agent(ended());
    speaks(&mut told, "Thanks.");
    assert_eq!(*told.talk.follows(), Follows::default());
    // Between two rounds of steps, it is given with what came of the first.
    told.talk.at_steps(true);
    told.talk.at_steps(false);
    told.agent(Event::Compacting(true));
    speaks(&mut told, "Faster.");
    assert_eq!(told.agent(Event::Compacting(false)), [Act::Meanwhile]);
    told.talk.wrote();
    assert_eq!(told.talk.joins(told.now).as_deref(), Some("Faster."));
    assert!(told.talk.follows().cut);
    assert_eq!(told.talk.joins(told.now), None);
    assert!(told.talk.listens());
}

#[test]
fn no_tool_outlives_its_turn() {
    let going = |talk: &Talk| talk.view().lines.iter().filter(|line| line.going).count();
    let mut told = Told::new();
    speaks(&mut told, "Go.");
    told.agent(tool("a", "Read main.rs"));
    assert_eq!((going(&told.talk), told.talk.status()), (1, Status::Working));
    // The turn ends without a word of it.
    told.agent(ended());
    assert_eq!((going(&told.talk), told.talk.status()), (0, Status::Listening));
    speaks(&mut told, "Go on.");
    told.agent(tool("b", "Read lib.rs"));
    // Its last message is written: its steps are still to be done.
    told.talk.wrote();
    assert_eq!((going(&told.talk), told.talk.status()), (0, Status::Thinking));
    told.agent(tool("c", "Read lib.rs"));
    told.talk.agent_gone("Claude stopped.".into());
    assert_eq!(going(&told.talk), 0);
}

#[test]
fn what_the_agent_does_is_shown_once_the_voice_waits() {
    let mut told = Told::new();
    told.answered("Check it.", "Let me look. ");
    told.agent(tool("t", "Read main.rs"));
    assert_eq!(told.talk.status(), Status::Speaking);
    assert!(told.talk.sounds());
    told.talk.waits();
    assert_eq!(told.talk.status(), Status::Working);
    assert!(!told.talk.sounds());
    // The rest of the answer is said, and its end told, as ever.
    told.talk.sound(told.talk.turn, told.now);
    assert_eq!(told.talk.status(), Status::Speaking);
    told.talk.waits();
    assert!(matches!(told.agent(ended())[..], [Act::SaidAll { .. }]));
    // Then it is the voice that says when it is done.
    assert!(!told.talk.sounds());
}

#[test]
fn a_cancel_that_had_nothing_to_stop_gives_the_next_message() {
    let mut told = Told::new();
    told.answered("Go.", "Going now. Then");
    told.heard(Heard::Started);
    assert!(told.heard(said("Wait.")).contains(&Act::Cancel));
    // The engine says it is over by itself.
    assert_eq!(told.agent(ended()), [Act::Prompt("Wait.".into())]);
}

/// One whose answers are written.
fn writing() -> Told {
    let mut told = Told::new();
    told.talk.reads = false;
    told
}

impl Told {
    fn written(&self) -> String {
        self.talk.view().written.map(|written| written.text).unwrap_or_default()
    }

    /// The user says `text`, and it is known as they say it.
    fn says(&mut self, words: &str) -> Vec<Act> {
        let mut acts = self.heard(Heard::Started);
        acts.extend(self.heard(Heard::Partly(words.into())));
        acts.extend(self.heard(said(words)));
        acts
    }
}

#[test]
fn a_written_answer_is_shown_from_its_first_word() {
    let mut told = writing();
    let acts = told.says("Is anything late?");
    assert_eq!(prompts(&acts), ["Is anything late?"]);
    assert_eq!(told.talk.view().written, None);
    let acts = told.agent(text("Just"));
    assert!(says(&acts).is_empty());
    let written = told.talk.view().written.expect("written");
    assert_eq!((written.text.as_str(), written.going), ("Just", true));
    assert_eq!(told.talk.status(), Status::Speaking);
    told.agent(text(" one."));
    let acts = told.agent(ended());
    // Nothing waits for a voice that has nothing to say.
    assert!(acts.is_empty(), "{acts:?}");
    let ended = told.talk.view().written.expect("written");
    assert_eq!((ended.text.as_str(), ended.going), ("Just one.", false));
    assert_eq!(ended.answer, written.answer);
    assert_eq!(told.talk.status(), Status::Listening);
}

#[test]
fn what_is_said_next_takes_the_place_of_what_is_written() {
    let mut told = writing();
    told.says("Is anything late?");
    told.agent(text("Two of them, the first since "));
    let first = told.talk.view().written.expect("written").answer;
    // A noise leaves it there, words don't.
    told.heard(Heard::Started);
    assert!(!told.written().is_empty());
    told.heard(Heard::Partly("Which one".into()));
    assert_eq!(told.written(), "");
    let acts = told.heard(said("Which one is the oldest?"));
    assert!(acts.contains(&Act::Cancel), "{acts:?}");
    // What it still writes of the first isn't shown.
    told.agent(text("March."));
    assert_eq!(told.written(), "");
    let acts = told.agent(ended());
    assert_eq!(prompts(&acts), ["Which one is the oldest?"]);
    told.agent(text("The second."));
    let second = told.talk.view().written.expect("written");
    assert_eq!(second.text, "The second.");
    assert_ne!(second.answer, first);
    told.talk.stop();
    assert_eq!(told.written(), "");
}

#[test]
fn the_parts_of_an_answer_are_apart() {
    let mut told = writing();
    told.says("Fix the test.");
    told.agent(text("Let me look."));
    told.agent(Event::Said(Said::ToolCalled {
        id: "1".into(),
        name: "Read".into(),
        input: json!({}),
    }));
    assert_eq!(told.talk.status(), Status::Working);
    told.agent(text("\n"));
    told.agent(text("It is fixed."));
    assert_eq!(told.written(), "Let me look.\n\n\nIt is fixed.");
}

#[test]
fn what_the_voice_hasn_t_said_goes_on_in_writing() {
    let mut told = Told::new();
    told.answered("What is late?", "Two issues. The first is the oldest one. The second");
    told.talk.reaches(1);
    let turn = told.talk.turn;
    let acts = told.talk.writes(true);
    // The voice stops there, and nothing is asked of the agent.
    assert_eq!(acts, [Act::Hush { turn: turn + 1 }]);
    assert_eq!(told.written(), "The first is the oldest one. The second");
    let acts = told.agent(text(" came yesterday."));
    assert!(acts.is_empty(), "{acts:?}");
    assert_eq!(told.written(), "The first is the oldest one. The second came yesterday.");
    told.agent(ended());
    assert_eq!(told.talk.status(), Status::Listening);
}

#[test]
fn what_was_all_said_isn_t_written() {
    let mut told = Told::new();
    told.answered("What is late?", "Two issues.");
    told.agent(ended());
    told.talk.quiet();
    told.talk.writes(true);
    assert_eq!(told.talk.view().written, None);
}

#[test]
fn what_isn_t_written_yet_goes_on_aloud() {
    let mut told = writing();
    told.says("What is late?");
    told.agent(text("Two issues. The first is the"));
    assert_eq!(told.talk.writes(false), [Act::Warm]);
    // The sentence under way is written to its end.
    let acts = told.agent(text(" oldest one. The second came"));
    assert!(says(&acts).is_empty(), "{acts:?}");
    assert_eq!(told.written().trim_end(), "Two issues. The first is the oldest one.");
    let mut acts = told.agent(text(" yesterday."));
    acts.extend(told.agent(ended()));
    assert_eq!(says(&acts), ["The second came yesterday."]);
    let written = told.talk.view().written.expect("still there to be read");
    assert_eq!(written.text.trim_end(), "Two issues. The first is the oldest one.");
    assert!(!written.going);
    // The next one is only said.
    told.says("Thanks.");
    let acts = told.agent(text("You're welcome! "));
    assert_eq!(says(&acts), ["You're welcome!"]);
    assert_eq!(told.talk.view().written, None);
}

#[test]
fn another_way_of_answering_is_said_without_the_agent() {
    let mut told = Told::new();
    told.answered("What is late?", "Two issues. The first is the oldest one. The second");
    told.talk.reaches(1);
    // The voice stops as soon as there are words, and the agent goes on.
    told.heard(Heard::Started);
    told.heard(Heard::Partly("Answer in".into()));
    let acts = told.heard(said("Answer in writing."));
    assert!(acts.contains(&Act::Writes(true)), "{acts:?}");
    assert!(!acts.contains(&Act::Cancel) && prompts(&acts).is_empty(), "{acts:?}");
    assert_eq!(told.written(), "The first is the oldest one. The second");
    told.agent(text(" is new."));
    // And back.
    let acts = told.says("Speak to me again.");
    assert!(acts.contains(&Act::Writes(false)), "{acts:?}");
    assert!(!acts.contains(&Act::Cancel), "{acts:?}");
    assert!(told.written().ends_with("The second is new."));
    let acts = told.agent(text(" The third is not late. "));
    assert_eq!(says(&acts), ["The third is not late."]);
    // It speaks already: this is for the agent.
    let acts = told.says("Talk to me.");
    assert!(acts.contains(&Act::Cancel), "{acts:?}");
}

#[test]
fn the_rest_is_shown_when_there_is_some() {
    let mut told = writing();
    told.says("What is late?");
    told.agent(text("A long answer."));
    told.agent(ended());
    told.talk.offers(true);
    let acts = told.says("Go on.");
    assert!(prompts(&acts).is_empty(), "{acts:?}");
    assert_eq!(told.talk.view().written.expect("written").more, 1);
    // There is no more of it.
    assert_eq!(prompts(&told.says("Go on.")), ["Go on."]);
}

#[test]
fn a_question_is_answered_out_loud_when_nothing_is() {
    let mut told = writing();
    told.says("Write my notes.");
    told.agent(text("I'll write them."));
    let acts = told.agent(asks());
    assert!(says(&acts).is_empty());
    told.now += NOTICED;
    let acts = told.says("Yes.");
    assert!(allows(&acts), "{acts:?}");
    told.agent(text("Done."));
    assert!(told.written().ends_with("Done."));
}

#[test]
fn the_user_is_told_in_writing_that_it_compacts() {
    let mut told = writing();
    told.says("What is late?");
    told.agent(Event::Compacting(true));
    let acts = told.says("Only this week.");
    assert!(says(&acts).is_empty(), "{acts:?}");
    assert!(told.written().starts_with("One moment"), "{}", told.written());
    told.agent(Event::Compacting(false));
    told.agent(text("Two."));
    told.agent(ended());
    told.agent(text("One."));
    assert_eq!(told.written(), "One.");
}

/// Told of a task that runs a command.
fn at_work() -> Told {
    let mut told = Told::new();
    speaks(&mut told, "Tidy the folder.");
    told.agent(tool("1", "Move the files"));
    told
}

#[test]
fn a_word_of_approval_changes_nothing_of_what_the_agent_does() {
    let mut told = at_work();
    for word in ["Super, merci.", "OK.", "Go on."] {
        assert_eq!(speaks(&mut told, word), [Act::Resume], "{word}");
    }
    // Nor does it cut the voice, when it speaks meanwhile.
    told.agent(text("I'm moving them. It"));
    told.talk.sound(told.talk.turn, told.now);
    told.heard(Heard::Started);
    assert_eq!(told.heard(Heard::Partly("Very".into())), []);
    assert_eq!(told.heard(said("Very good.")), [Act::Resume]);
    let lines = told.talk.view().lines;
    assert!(lines.iter().any(|line| line.by == By::Agent && line.going));
    // Nobody is at work, nor speaks: it is an answer like any other.
    told.agent(ended());
    told.talk.quiet();
    assert_eq!(prompts(&speaks(&mut told, "Thanks.")), ["Thanks."]);
    // What it asks is answered.
    told.agent(tool("2", "Look"));
    told.agent(text("Shall I delete them?"));
    let acts = speaks(&mut told, "Yes.");
    assert!(acts.contains(&Act::Meanwhile), "{acts:?}");
}

#[test]
fn what_is_said_while_a_tool_runs_stops_nothing() {
    let mut told = at_work();
    let acts = speaks(&mut told, "How many are there?");
    assert!(acts.contains(&Act::Meanwhile) && !acts.contains(&Act::Cancel), "{acts:?}");
    assert_eq!(told.talk.steers(told.now).as_deref(), Some("How many are there?"));
    assert_eq!(told.talk.steers(told.now), None);
    // It answers, and goes on.
    assert_eq!(says(&told.agent(text("Twelve. I go on."))), ["Twelve."]);
    told.agent(ended());
    // It came after the end of its turn.
    speaks(&mut told, "Now sort them.");
    told.agent(tool("2", "Sort"));
    speaks(&mut told, "By date.");
    told.talk.steers(told.now);
    told.agent(ended());
    assert_eq!(prompts(&told.agent(Event::TooLate("By date.".into()))), ["By date."]);
    // Once it is all stopped, it isn't said again.
    told.agent(tool("3", "Sort"));
    speaks(&mut told, "By name.");
    told.talk.steers(told.now);
    assert!(speaks(&mut told, "Stop.").contains(&Act::Cancel));
    told.agent(ended());
    assert_eq!(told.agent(Event::TooLate("By name.".into())), []);
}

#[test]
fn an_agent_that_can_t_be_told_meanwhile_is_told_where_it_was() {
    let mut told = at_work();
    speaks(&mut told, "In the other folder.");
    let said = told.talk.steers(told.now).expect("what they said");
    assert_eq!(told.talk.cuts(said, told.now), [Act::Cancel]);
    assert_eq!(prompts(&told.agent(ended())), ["In the other folder."]);
    assert!(told.talk.follows().midway);
    // So is one that was only thinking of what comes next.
    speaks(&mut told, "And the pictures too.");
    told.agent(ended());
    assert!(told.talk.follows().midway);
    told.agent(ended());
    speaks(&mut told, "What time is it?");
    assert!(!told.talk.follows().midway);
}

#[test]
fn what_is_said_during_the_steps_comes_with_what_came_of_them() {
    let mut told = Told::new();
    speaks(&mut told, "Fill the form.");
    told.talk.at_steps(true);
    told.talk.wrote();
    let acts = speaks(&mut told, "My name is Zoé.");
    assert!(acts.contains(&Act::Meanwhile) && !acts.contains(&Act::Cancel), "{acts:?}");
    // They add to it: it waits for them.
    told.heard(Heard::Started);
    assert!(told.talk.hears());
    assert_eq!(told.talk.joins(told.now), None);
    told.heard(said("With an accent."));
    let given = told.talk.joins(told.now);
    assert_eq!(given.as_deref(), Some("My name is Zoé.\nWith an accent."));
    assert!(told.talk.listens() && told.talk.follows().cut);
}

#[test]
fn a_voice_that_fails_midway_goes_on_with_the_other() {
    let mut told = Told::new();
    let turn = told.answered("Tell me all.", "One is here. Two is there. Three is far. Four");
    told.talk.reaches(1);
    let acts = told.talk.voice_failed(turn, &Failure::Unreachable, false);
    assert_eq!(acts[..2], [Act::FallBack(Failure::Unreachable), Act::Hush { turn: turn + 1 }]);
    assert_eq!(says(&acts), ["Two is there.", "Three is far."]);
    // The rest comes after it, in the same turn.
    let acts = told.agent(ended());
    assert_eq!(acts, [Act::Say { turn: turn + 1, text: "Four".into() }, Act::SaidAll { turn: turn + 1 }]);
    // One that was given it all is told so.
    let mut told = Told::new();
    let turn = told.answered("Tell me all.", "One is here. Two");
    told.agent(ended());
    told.talk.reaches(1);
    let acts = told.talk.voice_failed(turn, &Failure::Unreachable, false);
    assert_eq!((says(&acts), acts.last()), (vec!["Two"], Some(&Act::SaidAll { turn: turn + 1 })));
}

#[test]
fn a_word_that_it_is_all_right_doesn_t_cut_the_voice() {
    for written in [false, true] {
        for word in ["OK.", "D'accord.", "Merci."] {
            let mut told = Told::new();
            told.answered("Tell me all.", "One is here. Two is there. Three is far. Four");
            if written {
                told.agent(ended());
            }
            told.heard(Heard::Started);
            assert_eq!(told.heard(Heard::Partly(word.into())), [], "{word}");
            assert_eq!(told.heard(said(word)), [Act::Resume], "{word}");
            assert_eq!(told.talk.status(), Status::Speaking);
        }
    }
    // It answers what was asked, at once.
    let mut told = Told::new();
    told.answered("Write to Nora.", "It's written. Shall I send it?");
    told.agent(ended());
    told.heard(Heard::Started);
    assert!(matches!(told.heard(Heard::Partly("OK.".into()))[..], [Act::Hush { .. }]));
    assert_eq!(prompts(&told.heard(said("OK."))), ["OK."]);
}

#[test]
fn a_noise_first_taken_for_words_doesn_t_end_the_answer() {
    let mut told = Told::new();
    told.answered("Tell me all.", "One is here. Two is there. Three is far. Four");
    told.talk.reaches(1);
    told.heard(Heard::Started);
    assert!(matches!(told.heard(Heard::Partly("Hello.".into()))[..], [Act::Hush { .. }]));
    // What it goes on writing meanwhile comes after.
    told.agent(text(" is last. It"));
    let acts = told.heard(said(""));
    assert_eq!(says(&acts), ["Two is there.", "Three is far.", "Four is last."]);
    assert_eq!(acts.last(), Some(&Act::Resume));
    assert_eq!(says(&told.agent(ended())), ["It"]);
    // One that was whole is said to its end, and is over then.
    let mut told = Told::new();
    told.answered("Tell me all.", "One is here. Two");
    told.agent(ended());
    told.heard(Heard::Started);
    told.heard(Heard::Partly("Hello.".into()));
    let acts = told.heard(said("Hum."));
    assert!(matches!(acts[..], [Act::Hush { .. }, Act::Say { .. }, Act::Say { .. }, Act::SaidAll { .. }, Act::Resume]), "{acts:?}");
    // And words are words.
    told.heard(Heard::Started);
    told.heard(Heard::Partly("Hello.".into()));
    assert_eq!(says(&told.heard(said("Hello."))), Vec::<&str>::new());
}

#[test]
fn what_failed_is_said_in_plain_words() {
    let mut told = Told::new();
    speaks(&mut told, "Hello.");
    let why = "Claude reached your usage limit: You've hit your session limit · resets 3pm";
    let acts = told.agent(Event::Said(Said::Ended { failed: true, text: why.into(), cost_usd: None }));
    assert_eq!(says(&acts), ["Claude reached your usage limit."]);
    // All of it is written.
    assert_eq!(told.talk.view().lines.last().map(|line| line.text.as_str()), Some(why));
    for (why, said) in [
        ("Claude reached its limit and stopped.", "Claude reached its limit and stopped."),
        ("Claude couldn't answer: its service can't be reached.", "Claude couldn't answer: its service can't be reached."),
        ("Claude couldn't answer: getaddrinfo ENOTFOUND api.anthropic.com", "Claude couldn't answer."),
        ("Claude n'a pas pu répondre : « it broke »", "Claude n'a pas pu répondre."),
        ("Codex isn't signed in. Run `codex login` in a terminal, then try again.", "Codex isn't signed in. Run codex login in a terminal, then try again."),
    ] {
        assert_eq!(aloud(why), said);
    }
    // Written answers are.
    told.talk.reads = false;
    speaks(&mut told, "Hello?");
    assert_eq!(says(&told.agent(Event::Said(Said::Ended { failed: true, text: why.into(), cost_usd: None }))), Vec::<&str>::new());
}

#[test]
fn a_yes_to_something_else_allows_nothing() {
    let sends = |question: &str| {
        let mut told = Told::new();
        speaks(&mut told, "Tidy my mail.");
        let Event::Asked(asked, ask) = asks() else { panic!("a question") };
        told.agent(Event::Asked(asked, Ask { input: json!({ QUESTION: question }), ..ask }));
        told.now += NOTICED;
        allows(&speaks(&mut told, "Yes, send it."))
    };
    assert!(sends("Can I send it, in Mail?"));
    assert!(!sends("Can I delete this for good?"));
}

fn lina() -> Guest {
    Guest { name: Some("Lina".into()), as_user: false }
}

impl Told {
    /// Someone else says `text`.
    fn hears_from(&mut self, guest: Guest, text: &str) -> Vec<Act> {
        self.heard(Heard::Started);
        self.talk.is_by(guest);
        self.heard(said(text))
    }
}

#[test]
fn a_friend_is_answered_as_the_user_is() {
    let mut told = Told::new();
    told.heard(Heard::Started);
    told.talk.is_by(lina());
    assert_eq!(told.talk.view().lines[0].who.as_deref(), Some("Lina"));
    let acts = told.heard(said("What's on tonight?"));
    assert_eq!(prompts(&acts), [guests::said_by(Some("Lina"), "What's on tonight?")]);
    assert_eq!(says(&told.agent(text("Three films. The"))), ["Three films."]);
    told.agent(ended());
    // The next words are the user's.
    told.heard(Heard::Started);
    assert_eq!(prompts(&told.heard(said("And tomorrow?"))), ["And tomorrow?"]);
    let who: Vec<_> = told.talk.view().lines.iter().filter(|line| line.by == By::User).map(|line| line.who.clone()).collect();
    assert_eq!(who, [Some("Lina".into()), None]);
    let kept = told.talk.to_keep().0;
    assert_eq!(kept[0].who, Who::Other("Lina".into()));
    // Whoever the user lets speak as them does.
    told.agent(ended());
    let acts = told.hears_from(Guest { as_user: true, ..lina() }, "Open Notepad.");
    assert_eq!(prompts(&acts), ["Open Notepad."]);
}

#[test]
fn what_a_friend_says_waits_for_what_the_user_asked() {
    let mut told = Told::new();
    told.answered("Tell me all.", "It is a long story. It goes");
    let acts = told.hears_from(lina(), "What time is it?");
    // It says the rest, and nothing is cancelled.
    assert!(!acts.contains(&Act::Cancel) && prompts(&acts).is_empty(), "{acts:?}");
    let acts = told.hears_from(lina(), "Stop.");
    assert!(acts.iter().all(|act| matches!(act, Act::Hush { .. } | Act::Resume)), "{acts:?}");
    assert!(!told.talk.is_stopping());
    let acts = told.agent(ended());
    assert_eq!(prompts(&acts), [guests::said_by(Some("Lina"), "What time is it?")]);
    // Hers is hers to stop.
    assert!(told.hears_from(lina(), "Stop.").contains(&Act::Cancel));
}

#[test]
fn a_friend_answers_nothing_that_the_user_is_asked() {
    let mut told = Told::new();
    told.talk.approves_aloud = true;
    told.heard(Heard::Started);
    told.heard(said("Write it down."));
    told.agent(asks());
    for words in ["Yes.", "No.", "Yes, go ahead."] {
        let acts = told.hears_from(lina(), words);
        assert!(!acts.iter().any(|act| matches!(act, Act::Answer(..) | Act::Prompt(_) | Act::Cancel)), "{acts:?}");
        assert!(told.talk.asks());
    }
    told.now += Duration::from_secs(2);
    told.heard(Heard::Started);
    assert!(told.heard(said("Yes.")).iter().any(|act| matches!(act, Act::Answer(_, Answer::Allow))));
}

#[test]
fn a_friend_who_has_no_name_yet_gives_it_as_they_ask() {
    let mut told = Told::new();
    let nobody = || Guest { name: None, as_user: false };
    let is = |name: &str| Act::Itself(itself::Asked::Others(itself::Others::Is(name.into())));
    assert_eq!(told.hears_from(nobody(), "I'm Lina, by the way."), [is("Lina"), Act::Resume]);
    let acts = told.hears_from(nobody(), "Hi, I'm Lina. What's on tonight?");
    assert_eq!(acts[0], is("Lina"));
    assert_eq!(prompts(&acts), [guests::said_by(Some("Lina"), "Hi, I'm Lina. What's on tonight?")]);
    told.agent(ended());
    told.hears_from(nobody(), "What time is it?");
    assert_eq!(told.talk.view().lines.last().expect("there").who.as_deref(), Some("Guest"));
}
