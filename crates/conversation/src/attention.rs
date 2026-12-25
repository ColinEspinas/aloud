//! Whether what is said near it is for it, when it is to be called by its
//! name: called, it stays awake as long as a conversation goes on, then
//! dozes. No sound and no clock of its own.

use crate::talk::worded;
use speech::hearing::Heard;
use std::time::{Duration, Instant};

/// How long it stays awake for more, once they or it said something.
const AWAKE: Duration = Duration::from_secs(8);
/// The same once it asked them something: they may think.
const ASKED: Duration = Duration::from_secs(20);
/// How long its own voice may still be in the microphone.
const ECHO: Duration = Duration::from_secs(1);

#[derive(Debug, Default)]
pub struct Attention {
    /// Until when it needs no name.
    until: Option<Instant>,
    /// They are speaking to it, and whether they called it to.
    heard: Option<bool>,
    /// It is answering or at work, and it asks them something.
    busy: bool,
    asks: bool,
    /// Until when its name may be heard from its own voice.
    own: Option<Instant>,
    /// Others are in the room, and talk to one another.
    among: bool,
}

impl Attention {
    /// Whether others are in the room: once it has answered, what is said next
    /// is for them. Only its name alone, or a question of its own, keeps it
    /// awake.
    pub fn among(&mut self, others: bool) {
        if others && !self.among {
            self.until = None;
        }
        self.among = others;
    }

    /// Takes in what was heard: nothing is told of what isn't for it.
    pub fn heard(&mut self, heard: &Heard, now: Instant) {
        match heard {
            Heard::Started => self.heard = Some(!self.is_awake(now)),
            // Its name alone wakes it, a noise doesn't keep it awake.
            Heard::Said { text, .. } => {
                let called = self.heard.take().unwrap_or_default();
                if called && !(self.among && worded(text)) || worded(text) && !self.among {
                    self.stays(AWAKE, now);
                }
            }
            _ => {}
        }
    }

    /// Takes in whether it is `busy`, and whether it `asks` them something.
    pub fn goes(&mut self, busy: bool, asks: bool, now: Instant) {
        if asks && !self.asks || self.busy && !busy && (asks || !self.among) {
            self.stays(if asks { ASKED } else { AWAKE }, now);
        }
        self.busy = busy;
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
        self.heard.is_some() || self.until.is_some_and(|until| now < until)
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

    fn said(text: &str) -> Heard {
        Heard::Said { text: text.into(), deciphered_in: Duration::ZERO }
    }

    fn after(from: Instant, seconds: f32) -> Instant {
        from + Duration::from_secs_f32(seconds)
    }

    #[test]
    fn called_it_stays_awake_for_what_follows_then_dozes() {
        let (mut attention, now) = (Attention::default(), Instant::now());
        assert!(!attention.is_awake(now));
        attention.heard(&Heard::Started, now);
        // However long they speak.
        assert!(attention.is_awake(after(now, 60.)));
        attention.heard(&said("Open it."), after(now, 60.));
        attention.goes(true, false, after(now, 60.));
        assert!(attention.is_awake(after(now, 67.)));
        // It answers at length: who speaks over it says its name.
        assert!(!attention.is_awake(after(now, 69.)));
        attention.goes(false, false, after(now, 90.));
        assert_eq!(attention.due(after(now, 90.)), Some(after(now, 98.)));
        assert!(attention.is_awake(after(now, 97.)));
        assert!(!attention.is_awake(after(now, 98.)));
        assert_eq!(attention.due(after(now, 98.)), None);
    }

    #[test]
    fn its_name_alone_wakes_it_and_a_noise_doesnt_keep_it_awake() {
        let (mut attention, now) = (Attention::default(), Instant::now());
        attention.heard(&Heard::Started, now);
        attention.heard(&said(""), now);
        assert!(attention.is_awake(after(now, 7.)));
        // A cough while it is awake.
        attention.heard(&Heard::Started, after(now, 7.));
        attention.heard(&said(""), after(now, 7.5));
        assert!(!attention.is_awake(after(now, 8.)));
    }

    #[test]
    fn who_is_asked_something_has_time_to_answer() {
        let (mut attention, now) = (Attention::default(), Instant::now());
        // A question before a step, in the middle of its work.
        attention.goes(true, false, now);
        attention.goes(true, true, after(now, 40.));
        assert!(attention.is_awake(after(now, 59.)));
        assert!(!attention.is_awake(after(now, 61.)));
        // One that ends what it says.
        attention.goes(false, true, after(now, 100.));
        assert!(attention.is_awake(after(now, 119.)));
    }

    #[test]
    fn among_others_it_is_called_each_time() {
        let (mut attention, now) = (Attention::default(), Instant::now());
        attention.heard(&said("Take notes."), now);
        attention.among(true);
        assert!(!attention.is_awake(now), "what they say next is for the others");
        attention.heard(&Heard::Started, now);
        assert!(attention.is_awake(now));
        attention.heard(&said("What did Lina say?"), after(now, 2.));
        attention.goes(true, false, after(now, 2.));
        attention.goes(false, false, after(now, 5.));
        assert!(!attention.is_awake(after(now, 5.)));
        // Called by its name alone, it waits for what they want.
        attention.heard(&Heard::Started, after(now, 10.));
        attention.heard(&said(""), after(now, 11.));
        assert!(attention.is_awake(after(now, 18.)) && !attention.is_awake(after(now, 19.)));
        // And for the answer to what it asks.
        attention.goes(false, true, after(now, 30.));
        assert!(attention.is_awake(after(now, 49.)));
    }

    #[test]
    fn its_own_voice_doesnt_call_it() {
        let (mut attention, now) = (Attention::default(), Instant::now());
        assert!(!attention.may_be_its_voice(now));
        attention.says_its_name(now);
        assert!(attention.may_be_its_voice(after(now, 0.9)));
        assert_eq!(attention.due(now), Some(after(now, 1.)));
        assert!(!attention.may_be_its_voice(after(now, 1.)));
        assert!(!attention.is_awake(now));
    }
}
