//! Notes of what is said in a room: who is there, and what is asked of it.

use super::*;
use crate::{
    engine::noting::Happened as Of,
    library::Who as Kept,
    notes::By as Whose,
    people::May,
    under_way::Then,
    voice::{self, tests::print},
};
use speech::{
    calls::Call,
    scribe::{Hears, Said, Voice as Sounds, Who, Wrote},
};

const ME: usize = 9;
const LINA: usize = 1;
const TOM: usize = 2;

const MADE: &str = r#"{"language": "en", "title": "The chairs", "summary": "Voice 1 orders them.", "todo": [{"what": "Order the chairs", "who": "Voice 1", "when": "today"}], "voices": [{"voice": "Voice 1", "name": "Lina", "asked": "Lina, can you order the chairs?", "said": "Yes, today."}]}"#;

/// A conversation with someone whose voice is known.
fn tried() -> Tried {
    let mut tried = Tried::new(|_, line| {
        prompted(line, || {
            let says = if told(line).contains("<said>") { MADE } else { "On Thursday, all sixty." };
            vec![writes(says), answer(line, json!({ "stopReason": "end_turn" }))]
        })
    });
    tried.running.settings.writes = false;
    tried.running.voices.is_known(voice::Voice::read(print(ME, 30.0)));
    tried
}

impl Tried {
    fn command(&mut self, command: Command) {
        self.running.take(Input::Command(command));
        self.goes_on(0.);
    }

    fn noting(&mut self, happened: Of) {
        self.running.take(Input::Noting(happened));
        self.goes_on(0.);
    }

    /// As the engine does after anything happened, so many seconds from now.
    fn goes_on(&mut self, seconds: f32) {
        let now = Instant::now() + Duration::from_secs_f32(seconds);
        self.running.goes_on_noting(now);
        self.running.attends(now);
        self.running.show();
    }

    /// Someone says `text` near the microphone.
    fn near(&mut self, voice: usize, from: u64, text: &str) {
        let id = self.id();
        let said = Said {
            who: Who::You,
            from: Duration::from_secs(from),
            to: Duration::from_secs(from + 3),
            text: text.into(),
            voice: Some(Sounds { id: voice as u32, print: print(voice, 3.0) }),
        };
        self.noting(Of::Wrote(id, Wrote::Said(said)));
    }

    fn id(&self) -> u64 {
        self.running.next.under_way.last().expect("notes").id
    }

    /// The user is heard to say this to it.
    fn tells_it(&mut self, text: &str) {
        self.running.take(Input::Heard(Heard::Started));
        self.running.take(Input::Heard(Heard::Said { text: text.into(), deciphered_in: Duration::ZERO }));
        self.settles();
        self.goes_on(0.);
    }

    fn who(&self) -> Vec<Whose> {
        self.running.next.notes.iter().flat_map(|notes| &notes.said).map(|said| said.by.clone()).collect()
    }

    fn they_are_asked(&self) -> Option<Value> {
        self.running.talk.view().asked.map(|(ask, _)| ask.input)
    }

    fn is_told_of(&self) -> Option<(&str, Then)> {
        self.running.next.news.as_ref().map(|news| (news.text.as_str(), news.then))
    }

    /// The notes are over, made, and nothing is told any more.
    fn is_over(&mut self) {
        self.command(Command::End(self.id()));
        self.until(|running| running.next.news.is_some());
        assert_eq!(self.is_told_of(), Some(("The notes are ready", Then::Open)));
        self.goes_on(0.);
        assert_eq!(self.they_are_asked(), None, "one thing at a time");
        self.running.own.make_old();
        self.running.rests(Instant::now());
        self.goes_on(0.);
    }

    /// What is kept of the last meeting.
    fn meeting(&self) -> crate::library::Whole {
        let id = &self.running.next.earlier.first().expect("in the list").id;
        self.library().read(id).expect("kept")
    }

    fn knows_someone(&self, name: &str) -> bool {
        self.running.voices.people().named(name).is_some()
    }
}

fn named(name: &str) -> Whose {
    Whose::Named(name.into())
}

/// Lina is asked something by her name, and answers.
fn lina_answers(tried: &mut Tried) {
    tried.near(ME, 0, "Lina, can you order the chairs?");
    tried.near(LINA, 4, "Yes, today. All sixty of them.");
}

#[test]
fn those_it_knows_have_their_name_and_nothing_is_asked() {
    let mut tried = tried();
    tried.running.people_are(|people| {
        people.adds(Some("Lina"), May::BeNamed, print(LINA, 30.0), SystemTime::now());
        true
    });
    tried.command(Command::TakeNotes);
    lina_answers(&mut tried);
    assert_eq!(tried.who(), [Whose::You, named("Lina")]);
    assert!(!tried.running.next.notes.as_ref().expect("notes").asks_who);
}

#[test]
fn who_is_there_is_asked_once_when_a_voice_can_t_be_placed() {
    let mut tried = tried();
    tried.tells_it("Take notes.");
    let asks = |tried: &Tried| tried.running.next.notes.as_ref().is_some_and(|notes| notes.asks_who);
    tried.near(ME, 0, "Shall we begin with the chairs?");
    assert!(!asks(&tried));
    tried.near(TOM, 4, "I ask the town hall about the budget.");
    assert!(asks(&tried));
    assert_eq!(tried.who(), [Whose::You, Whose::Voice(1)]);
    // It takes no name of its own to answer that, and it is not for the notes.
    let called = tried.running.called().expect("it dozes");
    assert_eq!((called("Just Tom.").as_deref(), called("The chairs come on Thursday.")), (Some("Just Tom."), None));
    tried.tells_it("Just Tom.");
    tried.near(ME, 8, "Just Tom.");
    assert!(!asks(&tried));
    assert_eq!(tried.who(), [Whose::You, Whose::Maybe("Tom".into())]);
    assert!(tried.running.called().expect("it dozes")("Just Tom.").is_none());
    // With no answer, it goes by itself, and isn't asked again.
    let mut tried = self::tried();
    tried.command(Command::TakeNotes);
    lina_answers(&mut tried);
    assert!(asks(&tried) && tried.running.noting.waits().is_some_and(|waits| waits <= Duration::from_secs(10)));
    tried.goes_on(11.);
    assert!(!asks(&tried));
    tried.near(TOM, 9, "And I ask the town hall.");
    assert!(!asks(&tried));
}

#[test]
fn asked_with_who_is_there_the_notes_begin_with_them() {
    let mut tried = tried();
    tried.tells_it("Take notes, I'm with Lina.");
    assert!(tried.they_are_asked().is_none() && tried.running.noting.takes(), "nothing is asked before");
    lina_answers(&mut tried);
    assert_eq!(tried.who(), [Whose::You, Whose::Maybe("Lina".into())]);
    assert!(!tried.running.next.notes.as_ref().expect("notes").asks_who);
}

#[test]
fn the_names_found_in_what_was_said_are_asked_about_and_only_then_known() {
    let mut tried = tried();
    tried.command(Command::TakeNotes);
    lina_answers(&mut tried);
    tried.is_over();
    let asked = tried.they_are_asked().expect("asked");
    assert_eq!(asked["question"], "Was that Lina?");
    assert_eq!(asked["who"][0]["said"], "Yes, today.");
    assert!(!tried.knows_someone("Lina"), "she isn't known before they say so");
    assert!(tried.meeting().notes.contains("Lina? orders them."), "{}", tried.meeting().notes);

    tried.command(Command::Answer(Answer::Allow));
    assert_eq!(tried.is_told_of(), Some(("I know Lina's voice", Then::Undo)));
    let person = tried.running.voices.people().named("Lina").expect("known");
    assert_eq!(person.may, May::BeNamed);
    let meeting = tried.meeting();
    assert!(meeting.notes.contains("Lina orders them.") && meeting.notes.contains("· Lina, today"), "{}", meeting.notes);
    assert_eq!(meeting.said[1].who, Kept::Other("Lina".into()));
    // It is taken back whole.
    let id = tried.running.next.news.as_ref().expect("news").id;
    tried.command(Command::Undo(id));
    assert!(!tried.knows_someone("Lina") && tried.meeting().notes.contains("Lina? orders them."));
}

#[test]
fn with_no_answer_a_name_stays_likely_and_with_a_no_it_is_a_number_again() {
    let mut tried = tried();
    tried.command(Command::TakeNotes);
    lina_answers(&mut tried);
    tried.is_over();
    // Something else is no answer, and it isn't asked twice.
    tried.tells_it("What time is it in Rome?");
    assert_eq!(tried.they_are_asked(), None);
    assert_eq!(tried.meeting().said[1].who, Kept::Other("Lina?".into()));
    assert!(!tried.knows_someone("Lina"));
    // They can still say so.
    tried.tells_it("That was Lina.");
    assert!(tried.knows_someone("Lina"));

    let mut tried = self::tried();
    tried.command(Command::TakeNotes);
    lina_answers(&mut tried);
    tried.is_over();
    tried.command(Command::Answer(Answer::Deny));
    assert_eq!(tried.meeting().said[1].who, Kept::Other("Voice 1".into()));
    assert!(tried.meeting().notes.contains("Voice 1 orders them.") && !tried.knows_someone("Lina"));
    // Nobody waits for ever.
    let mut tried = self::tried();
    tried.command(Command::TakeNotes);
    lina_answers(&mut tried);
    tried.is_over();
    assert!(tried.they_are_asked().is_some());
    tried.goes_on(301.);
    assert_eq!(tried.they_are_asked(), None);
}

#[test]
fn it_was_someone_else_than_who_it_asks_about() {
    let mut tried = tried();
    tried.command(Command::TakeNotes);
    lina_answers(&mut tried);
    tried.is_over();
    tried.tells_it("No, it was Nora.");
    assert_eq!((tried.is_told_of(), tried.they_are_asked()), (Some(("I know Nora's voice", Then::Undo)), None));
    assert!(tried.knows_someone("Nora") && !tried.knows_someone("Lina"));
    assert_eq!(tried.meeting().said[1].who, Kept::Other("Nora".into()));
}

#[test]
fn a_voice_is_given_its_name_by_saying_it_during_or_after() {
    let mut tried = tried();
    tried.command(Command::TakeNotes);
    lina_answers(&mut tried);
    tried.near(TOM, 9, "I ask the town hall about the budget.");
    let messages = tried.asked(1).len();
    tried.tells_it("Voice 2 is Nora.");
    assert_eq!(tried.who(), [Whose::You, Whose::Voice(1), named("Nora")]);
    assert_eq!(tried.is_told_of(), Some(("I know Nora's voice", Then::Undo)));
    tried.tells_it("That wasn't Nora.");
    assert_eq!(tried.who(), [Whose::You, Whose::Voice(1), Whose::Voice(2)]);
    assert!(!tried.knows_someone("Nora"), "what was learnt there is forgotten");
    tried.running.own.make_old();
    tried.running.rests(Instant::now());
    tried.is_over();
    tried.command(Command::Answer(Answer::Allow));
    tried.tells_it("Voice 2 is Tom.");
    assert!(tried.knows_someone("Tom") && tried.knows_someone("Lina"));
    assert_eq!(tried.meeting().said[2].who, Kept::Other("Tom".into()));
    tried.tells_it("That wasn't Tom.");
    assert!(!tried.knows_someone("Tom") && tried.knows_someone("Lina"));
    assert_eq!(tried.meeting().said[2].who, Kept::Other("Voice 2".into()));
    assert_eq!(tried.asked(1).len(), messages, "the agent has nothing to do in it");
    // Of someone who wasn't there, it is for the agent.
    tried.tells_it("Voice 7 is Marc.");
    assert_eq!(tried.asked(1).len(), messages + 1);
}

/// What the user presses in the last notes.
fn renames(tried: &mut Tried, from: Whose, to: Option<Whose>) {
    let id = tried.meeting().entry.id;
    tried.command(Command::Names(id, from, to));
}

#[test]
fn once_the_notes_are_over_a_name_is_changed_in_all_of_them_and_the_voice_learnt() {
    let mut tried = tried();
    tried.command(Command::TakeNotes);
    lina_answers(&mut tried);
    tried.near(TOM, 9, "I ask the town hall about the budget.");
    tried.near(LINA, 14, "Then I wait for what they say.");
    tried.is_over();
    let who = |tried: &Tried| tried.meeting().said.iter().map(|said| Whose::of(&said.who)).collect::<Vec<_>>();
    let was = who(&tried);
    assert_eq!(was, [Whose::You, Whose::Maybe("Lina".into()), Whose::Voice(2), Whose::Maybe("Lina".into())]);
    assert!(tried.they_are_asked().is_some());
    // Everywhere at once, and what is asked about her has its answer.
    renames(&mut tried, Whose::Maybe("Lina".into()), Some(named(" nora ")));
    assert_eq!(who(&tried), [Whose::You, named("Nora"), Whose::Voice(2), named("Nora")]);
    assert!(tried.meeting().notes.contains("Nora orders them.") && tried.they_are_asked().is_none());
    assert_eq!(tried.is_told_of(), Some(("I know Nora's voice", Then::Undo)));
    assert!(tried.knows_someone("Nora") && !tried.knows_someone("Lina"));
    // It is taken back whole.
    let id = tried.running.next.news.as_ref().expect("news").id;
    tried.command(Command::Undo(id));
    assert_eq!(who(&tried), was);
    assert!(!tried.knows_someone("Nora"));
    // A wrong one is put right: what was learnt by it is forgotten.
    renames(&mut tried, Whose::Voice(2), Some(named("Nora")));
    renames(&mut tried, named("Nora"), Some(named("Tom")));
    assert!(tried.knows_someone("Tom") && !tried.knows_someone("Nora"));
    renames(&mut tried, named("Tom"), None);
    assert_eq!((who(&tried), tried.is_told_of()), (was, Some(("It wasn't Tom", Then::Undo))));
    assert!(!tried.knows_someone("Tom"));
    // Neither a word that is no name, nor the same.
    let renamed = tried.running.next.renamed;
    renames(&mut tried, Whose::Voice(2), Some(named(" ? ")));
    renames(&mut tried, Whose::Voice(2), Some(Whose::Voice(2)));
    assert_eq!(tried.running.next.renamed, renamed);
}

#[test]
fn long_after_a_name_is_still_changed_with_no_voice_to_learn() {
    let mut tried = tried();
    tried.command(Command::TakeNotes);
    lina_answers(&mut tried);
    tried.is_over();
    // The application started again since: who was heard there is forgotten.
    tried.running.noting.room = Default::default();
    renames(&mut tried, Whose::Maybe("Lina".into()), Some(named("Nora")));
    assert_eq!(tried.is_told_of(), Some(("It was Nora", Then::Undo)));
    assert_eq!(tried.meeting().said[1].who, Kept::Other("Nora".into()));
    assert!(tried.meeting().notes.contains("Nora orders them.") && !tried.knows_someone("Nora"));
    renames(&mut tried, named("Nora"), None);
    assert_eq!(tried.meeting().said[1].who, Kept::Other("Voice 1".into()));
    renames(&mut tried, Whose::Voice(1), Some(Whose::You));
    assert_eq!((tried.meeting().said[1].who.clone(), tried.is_told_of()), (Kept::User, Some(("Voice 1 is you", Then::Undo))));
    let id = tried.running.next.news.as_ref().expect("news").id;
    tried.command(Command::Undo(id));
    assert_eq!(tried.meeting().said[1].who, Kept::Other("Voice 1".into()));
}

#[test]
fn in_a_room_only_its_name_wakes_it_and_it_answers_in_writing() {
    let mut tried = tried();
    tried.tells_it("Take notes.");
    assert!(!tried.running.next.muted, "it listens for its name");
    let called = |tried: &Tried| tried.running.called();
    let calls = called(&tried).expect("it dozes at once");
    assert_eq!(calls("When do the chairs come?"), None);
    assert_eq!(calls("Aloud, when do the chairs come?").as_deref(), Some("when do the chairs come?"));
    lina_answers(&mut tried);
    tried.goes_on(11.);
    tried.near(ME, 20, "Aloud, when do the chairs come?");
    tried.tells_it("when do the chairs come?");
    assert_eq!(tried.who().len(), 2, "it isn't for the notes");
    assert_eq!(tried.lines(By::Agent).last().map(String::as_str), Some("On Thursday, all sixty."));
    assert!(!tried.running.talk.reads && !tried.running.talk.speaking());
    assert!(called(&tried).is_some(), "what comes next is for the others");
    // It is said when they ask for it, and only that.
    tried.running.take(Input::Heard(Heard::Started));
    let text = "Say it.".into();
    let acts = tried.running.talk.heard(Heard::Said { text, deciphered_in: Duration::ZERO }, Instant::now());
    let said = acts.iter().filter_map(|act| if let Act::Say { text, .. } = act { Some(text.as_str()) } else { None });
    assert_eq!(said.collect::<Vec<_>>().join(" "), "On Thursday, all sixty.");
    assert!(!tried.running.talk.reads);
    // Once it is over, it is as before.
    tried.is_over();
    assert!(called(&tried).is_none() && tried.running.talk.reads);
}

#[test]
fn a_call_in_the_room_is_written_with_it_and_the_room_goes_on_after() {
    let call = |is: bool| Of::Call(is.then(|| Call { program: "zoom.exe".into(), process: Some(7) }));
    let mut tried = tried();
    tried.command(Command::TakeNotes);
    lina_answers(&mut tried);
    tried.goes_on(11.);
    tried.noting(call(true));
    let both = |tried: &Tried| tried.running.next.notes.as_ref().is_some_and(|notes| notes.both);
    assert!(both(&tried) && tried.running.next.muted, "it is quiet in a call");
    tried.noting(call(false));
    assert!(!both(&tried) && tried.running.noting.takes() && !tried.running.next.muted);
    // Something is said in the room: it goes on.
    tried.near(LINA, 60, "They sounded happy with it.");
    tried.goes_on(61.);
    assert!(tried.running.noting.takes());
    // Nothing is: it was of the call.
    tried.noting(call(true));
    tried.noting(call(false));
    assert!(tried.running.noting.waits().is_some_and(|waits| waits > Duration::from_secs(50)));
    tried.goes_on(61.);
    assert!(!tried.running.noting.takes());
}

#[test]
fn it_is_told_once_that_someone_is_too_far() {
    let mut tried = tried();
    tried.command(Command::TakeNotes);
    let id = tried.id();
    tried.noting(Of::Wrote(id, Wrote::Hears(Hears::Badly)));
    assert_eq!(tried.is_told_of(), Some(("I don't hear everyone. Move me closer?", Then::Nothing)));
    tried.running.own.make_old();
    tried.running.rests(Instant::now());
    tried.noting(Of::Wrote(id, Wrote::Hears(Hears::Well)));
    tried.noting(Of::Wrote(id, Wrote::Hears(Hears::Badly)));
    assert_eq!(tried.is_told_of(), None);
}
