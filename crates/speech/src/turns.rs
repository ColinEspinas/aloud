//! Whose turn it is to speak, from whether the user is heard at each
//! moment. No sound and no time of its own: tested as it is.

use std::time::Duration;

/// How turns are taken.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Patience {
    /// The silence after which the user is taken to be done.
    pub silence: Duration,
    /// How long a sound lasts before it is the user speaking.
    pub start: Duration,
    /// The same, while the voice speaks: longer, for a cough or what is
    /// left of the voice in the microphone not to cut it.
    pub interrupt: Duration,
}

impl Default for Patience {
    fn default() -> Self {
        Self {
            silence: Duration::from_millis(400),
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

    /// Forgets the turn under way.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Takes in the next `lasting` of sound: `voiced` when speech is heard
    /// in it, `answering` when the voice is speaking.
    pub fn hear(
        &mut self,
        voiced: bool,
        lasting: Duration,
        answering: bool,
        patience: &Patience,
    ) -> Option<Turn> {
        if voiced {
            self.heard += lasting;
            self.silent = Duration::ZERO;
        } else {
            self.silent += lasting;
        }
        if self.speaking {
            if self.silent >= patience.silence {
                self.reset();
                return Some(Turn::Ended);
            }
            return None;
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
        frames
            .chars()
            .enumerate()
            .filter_map(|(at, frame)| {
                turns
                    .hear(frame == '#', FRAME, answering, &Patience::default())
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
