//! What the user says, heard on a thread of its own.

use crate::{
    Language,
    deciphering::{self, Deciphering, Earlier, Recogniser, Saying, samples},
    ending::{Ending, worded},
    models::{Model, Models},
    turns::{Patience, Turn, Turns},
};
use sherpa_onnx::{SileroVadModelConfig, VadModelConfig, VoiceActivityDetector};
use std::{
    collections::VecDeque,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Sender, channel},
    },
    time::{Duration, Instant},
};

/// The samples in a second of what is heard.
pub const RATE: u32 = 16_000;
/// The samples the detector takes at once: 32 ms.
const WINDOW: usize = 512;
/// What is taken of the sound before speech is noticed, for its first word
/// not to be cut: speech takes longer to be noticed over the voice.
const BEFORE: Duration = Duration::from_millis(340);
const BEFORE_OVER: Duration = Duration::from_millis(480);
/// The most of it that is kept.
const KEPT: usize = RATE as usize;
/// The silence after which what was said is deciphered, in case it ends
/// there: well before it is taken to, for the words to be known by then.
const PAUSE: Duration = Duration::from_millis(160);
/// The same after few words, which are heard twice: by themselves, then
/// after what was said before them.
const BRIEF_PAUSE: Duration = Duration::from_millis(96);

/// Sound of the microphone, without what the speakers play.
#[derive(Clone, Debug, Default)]
pub struct Clean {
    /// With nothing left of the speakers, nor all of a user who speaks over
    /// them: it says whether the user speaks.
    pub voice: Vec<f32>,
    /// With all of the user, and some of the speakers: it says what the user
    /// says.
    pub words: Vec<f32>,
}

/// What the hearing is told.
pub enum Listen {
    /// The next sound of the microphone, at [`RATE`].
    Sound(Clean),
    Patience(Patience),
    /// The language the user most likely speaks, until they are heard to.
    Language(Language),
    /// Whether to take in what is heard.
    Muted(bool),
}

/// What was heard.
#[derive(Clone, Debug, PartialEq)]
pub enum Heard {
    /// It is ready to hear.
    Ready,
    /// The user started to speak.
    Started,
    /// What the user has said so far.
    Partly(String),
    /// What the user said. Empty when it was no words.
    Said { text: String, deciphered_in: Duration },
    /// Its models are missing or can't be read.
    Failed,
}

/// Starts to hear with `models`: what is heard is told to `heard`.
/// `answering` says when the voice speaks.
pub fn start(
    models: Models,
    answering: Arc<AtomicBool>,
    heard: impl Fn(Heard) + Send + 'static,
) -> std::io::Result<Sender<Listen>> {
    let (sender, receiver) = channel();
    std::thread::Builder::new()
        .name("hearing".into())
        .spawn(move || match Hearing::load(&models) {
            Ok(mut hearing) => {
                heard(Heard::Ready);
                while let Ok(listen) = receiver.recv() {
                    hearing.take(listen, answering.load(Ordering::Relaxed), &heard);
                }
            }
            Err(why) => {
                log::warn!("hearing: {why}");
                heard(Heard::Failed);
            }
        })?;
    Ok(sender)
}

/// What hears, on whatever thread it is.
pub struct Hearing {
    deciphering: Deciphering,
    detector: VoiceActivityDetector,
    patience: Patience,
    muted: bool,
    turns: Turns,
    waiting: Clean,
    /// The last of the sound, each sample for the voice and for the words.
    before: VecDeque<(f32, f32)>,
    /// What was heard of a user who began over the voice, without it.
    over: Option<Vec<f32>>,
    /// What the user is saying, once they are.
    saying: Option<Saying>,
    /// Something they said, or that is said in their language: it tells what
    /// language the next thing is in, when that is too brief to.
    earlier: Option<Earlier>,
    language: Option<Earlier>,
    models: Models,
}

/// Whether there is nothing in `sound`, not even the noise of a room.
fn silent(sound: &[f32]) -> bool {
    sound.iter().map(|sample| sample * sample).sum::<f32>() < 1e-9 * sound.len() as f32
}

impl Hearing {
    /// Reads its models, or says what is wrong with them.
    pub fn load(models: &Models) -> Result<Self, &'static str> {
        // The engine ends the program when a file isn't there.
        for model in [Model::Recogniser, Model::Activity] {
            if !models.has(model) {
                return Err("a model isn't there");
            }
        }
        let detector = VoiceActivityDetector::create(
            &VadModelConfig {
                silero_vad: SileroVadModelConfig {
                    model: Some(models.path(Model::Activity).display().to_string()),
                    threshold: 0.5,
                    // The turns are taken by `Turns`: this says only what is
                    // heard now.
                    min_silence_duration: 0.05,
                    min_speech_duration: 0.03,
                    window_size: WINDOW as i32,
                    ..Default::default()
                },
                sample_rate: RATE as i32,
                num_threads: 1,
                ..Default::default()
            },
            30.0,
        )
        .ok_or("the detector couldn't be loaded")?;
        let recogniser =
            Recogniser::load(models).ok_or("the recogniser couldn't be loaded")?;
        let deciphering =
            Deciphering::start(move |sound, earlier| recogniser.understand(sound, earlier))
                .map_err(|_| "no thread to decipher on")?;
        Ok(Self {
            deciphering,
            detector,
            patience: Patience::default(),
            muted: false,
            turns: Turns::default(),
            waiting: Clean::default(),
            before: VecDeque::new(),
            over: None,
            saying: None,
            earlier: None,
            language: None,
            models: models.clone(),
        })
    }

    /// Takes in what it is told, and says what it hears. `answering` when
    /// the voice is speaking.
    pub fn take(&mut self, listen: Listen, answering: bool, heard: &dyn Fn(Heard)) {
        match listen {
            Listen::Patience(to) => self.patience = to,
            Listen::Language(to) => self.language = Earlier::sample(&self.models, to),
            Listen::Muted(to) => {
                self.muted = to;
                if self.muted {
                    self.waiting = Clean::default();
                    self.before.clear();
                    self.turns.reset();
                    self.detector.reset();
                    if self.saying.take().is_some() {
                        // What was being said is let go of.
                        heard(Heard::Said {
                            text: String::new(),
                            deciphered_in: Duration::ZERO,
                        });
                    }
                }
            }
            Listen::Sound(_) if self.muted => {}
            Listen::Sound(sound) => {
                self.waiting.voice.extend(sound.voice);
                self.waiting.words.extend(sound.words);
                while self.waiting.voice.len().min(self.waiting.words.len()) >= WINDOW {
                    let voice: Vec<f32> = self.waiting.voice.drain(..WINDOW).collect();
                    let words: Vec<f32> = self.waiting.words.drain(..WINDOW).collect();
                    self.window(&voice, &words, answering, heard);
                }
            }
        }
    }

    fn window(&mut self, voice: &[f32], words: &[f32], answering: bool, heard: &dyn Fn(Heard)) {
        self.detector.accept_waveform(voice);
        // Given no sound at all, as when only the voice is heard, the detector
        // goes on saying what it said last for half a second.
        let voiced = self.detector.detected() && !silent(voice);
        // Its own segments are not used.
        while !self.detector.is_empty() {
            self.detector.pop();
        }
        // Waited for before the turn ends, and not after.
        let mut waited = Duration::ZERO;
        let turn = self.turns.hear(
            voiced,
            Duration::from_secs_f64(WINDOW as f64 / f64::from(RATE)),
            answering,
            &self.patience,
            || {
                let at = Instant::now();
                let ending = self
                    .saying
                    .as_mut()
                    .map_or(Ending::Whole, |saying| saying.ending(&mut self.deciphering));
                waited = at.elapsed();
                ending
            },
        );
        if let Some(saying) = &mut self.saying {
            if let Some(over) = &mut self.over {
                over.extend(voice);
            }
            let pause = if saying.brief() { BRIEF_PAUSE } else { PAUSE };
            let pausing = self.turns.silent() >= pause.min(self.patience.silence / 2);
            if let Some(text) = saying.hear(words, voiced, pausing, &mut self.deciphering) {
                heard(Heard::Partly(text));
            }
        } else {
            self.before
                .extend(voice.iter().copied().zip(words.iter().copied()));
            let over = self.before.len().saturating_sub(KEPT);
            self.before.drain(..over);
        }
        match turn {
            Some(Turn::Started) => {
                heard(Heard::Started);
                let lasted = if answering {
                    self.patience.interrupt.saturating_add(BEFORE_OVER)
                } else {
                    self.patience.start.saturating_add(BEFORE)
                };
                let lasted = samples(lasted).min(KEPT);
                let from = self.before.len().saturating_sub(lasted);
                let (voice, words): (Vec<f32>, Vec<f32>) =
                    self.before.drain(..).skip(from).unzip();
                self.over = answering.then_some(voice);
                let earlier = self.earlier.as_ref().or(self.language.as_ref());
                self.saying = Some(Saying::new(words, earlier.cloned()));
            }
            Some(Turn::Ended) => {
                if let Some(saying) = self.saying.take() {
                    let at = Instant::now();
                    let (mut text, earlier) = saying.end(&mut self.deciphering);
                    match self.over.take() {
                        // Two voices at once can leave it without a word: it
                        // hears again what is left of the user's alone.
                        Some(over) if !worded(&text) => {
                            text = deciphering::now(over, &mut self.deciphering);
                        }
                        // Some of the other voice is in it.
                        Some(_) => {}
                        None => self.earlier = earlier.or(self.earlier.take()),
                    }
                    if !worded(&text) {
                        text.clear();
                    }
                    heard(Heard::Said {
                        text,
                        deciphered_in: waited + at.elapsed(),
                    });
                }
            }
            None => {}
        }
    }
}
