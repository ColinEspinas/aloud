//! Whose turn it is to speak, from whether the user is heard at each
//! moment. No sound and no time of its own: tested as it is.

use crate::ending::Ending;
use std::time::Duration;

/// How turns are taken.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Patience {
    /// The silence after which the user is taken to be done, when what they
    /// said is a whole sentence.
    pub silence: Duration,
    /// What is waited more when it is one, and nothing shorter was asked for.
    pub whole: Duration,
    /// What is waited more when it may be only the beginning of one, and
    /// when it is: see [`Ending`](crate::ending::Ending).
    pub open: Duration,
    pub hanging: Duration,
    /// How long a sound lasts before it is the user speaking.
    pub start: Duration,
    /// The same, while the voice speaks: longer, for a cough or what is
    /// left of the voice in the microphone not to cut it.
    pub interrupt: Duration,
}

impl Patience {
    /// What is waited, past the usual silence, for the rest of what ends so.
    pub fn more(&self, ending: Ending) -> Duration {
        match ending {
            Ending::Answer => Duration::ZERO,
            Ending::Whole => self.whole,
            Ending::Open => self.open,
            Ending::Hanging => self.hanging,
        }
    }
}

impl Patience {
    /// The same, while the user is asked something: a yes or a no is over
    /// after `silence`, and heard over the voice that still asks. Anything
    /// else is waited for as usual.
    pub fn asked(self, silence: Duration) -> Self {
        let silence = silence.min(self.silence);
        let more = self.silence - silence;
        Self {
            silence,
            whole: self.whole.saturating_add(more),
            open: self.open.saturating_add(more),
            hanging: self.hanging.saturating_add(more),
            // Unless it isn't to be interrupted at all.
            interrupt: if self.interrupt == Duration::MAX { Duration::MAX } else { self.interrupt.min(BRIEF) },
            ..self
        }
    }
}

/// How long a "yes" lasts at the least, over the voice.
const BRIEF: Duration = Duration::from_millis(120);

impl Default for Patience {
    fn default() -> Self {
        Self {
            silence: Duration::from_millis(400),
            whole: Duration::ZERO,
            open: Duration::from_millis(900),
            hanging: Duration::from_millis(1600),
            start: Duration::from_millis(60),
            interrupt: Duration::from_millis(190),
        }
    }
}

/// What changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn {
    /// The user speaks.
    Started,
    /// The user is done.
    Ended,
}

/// Follows the user's turns.
#[derive(Debug, Default)]
pub struct Turns {
    speaking: bool,
    heard: Duration,
    silent: Duration,
    /// How much longer than usual they are waited for, once they have been
    /// silent for as long as usual.
    more: Option<Duration>,
}

impl Turns {
    /// Whether the user has the floor.
    pub fn speaking(&self) -> bool {
        self.speaking
    }

    /// How long nothing has been heard of them.
    pub fn silent(&self) -> Duration {
        self.silent
    }

    /// The user has the floor, whether they are heard yet or not.
    pub fn begins(&mut self) {
        self.speaking = true;
        self.more = None;
    }

    /// Forgets the turn under way.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Takes in the next `lasting` of sound: `voiced` when speech is heard
    /// in it, `answering` when the voice is speaking. `ending` says how what
    /// they said so far ends: it is asked once in each silence that lasts.
    pub fn hear(
        &mut self,
        voiced: bool,
        lasting: Duration,
        answering: bool,
        patience: &Patience,
        ending: impl FnOnce() -> Ending,
    ) -> Option<Turn> {
        if voiced {
            self.heard += lasting;
            self.silent = Duration::ZERO;
            self.more = None;
        } else {
            self.silent += lasting;
        }
        if self.speaking {
            if self.silent < patience.silence {
                return None;
            }
            let more = *self.more.get_or_insert_with(|| patience.more(ending()));
            if self.silent < patience.silence.saturating_add(more) {
                return None;
            }
            self.reset();
            return Some(Turn::Ended);
        }
        // Between two sounds, a moment of silence is part of a word.
        if self.silent > Duration::from_millis(100) {
            self.heard = Duration::ZERO;
        }
        let enough = if answering {
            patience.interrupt
        } else {
            patience.start
        };
        if voiced && self.heard >= enough {
            self.speaking = true;
            return Some(Turn::Started);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: Duration = Duration::from_millis(32);

    /// What `turns` makes of `frames`: `#` voiced, `.` not.
    fn follow(turns: &mut Turns, frames: &str, answering: bool) -> Vec<(usize, Turn)> {
        follow_to(turns, frames, answering, Ending::Whole)
    }

    fn follow_to(
        turns: &mut Turns,
        frames: &str,
        answering: bool,
        ending: Ending,
    ) -> Vec<(usize, Turn)> {
        frames
            .chars()
            .enumerate()
            .filter_map(|(at, frame)| {
                turns
                    .hear(frame == '#', FRAME, answering, &Patience::default(), || ending)
                    .map(|turn| (at, turn))
            })
            .collect()
    }

    #[test]
    fn a_turn_starts_with_speech_and_ends_with_silence() {
        let heard = follow(&mut Turns::default(), "..#####..............", false);
        assert_eq!(heard, [(3, Turn::Started), (19, Turn::Ended)]);
    }

    #[test]
    fn a_pause_in_a_sentence_doesn_t_end_it() {
        let mut turns = Turns::default();
        assert_eq!(
            follow(&mut turns, "####.........####", false),
            [(1, Turn::Started)]
        );
        assert!(turns.speaking());
    }

    #[test]
    fn who_is_in_the_middle_of_a_sentence_is_waited_for() {
        // 1.3 s and 2 s, of 32 ms each.
        for (ending, silence) in [(Ending::Open, 41), (Ending::Hanging, 63)] {
            let mut turns = Turns::default();
            let frames = format!("####{}##", ".".repeat(silence - 1));
            let heard = follow_to(&mut turns, &frames, false, ending);
            assert_eq!(heard, [(1, Turn::Started)], "{ending:?}");
            // They went on: that they are waited for is asked again.
            let heard = follow(&mut turns, ".............", false);
            assert_eq!(heard, [(12, Turn::Ended)]);
            let mut turns = Turns::default();
            let frames = format!("####{}", ".".repeat(silence));
            let heard = follow_to(&mut turns, &frames, false, ending);
            assert_eq!(heard, [(1, Turn::Started), (3 + silence, Turn::Ended)]);
        }
    }

    #[test]
    fn a_yes_to_what_is_asked_is_over_sooner_and_nothing_else_is() {
        let asked = Patience::default().asked(Duration::from_millis(250));
        for (ending, silence) in [(Ending::Answer, 256), (Ending::Whole, 416), (Ending::Open, 1312)] {
            let mut turns = Turns::default();
            turns.begins();
            let over = (1..100).find(|_| turns.hear(false, FRAME, false, &asked, || ending).is_some());
            assert_eq!(over, Some(silence / 32), "{ending:?}");
        }
        // Over the voice, a short one is heard.
        let starts = |patience: &Patience| {
            let mut turns = Turns::default();
            (0..4).any(|_| turns.hear(true, FRAME, true, patience, || Ending::Whole).is_some())
        };
        assert!(starts(&asked) && !starts(&Patience::default()));
        // But by whom wants the voice not to be cut.
        let never = Patience { interrupt: Duration::MAX, ..Patience::default() };
        assert!(!starts(&never.asked(Duration::from_millis(250))));
        // Who is patient with them still is.
        assert_eq!(never.asked(Duration::MAX).silence, never.silence);
    }

    #[test]
    fn a_click_is_not_speech() {
        assert!(follow(&mut Turns::default(), "#.....#.....#....", false).is_empty());
    }

    #[test]
    fn the_voice_is_cut_by_speech_that_lasts_not_by_a_cough() {
        assert!(follow(&mut Turns::default(), "####......####.....", true).is_empty());
        assert_eq!(
            follow(&mut Turns::default(), "########", true),
            [(5, Turn::Started)]
        );
    }
}
