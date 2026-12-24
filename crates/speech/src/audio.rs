//! The microphone and the speakers.
//!
//! What the speakers play is taken out of what the microphone hears (echo
//! cancellation), for the user to talk over the voice without a headset.
//! The streams live on a thread of their own, as some systems keep them to
//! the thread that made them.

use crate::{
    ahead,
    computer::{self, Computer},
    hearing::{Clean, RATE as HEARD_RATE},
    scribe::Who,
};
use aec3::{nodes::audio::AudioFormat, pipelines::linear};
use cpal::{
    BufferSize, SampleFormat, StreamConfig,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use sherpa_onnx::LinearResampler;
use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, AtomicU32, Ordering},
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    time::{Duration, Instant},
};

/// The samples in a second the echo is taken out at.
const RATE: u32 = 48_000;
/// 10 ms of them, the piece it is taken out of.
const FRAME: usize = RATE as usize / 100;

/// A microphone or speakers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    /// What it is known by from one start to the next.
    pub id: String,
    pub name: String,
}

/// The microphones of the computer.
pub fn microphones() -> Vec<Device> {
    let host = cpal::default_host();
    host.input_devices()
        .map(|devices| devices.filter_map(|device| named(&device)).collect())
        .unwrap_or_default()
}

/// The speakers of the computer.
pub fn speakers() -> Vec<Device> {
    let host = cpal::default_host();
    host.output_devices()
        .map(|devices| devices.filter_map(|device| named(&device)).collect())
        .unwrap_or_default()
}

/// The microphone the system uses, or its speakers when it isn't `microphone`.
pub fn usual(microphone: bool) -> Option<Device> {
    let host = cpal::default_host();
    let device = if microphone { host.default_input_device() } else { host.default_output_device() };
    named(&device?)
}

fn named(device: &cpal::Device) -> Option<Device> {
    Some(Device {
        id: device.id().ok()?.to_string(),
        name: device.description().ok()?.name().to_string(),
    })
}

/// The devices to use: the system's own when `None`, or when the one named
/// isn't there.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Chosen {
    pub microphone: Option<String>,
    pub speakers: Option<String>,
    /// The microphone isn't to be opened: the user hasn't let it be.
    pub deaf: bool,
}

/// What is waiting to be played, at the rate of the speakers.
struct Queue {
    samples: VecDeque<f32>,
    rate: u32,
    /// There are no speakers: nothing would ever be played.
    deaf: bool,
    /// What waits is kept, and nothing is heard of it.
    paused: bool,
    /// How many of the first are the end of what was cut.
    cut: usize,
    /// How much of the sound is let through, on its way between none and
    /// all: a sound that starts or stops at once clicks.
    gain: f32,
    /// What was heard last, and how loud it was at most a moment ago.
    last: f32,
    lately: f32,
    /// Whether that was of a sound, and what comes next is of another.
    sounding: bool,
    another: bool,
    /// How far what is heard is from the sound, where it doesn't follow what
    /// came before: it dies away, for the two not to be heard to part.
    apart: f32,
    /// All of the sound was given.
    whole: bool,
    /// It stopped in the middle of a word, for want of more, or begins: for
    /// how many samples what came since has waited, and may at most.
    late: Option<(usize, usize)>,
    /// How long what begins may wait, in milliseconds, for enough to be there,
    /// once it stopped in the middle of a word: when it last did.
    leads: usize,
    stopped: bool,
    slow: Option<Instant>,
}

impl Queue {
    /// Whether what waits is kept until there is more of it: a voice that
    /// was late would be again at once.
    fn holds(&mut self) -> bool {
        let Some((waited, most)) = &mut self.late else {
            return false;
        };
        *waited += usize::from(!self.samples.is_empty());
        let enough = self.rate as usize * AHEAD / 1000;
        if self.whole || self.samples.len() >= enough || *waited >= *most {
            self.late = None;
        }
        self.late.is_some()
    }

    /// The next of the sound, if it is to be heard now.
    fn take(&mut self) -> Option<f32> {
        if self.paused && self.gain <= 0.0 {
            // The end of what was cut isn't kept for later.
            self.samples.drain(..std::mem::take(&mut self.cut));
            return None;
        }
        if self.holds() {
            return None;
        }
        let sample = self.samples.pop_front()? * self.gain;
        if self.cut > 0 {
            self.cut -= 1;
            if self.cut == 0 {
                self.another = true;
                self.gain = 1.0;
            }
        }
        Some(sample)
    }

    /// What the speakers play next.
    fn next(&mut self) -> f32 {
        let step = 1.0 / FADE as f32;
        self.gain = if self.paused || self.cut > 0 {
            (self.gain - step).max(0.0)
        } else {
            (self.gain + step).min(1.0)
        };
        let mut parts = std::mem::take(&mut self.another);
        let sample = self.take();
        if sample.is_some() != self.sounding {
            self.sounding = !self.sounding;
            parts = true;
            if !self.sounding && !self.paused && !self.whole && self.lately > QUIET {
                self.late = Some((0, self.rate as usize * AHEAD / 1000));
                self.stopped = true;
            }
        }
        let sample = sample.unwrap_or_default();
        if parts {
            self.apart = self.last - sample;
        }
        self.last = sample + self.apart;
        self.apart = if self.apart.abs() < 0.002 { 0.0 } else { self.apart * 0.985 };
        self.lately = (self.lately * 0.998).max(self.last.abs());
        self.last
    }
}

impl Default for Queue {
    fn default() -> Self {
        Self {
            samples: VecDeque::new(),
            rate: 0,
            deaf: false,
            paused: false,
            cut: 0,
            gain: 1.0,
            last: 0.0,
            lately: 0.0,
            sounding: false,
            another: false,
            apart: 0.0,
            whole: true,
            late: None,
            leads: 0,
            stopped: false,
            slow: None,
        }
    }
}

/// How long the computer is taken to be busy, once a voice stopped in the
/// middle of a word for it.
const SLOW: Duration = Duration::from_secs(10 * 60);
/// The samples a sound fades over: 10 ms.
const FADE: usize = 480;
/// A sound that stops louder than this stops in the middle of a word.
const QUIET: f32 = 0.01;
/// How much is waited for then before it goes on, in milliseconds.
const AHEAD: usize = 240;

/// What brings a sound to the rate of the speakers as it comes: the same for
/// all of it, or the wave would break wherever a part joins the next.
#[derive(Default)]
struct Bringing(Option<(u32, u32, LinearResampler)>);

impl Bringing {
    fn bring(&mut self, samples: &[f32], from: u32, to: u32) -> Vec<f32> {
        let same = |(of, at, _): &(u32, u32, _)| (*of, *at) == (from, to);
        let mut brought = Vec::new();
        if !self.0.as_ref().is_some_and(same) {
            brought = self.rest();
            if from != to {
                self.0 = LinearResampler::create(from as i32, to as i32)
                    .map(|resampler| (from, to, resampler));
            }
        }
        match &self.0 {
            Some((.., resampler)) => brought.extend(resampler.resample(samples, false)),
            None if from == to => brought.extend(samples),
            None => {}
        }
        brought
    }

    /// What it still holds of a sound that is over.
    fn rest(&mut self) -> Vec<f32> {
        self.0
            .take()
            .map_or_else(Vec::new, |(.., resampler)| resampler.resample(&[], true))
    }
}

/// What the speakers are given to play.
#[derive(Clone, Default)]
pub struct Player {
    /// Always taken before the queue, which the speakers can't wait for.
    bringing: Arc<Mutex<Bringing>>,
    queue: Arc<Mutex<Queue>>,
    playing: Arc<AtomicBool>,
    level: Arc<AtomicU32>,
}

impl Player {
    fn queue(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(|error| error.into_inner())
    }

    fn bringing(&self) -> MutexGuard<'_, Bringing> {
        self.bringing.lock().unwrap_or_else(|error| error.into_inner())
    }

    /// Plays `samples` after what is waiting: the next of a sound, until
    /// [`Player::finish`].
    pub fn play(&self, samples: &[f32], rate: u32) {
        let mut bringing = self.bringing();
        let to = match self.queue().rate {
            0 => RATE,
            rate => rate,
        };
        self.add(&bringing.bring(samples, rate, to), false);
    }

    /// What begins waits that long at most, for more of it to be there, for as
    /// long as the computer is busy: a voice that is made hardly faster than it
    /// is said then stops in its first word. It is known to be by one that did.
    pub fn leads(&self, by: Duration) {
        self.queue().leads = by.as_millis() as usize;
    }

    /// All of the sound was given.
    pub fn finish(&self) {
        let rest = self.bringing().rest();
        self.add(&rest, true);
    }

    fn add(&self, samples: &[f32], whole: bool) {
        let mut queue = self.queue();
        queue.whole = whole;
        if queue.deaf || samples.is_empty() {
            return;
        }
        if std::mem::take(&mut queue.stopped) {
            queue.slow = Some(Instant::now());
        }
        let slow = queue.slow.is_some_and(|slow| slow.elapsed() < SLOW);
        if slow && queue.leads > 0 && !queue.sounding && queue.samples.is_empty() && queue.late.is_none() {
            queue.late = Some((0, queue.rate as usize * queue.leads / 1000));
        }
        queue.samples.extend(samples);
        self.playing.store(!queue.paused, Ordering::Relaxed);
    }

    /// Stops at once, and forgets what is waiting.
    pub fn stop(&self) {
        self.bringing().0 = None;
        let mut queue = self.queue();
        // One that isn't heard yet has no end to be heard.
        let end = if queue.sounding { FADE } else { 0 };
        queue.samples.truncate(end);
        queue.cut = queue.samples.len();
        queue.whole = true;
        queue.late = None;
    }

    /// Falls silent, and keeps what is waiting for [`Player::resume`].
    pub fn pause(&self) {
        self.queue().paused = true;
        self.playing.store(false, Ordering::Relaxed);
    }

    /// Goes on from where it paused.
    pub fn resume(&self) {
        let mut queue = self.queue();
        queue.paused = false;
        self.playing
            .store(queue.samples.len() > queue.cut, Ordering::Relaxed);
    }

    /// Whether there are speakers. Without any, nothing waits.
    fn deaf(&self, deaf: bool) {
        let mut queue = self.queue();
        queue.deaf = deaf;
        if deaf {
            queue.samples.clear();
            queue.cut = 0;
            self.playing.store(false, Ordering::Relaxed);
        }
    }

    /// How long what is waiting lasts.
    pub fn left(&self) -> Duration {
        let queue = self.queue();
        let left = queue.samples.len() - queue.cut;
        Duration::from_secs_f64(left as f64 / f64::from(queue.rate.max(1)))
    }

    /// Whether something is being played, for what hears to know.
    pub fn playing(&self) -> Arc<AtomicBool> {
        self.playing.clone()
    }

    /// How loud it is now, from 0 to 1.
    pub fn level(&self) -> f32 {
        f32::from_bits(self.level.load(Ordering::Relaxed))
    }

    /// Fills `out` with the next samples.
    fn fill(&self, out: &mut [f32]) {
        let mut queue = self.queue();
        for sample in out.iter_mut() {
            *sample = queue.next();
        }
        if queue.samples.is_empty() {
            self.playing.store(false, Ordering::Relaxed);
        }
        drop(queue);
        self.level.store(loudness(out).to_bits(), Ordering::Relaxed);
    }
}

fn resampled(samples: &[f32], from: u32, to: u32) -> Vec<f32> {
    if from == to {
        return samples.to_vec();
    }
    match LinearResampler::create(from as i32, to as i32) {
        Some(resampler) => resampler.resample(samples, true),
        None => Vec::new(),
    }
}

/// How loud `samples` are, from 0 to 1, as it is seen: a voice fills most
/// of it.
fn loudness(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let power = samples.iter().map(|sample| sample * sample).sum::<f32>() / samples.len() as f32;
    let decibels = 10.0 * power.max(1e-10).log10();
    ((decibels + 50.0) / 38.0).clamp(0.0, 1.0)
}

/// What there is of the devices, each time they are opened: what is wrong
/// with those that aren't.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Happened {
    pub microphone: Option<Trouble>,
    pub speakers: Option<Trouble>,
}

/// Why a device can't be opened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// There is none.
    Missing,
    /// The system doesn't allow it.
    Forbidden,
    /// Another application has it.
    Busy,
    /// As the system says it.
    Other(String),
}

/// What is heard around the user, for it to be written down.
#[derive(Clone, Debug)]
pub enum Nearby {
    /// The user, or the others, at [`HEARD_RATE`].
    Said(Who, Clean),
    /// The computer can't be heard, and why.
    Deaf(String),
}

type Tells = Box<dyn Fn(Nearby) + Send>;

enum Told {
    /// The computer is heard too, or no more.
    Nearby(Option<(Computer, Tells)>),
    Use(Chosen),
    /// A device went away, or the system's own changed.
    Lost,
    Sound(Sound),
    /// Whether what the microphone hears is minded.
    Minds(bool),
}

enum Sound {
    /// From the microphone, at its rate.
    Heard(Vec<f32>),
    /// To the speakers, at theirs.
    Played(Vec<f32>),
    /// From the other programs, heard for who asked for them.
    Computer(computer::Sound),
    /// The same, only for the microphone not to have it.
    Around(computer::Sound),
}

/// The devices, open.
pub struct Audio {
    told: Sender<Told>,
    level: Arc<AtomicU32>,
    minds: AtomicBool,
    /// What the other programs play while the user is listened to.
    _others: Option<Computer>,
    pub player: Player,
}

impl Audio {
    /// Opens the devices `chosen`: what the microphone hears, without the
    /// echo, goes to `heard`, at [`HEARD_RATE`].
    pub fn open(
        chosen: Chosen,
        heard: impl Fn(Clean) + Send + 'static,
        happened: impl Fn(Happened) + Send + 'static,
    ) -> std::io::Result<Self> {
        let (told, receiver) = channel();
        let player = Player::default();
        let level = Arc::new(AtomicU32::default());
        let wanted = Arc::new(AtomicBool::default());
        let _ = told.send(Told::Use(chosen));
        std::thread::Builder::new().name("audio".into()).spawn({
            let (told, player, level, wanted) = (told.clone(), player.clone(), level.clone(), wanted.clone());
            move || {
                let around = Around {
                    host: &cpal::default_host(),
                    told: &told,
                    player: &player,
                    happened: &happened,
                    wanted: &wanted,
                };
                run(&around, LOOKED_AT, &receiver, &level, &heard);
            }
        })?;
        // Without them, a film in the speakers is taken for the user.
        let others = Computer::while_they_play(wanted, {
            let told = told.clone();
            move |sound| drop(told.send(Told::Sound(Sound::Around(sound))))
        });
        Ok(Self {
            told,
            level,
            player,
            minds: AtomicBool::new(true),
            _others: others.map_err(|error| log::warn!("audio: {error}")).ok(),
        })
    }

    /// Changes to the devices `chosen`.
    pub fn choose(&self, chosen: Chosen) {
        let _ = self.told.send(Told::Use(chosen));
    }

    /// Whether what the microphone hears is minded: the other programs aren't
    /// heard while it isn't.
    pub fn minds(&self, minds: bool) {
        if self.minds.swap(minds, Ordering::Relaxed) != minds {
            let _ = self.told.send(Told::Minds(minds));
        }
    }

    /// Hears what the computer plays too, but for what [`Audio::player`] does:
    /// the program that has the process `whose`, or every one. The user and
    /// the others go to `heard`, side by side, until [`Audio::hear_less`].
    /// With the others known, what the microphone hears of them is taken out
    /// as well.
    pub fn hear_around(
        &self,
        whose: Option<u32>,
        heard: impl Fn(Nearby) + Send + 'static,
    ) -> std::io::Result<()> {
        let told = self.told.clone();
        let computer = Computer::listen(whose, move |sound| {
            let _ = told.send(Told::Sound(Sound::Computer(sound)));
        })?;
        let _ = self.told.send(Told::Nearby(Some((computer, Box::new(heard)))));
        Ok(())
    }

    /// Hears only the user, as before.
    pub fn hear_less(&self) {
        let _ = self.told.send(Told::Nearby(None));
    }

    /// How loud the microphone is now, from 0 to 1.
    pub fn level(&self) -> f32 {
        f32::from_bits(self.level.load(Ordering::Relaxed))
    }
}

/// How often the devices are looked at: one may have been plugged in, let go
/// of by another application, or have stopped without a word.
const LOOKED_AT: Duration = Duration::from_secs(3);
/// How many looks in a row find nothing to have come of a device before it
/// is opened again: some take seconds to begin, and the computer may just
/// have woken.
const SILENT: u32 = 3;
/// The silence that is heard of a microphone that went away: longer than who
/// is in the middle of a sentence is waited for (4.6 s at most), or they would
/// be for ever.
const GONE: Duration = Duration::from_secs(5);

/// A device, open.
struct Opened {
    _stream: cpal::Stream,
    rate: u32,
    /// Whether it is the one to use, and not one that stands in for it.
    chosen: bool,
    /// Whether something came of it since it was last looked at, and how many
    /// times in a row nothing had.
    came: bool,
    silent: u32,
}

impl Opened {
    /// Whether it still does what it is there for.
    fn works(&mut self) -> bool {
        self.silent = if std::mem::take(&mut self.came) { 0 } else { self.silent + 1 };
        self.silent < SILENT
    }

    /// Whether it is about to be given up.
    fn stopped(&self) -> bool {
        self.silent + 1 >= SILENT
    }
}

/// The streams, and what their sound goes through.
#[derive(Default)]
struct Open {
    microphone: Option<Opened>,
    speakers: Option<Opened>,
    cleaner: Option<Cleaner>,
}

/// Where devices are found, and who is told of them.
struct Around<'a> {
    host: &'a cpal::Host,
    told: &'a Sender<Told>,
    player: &'a Player,
    happened: &'a dyn Fn(Happened),
    /// Whether the other programs are to be heard, for the microphone not to
    /// have them.
    wanted: &'a AtomicBool,
}

fn by_id(host: &cpal::Host, id: &Option<String>) -> Option<cpal::Device> {
    host.device_by_id(&id.as_ref()?.parse().ok()?)
}

impl Open {
    /// Looks at what is open: what stopped is opened again, and what was
    /// chosen is taken back when it is there again.
    fn look(&mut self, chosen: &Chosen, around: &Around) {
        let Around { host, told, player, .. } = *around;
        for device in [&mut self.microphone, &mut self.speakers] {
            if device.as_mut().is_some_and(|device| !device.works()) {
                log::warn!("audio: nothing comes of a device any more");
                *device = None;
            }
        }
        // What stands in for it is kept until it is open.
        let stands_in = |device: &Option<Opened>| device.as_ref().is_some_and(|it| !it.chosen);
        let mut changed = false;
        if stands_in(&self.speakers)
            && let Some(device) = by_id(host, &chosen.speakers)
            && let Ok(speakers) = open_speakers(&device, true, told, player)
        {
            self.speakers = Some(speakers);
            changed = true;
        }
        if stands_in(&self.microphone)
            && let Some(device) = by_id(host, &chosen.microphone)
            && let Ok(microphone) = open_microphone(&device, true, told)
        {
            self.microphone = Some(microphone);
            changed = true;
        }
        if changed {
            self.clean();
        }
        if self.microphone.is_none() && !chosen.deaf || self.speakers.is_none() {
            self.complete(chosen, around);
        }
    }

    /// Opens what isn't, of the devices `chosen`.
    fn complete(&mut self, chosen: &Chosen, around: &Around) {
        let Around { host, told, player, happened, .. } = *around;
        let mut changed = false;
        let mut lacks = Happened::default();
        if self.speakers.is_none() {
            let there = by_id(host, &chosen.speakers);
            let right = there.is_some() || chosen.speakers.is_none();
            let opened = there
                .or_else(|| host.default_output_device())
                .ok_or(Trouble::Missing)
                .and_then(|device| open_speakers(&device, right, told, player));
            player.deaf(opened.is_err());
            match opened {
                Ok(speakers) => {
                    self.speakers = Some(speakers);
                    changed = true;
                }
                Err(why) => lacks.speakers = Some(why),
            }
        }
        if self.microphone.is_none() && !chosen.deaf {
            let there = by_id(host, &chosen.microphone);
            let right = there.is_some() || chosen.microphone.is_none();
            let opened = there
                .or_else(|| host.default_input_device())
                .ok_or(Trouble::Missing)
                .and_then(|device| open_microphone(&device, right, told));
            match opened {
                Ok(microphone) => {
                    self.microphone = Some(microphone);
                    changed = true;
                }
                Err(why) => lacks.microphone = Some(why),
            }
        }
        if changed {
            self.clean();
        }
        happened(lacks);
    }

    /// The echo is that of other devices.
    fn clean(&mut self) {
        let played = self.speakers.as_ref().map_or(RATE, |speakers| speakers.rate);
        self.cleaner = self
            .microphone
            .as_ref()
            .and_then(|microphone| Cleaner::new(microphone.rate, played));
    }
}

/// Follows the devices `around`, looked at once `every` so often.
fn run(
    around: &Around,
    every: Duration,
    receiver: &Receiver<Told>,
    level: &AtomicU32,
    heard: &dyn Fn(Clean),
) {
    let mut chosen = Chosen::default();
    let mut open = Open::default();
    let mut nearby: Option<(Computer, Tells)> = None;
    let mut looked = Instant::now();
    // Whether what is said is being heard.
    let mut hears = false;
    let mut minds = true;
    loop {
        // Those who ask for the others have them taken out as well.
        around.wanted.store(minds && open.microphone.is_some() && nearby.is_none(), Ordering::Relaxed);
        let now = open.microphone.as_ref().is_some_and(|it| !it.stopped());
        if std::mem::replace(&mut hears, now) && !now {
            level.store(0, Ordering::Relaxed);
            let silence = vec![0.0; (GONE.as_secs_f32() * HEARD_RATE as f32) as usize];
            heard(Clean {
                voice: silence.clone(),
                words: silence,
            });
        }
        let next = match receiver.recv_timeout(every) {
            Ok(next) => Some(next),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        if looked.elapsed() >= every {
            open.look(&chosen, around);
            looked = Instant::now();
        }
        let Some(next) = next else { continue };
        match next {
            Told::Nearby(to) => nearby = to,
            Told::Minds(to) => minds = to,
            Told::Sound(Sound::Computer(sound)) => {
                if let Some((_, heard)) = &nearby {
                    heard(others(open.cleaner.as_mut(), sound));
                }
            }
            Told::Sound(Sound::Around(sound)) => {
                if nearby.is_none()
                    && let Some(cleaner) = &mut open.cleaner
                {
                    // What they say is for nobody.
                    drop(cleaner.others(sound));
                }
            }
            Told::Sound(sound) => {
                let device = match &sound {
                    Sound::Heard(_) => &mut open.microphone,
                    Sound::Played(_) => &mut open.speakers,
                    Sound::Computer(_) | Sound::Around(_) => &mut None,
                };
                if let Some(device) = device {
                    device.came = true;
                }
                let Some(cleaner) = &mut open.cleaner else {
                    continue;
                };
                match sound {
                    Sound::Played(samples) => cleaner.played(&samples),
                    Sound::Heard(samples) => {
                        level.store(loudness(&samples).to_bits(), Ordering::Relaxed);
                        let clean = cleaner.heard(&samples);
                        if !clean.words.is_empty() {
                            if let Some((_, heard)) = &nearby {
                                heard(Nearby::Said(Who::You, clean.clone()));
                            }
                            heard(clean);
                        }
                    }
                    Sound::Computer(_) | Sound::Around(_) => {}
                }
            }
            Told::Use(_) | Told::Lost => {
                if let Told::Use(to) = next {
                    chosen = to;
                } else {
                    // What replaces it takes a moment to be there.
                    std::thread::sleep(Duration::from_millis(300));
                }
                // Closed first: a device may be open once only.
                open = Open::default();
                // What they said since is of the ones before.
                let mut later = None;
                while let Ok(next) = receiver.try_recv() {
                    match next {
                        Told::Use(to) => later = Some(to),
                        Told::Nearby(to) => nearby = to,
                        Told::Minds(to) => minds = to,
                        Told::Lost | Told::Sound(_) => {}
                    }
                }
                chosen = later.unwrap_or(chosen);
                open.complete(&chosen, around);
                looked = Instant::now();
            }
        }
    }
}

/// What the others play, taken out of the microphone too.
fn others(cleaner: Option<&mut Cleaner>, sound: computer::Sound) -> Nearby {
    match (cleaner, sound) {
        (_, computer::Sound::Deaf(why)) => Nearby::Deaf(why),
        (Some(cleaner), sound) => Nearby::Said(Who::Others, cleaner.others(sound)),
        // There is no microphone to hear them in.
        (None, computer::Sound::Apart(samples) | computer::Sound::Mixed(samples)) => {
            let words = resampled(&samples, computer::RATE, HEARD_RATE);
            Nearby::Said(Who::Others, Clean { voice: words.clone(), words })
        }
    }
}

/// What a stream says when it fails: the device is opened again when it
/// went away.
fn lost(told: Sender<Told>) -> impl FnMut(cpal::Error) + Send + 'static {
    move |error| {
        log::warn!("audio: {error}");
        // Whatever else is wrong, the stream has ended: the device went away,
        // or the system's own service for sound, which comes back.
        if !matches!(
            error.kind(),
            cpal::ErrorKind::Xrun | cpal::ErrorKind::RealtimeDenied | cpal::ErrorKind::Other
        ) {
            let _ = told.send(Told::Lost);
        }
    }
}

fn trouble(error: cpal::Error) -> Trouble {
    match error.kind() {
        cpal::ErrorKind::PermissionDenied => Trouble::Forbidden,
        cpal::ErrorKind::DeviceBusy => Trouble::Busy,
        _ => Trouble::Other(error.to_string()),
    }
}

/// Opens `device`, which is the one `chosen` or stands in for it.
fn open_microphone(
    device: &cpal::Device,
    chosen: bool,
    told: &Sender<Told>,
) -> Result<Opened, Trouble> {
    let supported = device.default_input_config().map_err(trouble)?;
    let config = supported.config();
    let rate = config.sample_rate;
    let send = {
        let told = told.clone();
        move |samples: Vec<f32>| {
            let _ = told.send(Told::Sound(Sound::Heard(samples)));
        }
    };
    let failed = lost(told.clone());
    let stream = match supported.sample_format() {
        SampleFormat::F32 => input::<f32>(device, config, send, failed),
        SampleFormat::I16 => input::<i16>(device, config, send, failed),
        SampleFormat::I32 => input::<i32>(device, config, send, failed),
        SampleFormat::U16 => input::<u16>(device, config, send, failed),
        other => return Err(Trouble::Other(format!("{other}"))),
    }
    .map_err(trouble)?;
    opened(stream, rate, chosen)
}

fn opened(stream: cpal::Stream, rate: u32, chosen: bool) -> Result<Opened, Trouble> {
    stream.play().map_err(trouble)?;
    Ok(Opened {
        _stream: stream,
        rate,
        chosen,
        came: false,
        silent: 0,
    })
}

fn input<T>(
    device: &cpal::Device,
    config: StreamConfig,
    send: impl Fn(Vec<f32>) + Send + 'static,
    failed: impl FnMut(cpal::Error) + Send + 'static,
) -> Result<cpal::Stream, cpal::Error>
where
    T: cpal::SizedSample,
    f32: cpal::FromSample<T>,
{
    let mut loudest = Loudest::of(usize::from(config.channels));
    let mut begins = true;
    device.build_input_stream(
        config,
        move |samples: &[T], _: &_| {
            if std::mem::take(&mut begins) {
                ahead::of_all();
            }
            let samples: Vec<f32> = samples.iter().map(|sample| sample.to_sample()).collect();
            send(loudest.follow(&samples));
        },
        failed,
        None,
    )
}

/// The same for speakers, which play what `player` is given.
fn open_speakers(
    device: &cpal::Device,
    chosen: bool,
    told: &Sender<Told>,
    player: &Player,
) -> Result<Opened, Trouble> {
    let supported = device.default_output_config().map_err(trouble)?;
    let mut config = supported.config();
    config.buffer_size = BufferSize::Default;
    let rate = config.sample_rate;
    {
        // What waits was made for the speakers before.
        let mut bringing = player.bringing();
        let mut queue = player.queue();
        let cut = std::mem::take(&mut queue.cut);
        queue.samples.drain(..cut);
        let before = std::mem::replace(&mut queue.rate, rate);
        if before != rate && before != 0 {
            let mut waiting: Vec<f32> = queue.samples.drain(..).collect();
            waiting.extend(bringing.rest());
            queue.samples.extend(resampled(&waiting, before, rate));
        }
        // These have played nothing yet.
        (queue.sounding, queue.last, queue.apart) = (false, 0.0, 0.0);
    }
    let send = {
        let told = told.clone();
        move |samples: Vec<f32>| {
            let _ = told.send(Told::Sound(Sound::Played(samples)));
        }
    };
    let failed = lost(told.clone());
    let player = player.clone();
    let stream = match supported.sample_format() {
        SampleFormat::F32 => output::<f32>(device, config, player, send, failed),
        SampleFormat::I16 => output::<i16>(device, config, player, send, failed),
        SampleFormat::I32 => output::<i32>(device, config, player, send, failed),
        SampleFormat::U16 => output::<u16>(device, config, player, send, failed),
        other => return Err(Trouble::Other(format!("{other}"))),
    }
    .map_err(trouble)?;
    opened(stream, rate, chosen)
}

fn output<T>(
    device: &cpal::Device,
    config: StreamConfig,
    player: Player,
    send: impl Fn(Vec<f32>) + Send + 'static,
    failed: impl FnMut(cpal::Error) + Send + 'static,
) -> Result<cpal::Stream, cpal::Error>
where
    T: cpal::SizedSample + cpal::FromSample<f32>,
{
    let channels = usize::from(config.channels.max(1));
    let mut begins = true;
    device.build_output_stream(
        config,
        move |out: &mut [T], _: &_| {
            if std::mem::take(&mut begins) {
                ahead::of_all();
            }
            let mut samples = vec![0.0f32; out.len() / channels];
            player.fill(&mut samples);
            for (frame, sample) in out.chunks_mut(channels).zip(&samples) {
                // The first two are heard by everyone; the others are of a
                // room's speakers.
                for (at, out) in frame.iter_mut().enumerate() {
                    *out = T::from_sample(if at < 2 { *sample } else { 0.0 });
                }
            }
            send(samples);
        },
        failed,
        None,
    )
}

/// The channel of a microphone that has the voice: an interface with several
/// inputs has it on one, and their mean would make it quieter.
struct Loudest {
    channel: usize,
    powers: Vec<f32>,
}

impl Loudest {
    fn of(channels: usize) -> Self {
        Self {
            channel: 0,
            powers: vec![0.0; channels.max(1)],
        }
    }

    /// The sound of the channel. Another is taken only when it is much
    /// louder: to go from one to another is heard.
    fn follow(&mut self, samples: &[f32]) -> Vec<f32> {
        let channels = self.powers.len();
        let of = |channel: usize| samples.iter().skip(channel).step_by(channels).copied();
        if channels > 1 {
            let count = (samples.len() / channels).max(1) as f32;
            for (channel, power) in self.powers.iter_mut().enumerate() {
                let now = of(channel).map(|sample| sample * sample).sum::<f32>() / count;
                *power += (now - *power) * 0.1;
            }
            let (loudest, power) = self
                .powers
                .iter()
                .enumerate()
                .max_by(|a, b| a.1.total_cmp(b.1))
                .map_or((0, 0.0), |(channel, power)| (channel, *power));
            if power > self.powers[self.channel] * 4.0 {
                self.channel = loudest;
            }
        }
        of(self.channel).collect()
    }
}

/// Takes what is played out of what is heard.
pub struct Cleaner {
    pipeline: linear::LinearPipeline,
    heard: Stage,
    played: Stage,
    down: LinearResampler,
    gate: Gate,
    nearer: Nearer,
    beside: Beside,
    /// The frames heard since the speakers were last told of.
    unplayed: usize,
}

/// What the other programs play, while it is known: it reaches the
/// microphone with what this one plays, and is taken out with it. Two that
/// came one after the other would not be.
struct Beside {
    stage: Stage,
    down: LinearResampler,
    /// The frames of this program that wait for those of the others, which
    /// come without a hole; or those of all the speakers, that have both.
    waiting: VecDeque<Vec<f32>>,
    /// The frames of this program since one of the others came.
    since: usize,
    /// Takes this program out of what all the speakers play, for what the
    /// others say, when they can't be heard apart.
    own: Option<Box<Cleaner>>,
}

impl Beside {
    /// After as many frames without them, the others aren't there any more.
    const GONE: usize = 50;
    /// The frames that wait at most: the two clocks are not the same.
    const MOST: usize = 4;

    fn new() -> Option<Self> {
        Some(Self {
            stage: Stage::new(computer::RATE)?,
            down: LinearResampler::create(RATE as i32, HEARD_RATE as i32)?,
            waiting: VecDeque::new(),
            since: Self::GONE,
            own: None,
        })
    }

    fn waits(&mut self, frame: Vec<f32>) {
        self.waiting.push_back(frame);
        if self.waiting.len() > Self::MOST {
            self.waiting.pop_front();
        }
    }

    /// What the speakers play when this program plays `frame`, unless it is
    /// told of with the others.
    fn with(&mut self, frame: Vec<f32>) -> Option<Vec<f32>> {
        self.since = self.since.saturating_add(1);
        if let Some(own) = &mut self.own {
            own.played(&frame);
            // Nothing comes of the speakers while nothing plays.
            return Some(self.waiting.pop_front().unwrap_or(frame));
        }
        if self.since <= Self::GONE {
            self.waits(frame);
            return None;
        }
        Some(frame)
    }
}

/// Tells a user who speaks over the voice from what is left of the voice in
/// the microphone, by how much of the sound is still there without it: a
/// fiftieth at most when it was the voice, most of it when it is the user.
#[derive(Default)]
struct Gate {
    /// How much is heard, and is left, over the last tenth of a second.
    heard: f32,
    left: f32,
    /// The frames played so far that had sound, and those since the last.
    learnt: usize,
    since: usize,
}

impl Gate {
    /// The part that is left when the user speaks: more of it while the
    /// room is not known. Measured with many voices and rooms: with less,
    /// the voice cuts itself off, and with more, a quiet user is missed.
    const LEFT: f32 = 0.016;
    const LEFT_AT_FIRST: f32 = 0.4;
    /// The frames of sound it takes to know the room: two seconds and a half.
    const LEARNS_IN: usize = 250;
    /// How long a room goes on sounding, in frames.
    const LASTS: usize = 30;

    fn played(&mut self, frame: &[f32]) {
        if power(frame) > 1e-7 {
            self.learnt = self.learnt.saturating_add(1);
            self.since = 0;
        }
    }

    /// Whether what is `left` of `heard` is more than the voice.
    fn open(&mut self, heard: &[f32], left: &[f32]) -> bool {
        self.heard += (power(heard) - self.heard) * 0.1;
        self.left += (power(left) - self.left) * 0.1;
        self.since = self.since.saturating_add(1);
        let least = if self.learnt < Self::LEARNS_IN {
            Self::LEFT_AT_FIRST
        } else {
            Self::LEFT
        };
        self.learnt == 0 || self.since > Self::LASTS || self.left > self.heard * least
    }
}

/// Makes a quiet microphone as loud as another, for speech to be noticed in
/// it. A loud one is left as it is.
struct Nearer {
    /// How loud it is when it is loud: it falls slowly.
    level: f32,
}

impl Default for Nearer {
    fn default() -> Self {
        // As if it were quiet, until it is heard not to be.
        Self {
            level: Self::USUAL / Self::MOST,
        }
    }
}

impl Nearer {
    const USUAL: f32 = 0.05;
    const MOST: f32 = 6.0;

    fn bring(&mut self, frame: &mut [f32]) {
        let now = power(frame).sqrt();
        // Half as loud after five seconds.
        self.level = (self.level * 0.9986).max(now).max(1e-6);
        let gain = (Self::USUAL / self.level).clamp(1.0, Self::MOST);
        for sample in frame {
            *sample = (*sample * gain).clamp(-1.0, 1.0);
        }
    }
}

fn power(samples: &[f32]) -> f32 {
    samples.iter().map(|sample| sample * sample).sum::<f32>() / samples.len().max(1) as f32
}

/// Sound brought to [`RATE`], and cut in frames.
struct Stage {
    resampler: Option<LinearResampler>,
    waiting: Vec<f32>,
}

impl Stage {
    fn new(rate: u32) -> Option<Self> {
        Some(Self {
            resampler: match rate {
                RATE => None,
                rate => Some(LinearResampler::create(rate as i32, RATE as i32)?),
            },
            waiting: Vec::new(),
        })
    }

    fn frames(&mut self, samples: &[f32]) -> Vec<Vec<f32>> {
        match &self.resampler {
            // Nothing at first makes it say anything at all afterwards.
            Some(_) if samples.is_empty() => {}
            Some(resampler) => self.waiting.extend(resampler.resample(samples, false)),
            None => self.waiting.extend(samples),
        }
        let whole = self.waiting.len() / FRAME * FRAME;
        let frames: Vec<f32> = self.waiting.drain(..whole).collect();
        frames.chunks(FRAME).map(<[f32]>::to_vec).collect()
    }
}

impl Cleaner {
    /// For a microphone and speakers of these rates.
    pub fn new(heard: u32, played: u32) -> Option<Self> {
        let format = AudioFormat::ten_ms(RATE, 1);
        // The echo is taken out, and nothing else done: what makes a voice
        // pleasant to hear takes words from the recogniser.
        let pipeline = linear::builder(format, format)
            .initial_delay_ms(60)
            .enable_noise_suppression(false)
            .enable_gain_controller2(false)
            .enable_post_filter(false)
            .export_linear_output(true)
            .build()
            .map_err(|error| log::warn!("audio: the echo can't be taken out: {error}"))
            .ok()?;
        Some(Self {
            pipeline,
            heard: Stage::new(heard)?,
            played: Stage::new(played)?,
            down: LinearResampler::create(RATE as i32, HEARD_RATE as i32)?,
            gate: Gate::default(),
            nearer: Nearer::default(),
            beside: Beside::new()?,
            unplayed: 0,
        })
    }

    /// After as many frames heard without one from the speakers, they play
    /// nothing: there are none, or they stopped.
    const MUTE: usize = 30;

    /// Takes in what this program plays.
    pub fn played(&mut self, samples: &[f32]) {
        for frame in self.played.frames(samples) {
            if let Some(frame) = self.beside.with(frame) {
                self.plays(&frame);
            }
        }
    }

    /// Takes in what the others play: what they say, without this program.
    pub fn others(&mut self, sound: computer::Sound) -> Clean {
        let (samples, mixed) = match sound {
            computer::Sound::Apart(samples) => (samples, false),
            computer::Sound::Mixed(samples) => (samples, true),
            computer::Sound::Deaf(_) => return Clean::default(),
        };
        if mixed != self.beside.own.is_some() {
            self.beside.waiting.clear();
            self.beside.own = mixed.then(|| Self::new(RATE, RATE)).flatten().map(Box::new);
        }
        let mut heard = Clean::default();
        for mut frame in self.beside.stage.frames(&samples) {
            self.beside.since = 0;
            if let Some(own) = &mut self.beside.own {
                let clean = own.heard(&frame);
                heard.voice.extend(clean.voice);
                heard.words.extend(clean.words);
                self.beside.waits(frame);
                continue;
            }
            heard.words.extend(self.beside.down.resample(&frame, false));
            if let Some(own) = self.beside.waiting.pop_front() {
                frame.iter_mut().zip(own).for_each(|(sample, own)| *sample += own);
            }
            self.plays(&frame);
        }
        if heard.voice.is_empty() {
            heard.voice = heard.words.clone();
        }
        heard
    }

    /// The speakers play `frame`.
    fn plays(&mut self, frame: &[f32]) {
        self.unplayed = 0;
        self.gate.played(frame);
        if let Err(error) = self.pipeline.handle_render_frame(frame) {
            log::debug!("audio: a frame played was let go: {error}");
        }
    }

    /// What is left of what the microphone hears.
    pub fn heard(&mut self, samples: &[f32]) -> Clean {
        let mut voice = Vec::new();
        let mut words = Vec::new();
        let mut out = vec![0.0; FRAME];
        for frame in self.heard.frames(samples) {
            // Without the speakers, no words are left of what is heard: they
            // are told of as silent.
            if self.unplayed >= Self::MUTE {
                self.plays(&vec![0.0; FRAME]);
                self.unplayed = Self::MUTE;
            }
            self.unplayed += 1;
            match self.pipeline.process_capture_frame(&frame, &mut out) {
                Ok(true) => {
                    if !self.gate.open(&frame, &out) {
                        out.fill(0.0);
                    }
                    self.nearer.bring(&mut out);
                    voice.extend_from_slice(&out);
                }
                Ok(false) => {}
                Err(error) => log::warn!("audio: a frame heard was let go: {error}"),
            }
            // Before the harshest part, which takes the user with the voice
            // when both speak.
            while let Ok(Some(packet)) = self.pipeline.try_pull_linear_output() {
                words.extend_from_slice(packet.payload().samples());
            }
        }
        // The first sound of a microphone at another rate isn't a whole frame:
        // nothing at first makes the resampler say anything at all afterwards.
        if !voice.is_empty() {
            voice = self.down.resample(&voice, false);
        }
        Clean { voice, words }
    }
}

#[cfg(test)]
mod devices;

#[cfg(test)]
mod tests {
    use super::*;

    /// Something like speech: noise that comes and goes.
    fn babble(count: usize, mut seed: u32) -> Vec<f32> {
        (0..count)
            .map(|at| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let noise = (seed >> 16) as f32 / 32_768.0 - 1.0;
                let swell = (at as f32 / 9_000.0).sin().max(0.0);
                noise * swell * 0.3
            })
            .collect()
    }

    #[test]
    fn a_microphone_begins_without_a_burst() {
        for rate in [16_000, 44_100, RATE] {
            for round in 0..60 {
                // What was in memory before would be heard.
                drop((0..60).map(|at| vec![1e30_f32; (round * 37 + at * 211) % 6_000 + 4]).collect::<Vec<_>>());
                let mut cleaner = Cleaner::new(rate, rate).expect("a cleaner");
                for heard in vec![0.01; rate as usize / 20].chunks(rate as usize / 100) {
                    let clean = cleaner.heard(heard);
                    assert!(clean.voice.iter().chain(&clean.words).all(|sample| sample.abs() <= 1.0), "at {rate}");
                }
            }
        }
    }

    #[test]
    fn what_is_said_is_heard_whatever_is_played() {
        let said = babble(3 * RATE as usize, 7);
        let words = |plays: fn(usize) -> bool| {
            let mut cleaner = Cleaner::new(RATE, RATE).expect("a cleaner");
            let mut words = Vec::new();
            for (at, heard) in said.chunks(FRAME).enumerate() {
                if plays(at) {
                    cleaner.played(&[0.0; FRAME]);
                }
                words.extend(cleaner.heard(heard).words);
            }
            power(&words[words.len() / 3..])
        };
        let usual = words(|_| true);
        assert!(usual > 1e-4, "{usual}");
        // Without speakers, and with some that stop.
        for (what, plays) in [("none", (|_| false) as fn(usize) -> bool), ("stopped", |at| at < 50)] {
            let heard = words(plays);
            assert!(heard > usual / 2.0, "speakers, {what}: {heard} for {usual}");
        }
    }

    #[test]
    fn a_quiet_microphone_is_made_louder_and_no_other() {
        let mut nearer = Nearer::default();
        let mut loud = [0.3; FRAME];
        nearer.bring(&mut loud);
        assert_eq!(loud, [0.3; FRAME]);
        let mut quiet = [0.0; FRAME];
        for _ in 0..3000 {
            quiet = [0.005; FRAME];
            nearer.bring(&mut quiet);
        }
        assert!((quiet[0] - 0.03).abs() < 0.001, "{}", quiet[0]);
    }

    #[test]
    fn the_channel_with_the_voice_is_followed() {
        let mut loudest = Loudest::of(2);
        // Two as loud: the first, all along.
        assert_eq!(loudest.follow(&[0.1, 0.12, 0.1, 0.12]), [0.1, 0.1]);
        // The voice is on the second.
        let sound = [0.001, 0.3].repeat(200);
        loudest.follow(&sound);
        assert_eq!(loudest.follow(&sound), [0.3; 200]);
        assert_eq!(Loudest::of(1).follow(&[0.1, 0.2]), [0.1, 0.2]);
    }

    #[test]
    fn the_voice_is_taken_out_of_the_microphone() {
        let mut cleaner = Cleaner::new(RATE, RATE).expect("a cleaner");
        let played = babble(RATE as usize * 6, 7);
        let delay = RATE as usize * 40 / 1000;
        let mut heard = vec![0.0; delay];
        heard.extend(played.iter().map(|sample| sample * 0.5));
        let mut clean = Vec::new();
        for (played, heard) in played.chunks(FRAME).zip(heard.chunks(FRAME)) {
            cleaner.played(played);
            let heard = cleaner.heard(heard);
            assert_eq!(heard.words.len(), FRAME / 3);
            clean.extend(heard.voice);
        }
        // Once it has learnt the room: the last two seconds.
        let left = power(&clean[clean.len() - HEARD_RATE as usize * 2..]);
        let there = power(&heard[RATE as usize * 4..RATE as usize * 6]);
        let taken = 10.0 * (there / left.max(1e-12)).log10();
        assert!(taken > 20.0, "only {taken:.1} dB were taken out");
    }

    /// How many decibels quieter the last two seconds of `clean` are than the
    /// sound it was cleaned of.
    fn taken(clean: &[f32], of: &[f32]) -> f32 {
        let left = power(&clean[clean.len() - HEARD_RATE as usize * 2..]);
        let there = power(&of[of.len() - RATE as usize * 2..]);
        10.0 * (there / left.max(1e-12)).log10()
    }

    #[test]
    fn the_others_are_taken_out_of_the_microphone_with_the_voice() {
        let long = RATE as usize * 8;
        let (own, others) = (babble(long, 7), babble(long, 99));
        let both: Vec<f32> = own.iter().zip(&others).map(|(own, other)| own + other).collect();
        let delay = RATE as usize * 40 / 1000;
        let mut heard = vec![0.0; delay];
        heard.extend(both.iter().map(|sample| sample * 0.4));
        let clean = |told: bool| {
            let mut cleaner = Cleaner::new(RATE, RATE).expect("a cleaner");
            let (mut clean, mut said) = (Vec::new(), Vec::new());
            for at in (0..long).step_by(FRAME) {
                cleaner.played(&own[at..at + FRAME]);
                if told {
                    let sound = computer::Sound::Apart(others[at..at + FRAME].to_vec());
                    said.extend(cleaner.others(sound).words);
                }
                clean.extend(cleaner.heard(&heard[at..at + FRAME]).words);
            }
            (clean, said)
        };
        let (known, said) = clean(true);
        let known = taken(&known, &heard);
        assert!(known > 15.0, "only {known:.1} dB were taken out");
        let unknown = taken(&clean(false).0, &heard);
        assert!(unknown < known - 8.0, "{unknown:.1} dB without them, {known:.1} dB with");
        // What they say is as they said it.
        assert!(said.len().abs_diff(long / 3) < FRAME, "{}", said.len());
        // But for what is too high for a voice, two thirds of this noise.
        assert!((4.0..6.0).contains(&taken(&said, &others)));
    }

    #[test]
    fn once_the_others_are_gone_the_voice_is_taken_out_alone() {
        let mut beside = Beside::new().expect("a resampler");
        let frame = || vec![0.1; FRAME];
        assert_eq!(beside.with(frame()), Some(frame()));
        beside.since = 0;
        assert_eq!(beside.with(frame()), None, "it waits for theirs");
        for _ in 1..Beside::GONE {
            assert_eq!(beside.with(frame()), None);
        }
        assert_eq!(beside.with(frame()), Some(frame()));
        assert_eq!(beside.waiting.len(), Beside::MOST);
    }

    #[test]
    fn the_voice_is_taken_out_of_what_all_the_speakers_play() {
        let long = RATE as usize * 8;
        let (own, others) = (babble(long, 7), babble(long, 99));
        let mut cleaner = Cleaner::new(RATE, RATE).expect("a cleaner");
        // The system gives it 10 ms later. The others fall silent at last.
        let silent = long - RATE as usize * 3;
        let mixed: Vec<f32> = (0..long)
            .map(|at| {
                let other = if at < silent { others[at] } else { 0.0 };
                other + if at < FRAME { 0.0 } else { own[at - FRAME] }
            })
            .collect();
        let mut said = Vec::new();
        for at in (0..long).step_by(FRAME) {
            cleaner.played(&own[at..at + FRAME]);
            let sound = computer::Sound::Mixed(mixed[at..at + FRAME].to_vec());
            said.extend(cleaner.others(sound).words);
        }
        let taken = taken(&said, &mixed);
        assert!(taken > 15.0, "only {taken:.1} dB of the voice were taken out");
    }

    /// The most two samples that follow each other differ by.
    fn steepest(sound: &[f32]) -> f32 {
        let steps = sound.windows(2).map(|two| (two[1] - two[0]).abs());
        steps.fold(0.0, f32::max)
    }

    /// What `player` plays for `count` samples, 10 ms at a time.
    fn played(player: &Player, count: usize) -> Vec<f32> {
        let mut out = vec![0.0; count];
        out.chunks_mut(FADE).for_each(|out| player.fill(out));
        out
    }

    /// A note as loud as a voice, at [`RATE`].
    fn note(count: usize) -> Vec<f32> {
        let turn = std::f32::consts::TAU * 220.0 / RATE as f32;
        (0..count).map(|at| (at as f32 * turn).sin() * 0.5).collect()
    }

    /// The most the notes above and what dies away of them differ by from a
    /// sample to the next.
    const SMOOTH: f32 = 0.03;

    #[test]
    fn a_voice_given_in_parts_is_heard_as_if_given_whole() {
        let voice = crate::samples::of("Fabien", crate::Language::French).expect("a recording");
        let (sound, from) = (voice.sound, voice.rate);
        for to in [48_000, 44_100, 24_000] {
            let whole = resampled(&sound, from, to);
            for part in [1920, 1001, 77] {
                let player = Player::default();
                player.queue().rate = to;
                for part in sound.chunks(part) {
                    player.play(part, from);
                }
                player.finish();
                let joined: Vec<f32> = player.queue().samples.iter().copied().collect();
                assert_eq!(joined.len(), whole.len(), "{part} at {to}");
                let off = joined.iter().zip(&whole).map(|(a, b)| (a - b).abs());
                let off = off.fold(0.0, f32::max);
                assert!(off < 1e-5, "{part} at {to}: {off}");
            }
        }
    }

    #[test]
    fn a_voice_that_is_late_stops_and_goes_on_without_a_click() {
        let player = Player::default();
        player.queue().rate = RATE;
        let note = note(RATE as usize);
        player.play(&note[..5050], RATE);
        let mut heard = played(&player, 9600);
        assert!(heard[9000].abs() < 0.001, "it is silent");
        assert!(!player.playing().load(Ordering::Relaxed));
        // Too little for it not to stop again at once.
        player.play(&note[5050..9000], RATE);
        heard.extend(played(&player, 4800));
        assert!(heard[9600..].iter().all(|sample| sample.abs() < 0.001));
        player.play(&note[9000..30_000], RATE);
        heard.extend(played(&player, 4800));
        assert!(heard[14_400..].iter().any(|sample| sample.abs() > 0.4));
        assert!(steepest(&heard) < SMOOTH, "{}", steepest(&heard));
    }

    #[test]
    fn a_voice_that_stopped_begins_from_then_on_once_there_is_some_of_it() {
        let player = |leads: u64| {
            let player = Player::default();
            player.queue().rate = RATE;
            player.leads(Duration::from_millis(leads));
            player
        };
        let sound = note(RATE as usize);
        let (part, while_made) = (RATE as usize * 80 / 1000, RATE as usize * 90 / 1000);
        // Each part but the first takes a little longer than it lasts, then
        // the voice is ahead again.
        let hears = |player: &Player| {
            let mut heard = Vec::new();
            for (at, part) in sound.chunks(part).enumerate() {
                player.play(part, RATE);
                heard.extend(played(player, if at < 4 { while_made } else { 960 }));
            }
            player.finish();
            heard.extend(played(player, RATE as usize * 2));
            heard
        };
        let holes = |heard: &[f32]| {
            let begins = heard.iter().position(|sample| sample.abs() > 0.01).expect("it is heard");
            let lasts = RATE as usize - 960;
            let hole = heard[begins..begins + lasts].windows(480).any(|some| some.iter().all(|sample| sample.abs() < 0.001));
            (begins, hole)
        };
        // Nothing is waited for until it stopped once.
        let slow = player(100);
        let (begins, hole) = holes(&hears(&slow));
        assert!(hole && begins < 480, "it begins after {begins} samples");
        let (begins, hole) = holes(&hears(&slow));
        assert!(!hole, "it stops again");
        assert!(begins > 480 && begins <= RATE as usize * 101 / 1000, "it begins after {begins} samples");
        let never = player(0);
        hears(&never);
        assert!(holes(&hears(&never)).1, "it isn't to wait");
        // What is there at once, or whole, doesn't wait.
        slow.play(&note(RATE as usize / 4), RATE);
        assert!(played(&slow, 480).iter().any(|sample| sample.abs() > 0.01));
        slow.stop();
        played(&slow, RATE as usize);
        slow.play(&note(2000), RATE);
        slow.finish();
        assert!(played(&slow, 480).iter().any(|sample| sample.abs() > 0.01));
        // Nor does anything, a while later.
        played(&slow, RATE as usize);
        slow.queue().slow = Instant::now().checked_sub(SLOW);
        assert!(holes(&hears(&slow)).0 < 480);
    }

    #[test]
    fn what_is_late_is_not_waited_for_without_end() {
        let start = |more: usize| {
            let player = Player::default();
            player.queue().rate = RATE;
            player.play(&note(5050), RATE);
            played(&player, 9600);
            player.play(&note(more), RATE);
            player
        };
        let sounds = |player: &Player, within: usize| {
            played(player, within).iter().any(|sample| sample.abs() > 0.1)
        };
        // Nothing more comes, and it isn't known.
        assert!(sounds(&start(2000), RATE as usize * AHEAD / 1000 + 960));
        let player = start(2000);
        player.finish();
        assert!(sounds(&player, 960), "it is the end");
        // A sentence that waits for the next to be written isn't late.
        let player = Player::default();
        player.queue().rate = RATE;
        player.play(&[note(5050), vec![0.0; 4800]].concat(), RATE);
        played(&player, 14_400);
        player.play(&note(2000), RATE);
        assert!(sounds(&player, 960));
    }

    #[test]
    fn a_sound_that_replaces_another_doesn_t_click() {
        let player = Player::default();
        player.queue().rate = RATE;
        player.play(&note(9000), RATE);
        let mut heard = played(&player, 480 * 4 + 50);
        for start in [50, 4000, 70] {
            player.stop();
            player.play(&note(9000)[start..], RATE);
            heard.extend(played(&player, 200));
        }
        heard.extend(played(&player, 2000));
        assert!(steepest(&heard) < SMOOTH, "{}", steepest(&heard));
        assert!(heard[heard.len() - 480..].iter().any(|sample| *sample > 0.45));
        // Cut before any of it was heard, it isn't.
        let player = Player::default();
        player.play(&note(9000), RATE);
        player.stop();
        assert!(played(&player, 960).iter().all(|sample| *sample == 0.0));
    }

    #[test]
    fn the_player_plays_in_order_and_stops_with_a_fade() {
        let player = Player::default();
        player.queue().rate = RATE;
        player.play(&note(3000), RATE);
        assert!(player.playing().load(Ordering::Relaxed));
        assert_eq!(played(&player, 960), note(960));
        assert!(player.level() > 0.5);
        player.stop();
        assert!(played(&player, FADE).iter().any(|sample| *sample > 0.2));
        assert!(played(&player, 20).iter().all(|sample| sample.abs() < 0.001));
        assert!(!player.playing().load(Ordering::Relaxed));
        player.play(&[0.5; 2000], RATE);
        let mut out = [0.0; 1000];
        player.fill(&mut out);
        assert!(out[999] > 0.49);
        player.stop();
        let mut out = [1.0; FADE + 20];
        player.fill(&mut out);
        assert!(out[0] > 0.4 && out[FADE / 2] < 0.3);
        assert_eq!(out[FADE..], [0.0; 20]);
        assert!(!player.playing().load(Ordering::Relaxed));
        // What comes next is not faded.
        player.play(&note(480), RATE);
        let out = played(&player, 480);
        assert!(out.iter().zip(note(480)).all(|(out, note)| (out - note).abs() < 0.002));
    }

    #[test]
    fn a_pause_keeps_what_waits_and_a_stop_during_it_forgets_it() {
        let player = Player::default();
        player.queue().rate = RATE;
        player.play(&[0.5; 3000], RATE);
        player.pause();
        assert!(!player.playing().load(Ordering::Relaxed));
        let mut out = [1.0; 1000];
        player.fill(&mut out);
        assert_eq!(out[FADE..], [0.0; 520]);
        let left = player.left();
        player.fill(&mut out);
        assert_eq!(player.left(), left, "nothing goes by while it is paused");
        player.resume();
        assert!(player.playing().load(Ordering::Relaxed));
        player.fill(&mut out);
        assert!(out[0] < 0.1);
        assert!((out[999] - 0.5).abs() < 0.001);
        player.pause();
        player.stop();
        assert!(player.left().is_zero());
        // What is said meanwhile waits for the end of the pause.
        player.play(&[0.5; 1000], RATE);
        player.fill(&mut out);
        assert_eq!(out[FADE..], [0.0; 520]);
        assert!(!player.left().is_zero());
    }

    #[test]
    fn nothing_waits_for_speakers_that_aren_t_there() {
        let player = Player::default();
        player.play(&[0.5; 100], RATE);
        player.deaf(true);
        assert!(player.left().is_zero());
        player.play(&[0.5; 100], RATE);
        assert!(player.left().is_zero());
        player.deaf(false);
        player.play(&[0.5; 100], RATE);
        assert!(!player.left().is_zero());
    }
}
