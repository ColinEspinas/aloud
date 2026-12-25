//! The user's voice: offered to be learnt, learnt, and what others say left
//! alone.

use super::*;
use crate::{
    engine::{allowing::Ear, voices::{Happened as Of, Voices}},
    people::May,
    settings::{Offered, Others},
    under_way::Then,
    voice::{How, tests::{Keeper, print}},
};
use speech::{Language, learning::Read};

fn tried(places: impl Fn(&mut Places)) -> Tried {
    let mut tried = Tried::new(|_, line| prompted(line, || whole(line)));
    // As it is with a home of its own.
    let mut home = tried.running.places.clone();
    places(&mut home);
    tried.running.voices = Voices::new(&home, &tried.running.told);
    tried.running.places = home;
    // Nobody reads for real, though what tells a voice from another is there.
    tried.running.voices.starts = |_, _| Ok(channel().0);
    std::fs::write(tried.running.models.path(Model::Speaker), "").expect("written");
    std::fs::write(tried.running.models.path(Model::Activity), "").expect("written");
    tried.with_ears()
}

impl Tried {
    /// What the hearing is told is kept, for it to be looked at.
    fn with_ears(self) -> Self {
        let (sender, receiver) = channel();
        *self.running.listen.lock().expect("not poisoned") = Some(sender);
        // It lasts as long as the test.
        Box::leak(Box::new(receiver));
        self
    }

    fn heard(&mut self, heard: Heard) {
        self.running.take(Input::Heard(heard));
        self.follows();
    }

    fn follows(&mut self) {
        // Long enough for a computer that is busy.
        self.running.goes_on_with_voices(Instant::now());
        while let Ok(input) = self.receiver.recv_timeout(Duration::from_millis(100)) {
            self.running.take(input);
            self.running.goes_on_with_voices(Instant::now());
        }
    }

    fn commands(&mut self, command: Command) {
        self.running.take(Input::Command(command));
        self.follows();
    }

    /// The sentence on the card is read, by the voice `who`.
    fn reads(&mut self, who: usize, heard: f32) {
        let number = self.running.voices.number();
        self.running.take(Input::Voices(Of::Read(number, Read::Sentence(print(who, heard)))));
        self.follows();
    }

    fn knows(&self) -> &Knows {
        &self.running.next.knows
    }

    fn they_are_told(&self) -> Option<(&str, Then)> {
        self.running.next.news.as_ref().map(|news| (news.text.as_str(), news.then))
    }

    fn asks(&self) -> bool {
        self.running.talk.question().is_some_and(acting::is_to_learn)
    }

    /// Whether the print of a voice is what others are told from.
    fn is_known_as(&self, who: usize) -> bool {
        let voice = self.running.voices.voice();
        voice.and_then(|voice| voice.print()).is_some_and(|known| known.like(&print(who, 1.0)) > 0.9)
    }
}

fn another(text: &str, who: usize) -> Heard {
    Heard::Another { text: text.into(), print: Some(print(who, 3.0)), who: None }
}

#[test]
fn the_voice_is_learnt_from_three_sentences_while_the_rest_downloads() {
    let mut tried = tried(|places| places.languages = vec![Language::French]);
    tried.running.offers_to_learn(false, Instant::now());
    assert!(tried.asks());
    assert_eq!(tried.knows(), &Knows::default());
    tried.commands(Command::Answer(Answer::Allow));
    let texts: Vec<String> = (1..=3)
        .map(|at| {
            let reads = tried.knows().reads.clone().expect("a sentence");
            assert_eq!((reads.at, reads.of, reads.again), (at, 3, false));
            if at == 2 {
                // Someone else speaks: the same sentence is read again.
                let number = tried.running.voices.number();
                tried.running.take(Input::Voices(Of::Read(number, Read::NotAlone)));
                tried.follows();
                let again = tried.knows().reads.clone().expect("a sentence");
                assert_eq!((again.at, again.again, &again.text), (2, true, &reads.text));
            }
            tried.reads(1, 5.0 * at as f32);
            reads.text
        })
        .collect();
    // The computer is set to French too.
    assert!(texts[0].starts_with("On Sunday") && texts[1].starts_with("Le train") && texts[2].starts_with("My aunt"));
    assert_eq!(tried.knows(), &Knows { how: Some(How::Reading), ..Knows::default() });
    assert_eq!(tried.they_are_told(), Some(("I know your voice", Then::Undo)));
    assert!(tried.is_known_as(1));
    assert_eq!(tried.running.settings.learns, Offered::Over);
    // The window keeps that they were asked.
    assert_eq!(tried.running.next.set.last().expect("there").1["learns"], "over");
    // Undone, nothing is left of it.
    tried.commands(Command::Undo(tried.running.next.news.as_ref().expect("there").id));
    assert_eq!(tried.knows(), &Knows::default());
}

#[test]
fn skipped_it_is_learnt_from_what_they_say_to_it() {
    let mut tried = tried(|_| ());
    tried.commands(Command::LearnVoice);
    for at in 1..=3 {
        assert_eq!(tried.knows().reads.as_ref().expect("a sentence").at, at);
        tried.commands(Command::SkipSentence);
    }
    assert_eq!(tried.knows(), &Knows { learns: true, ..Knows::default() });
    for _ in 0..8 {
        assert!(tried.knows().learns && tried.they_are_told().is_none());
        tried.heard(Heard::Voice(print(1, 3.0)));
    }
    tried.heard(Heard::Voice(print(1, 3.0)));
    assert_eq!(tried.knows().how, Some(How::Talking));
    assert_eq!(tried.they_are_told(), Some(("I know your voice now", Then::Undo)));
    // Learnt again and given up, it is as it was.
    tried.commands(Command::LearnVoice);
    tried.commands(Command::Held(true));
    assert!(tried.is_known_as(1) && tried.knows().reads.is_none());
}

#[test]
fn it_is_offered_once_more_and_never_after_a_no() {
    let mut tried = tried(|_| ());
    tried.running.offers_to_learn(false, Instant::now());
    assert!(tried.asks());
    // The download is over: nothing waits.
    tried.running.has_downloaded(true);
    tried.follows();
    assert!(!tried.asks());
    assert_eq!(tried.running.settings.learns, Offered::Unanswered);
    tried.running.offers_to_learn(false, Instant::now());
    assert!(!tried.asks(), "at the first start, it is only once");
    tried.says("Call the bank.");
    tried.says("That wasn't me.");
    assert!(tried.asks());
    tried.commands(Command::Answer(Answer::Deny));
    assert_eq!((tried.running.settings.learns, tried.knows()), (Offered::Over, &Knows::default()));
    tried.says("Call the bank.");
    tried.says("That wasn't me.");
    assert!(!tried.asks());
    assert_eq!(tried.they_are_told(), Some(("Dropped, then.", Then::Nothing)));
    // They may still ask for it.
    tried.says("Learn my voice.");
    tried.follows();
    assert!(tried.knows().reads.is_some());
}

#[test]
fn a_download_that_fails_leaves_the_question_for_the_next_try() {
    let mut tried = tried(|_| ());
    tried.running.offers_to_learn(false, Instant::now());
    tried.running.has_downloaded(false);
    tried.follows();
    assert_eq!((tried.asks(), tried.running.settings.learns), (false, Offered::NotYet));
    tried.running.offers_to_learn(false, Instant::now());
    assert!(tried.asks());
}

#[test]
fn who_writes_for_want_of_a_microphone_is_offered_nothing() {
    let mut tried = tried(|_| ());
    tried.running.ear = Ear::Without;
    tried.running.offers_to_learn(false, Instant::now());
    assert!(!tried.asks());
}

#[test]
fn what_someone_else_says_is_left_alone_and_told_the_first_times() {
    let mut tried = tried(|_| ());
    tried.running.voice_was(Some(crate::voice::Voice::read(print(1, 15.0))));
    for time in 1..=4u64 {
        tried.heard(another("Move the meeting to three.", 2));
        assert_eq!(tried.running.next.left_alone, time);
        let told = (time <= 3).then_some(("That wasn't you", Then::WasMe));
        assert_eq!(tried.they_are_told(), told, "{time}");
        tried.running.next.news = None;
    }
    assert_eq!(tried.asked(1).iter().filter(|asked| *asked == "session/prompt").count(), 0);
    // It was them: it is done, and their voice is known a little otherwise.
    tried.commands(Command::WasMe);
    assert!(tried.given().1.ends_with("Move the meeting to three."));
    let like = tried.running.voices.voice().expect("a voice").print().expect("known").like(&print(2, 1.0));
    assert!(like > 0.2, "{like}");
    // Once: nothing is left to take up.
    let given = tried.asked(1).len();
    tried.commands(Command::WasMe);
    assert_eq!(tried.asked(1).len(), given);
}

#[test]
fn a_voice_says_that_it_was_them_and_that_it_wasn_t() {
    let mut tried = tried(|_| ());
    tried.running.voice_was(Some(crate::voice::Voice::read(print(1, 15.0))));
    // Nothing was left alone: that is for the agent.
    tried.says("That was me.");
    assert!(tried.given().1.ends_with("That was me."));
    tried.heard(another("Move the meeting to three.", 2));
    tried.says("That was me.");
    assert!(tried.given().1.ends_with("Move the meeting to three."));
    // Whoever says so isn't learnt from: it is too unlike them.
    assert!(tried.is_known_as(1));
    tried.says("That wasn't me.");
    assert_eq!(tried.they_are_told(), Some(("Dropped, then.", Then::Nothing)));
    assert!(tried.running.voices.voice().expect("a voice").stricter > 0.0);
    // What was left alone is let go of after a while.
    tried.heard(another("Move the meeting to three.", 2));
    let due = tried.running.voices.due().expect("a time");
    tried.running.goes_on_with_voices(due);
    assert!(tried.running.voices.due().is_none() && !tried.running.talk.refused);
}

#[test]
fn it_is_kept_until_it_is_forgotten() {
    let keeper = Arc::new(Keeper::default());
    let home = tempfile::tempdir().expect("a folder");
    let place = |places: &mut Places| {
        places.home = home.path().into();
        places.voice = Some(keeper.clone());
    };
    let file = home.path().join("voices.kept");
    let mut first = tried(place);
    first.commands(Command::LearnVoice);
    (1..=3).for_each(|at| first.reads(1, 5.0 * at as f32));
    assert!(file.exists() && first.is_known_as(1));
    // The next day.
    let mut next = tried(place);
    next.follows();
    assert!(next.is_known_as(1));
    assert_eq!(next.knows().how, Some(How::Reading));
    next.says("Forget my voice.");
    next.follows();
    assert_eq!((next.knows(), next.they_are_told()), (&Knows::default(), Some(("Your voice is forgotten", Then::Nothing))));
    assert!(!file.exists() && keeper.0.lock().expect("not poisoned").is_none());
}

#[test]
fn someone_else_is_known_from_one_day_to_the_next_and_forgotten_alone() {
    let keeper = Arc::new(Keeper::default());
    let home = tempfile::tempdir().expect("a folder");
    let place = |places: &mut Places| {
        places.home = home.path().into();
        places.voice = Some(keeper.clone());
    };
    let names = |tried: &Tried| -> Vec<Option<String>> { tried.knows().people.iter().map(|one| one.name.clone()).collect() };
    let mut first = tried(place);
    first.running.voice_was(Some(crate::voice::Voice::read(print(1, 15.0))));
    let now = SystemTime::now();
    first.running.people_are(|people| {
        people.adds(Some("Lina"), May::Ask, print(2, 5.0), now);
        people.adds(None, May::Ask, print(3, 5.0), now);
        true
    });
    first.follows();
    assert_eq!(names(&first), [Some("Lina".into()), None]);
    // Their voice is learnt from what they say, and the user's isn't.
    let lina = first.knows().people[0].id;
    first.heard(Heard::Started);
    first.heard(Heard::By(lina));
    first.heard(Heard::Voice(print(2, 3.0)));
    let heard = |tried: &Tried| tried.running.voices.people().get(lina).expect("there").print().heard();
    assert_eq!((heard(&first), first.running.voices.voice().expect("a voice").heard()), (8.0, 15.0));
    // The next day, who has no name isn't there.
    let secret = || keeper.0.lock().expect("not poisoned").clone();
    let mut next = tried(place);
    while next.knows().people.is_empty() {
        next.follows();
    }
    assert_eq!((names(&next), next.is_known_as(1), heard(&next)), (vec![Some("Lina".into())], true, 8.0));
    next.commands(Command::May(lina, May::BeNamed));
    assert_eq!(next.knows().people[0].may, May::BeNamed);
    // Once the user's is forgotten, hers is still there, under another secret.
    let before = secret();
    next.says("Forget my voice.");
    next.follows();
    let mut then = tried(place);
    while then.knows().people.is_empty() {
        then.follows();
    }
    assert!(!then.is_known_as(1) && secret().is_some() && secret() != before);
    then.commands(Command::ForgetSomeone(lina));
    then.follows();
    assert!(then.knows().people.is_empty());
    // Until the thread that keeps them is done.
    let since = Instant::now();
    while home.path().join("voices.kept").exists() || secret().is_some() {
        assert!(since.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn everyone_is_listened_to_when_they_want_it_so() {
    let mut tried = tried(|_| ());
    let (sender, told) = channel();
    *tried.running.listen.lock().expect("not poisoned") = Some(sender);
    let yours = |told: &Receiver<Listen>| {
        told.try_iter().filter_map(|listen| match listen {
            Listen::Yours(yours) => Some(yours.is_some()),
            _ => None,
        }).last()
    };
    tried.running.voice_was(Some(crate::voice::Voice::read(print(1, 15.0))));
    assert_eq!(yours(&told), Some(true));
    let settings = Settings { others: Others::Heard, ..tried.running.settings.clone() };
    tried.commands(Command::Settings(Box::new(settings)));
    assert_eq!(yours(&told), Some(false));
}
