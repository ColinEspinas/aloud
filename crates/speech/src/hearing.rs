//! What the user says, heard on a thread of its own.

use crate::{
    Language, ahead,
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
        mpsc::{RecvTimeoutError, Sender, channel},
    },
    time::{Duration, Instant},
};

/// The samples in a second of what is heard.
pub const RATE: u32 = 16_000;
/// The samples the detector takes at once: 32 ms.
pub(crate) const WINDOW: usize = 512;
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
/// The most that is still heard once the key is let go of, for the last word
/// to be whole: who lets go of it has the word in their mouth, and the sound
/// has the way from the microphone to go.
const TAIL: Duration = Duration::from_millis(320);
/// The silence after which there is no word to wait for.
const DONE: Duration = Duration::from_millis(96);
/// The most the sound is late by: the microphone went if it is later.
const LATE: Duration = Duration::from_millis(500);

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
    /// Whether to take in what is heard. What was said just before still is,
    /// once it is off; nothing is kept after.
    Muted(bool),
    /// Only what is for it is told of from now on, or everything.
    Called(Option<Called>),
    /// The user is asked something, or no longer.
    Asked(Option<Asked>),
    /// The user's key: it is listened to whatever was told here.
    Key(Key),
}

/// Tells whether words are all of an answer.
pub type Answers = dyn Fn(&str) -> bool + Send + Sync;

/// What is known of an answer to what the user is asked.
#[derive(Clone)]
pub struct Asked {
    pub answers: Arc<Answers>,
    /// The silence after which it is over.
    pub silence: Duration,
}

/// Tells whether words are for it, and which of them it is asked: without its
/// name, when that is how it is called.
pub type Called = Arc<dyn Fn(&str) -> Option<String> + Send + Sync>;

/// What the user does with the key they hold to talk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    /// It is down: what is said counts from now on, if it is held.
    Down,
    Held,
    /// What they say is over.
    LetGo,
    /// It was for something else: nothing was said with it.
    Dropped,
}

/// Where the key is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Is {
    #[default]
    Up,
    /// Down, and how many samples came since.
    Down(usize),
    /// Held: `alone` when nothing was being said before.
    Held { alone: bool },
    /// Let go of, and how long the last word is still waited for.
    LetGo(Duration),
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
        .spawn(move || {
            ahead::of_the_rest();
            match Hearing::load(&models) {
                Ok(mut hearing) => {
                    heard(Heard::Ready);
                    loop {
                        let next = if matches!(hearing.key, Is::LetGo(_)) {
                            receiver.recv_timeout(LATE)
                        } else {
                            receiver.recv().map_err(RecvTimeoutError::from)
                        };
                        match next {
                            Ok(listen) => {
                                hearing.take(listen, answering.load(Ordering::Relaxed), &heard);
                            }
                            // No more sound comes for the end of it.
                            Err(RecvTimeoutError::Timeout) => hearing.lets_go(Duration::MAX, &heard),
                            Err(RecvTimeoutError::Disconnected) => break,
                        }
                    }
                }
                Err(why) => {
                    log::warn!("hearing: {why}");
                    heard(Heard::Failed);
                }
            }
        })?;
    Ok(sender)
}

/// What tells speech from any other sound, a [`WINDOW`] at a time.
trait Detector: Send {
    fn hears(&mut self, sound: &[f32]) -> bool;
    fn reset(&mut self);
}

impl Detector for VoiceActivityDetector {
    fn hears(&mut self, sound: &[f32]) -> bool {
        self.accept_waveform(sound);
        // Given no sound at all, as when only the voice is heard, the detector
        // goes on saying what it said last for half a second.
        let voiced = self.detected() && !silent(sound);
        // Its own segments are not used.
        while !self.is_empty() {
            self.pop();
        }
        voiced
    }

    fn reset(&mut self) {
        VoiceActivityDetector::reset(self);
    }
}

/// What hears, on whatever thread it is.
pub struct Hearing {
    deciphering: Deciphering,
    detector: Box<dyn Detector>,
    patience: Patience,
    muted: bool,
    key: Is,
    /// The user is asked something.
    asked: Option<Asked>,
    /// Says what is for it, when not everything is.
    called: Option<Called>,
    /// The same, as it was when what is being said began.
    calls: Option<Called>,
    /// What is being said is for it: that they speak was told.
    told: bool,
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
pub(crate) fn silent(sound: &[f32]) -> bool {
    sound.iter().map(|sample| sample * sample).sum::<f32>() < 1e-9 * sound.len() as f32
}

/// What tells whether someone speaks. Its file is there: the engine ends the
/// program otherwise.
pub(crate) fn detector(models: &Models) -> Option<VoiceActivityDetector> {
    VoiceActivityDetector::create(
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
        let detector = detector(models).ok_or("the detector couldn't be loaded")?;
        let recogniser =
            Recogniser::shared(models).ok_or("the recogniser couldn't be loaded")?;
        let deciphering =
            Deciphering::start(move |sound, earlier| recogniser.understand(sound, earlier))
                .map_err(|_| "no thread to decipher on")?;
        Ok(Self::with(deciphering, Box::new(detector), models.clone()))
    }

    fn with(deciphering: Deciphering, detector: Box<dyn Detector>, models: Models) -> Self {
        Self {
            deciphering,
            detector,
            patience: Patience::default(),
            muted: false,
            key: Is::default(),
            asked: None,
            called: None,
            calls: None,
            told: false,
            turns: Turns::default(),
            waiting: Clean::default(),
            before: VecDeque::new(),
            over: None,
            saying: None,
            earlier: None,
            language: None,
            models,
        }
    }

    /// Takes in what it is told, and says what it hears. `answering` when
    /// the voice is speaking.
    pub fn take(&mut self, listen: Listen, answering: bool, heard: &dyn Fn(Heard)) {
        match listen {
            Listen::Patience(to) => self.patience = to,
            Listen::Language(to) => self.language = Earlier::sample(&self.models, to),
            Listen::Muted(to) => {
                self.muted = to;
                // Who holds the key is heard to the end.
                if to && matches!(self.key, Is::Up | Is::Down(_)) {
                    // Said just before, it was for it. Who is still speaking
                    // may well be why it is turned off.
                    if self.turns.silent() >= DONE {
                        self.ends(Duration::ZERO, heard);
                    }
                    self.lets_be(heard);
                }
            }
            Listen::Called(called) => self.called = called,
            Listen::Asked(asked) => self.asked = asked,
            Listen::Key(key) => self.key(key, answering, heard),
            Listen::Sound(_) if self.muted && self.key == Is::Up => {}
            Listen::Sound(sound) => {
                self.waiting.voice.extend(sound.voice);
                self.waiting.words.extend(sound.words);
                // Nobody knows yet whether it is to be heard.
                if !(self.muted && matches!(self.key, Is::Down(_))) {
                    self.waiting(answering, heard);
                }
            }
        }
    }

    /// Hears the sound that waits.
    fn waiting(&mut self, answering: bool, heard: &dyn Fn(Heard)) {
        while self.waiting.voice.len().min(self.waiting.words.len()) >= WINDOW {
            let voice: Vec<f32> = self.waiting.voice.drain(..WINDOW).collect();
            let words: Vec<f32> = self.waiting.words.drain(..WINDOW).collect();
            self.window(&voice, &words, answering, heard);
        }
    }

    fn key(&mut self, key: Key, answering: bool, heard: &dyn Fn(Heard)) {
        match (key, self.key) {
            (Key::Down, _) => {
                // Pressed again before the last word was over.
                self.lets_go(Duration::MAX, heard);
                self.key = Is::Down(0);
            }
            (Key::Held, Is::Up | Is::Down(_)) => self.holds(answering, heard),
            (Key::LetGo, Is::Held { .. }) => {
                self.key = Is::LetGo(TAIL);
                self.lets_go(Duration::ZERO, heard);
            }
            (Key::Dropped, was) => {
                self.key = Is::Up;
                let alone = matches!(was, Is::Held { alone: true } | Is::LetGo(_));
                // What was being said before goes on.
                if alone || self.muted {
                    self.lets_be(heard);
                }
            }
            _ => {}
        }
    }

    /// The key is held: all that was said since it is down is for it, and
    /// what follows, until it is let go of.
    fn holds(&mut self, answering: bool, heard: &dyn Fn(Heard)) {
        let since = if let Is::Down(since) = self.key { since } else { 0 };
        let goes_on = self.saying.is_some() && self.told;
        self.key = Is::Held { alone: !goes_on };
        if !goes_on {
            let words = match self.saying.take() {
                // Someone was speaking, and not to it.
                Some(saying) => {
                    self.over = self.over.take().map(|over| {
                        over[over.len().saturating_sub(since)..].to_vec()
                    });
                    saying.last(since)
                }
                None => {
                    let from = self.before.len().saturating_sub(since + samples(BEFORE));
                    let (voice, words) = self.before.drain(..).skip(from).unzip();
                    self.over = answering.then_some(voice);
                    words
                }
            };
            self.begins(words, true, heard);
        }
        self.turns.begins();
        self.waiting(answering, heard);
    }

    /// Ends what was said with the key held, if it is let go of and the last
    /// word is whole. `lasted` is how much more was heard, or waited for.
    fn lets_go(&mut self, lasted: Duration, heard: &dyn Fn(Heard)) {
        let Is::LetGo(left) = self.key else { return };
        let left = left.saturating_sub(lasted);
        if !left.is_zero() && self.turns.silent() < DONE {
            self.key = Is::LetGo(left);
            return;
        }
        self.key = Is::Up;
        self.ends(Duration::ZERO, heard);
        self.turns.reset();
        if self.muted {
            self.lets_be(heard);
        }
    }

    /// Lets go of what was heard, and of what was being said.
    fn lets_be(&mut self, heard: &dyn Fn(Heard)) {
        self.waiting = Clean::default();
        self.before.clear();
        self.turns.reset();
        self.detector.reset();
        self.over = None;
        if self.saying.take().is_some() && std::mem::take(&mut self.told) {
            heard(Heard::Said {
                text: String::new(),
                deciphered_in: Duration::ZERO,
            });
        }
    }

    /// Someone speaks, from `words` on: to it when that is `known`.
    fn begins(&mut self, words: Vec<f32>, known: bool, heard: &dyn Fn(Heard)) {
        let earlier = self.earlier.as_ref().or(self.language.as_ref());
        let mut saying = Saying::new(words, earlier.cloned());
        self.calls = self.called.clone().filter(|_| !known);
        self.told = self.calls.is_none();
        saying.doubted = !self.told;
        self.saying = Some(saying);
        if self.told {
            heard(Heard::Started);
        }
    }

    /// Whether `text` is for it, and what of it is: that they speak is told
    /// once it is known.
    fn is_for_it(&mut self, text: String, heard: &dyn Fn(Heard)) -> Option<String> {
        let Some(calls) = &self.calls else {
            return Some(text);
        };
        match calls(&text) {
            Some(asked) => {
                if !std::mem::replace(&mut self.told, true) {
                    heard(Heard::Started);
                }
                Some(asked)
            }
            // Heard again with what followed, its name may be another word.
            None => self.told.then_some(text),
        }
    }

    /// What was being said is over: says what it was, if it was for it. It
    /// was `waited` for already.
    fn ends(&mut self, waited: Duration, heard: &dyn Fn(Heard)) {
        let Some(saying) = self.saying.take() else {
            return;
        };
        let at = Instant::now();
        let (mut text, earlier) = saying.end(&mut self.deciphering);
        let over = self.over.take();
        let alone = over.is_none();
        // Two voices at once can leave it without a word: it hears again what
        // is left of the user's alone.
        if let Some(over) = over
            && !worded(&text)
        {
            text = deciphering::now(over, &mut self.deciphering);
        }
        if !worded(&text) {
            text.clear();
        }
        let Some(text) = self.is_for_it(text, heard) else {
            return;
        };
        self.told = false;
        // Otherwise some of the other voice is in it.
        if alone {
            self.earlier = earlier.or(self.earlier.take());
        }
        heard(Heard::Said {
            text,
            deciphered_in: waited + at.elapsed(),
        });
    }

    fn window(&mut self, voice: &[f32], words: &[f32], answering: bool, heard: &dyn Fn(Heard)) {
        let voiced = self.detector.hears(voice);
        let lasting = Duration::from_secs_f64(WINDOW as f64 / f64::from(RATE));
        let usual = self.asked.as_ref().map_or(self.patience, |asked| self.patience.asked(asked.silence));
        // The key says when it is over.
        let patience = match self.key {
            Is::Held { .. } | Is::LetGo(_) => Patience { silence: Duration::MAX, ..usual },
            Is::Up | Is::Down(_) => usual,
        };
        if let Is::Down(since) = &mut self.key {
            *since += WINDOW;
        }
        // Waited for before the turn ends, and not after.
        let mut waited = Duration::ZERO;
        let turn = self.turns.hear(
            voiced,
            lasting,
            answering,
            &patience,
            || {
                let at = Instant::now();
                let ending = self
                    .saying
                    .as_mut()
                    .map_or(Ending::Whole, |saying| {
                        let answers = self.asked.as_ref().map(|asked| &*asked.answers);
                        saying.ending(&mut self.deciphering, answers)
                    });
                waited = at.elapsed();
                ending
            },
        );
        if let Some(saying) = &mut self.saying {
            if let Some(over) = &mut self.over {
                over.extend(voice);
            }
            let pause = if saying.brief() { BRIEF_PAUSE } else { PAUSE };
            let pausing = self.turns.silent() >= pause.min(patience.silence / 2);
            if let Some(text) = saying.hear(words, voiced, pausing, &mut self.deciphering) {
                let text = self.is_for_it(text, heard);
                if let Some(saying) = &mut self.saying {
                    match text {
                        Some(text) => {
                            saying.doubted = false;
                            if worded(&text) {
                                heard(Heard::Partly(text));
                            }
                        }
                        None => saying.forget(),
                    }
                }
            }
        } else {
            self.before
                .extend(voice.iter().copied().zip(words.iter().copied()));
            let over = self.before.len().saturating_sub(KEPT);
            self.before.drain(..over);
        }
        match turn {
            Some(Turn::Started) => {
                let lasted = if answering {
                    patience.interrupt.saturating_add(BEFORE_OVER)
                } else {
                    self.patience.start.saturating_add(BEFORE)
                };
                let lasted = samples(lasted).min(KEPT);
                let from = self.before.len().saturating_sub(lasted);
                let (voice, words): (Vec<f32>, Vec<f32>) =
                    self.before.drain(..).skip(from).unzip();
                self.over = answering.then_some(voice);
                self.begins(words, false, heard);
            }
            Some(Turn::Ended) => self.ends(waited, heard),
            None => {}
        }
        self.lets_go(lasting, heard);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::deciphering::Understood;
    use std::{cell::RefCell, thread::sleep};

    /// What each sound is, by how loud it is: nothing is silence.
    const WORDS: [&str; 7] = ["", "Aloud,", "open", "it.", "please.", "they", "say"];

    struct Loud;

    impl Detector for Loud {
        fn hears(&mut self, sound: &[f32]) -> bool {
            sound.iter().any(|sample| *sample > 0.0)
        }
        fn reset(&mut self) {}
    }

    /// Hears the words of [`WORDS`], and keeps what it told.
    struct Tried {
        hearing: Hearing,
        news: RefCell<Vec<Heard>>,
        answering: bool,
    }

    impl Tried {
        fn new() -> Self {
            let deciphering = Deciphering::start(|sound, _| {
                let mut words: Vec<usize> = Vec::new();
                // Less than a tenth of a second is no word.
                for part in sound.chunk_by(|one, other| one == other) {
                    if part[0] > 0.0 && part.len() >= RATE as usize / 10 {
                        words.push(part[0] as usize);
                    }
                }
                let text: Vec<&str> = words.into_iter().map(|word| WORDS[word]).collect();
                Understood { text: text.join(" "), sure: 0.0 }
            })
            .expect("threads");
            Self {
                hearing: Hearing::with(deciphering, Box::new(Loud), Models::new("nowhere")),
                news: RefCell::default(),
                answering: false,
            }
        }

        /// It only wakes at its name.
        fn named() -> Self {
            let mut tried = Self::new();
            tried.told(Listen::Called(Some(Arc::new(|text: &str| {
                text.strip_prefix("Aloud,").map(|rest| rest.trim().to_string())
            }))));
            tried
        }

        fn told(&mut self, listen: Listen) {
            self.hearing.take(listen, self.answering, &|heard| {
                self.news.borrow_mut().push(heard);
            });
        }

        /// Hears `sound` for so many milliseconds, as it comes.
        fn hears(&mut self, sound: usize, lasting: usize) {
            for _ in 0..lasting / 10 {
                let frame = vec![sound as f32; RATE as usize / 100];
                self.told(Listen::Sound(Clean { voice: frame.clone(), words: frame }));
                // The threads that decipher have the time they would.
                sleep(Duration::from_micros(300));
            }
        }

        fn says(&mut self, words: &[usize]) {
            for word in words {
                self.hears(*word, 300);
            }
        }

        /// What was told since the last look, but for the glances.
        fn news(&self) -> Vec<String> {
            self.news
                .take()
                .into_iter()
                .filter_map(|heard| match heard {
                    Heard::Started => Some("(".into()),
                    Heard::Said { text, .. } => Some(format!("{text})")),
                    _ => None,
                })
                .collect()
        }
    }

    #[test]
    fn a_sentence_is_told_once_they_are_silent() {
        let mut tried = Tried::new();
        tried.says(&[2, 3]);
        assert_eq!(tried.news(), ["("]);
        tried.hears(0, 600);
        assert_eq!(tried.news(), ["open it.)"]);
    }

    #[test]
    fn held_it_listens_though_it_is_muted_and_ends_at_once() {
        let mut tried = Tried::new();
        tried.told(Listen::Muted(true));
        tried.says(&[5, 6]);
        assert_eq!(tried.news(), [""; 0], "nobody listens");
        tried.told(Listen::Key(Key::Down));
        // They speak before it is known to be held.
        tried.says(&[2]);
        assert_eq!(tried.news(), [""; 0]);
        tried.told(Listen::Key(Key::Held));
        assert_eq!(tried.news(), ["("]);
        // Silences don't end it.
        tried.hears(0, 3000);
        tried.says(&[3]);
        tried.hears(0, 160);
        assert_eq!(tried.news(), [""; 0]);
        tried.told(Listen::Key(Key::LetGo));
        assert_eq!(tried.news(), ["open it.)"]);
        // It is muted again.
        tried.says(&[5, 6]);
        tried.hears(0, 600);
        assert_eq!(tried.news(), [""; 0]);
        assert!(tried.hearing.waiting.voice.is_empty() && tried.hearing.before.is_empty());
    }

    #[test]
    fn the_last_word_is_waited_for_when_the_key_is_let_go_of() {
        let mut tried = Tried::new();
        tried.told(Listen::Muted(true));
        tried.told(Listen::Key(Key::Down));
        tried.told(Listen::Key(Key::Held));
        tried.says(&[2]);
        tried.hears(3, 60);
        tried.told(Listen::Key(Key::LetGo));
        assert_eq!(tried.news(), ["("]);
        tried.hears(3, 60);
        tried.hears(0, 160);
        assert_eq!(tried.news(), ["open it.)"]);
        // Someone goes on speaking: it isn't for it.
        tried.told(Listen::Key(Key::Down));
        tried.told(Listen::Key(Key::Held));
        tried.says(&[2, 5, 6, 6, 6]);
        tried.told(Listen::Key(Key::LetGo));
        tried.hears(4, 1000);
        assert_eq!(tried.news(), ["(", "open they say please.)"]);
    }

    #[test]
    fn the_end_comes_even_if_no_more_sound_does() {
        let mut tried = Tried::new();
        tried.told(Listen::Key(Key::Down));
        tried.told(Listen::Key(Key::Held));
        tried.says(&[2]);
        tried.told(Listen::Key(Key::LetGo));
        assert_eq!(tried.news(), ["("]);
        tried.hearing.lets_go(Duration::MAX, &|heard| tried.news.borrow_mut().push(heard));
        assert_eq!(tried.news(), ["open)"]);
    }

    #[test]
    fn a_yes_without_a_full_stop_is_not_waited_after_when_it_is_asked_for() {
        let waits = |asked: bool| {
            let mut tried = Tried::new();
            if asked {
                let answers = Arc::new(|text: &str| text == "open");
                tried.told(Listen::Asked(Some(Asked { answers, silence: Duration::from_millis(250) })));
            }
            tried.says(&[2]);
            let mut waited = 0;
            while !tried.news.borrow().iter().any(|heard| matches!(heard, Heard::Said { .. })) {
                tried.hears(0, 32);
                waited += 32;
                assert!(waited < 5000);
            }
            waited
        };
        let (usual, asked) = (waits(false), waits(true));
        assert!(asked <= 350 && usual > 1000, "{asked} ms, against {usual} ms");
    }

    #[test]
    fn a_press_or_a_shortcut_leaves_nothing_of_what_was_heard() {
        let mut tried = Tried::new();
        tried.told(Listen::Muted(true));
        tried.told(Listen::Key(Key::Down));
        tried.says(&[5]);
        tried.told(Listen::Key(Key::Dropped));
        assert!(tried.hearing.waiting.voice.is_empty());
        tried.says(&[6]);
        assert_eq!(tried.news(), [""; 0]);
        // Late: it was heard already.
        tried.told(Listen::Key(Key::Down));
        tried.told(Listen::Key(Key::Held));
        tried.says(&[5]);
        tried.told(Listen::Key(Key::Dropped));
        assert_eq!(tried.news(), ["(", ")"]);
        assert!(tried.hearing.saying.is_none());
    }

    #[test]
    fn a_sentence_under_way_goes_on_with_the_key_and_without() {
        let mut tried = Tried::new();
        tried.says(&[2]);
        tried.told(Listen::Key(Key::Down));
        tried.says(&[3]);
        tried.told(Listen::Key(Key::Held));
        tried.hears(0, 2000);
        tried.says(&[4]);
        tried.told(Listen::Key(Key::LetGo));
        tried.hears(0, 200);
        assert_eq!(tried.news(), ["(", "open it. please.)"]);
        // The user copied something while they spoke.
        tried.says(&[2]);
        tried.told(Listen::Key(Key::Down));
        tried.told(Listen::Key(Key::Dropped));
        tried.says(&[3]);
        tried.hears(0, 600);
        assert_eq!(tried.news(), ["(", "open it.)"]);
    }

    #[test]
    fn what_was_said_just_before_it_is_muted_is_kept() {
        let mut tried = Tried::new();
        tried.says(&[2, 3]);
        tried.hears(0, 160);
        tried.told(Listen::Muted(true));
        assert_eq!(tried.news(), ["(", "open it.)"]);
        // Who is still speaking is let go of.
        tried.told(Listen::Muted(false));
        tried.says(&[5, 6]);
        tried.told(Listen::Muted(true));
        assert_eq!(tried.news(), ["(", ")"]);
    }

    #[test]
    fn only_what_follows_its_name_is_told() {
        let mut tried = Tried::named();
        for _ in 0..3 {
            tried.says(&[5, 6, 5, 6]);
            tried.hears(0, 200);
            tried.says(&[6, 5]);
            tried.hears(0, 600);
        }
        assert_eq!(tried.news.take(), [], "they speak to one another");
        // In the middle of what they say, after a pause, and without waiting
        // for the end of it.
        tried.says(&[5, 6, 5, 6, 5, 6, 5, 6]);
        tried.hears(0, 200);
        assert_eq!(tried.news(), [""; 0]);
        tried.says(&[1, 2]);
        tried.hears(0, 200);
        assert_eq!(tried.news(), ["("]);
        tried.says(&[3]);
        tried.hears(0, 600);
        assert_eq!(tried.news(), ["open it.)"]);
        // Its name alone is a call too, that is waited after.
        tried.says(&[1]);
        tried.hears(0, 2200);
        assert_eq!(tried.news(), ["(", ")"]);
        assert!(tried.hearing.saying.is_none());
    }

    #[test]
    fn a_name_is_never_shown_with_what_is_asked() {
        let mut tried = Tried::named();
        tried.says(&[1, 2]);
        tried.hears(0, 300);
        tried.says(&[3, 4]);
        tried.hears(0, 600);
        for heard in tried.news.take() {
            if let Heard::Partly(text) | Heard::Said { text, .. } = heard {
                assert!(text.starts_with("open"), "{text}");
            }
        }
    }

    #[test]
    fn the_key_needs_no_name_and_takes_nothing_of_what_was_said_before() {
        let mut tried = Tried::named();
        tried.says(&[5, 6]);
        tried.told(Listen::Key(Key::Down));
        tried.says(&[2]);
        tried.told(Listen::Key(Key::Held));
        tried.says(&[3]);
        tried.told(Listen::Key(Key::LetGo));
        tried.hears(0, 200);
        assert_eq!(tried.news(), ["(", "open it.)"]);
        // Then it dozes again.
        tried.says(&[5, 6]);
        tried.hears(0, 600);
        assert_eq!(tried.news(), [""; 0]);
    }

    #[test]
    fn once_awake_it_needs_no_name() {
        let mut tried = Tried::named();
        tried.told(Listen::Called(None));
        tried.says(&[2]);
        // It dozes again while they speak: they were heard to.
        tried.told(Listen::Called(Some(Arc::new(|_: &str| None))));
        tried.says(&[3]);
        tried.hears(0, 600);
        assert_eq!(tried.news(), ["(", "open it.)"]);
        tried.says(&[2]);
        tried.hears(0, 600);
        assert_eq!(tried.news(), [""; 0]);
    }
}
