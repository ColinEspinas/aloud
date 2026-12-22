//! The microphone and the speakers.
//!
//! What the speakers play is taken out of what the microphone hears (echo
//! cancellation), for the user to talk over the voice without a headset.
//! The streams live on a thread of their own, as some systems keep them to
//! the thread that made them.

use crate::hearing::{Clean, RATE as HEARD_RATE};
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
}

/// What is waiting to be played, at the rate of the speakers.
struct Queue {
    samples: VecDeque<f32>,
    rate: u32,
    /// There are no speakers: nothing would ever be played.
    deaf: bool,
    /// What waits is kept, and nothing is heard of it.
    paused: bool,
    /// What is left is the end of what was cut.
    cut: bool,
    /// How much of the sound is let through, on its way between none and
    /// all: a sound that starts or stops at once clicks.
    gain: f32,
}

impl Default for Queue {
    fn default() -> Self {
        Self {
            samples: VecDeque::new(),
            rate: 0,
            deaf: false,
            paused: false,
            cut: false,
            gain: 1.0,
        }
    }
}

/// The samples a sound fades over: 10 ms.
const FADE: usize = 480;

/// What the speakers are given to play.
#[derive(Clone, Default)]
pub struct Player {
    queue: Arc<Mutex<Queue>>,
    playing: Arc<AtomicBool>,
    level: Arc<AtomicU32>,
}

impl Player {
    fn queue(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(|error| error.into_inner())
    }

    /// Plays `samples` after what is waiting.
    pub fn play(&self, samples: &[f32], rate: u32) {
        let to = match self.queue().rate {
            0 => RATE,
            rate => rate,
        };
        let samples = resampled(samples, rate, to);
        let mut queue = self.queue();
        if queue.deaf {
            return;
        }
        if std::mem::take(&mut queue.cut) {
            queue.samples.clear();
        }
        queue.samples.extend(samples);
        self.playing.store(!queue.paused, Ordering::Relaxed);
    }

    /// Stops at once, and forgets what is waiting.
    pub fn stop(&self) {
        let mut queue = self.queue();
        if queue.paused {
            queue.samples.clear();
        } else {
            queue.samples.truncate(FADE);
            queue.cut = !queue.samples.is_empty();
        }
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
            .store(!queue.samples.is_empty(), Ordering::Relaxed);
    }

    /// Whether there are speakers. Without any, nothing waits.
    fn deaf(&self, deaf: bool) {
        let mut queue = self.queue();
        queue.deaf = deaf;
        if deaf {
            queue.samples.clear();
            self.playing.store(false, Ordering::Relaxed);
        }
    }

    /// How long what is waiting lasts.
    pub fn left(&self) -> Duration {
        let queue = self.queue();
        Duration::from_secs_f64(queue.samples.len() as f64 / f64::from(queue.rate.max(1)))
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
            let silenced = queue.paused || queue.cut;
            let step = 1.0 / FADE as f32;
            queue.gain = if silenced {
                (queue.gain - step).max(0.0)
            } else {
                (queue.gain + step).min(1.0)
            };
            *sample = if queue.paused && queue.gain <= 0.0 {
                0.0
            } else {
                queue.samples.pop_front().unwrap_or(0.0) * queue.gain
            };
        }
        if queue.samples.is_empty() {
            if std::mem::take(&mut queue.cut) {
                queue.gain = 1.0;
            }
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

enum Told {
    Use(Chosen),
    /// A device went away, or the system's own changed.
    Lost,
    Sound(Sound),
}

enum Sound {
    /// From the microphone, at its rate.
    Heard(Vec<f32>),
    /// To the speakers, at theirs.
    Played(Vec<f32>),
}

/// The devices, open.
pub struct Audio {
    told: Sender<Told>,
    level: Arc<AtomicU32>,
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
        let _ = told.send(Told::Use(chosen));
        std::thread::Builder::new().name("audio".into()).spawn({
            let (told, player, level) = (told.clone(), player.clone(), level.clone());
            move || run(&receiver, &told, &player, &level, &heard, &happened)
        })?;
        Ok(Self {
            told,
            level,
            player,
        })
    }

    /// Changes to the devices `chosen`.
    pub fn choose(&self, chosen: Chosen) {
        let _ = self.told.send(Told::Use(chosen));
    }

    /// How loud the microphone is now, from 0 to 1.
    pub fn level(&self) -> f32 {
        f32::from_bits(self.level.load(Ordering::Relaxed))
    }
}

/// How long after a device couldn't be opened it is tried again: it may
/// have been plugged in, or let go of by another application.
const TRIED_AGAIN: Duration = Duration::from_secs(3);

/// The streams, each with its rate, and what their sound goes through.
#[derive(Default)]
struct Open {
    microphone: Option<(cpal::Stream, u32)>,
    speakers: Option<(cpal::Stream, u32)>,
    cleaner: Option<Cleaner>,
}

impl Open {
    fn whole(&self) -> bool {
        self.microphone.is_some() && self.speakers.is_some()
    }

    /// Opens what isn't, of the devices `chosen`.
    fn complete(
        &mut self,
        chosen: &Chosen,
        told: &Sender<Told>,
        player: &Player,
        happened: &dyn Fn(Happened),
    ) {
        let host = cpal::default_host();
        let by_id = |id: &Option<String>| {
            id.as_ref()
                .and_then(|id| id.parse().ok())
                .and_then(|id| host.device_by_id(&id))
        };
        let mut changed = false;
        let mut lacks = Happened::default();
        if self.speakers.is_none() {
            let opened = by_id(&chosen.speakers)
                .or_else(|| host.default_output_device())
                .ok_or(Trouble::Missing)
                .and_then(|device| open_speakers(&device, told, player));
            player.deaf(opened.is_err());
            match opened {
                Ok(speakers) => {
                    self.speakers = Some(speakers);
                    changed = true;
                }
                Err(why) => lacks.speakers = Some(why),
            }
        }
        if self.microphone.is_none() {
            let opened = by_id(&chosen.microphone)
                .or_else(|| host.default_input_device())
                .ok_or(Trouble::Missing)
                .and_then(|device| open_microphone(&device, told));
            match opened {
                Ok(microphone) => {
                    self.microphone = Some(microphone);
                    changed = true;
                }
                Err(why) => lacks.microphone = Some(why),
            }
        }
        if changed {
            let played = self.speakers.as_ref().map_or(RATE, |(_, rate)| *rate);
            self.cleaner = self
                .microphone
                .as_ref()
                .and_then(|(_, heard)| Cleaner::new(*heard, played));
        }
        happened(lacks);
    }
}

fn run(
    receiver: &Receiver<Told>,
    told: &Sender<Told>,
    player: &Player,
    level: &AtomicU32,
    heard: &dyn Fn(Clean),
    happened: &dyn Fn(Happened),
) {
    let mut chosen = Chosen::default();
    let mut open = Open::default();
    let mut tried = Instant::now();
    loop {
        let next = match receiver.recv_timeout(TRIED_AGAIN) {
            Ok(next) => Some(next),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        if !open.whole() && tried.elapsed() >= TRIED_AGAIN {
            open.complete(&chosen, told, player, happened);
            tried = Instant::now();
        }
        let Some(next) = next else { continue };
        match next {
            Told::Sound(sound) => {
                let Some(cleaner) = &mut open.cleaner else {
                    continue;
                };
                match sound {
                    Sound::Played(samples) => cleaner.played(&samples),
                    Sound::Heard(samples) => {
                        level.store(loudness(&samples).to_bits(), Ordering::Relaxed);
                        let clean = cleaner.heard(&samples);
                        if !clean.words.is_empty() {
                            heard(clean);
                        }
                    }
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
                    if let Told::Use(to) = next {
                        later = Some(to);
                    }
                }
                chosen = later.unwrap_or(chosen);
                open.complete(&chosen, told, player, happened);
                tried = Instant::now();
            }
        }
    }
}

/// What a stream says when it fails: the device is opened again when it
/// went away.
fn lost(told: Sender<Told>) -> impl FnMut(cpal::Error) + Send + 'static {
    move |error| {
        log::warn!("audio: {error}");
        if matches!(
            error.kind(),
            cpal::ErrorKind::DeviceNotAvailable
                | cpal::ErrorKind::StreamInvalidated
                | cpal::ErrorKind::DeviceChanged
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

fn open_microphone(
    device: &cpal::Device,
    told: &Sender<Told>,
) -> Result<(cpal::Stream, u32), Trouble> {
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
    stream.play().map_err(trouble)?;
    Ok((stream, rate))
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
    device.build_input_stream(
        config,
        move |samples: &[T], _: &_| {
            let samples: Vec<f32> = samples.iter().map(|sample| sample.to_sample()).collect();
            send(loudest.follow(&samples));
        },
        failed,
        None,
    )
}

fn open_speakers(
    device: &cpal::Device,
    told: &Sender<Told>,
    player: &Player,
) -> Result<(cpal::Stream, u32), Trouble> {
    let supported = device.default_output_config().map_err(trouble)?;
    let mut config = supported.config();
    config.buffer_size = BufferSize::Default;
    let rate = config.sample_rate;
    {
        // What waits was made for the speakers before.
        let mut queue = player.queue();
        let before = std::mem::replace(&mut queue.rate, rate);
        if before != rate && before != 0 {
            let waiting: Vec<f32> = queue.samples.drain(..).collect();
            queue.samples.extend(resampled(&waiting, before, rate));
        }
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
    stream.play().map_err(trouble)?;
    Ok((stream, rate))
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
    device.build_output_stream(
        config,
        move |out: &mut [T], _: &_| {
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
        })
    }

    /// Takes in what the speakers play.
    pub fn played(&mut self, samples: &[f32]) {
        for frame in self.played.frames(samples) {
            self.gate.played(&frame);
            if let Err(error) = self.pipeline.handle_render_frame(&frame) {
                log::debug!("audio: a frame played was let go: {error}");
            }
        }
    }

    /// What is left of what the microphone hears.
    pub fn heard(&mut self, samples: &[f32]) -> Clean {
        let mut voice = Vec::new();
        let mut words = Vec::new();
        let mut out = vec![0.0; FRAME];
        for frame in self.heard.frames(samples) {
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
        Clean {
            voice: self.down.resample(&voice, false),
            words,
        }
    }
}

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

    #[test]
    fn the_player_plays_in_order_and_stops_with_a_fade() {
        let player = Player::default();
        player.queue().rate = RATE;
        player.play(&[0.5; 2000], RATE);
        assert!(player.playing().load(Ordering::Relaxed));
        let mut out = [0.0; 100];
        player.fill(&mut out);
        assert_eq!(out, [0.5; 100]);
        assert!(player.level() > 0.5);
        player.stop();
        let mut out = [1.0; FADE + 20];
        player.fill(&mut out);
        assert!(out[0] > 0.4 && out[FADE / 2] < 0.3);
        assert_eq!(out[FADE..], [0.0; 20]);
        assert!(!player.playing().load(Ordering::Relaxed));
        // What comes next is not faded.
        player.play(&[0.25; 10], RATE);
        let mut out = [0.0; 10];
        player.fill(&mut out);
        assert_eq!(out, [0.25; 10]);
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
