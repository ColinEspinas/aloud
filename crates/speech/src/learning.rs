//! The user's voice, learnt from a few sentences they read aloud, on a thread
//! of its own. It takes neither their words nor the model that finds them:
//! they can read while that one is still being downloaded.

use crate::{
    ahead,
    deciphering::samples,
    hearing::{Clean, Detector, WINDOW, detector},
    models::{Model, Models},
    prints::{Print, Prints},
    whose::Finds,
};
use std::{
    collections::VecDeque,
    io,
    sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    time::Duration,
};

/// How much speech there is in a sentence that is read, and the silence after
/// it. Who reads slowly stops for longer in the middle of less.
const ENOUGH: Duration = Duration::from_millis(2800);
const OVER: Duration = Duration::from_millis(900);
const SLOWLY: Duration = Duration::from_millis(1800);
/// Less than this is a cough, or a word said to someone.
const LITTLE: Duration = Duration::from_millis(1400);
/// The most that is kept of a sentence: someone goes on talking.
const MOST: Duration = Duration::from_secs(20);
/// A sentence is looked at by parts about as long as this, for someone else to
/// be found in one of them.
const PART: Duration = Duration::from_millis(2000);
/// How alike two parts of what one person reads are at least, and two
/// sentences of theirs. Measured with `examples/yours.rs`.
const PARTS: f32 = 0.22;
const SENTENCES: f32 = 0.24;
/// How often it is seen whether the models have come.
const SEEN: Duration = Duration::from_millis(200);

/// What became of what was read.
#[derive(Clone, Debug, PartialEq)]
pub enum Read {
    /// A sentence was, and this is what the voice is known by from all that
    /// were.
    Sentence(Print),
    /// Someone else was heard too: nothing of it is kept.
    NotAlone,
    /// Nobody's voice can be learnt.
    Failed,
}

/// Starts to listen to who reads, once the models are there: what is said
/// until then isn't lost. It stops when nobody has sound for it any more.
pub fn start(models: Models, read: impl Fn(Read) + Send + 'static) -> io::Result<Sender<Clean>> {
    let (sender, receiver) = channel();
    std::thread::Builder::new().name("learning".into()).spawn(move || {
        ahead::of_the_rest();
        let Some(before) = comes(&models, &receiver) else { return };
        let Some(mut reading) = Reading::load(&models) else {
            log::warn!("learning: a model can't be read");
            read(Read::Failed);
            return;
        };
        for sound in before.into_iter().chain(receiver) {
            reading.hears(sound).into_iter().for_each(&read);
        }
    })?;
    Ok(sender)
}

/// Waits for the models: what was heard meanwhile, or nothing if it is no
/// longer wanted.
fn comes(models: &Models, receiver: &Receiver<Clean>) -> Option<Vec<Clean>> {
    let mut before = Vec::new();
    loop {
        if models.missing(&[Model::Activity, Model::Speaker]).is_empty() {
            return Some(before);
        }
        match receiver.recv_timeout(SEEN) {
            Ok(sound) => before.push(sound),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return None,
        }
    }
}

/// What listens to who reads, on whatever thread it is.
pub struct Reading {
    detector: Box<dyn Detector>,
    finds: Finds,
    waiting: Clean,
    /// What was read since the last sentence, but for the silences, and how
    /// long the last of these is.
    voiced: VecDeque<f32>,
    silent: usize,
    /// What the voice is known by from each sentence.
    read: Vec<Print>,
    /// The same of the last one, when it wasn't that voice.
    other: Option<Print>,
}

impl Reading {
    pub fn load(models: &Models) -> Option<Self> {
        // The engine ends the program when a file isn't there.
        if !models.has(Model::Activity) {
            return None;
        }
        let (detector, prints) = (detector(models)?, Prints::load(models)?);
        Some(Self::with(Box::new(detector), Box::new(move |sound| prints.of(sound))))
    }

    fn with(detector: Box<dyn Detector>, finds: Finds) -> Self {
        Self {
            detector,
            finds,
            waiting: Clean::default(),
            voiced: VecDeque::new(),
            silent: 0,
            read: Vec::new(),
            other: None,
        }
    }

    /// Takes in more sound, and says what was read by then.
    pub fn hears(&mut self, sound: Clean) -> Vec<Read> {
        self.waiting.voice.extend(sound.voice);
        self.waiting.words.extend(sound.words);
        let mut read = Vec::new();
        while self.waiting.voice.len().min(self.waiting.words.len()) >= WINDOW {
            let voice: Vec<f32> = self.waiting.voice.drain(..WINDOW).collect();
            let words: Vec<f32> = self.waiting.words.drain(..WINDOW).collect();
            read.extend(self.window(&voice, &words));
        }
        read
    }

    fn window(&mut self, voice: &[f32], words: &[f32]) -> Option<Read> {
        if self.detector.hears(voice) {
            self.voiced.extend(words);
            self.voiced.drain(..self.voiced.len().saturating_sub(samples(MOST)));
            self.silent = 0;
            return None;
        }
        self.silent += WINDOW;
        let over = if self.voiced.len() >= samples(ENOUGH) { OVER } else { SLOWLY };
        if self.silent < samples(over) {
            return None;
        }
        let said: Vec<f32> = self.voiced.drain(..).collect();
        if said.len() < samples(LITTLE) { None } else { self.says(&said) }
    }

    /// Takes in a whole sentence.
    fn says(&mut self, said: &[f32]) -> Option<Read> {
        let parts = (said.len() / samples(PART)).max(1);
        let parts: Vec<Print> =
            said.chunks(said.len().div_ceil(parts)).filter_map(|part| (self.finds)(part)).collect();
        let alone = parts.iter().enumerate().all(|(at, one)| {
            parts[..at].iter().all(|other| one.like(other) >= PARTS)
        });
        if !alone {
            return Some(Read::NotAlone);
        }
        let print = (self.finds)(said)?;
        let is_like = |other: &Print| other.like(&print) >= SENTENCES;
        if !Print::of_all(&self.read).is_none_or(|read| is_like(&read)) {
            // The same voice twice in a row is that of who reads: it is the
            // first sentence that someone else said.
            match self.other.take().filter(is_like) {
                Some(other) if self.read.len() == 1 => self.read = vec![other],
                _ => {
                    self.other = Some(print);
                    return Some(Read::NotAlone);
                }
            }
        }
        self.other = None;
        self.read.push(print);
        Print::of_all(&self.read).map(Read::Sentence)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{hearing::RATE, prints::tests::voice};

    /// Any sound is speech.
    struct Loud;

    impl Detector for Loud {
        fn hears(&mut self, sound: &[f32]) -> bool {
            sound.iter().any(|sample| *sample != 0.0)
        }
        fn reset(&mut self) {}
    }

    /// Each sound is as loud as the number of the voice it is of.
    fn tried() -> Reading {
        Reading::with(
            Box::new(Loud),
            Box::new(|sound: &[f32]| {
                let all: Vec<Print> = sound.iter().step_by(WINDOW).map(|at| voice(*at as usize, 0.032)).collect();
                Print::of_all(&all)
            }),
        )
    }

    fn sound(who: usize, seconds: f32) -> Clean {
        let sound = vec![who as f32; (seconds * RATE as f32) as usize];
        Clean { voice: sound.clone(), words: sound }
    }

    /// Reads these, each a voice and for how long, then stops for a second.
    fn reads(reading: &mut Reading, said: &[(usize, f32)]) -> Vec<Read> {
        let mut read: Vec<Read> = said.iter().flat_map(|(who, long)| reading.hears(sound(*who, *long))).collect();
        read.extend(reading.hears(sound(0, 1.0)));
        read
    }

    fn print(read: &[Read]) -> &Print {
        match read {
            [Read::Sentence(print)] => print,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_voice_is_known_from_all_the_sentences_that_were_read() {
        let mut reading = tried();
        assert!((print(&reads(&mut reading, &[(1, 5.0)])).heard() - 5.0).abs() < 0.1);
        // A cough, then a pause in the middle.
        assert_eq!(reads(&mut reading, &[(3, 0.4), (0, 2.0)]), []);
        let read = reads(&mut reading, &[(1, 2.0), (0, 0.6), (1, 2.0)]);
        let print = print(&read);
        assert!((print.heard() - 9.0).abs() < 0.2 && print.like(&voice(1, 1.0)) > 0.99, "{print:?}");
    }

    #[test]
    fn a_sentence_someone_else_speaks_in_is_read_again() {
        let mut reading = tried();
        assert_eq!(reads(&mut reading, &[(1, 3.0), (2, 2.5)]), [Read::NotAlone]);
        print(&reads(&mut reading, &[(1, 5.0)]));
        // All of it is by someone else.
        assert_eq!(reads(&mut reading, &[(2, 4.0)]), [Read::NotAlone]);
        assert!(print(&reads(&mut reading, &[(1, 4.0)])).like(&voice(2, 1.0)) < 0.01);
    }

    #[test]
    fn who_reads_is_who_goes_on_reading() {
        let mut reading = tried();
        // A television said the first.
        print(&reads(&mut reading, &[(2, 4.0)]));
        assert_eq!(reads(&mut reading, &[(1, 4.0)]), [Read::NotAlone]);
        let read = reads(&mut reading, &[(1, 4.0)]);
        assert!(print(&read).like(&voice(1, 1.0)) > 0.99 && (print(&read).heard() - 8.0).abs() < 0.1);
    }

    #[test]
    fn nothing_is_learnt_once_it_isn_t_wanted() {
        let folder = tempfile::tempdir().expect("a folder");
        let (tells, told) = channel();
        let sounds = start(Models::new(folder.path()), move |read| {
            let _ = tells.send(read);
        });
        let _ = sounds.expect("started").send(sound(1, 1.0));
        // The thread ends, though no model ever came.
        assert_eq!(told.recv_timeout(Duration::from_secs(5)), Err(RecvTimeoutError::Disconnected));
    }
}
