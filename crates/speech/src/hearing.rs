//! What the user says, heard on a thread of its own.

use crate::{
    Language, ahead,
    deciphering::{self, Deciphering, Earlier, Recogniser, Saying, samples},
    ending::{Ending, worded},
    models::{Model, Models},
    prints::Print,
    turns::{Patience, Turn, Turns},
    whose::{Closer, Is as Who, Over, Whose, Yours},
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
    /// The user's voice and those of the others it knows, for what anyone else
    /// says to be left alone, or nobody's: everyone is listened to.
    Yours(Option<Yours>),
    /// Whether what the voice is known by is told of what is said.
    Learns(bool),
}

/// Tells whether words are all of an answer.
pub type Answers = dyn Fn(&str) -> bool + Send + Sync;

/// What is known of an answer to what the user is asked.
#[derive(Clone)]
pub struct Asked {
    pub answers: Arc<Answers>,
    /// The silence after which it is over.
    pub silence: Duration,
    /// Only the user can give it: nobody else it knows, nor who may well not
    /// be the user.
    pub theirs: bool,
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
    /// It isn't the user who speaks, but someone else who is listened to:
    /// all that is said until the end is theirs.
    By(u64),
    /// Someone else said that, all of it, and what their voice is known by.
    /// `who` when it is known. Whoever was told to have started has said
    /// nothing by then.
    Another { text: String, print: Option<Print>, who: Option<u64> },
    /// What the voice of who said the last thing is known by: it is told
    /// while it is learnt.
    Voice(Print),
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
pub(crate) trait Detector: Send {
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
    /// Tells the user from the others.
    whose: Whose,
    /// Someone else is speaking: nobody is told what they say.
    leaves: bool,
    /// Someone else who is listened to was heard in it, and is told of.
    by: Option<u64>,
    /// What was said so far, until it is known by whom.
    held_back: Option<String>,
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
            whose: Whose::new(models.clone()),
            by: None,
            leaves: false,
            held_back: None,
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
            Listen::Yours(yours) => self.whose.knows(yours),
            Listen::Learns(learns) => self.whose.learns(learns),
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
        // Whoever holds it is listened to.
        self.whose.is_them();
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
        self.whose.forgets();
        if self.saying.take().is_some() {
            self.lets_go_back(heard);
        }
    }

    /// Nothing was said to it after all: if it was told that they speak, it
    /// goes back to what it was doing.
    fn lets_go_back(&mut self, heard: &dyn Fn(Heard)) {
        self.held_back = None;
        if std::mem::take(&mut self.told) {
            heard(Heard::Said {
                text: String::new(),
                deciphered_in: Duration::ZERO,
            });
        }
    }

    /// Someone speaks, from `words` on: to it when that is `known`.
    fn begins(&mut self, words: Vec<f32>, known: bool, heard: &dyn Fn(Heard)) {
        self.whose.begins(&words, known, self.over.is_none());
        self.says(words, known, heard);
    }

    /// What is said begins with `words`, whoever says it.
    fn says(&mut self, words: Vec<f32>, known: bool, heard: &dyn Fn(Heard)) {
        (self.leaves, self.held_back, self.by) = (false, None, None);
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

    /// Whether `id` is listened to.
    fn is_heard(&self, id: u64) -> bool {
        self.whose.knows_as(id).is_some_and(|known| known.heard)
    }

    /// Follows who speaks, as far as it is known now.
    fn follows(&mut self, who: Who, heard: &dyn Fn(Heard)) {
        let left = match who {
            Who::Another => true,
            Who::Known(id) => !self.is_heard(id),
            Who::Them | Who::Likely | Who::Maybe => false,
        };
        match who {
            _ if left && !self.leaves => {
                self.leaves = true;
                if let Some(saying) = &mut self.saying {
                    saying.doubted = true;
                }
                self.lets_go_back(heard);
            }
            _ if left => {}
            // The user speaks after someone else: what that one said isn't
            // for it.
            Who::Them | Who::Likely | Who::Known(_) if self.leaves => {
                let words = self.saying.take().map(|saying| saying.last(self.whose.since()));
                self.over = None;
                self.says(words.unwrap_or_default(), false, heard);
            }
            _ => {
                if let Who::Known(id) = who {
                    self.is_by(id, heard);
                }
                let shown = |text: &String| who != Who::Maybe || self.answers(text);
                if self.held_back.as_ref().is_some_and(shown)
                    && let Some(text) = self.held_back.take()
                {
                    heard(Heard::Partly(text));
                }
            }
        }
    }

    /// Someone else who is listened to is heard in what is said: from then on
    /// it is theirs, for the user never to have said what they didn't.
    fn is_by(&mut self, id: u64, heard: &dyn Fn(Heard)) {
        if self.told && self.by != Some(id) {
            self.by = Some(id);
            heard(Heard::By(id));
        }
    }

    /// Whether `text` is all of an answer to what the user is asked.
    fn answers(&self, text: &str) -> bool {
        self.asked.as_ref().is_some_and(|asked| (asked.answers)(text))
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
        let Over { is: who, print, closer } = self.whose.ends();
        (self.leaves, self.held_back) = (false, None);
        let by = self.by.take();
        let known = match (by, who) {
            (Some(id), _) | (None, Who::Known(id)) => Some(id),
            (None, Who::Another) => None,
            // It was too little to be told while they spoke.
            (None, _) => closer.filter(|closer| closer.much).map(|Closer { to, .. }| to),
        };
        let leaves = known.map_or(who == Who::Another, |id| !self.is_heard(id));
        // An answer to what is asked counts whoever it seems to be from: it is
        // the user who is asked, and a voice is no proof of anything. But for
        // what only they can answer.
        let theirs = self.asked.as_ref().is_some_and(|asked| asked.theirs);
        let counts = if theirs { !leaves && known.is_none() && closer.is_none() } else { true };
        let refused = if self.answers(&text) { !counts } else { leaves };
        if refused {
            self.lets_go_back(heard);
            // Between them, unless its name is in it.
            let called = self.calls.take().is_none_or(|calls| calls(&text).is_some());
            if called && worded(&text) {
                heard(Heard::Another { text, print, who: known.or(closer.map(|closer| closer.to)) });
            }
            return;
        }
        let Some(text) = self.is_for_it(text, heard) else {
            return;
        };
        // It had let go of it.
        if !std::mem::take(&mut self.told) {
            heard(Heard::Started);
        }
        if let Some(id) = known.filter(|_| known != by) {
            heard(Heard::By(id));
        }
        let learnt = known.map_or(self.whose.is_learning(), |id| {
            self.whose.knows_as(id).is_some_and(|known| known.learns)
        });
        let print = print.filter(|_| alone && worded(&text) && learnt);
        // Otherwise some of the other voice is in it.
        if alone {
            self.earlier = earlier.or(self.earlier.take());
        }
        heard(Heard::Said {
            text,
            deciphered_in: waited + at.elapsed(),
        });
        if let Some(print) = print {
            heard(Heard::Voice(print));
        }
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
            let who = self.whose.hears(words, voiced, pausing);
            let text = saying.hear(words, voiced, pausing, &mut self.deciphering);
            // What someone else says stays with what is being said: it may
            // be the user after all.
            if let Some(text) = text.filter(|_| !self.leaves) {
                let text = self.is_for_it(text, heard);
                if let Some(saying) = &mut self.saying {
                    match text {
                        Some(text) => {
                            saying.doubted = false;
                            if worded(&text) {
                                self.held_back = Some(text);
                            }
                        }
                        None => saying.forget(),
                    }
                }
            }
            self.follows(who, heard);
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
    use crate::{deciphering::Understood, prints::tests::voice, whose::Known};
    use std::{cell::RefCell, thread::sleep};

    /// What each sound is, by how loud it is: nothing is silence.
    const WORDS: [&str; 8] = ["", "Aloud,", "open", "it.", "please.", "they", "say", "Aloud,"];
    /// The first that someone else says: those before are the user's.
    const THEIRS: usize = 5;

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

        /// It knows the user's voice.
        fn knowing() -> Self {
            let mut tried = Self::new();
            tried.hearing.whose = Whose::with(|| {
                Some(Box::new(|sound: &[f32]| {
                    let whose = |sample: &f32| voice(usize::from(*sample as usize >= THEIRS), 0.03);
                    // A silence is nobody's.
                    let said = sound.iter().step_by(WINDOW / 2).filter(|sample| **sample > 0.0);
                    let all: Vec<Print> = said.map(whose).collect();
                    Print::of_all(&all)
                }))
            });
            tried.told(Listen::Yours(Some(Yours { print: voice(0, 30.0), stricter: 0.0, others: Vec::new() })));
            tried
        }

        /// It knows someone else too, who is `heard` or not.
        fn knowing_two(heard: bool) -> Self {
            let mut tried = Self::knowing();
            let other = Known { id: 7, print: voice(1, 5.0), heard, learns: true };
            tried.told(Listen::Yours(Some(Yours { print: voice(0, 30.0), stricter: 0.0, others: vec![other] })));
            tried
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
                    Heard::Another { text, .. } => Some(format!("not them: {text}")),
                    Heard::Voice(_) => Some("a voice".into()),
                    Heard::By(who) => Some(format!("by {who}")),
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
                tried.told(Listen::Asked(Some(Asked { answers, silence: Duration::from_millis(250), theirs: false })));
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

    #[test]
    fn what_someone_else_says_is_let_be_as_soon_as_it_is_known() {
        let mut tried = Tried::knowing();
        tried.says(&[5, 6, 5, 6]);
        // It was told that they speak, and that it was nothing.
        assert_eq!(tried.news(), ["(", ")"]);
        tried.says(&[5]);
        tried.hears(0, 1800);
        assert_eq!(tried.news(), ["not them: they say they say they"]);
        assert!(tried.hearing.saying.is_none());
        // None of it was shown.
        tried.says(&[5, 6, 5, 6]);
        tried.hears(0, 1800);
        assert!(!tried.news.take().iter().any(|heard| matches!(heard, Heard::Partly(_))));
    }

    #[test]
    fn the_user_is_told_as_before_and_no_later() {
        let mut tried = Tried::knowing();
        tried.says(&[2, 3, 2, 3]);
        tried.hears(0, 500);
        let news = tried.news.take();
        assert!(matches!(&news[..], [Heard::Started, Heard::Partly(_), .., Heard::Said { text, .. }] if text == "open it. open it."), "{news:?}");
    }

    #[test]
    fn little_said_by_anyone_counts() {
        let mut tried = Tried::knowing();
        tried.says(&[5, 6]);
        tried.hears(0, 1600);
        assert_eq!(tried.news(), ["(", "they say)"]);
    }

    #[test]
    fn who_answers_what_is_asked_is_listened_to_whoever_they_seem_to_be() {
        let mut tried = Tried::knowing();
        let answers = Arc::new(|text: &str| text == "they say they say");
        tried.told(Listen::Asked(Some(Asked { answers, silence: Duration::from_millis(250), theirs: false })));
        tried.says(&[5, 6, 5, 6]);
        tried.hears(0, 400);
        assert_eq!(tried.news(), ["(", ")", "(", "they say they say)"]);
        // And nothing else is.
        tried.says(&[5, 6, 5, 6, 5]);
        tried.hears(0, 1800);
        assert_eq!(tried.news(), ["(", ")", "not them: they say they say they"]);
    }

    #[test]
    fn the_key_takes_everything_whoever_holds_it() {
        let mut tried = Tried::knowing();
        tried.told(Listen::Key(Key::Down));
        tried.told(Listen::Key(Key::Held));
        tried.says(&[5, 6, 5, 6]);
        tried.told(Listen::Key(Key::LetGo));
        tried.hears(0, 200);
        assert_eq!(tried.news(), ["(", "they say they say)"]);
        // Held while they speak: what is said since is for it.
        tried.says(&[5, 6, 5, 6]);
        tried.told(Listen::Key(Key::Down));
        tried.told(Listen::Key(Key::Held));
        tried.says(&[6, 5, 6, 5]);
        tried.told(Listen::Key(Key::LetGo));
        tried.hears(0, 200);
        assert_eq!(tried.news(), ["(", ")", "(", "say they say they)"]);
    }

    #[test]
    fn who_speaks_right_after_someone_else_is_heard_without_what_that_one_said() {
        let mut tried = Tried::knowing();
        tried.says(&[5, 6, 5, 6, 5, 6]);
        tried.says(&[2, 3, 2, 3, 2, 3, 2]);
        assert_eq!(tried.news()[..3], ["(", ")", "("]);
        tried.says(&[4]);
        tried.hears(0, 600);
        let said = tried.news().pop().expect("said");
        assert!(said.ends_with("open it. open it. open please.)"), "{said}");
        assert!(said.matches("they").count() + said.matches("say").count() <= 4, "{said}");
    }

    #[test]
    fn someone_else_who_calls_it_by_its_name_wakes_nobody() {
        let mut tried = Tried::knowing();
        let calls = |text: &str| text.strip_prefix("Aloud,").map(|rest| rest.trim().to_string());
        tried.told(Listen::Called(Some(Arc::new(calls))));
        tried.says(&[7, 5, 6, 5, 6, 5, 6]);
        tried.hears(0, 1800);
        assert_eq!(tried.news(), ["not them: Aloud, they say they say they say"]);
        tried.says(&[5, 6, 5, 6, 5, 6]);
        tried.hears(0, 1800);
        assert_eq!(tried.news(), [""; 0], "they speak to one another");
        tried.says(&[1, 2, 3, 4]);
        tried.hears(0, 600);
        assert_eq!(tried.news(), ["(", "open it. please.)"]);
    }

    #[test]
    fn someone_listened_to_is_told_from_the_user_as_soon_as_it_is_known() {
        let mut tried = Tried::knowing_two(true);
        tried.says(&[5, 6, 5, 6]);
        assert_eq!(tried.news(), ["(", "by 7"], "while they speak");
        tried.hears(0, 1800);
        assert_eq!(tried.news(), ["they say they say)", "a voice"]);
        tried.says(&[2, 3, 2, 3]);
        tried.hears(0, 600);
        assert_eq!(tried.news(), ["(", "open it. open it.)"]);
        // A word of theirs is theirs too.
        tried.says(&[5, 6]);
        tried.hears(0, 1800);
        assert_eq!(tried.news(), ["(", "by 7", "they say)", "a voice"]);
    }

    #[test]
    fn what_two_people_say_in_one_breath_is_never_all_the_user_s() {
        for words in [[2, 3, 2, 3, 2, 5, 6, 5, 6, 5, 6, 5], [5, 6, 5, 6, 5, 2, 3, 2, 3, 2, 3, 2]] {
            let mut tried = Tried::knowing_two(true);
            tried.says(&words);
            tried.hears(0, 1800);
            let news = tried.news();
            assert_eq!(news[..2], ["(", "by 7"], "{news:?}");
            assert_eq!(news.iter().filter(|news| news.ends_with(')')).count(), 1);
        }
    }

    #[test]
    fn someone_it_only_knows_is_left_alone_even_for_a_word() {
        let mut tried = Tried::knowing_two(false);
        tried.says(&[5, 6]);
        tried.hears(0, 1800);
        assert_eq!(tried.news(), ["(", ")", "not them: they say"]);
        tried.says(&[5, 6, 5, 6]);
        tried.hears(0, 1800);
        assert_eq!(tried.news(), ["(", ")", "not them: they say they say"]);
        tried.says(&[2, 3]);
        tried.hears(0, 600);
        assert_eq!(tried.news(), ["(", "open it.)"]);
    }

    #[test]
    fn only_the_user_answers_what_only_they_can() {
        for heard in [true, false] {
            let mut tried = Tried::knowing_two(heard);
            let answers: Arc<Answers> = Arc::new(|text: &str| ["say", "open"].contains(&text));
            let asked = |theirs| Some(Asked { answers: answers.clone(), silence: Duration::from_millis(250), theirs });
            tried.told(Listen::Asked(asked(true)));
            tried.says(&[6]);
            tried.hears(0, 1800);
            let mut news = tried.news();
            news.retain(|news| news != "by 7");
            assert_eq!(news, ["(", ")", "not them: say"]);
            tried.says(&[2]);
            tried.hears(0, 600);
            assert_eq!(tried.news(), ["(", "open)"]);
            // Anyone answers the rest.
            tried.told(Listen::Asked(asked(false)));
            tried.says(&[6]);
            tried.hears(0, 1800);
            let news = tried.news();
            assert!(news.ends_with(&["say)".into(), "a voice".into()]) && news.contains(&"by 7".into()), "{news:?}");
        }
        // Someone nobody knows.
        let mut tried = Tried::knowing();
        let answers = Arc::new(|text: &str| text == "they say they say");
        tried.told(Listen::Asked(Some(Asked { answers, silence: Duration::from_millis(250), theirs: true })));
        tried.says(&[5, 6, 5, 6]);
        tried.hears(0, 1800);
        assert_eq!(tried.news(), ["(", ")", "not them: they say they say"]);
    }

    #[test]
    fn what_a_voice_is_known_by_is_told_only_while_it_is_learnt() {
        let mut tried = Tried::knowing();
        // Everyone is listened to meanwhile.
        tried.told(Listen::Learns(true));
        tried.told(Listen::Yours(None));
        tried.says(&[2, 3, 2, 3]);
        tried.hears(0, 600);
        let news = tried.news();
        assert_eq!(news[..2], ["(", "open it. open it.)"]);
        assert_eq!(news[2..], ["a voice"]);
        tried.told(Listen::Key(Key::Down));
        tried.told(Listen::Key(Key::Held));
        tried.says(&[2, 3, 2, 3, 4]);
        tried.hears(0, 200);
        tried.told(Listen::Key(Key::LetGo));
        tried.hears(0, 200);
        assert_eq!(tried.news()[1..], ["open it. open it. please.)", "a voice"]);
        tried.told(Listen::Learns(false));
        tried.says(&[5, 6, 5, 6]);
        tried.hears(0, 1800);
        assert_eq!(tried.news(), ["(", "they say they say)"]);
    }
}
