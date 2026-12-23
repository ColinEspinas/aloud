//! The voices of this computer: nothing said leaves it.
//!
//! Two engines, each loaded once it is needed: one that speaks both
//! languages, and one that speaks French as in France, from the recording of
//! someone who does.

use super::{Failure, Floor, Manner, Say, Spoken, as_said, trim::Trim};
use crate::{
    Language, ahead,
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
        mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel},
    },
    time::{Duration, Instant},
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
/// How long an engine that isn't needed is kept, for it not to be loaded
/// again at once: the French one takes a gigabyte and a half.
const KEPT: Duration = Duration::from_secs(30);
/// Who speaks for each of [`FRENCH`] until the French engine is loaded: of
/// the voices that speak both languages, one of the same kind.
const MEANWHILE: [i32; FRENCH.len()] = [0, 6];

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
            ahead::of_the_rest();
            let mut voices = Voices {
                models,
                held: Held::default(),
            };
            let mut manner = Manner::default();
            // The turn being said, and the pieces of it that were.
            let mut opened = (0, 0);
            // Whether another voice speaks.
            let mut rests = false;
            loop {
                let needed = (!rests).then(|| voices.engine(&manner));
                let say = if voices.held.beyond(needed) {
                    receiver.recv_timeout(KEPT)
                } else {
                    receiver.recv().map_err(|_| RecvTimeoutError::Disconnected)
                };
                match say {
                    Err(RecvTimeoutError::Disconnected) => break,
                    Err(RecvTimeoutError::Timeout) => {
                        voices.held.let_go(needed);
                        log::debug!("voice: what isn't needed was let go of");
                    }
                    Ok(Say::Rest) => rests = true,
                    // Loaded before there is something to say.
                    Ok(Say::Soon) => {
                        rests = false;
                        voices.load(&manner);
                    }
                    Ok(Say::Manner(to)) => {
                        manner = to;
                        if !rests {
                            voices.load(&manner);
                        }
                    }
                    Ok(Say::End { turn }) => {
                        if floor.has(turn) {
                            spoken(Spoken::Done { turn });
                        }
                    }
                    Ok(Say::Piece { turn, text }) => {
                        if !floor.has(turn) {
                            continue;
                        }
                        rests = false;
                        let asked = Instant::now();
                        voices.load(&manner);
                        if opened.0 != turn {
                            opened = (turn, 0);
                            voices.begin();
                        }
                        let opens = opened.1 < OPENING;
                        opened.1 += 1;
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

/// The two engines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Engine {
    Both,
    French,
}

/// What is loaded of them.
struct Held<B, F> {
    both: Option<B>,
    french: Option<F>,
    /// The French one, being loaded.
    coming: Option<Receiver<Option<F>>>,
    /// The other speaks until the end of the turn: the French one wasn't
    /// there when it began.
    meanwhile: bool,
}

impl<B, F> Default for Held<B, F> {
    fn default() -> Self {
        Self {
            both: None,
            french: None,
            coming: None,
            meanwhile: false,
        }
    }
}

impl<B, F> Held<B, F> {
    /// Whether something is loaded besides what is `needed`.
    fn beyond(&self, needed: Option<Engine>) -> bool {
        self.both.is_some() && needed != Some(Engine::Both)
            || (self.french.is_some() || self.coming.is_some()) && needed != Some(Engine::French)
    }

    fn let_go(&mut self, needed: Option<Engine>) {
        self.arrive(false);
        // Until the French one is there, the other speaks for it.
        let alone = needed.is_none() || self.french.is_some();
        if needed != Some(Engine::Both) && alone {
            self.both = None;
            self.meanwhile = false;
        }
        if needed != Some(Engine::French) {
            self.french = None;
            self.coming = None;
        }
    }

    /// Takes the French one if it was loaded meanwhile, or once it is.
    fn arrive(&mut self, waits: bool) {
        let Some(coming) = &self.coming else { return };
        let french = if waits {
            coming.recv().ok().flatten()
        } else {
            match coming.try_recv() {
                Err(TryRecvError::Empty) => return,
                come => come.ok().flatten(),
            }
        };
        self.french = french;
        self.coming = None;
    }
}

struct Voices {
    models: Models,
    held: Held<OfflineTts, French>,
}

struct French {
    engine: OfflineTts,
    /// What each voice sounds like, and at which rate.
    recorded: Vec<(Vec<f32>, i32)>,
    /// Those it spoke with: the first time takes longer.
    known: [bool; FRENCH.len()],
}

impl Voices {
    fn engine(&self, manner: &Manner) -> Engine {
        if manner.from_france().is_some() && self.models.has(Model::French) {
            Engine::French
        } else {
            Engine::Both
        }
    }

    /// Has the engine of `manner` ready, or on its way: the French one takes
    /// seconds, and another can speak meanwhile.
    fn load(&mut self, manner: &Manner) {
        let at = match manner.from_france() {
            Some(at) if self.engine(manner) == Engine::French => at,
            _ => {
                if self.held.both.is_none() {
                    self.held.both = both(&self.models);
                }
                return;
            }
        };
        self.held.arrive(false);
        if let Some(french) = &mut self.held.french {
            french.know(at);
        } else if self.held.coming.is_none() {
            let (sender, coming) = channel();
            let models = self.models.clone();
            let loading = std::thread::Builder::new().name("french voice".into()).spawn(move || {
                ahead::of_the_rest();
                let _ = sender.send(French::load(&models, at));
            });
            match loading {
                Ok(_) => self.held.coming = Some(coming),
                Err(error) => log::warn!("voice: {error}"),
            }
        }
    }

    /// A turn is about to be said: one voice says it from its start to its
    /// end.
    fn begin(&mut self) {
        self.held.arrive(false);
        self.held.meanwhile = false;
        if self.held.coming.is_none() {
            return;
        }
        if self.held.both.is_none() {
            self.held.both = both(&self.models);
        }
        self.held.meanwhile = self.held.both.is_some();
        // There is no other.
        if !self.held.meanwhile {
            self.held.arrive(true);
        }
        log::debug!("voice: the French one isn't loaded yet");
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
        let of_france = manner.from_france();
        if let (Some(at), Some(french), false) = (of_france, &self.held.french, self.held.meanwhile)
        {
            return french.say(turn, text, at, floor, spoken);
        }
        let Some(voice) = &self.held.both else {
            return false;
        };
        let still = floor.clone();
        let sound = voice.generate_with_config(
            text,
            &GenerationConfig {
                sid: of_france.map_or_else(|| manner.other(), |at| MEANWHILE[at]),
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
    /// Loads it, ready to speak with the voice `at`.
    fn load(models: &Models, at: usize) -> Option<Self> {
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
        let mut french = Self {
            engine,
            recorded,
            known: [false; FRENCH.len()],
        };
        french.know(at);
        Some(french)
    }

    /// Has it speak once with the voice `at`, unheard, if it never did.
    fn know(&mut self, at: usize) {
        if !std::mem::replace(&mut self.known[at], true) {
            self.engine
                .generate_with_config("Oui.", &self.how(at), None::<fn(&[f32], f32) -> bool>);
        }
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

/// Whether a voice for `language` is on this computer.
pub fn speaks(models: &Models, language: Language) -> bool {
    models.has(Model::Voice) || language == Language::French && models.has(Model::French)
}

#[cfg(test)]
mod tests {
    use super::*;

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

    /// Both engines, by their names.
    fn held(both: bool, french: bool) -> Held<&'static str, &'static str> {
        Held {
            both: both.then_some("both"),
            french: french.then_some("french"),
            ..Held::default()
        }
    }

    #[test]
    fn what_isn_t_needed_isn_t_kept() {
        for (needed, left) in [
            (Some(Engine::French), (None, Some("french"))),
            (Some(Engine::Both), (Some("both"), None)),
            // Another voice speaks.
            (None, (None, None)),
        ] {
            let mut held = held(true, true);
            assert!(held.beyond(needed));
            held.let_go(needed);
            assert_eq!((held.both, held.french), left);
            assert!(!held.beyond(needed));
        }
        assert!(!held(false, false).beyond(None));
        assert!(!held(false, true).beyond(Some(Engine::French)));
    }

    #[test]
    fn someone_speaks_until_the_french_voice_is_there() {
        let mut held = held(true, false);
        let (loaded, coming) = channel();
        held.coming = Some(coming);
        held.let_go(Some(Engine::French));
        assert_eq!(held.both, Some("both"), "nothing else could speak");
        loaded.send(Some("french")).expect("told");
        held.let_go(Some(Engine::French));
        assert_eq!((held.both, held.french), (None, Some("french")));
        // It couldn't be loaded: the other goes on.
        let mut held = self::held(true, false);
        let (loaded, coming) = channel::<Option<&str>>();
        held.coming = Some(coming);
        drop(loaded);
        held.arrive(true);
        held.let_go(Some(Engine::French));
        assert_eq!((held.both, held.french), (Some("both"), None));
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
