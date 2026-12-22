//! The words in what is heard, found on a thread of their own while the user
//! speaks: what they say can be shown as they go, and is known by the time
//! they are taken to be done.

use crate::{
    hearing::RATE,
    models::{Model, Models},
};
use sherpa_onnx::{
    OfflineModelConfig, OfflineRecognizer, OfflineRecognizerConfig, OfflineTransducerModelConfig,
};
use std::{
    io,
    sync::mpsc::{Receiver, Sender, channel},
    time::{Duration, Instant},
};

/// The sound that comes between two looks at what is being said.
const EVERY: Duration = Duration::from_millis(400);
/// What is heard at once at most: past it, what was said before a pause is
/// taken as it was understood then, for the end not to take longer and longer.
const LONG: Duration = Duration::from_secs(12);

/// Less than this is no word.
const SHORT: Duration = Duration::from_millis(100);

/// The samples in what lasts `lasting`.
pub(crate) fn samples(lasting: Duration) -> usize {
    (lasting.as_secs_f64() * f64::from(RATE)) as usize
}

pub(crate) fn worded(text: &str) -> bool {
    text.chars().any(char::is_alphanumeric)
}

/// Finds the words in a sound, whatever the language.
pub struct Recogniser(OfflineRecognizer);

impl Recogniser {
    pub fn load(models: &Models) -> Option<Self> {
        // The engine ends the program when a file isn't there.
        if !models.has(Model::Recogniser) {
            return None;
        }
        let file = |name| models.file(Model::Recogniser, name);
        let recogniser = Self(OfflineRecognizer::create(&OfflineRecognizerConfig {
            model_config: OfflineModelConfig {
                transducer: OfflineTransducerModelConfig {
                    encoder: file("encoder.int8.onnx"),
                    decoder: file("decoder.int8.onnx"),
                    joiner: file("joiner.int8.onnx"),
                },
                tokens: file("tokens.txt"),
                model_type: Some("nemo_transducer".into()),
                num_threads: threads(),
                ..Default::default()
            },
            decoding_method: Some("greedy_search".into()),
            ..Default::default()
        })?);
        // The first sound takes longer than those after it.
        recogniser.decipher(&vec![0.0; RATE as usize]);
        Some(recogniser)
    }

    /// The words in `sound`, at [`RATE`].
    pub fn decipher(&self, sound: &[f32]) -> String {
        // The engine ends the program when it is given next to nothing.
        if sound.len() < samples(SHORT) {
            return String::new();
        }
        let stream = self.0.create_stream();
        // All of it at once: it takes no more after that.
        stream.accept_waveform(RATE as i32, sound);
        self.0.decode(&stream);
        stream
            .get_result()
            .map(|result| result.text.trim().to_string())
            .unwrap_or_default()
    }
}

/// The threads an engine works on: more than four gain nothing.
fn threads() -> i32 {
    let cores = std::thread::available_parallelism().map_or(4, usize::from);
    (cores / 2).clamp(1, 4) as i32
}

struct Deciphered {
    of: u64,
    text: String,
    took: Duration,
}

/// The thread that deciphers, one sound after the other.
pub(crate) struct Deciphering {
    sounds: Sender<(u64, Vec<f32>)>,
    texts: Receiver<Deciphered>,
    last: u64,
}

impl Deciphering {
    pub fn start(decipher: impl Fn(&[f32]) -> String + Send + 'static) -> io::Result<Self> {
        let (sounds, asked) = channel::<(u64, Vec<f32>)>();
        let (told, texts) = channel();
        std::thread::Builder::new()
            .name("deciphering".into())
            .spawn(move || {
                while let Ok((of, sound)) = asked.recv() {
                    let at = Instant::now();
                    let text = decipher(&sound);
                    let took = at.elapsed();
                    if told.send(Deciphered { of, text, took }).is_err() {
                        break;
                    }
                }
            })?;
        Ok(Self {
            sounds,
            texts,
            last: 0,
        })
    }

    fn ask(&mut self, sound: Vec<f32>) -> u64 {
        self.last += 1;
        let _ = self.sounds.send((self.last, sound));
        self.last
    }

    /// Waits for the text of the sound `of`.
    fn wait(&self, of: u64) -> String {
        while let Ok(text) = self.texts.recv() {
            if text.of == of {
                return text.text;
            }
        }
        String::new()
    }
}

/// What a sound was given to be deciphered for.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Why {
    /// To show what comes after the last pause.
    Glance,
    /// The user stopped, maybe for good: all of what they said, up to there.
    Pause { upto: usize },
}

/// What the user is saying.
#[derive(Default)]
pub(crate) struct Saying {
    /// All that is heard of them, but for what is `settled`.
    sound: Vec<f32>,
    settled: String,
    /// What was understood of `sound` at the last pause, and how much of it
    /// that was.
    paused: (usize, String),
    asked: Vec<(u64, Why)>,
    /// How much of `sound` had come at the last look.
    looked: usize,
    /// The computer is left alone until then.
    rest: Option<Instant>,
    /// Whether they spoke since the last pause.
    spoke: bool,
    partly: String,
}

impl Saying {
    pub fn new(before: Vec<f32>) -> Self {
        Self {
            sound: before,
            spoke: true,
            ..Self::default()
        }
    }

    /// Takes in more `sound`, `voiced` when they speak in it. `pausing` when
    /// they have been silent long enough to be done, or soon to be. Says what
    /// they said so far, when more of it is known.
    pub fn hear(
        &mut self,
        sound: &[f32],
        voiced: bool,
        pausing: bool,
        deciphering: &mut Deciphering,
    ) -> Option<String> {
        self.sound.extend(sound);
        self.spoke |= voiced;
        let before = self.partly.clone();
        while let Ok(text) = deciphering.texts.try_recv() {
            self.deciphered(text);
        }
        if pausing && self.spoke {
            self.pause(deciphering);
        } else if voiced
            && self.asked.is_empty()
            && self.sound.len() >= self.looked + samples(EVERY)
            && self.rest.is_none_or(|until| Instant::now() >= until)
        {
            self.looked = self.sound.len();
            let new = self.sound[self.paused.0..].to_vec();
            self.asked.push((deciphering.ask(new), Why::Glance));
        }
        (self.partly != before).then(|| self.partly.clone())
    }

    /// Has all of it deciphered, for the end to be known if this is it.
    fn pause(&mut self, deciphering: &mut Deciphering) -> u64 {
        self.spoke = false;
        self.looked = self.sound.len();
        let upto = self.sound.len();
        let asked = deciphering.ask(self.sound.clone());
        self.asked.push((asked, Why::Pause { upto }));
        asked
    }

    fn deciphered(&mut self, Deciphered { of, text, took }: Deciphered) {
        // Anything else was asked of what someone said before.
        let Some(at) = self.asked.iter().position(|(asked, _)| *asked == of) else {
            return;
        };
        // Two thirds of the time are left to the rest of the computer.
        self.rest = Some(Instant::now() + took * 2);
        match self.asked.remove(at).1 {
            Why::Glance => {
                if worded(&text) {
                    self.partly = joined(&[&self.settled, &self.paused.1, &text]);
                }
            }
            Why::Pause { upto } => {
                if upto >= samples(LONG) && self.asked.is_empty() && worded(&text) {
                    self.settled = joined(&[&self.settled, &text]);
                    self.sound.drain(..upto);
                    self.looked = self.looked.saturating_sub(upto);
                    self.paused = Default::default();
                } else {
                    self.paused = (upto, text);
                }
                let said = joined(&[&self.settled, &self.paused.1]);
                if worded(&said) {
                    self.partly = said;
                }
            }
        }
    }

    /// All they said, now that they are done.
    pub fn end(mut self, deciphering: &mut Deciphering) -> String {
        let last = if self.spoke {
            Some(self.pause(deciphering))
        } else {
            self.asked.last().map(|(asked, _)| *asked)
        };
        while let Some(last) = last
            && let Ok(text) = deciphering.texts.recv()
        {
            let done = text.of == last;
            self.deciphered(text);
            if done {
                break;
            }
        }
        joined(&[&self.settled, &self.paused.1])
    }
}

/// The words of `sound`, waited for.
pub(crate) fn now(sound: Vec<f32>, deciphering: &mut Deciphering) -> String {
    let asked = deciphering.ask(sound);
    deciphering.wait(asked)
}

fn joined(texts: &[&str]) -> String {
    let texts: Vec<&str> = texts.iter().copied().filter(|text| !text.is_empty()).collect();
    texts.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: usize = RATE as usize;

    /// Each second of sound is a word: the number its samples are.
    fn words() -> Deciphering {
        Deciphering::start(|sound| {
            let words: Vec<String> = sound
                .chunks(SECOND)
                .filter(|second| second[0] > 0.0)
                .map(|second| second[0].to_string())
                .collect();
            words.join(" ")
        })
        .expect("a thread")
    }

    fn say(saying: &mut Saying, word: u8, deciphering: &mut Deciphering) {
        saying.hear(&vec![f32::from(word); SECOND], true, false, deciphering);
    }

    fn pause(saying: &mut Saying, deciphering: &mut Deciphering) {
        saying.hear(&vec![0.0; SECOND], false, true, deciphering);
    }

    #[test]
    fn what_is_said_is_known_from_the_pause_that_ends_it() {
        let mut deciphering = words();
        let mut saying = Saying::new(vec![1.0; SECOND]);
        say(&mut saying, 2, &mut deciphering);
        pause(&mut saying, &mut deciphering);
        let asked = deciphering.last;
        assert_eq!(saying.end(&mut deciphering), "1 2");
        assert_eq!(deciphering.last, asked, "nothing is deciphered twice");
    }

    #[test]
    fn a_pause_that_isn_t_the_end_loses_nothing() {
        let mut deciphering = words();
        let mut saying = Saying::new(vec![1.0; SECOND]);
        pause(&mut saying, &mut deciphering);
        say(&mut saying, 3, &mut deciphering);
        // Done with no pause noticed.
        assert_eq!(saying.end(&mut deciphering), "1 3");
    }

    #[test]
    fn a_long_speech_is_taken_a_part_at_a_time() {
        let mut deciphering = words();
        let mut saying = Saying::new(vec![1.0; SECOND]);
        for word in 2..=30 {
            say(&mut saying, word, &mut deciphering);
            if word % 5 == 0 {
                pause(&mut saying, &mut deciphering);
                // As long as it takes for the text to come.
                while !saying.asked.is_empty() {
                    std::thread::sleep(Duration::from_millis(1));
                    saying.hear(&[], false, false, &mut deciphering);
                }
                assert!(saying.sound.len() < 20 * SECOND);
            }
        }
        let all: Vec<String> = (1..=30).map(|word| word.to_string()).collect();
        assert_eq!(saying.partly, all.join(" "));
        assert_eq!(saying.end(&mut deciphering), all.join(" "));
    }

    #[test]
    fn what_was_asked_of_a_turn_before_is_not_said_in_this_one() {
        let mut deciphering = words();
        let mut before = Saying::new(vec![1.0; SECOND]);
        pause(&mut before, &mut deciphering);
        // The microphone is turned off, then on.
        drop(before);
        let mut saying = Saying::new(vec![2.0; SECOND]);
        pause(&mut saying, &mut deciphering);
        assert_eq!(saying.end(&mut deciphering), "2");
    }
}
