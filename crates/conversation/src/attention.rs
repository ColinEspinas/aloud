//! Whether what is said near it is for it, when it is to be called by its
//! name: it is each time, and only what it asks is answered without. Called
//! by its name alone, it waits for what they want. No sound and no clock of its
//! own.

use crate::talk::worded;
use speech::hearing::Heard;
use std::time::{Duration, Instant};

/// How long it waits for what they want, once they said its name alone.
const CALLED: Duration = Duration::from_secs(8);
/// How long for the answer to what it asked them: they may think.
const ASKED: Duration = Duration::from_secs(20);
/// How long its own voice may still be in the microphone.
const ECHO: Duration = Duration::from_secs(1);

#[derive(Debug, Default)]
pub struct Attention {
    /// It goes by its name.
    named: bool,
    /// Until when it needs no name.
    until: Option<Instant>,
    /// They are speaking to it.
    heard: bool,
    /// They said its name, and what they want comes with it or after.
    called: bool,
    /// It asks them something.
    asks: bool,
    /// Until when its name may be heard from its own voice.
    own: Option<Instant>,
}

impl Attention {
    /// Whether it goes by its name from now on. What was said before was said
    /// to it without.
    pub fn is_named(&mut self, named: bool) {
        if named && !self.named {
            (self.until, self.called) = (None, false);
        }
        self.named = named;
    }

    /// Takes in what was heard: nothing is told of what isn't for it.
    pub fn heard(&mut self, heard: &Heard, now: Instant) {
        match heard {
            Heard::Started => {
                self.called |= !self.is_awake(now);
                self.heard = true;
            }
            Heard::Said { text, .. } => {
                self.heard = false;
                if worded(text) {
                    // What they say next may be for someone else.
                    self.until = None;
                } else if self.called {
                    self.stays(CALLED, now);
                }
            }
            _ => {}
        }
    }

    /// Whether what they just said came with its name, or after it alone.
    pub fn was_called(&mut self) -> bool {
        std::mem::take(&mut self.called) && self.named
    }

    /// Takes in whether it `asks` them something.
    pub fn goes(&mut self, asks: bool, now: Instant) {
        if asks && !self.asks {
            self.called = false;
            self.stays(ASKED, now);
        }
        self.asks = asks;
    }

    /// The voice says its name.
    pub fn says_its_name(&mut self, now: Instant) {
        self.own = Some(now + ECHO);
    }

    /// Whether its name may be its own voice's.
    pub fn may_be_its_voice(&self, now: Instant) -> bool {
        self.own.is_some_and(|until| now < until)
    }

    /// Whether they need not say its name.
    pub fn is_awake(&self, now: Instant) -> bool {
        self.heard || self.until.is_some_and(|until| now < until)
    }

    /// When it dozes, if nothing more is said.
    pub fn due(&self, now: Instant) -> Option<Instant> {
        self.until.into_iter().chain(self.own).filter(|until| *until > now).min()
    }

    fn stays(&mut self, lasting: Duration, now: Instant) {
        self.until = self.until.max(Some(now + lasting));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named() -> (Attention, Instant) {
        let mut attention = Attention::default();
        attention.is_named(true);
        (attention, Instant::now())
    }

    fn said(text: &str) -> Heard {
        Heard::Said { text: text.into(), deciphered_in: Duration::ZERO }
    }

    fn after(from: Instant, seconds: f32) -> Instant {
        from + Duration::from_secs_f32(seconds)
    }

    #[test]
    fn it_is_called_each_time() {
        let (mut attention, now) = named();
        assert!(!attention.is_awake(now));
        attention.heard(&Heard::Started, now);
        // However long they speak.
        assert!(attention.is_awake(after(now, 60.)));
        attention.heard(&said("Open it."), after(now, 60.));
        assert!(attention.was_called());
        assert!(!attention.is_awake(after(now, 60.)), "what they say next is for the others");
        attention.goes(false, after(now, 63.));
        assert!(!attention.is_awake(after(now, 63.)));
        assert_eq!(attention.due(after(now, 63.)), None);
    }

    #[test]
    fn called_by_its_name_alone_it_waits_for_what_they_want() {
        let (mut attention, now) = named();
        attention.heard(&Heard::Started, now);
        attention.heard(&said(""), now);
        assert!(attention.is_awake(after(now, 7.)));
        assert_eq!(attention.due(now), Some(after(now, 8.)));
        assert!(!attention.is_awake(after(now, 8.)));
        attention.heard(&Heard::Started, after(now, 7.));
        attention.heard(&said("Open it."), after(now, 9.));
        assert!(attention.was_called() && !attention.was_called());
        assert!(!attention.is_awake(after(now, 9.)));
    }

    #[test]
    fn who_is_asked_something_has_time_to_answer() {
        let (mut attention, now) = named();
        attention.goes(true, now);
        assert!(attention.is_awake(after(now, 19.)) && !attention.is_awake(after(now, 20.)));
        // A cough leaves them as long.
        attention.heard(&Heard::Started, after(now, 5.));
        attention.heard(&said(""), after(now, 6.));
        assert!(attention.is_awake(after(now, 19.)) && !attention.is_awake(after(now, 20.)));
        // They said something, and not its name: the next isn't for it.
        attention.heard(&Heard::Started, after(now, 7.));
        attention.heard(&said("The blue one."), after(now, 8.));
        assert!(!attention.was_called() && !attention.is_awake(after(now, 8.)));
        // The question is still there, and wakes it no more.
        attention.goes(true, after(now, 9.));
        assert!(!attention.is_awake(after(now, 9.)));
        attention.goes(false, after(now, 10.));
        attention.goes(true, after(now, 11.));
        assert!(attention.is_awake(after(now, 30.)));
    }

    #[test]
    fn what_was_said_before_it_went_by_its_name_doesnt_keep_it_awake() {
        let (mut attention, now) = (Attention::default(), Instant::now());
        attention.goes(true, now);
        attention.heard(&Heard::Started, now);
        attention.heard(&said(""), now);
        assert!(!attention.was_called(), "it had no need to be");
        attention.is_named(true);
        assert!(!attention.is_awake(now));
        attention.goes(true, now);
        assert!(!attention.is_awake(now));
    }

    #[test]
    fn its_own_voice_doesnt_call_it() {
        let (mut attention, now) = named();
        assert!(!attention.may_be_its_voice(now));
        attention.says_its_name(now);
        assert!(attention.may_be_its_voice(after(now, 0.9)));
        assert_eq!(attention.due(now), Some(after(now, 1.)));
        assert!(!attention.may_be_its_voice(after(now, 1.)));
        assert!(!attention.is_awake(now));
    }
}
