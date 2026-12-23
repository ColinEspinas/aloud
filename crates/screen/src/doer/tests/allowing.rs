//! What the user has to allow is asked for by the step that needs it.

use super::*;

const NOTHING: Allowed = Allowed { acting: Lets::NotYet, screen: Lets::NotYet };
const WINDOWS: Allowed = Allowed { acting: Lets::Yes, screen: Lets::NotYet };
/// More than the names of a few buttons.
const LETTER: &str = "Hello, shall we have lunch on Thursday at the usual place? Lina";

/// A computer where this much is allowed, that the agent was shown.
fn tried(allowed: Allowed) -> Tried {
    let tried = Tried::with("Mail", buttons(), allowed);
    *lock(&tried.machine.text) = LETTER.into();
    tried
}

impl Tried {
    fn needs(&self, need: Need) {
        assert_eq!(self.asked(), Question::Allow(need, "Mail".into()));
    }

    fn system(&self) -> Vec<Need> {
        lock(&self.machine.asked).clone()
    }

    fn told(&self) -> String {
        self.outcome().next.expect("it goes on").0
    }

    fn without(&self) -> Without {
        let Happened::Without(without) = self.until(|what| matches!(what, Happened::Without(_))) else {
            unreachable!()
        };
        without
    }
}

#[test]
fn a_step_that_needs_the_windows_asks_for_them_and_is_then_done() {
    let tried = tried(WINDOWS);
    // It was seen before the user took it back.
    lock(&tried.machine.allowed).acting = Lets::NotYet;
    tried.write("/click #1\n/type \"hello\"\n");
    tried.needs(Need::Acting);
    assert_eq!(tried.done(), Vec::<String>::new());
    assert_eq!(tried.system(), []);
    tried.doer.answer(true);
    let told = tried.told();
    // Their window is back over the settings of the system.
    assert_eq!(tried.done(), ["Front", "press 50,10 x1", "write hello"]);
    assert_eq!(tried.system(), [Need::Acting]);
    assert!(told.contains("#2 button \"Send\""), "{told}");
    // They aren't asked twice.
    tried.write("/click #1\n/done");
    assert_eq!(tried.outcome().next, None);
}

#[test]
fn each_step_that_takes_it_asks_and_the_others_do_not() {
    let steps = [
        "/type \"a\"", "/key enter", "/scroll down", "/move 5,5", "/drag 5,5 to 50,50", "/front \"A window\"",
        "/read", "/look",
    ];
    for step in steps {
        let tried = tried(NOTHING);
        assert_eq!(tried.asks_about(step), Some(Question::Allow(Need::Acting, "Mail".into())), "{step}");
    }
    for step in ["/open https://example.com", "/wait 0.1"] {
        let tried = tried(NOTHING);
        assert_eq!(tried.asks_about(step), None, "{step}");
        assert_eq!(tried.system(), []);
    }
}

#[test]
fn nothing_is_asked_where_all_is_allowed() {
    let tried = tried(Allowed::default());
    for step in ["/look", "/read", "/click #1", "/look close 0,0 to 100,100"] {
        tried.write(step);
        let what = tried.until(|what| matches!(what, Happened::Asks(_) | Happened::Finished(_)));
        assert!(matches!(what, Happened::Finished(_)), "{step}: {what:?}");
    }
    assert_eq!(tried.system(), []);
}

#[test]
fn a_look_gives_the_words_of_the_windows_once_they_are_allowed() {
    let tried = tried(NOTHING);
    tried.write("/look");
    tried.needs(Need::Acting);
    tried.doer.answer(true);
    let (told, view) = tried.outcome().next.expect("it sees");
    assert!(told.contains("#1 button \"Save\""), "{told}");
    assert!(view.picture.is_none());
    // There was enough to read: the picture isn't asked for.
    assert_eq!(tried.system(), [Need::Acting]);
    assert!(told.contains("There is no picture of it yet"), "{told}");
    // It isn't enough for the agent: it is one look away.
    tried.write("/look");
    tried.needs(Need::Screen);
    tried.doer.answer(true);
    let (told, view) = tried.outcome().next.expect("it sees");
    assert!(view.picture.is_some());
    assert!(!told.contains("no picture"), "{told}");
}

#[test]
fn a_window_that_only_shows_a_picture_has_both_asked_for() {
    let tried = tried(NOTHING);
    lock(&tried.machine.text).clear();
    tried.write("/look");
    tried.needs(Need::Acting);
    tried.doer.answer(true);
    tried.needs(Need::Screen);
    tried.doer.answer(true);
    assert!(tried.outcome().next.expect("it sees").1.picture.is_some());
}

#[test]
fn a_text_that_only_its_field_tells_is_enough_to_read() {
    let tried = tried(NOTHING);
    lock(&tried.machine.text).clear();
    lock(&tried.machine.elements)[2].value = LETTER.into();
    tried.write("/look");
    tried.needs(Need::Acting);
    tried.doer.answer(true);
    assert!(tried.told().contains("shall we have lunch"));
    assert_eq!(tried.system(), [Need::Acting]);
}

#[test]
fn a_no_holds_for_the_conversation_and_what_is_left_still_works() {
    let tried = tried(NOTHING);
    tried.write("/look");
    tried.needs(Need::Acting);
    tried.doer.answer(false);
    assert_eq!(tried.without(), Without::Seeing);
    let told = tried.told();
    assert!(told.contains("the user said no to that, and was told that you do without"), "{told}");
    assert!(told.contains("doesn't let you read their windows"), "{told}");
    // Not by another step, nor for another request.
    tried.asks_for("What is this?");
    tried.write("/read");
    assert!(tried.told().contains("said no"));
    assert_eq!(tried.system(), []);
    // What takes nothing goes on.
    tried.write("/open https://example.com\n/done");
    tried.outcome();
    assert_eq!(tried.done(), ["open https://example.com"]);
    // Another conversation may ask.
    tried.doer.anew();
    tried.asks_for("Answer this");
    tried.write("/look");
    tried.needs(Need::Acting);
}

#[test]
fn one_no_is_enough_for_what_they_asked() {
    let tried = tried(NOTHING);
    tried.write("/type \"hello\"");
    tried.needs(Need::Acting);
    tried.doer.answer(false);
    assert_eq!(tried.without(), Without::Acting);
    tried.told();
    tried.write("/look");
    let what = tried.until(|what| matches!(what, Happened::Asks(_) | Happened::Finished(_)));
    assert!(matches!(what, Happened::Finished(_)), "{what:?}");
    // The screen may do for another.
    tried.asks_for("What is in this photo?");
    tried.write("/look");
    tried.needs(Need::Screen);
}

#[test]
fn without_the_screen_all_that_can_be_read_still_is() {
    let tried = tried(WINDOWS);
    let view = tried.sees();
    assert!(view.picture.is_none());
    let told = view.told();
    assert!(told.contains("#3 field \"To\""), "{told}");
    // What is written in it stands for its picture.
    assert!(told.contains("<text>\nHello, shall we have lunch"), "{told}");
    tried.write("/read");
    assert!(tried.told().contains("shall we have lunch"));
    tried.write("/click #1\n/type \"hello\"\n/key enter");
    tried.told();
    assert_eq!(tried.done(), ["press 50,10 x1", "write hello", "key Enter"]);
    assert_eq!(tried.system(), []);
}

#[test]
fn what_is_written_is_told_once_and_again_when_it_changes() {
    let tried = tried(WINDOWS);
    let view = tried.sees();
    tried.doer.given(&view);
    let told = tried.sees().told();
    assert!(told.contains("What is written in it is as you were last told.") && !told.contains("<text>"), "{told}");
    tried.write("/read");
    let told = tried.told();
    assert_eq!(told.matches("<text>").count(), 1, "{told}");
    *lock(&tried.machine.text) = "Sent".into();
    let told = tried.sees().told();
    assert!(told.contains("<text>\nSent\n</text>"), "{told}");
    // With a picture, it isn't: that is as before.
    lock(&tried.machine.allowed).screen = Lets::Yes;
    let view = tried.sees();
    assert!(view.picture.is_some() && view.words.is_none());
}

#[test]
fn what_changes_is_known_by_the_words_when_there_is_no_picture() {
    let tried = tried(WINDOWS);
    tried.sees();
    let (told, _) = tried.takes("/click #1");
    assert!(told.contains("Nothing changed on the screen"), "{told}");
    tried.write("/click #2");
    assert_eq!(tried.asked(), Question::Press("Send".into(), "Mail".into()));
    lock(&tried.machine.elements).push(element("text", "Sent", 0, 100));
    tried.doer.answer(true);
    let told = tried.told();
    assert!(!told.contains("Nothing changed on the screen"), "{told}");
    assert!(told.contains("Sent"), "{told}");
}

#[test]
fn a_place_on_a_screen_that_was_not_seen_is_not_pressed() {
    let tried = tried(NOTHING);
    tried.write("/click 300,200");
    tried.needs(Need::Acting);
    tried.doer.answer(true);
    let told = tried.told();
    assert_eq!(tried.done(), ["Front"]);
    assert!(told.contains("you haven't seen what is there: /look first"), "{told}");
    // It is given what is there at once.
    assert!(told.contains("#1 button \"Save\""), "{told}");
}

#[test]
fn what_waits_for_the_next_start_is_told_and_gone_on_with_after_it() {
    let tried = tried(WINDOWS);
    *lock(&tried.machine.allows) = Allows::Later;
    tried.write("/look");
    tried.needs(Need::Screen);
    tried.doer.answer(true);
    tried.until(|what| *what == Happened::Awaits(Some(Need::Screen)));
    tried.until(|what| *what == Happened::Doing(Doing::Allowing(Need::Screen)));
    tried.until(|what| *what == Happened::Doing(Doing::Reopening));
    // They put the system's own offer off.
    assert_eq!(tried.asked(), Question::StartAgain);
    tried.doer.answer(true);
    tried.until(|what| *what == Happened::StartsAgain);
    tried.doer.stop();
}

#[test]
fn who_does_not_want_it_to_start_again_is_not_waited_for() {
    let tried = tried(WINDOWS);
    *lock(&tried.machine.allows) = Allows::Later;
    tried.write("/look");
    tried.needs(Need::Screen);
    tried.doer.answer(true);
    assert_eq!(tried.asked(), Question::StartAgain);
    tried.doer.answer(false);
    assert_eq!(tried.without(), Without::Picture);
    tried.until(|what| *what == Happened::Awaits(None));
    let told = tried.told();
    assert!(told.contains("#1 button \"Save\""), "{told}");
    assert!(told.contains("doesn't let you see the screen"), "{told}");
}

#[test]
fn who_never_allows_it_is_not_waited_for_for_ever() {
    let tried = tried(NOTHING);
    *lock(&tried.machine.allows) = Allows::Never;
    tried.write("/look");
    tried.needs(Need::Acting);
    tried.doer.answer(true);
    assert!(tried.told().contains("hasn't allowed it so far"));
    // It may be asked again: they didn't say no.
    tried.machine.settings.store(false, Ordering::SeqCst);
    tried.write("/look");
    tried.needs(Need::Acting);
}

#[test]
fn their_own_words_wait_for_it_too() {
    let tried = tried(NOTHING);
    tried.doer.writes("Hello Lina".into());
    tried.needs(Need::Acting);
    tried.doer.answer(false);
    assert_eq!(tried.without(), Without::Writing);
    let Happened::Wrote(wrote) = tried.until(|what| matches!(what, Happened::Wrote(_))) else {
        unreachable!()
    };
    assert_eq!(wrote, Wrote::Refused);
}
