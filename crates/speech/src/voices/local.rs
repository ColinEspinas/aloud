//! The voices of this computer: nothing said leaves it.
//!
//! Two engines, each loaded once it is needed: one that speaks both
//! languages, and one that speaks French as in France, from the recording of
//! someone who does.

use super::{Failure, Floor, Manner, Say, Spoken, as_said};
use crate::{
    Language,
    models::{Model, Models},
};
use sherpa_onnx::{
    GenerationConfig, OfflineTts, OfflineTtsConfig, OfflineTtsModelConfig,
    OfflineTtsPocketModelConfig, OfflineTtsSupertonicModelConfig, Wave,
};
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        mpsc::{Sender, channel},
    },
    time::Instant,
};

/// How many voices speak both languages.
pub const SPEAKERS: i32 = 10;
/// The voices of France, by the names of those who recorded them.
pub const FRENCH: [&str; 2] = ["Estelle", "Fabien"];
/// The steps a piece is made in: more sounds better, and starts later.
const STEPS: i32 = 6;
/// The same for the pieces a turn opens with: the user waits for the first,
/// and the second is to be there when it ends.
const OPENING_STEPS: i32 = 4;
const OPENING: u32 = 2;
/// More are slower: measured, with four and with twelve.
const THREADS: i32 = 2;

/// Where the sound goes, as it is made.
type Told = Arc<dyn Fn(Spoken) + Send + Sync>;

/// Starts the voices of `models`: what is said is told to `spoken`.
pub fn start(
    models: Models,
    floor: Floor,
    spoken: impl Fn(Spoken) + Send + 'static,
) -> std::io::Result<Sender<Say>> {
    let (sender, receiver) = channel();
    let spoken = Mutex::new(spoken);
    let spoken: Told = Arc::new(move |told| {
        spoken.lock().unwrap_or_else(|error| error.into_inner())(told);
    });
    std::thread::Builder::new()
        .name("voice".into())
        .spawn(move || {
            let mut voices = Voices {
                models,
                both: None,
                french: None,
            };
            let mut manner = Manner::default();
            // The turn being said, and the pieces of it that were.
            let mut opened = (0, 0);
            while let Ok(say) = receiver.recv() {
                match say {
                    // Loaded before there is something to say.
                    Say::Soon => voices.load(&manner),
                    Say::Manner(to) => {
                        manner = to;
                        voices.load(&manner);
                    }
                    Say::End { turn } => {
                        if floor.has(turn) {
                            spoken(Spoken::Done { turn });
                        }
                    }
                    Say::Piece { turn, text } => {
                        if !floor.has(turn) {
                            continue;
                        }
                        if opened.0 != turn {
                            opened = (turn, 0);
                        }
                        let opens = opened.1 < OPENING;
                        opened.1 += 1;
                        voices.load(&manner);
                        let asked = Instant::now();
                        let text = as_said(&text, manner.language);
                        let said = voices.say(turn, &text, &manner, opens, &floor, &spoken);
                        log::debug!(
                            "voice: {} characters made in {:?}",
                            text.chars().count(),
                            asked.elapsed()
                        );
                        if !said && floor.has(turn) {
                            spoken(Spoken::Failed {
                                turn,
                                why: Failure::Other(
                                    "The voice of this computer couldn't speak.".into(),
                                ),
                            });
                        }
                    }
                }
            }
        })?;
    Ok(sender)
}

/// The engines, as they are loaded.
struct Voices {
    models: Models,
    both: Option<OfflineTts>,
    french: Option<French>,
}

struct French {
    engine: OfflineTts,
    /// What each voice sounds like, and at which rate.
    recorded: Vec<(Vec<f32>, i32)>,
}

impl Voices {
    /// Has the engine of `manner` ready.
    fn load(&mut self, manner: &Manner) {
        if manner.from_france().is_some() && self.models.has(Model::French) {
            if self.french.is_none() {
                self.french = French::load(&self.models);
            }
        } else if self.both.is_none() {
            self.both = both(&self.models);
        }
    }

    /// Says `text`. Whether it could.
    fn say(
        &self,
        turn: u64,
        text: &str,
        manner: &Manner,
        opens: bool,
        floor: &Floor,
        spoken: &Told,
    ) -> bool {
        if let (Some(at), Some(french)) = (manner.from_france(), &self.french) {
            return french.say(turn, text, at, floor, spoken);
        }
        let Some(voice) = &self.both else {
            return false;
        };
        let still = floor.clone();
        let sound = voice.generate_with_config(
            text,
            &GenerationConfig {
                sid: manner.other(),
                speed: manner.speed.clamp(0.5, 2.0),
                num_steps: if opens { OPENING_STEPS } else { STEPS },
                extra: Some(HashMap::from([(
                    "lang".to_string(),
                    serde_json::json!(manner.language.code()),
                )])),
                ..Default::default()
            },
            Some(move |_: &[f32], _: f32| still.has(turn)),
        );
        let Some(sound) = sound else { return false };
        if floor.has(turn) {
            let rate = sound.sample_rate();
            spoken(Spoken::Sound {
                turn,
                rate: rate as u32,
                samples: Trim::new(rate).push(sound.samples()),
            });
        }
        true
    }
}

fn both(models: &Models) -> Option<OfflineTts> {
    // The engine ends the program when a file isn't there.
    if !models.has(Model::Voice) {
        return None;
    }
    let of = |file| models.file(Model::Voice, file);
    let voice = OfflineTts::create(&OfflineTtsConfig {
        model: OfflineTtsModelConfig {
            supertonic: OfflineTtsSupertonicModelConfig {
                duration_predictor: of("duration_predictor.int8.onnx"),
                text_encoder: of("text_encoder.int8.onnx"),
                vector_estimator: of("vector_estimator.int8.onnx"),
                vocoder: of("vocoder.int8.onnx"),
                tts_json: of("tts.json"),
                unicode_indexer: of("unicode_indexer.bin"),
                voice_style: of("voice.bin"),
            },
            num_threads: THREADS,
            ..Default::default()
        },
        ..Default::default()
    });
    match &voice {
        // The first thing an engine makes takes longer: it is one nobody
        // waits for.
        Some(voice) => {
            let config = GenerationConfig {
                num_steps: 1,
                ..Default::default()
            };
            voice.generate_with_config("Hello.", &config, None::<fn(&[f32], f32) -> bool>);
        }
        None => log::warn!("voice: the model couldn't be loaded"),
    }
    voice
}

impl French {
    fn load(models: &Models) -> Option<Self> {
        let of = |file: &str| models.file(Model::French, file);
        let recorded = FRENCH
            .iter()
            .map(|name| {
                let wave = Wave::read(&of(&format!("voices/{}.wav", name.to_lowercase()))?)?;
                Some((wave.samples().to_vec(), wave.sample_rate()))
            })
            .collect::<Option<Vec<_>>>()?;
        let engine = OfflineTts::create(&OfflineTtsConfig {
            model: OfflineTtsModelConfig {
                pocket: OfflineTtsPocketModelConfig {
                    lm_main: of("lm_main.int8.onnx"),
                    lm_flow: of("lm_flow.int8.onnx"),
                    encoder: of("encoder.onnx"),
                    decoder: of("decoder.onnx"),
                    text_conditioner: of("text_conditioner.onnx"),
                    vocab_json: of("vocab.json"),
                    token_scores_json: of("token_scores.json"),
                    // What a voice sounds like is worked out once.
                    voice_embedding_cache_capacity: FRENCH.len() as i32,
                },
                num_threads: THREADS,
                ..Default::default()
            },
            ..Default::default()
        });
        let Some(engine) = engine else {
            log::warn!("voice: the French model couldn't be loaded");
            return None;
        };
        let french = Self { engine, recorded };
        // The first thing takes longer, and so does each voice's.
        for at in 0..FRENCH.len() {
            french
                .engine
                .generate_with_config("Oui.", &french.how(at), None::<fn(&[f32], f32) -> bool>);
        }
        Some(french)
    }

    fn how(&self, at: usize) -> GenerationConfig {
        let (sound, rate) = &self.recorded[at];
        GenerationConfig {
            reference_audio: Some(sound.clone()),
            reference_sample_rate: *rate,
            extra: Some(HashMap::from([
                // As its makers recommend for French.
                ("temperature".to_string(), serde_json::json!(0.3)),
                // The same sentence is always said the same.
                ("seed".to_string(), serde_json::json!(7)),
                // Of 80 ms each: the sound is told as soon as there are some.
                ("chunk_size".to_string(), serde_json::json!(5)),
            ])),
            ..Default::default()
        }
    }

    fn say(&self, turn: u64, text: &str, at: usize, floor: &Floor, spoken: &Told) -> bool {
        let text = as_read(text);
        if text.is_empty() {
            return true;
        }
        let rate = self.engine.sample_rate();
        let (still, told) = (floor.clone(), spoken.clone());
        let mut trim = Trim::new(rate);
        self.engine
            .generate_with_config(
                &text,
                &self.how(at),
                Some(move |samples: &[f32], _: f32| {
                    if !still.has(turn) {
                        return false;
                    }
                    let samples = trim.push(samples);
                    if !samples.is_empty() {
                        told(Spoken::Sound {
                            turn,
                            rate: rate as u32,
                            samples,
                        });
                    }
                    true
                }),
            )
            .is_some()
    }
}

/// `text` as the French model was taught to read: without the signs it
/// never saw, and with an end.
fn as_read(text: &str) -> String {
    let mut read = String::with_capacity(text.len() + 1);
    for letter in text.trim().chars() {
        match letter {
            '"' | '“' | '”' | '„' | '«' | '»' | '(' | ')' | '[' | ']' | '*' | '`' => {}
            '’' | '‘' => read.push('\''),
            ':' | ';' | '–' | '—' => {
                // The space before it goes, as before a comma.
                read.truncate(read.trim_end().len());
                read.push(',');
            }
            letter if letter.is_whitespace() => {
                if !read.ends_with(' ') {
                    read.push(' ');
                }
            }
            letter => read.push(letter),
        }
    }
    let read = read.trim().trim_end_matches(',').trim_end();
    let Some(first) = read.chars().find(|letter| letter.is_alphanumeric()) else {
        return String::new();
    };
    let mut read = read.to_string();
    if first.is_lowercase()
        && let Some(at) = read.find(first)
    {
        read.replace_range(at..at + first.len_utf8(), &first.to_uppercase().to_string());
    }
    if !read.ends_with(['.', '!', '?', '…']) {
        read.push('.');
    }
    read
}

/// Takes the silence off what is said as it is made: that before the first
/// word, which would be waited through, and all but a little of that after
/// the last.
struct Trim {
    rate: usize,
    begun: bool,
    /// What may be the silence of the end.
    held: Vec<f32>,
}

impl Trim {
    const QUIET: f32 = 0.01;

    fn new(rate: i32) -> Self {
        Self {
            rate: rate.max(1) as usize,
            begun: false,
            held: Vec::new(),
        }
    }

    /// What can be played of all that was made so far.
    fn push(&mut self, samples: &[f32]) -> Vec<f32> {
        self.held.extend_from_slice(samples);
        let loud = |sample: &f32| sample.abs() > Self::QUIET;
        let (Some(first), Some(last)) = (
            self.held.iter().position(loud),
            self.held.iter().rposition(loud),
        ) else {
            if !self.begun {
                // The word may begin softly.
                let kept = self.held.len().min(self.rate / 100);
                self.held.drain(..self.held.len() - kept);
            }
            return Vec::new();
        };
        let mut end = (last + self.rate * 12 / 100).min(self.held.len());
        if !self.begun {
            self.begun = true;
            let start = first.saturating_sub(self.rate / 100);
            self.held.drain(..start);
            end -= start;
        }
        self.held.drain(..end).collect()
    }
}

/// Whether a voice for `language` is on this computer.
pub fn speaks(models: &Models, language: Language) -> bool {
    models.has(Model::Voice) || language == Language::French && models.has(Model::French)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_silence_around_what_is_said_is_cut() {
        let mut samples = vec![0.0; 1000];
        samples.extend([0.5; 100]);
        samples.extend([0.0; 1000]);
        assert_eq!(Trim::new(1000).push(&samples).len(), 10 + 99 + 120);
        assert!(Trim::new(1000).push(&[0.0; 50]).is_empty());
    }

    #[test]
    fn a_pause_in_what_is_said_stays_as_it_comes() {
        let mut trim = Trim::new(1000);
        assert!(trim.push(&[0.0; 500]).is_empty());
        assert_eq!(trim.push(&[0.5; 100]).len(), 110);
        // Longer than what is left at the end: told with the next word.
        assert!(trim.push(&[0.0; 300]).is_empty());
        assert_eq!(trim.push(&[0.5; 100]).len(), 400);
        assert!(trim.push(&[0.0; 1000]).is_empty());
    }

    #[test]
    fn french_is_read_without_the_signs_the_model_never_saw() {
        assert_eq!(
            as_read("voilà : « Réglages » est ouvert"),
            "Voilà, Réglages est ouvert."
        );
        assert_eq!(as_read("C’est fait !"), "C'est fait !");
        assert_eq!(as_read("Ensuite,"), "Ensuite.");
        assert_eq!(as_read("« »"), "");
    }

    #[test]
    fn each_language_keeps_its_voice() {
        let mut manner = Manner {
            speaker: 3,
            in_french: 1,
            ..Manner::default()
        };
        assert_eq!((manner.from_france(), manner.other()), (None, 3));
        manner.language = Language::French;
        assert_eq!(manner.from_france(), Some(1));
        manner.in_french = 2 + 7;
        assert_eq!((manner.from_france(), manner.other()), (None, 7));
    }
}
