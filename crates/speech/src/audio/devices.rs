//! Devices that come and go, played by the test under `cpal`: no microphone
//! is opened, and nothing is heard.

use super::*;
use cpal::{
    Data, DeviceDescription, DeviceDescriptionBuilder, DeviceId, Error, ErrorKind, FrameCount,
    HostId, InputCallbackInfo, InputStreamTimestamp, OutputCallbackInfo, OutputStreamTimestamp,
    StreamInstant, SupportedBufferSize, SupportedStreamConfig, SupportedStreamConfigRange,
    platform::CustomHost,
};

type Takes = Box<dyn FnMut(&Data, &InputCallbackInfo) + Send>;
type Gives = Box<dyn FnMut(&mut Data, &OutputCallbackInfo) + Send>;
type Fails = Box<dyn FnMut(Error) + Send>;

/// Something plugged into the computer.
struct Plugged {
    name: &'static str,
    hears: bool,
    /// Another application has it.
    busy: bool,
    streams: Vec<(u32, Way, Fails)>,
}

enum Way {
    In(Takes),
    Out(Gives),
}

/// The computer: the first of each kind is the system's own.
#[derive(Clone, Default)]
struct Computer {
    plugged: Arc<Mutex<Vec<Plugged>>>,
    opened: Arc<AtomicU32>,
}

#[derive(Clone)]
struct Seen {
    name: &'static str,
    hears: bool,
    of: Computer,
}

impl PartialEq for Seen {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name
    }
}

impl Eq for Seen {}

impl std::hash::Hash for Seen {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.name.hash(state);
    }
}

impl std::fmt::Debug for Seen {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name)
    }
}

impl std::fmt::Display for Seen {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name)
    }
}

/// Closed when it is dropped, as every stream is.
struct Closes(u32, Computer);

impl Computer {
    fn with(devices: &[(&'static str, bool)]) -> Self {
        let this = Self::default();
        devices.iter().for_each(|(name, hears)| this.plug(name, *hears));
        this
    }

    fn all(&self) -> MutexGuard<'_, Vec<Plugged>> {
        self.plugged.lock().unwrap_or_else(|error| error.into_inner())
    }

    fn plug(&self, name: &'static str, hears: bool) {
        self.all().push(Plugged {
            name,
            hears,
            busy: false,
            streams: Vec::new(),
        });
    }

    fn unplug(&self, name: &str) {
        self.fails(name, ErrorKind::DeviceNotAvailable);
        self.all().retain(|device| device.name != name);
    }

    /// The streams of `name` end for `why`.
    fn fails(&self, name: &str, why: ErrorKind) {
        let mut all = self.all();
        for device in all.iter_mut().filter(|device| device.name == name) {
            for (.., mut fails) in device.streams.drain(..) {
                fails(why.into());
            }
        }
    }

    fn busy(&self, name: &str, busy: bool) {
        let mut all = self.all();
        all.iter_mut().filter(|it| it.name == name).for_each(|it| it.busy = busy);
    }

    /// The devices that are used.
    fn used(&self) -> Vec<&'static str> {
        let used = |device: &&Plugged| !device.streams.is_empty();
        self.all().iter().filter(used).map(|device| device.name).collect()
    }

    /// 10 ms go by on the devices but `stuck`: each is given or gives its
    /// sound, which is `loud` for a microphone.
    fn goes_on(&self, loud: f32, stuck: &str) {
        let now = StreamInstant::new(1, 0);
        for device in self.all().iter_mut().filter(|device| device.name != stuck) {
            for (_, way, _) in &mut device.streams {
                let mut sound = [loud; FRAME];
                // SAFETY: it is as many samples as is said, and outlives the call.
                let mut data = unsafe {
                    Data::from_parts(sound.as_mut_ptr().cast(), FRAME, SampleFormat::F32)
                };
                match way {
                    Way::In(takes) => {
                        let timestamp = InputStreamTimestamp { callback: now, capture: now };
                        takes(&data, &InputCallbackInfo::new(timestamp));
                    }
                    Way::Out(gives) => {
                        let timestamp = OutputStreamTimestamp { callback: now, playback: now };
                        gives(&mut data, &OutputCallbackInfo::new(timestamp));
                    }
                }
            }
        }
    }

    fn seen(&self, hears: bool) -> impl Iterator<Item = Seen> + use<> {
        let of = self.clone();
        let names: Vec<_> = self.all().iter().filter(|it| it.hears == hears).map(|it| it.name).collect();
        names.into_iter().map(move |name| Seen { name, hears, of: of.clone() })
    }
}

impl HostTrait for Computer {
    type Devices = std::vec::IntoIter<Seen>;
    type Device = Seen;

    fn is_available() -> bool {
        true
    }

    fn devices(&self) -> Result<Self::Devices, Error> {
        Ok(self.seen(true).chain(self.seen(false)).collect::<Vec<_>>().into_iter())
    }

    fn default_input_device(&self) -> Option<Seen> {
        self.seen(true).next()
    }

    fn default_output_device(&self) -> Option<Seen> {
        self.seen(false).next()
    }
}

impl Seen {
    fn config(&self, hears: bool) -> Result<SupportedStreamConfig, Error> {
        if self.hears != hears {
            return Err(ErrorKind::UnsupportedOperation.into());
        }
        Ok(SupportedStreamConfig::new(1, RATE, SupportedBufferSize::Unknown, SampleFormat::F32))
    }

    fn open(&self, way: Way, fails: Fails) -> Result<Closes, Error> {
        let mut all = self.of.all();
        let device = all.iter_mut().find(|device| device.name == self.name);
        let device = device.ok_or(ErrorKind::DeviceNotAvailable)?;
        if device.busy {
            return Err(ErrorKind::DeviceBusy.into());
        }
        let stream = self.of.opened.fetch_add(1, Ordering::Relaxed);
        device.streams.push((stream, way, fails));
        Ok(Closes(stream, self.of.clone()))
    }
}

impl DeviceTrait for Seen {
    type SupportedInputConfigs = std::iter::Empty<SupportedStreamConfigRange>;
    type SupportedOutputConfigs = std::iter::Empty<SupportedStreamConfigRange>;
    type Stream = Closes;

    fn description(&self) -> Result<DeviceDescription, Error> {
        Ok(DeviceDescriptionBuilder::new(self.name).build())
    }

    fn id(&self) -> Result<DeviceId, Error> {
        Ok(DeviceId::new(HostId::Custom, self.name))
    }

    fn supported_input_configs(&self) -> Result<Self::SupportedInputConfigs, Error> {
        Ok(std::iter::empty())
    }

    fn supported_output_configs(&self) -> Result<Self::SupportedOutputConfigs, Error> {
        Ok(std::iter::empty())
    }

    fn default_input_config(&self) -> Result<SupportedStreamConfig, Error> {
        self.config(true)
    }

    fn default_output_config(&self) -> Result<SupportedStreamConfig, Error> {
        self.config(false)
    }

    fn build_input_stream_raw<D, E>(
        &self,
        _: StreamConfig,
        _: SampleFormat,
        takes: D,
        fails: E,
        _: Option<Duration>,
    ) -> Result<Closes, Error>
    where
        D: FnMut(&Data, &InputCallbackInfo) + Send + 'static,
        E: FnMut(Error) + Send + 'static,
    {
        self.open(Way::In(Box::new(takes)), Box::new(fails))
    }

    fn build_output_stream_raw<D, E>(
        &self,
        _: StreamConfig,
        _: SampleFormat,
        gives: D,
        fails: E,
        _: Option<Duration>,
    ) -> Result<Closes, Error>
    where
        D: FnMut(&mut Data, &OutputCallbackInfo) + Send + 'static,
        E: FnMut(Error) + Send + 'static,
    {
        self.open(Way::Out(Box::new(gives)), Box::new(fails))
    }
}

impl StreamTrait for Closes {
    fn play(&self) -> Result<(), Error> {
        Ok(())
    }

    fn pause(&self) -> Result<(), Error> {
        Ok(())
    }

    fn now(&self) -> StreamInstant {
        StreamInstant::new(1, 0)
    }

    fn buffer_size(&self) -> Result<FrameCount, Error> {
        Ok(FRAME as FrameCount)
    }
}

impl Drop for Closes {
    fn drop(&mut self) {
        for device in self.1.all().iter_mut() {
            device.streams.retain(|(stream, ..)| *stream != self.0);
        }
    }
}

/// Aloud's side of the sound, on `computer`.
struct Tried {
    told: Sender<Told>,
    computer: Computer,
    player: Player,
    heard: Receiver<Clean>,
    happened: Receiver<Happened>,
    wanted: Arc<AtomicBool>,
}

/// How often the devices are looked at here.
const EVERY: Duration = Duration::from_millis(60);
const SOON: Duration = Duration::from_secs(10);

impl Tried {
    fn on(computer: &Computer, microphone: Option<&str>, speakers: Option<&str>) -> Self {
        let (told, receiver) = channel();
        let (hears, heard) = channel();
        let (happens, happened) = channel();
        let player = Player::default();
        let wanted = Arc::new(AtomicBool::default());
        std::thread::spawn({
            let (computer, told, player, wanted) = (computer.clone(), told.clone(), player.clone(), wanted.clone());
            move || {
                let around = Around {
                    host: &cpal::Host::from(CustomHost::from_host(computer)),
                    told: &told,
                    player: &player,
                    happened: &move |what| drop(happens.send(what)),
                    wanted: &wanted,
                };
                let heard = move |clean| drop(hears.send(clean));
                run(&around, EVERY, &receiver, &AtomicU32::default(), &heard);
            }
        });
        let id = |name: &str| format!("custom:{name}");
        let chosen = Chosen {
            microphone: microphone.map(id),
            speakers: speakers.map(id),
            deaf: false,
        };
        told.send(Told::Use(chosen)).expect("told");
        Self {
            told,
            computer: computer.clone(),
            player,
            heard,
            happened,
            wanted,
        }
    }

    /// Lets time go by until `done`, with every device but `stuck` at work.
    fn until(&self, stuck: &str, done: impl Fn(&Self) -> bool) {
        let begun = Instant::now();
        while !done(self) {
            assert!(begun.elapsed() < SOON, "it uses {:?}", self.computer.used());
            self.computer.goes_on(0.1, stuck);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn uses(&self, devices: &[&str]) {
        self.until("", |this| this.computer.used() == devices);
    }

    /// How much silence was heard since it was last asked, in seconds.
    fn silence(&self) -> f32 {
        let silent = |clean: &Clean| clean.voice.iter().chain(&clean.words).all(|it| *it == 0.0);
        let heard = self.heard.try_iter().filter(silent).map(|clean| clean.words.len());
        heard.sum::<usize>() as f32 / HEARD_RATE as f32
    }
}

#[test]
fn a_microphone_the_user_has_yet_to_allow_is_not_opened() {
    let computer = Computer::with(&[("microphone", true), ("speakers", false)]);
    let tried = Tried::on(&computer, None, None);
    let _ = tried.told.send(Told::Use(Chosen { deaf: true, ..Chosen::default() }));
    tried.uses(&["speakers"]);
    // Nor is it looked for.
    std::thread::sleep(EVERY * 4);
    tried.uses(&["speakers"]);
    let _ = tried.told.send(Told::Use(Chosen::default()));
    tried.uses(&["microphone", "speakers"]);
}

#[test]
fn the_others_are_heard_only_while_the_user_is_listened_to() {
    let computer = Computer::with(&[("microphone", true), ("speakers", false)]);
    let tried = Tried::on(&computer, None, None);
    let wanted = |so: bool| tried.until("", |tried| tried.wanted.load(Ordering::Relaxed) == so);
    wanted(true);
    // Muted.
    tried.told.send(Told::Minds(false)).expect("told");
    wanted(false);
    // Whatever becomes of the devices meanwhile.
    tried.told.send(Told::Use(Chosen::default())).expect("told");
    tried.until("", |tried| tried.happened.try_iter().count() > 0);
    std::thread::sleep(EVERY * 3);
    assert!(!tried.wanted.load(Ordering::Relaxed));
    tried.told.send(Told::Minds(true)).expect("told");
    wanted(true);
    // The user hasn't allowed the microphone yet: they are asked for nothing
    // else.
    tried.told.send(Told::Use(Chosen { deaf: true, ..Chosen::default() })).expect("told");
    wanted(false);
}

#[test]
fn a_microphone_that_goes_with_no_other_is_heard_as_a_silence_that_ends_the_sentence() {
    let computer = Computer::with(&[("microphone", true), ("speakers", false)]);
    let tried = Tried::on(&computer, None, None);
    tried.uses(&["microphone", "speakers"]);
    tried.until("", |tried| tried.heard.try_recv().is_ok());
    computer.unplug("microphone");
    let begun = Instant::now();
    let mut silence = tried.silence();
    while silence < GONE.as_secs_f32() && begun.elapsed() < SOON {
        std::thread::sleep(Duration::from_millis(5));
        silence += tried.silence();
    }
    // Told once, and all of it at once.
    assert!((silence - GONE.as_secs_f32()).abs() < 0.2, "{silence}");
    let lacks = tried.happened.try_iter().last().expect("something happened");
    assert_eq!(lacks.microphone, Some(Trouble::Missing));
    assert_eq!(lacks.speakers, None);
    // It is taken again once it is plugged in.
    computer.plug("microphone", true);
    tried.uses(&["speakers", "microphone"]);
}

#[test]
fn a_microphone_that_goes_leaves_the_sentence_to_another() {
    let computer = Computer::with(&[("headset", true), ("webcam", true), ("speakers", false)]);
    let tried = Tried::on(&computer, None, None);
    tried.uses(&["headset", "speakers"]);
    computer.unplug("headset");
    tried.uses(&["webcam", "speakers"]);
    assert!(tried.silence() < 1.0, "the sentence goes on");
}

#[test]
fn what_was_chosen_is_taken_back_when_it_returns() {
    let computer = Computer::with(&[("webcam", true), ("speakers", false)]);
    let tried = Tried::on(&computer, Some("headset"), Some("earphones"));
    tried.uses(&["webcam", "speakers"]);
    computer.plug("headset", true);
    tried.uses(&["speakers", "headset"]);
    computer.plug("earphones", false);
    tried.uses(&["headset", "earphones"]);
    computer.unplug("headset");
    tried.uses(&["webcam", "earphones"]);
    // One that can't be opened yet changes nothing.
    computer.plug("headset", true);
    computer.busy("headset", true);
    let begun = Instant::now();
    tried.until("", |_| begun.elapsed() > EVERY * 6);
    tried.uses(&["webcam", "earphones"]);
    computer.busy("headset", false);
    tried.uses(&["earphones", "headset"]);
}

#[test]
fn the_sound_comes_back_after_the_system_s_own_service_for_it_was_started_again() {
    let computer = Computer::with(&[("microphone", true), ("speakers", false)]);
    let tried = Tried::on(&computer, None, None);
    tried.uses(&["microphone", "speakers"]);
    let opened = || computer.opened.load(Ordering::Relaxed);
    let before = opened();
    // Nothing is there while it starts.
    let all = std::mem::take(&mut *computer.all());
    for mut device in all {
        device.streams.drain(..).for_each(|(.., mut fails)| fails(ErrorKind::HostUnavailable.into()));
    }
    tried.until("", |tried| {
        tried.happened.try_iter().any(|lacks| lacks.speakers == Some(Trouble::Missing))
    });
    computer.plug("microphone", true);
    computer.plug("speakers", false);
    tried.uses(&["microphone", "speakers"]);
    assert_eq!(opened(), before + 2);
}

#[test]
fn a_device_that_stops_without_a_word_is_opened_again() {
    let computer = Computer::with(&[("microphone", true), ("speakers", false)]);
    let tried = Tried::on(&computer, None, None);
    tried.uses(&["microphone", "speakers"]);
    let opened = || computer.opened.load(Ordering::Relaxed);
    let before = opened();
    // As it may once the computer wakes. The other is left as it is.
    tried.silence();
    tried.until("microphone", |_| opened() == before + 1);
    assert!(tried.silence() >= GONE.as_secs_f32(), "the sentence ends");
    tried.until("speakers", |_| opened() == before + 2);
    let after = opened();
    let begun = Instant::now();
    tried.until("", |_| begun.elapsed() > EVERY * 8);
    assert_eq!(opened(), after, "those that work are let be");
}

#[test]
fn what_is_said_goes_on_with_other_speakers() {
    let computer = Computer::with(&[("microphone", true), ("speakers", false), ("screen", false)]);
    let tried = Tried::on(&computer, None, None);
    tried.uses(&["microphone", "speakers"]);
    tried.player.play(&vec![0.3; RATE as usize * 60], RATE);
    tried.until("", |tried| tried.player.level() > 0.5);
    computer.unplug("speakers");
    tried.uses(&["microphone", "screen"]);
    let left = tried.player.left();
    tried.until("", |tried| tried.player.left() < left && tried.player.level() > 0.5);
}
