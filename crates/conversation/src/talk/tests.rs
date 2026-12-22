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
    assert!(told.agent(text("Two tests")).is_empty());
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
    told.heard(said("Take notes."));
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
    told.heard(said("Take notes."));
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

#[test]
fn what_the_voice_says_itself_allows_nothing() {
    let mut told = Told::new();
    told.answered("Take notes.", "Shall I do it? Yes, go ahead. ");
    told.agent(asks());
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
            let ask = Ask { tool: tool.into(), input, kind: String::new() };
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
    told.heard(said("Take notes."));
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
    told.talk.agent_gone("Claude stopped.".into());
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

/// What happened: each message of the user's stopped the compaction, which
/// the next had to begin again, and none was ever answered.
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
    assert!(told.agent(Event::Compacting(false)).is_empty());
    assert!(!told.talk.view().compacting);
    // What was asked first is answered, and the rest is given at once, in
    // the order it was said.
    assert_eq!(says(&told.agent(text("Two meetings. At ten"))), ["Two meetings."]);
    let acts = told.agent(ended());
    assert_eq!(says(&acts), ["At ten"]);
    assert_eq!(prompts(&acts), ["Hello?\nAre you there?\nAnd the weather."]);
    assert_eq!(*told.talk.follows(), Follows::default());
    assert_eq!(says(&told.agent(text("It's sunny. Bye"))), ["It's sunny."]);
    assert!(matches!(told.agent(ended()).last(), Some(Act::SaidAll { .. })));
    assert!(!told.talk.works());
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
        // What is said then stops it, as ever.
        assert!(speaks(&mut told, "Wait.").contains(&Act::Cancel));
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
        assert!(matches!(acts[..], [Act::SaidAll { .. }]));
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
    assert!(told.talk.keeps());
    told.agent(text("Sending."));
    told.talk.undone();
    assert_eq!(prompts(&told.agent(ended())), ["No, to Marc."]);
    let undone = Follows {
        cut: true,
        undone: true,
        question: None,
    };
    assert_eq!(*told.talk.follows(), undone);
    assert!(!told.talk.keeps());
    told.agent(ended());
    speaks(&mut told, "Thanks.");
    assert_eq!(*told.talk.follows(), Follows::default());
    // Between two rounds of steps, it is given with what came of the first.
    told.agent(Event::Compacting(true));
    speaks(&mut told, "Faster.");
    told.agent(Event::Compacting(false));
    told.talk.wrote();
    assert_eq!(told.talk.joins(told.now).as_deref(), Some("Faster."));
    assert!(told.talk.follows().cut && !told.talk.follows().undone);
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
