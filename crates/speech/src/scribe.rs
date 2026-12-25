//! Writes down what is said around the user, from two sounds side by side:
//! the microphone, and what the computer plays.
//!
//! Each is cut where nobody speaks, and the words of each stretch are found
//! as it ends, with who says them when several people are heard in it. The
//! sound of it is let go of then: none is kept.

use crate::{
    apart::{self, Apart},
    deciphering::{Recogniser, Word, samples},
    ending::worded,
    hearing::{Clean, RATE, WINDOW, detector, silent},
    models::{Model, Models},
    prints::Print,
};
use sherpa_onnx::VoiceActivityDetector;
use std::{
    collections::VecDeque,
    io,
    sync::{
        Arc,
        mpsc::{RecvTimeoutError, Sender, channel},
    },
    time::{Duration, Instant, SystemTime},
};

/// Where something is said: near the user, in the microphone, by them most
/// often, or through the computer, by the others.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Who {
    You,
    Others,
}

/// Something said, from when to when since it began to write.
#[derive(Clone, Debug, PartialEq)]
pub struct Said {
    pub who: Who,
    pub from: Duration,
    pub to: Duration,
    pub text: String,
    /// What the voice that says it sounds like, once what tells one from
    /// another is there.
    pub voice: Option<Voice>,
}

/// One of the voices of a stretch.
#[derive(Clone, Debug, PartialEq)]
pub struct Voice {
    /// Its number: what else it says in that stretch has the same.
    pub id: u32,
    pub print: Print,
}

/// How well it hears.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Hears {
    #[default]
    Well,
    /// Nothing at all has come of the others for a while, not even noise:
    /// nobody is there yet, or the system doesn't let them be heard.
    NoOthers,
    /// People speak, and none of their words has been made out for a while.
    NoWords,
    /// Some speak too far from the microphone: their voice is lost in the
    /// noise of the room.
    Badly,
}

/// Why there is nothing more to write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// Nobody has said anything for ten minutes.
    Silence,
    /// The computer slept.
    Slept,
}

/// What it tells.
#[derive(Clone, Debug, PartialEq)]
pub enum Wrote {
    /// It is ready to write. What was said meanwhile isn't lost.
    Ready,
    Said(Said),
    Hears(Hears),
    /// It is told once, and goes on until it is let go of.
    Stops(Why),
    /// Its models are missing or can't be read.
    Failed,
    /// All that was said before its end is written.
    Over,
}

enum Told {
    Sound(Who, Clean, Instant),
    Aside(bool),
    End,
}

/// What writes, on a thread of its own. It ends when it is let go of, and
/// then writes what is left.
pub struct Scribe(Sender<Told>);

/// What it is given the sound by.
#[derive(Clone)]
pub struct Ear(Sender<Told>);

impl Ear {
    /// The next of what `who` says, at [`RATE`].
    pub fn hear(&self, who: Who, sound: Clean) {
        let _ = self.0.send(Told::Sound(who, sound, Instant::now()));
    }
}

impl Drop for Scribe {
    fn drop(&mut self) {
        let _ = self.0.send(Told::End);
    }
}

impl Scribe {
    /// Starts to write with `models`: what is written is told to `wrote`.
    pub fn start(models: Models, wrote: impl Fn(Wrote) + Send + 'static) -> io::Result<Self> {
        let (told, receiver) = channel();
        let origin = Instant::now();
        std::thread::Builder::new().name("scribe".into()).spawn(move || {
            let mut writing = match Writing::load(&models) {
                Ok(writing) => writing,
                Err(why) => {
                    log::warn!("scribe: {why}");
                    return wrote(Wrote::Failed);
                }
            };
            wrote(Wrote::Ready);
            let mut awake = SystemTime::now();
            loop {
                let mut next = match receiver.recv_timeout(EVERY) {
                    Ok(next) => Some(next),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => break,
                };
                // Some systems stop the other clock while they sleep.
                let slept = awake.elapsed().is_ok_and(|elapsed| elapsed > SLEPT);
                awake = SystemTime::now();
                if slept {
                    writing.stops(Why::Slept, &wrote);
                }
                let mut over = false;
                // All that came first, for the next words not to be late.
                while let Some(told) = next {
                    match told {
                        Told::Sound(who, sound, at) => {
                            writing.take(who, sound, at.saturating_duration_since(origin));
                        }
                        Told::Aside(aside) => writing.aside(aside),
                        Told::End => over = true,
                    }
                    next = receiver.try_recv().ok();
                }
                if over {
                    break;
                }
                writing.write_next(&wrote);
                writing.look(origin.elapsed(), &wrote);
            }
            writing.finish(&wrote);
            wrote(Wrote::Over);
        })?;
        Ok(Self(told))
    }

    /// What it is given the sound by.
    pub fn ear(&self) -> Ear {
        Ear(self.0.clone())
    }

    /// While the user talks to the application, what they say isn't written,
    /// and the computer is left to answer them: the words of the others are
    /// found after.
    pub fn aside(&self, aside: bool) {
        let _ = self.0.send(Told::Aside(aside));
    }
}

/// How often it looks at how it hears.
const EVERY: Duration = Duration::from_secs(1);
/// Its thread isn't late by as much unless the computer slept.
const SLEPT: Duration = Duration::from_secs(30);
/// How long nobody says anything for before it stops.
const SILENCE: Duration = Duration::from_secs(600);
/// How long nothing at all comes of the others for before it is told.
const NOTHING: Duration = Duration::from_secs(60);
/// How long people speak for with no word made out before it is told.
const NO_WORDS: Duration = Duration::from_secs(45);
/// How long the microphone is listened to before it is known how well they are
/// heard, and how long someone speaks in it at least.
const HEARD: Duration = Duration::from_secs(60);
const SPOKEN: Duration = Duration::from_secs(15);
/// How many times stronger the loudest tenth of it is than the quietest, 9 dB:
/// under this, a third of the words are lost in the noise of the room or more.
const CLEAR: f32 = 8.0;

/// A stretch ends after this silence.
const PAUSE: Duration = Duration::from_millis(600);
/// Once it is long, after a shorter one, and at last where it is the
/// quietest: what is heard at once takes memory that is never given back.
const LONG: Duration = Duration::from_secs(8);
const BREATH: Duration = Duration::from_millis(200);
const LONGEST: Duration = Duration::from_secs(12);
/// Where it is cut then: in the last of it.
const CUT_IN: Duration = Duration::from_secs(3);
/// What is taken of the sound before speech is noticed.
const BEFORE: Duration = Duration::from_millis(300);
/// The sound that didn't come for longer than this is a gap in time.
const GAP: Duration = Duration::from_millis(500);

/// A sound with someone in it, and where it begins.
#[derive(Debug, PartialEq)]
struct Stretch {
    from: usize,
    sound: Vec<f32>,
}

/// Cuts a sound where nobody speaks.
#[derive(Default)]
struct Cutter {
    /// Where it is, in samples since the start.
    at: usize,
    before: VecDeque<f32>,
    /// What is being said, the silence at its end, and how loud each part of
    /// it is.
    saying: Option<(Stretch, usize, Vec<f32>)>,
    voiced: usize,
}

impl Cutter {
    /// Takes in the next [`WINDOW`] of sound: what was being said, when that
    /// ends it.
    fn take(&mut self, sound: &[f32], voiced: bool) -> Option<Stretch> {
        self.at += sound.len();
        let Some((stretch, silent, powers)) = &mut self.saying else {
            self.before.extend(sound);
            let over = self.before.len().saturating_sub(samples(BEFORE) + 2 * WINDOW);
            self.before.drain(..over);
            self.voiced = if voiced { self.voiced + 1 } else { 0 };
            // One alone is a click.
            if self.voiced >= 2 {
                self.begin();
            }
            return None;
        };
        stretch.sound.extend(sound);
        powers.push(power(sound));
        *silent = if voiced { 0 } else { *silent + sound.len() };
        let long = stretch.sound.len();
        if *silent >= samples(PAUSE) || (long >= samples(LONG) && *silent >= samples(BREATH)) {
            return self.end();
        }
        if long < samples(LONGEST) {
            return None;
        }
        // In the middle of a word maybe: where it is the quietest.
        let last = samples(CUT_IN) / WINDOW;
        let quietest = powers.iter().rev().take(last).enumerate();
        let after = quietest.min_by(|a, b| a.1.total_cmp(b.1)).map_or(0, |(after, _)| after);
        let cut = long - after * WINDOW;
        let rest = stretch.sound.split_off(cut);
        let next = Stretch {
            from: stretch.from + cut,
            sound: rest,
        };
        let powers = powers.split_off(powers.len() - after);
        self.saying.replace((next, 0, powers)).map(|(whole, ..)| whole)
    }

    fn begin(&mut self) {
        let sound: Vec<f32> = self.before.drain(..).collect();
        let stretch = Stretch {
            from: self.at - sound.len(),
            sound,
        };
        self.saying = Some((stretch, 0, Vec::new()));
        self.voiced = 0;
    }

    /// Ends what is being said.
    fn end(&mut self) -> Option<Stretch> {
        self.before.clear();
        self.voiced = 0;
        self.saying.take().map(|(stretch, ..)| stretch)
    }

    /// Goes on from `at`: nothing came until then.
    fn skip(&mut self, at: usize) -> Option<Stretch> {
        let ended = self.end();
        self.at = at;
        ended
    }
}

/// One of the two sounds.
struct Source {
    who: Who,
    detector: VoiceActivityDetector,
    waiting: Clean,
    cutter: Cutter,
    /// Since when it has had nothing in it at all.
    empty_since: Duration,
    /// How strong each part of the last of it is, and whether someone speaks.
    last: VecDeque<(f32, bool)>,
}

impl Source {
    fn new(models: &Models, who: Who) -> Option<Self> {
        Some(Self {
            who,
            detector: detector(models)?,
            waiting: Clean::default(),
            cutter: Cutter::default(),
            empty_since: Duration::ZERO,
            last: VecDeque::new(),
        })
    }

    /// Takes in what came until `at`: the stretches that ended, and for how
    /// long someone spoke in it.
    fn take(&mut self, sound: Clean, at: Duration) -> (Vec<Stretch>, usize) {
        let (mut ended, mut spoken) = (Vec::new(), 0);
        if sound.words.iter().any(|sample| sample.abs() > 1e-6) {
            self.empty_since = at;
        }
        let there = self.cutter.at + self.waiting.words.len() + sound.words.len();
        let gap = samples(at).saturating_sub(there);
        if gap > samples(GAP) {
            self.waiting = Clean::default();
            ended.extend(self.cutter.skip(self.cutter.at + gap));
            self.detector.reset();
        }
        self.waiting.voice.extend(sound.voice);
        self.waiting.words.extend(sound.words);
        while self.waiting.voice.len().min(self.waiting.words.len()) >= WINDOW {
            let voice: Vec<f32> = self.waiting.voice.drain(..WINDOW).collect();
            let words: Vec<f32> = self.waiting.words.drain(..WINDOW).collect();
            self.detector.accept_waveform(&voice);
            let voiced = self.detector.detected() && !silent(&voice);
            while !self.detector.is_empty() {
                self.detector.pop();
            }
            spoken += if voiced { WINDOW } else { 0 };
            let power = power(&words);
            // Where nothing came says nothing of the room.
            if power > 1e-12 {
                self.last.push_back((power, voiced));
                let over = self.last.len().saturating_sub(samples(HEARD) / WINDOW);
                self.last.drain(..over);
            }
            ended.extend(self.cutter.take(&words, voiced));
        }
        (ended, spoken)
    }
}

/// Whether those who speak in the `last` of a sound are hardly louder than
/// the noise around them.
fn is_faint(last: &VecDeque<(f32, bool)>) -> bool {
    let voiced = last.iter().filter(|(_, voiced)| *voiced).count();
    if last.len() < samples(HEARD) / WINDOW || voiced < samples(SPOKEN) / WINDOW {
        return false;
    }
    let mut powers: Vec<f32> = last.iter().map(|(power, _)| *power).collect();
    powers.sort_by(f32::total_cmp);
    let tenth = powers.len() / 10;
    powers[powers.len() - 1 - tenth] < CLEAR * powers[tenth]
}

fn power(sound: &[f32]) -> f32 {
    sound.iter().map(|sample| sample * sample).sum::<f32>() / sound.len().max(1) as f32
}

/// What writes, on whatever thread it is.
pub struct Writing {
    models: Models,
    recogniser: Arc<Recogniser>,
    /// Who says what, once what it takes is downloaded, and how many voices
    /// were heard.
    apart: Option<Apart>,
    voices: u32,
    you: Source,
    others: Source,
    ready: VecDeque<(Who, Stretch)>,
    aside: bool,
    /// When something was last written, and how long people spoke since.
    last: Duration,
    spoken: usize,
    hears: Hears,
    stopped: bool,
}

impl Writing {
    /// Reads its models, or says what is wrong with them.
    pub fn load(models: &Models) -> Result<Self, &'static str> {
        // The engine ends the program when a file isn't there.
        if !models.has(Model::Activity) {
            return Err("a model isn't there");
        }
        let source = |who| Source::new(models, who).ok_or("the detector couldn't be loaded");
        Ok(Self {
            models: models.clone(),
            recogniser: Recogniser::shared(models).ok_or("the recogniser couldn't be loaded")?,
            apart: Apart::load(models),
            voices: 0,
            you: source(Who::You)?,
            others: source(Who::Others)?,
            ready: VecDeque::new(),
            aside: false,
            last: Duration::ZERO,
            spoken: 0,
            hears: Hears::Well,
            stopped: false,
        })
    }

    /// Takes in what `who` said until `at`.
    pub fn take(&mut self, who: Who, mut sound: Clean, at: Duration) {
        let source = match who {
            Who::You => &mut self.you,
            Who::Others => &mut self.others,
        };
        if who == Who::You && self.aside {
            // The time goes by, and nothing of it is heard.
            sound.voice.fill(0.0);
            sound.words.fill(0.0);
        }
        let (ended, spoken) = source.take(sound, at);
        self.spoken += spoken;
        self.ready.extend(ended.into_iter().map(|stretch| (who, stretch)));
    }

    /// The user talks to the application, or is done.
    pub fn aside(&mut self, aside: bool) {
        self.aside = aside;
        if aside {
            // What they were saying before is written.
            let ended = self.you.cutter.end();
            self.ready.extend(ended.map(|stretch| (Who::You, stretch)));
        }
    }

    /// Finds the words of the next stretch: whether there was one.
    pub fn write_next(&mut self, wrote: &dyn Fn(Wrote)) -> bool {
        if self.aside {
            return false;
        }
        let Some((who, Stretch { from, sound })) = self.ready.pop_front() else {
            return false;
        };
        let words = self.recogniser.words(&sound);
        // A hesitation is nothing to read again.
        if worded(&text(&words)) {
            let time = |samples: usize| Duration::from_secs_f64(samples as f64 / f64::from(RATE));
            self.last = self.last.max(time(from + sound.len()));
            self.spoken = 0;
            for said in self.says(who, &words, &sound) {
                wrote(Wrote::Said(Said { from: time(from) + said.from, to: time(from) + said.to, ..said }));
            }
        }
        true
    }

    /// What each of those who speak in a stretch says of its `words`, from its
    /// beginning.
    fn says(&mut self, who: Who, words: &[Word], sound: &[f32]) -> Vec<Said> {
        let speakers = self.apart.as_ref().map(|apart| apart.of(sound)).unwrap_or_default();
        let first = self.voices;
        self.voices += speakers.len() as u32;
        let voice = |at: usize| {
            speakers.get(at).map(|speaker| Voice { id: first + at as u32, print: speaker.print.clone() })
        };
        let times: Vec<(f32, f32)> = words.iter().map(|word| (word.from, word.to)).collect();
        let Some(turns) = apart::turns(&times, &speakers) else {
            let to = Duration::from_secs_f64(sound.len() as f64 / f64::from(RATE));
            return vec![Said { who, from: Duration::ZERO, to, text: text(words), voice: voice(0) }];
        };
        let time = |seconds: f32| Duration::from_secs_f32(seconds.max(0.0));
        let said = turns.into_iter().map(|turn| {
            let words = &words[turn.words];
            let to = words.last().map_or(0.0, |word| word.to);
            Said { who, from: time(words[0].from), to: time(to), text: text(words), voice: voice(turn.who) }
        });
        said.filter(|said| worded(&said.text)).collect()
    }

    /// Says how it hears, when that changed, and when it is to stop.
    pub fn look(&mut self, now: Duration, wrote: &dyn Fn(Wrote)) {
        if self.apart.is_none() {
            self.apart = Apart::load(&self.models);
        }
        let hears = if self.spoken >= samples(NO_WORDS) && self.ready.is_empty() && !self.aside {
            Hears::NoWords
        } else if is_faint(&self.you.last) {
            Hears::Badly
        } else if now.saturating_sub(self.others.empty_since) >= NOTHING {
            Hears::NoOthers
        } else {
            Hears::Well
        };
        if std::mem::replace(&mut self.hears, hears) != hears {
            wrote(Wrote::Hears(hears));
        }
        if now.saturating_sub(self.last) >= SILENCE && self.ready.is_empty() {
            self.stops(Why::Silence, wrote);
        }
    }

    fn stops(&mut self, why: Why, wrote: &dyn Fn(Wrote)) {
        if !std::mem::replace(&mut self.stopped, true) {
            wrote(Wrote::Stops(why));
        }
    }

    /// Writes all that is left.
    pub fn finish(&mut self, wrote: &dyn Fn(Wrote)) {
        self.aside = false;
        for source in [&mut self.others, &mut self.you] {
            let ended = source.cutter.end();
            self.ready.extend(ended.map(|stretch| (source.who, stretch)));
        }
        while self.write_next(wrote) {}
    }
}

fn text(words: &[Word]) -> String {
    words.iter().map(|word| word.text.as_str()).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is cut of a sound that is spoken in for so many windows, or not:
    /// from where to where.
    fn cut(parts: &[(usize, bool)]) -> Vec<(usize, usize)> {
        let mut cutter = Cutter::default();
        let mut all = Vec::new();
        for (windows, voiced) in parts {
            for _ in 0..*windows {
                let sound = [if *voiced { 0.1 } else { 0.0 }; WINDOW];
                all.extend(cutter.take(&sound, *voiced));
            }
        }
        all.extend(cutter.end());
        all.iter().map(|it| (it.from, it.from + it.sound.len())).collect()
    }

    /// So many windows last as long.
    fn windows(lasting: Duration) -> usize {
        samples(lasting).div_ceil(WINDOW)
    }

    #[test]
    fn a_stretch_begins_a_little_before_it_is_noticed_and_ends_after_a_pause() {
        let pause = windows(PAUSE);
        let all = cut(&[(40, false), (50, true), (pause, false), (100, false)]);
        assert_eq!(all.len(), 1);
        let (from, to) = all[0];
        assert_eq!(from, 40 * WINDOW - samples(BEFORE));
        assert_eq!(to, (40 + 50 + pause) * WINDOW);
        // A click is nothing, and a short silence ends nothing.
        assert!(cut(&[(40, false), (1, true), (40, false)]).is_empty());
        assert_eq!(cut(&[(30, true), (pause - 1, false), (30, true)]).len(), 1);
    }

    #[test]
    fn voices_that_the_room_covers_are_heard_badly() {
        let minute = samples(HEARD) / WINDOW;
        // Someone speaks half of the time, so many times stronger than the
        // noise.
        let heard = |times: f32, long: usize| -> VecDeque<(f32, bool)> {
            (0..long).map(|at| if at % 20 < 10 { (0.001 * times, true) } else { (0.001, false) }).collect()
        };
        assert!(is_faint(&heard(4.0, minute)) && !is_faint(&heard(20.0, minute)));
        assert!(!is_faint(&heard(4.0, minute / 2)), "it isn't known yet");
        let nobody: VecDeque<(f32, bool)> = (0..minute).map(|_| (0.001, false)).collect();
        assert!(!is_faint(&nobody));
    }

    #[test]
    fn a_long_stretch_is_cut_at_a_breath_and_a_longer_one_where_it_is_quiet() {
        let (long, breath) = (windows(LONG), windows(BREATH));
        assert_eq!(cut(&[(long, true), (breath, false), (30, true)]).len(), 2);
        assert_eq!(cut(&[(long - 40, true), (breath, false), (30, true)]).len(), 1);
        // Nobody breathes: a word is a little less loud than the others.
        let mut cutter = Cutter::default();
        let mut all = Vec::new();
        for at in 0..windows(LONGEST) + 40 {
            let loud = if at == windows(LONGEST) - 30 { 0.01 } else { 0.1 };
            all.extend(cutter.take(&[loud; WINDOW], true));
        }
        all.extend(cutter.end());
        assert_eq!(all.len(), 2);
        let end = all[0].from + all[0].sound.len();
        assert_eq!(end, all[1].from, "nothing is lost between the two");
        assert_eq!(all[0].sound.last(), Some(&0.01));
        assert_eq!(all[1].sound.first(), Some(&0.1));
    }
}
