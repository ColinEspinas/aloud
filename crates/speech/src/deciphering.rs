//! The words in what is heard, found on a thread of their own while the user
//! speaks: what they say can be shown as they go, and is known by the time
//! they are taken to be done.

use crate::{
    Language, ahead,
    ending::{Ending, worded},
    hearing::RATE,
    models::{Model, Models},
};
use sherpa_onnx::{
    LinearResampler, OfflineModelConfig, OfflineRecognizer, OfflineRecognizerConfig,
    OfflineRecognizerResult, OfflineTransducerModelConfig, Wave,
};
use std::{
    io,
    path::PathBuf,
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicU64, Ordering},
        mpsc::{Receiver, Sender, channel},
    },
    time::{Duration, Instant},
};

/// The sound that comes between two looks at what is being said.
const EVERY: Duration = Duration::from_millis(400);
/// What is heard at once at most: past it, what was said before a pause is
/// taken as it was understood then, for the end not to take longer and longer.
const LONG: Duration = Duration::from_secs(12);
/// The silence that is kept after a word, and before the next: more says
/// nothing.
const KEPT: Duration = Duration::from_secs(1);

/// Less than this is no word.
const SHORT: Duration = Duration::from_millis(100);

/// The samples in what lasts `lasting`.
pub(crate) fn samples(lasting: Duration) -> usize {
    (lasting.as_secs_f64() * f64::from(RATE)) as usize
}

/// Below this, a sound is too brief to tell its language by itself: three
/// words of French are heard as English that sounds the same.
const BRIEF: Duration = Duration::from_millis(2200);
/// How much of what was said before it is then heard again, up to how long
/// after its last word, and what is left between the two.
const AGAIN: Duration = Duration::from_millis(1300);
const REST: Duration = Duration::from_millis(160);
const BETWEEN: Duration = Duration::from_millis(100);
/// How long that is waited for from the silence on, on a computer too busy to
/// have done it by the end of the turn: then it is taken as heard by itself.
const AWAITED: Duration = Duration::from_millis(400);
/// How early the first word may be placed, in seconds.
const EARLY: f32 = 0.2;
/// How sure the recogniser is of what is right however else it is heard.
const SURE: f32 = -0.07;
/// How sure it is of what helps it with what comes next, and the speech and
/// words there are in that.
const KNOWN: f32 = -0.15;
const TELLING: Duration = Duration::from_millis(800);
const WORDS: usize = 3;

/// What was understood of a sound.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Understood {
    pub text: String,
    /// How sure of it the recogniser is: 0 when it is certain, and less when
    /// it is not.
    pub sure: f32,
}

/// A word, and from when to when it is said, in seconds.
#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    pub text: String,
    pub from: f32,
    pub to: f32,
}

/// How long the last sound of a word is taken to last.
const SOUND: f32 = 0.16;

/// The words among `tokens`, each said at the time it has. One begins where
/// there is a space; what ends a sentence is of the word before.
fn words(tokens: &[String], times: &[f32]) -> Vec<Word> {
    let mut words: Vec<Word> = Vec::new();
    for (n, token) in tokens.iter().enumerate() {
        let at = times.get(n).copied().unwrap_or_default();
        match words.last_mut() {
            Some(word) if !token.starts_with(' ') => {
                word.text.push_str(token);
                if token.chars().any(char::is_alphanumeric) {
                    word.to = at + SOUND;
                }
            }
            before => {
                // Two words don't overlap.
                if let Some(before) = before {
                    before.to = before.to.min(at).max(before.from);
                }
                words.push(Word { text: token.trim_start().into(), from: at, to: at + SOUND });
            }
        }
    }
    words.retain(|word| !word.text.is_empty());
    words
}

/// The end of something said before, heard again with what is brief: it
/// tells which language is spoken, and how.
#[derive(Clone, Debug, PartialEq)]
pub struct Earlier(Arc<[f32]>);

impl Earlier {
    /// From a sound in which speech ends at `end`.
    fn new(sound: &[f32], end: usize) -> Self {
        let from = end.saturating_sub(samples(AGAIN));
        let to = (end + samples(REST)).min(sound.len());
        Self(sound[from.min(to)..to].into())
    }

    /// From the sample of `language` that comes with the recogniser, for
    /// when nothing was said yet.
    pub fn sample(models: &Models, language: Language) -> Option<Self> {
        let file = format!("test_wavs/{}.wav", language.code());
        let file = models.path(Model::Recogniser).join(file);
        if !file.is_file() {
            return None;
        }
        let wave = Wave::read(&file.display().to_string())?;
        let sound = match wave.sample_rate() {
            rate if rate == RATE as i32 => wave.samples().to_vec(),
            rate => LinearResampler::create(rate, RATE as i32)?.resample(wave.samples(), true),
        };
        let least = 0.04 * loudest(&sound);
        let end = sound.iter().rposition(|sample| sample.abs() > least)?;
        Some(Self::new(&sound, end))
    }
}

fn loudest(sound: &[f32]) -> f32 {
    sound.iter().fold(0.0, |most, sample| most.max(sample.abs()))
}

/// How loud what is said in `sound` is, whatever the silence around it.
fn loudness(sound: &[f32]) -> f32 {
    let least = 0.05 * loudest(sound);
    let (sum, count) = sound
        .iter()
        .filter(|sample| sample.abs() > least)
        .fold((0.0, 0), |(sum, count), sample| (sum + sample * sample, count + 1));
    (sum / count.max(1) as f32).sqrt()
}

/// What was understood, from the token `from` on.
fn understood(result: &OfflineRecognizerResult, from: usize) -> Understood {
    let text = result.tokens[from..].concat();
    let sure = result.ys_log_probs.get(from..).unwrap_or_default();
    Understood {
        text: text.trim().to_string(),
        sure: sure.iter().sum::<f32>() / sure.len().max(1) as f32,
    }
}

/// `text` without what ended the sentence before, and with a capital.
fn begun(text: &str) -> String {
    let text = text.trim_start_matches(|sign: char| !sign.is_alphanumeric());
    let mut letters = text.chars();
    letters
        .next()
        .map(|first| first.to_uppercase().chain(letters).collect())
        .unwrap_or_default()
}

/// Which of two ways a sound was understood is right: `after` something else,
/// or `alone`.
fn surer(after: Understood, alone: Understood) -> Understood {
    let words = |text: &str| -> String {
        let letters = text.chars().filter(|letter| letter.is_alphanumeric());
        letters.flat_map(char::to_lowercase).collect()
    };
    // The same, but for the sign that says it is over: someone would be
    // waited for with nothing more to say.
    if worded(&after.text) && words(&after.text) == words(&alone.text) {
        return match Ending::of(&alone.text) {
            Ending::Whole => alone,
            _ => after,
        };
    }
    // Little is made of what is no word by itself.
    let least = if worded(&alone.text) {
        alone.sure.min(SURE)
    } else {
        SURE
    };
    if worded(&after.text) && after.sure >= least {
        after
    } else {
        alone
    }
}

/// Finds the words in a sound, whatever the language.
pub struct Recogniser(OfflineRecognizer);

/// The last one that was read, while something uses it.
static SHARED: Mutex<Option<(PathBuf, Weak<Recogniser>)>> = Mutex::new(None);

impl Recogniser {
    /// The one that is there already, or another: it takes close to a gigabyte.
    pub fn shared(models: &Models) -> Option<Arc<Self>> {
        let mut shared = SHARED.lock().unwrap_or_else(|error| error.into_inner());
        let place = models.path(Model::Recogniser);
        if let Some((from, there)) = &*shared
            && *from == place
            && let Some(there) = there.upgrade()
        {
            return Some(there);
        }
        let read = Arc::new(Self::load(models)?);
        *shared = Some((place, Arc::downgrade(&read)));
        Some(read)
    }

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
        self.understand(sound, None).text
    }

    /// The words in `sound`, and when each is said.
    pub fn words(&self, sound: &[f32]) -> Vec<Word> {
        let Some(result) = self.hear(sound) else { return Vec::new() };
        words(&result.tokens, result.timestamps.as_deref().unwrap_or_default())
    }

    /// What is said in `sound`, after `earlier` when it is given.
    pub fn understand(&self, sound: &[f32], earlier: Option<&Earlier>) -> Understood {
        match earlier {
            Some(earlier) => self.after(earlier, sound),
            None => self
                .hear(sound)
                .map(|result| understood(&result, 0))
                .unwrap_or_default(),
        }
    }

    fn hear(&self, sound: &[f32]) -> Option<OfflineRecognizerResult> {
        // The engine ends the program when it is given next to nothing.
        if sound.len() < samples(SHORT) {
            return None;
        }
        let stream = self.0.create_stream();
        // All of it at once: it takes no more after that.
        stream.accept_waveform(RATE as i32, sound);
        self.0.decode(&stream);
        stream.get_result()
    }

    fn after(&self, Earlier(earlier): &Earlier, sound: &[f32]) -> Understood {
        // As loud as each other, and in the same room: one is louder than
        // the other would be taken for the one who speaks.
        let gain = loudness(sound) / loudness(earlier).max(1e-6);
        let mut both: Vec<f32> = earlier.iter().map(|sample| sample * gain).collect();
        both.extend(&sound[..samples(BETWEEN).min(sound.len())]);
        let begins = both.len() as f32 / RATE as f32 - EARLY;
        both.extend(sound);
        let Some(result) = self.hear(&both) else {
            return Understood::default();
        };
        let times = result.timestamps.as_deref().unwrap_or_default();
        // From the first word on, and not from the end of the last one before.
        let from = result
            .tokens
            .iter()
            .zip(times)
            .position(|(token, time)| *time >= begins && token.starts_with(' '))
            .unwrap_or(result.tokens.len());
        let Understood { text, sure } = understood(&result, from);
        Understood {
            text: begun(&text),
            sure,
        }
    }
}

/// The threads an engine works on: more than four gain nothing.
fn threads() -> i32 {
    let cores = std::thread::available_parallelism().map_or(4, usize::from);
    (cores / 2).clamp(1, 4) as i32
}

struct Asked {
    of: u64,
    sound: Vec<f32>,
    earlier: Option<Earlier>,
}

struct Deciphered {
    of: u64,
    what: Understood,
    took: Duration,
}

/// How the words of a sound are found, after others or by itself.
type Understand = dyn Fn(&[f32], Option<&Earlier>) -> Understood + Send + Sync;

/// The threads that decipher, each one sound after the other: one for what is
/// shown, one for what is said, which the first never makes wait.
pub(crate) struct Deciphering {
    glances: Sender<Asked>,
    sounds: Sender<Asked>,
    texts: Receiver<Deciphered>,
    last: u64,
    /// The last sound that is not a glance: those before are of less use.
    latest: Arc<AtomicU64>,
}

impl Deciphering {
    pub fn start(
        understand: impl Fn(&[f32], Option<&Earlier>) -> Understood + Send + Sync + 'static,
    ) -> io::Result<Self> {
        let understand: Arc<Understand> = Arc::new(understand);
        let latest = Arc::new(AtomicU64::new(0));
        let (told, texts) = channel();
        let start = |name: &str, glances: bool| -> io::Result<Sender<Asked>> {
            let (sounds, asked) = channel::<Asked>();
            let (understand, told) = (understand.clone(), told.clone());
            let latest = latest.clone();
            std::thread::Builder::new().name(name.into()).spawn(move || {
                ahead::of_the_rest();
                while let Ok(Asked { of, sound, earlier }) = asked.recv() {
                    let at = Instant::now();
                    // They went on since: how else it could be heard is of
                    // no use, and would make what they say now wait.
                    let late =
                        !glances && earlier.is_some() && of < latest.load(Ordering::Relaxed);
                    let what = if late {
                        Understood::default()
                    } else {
                        understand(&sound, earlier.as_ref())
                    };
                    let took = at.elapsed();
                    if told.send(Deciphered { of, what, took }).is_err() {
                        break;
                    }
                }
            })?;
            Ok(sounds)
        };
        Ok(Self {
            glances: start("glances", true)?,
            sounds: start("deciphering", false)?,
            texts,
            last: 0,
            latest,
        })
    }

    fn ask(&mut self, sound: Vec<f32>, earlier: Option<Earlier>) -> u64 {
        self.last += 1;
        let of = self.last;
        self.latest.store(of, Ordering::Relaxed);
        let _ = self.sounds.send(Asked { of, sound, earlier });
        of
    }

    fn ask_glance(&mut self, sound: Vec<f32>, earlier: Option<Earlier>) -> u64 {
        self.last += 1;
        let of = self.last;
        let _ = self.glances.send(Asked { of, sound, earlier });
        of
    }

    /// Waits for the text of the sound `of`.
    fn wait(&self, of: u64) -> String {
        while let Ok(text) = self.texts.recv() {
            if text.of == of {
                return text.what.text;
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
    /// The same sound, after what was said before it.
    Again { upto: usize },
}

/// What the user is saying.
#[derive(Default)]
pub(crate) struct Saying {
    /// All that is heard of them, but for what is `settled`.
    sound: Vec<f32>,
    settled: String,
    /// What was understood of `sound` at the last pause, and how much of it
    /// that was.
    paused: (usize, Understood),
    /// What was said before, by the user if they said something.
    earlier: Option<Earlier>,
    /// Where in `sound` they were last heard to speak.
    spoken: usize,
    asked: Vec<(u64, Why)>,
    /// Until when what is heard again is worth waiting for.
    awaited: Option<Instant>,
    /// How much of `sound` had come at the last look.
    looked: usize,
    /// The computer is left alone until then.
    rest: Option<Instant>,
    /// Whether they spoke since the last pause.
    spoke: bool,
    /// The last look at it found no word.
    wordless: bool,
    /// It may not be for the one who listens: it is deciphered at the pauses
    /// only, and shown to nobody.
    pub doubted: bool,
    partly: String,
    /// What of it was told already.
    told: String,
}

impl Saying {
    pub fn new(before: Vec<f32>, earlier: Option<Earlier>) -> Self {
        Self {
            spoken: before.len(),
            sound: before,
            earlier,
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
        if voiced {
            self.spoken = self.sound.len();
        } else {
            self.waits();
        }
        while let Ok(text) = deciphering.texts.try_recv() {
            self.deciphered(text);
        }
        // A sound without words may have no pause, nor an end.
        let endless = (self.doubted || self.wordless)
            && self.asked.is_empty()
            && self.sound.len() >= self.paused.0 + samples(LONG);
        if (pausing || endless) && self.spoke {
            self.pause(deciphering);
        } else if voiced
            && !self.doubted
            && self.asked.is_empty()
            && self.sound.len() >= self.looked + samples(EVERY)
            && self.rest.is_none_or(|until| Instant::now() >= until)
        {
            self.looked = self.sound.len();
            let new = self.sound[self.paused.0..].to_vec();
            let asked = deciphering.ask_glance(new, self.helped());
            self.asked.push((asked, Why::Glance));
        }
        (self.partly != self.told).then(|| {
            self.told.clone_from(&self.partly);
            self.partly.clone()
        })
    }

    /// Lets go of the silence they are waited for in, but for its two ends:
    /// it may last as long as they like.
    fn waits(&mut self) {
        let from = self.spoken + samples(KEPT);
        let to = self.sound.len().saturating_sub(samples(KEPT));
        if !self.spoke && self.looked <= from && from < to {
            self.sound.drain(from..to);
        }
    }

    /// Lets go of what was understood so far, which was of no use. What is
    /// brief is heard again with what follows: a name is better known so.
    pub fn forget(&mut self) {
        self.settled.clear();
        self.partly.clear();
        self.told.clear();
        if self.paused.0 >= samples(BRIEF) && self.asked.is_empty() {
            self.drops(self.paused.0);
        }
    }

    /// The last `long` of what was heard, for another to begin with.
    pub fn last(&self, long: usize) -> Vec<f32> {
        self.sound[self.sound.len().saturating_sub(long)..].to_vec()
    }

    /// What was heard up to there is done with.
    fn drops(&mut self, upto: usize) {
        self.sound.drain(..upto);
        self.looked = self.looked.saturating_sub(upto);
        self.spoken = self.spoken.saturating_sub(upto);
        self.paused = Default::default();
    }

    /// Has all of it deciphered, for the end to be known if this is it.
    fn pause(&mut self, deciphering: &mut Deciphering) -> u64 {
        self.spoke = false;
        self.looked = self.sound.len();
        let upto = self.sound.len();
        // All of it says more than a part does, and later.
        self.asked.retain(|(_, why)| *why != Why::Glance);
        // By itself first: that is all there is when time runs out.
        let asked = deciphering.ask(self.sound.clone(), None);
        self.asked.push((asked, Why::Pause { upto }));
        if let Some(earlier) = self.helped() {
            let again = deciphering.ask(self.sound.clone(), Some(earlier));
            self.asked.push((again, Why::Again { upto }));
            self.awaited = Some(Instant::now() + AWAITED);
        }
        asked
    }

    /// What was said before, when what is said now is too brief to do without.
    fn helped(&self) -> Option<Earlier> {
        self.earlier.clone().filter(|_| self.brief())
    }

    fn deciphered(&mut self, Deciphered { of, what, took }: Deciphered) {
        // Anything else was asked of what someone said before.
        let Some(at) = self.asked.iter().position(|(asked, _)| *asked == of) else {
            return;
        };
        // Two thirds of the time are left to the rest of the computer.
        self.rest = Some(Instant::now() + took * 2);
        match self.asked.remove(at).1 {
            Why::Glance => {
                self.wordless = !worded(&what.text);
                if !self.wordless {
                    self.partly = joined(&[&self.settled, &self.paused.1.text, &what.text]);
                }
            }
            Why::Pause { upto } => {
                if upto >= samples(LONG) && self.asked.is_empty() {
                    // Music and noise too: they would be kept without end.
                    if worded(&what.text) {
                        self.settled = joined(&[&self.settled, &what.text]);
                    }
                    self.drops(upto);
                } else {
                    self.paused = (upto, what);
                }
                // Not shown when it may be put right in a moment.
                if !self.asked.contains(&(of + 1, Why::Again { upto })) {
                    self.show();
                }
            }
            Why::Again { upto } => {
                if upto == self.paused.0 {
                    self.paused.1 = surer(what, std::mem::take(&mut self.paused.1));
                    self.show();
                }
            }
        }
    }

    fn show(&mut self) {
        let said = self.said();
        if worded(&said) {
            self.partly = said;
        }
    }

    fn said(&self) -> String {
        joined(&[&self.settled, &self.paused.1.text])
    }

    /// How what they said so far ends, now that they are silent. Waits for
    /// it to be deciphered.
    /// `answers` tells what answers what they are asked, when they are.
    pub fn ending(&mut self, deciphering: &mut Deciphering, answers: Option<&crate::hearing::Answers>) -> Ending {
        self.known(deciphering);
        let said = self.said();
        if answers.is_some_and(|answers| answers(&said)) {
            return Ending::Answer;
        }
        Ending::of(&said)
    }

    /// Waits for all of it to be deciphered.
    fn known(&mut self, deciphering: &mut Deciphering) {
        let last = if self.spoke {
            Some(self.pause(deciphering))
        } else {
            let pause = |(_, why): &&(u64, Why)| matches!(why, Why::Pause { .. });
            self.asked.iter().rfind(pause).map(|(asked, _)| *asked)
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
        while let Some(awaited) = self.awaited
            && self.asked.iter().any(|(_, why)| matches!(why, Why::Again { .. }))
            && let left = awaited.saturating_duration_since(Instant::now())
            && let Ok(text) = deciphering.texts.recv_timeout(left)
        {
            self.deciphered(text);
        }
    }

    /// Whether little enough was said for its words to be worth looking for
    /// at the first silence.
    pub fn brief(&self) -> bool {
        self.sound.len() < samples(BRIEF) && self.settled.is_empty()
    }

    /// All they said, now that they are done, and what of it helps with what
    /// they say next.
    pub fn end(mut self, deciphering: &mut Deciphering) -> (String, Option<Earlier>) {
        self.known(deciphering);
        let Understood { text, sure } = &self.paused.1;
        let helps = *sure >= KNOWN
            && text.split_whitespace().count() >= WORDS
            && self.spoken >= samples(TELLING);
        let earlier = helps.then(|| Earlier::new(&self.sound, self.spoken));
        (self.said(), earlier)
    }
}

/// The words of `sound`, waited for.
pub(crate) fn now(sound: Vec<f32>, deciphering: &mut Deciphering) -> String {
    let asked = deciphering.ask(sound, None);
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

    #[test]
    fn a_word_is_said_from_its_first_sound_to_its_last() {
        let tokens = [" The", " chair", "s", ".", " Yes"].map(String::from);
        let words = super::words(&tokens, &[0.4, 0.6, 1.2, 1.3, 1.3]);
        let texts: Vec<&str> = words.iter().map(|word| word.text.as_str()).collect();
        assert_eq!(texts, ["The", "chairs.", "Yes"]);
        assert_eq!((words[1].from, words[1].to, words[2].from), (0.6, 1.3, 1.3));
        // Without their times, there are still words.
        assert_eq!(super::words(&tokens, &[]).len(), 3);
    }

    /// Each second of sound is a word: the number its samples are.
    fn words() -> Deciphering {
        Deciphering::start(|sound, _| {
            let words: Vec<String> = sound
                .chunks(SECOND)
                .filter(|second| second[0] > 0.0)
                .map(|second| second[0].to_string())
                .collect();
            Understood {
                text: words.join(" "),
                sure: 0.0,
            }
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
    fn of_two_ways_to_understand_the_surer_is_kept() {
        let of = |text: &str, sure| Understood {
            text: text.into(),
            sure,
        };
        let kept = |after, alone| surer(after, alone).text;
        let (right, wrong) = (of("Teste celle-là.", -0.1), of("Best seller.", -0.45));
        assert_eq!(kept(right.clone(), wrong.clone()), right.text);
        assert_eq!(kept(wrong, right.clone()), right.text);
        // That it is over is heard one way or the other.
        assert_eq!(kept(of("Ça marche", -0.01), of("Ça marche.", -0.2)), "Ça marche.");
        assert_eq!(kept(of("Ça marche.", -0.3), of("Ça marche", -0.1)), "Ça marche.");
        // A cough is no word, whatever was said before it.
        assert_eq!(kept(of("Lui.", -0.3), of("Uh", -0.9)), "Uh");
        assert_eq!(kept(of("Oui.", -0.3), of("", 0.0)), "");
    }

    /// A phrase heard as something else by itself than `after` another, which
    /// takes `lasting` to find.
    fn heard_twice(after: &'static str, lasting: u64) -> (Saying, Deciphering) {
        let deciphering = Deciphering::start(move |_, earlier| {
            let (text, sure) = match earlier {
                Some(_) => (after, -0.1),
                None => ("Best seller.", -0.5),
            };
            std::thread::sleep(Duration::from_millis(earlier.map_or(1, |_| lasting)));
            Understood {
                text: text.into(),
                sure,
            }
        });
        let earlier = Earlier(vec![1.0; SECOND].into());
        let saying = Saying::new(vec![1.0; SECOND], Some(earlier));
        (saying, deciphering.expect("threads"))
    }

    #[test]
    fn a_brief_phrase_is_heard_after_what_came_before_it() {
        let (mut saying, mut deciphering) = heard_twice("Teste celle-là,", 40);
        saying.pause(&mut deciphering);
        assert_eq!(saying.ending(&mut deciphering, None), Ending::Hanging);
        let told = saying.hear(&[], false, false, &mut deciphering);
        assert_eq!(told.as_deref(), Some("Teste celle-là,"));
        assert_eq!(saying.end(&mut deciphering).0, "Teste celle-là,");
    }

    #[test]
    fn a_busy_computer_does_not_make_the_user_wait() {
        let (mut saying, mut deciphering) = heard_twice("Teste celle-là,", 5000);
        saying.pause(&mut deciphering);
        let at = Instant::now();
        assert_eq!(saying.ending(&mut deciphering, None), Ending::Whole);
        assert_eq!(saying.end(&mut deciphering).0, "Best seller.");
        assert!(at.elapsed() < AWAITED * 3);
    }

    #[test]
    fn who_goes_on_is_not_kept_waiting_by_what_they_said_before() {
        // Far from what is waited for: the machine may be busy.
        let (mut saying, mut deciphering) = heard_twice("Teste celle-là.", 60);
        let at = Instant::now();
        for _ in 0..20 {
            saying.pause(&mut deciphering);
        }
        assert_eq!(saying.end(&mut deciphering).0, "Teste celle-là.");
        assert!(at.elapsed() < Duration::from_millis(20 * 60));
    }

    #[test]
    fn a_glance_that_comes_late_is_not_shown() {
        let (mut saying, mut deciphering) = heard_twice("Teste celle", 60);
        saying.hear(&[1.0; 16], true, false, &mut deciphering);
        assert_eq!(saying.asked, [(1, Why::Glance)]);
        saying.earlier = None;
        saying.pause(&mut deciphering);
        assert_eq!(saying.ending(&mut deciphering, None), Ending::Whole);
        std::thread::sleep(Duration::from_millis(90));
        let told = saying.hear(&[], false, false, &mut deciphering);
        assert_eq!(told.as_deref(), Some("Best seller."));
        assert_eq!(saying.end(&mut deciphering).0, "Best seller.");
    }

    #[test]
    fn what_comes_after_a_sentence_begins_one() {
        assert_eq!(begun(". celle de droite."), "Celle de droite.");
        assert_eq!(begun("écris bonjour"), "Écris bonjour");
        assert_eq!(begun(" , "), "");
    }

    #[test]
    fn what_helps_with_the_next_words_is_the_end_of_the_last_ones() {
        let mut deciphering = words();
        let mut saying = Saying::new(vec![1.0; SECOND], None);
        say(&mut saying, 2, &mut deciphering);
        assert_eq!(saying.end(&mut deciphering).1, None, "two words say little");
        let mut saying = Saying::new(vec![1.0; SECOND], None);
        for word in [2, 3] {
            say(&mut saying, word, &mut deciphering);
        }
        pause(&mut saying, &mut deciphering);
        let (_, earlier) = saying.end(&mut deciphering);
        let Earlier(sound) = earlier.expect("something to go by");
        assert_eq!(sound.len(), samples(AGAIN + REST));
        assert_eq!((sound[0], sound[samples(AGAIN)]), (2.0, 0.0));
    }

    #[test]
    fn how_it_ends_is_known_before_it_does() {
        let mut deciphering = Deciphering::start(|_, _| Understood {
            text: "Open the".into(),
            sure: 0.0,
        })
        .expect("a thread");
        let mut saying = Saying::new(vec![1.0; SECOND], None);
        pause(&mut saying, &mut deciphering);
        assert_eq!(saying.ending(&mut deciphering, None), Ending::Hanging);
        // What is known then is still told.
        let told = saying.hear(&[0.0], false, true, &mut deciphering);
        assert_eq!(told.as_deref(), Some("Open the"));
        assert_eq!(saying.hear(&[0.0], false, true, &mut deciphering), None);
        assert_eq!(saying.end(&mut deciphering).0, "Open the");
    }

    #[test]
    fn what_is_said_is_known_from_the_pause_that_ends_it() {
        let mut deciphering = words();
        let mut saying = Saying::new(vec![1.0; SECOND], None);
        say(&mut saying, 2, &mut deciphering);
        pause(&mut saying, &mut deciphering);
        let asked = deciphering.last;
        assert_eq!(saying.end(&mut deciphering).0, "1 2");
        assert_eq!(deciphering.last, asked, "nothing is deciphered twice");
    }

    #[test]
    fn a_pause_that_isn_t_the_end_loses_nothing() {
        let mut deciphering = words();
        let mut saying = Saying::new(vec![1.0; SECOND], None);
        pause(&mut saying, &mut deciphering);
        say(&mut saying, 3, &mut deciphering);
        // Done with no pause noticed.
        assert_eq!(saying.end(&mut deciphering).0, "1 3");
    }

    #[test]
    fn a_long_speech_is_taken_a_part_at_a_time() {
        let mut deciphering = words();
        let mut saying = Saying::new(vec![1.0; SECOND], None);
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
        assert_eq!(saying.end(&mut deciphering).0, all.join(" "));
    }

    /// What a sound that is never a word leaves, `pausing` every four seconds
    /// or never.
    fn noise(pausing: bool, doubted: bool) -> (Saying, Deciphering) {
        let mut deciphering =
            Deciphering::start(|_, _| Understood::default()).expect("a thread");
        let mut saying = Saying::new(Vec::new(), None);
        saying.doubted = doubted;
        for second in 0..300 {
            for tenth in 0..10 {
                let pauses = pausing && second % 4 == 3 && tenth > 6;
                saying.hear(&vec![0.1; SECOND / 10], !pauses, pauses, &mut deciphering);
                // As long as it takes for the text to come.
                while !saying.asked.is_empty() {
                    std::thread::sleep(Duration::from_micros(100));
                    saying.hear(&[], false, false, &mut deciphering);
                }
                saying.rest = None;
                let kept = saying.sound.len() / SECOND;
                assert!(kept < 20, "{kept} s are kept after {second}");
            }
        }
        (saying, deciphering)
    }

    #[test]
    fn a_sound_without_words_is_not_kept_without_end() {
        for (pausing, doubted) in [(true, false), (false, false), (true, true), (false, true)] {
            let (mut saying, mut deciphering) = noise(pausing, doubted);
            // Who speaks at last is heard.
            deciphering = words_after(deciphering);
            say(&mut saying, 7, &mut deciphering);
            assert_eq!(saying.end(&mut deciphering).0.split(' ').next_back(), Some("7"));
        }
    }

    /// The same threads can't understand otherwise: others can.
    fn words_after(before: Deciphering) -> Deciphering {
        let mut after = words();
        after.last = before.last;
        after
    }

    #[test]
    fn a_long_silence_is_not_kept_and_what_follows_is_heard() {
        let mut deciphering = words();
        let mut saying = Saying::new(vec![1.0; SECOND], None);
        pause(&mut saying, &mut deciphering);
        for _ in 0..600 {
            saying.hear(&vec![0.0; SECOND / 10], false, true, &mut deciphering);
        }
        assert!(saying.sound.len() <= 4 * SECOND, "{} s", saying.sound.len() / SECOND);
        // Its two ends are there: a word isn't joined to the next.
        assert_eq!(saying.sound[SECOND..].len() % SECOND, 0);
        say(&mut saying, 3, &mut deciphering);
        assert_eq!(saying.end(&mut deciphering).0, "1 3");
    }

    #[test]
    fn what_may_not_be_for_it_is_deciphered_at_the_pauses_only() {
        let mut deciphering = words();
        let mut saying = Saying::new(vec![1.0; SECOND], None);
        saying.doubted = true;
        say(&mut saying, 2, &mut deciphering);
        assert_eq!(deciphering.last, 0, "nothing is looked at while they speak");
        pause(&mut saying, &mut deciphering);
        assert_eq!(deciphering.last, 1);
        let mut told = None;
        while told.is_none() {
            told = saying.hear(&[], false, false, &mut deciphering);
        }
        assert_eq!(told.as_deref(), Some("1 2"));
        // It wasn't: the next words are heard without them.
        saying.forget();
        say(&mut saying, 3, &mut deciphering);
        assert_eq!(saying.end(&mut deciphering).0, "3");
    }

    #[test]
    fn little_is_heard_again_with_what_follows_it() {
        let mut deciphering = words();
        let mut saying = Saying::new(vec![1.0; SECOND], None);
        saying.doubted = true;
        saying.hear(&vec![0.0; SECOND / 4], false, true, &mut deciphering);
        while saying.hear(&[], false, false, &mut deciphering).is_none() {}
        saying.forget();
        assert_eq!(saying.sound.len(), SECOND * 5 / 4);
        assert_eq!(saying.end(&mut deciphering).0, "1");
    }

    #[test]
    fn what_was_asked_of_a_turn_before_is_not_said_in_this_one() {
        let mut deciphering = words();
        let mut before = Saying::new(vec![1.0; SECOND], None);
        pause(&mut before, &mut deciphering);
        // The microphone is turned off, then on.
        drop(before);
        let mut saying = Saying::new(vec![2.0; SECOND], None);
        pause(&mut saying, &mut deciphering);
        assert_eq!(saying.end(&mut deciphering).0, "2");
    }
}
