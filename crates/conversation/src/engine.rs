//! The conversation, run with a real agent, microphone and voice.
//!
//! One thread takes in everything that happens, a thing at a time, and does
//! what [`Talk`] answers. Whatever waits (the network, the models, a
//! program) is on a thread of its own, and tells this one.

use crate::{
    acting, approval,
    consent::Consent,
    french, instructions,
    settings::{Asks, Pace, Settings, Voice},
    subtitles,
    talk::{Act, Status, Talk, View},
};
use agents::{
    AgentKind, Answer, Ask, ConfigOption, Event, Login, Message, Question, Said, Session, Setup,
    System,
    install::{self, Https},
    sign_in,
};
use futures::StreamExt as _;
use screen::{
    doer::{self, Doer, Doing},
    leave::Request,
    machine::{Area, Machine, Point},
    marks::Mark,
    picture::Sharpness,
    quiet::Quiet,
    script::{Part, Splitter},
};
use speech::{
    audio::{Audio, Chosen, Happened, Trouble},
    hearing::{self, Clean, Heard, Listen},
    models::{Model, Models},
    turns::Patience,
    voices::{Failure, Floor, Say, Spoken, elevenlabs, local, natural},
};
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    time::{Duration, Instant},
};

/// What the window asks for.
pub enum Command {
    /// A message, typed.
    Tell(String),
    Stop,
    Answer(Answer),
    Mute(bool),
    Settings(Box<Settings>),
    /// The key of ElevenLabs. Empty when there is none.
    Key(String),
    InstallAgent,
    DownloadModels,
    SignIn,
    /// Forgets the conversation, and starts another.
    Anew,
    /// Says a sentence, for the user to hear the voice chosen.
    Try(String),
    /// Plays a recording of a voice, unless an answer is being said.
    Hear { samples: Arc<[f32]>, rate: u32 },
    /// Stops what [`Command::Hear`] and [`Command::Try`] play.
    Hush,
    /// Downloads what the user chose to add, apart from what the application
    /// needs.
    Get(Vec<Model>),
    /// A sound for the microphone, given instead of it.
    Sound(Vec<f32>),
    /// Takes a mark off the screen, or all of them.
    Unmark(Option<u64>),
    /// Whether the rest of what is written can be asked for out loud.
    Offers(bool),
}

/// How far the agent is from being talked to.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Agent {
    #[default]
    Starting,
    /// It isn't on this computer.
    Missing,
    Installing(install::Progress),
    SignedOut,
    SigningIn,
    Ready,
    /// It can't be used, and why.
    Failed(String),
}

/// The agent's own pointer, on the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pointer {
    pub at: Point,
    /// How long it takes to go there.
    pub over: Duration,
    /// What it goes onto, when that is known.
    pub onto: Option<Area>,
    /// How many times it went somewhere, and pressed.
    pub moves: u64,
    pub presses: u64,
}

/// What the user chose to add, while it is downloaded.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Getting {
    pub models: Vec<Model>,
    /// How much of it is there, from 0 to 1.
    pub part: f32,
}

/// What the window reads.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shown {
    pub view: View,
    pub agent: Agent,
    /// What the agent offers to choose: its model, its effort.
    pub options: Vec<ConfigOption>,
    pub missing: Vec<Model>,
    /// Those of them the user asked for: under way, or next.
    pub coming: Vec<Model>,
    /// How much of the models is downloaded, from 0 to 1, while they are.
    pub downloading: Option<f32>,
    /// What the user chose to add, while it comes.
    pub getting: Option<Getting>,
    /// Why it didn't, until something else is asked for.
    pub failed_to_get: Option<String>,
    /// The models that are on this computer.
    pub there: Vec<Model>,
    /// There is a graphics card that can make [`Voice::Natural`].
    pub card: bool,
    /// All that voice needs is there, or can be downloaded: it isn't offered
    /// otherwise.
    pub natural_comes: bool,
    /// Why the microphone or the speakers aren't used.
    pub devices: Option<String>,
    pub muted: bool,
    /// The words being said.
    pub saying: Option<String>,
    /// What is being done on the screen, in a few words.
    pub doing: Option<String>,
    /// Where the agent's pointer is, while it acts.
    pub pointer: Option<Pointer>,
    /// What is drawn over the screen.
    pub marks: Vec<Mark>,
    /// Where there is room on the screen for what is written.
    pub room: Option<Quiet>,
    /// How many times the user said how they want to be answered, and the
    /// last: in writing, or aloud. The settings follow it.
    pub switched: (u64, bool),
}

/// Where the engine keeps what it downloads, and where it left off.
#[derive(Clone, Debug)]
pub struct Places {
    pub models: PathBuf,
    pub agents: PathBuf,
    /// The conversation it begins with, by the id the agent gave it: a new
    /// one when `None`.
    pub resumes: Option<String>,
}

enum Input {
    Command(Command),
    Heard(Heard),
    Spoken(Spoken),
    /// From the agent's program numbered.
    Agent(u64, agents::Heard),
    Installing(install::Progress),
    Installed(Result<(), String>),
    Downloading(f32),
    Downloaded(Result<(), String>),
    Getting(f32),
    Got(Result<(), String>),
    /// There is a graphics card that can speak.
    Card(bool),
    SignedIn(bool),
    Devices(Happened),
    Screen(doer::Happened),
}

/// The conversation, from the window.
pub struct Engine {
    told: Sender<Input>,
    shown: Arc<Mutex<Shown>>,
    audio: Option<Arc<Audio>>,
}

fn lock(shown: &Mutex<Shown>) -> MutexGuard<'_, Shown> {
    shown.lock().unwrap_or_else(|error| error.into_inner())
}

impl Engine {
    /// Starts it: `changed` is called, from its thread, each time there is
    /// something else to show. With no `sound`, neither the microphone nor
    /// the speakers are opened. The agent sees and acts on `machine`.
    pub fn start(
        settings: Settings,
        key: String,
        places: Places,
        sound: bool,
        machine: Option<Arc<dyn Machine>>,
        changed: impl Fn() + Send + 'static,
    ) -> std::io::Result<Self> {
        agents::user_path::start_reading();
        agents::installed_in(places.agents.clone());
        let (told, receiver) = channel();
        let shown = Arc::new(Mutex::new(Shown::default()));
        let listen: Arc<Mutex<Option<Sender<Listen>>>> = Arc::default();
        let audio = if sound {
            let (listen, told) = (listen.clone(), told.clone());
            Some(Arc::new(Audio::open(
                chosen(&settings),
                move |sound| {
                    if let Some(listen) = listen.lock().unwrap_or_else(|e| e.into_inner()).as_ref()
                    {
                        let _ = listen.send(Listen::Sound(sound));
                    }
                },
                move |happened| {
                    let _ = told.send(Input::Devices(happened));
                },
            )?))
        } else {
            None
        };
        let answering = audio
            .as_ref()
            .map(|audio| audio.player.playing())
            .unwrap_or_default();
        let doer = machine.and_then(|machine| {
            let told = told.clone();
            Doer::start(machine, move |happened| {
                let _ = told.send(Input::Screen(happened));
            })
            .map_err(|error| log::warn!("screen: {error}"))
            .ok()
        });
        let (telling, showing, playing) = (told.clone(), shown.clone(), audio.clone());
        // Made on its own thread: the agent's program stays there.
        std::thread::Builder::new()
            .name("conversation".into())
            .spawn(move || {
                let mut running = Running {
                    told: telling,
                    shown: showing,
                    changed: Box::new(changed),
                    audio: playing,
                    models: Models::new(&places.models),
                    places,
                    talk: Talk::default(),
                    settings,
                    key,
                    floor: Floor::default(),
                    listen,
                    answering,
                    local: None,
                    natural: None,
                    elevenlabs: None,
                    to_get: Vec::new(),
                    failing: None,
                    voiced: (0, Voice::Computer),
                    given: (0, 0.),
                    session: None,
                    runs: 0,
                    logins: Vec::new(),
                    done: None,
                    silent: None,
                    trial: TRIALS,
                    trying: false,
                    doer,
                    splitter: Splitter::default(),
                    steps: 0,
                    finishing: false,
                    finished: None,
                    asked: None,
                    looks: 0,
                    told_writes: false,
                    first_writes: false,
                    watching: false,
                    consent: Consent::default(),
                    question: None,
                    waiting: VecDeque::new(),
                    next: Shown::default(),
                };
                running.run(&receiver);
            })?;
        Ok(Self { told, shown, audio })
    }

    pub fn tell(&self, command: Command) {
        let _ = self.told.send(Input::Command(command));
    }

    /// What there is to show.
    pub fn shown(&self) -> Shown {
        lock(&self.shown).clone()
    }

    /// How loud the microphone and the voice are now, from 0 to 1.
    pub fn levels(&self) -> (f32, f32) {
        self.audio
            .as_ref()
            .map_or((0.0, 0.0), |audio| (audio.level(), audio.player.level()))
    }
}

fn chosen(settings: &Settings) -> Chosen {
    Chosen {
        microphone: settings.microphone.clone(),
        speakers: settings.speakers.clone(),
    }
}

/// What is wrong with a device, for the user.
fn troubled(why: &Trouble, microphone: bool, language: speech::Language) -> String {
    let what = if microphone {
        language.pick("The microphone", "Le micro")
    } else {
        language.pick("The sound output", "La sortie audio")
    };
    match why {
        Trouble::Missing if microphone => language
            .pick("No microphone was found.", "Aucun micro n'a été trouvé.")
            .to_string(),
        Trouble::Missing => language
            .pick("No speakers were found.", "Aucun haut-parleur n'a été trouvé.")
            .to_string(),
        Trouble::Forbidden => {
            let whose = if cfg!(target_os = "macos") {
                language.pick(
                    "System Settings, Privacy & Security, Microphone",
                    "Réglages Système, Confidentialité et sécurité, Micro",
                )
            } else {
                language.pick(
                    "Settings, Privacy & security, Microphone",
                    "Paramètres, Confidentialité et sécurité, Microphone",
                )
            };
            language.pick(
                format!("{what} isn't allowed. Allow it in {whose}."),
                format!("{what} n'est pas autorisé. Autorisez-le dans {whose}."),
            )
        }
        Trouble::Busy => language.pick(
            format!("{what} is used by another application."),
            format!("{what} est utilisé par une autre application."),
        ),
        Trouble::Other(why) => {
            log::warn!("audio: {what}: {why}");
            language.pick(
                format!("{what} can't be used: {why}"),
                format!("{what} est inutilisable : {why}"),
            )
        }
    }
}

/// How long ElevenLabs is let be when it couldn't be reached.
const TRIED_AGAIN: Duration = Duration::from_secs(60);

/// How long the voice is silent for before what the agent does is shown in
/// place of its last words: longer than between two pieces of an answer.
const SILENT: Duration = Duration::from_millis(700);

/// The turns of the sentences tried are far above the conversation's: the
/// two are never taken for one another.
const TRIALS: u64 = 1 << 40;

struct Running {
    told: Sender<Input>,
    shown: Arc<Mutex<Shown>>,
    changed: Box<dyn Fn() + Send>,
    audio: Option<Arc<Audio>>,
    models: Models,
    places: Places,
    talk: Talk,
    settings: Settings,
    key: String,
    floor: Floor,
    listen: Arc<Mutex<Option<Sender<Listen>>>>,
    answering: Arc<AtomicBool>,
    local: Option<Sender<Say>>,
    natural: Option<natural::Natural>,
    elevenlabs: Option<Sender<Say>>,
    /// What the user chose to add, that waits for what comes before.
    to_get: Vec<Model>,
    /// The voice chosen failed: this computer speaks until then, or until
    /// something is changed.
    failing: Option<Option<Instant>>,
    /// Who says the turn: one voice from its start to its end.
    voiced: (u64, Voice),
    /// How many seconds of sound a turn was given.
    given: (u64, f32),
    session: Option<Session>,
    /// The number of the agent's program.
    runs: u64,
    logins: Vec<Login>,
    /// The turn whose every sound was given.
    done: Option<u64>,
    /// Since when the voice waits for the rest of an answer.
    silent: Option<Instant>,
    trial: u64,
    /// A sentence is being tried.
    trying: bool,
    /// Does what the agent writes on the screen.
    doer: Option<Doer>,
    splitter: Splitter,
    /// The steps of the message being written.
    steps: usize,
    /// The message is whole, its steps are not all done.
    finishing: bool,
    /// What came of them, that waits for the user to be done speaking.
    finished: Option<Box<doer::Outcome>>,
    /// What the user said, until the screen it goes with is seen.
    asked: Option<String>,
    /// The looks that haven't been answered: the last one is waited for.
    looks: usize,
    /// The agent was last told that its answers are written, and first.
    told_writes: bool,
    first_writes: bool,
    /// The user's hands are watched, for the agent to give way to them.
    watching: bool,
    /// What the user agreed to, for their task.
    consent: Consent,
    /// The agent's question that they are asked, and those that come after.
    question: Option<(Question, Ask)>,
    waiting: VecDeque<(Question, Ask)>,
    next: Shown,
}

impl Running {
    fn run(&mut self, receiver: &Receiver<Input>) {
        self.settle();
        if self.settings.starts_muted {
            self.next.muted = true;
            self.talk.muted(true);
        }
        self.next.missing = self.missing();
        self.see_there();
        self.look_for_card();
        // First, for it to be there first: it takes the longest.
        self.start_agent();
        self.start_hearing();
        self.start_voices();
        self.show();
        loop {
            // Looked at often only while something plays, for its end.
            let plays = self.done.is_some()
                || self.answering.load(Ordering::Relaxed)
                || self.talk.sounds();
            let wait = if plays {
                Duration::from_millis(40)
            } else {
                self.talk.due().map_or(Duration::from_secs(3600), |due| {
                    due.saturating_duration_since(Instant::now())
                })
            };
            match receiver.recv_timeout(wait) {
                Ok(input) => {
                    self.take(input);
                    while let Ok(input) = receiver.try_recv() {
                        self.take(input);
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            let acts = self.talk.late(Instant::now());
            self.act(acts);
            self.notice_quiet();
            self.notice_rest();
            self.tidy();
            self.show();
        }
    }

    /// How many seconds of sound are still to be heard.
    fn left(&self) -> f32 {
        self.audio
            .as_ref()
            .map_or(0., |audio| audio.player.left().as_secs_f32())
    }

    /// Tells how far the voice is, for what it doesn't say to be written.
    fn tell_reached(&mut self) {
        let piece =
            subtitles::piece(self.talk.said(), self.given.1, self.left(), self.done.is_some());
        self.talk.reaches(piece);
    }

    /// What the window reads is what is known now.
    fn show(&mut self) {
        self.next.view = self.talk.view();
        self.next.saying = (self.next.view.status == Status::Speaking)
            .then(|| {
                subtitles::at(self.talk.said(), self.given.1, self.left(), self.done.is_some())
            })
            .flatten();
        let mut shown = lock(&self.shown);
        if *shown != self.next {
            *shown = self.next.clone();
            drop(shown);
            (self.changed)();
        }
    }

    fn notice_quiet(&mut self) {
        let playing = self
            .audio
            .as_ref()
            .is_some_and(|audio| !audio.player.left().is_zero());
        if self.done.is_some() && !playing {
            self.done = None;
            self.talk.quiet();
        }
        if playing || !self.talk.sounds() {
            self.silent = None;
        } else if self.silent.get_or_insert_with(Instant::now).elapsed() >= SILENT {
            self.silent = None;
            self.talk.waits();
        }
    }

    /// Whether the agent sees the screen and acts on it.
    fn acting(&self) -> bool {
        self.settings.acts && self.doer.is_some()
    }

    /// Once there is nothing more to do, the screen is let be.
    fn notice_rest(&mut self) {
        if self.watching && !self.talk.works() {
            self.watching = false;
            self.next.pointer = None;
            self.next.doing = None;
            if let Some(doer) = &self.doer {
                doer.rest();
            }
        }
    }

    /// What the user asks for with `said`, for the doer not to ask them the
    /// same again. Nothing when they want to be asked each time.
    fn request(&self, said: &str) -> Request {
        if self.settings.asks == Asks::Always {
            return Request::default();
        }
        let follows = self.talk.follows();
        Request {
            said: said.into(),
            goes_on: follows.cut || follows.question.is_some(),
            agreed: follows
                .question
                .clone()
                .filter(|_| approval::verdict(said) == Some(approval::Verdict::Allow)),
        }
    }

    /// Whether `ask` needs nothing of the user.
    fn allows(&self, ask: &Ask) -> bool {
        match self.settings.asks {
            Asks::Always => false,
            Asks::Risky => self.consent.covers(ask),
            Asks::Never => true,
        }
    }

    /// Asks the user, one thing at a time: the others wait for their turn.
    fn asks(&mut self, question: Question, ask: Ask, now: Instant) -> Vec<Act> {
        if self.talk.asks() {
            self.waiting.push_back((question, ask));
            return Vec::new();
        }
        self.question = Some((question.clone(), ask.clone()));
        self.talk.agent(Event::Asked(question, ask), now)
    }

    /// The user answered `question`.
    fn answered(&mut self, question: &Question, answer: Answer) {
        let asked = self.question.take_if(|(asked, _)| asked.id == question.id);
        if let Some((question, ask)) = asked
            && answer != Answer::Deny
            && !acting::is_own(&question)
        {
            self.consent.agrees(&ask);
        }
    }

    /// Asks what waits, once nothing else is asked. What the last yes covers
    /// has it too.
    fn asks_next(&mut self, now: Instant) {
        while !self.talk.asks()
            && let Some((question, ask)) = self.waiting.pop_front()
        {
            let acts = if !acting::is_own(&question) && self.allows(&ask) {
                vec![Act::Answer(question, Answer::Allow)]
            } else {
                self.asks(question, ask, now)
            };
            self.act(acts);
        }
    }

    /// The user asks for something else, or for more of the same.
    fn begins(&mut self, said: &str) {
        let follows = self.talk.follows();
        let goes_on = follows.cut || follows.question.is_some();
        self.consent.begins(said, goes_on);
    }

    /// Drops what is being done on the screen.
    fn stop_acting(&mut self) {
        self.asked = None;
        self.finishing = false;
        self.finished = None;
        self.steps = 0;
        self.splitter = Splitter::default();
        self.next.doing = None;
        if let Some(doer) = &self.doer {
            doer.stop();
        }
    }

    fn tell_doer(&self) {
        if let Some(doer) = &self.doer {
            doer.manners(doer::Manners {
                pace: match self.settings.pace {
                    Pace::Calm => doer::Pace::Calm,
                    Pace::Usual => doer::Pace::Usual,
                    Pace::Fast => doer::Pace::Fast,
                },
                asks: self.settings.asks != Asks::Never,
                sharpness: match self.settings.agent() {
                    AgentKind::ClaudeCode => Sharpness::FINE,
                    _ => Sharpness::USUAL,
                },
                pictures: self.session.as_ref().is_some_and(Session::sees),
            });
        }
    }

    /// The language the user is told things in.
    fn words(&self) -> speech::Language {
        self.settings.manner.language
    }

    /// The settings the rules follow.
    fn settle(&mut self) {
        self.talk.reads = !self.settings.writes;
        self.talk.approves_aloud = self.settings.approves_aloud;
        self.talk.language = self.settings.manner.language;
    }

    fn hear(&self, listen: Listen) {
        if let Some(hearing) = self
            .listen
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .as_ref()
        {
            let _ = hearing.send(listen);
        }
    }

    fn hears(&self) -> bool {
        self.listen
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .is_some()
    }

    /// What is to be downloaded for the settings as they are.
    fn missing(&self) -> Vec<Model> {
        let french = self.settings.manner.from_france().is_some();
        let mut missing = self.models.missing(&Model::needed(french));
        if self.settings.writes {
            // Nothing is said: no voice is needed.
            missing.retain(|model| !matches!(model, Model::Voice | Model::French));
        }
        missing
    }

    fn start_hearing(&mut self) {
        if self.hears()
            || self.next.missing.contains(&Model::Recogniser)
            || self.next.missing.contains(&Model::Activity)
        {
            return;
        }
        let told = self.told.clone();
        match hearing::start(self.models.clone(), self.answering.clone(), move |heard| {
            let _ = told.send(Input::Heard(heard));
        }) {
            Ok(hearing) => {
                *self
                    .listen
                    .lock()
                    .unwrap_or_else(|error| error.into_inner()) = Some(hearing);
                self.tell_hearing();
            }
            Err(error) => self.talk.notice(format!(
                "{} {error}",
                self.words().pick("Nothing can be heard.", "Rien ne peut être entendu.")
            )),
        }
    }

    fn tell_hearing(&self) {
        let usual = Patience::default();
        self.hear(Listen::Patience(Patience {
            silence: Duration::from_millis(self.settings.patience.clamp(200, 3000)),
            interrupt: if self.settings.interruptible {
                usual.interrupt
            } else {
                Duration::MAX
            },
            ..usual
        }));
        // A short phrase says too little of the language it is in.
        self.hear(Listen::Language(self.settings.manner.language));
        self.hear(Listen::Muted(self.next.muted));
    }

    fn start_voices(&mut self) {
        let told = self.told.clone();
        let spoken = move |spoken| {
            let _ = told.send(Input::Spoken(spoken));
        };
        if self.local.is_none()
            && local::speaks(&self.models, self.settings.manner.language)
        {
            self.local = local::start(self.models.clone(), self.floor.clone(), spoken.clone())
                .map_err(|error| log::warn!("voice: {error}"))
                .ok();
        }
        let who = self.settings.who();
        // It holds much of the card's memory: not while nothing is said.
        let holds = who == Voice::Natural && !self.settings.writes;
        self.natural = match self.natural.take() {
            // It takes a moment to load.
            Some(natural) if holds => Some(natural),
            _ if holds && natural::speaks(&self.models) => {
                natural::start(self.models.clone(), self.floor.clone(), spoken.clone())
                    .map_err(|error| log::warn!("voice: {error}"))
                    .ok()
            }
            _ => None,
        };
        self.elevenlabs = match who {
            Voice::ElevenLabs => elevenlabs::start(
                elevenlabs::Place::default(),
                self.key.clone(),
                self.floor.clone(),
                spoken,
            )
            .map_err(|error| log::warn!("voice: {error}"))
            .ok(),
            Voice::Computer | Voice::Natural => None,
        };
        self.failing = None;
        self.voiced = (0, Voice::Computer);
        self.talk.voice_changed();
        self.tell_manner();
    }

    fn tell_manner(&self) {
        let natural = self.natural.as_ref().map(|natural| &natural.say);
        for voice in [self.local.as_ref(), natural, self.elevenlabs.as_ref()].into_iter().flatten() {
            let _ = voice.send(Say::Manner(self.settings.manner.clone()));
        }
    }

    /// Who speaks next.
    fn speaks(&self) -> Voice {
        let failing = self
            .failing
            .is_some_and(|until| until.is_none_or(|until| Instant::now() < until));
        let who = self.settings.who();
        // Until it is loaded, another speaks.
        let loading = who == Voice::Natural
            && self.natural.as_ref().is_some_and(natural::Natural::is_loading);
        if self.voice(who).is_some() && !failing && !loading {
            who
        } else {
            Voice::Computer
        }
    }

    fn voice(&self, voice: Voice) -> Option<&Sender<Say>> {
        match voice {
            Voice::Natural => self.natural.as_ref().map(|natural| &natural.say),
            Voice::ElevenLabs => self.elevenlabs.as_ref(),
            Voice::Computer => self.local.as_ref(),
        }
    }

    fn say(&mut self, say: Say) {
        let turn = match &say {
            Say::Piece { turn, .. } | Say::End { turn } => Some(*turn),
            _ => None,
        };
        if let Some(turn) = turn
            && turn != self.voiced.0
        {
            // The voice chosen is the one tried.
            let voice = if turn >= TRIALS {
                self.settings.who()
            } else {
                self.speaks()
            };
            self.voiced = (turn, voice);
        }
        let voice = self.voice(self.voiced.1);
        let sent = voice.is_some_and(|voice| voice.send(say).is_ok());
        if !sent && turn.is_some() {
            // Nothing speaks: the answer is only written.
            self.done = turn;
        }
    }

    fn start_agent(&mut self) {
        self.launch_agent();
        self.end_compaction();
    }

    /// The agent's program is another, or none: the one before won't say
    /// that it is done compacting.
    fn end_compaction(&mut self) {
        let acts = self.talk.agent(Event::Compacting(false), Instant::now());
        self.act(acts);
    }

    fn launch_agent(&mut self) {
        let kind = self.settings.agent();
        self.session = None;
        self.next.options.clear();
        self.runs += 1;
        let Some(program) = kind.find() else {
            self.next.agent = Agent::Missing;
            return;
        };
        self.next.agent = Agent::Starting;
        // The model first: the other options are the model's.
        let mut options: Vec<(String, String)> = self
            .settings
            .chosen()
            .map(|(id, value)| (id.to_string(), value.to_string()))
            .collect();
        options.sort_by_key(|(id, _)| id != "model");
        let setup = Setup {
            folder: self
                .settings
                .folder
                .clone()
                .filter(|folder| folder.is_dir())
                .or_else(agents::process::home)
                .unwrap_or_default(),
            instructions: instructions::for_agent(&self.settings, self.acting()),
            servers: Vec::new(),
            options,
            resumes: self.places.resumes.take(),
        };
        self.first_writes = self.settings.writes;
        self.forgets();
        match Session::start(&System, kind, &program, &setup) {
            Ok((session, mut hearing)) => {
                self.session = Some(session);
                let (run, told) = (self.runs, self.told.clone());
                let started = std::thread::Builder::new()
                    .name("agent".into())
                    .spawn(move || {
                        futures::executor::block_on(async {
                            while let Some(heard) = hearing.next().await {
                                if told.send(Input::Agent(run, heard)).is_err() {
                                    break;
                                }
                            }
                        });
                    });
                if let Err(error) = started {
                    self.next.agent = Agent::Failed(error.to_string());
                }
            }
            Err(why) => self.next.agent = Agent::Failed(self.told_in(&why)),
        }
    }

    fn take(&mut self, input: Input) {
        let now = Instant::now();
        let acts = match input {
            Input::Command(command) => self.command(command, now),
            Input::Heard(heard) => {
                // The user is let speak before anything else is done.
                let hold = match heard {
                    Heard::Started => Some(true),
                    Heard::Said { .. } => Some(false),
                    _ => None,
                };
                self.tell_reached();
                let acts = self.talk.heard(heard, now);
                if let (Some(hold), Some(doer)) = (hold, &self.doer) {
                    if hold {
                        doer.hold(true);
                    } else {
                        // What they said may stop it: done first.
                        self.act(acts);
                        if let Some(doer) = &self.doer {
                            doer.hold(false);
                        }
                        if let Some(outcome) = self.finished.take() {
                            let acts = self.screen(doer::Happened::Finished(outcome), now);
                            self.act(acts);
                        }
                        return;
                    }
                }
                acts
            }
            Input::Screen(happened) => self.screen(happened, now),
            Input::Spoken(spoken) => self.spoken(spoken, now),
            Input::Agent(run, _) if run != self.runs => Vec::new(),
            Input::Agent(_, agents::Heard::Line(line)) => self.agent_said(&line, now),
            Input::Agent(_, agents::Heard::Ended(errors)) => {
                let name = self.settings.agent().name();
                if !errors.is_empty() {
                    log::warn!("agent: {name} ended: {errors}");
                }
                self.session = None;
                let mut acts = match self.next.agent {
                    Agent::SignedOut | Agent::SigningIn => Vec::new(),
                    // It said why, and what it was told is still unanswered.
                    Agent::Failed(_) => self.over(now),
                    _ => {
                        let why = self.told_in(&format!("{name} stopped."));
                        self.next.agent = Agent::Failed(why.clone());
                        self.talk.agent_gone(why)
                    }
                };
                acts.extend(self.talk.agent(Event::Compacting(false), now));
                acts
            }
            Input::Installing(progress) => {
                self.next.agent = Agent::Installing(progress);
                Vec::new()
            }
            Input::Installed(installed) => {
                match installed {
                    Ok(()) => self.start_agent(),
                    Err(why) => self.next.agent = Agent::Failed(self.told_in(&why)),
                }
                Vec::new()
            }
            Input::Downloading(part) => {
                self.next.downloading = Some(part);
                Vec::new()
            }
            Input::Downloaded(downloaded) => {
                self.next.downloading = None;
                self.next.missing = self.missing();
                self.see_there();
                let coming = std::mem::take(&mut self.next.coming);
                match downloaded {
                    // What was asked for since comes next.
                    Ok(()) => self.fetch(coming),
                    Err(why) => {
                        let why = self.told_in(&why);
                        self.talk.notice(why);
                    }
                }
                self.get();
                self.start_hearing();
                if self.local.is_none() {
                    self.start_voices();
                } else {
                    // The voice that came is loaded.
                    self.tell_manner();
                }
                Vec::new()
            }
            Input::Getting(part) => {
                if let Some(getting) = &mut self.next.getting {
                    getting.part = part;
                }
                Vec::new()
            }
            Input::Got(got) => {
                self.next.getting = None;
                self.next.missing = self.missing();
                self.see_there();
                self.next.failed_to_get = got.err().map(|why| self.told_in(&why));
                self.get();
                // What came may be what the voice chosen waits for.
                if self.local.is_none() || self.voice(self.settings.who()).is_none() {
                    self.start_voices();
                } else {
                    self.tell_manner();
                }
                Vec::new()
            }
            Input::Card(card) => {
                self.next.card = card;
                Vec::new()
            }
            Input::SignedIn(signed_in) => {
                if signed_in {
                    self.start_agent();
                } else {
                    self.next.agent = Agent::SignedOut;
                }
                Vec::new()
            }
            Input::Devices(happened) => {
                let microphone = happened
                    .microphone
                    .map(|why| troubled(&why, true, self.words()));
                let speakers = happened
                    .speakers
                    .map(|why| troubled(&why, false, self.words()));
                let both: Vec<String> = microphone.into_iter().chain(speakers).collect();
                self.next.devices = (!both.is_empty()).then(|| both.join(" "));
                Vec::new()
            }
        };
        self.act(acts);
    }

    fn agent_said(&mut self, line: &str, now: Instant) -> Vec<Act> {
        let Some(session) = &mut self.session else {
            return Vec::new();
        };
        let kind = session.kind();
        let mut acts = Vec::new();
        let language = self.settings.manner.language;
        for mut event in session.heard(line) {
            match &mut event {
                // Of what it was given before, it keeps a summary.
                Event::Compacting(false) => self.forgets(),
                Event::Ready => {
                    self.next.agent = Agent::Ready;
                    self.tell_doer();
                }
                Event::Options(options) => self.next.options.clone_from(options),
                Event::Logins(logins) => self.logins.clone_from(logins),
                Event::Said(agents::Said::Ended {
                    failed: true, text, ..
                }) => {
                    if *text == kind.signed_out() {
                        self.next.agent = Agent::SignedOut;
                    }
                    *text = french::told_in(language, text);
                    // Before it was ever ready, it can't be talked to.
                    if self.next.agent == Agent::Starting {
                        self.next.agent = Agent::Failed(text.clone());
                    }
                }
                Event::Asked(question, ask) if self.talk.listens() => {
                    if self.allows(ask) {
                        acts.push(Act::Answer(question.clone(), Answer::Allow));
                        continue;
                    }
                    acts.extend(self.asks(question.clone(), ask.clone(), now));
                    continue;
                }
                _ => {}
            }
            if self.acting() && self.talk.listens() {
                acts.extend(self.written(event, now));
            } else {
                acts.extend(self.talk.agent(event, now));
            }
        }
        acts
    }

    /// Takes in what the agent said, the steps among its words done.
    fn written(&mut self, event: Event, now: Instant) -> Vec<Act> {
        let mut acts = Vec::new();
        let parts = match &event {
            Event::Said(Said::Text { text, .. }) => self.splitter.push(text),
            Event::Said(Said::ToolCalled { .. } | Said::Ended { .. })
            | Event::Compacting(true) => self.splitter.finish(),
            _ => Vec::new(),
        };
        for part in parts {
            match part {
                Part::Words(text) => {
                    let said = Said::Text {
                        message: String::new(),
                        text,
                    };
                    acts.extend(self.talk.agent(Event::Said(said), now));
                }
                Part::Do(step) => {
                    log::debug!("screen: {}", step.told());
                    // What was written before it is said while it is done.
                    acts.extend(self.talk.goes_on());
                    self.steps += 1;
                    self.talk.at_steps(true);
                    if let Some(doer) = &self.doer {
                        doer.step(step);
                    }
                }
            }
        }
        match event {
            Event::Said(Said::Text { .. }) => {}
            Event::Said(Said::Ended { failed: false, .. }) if self.steps > 0 => {
                // The turn goes on until its steps are done.
                self.steps = 0;
                self.finishing = true;
                acts.extend(self.talk.wrote());
                if let Some(doer) = &self.doer {
                    doer.finish();
                }
            }
            event => {
                if matches!(event, Event::Said(Said::Ended { .. })) {
                    self.stop_acting();
                }
                acts.extend(self.talk.agent(event, now));
            }
        }
        acts
    }

    /// Takes in what happened on the screen.
    fn screen(&mut self, happened: doer::Happened, now: Instant) -> Vec<Act> {
        use doer::Happened as Of;
        let language = self.words();
        match happened {
            Of::Seen(seen) => {
                self.looks = self.looks.saturating_sub(1);
                if self.looks > 0 {
                    return Vec::new();
                }
                if let Ok(view) = seen.as_ref() {
                    self.next.room = view.quiet;
                }
                match self.asked.take() {
                    Some(asked) => {
                        let before = acting::before(self.talk.follows());
                        self.gives(seen.as_ref().as_ref().ok());
                        self.send(acting::message(&asked, *seen, before))
                    }
                    None => Vec::new(),
                }
            }
            Of::Doing(doing) => {
                self.next.doing = acting::caption(&doing, language);
                self.talk.acts(doing != Doing::Looking);
                Vec::new()
            }
            Of::Pointer(at, over, onto) => {
                let (moves, presses) = self
                    .next
                    .pointer
                    .map_or((0, 0), |pointer| (pointer.moves, pointer.presses));
                self.next.pointer = Some(Pointer {
                    at,
                    over,
                    onto,
                    moves: moves + 1,
                    presses,
                });
                Vec::new()
            }
            Of::Pressed => {
                if let Some(pointer) = &mut self.next.pointer {
                    pointer.presses += 1;
                }
                Vec::new()
            }
            Of::Marks(marks) => {
                self.next.marks = marks;
                Vec::new()
            }
            Of::Yielding(yielding) => {
                self.talk.yields(yielding);
                Vec::new()
            }
            Of::Asks(question) => {
                let (question, ask) = acting::asked(question, language);
                self.asks(question, ask, now)
            }
            // Of steps that were stopped since.
            Of::Finished(_) if !self.finishing => Vec::new(),
            // What they are saying may change what comes next.
            Of::Finished(outcome) if self.talk.hears() => {
                self.finished = Some(outcome);
                Vec::new()
            }
            Of::Finished(outcome) => {
                self.finishing = false;
                self.talk.at_steps(false);
                if let Some(doer) = &self.doer {
                    doer.takes_up();
                }
                self.next.doing = None;
                self.talk.acts(false);
                if let Some((told, view)) = outcome.next {
                    self.next.room = view.quiet;
                    // What the user said meanwhile comes with it.
                    let said = self.talk.joins(now);
                    if let Some(said) = &said {
                        self.begins(said);
                        if let Some(doer) = &self.doer {
                            doer.join(self.request(said));
                        }
                    }
                    self.gives(Some(&view));
                    return self.send(acting::outcome(told, view, said.as_deref()));
                }
                if outcome.lost {
                    self.talk.notice(language.pick(
                        "It was getting nowhere, and stopped.",
                        "Il n'avançait plus, et s'est arrêté.",
                    ));
                }
                self.over(now)
            }
            Of::Stopped => self.talk.stop(),
        }
    }

    /// The agent is given what is seen of the screen.
    fn gives(&self, view: Option<&screen::view::View>) {
        if let (Some(doer), Some(view), Some(_)) = (&self.doer, view, &self.session) {
            doer.given(view);
        }
    }

    /// The agent remembers none of the screens it was given, and of how it
    /// is to answer, only what it was told first.
    fn forgets(&mut self) {
        self.told_writes = self.first_writes;
        if let Some(doer) = &self.doer {
            doer.forgotten();
        }
    }

    /// Has the conversation made shorter ahead of time, while nothing is
    /// asked: the user never waits for it.
    fn tidy(&mut self) {
        if self.talk.works() || self.talk.tidies() {
            return;
        }
        let busy = self.talk.hears();
        match self.session.as_mut().map(|session| session.tidy(busy)) {
            Some(Ok(true)) => self.forgets(),
            Some(Err(error)) => log::warn!("agent: couldn't be written to: {error}"),
            Some(Ok(false)) | None => {}
        }
    }

    /// Gives the agent a message.
    fn send(&mut self, mut message: Message) -> Vec<Act> {
        self.splitter = Splitter::default();
        self.steps = 0;
        if self.told_writes != self.settings.writes && self.session.is_some() {
            // Its instructions are given once, as its session starts.
            self.told_writes = self.settings.writes;
            let changed = instructions::changed(&self.settings, self.acting());
            // With the screen, the user's words are told from the rest.
            let says = if self.acting() { "" } else { "The user says: " };
            message.text = format!("{changed}\n\n{says}{}", message.text);
        }
        match &mut self.session {
            Some(session) => {
                if let Err(error) = session.send(message) {
                    log::warn!("agent: couldn't be written to: {error}");
                }
                Vec::new()
            }
            None => {
                let why = match &self.next.agent {
                    Agent::Failed(why) => why.clone(),
                    Agent::SignedOut | Agent::SigningIn => {
                        self.told_in(&self.settings.agent().signed_out())
                    }
                    _ => {
                        let name = self.settings.agent().name();
                        self.told_in(&format!("{name} isn't set up yet."))
                    }
                };
                self.talk.agent_gone(why)
            }
        }
    }

    fn spoken(&mut self, spoken: Spoken, now: Instant) -> Vec<Act> {
        match &spoken {
            Spoken::Sound {
                turn,
                rate,
                samples,
            } => {
                let wanted = if *turn >= TRIALS {
                    self.trying && *turn == self.trial
                } else {
                    self.floor.has(*turn)
                };
                if wanted && !samples.is_empty() {
                    if let Some(audio) = &self.audio {
                        audio.player.play(samples, *rate);
                    }
                    if self.given.0 != *turn {
                        self.given = (*turn, 0.);
                    }
                    self.given.1 += samples.len() as f32 / *rate as f32;
                    self.talk.sound(*turn, now);
                }
                Vec::new()
            }
            Spoken::Done { turn } => {
                if *turn < TRIALS && self.floor.has(*turn) {
                    self.done = Some(*turn);
                }
                Vec::new()
            }
            Spoken::Failed { turn, why } if *turn >= TRIALS => {
                log::warn!("voice: a sentence couldn't be tried: {why:?}");
                self.talk.say_trouble(why, false);
                Vec::new()
            }
            Spoken::Failed { turn, why } => {
                log::warn!("voice: turn {turn} couldn't be said: {why:?}");
                let last = self.voiced == (*turn, Voice::Computer) || self.local.is_none();
                self.talk.voice_failed(*turn, why, last)
            }
        }
    }

    fn told_in(&self, message: &str) -> String {
        french::told_in(self.words(), message)
    }

    /// The agent won't say more of what it was told.
    fn over(&mut self, now: Instant) -> Vec<Act> {
        let ended = agents::Said::Ended {
            failed: false,
            text: String::new(),
            cost_usd: None,
        };
        self.talk.agent(Event::Said(ended), now)
    }

    fn command(&mut self, command: Command, now: Instant) -> Vec<Act> {
        match command {
            Command::Tell(text) => {
                let text = text.trim().to_string();
                if text.is_empty() {
                    Vec::new()
                } else {
                    self.talk.told(text, now)
                }
            }
            Command::Stop => self.talk.stop(),
            Command::Answer(answer) => self.talk.answer(answer),
            Command::Mute(muted) => {
                self.next.muted = muted;
                self.talk.muted(muted);
                self.hear(Listen::Muted(muted));
                Vec::new()
            }
            Command::Offers(offers) => {
                self.talk.offers(offers);
                Vec::new()
            }
            Command::Settings(settings) => self.change(*settings),
            Command::Key(key) => {
                if key != self.key {
                    self.key = key;
                    self.start_voices();
                }
                Vec::new()
            }
            Command::InstallAgent => {
                self.install();
                Vec::new()
            }
            Command::DownloadModels => {
                self.download();
                Vec::new()
            }
            Command::SignIn => {
                self.sign_in();
                Vec::new()
            }
            Command::Unmark(mark) => {
                if let Some(doer) = &self.doer {
                    match mark {
                        Some(mark) => doer.remove(mark),
                        None => doer.clear(),
                    }
                }
                Vec::new()
            }
            Command::Anew => {
                self.renew();
                self.start_agent();
                Vec::new()
            }
            Command::Try(text) => {
                self.trial += 1;
                let turn = self.trial;
                if self.talk.speaking() {
                    return Vec::new();
                }
                if let Some(audio) = &self.audio {
                    audio.player.stop();
                }
                self.trying = true;
                self.say(Say::Piece { turn, text });
                self.say(Say::End { turn });
                Vec::new()
            }
            Command::Hear { samples, rate } => {
                if self.talk.speaking() {
                    return Vec::new();
                }
                // What a sentence tried still makes is let go of.
                self.trial += 1;
                self.trying = true;
                if let Some(audio) = &self.audio {
                    audio.player.stop();
                    audio.player.play(&samples, rate);
                }
                Vec::new()
            }
            Command::Hush => {
                if std::mem::take(&mut self.trying)
                    && let Some(audio) = &self.audio
                {
                    audio.player.stop();
                }
                Vec::new()
            }
            Command::Get(models) => {
                self.next.failed_to_get = None;
                self.to_get.extend(models);
                self.get();
                Vec::new()
            }
            Command::Sound(sound) => {
                self.hear(Listen::Sound(Clean {
                    voice: sound.clone(),
                    words: sound,
                }));
                Vec::new()
            }
        }
    }

    /// The conversation is another, its turns after those there were.
    fn renew(&mut self) {
        let acts = self.talk.stop();
        self.act(
            acts.into_iter()
                .filter(|act| matches!(act, Act::Hush { .. }))
                .collect(),
        );
        self.stop_acting();
        if let Some(doer) = &self.doer {
            doer.clear();
        }
        self.talk = self.talk.anew();
        self.settle();
    }

    fn change(&mut self, settings: Settings) -> Vec<Act> {
        let before = std::mem::replace(&mut self.settings, settings);
        self.tell_reached();
        let switched = self.talk.writes(self.settings.writes);
        self.act(switched);
        self.settle();
        if chosen(&before) != chosen(&self.settings)
            && let Some(audio) = &self.audio
        {
            audio.choose(chosen(&self.settings));
        }
        self.tell_hearing();
        // Even while something else comes: a voice just chosen is offered now.
        self.next.missing = self.missing();
        let holds = |settings: &Settings| settings.who() == Voice::Natural && !settings.writes;
        if before.who() != self.settings.who()
            || holds(&before) != holds(&self.settings)
            || self.local.is_none()
        {
            self.start_voices();
        } else if before.manner != self.settings.manner {
            self.failing = None;
            self.talk.voice_changed();
            self.tell_manner();
        }
        self.tell_doer();
        let another = before.agent != self.settings.agent
            || before.folder != self.settings.folder
            || before.acts != self.settings.acts;
        let acts = self.acting();
        // Whether it writes or speaks is told with the next message: nobody
        // waits for the agent to start again for it.
        let before_it = Settings {
            writes: self.settings.writes,
            ..before.clone()
        };
        if another
            || instructions::for_agent(&before_it, acts)
                != instructions::for_agent(&self.settings, acts)
        {
            // Told once, at the start of its session.
            if another || self.talk.view().lines.is_empty() {
                self.renew();
                self.start_agent();
            }
        } else if let Some(session) = &mut self.session {
            let was: Vec<(String, String)> = before
                .chosen()
                .map(|(id, value)| (id.to_string(), value.to_string()))
                .collect();
            for (id, value) in self.settings.chosen() {
                if !was.iter().any(|(i, v)| i == id && v == value)
                    && let Err(error) = session.set_option(id, value)
                {
                    log::warn!("agent: {id} couldn't be set: {error}");
                }
            }
        }
        Vec::new()
    }

    /// Tells the agent what the user said while it acts. With steps on the
    /// screen, those left wait for it, and it is told once the one under way
    /// is done.
    fn meanwhile(&mut self, now: Instant) -> Vec<Act> {
        if self.steps > 0 || self.finishing {
            if let Some(doer) = &self.doer {
                doer.set_aside();
            }
            return Vec::new();
        }
        let Some(said) = self.talk.steers(now) else {
            return Vec::new();
        };
        self.begins(&said);
        let steered = self
            .session
            .as_mut()
            .map_or(Ok(false), |session| session.steer(acting::meanwhile(&said), said.clone()));
        match steered {
            Ok(true) => Vec::new(),
            Ok(false) => self.talk.cuts(said, now),
            Err(error) => {
                log::warn!("agent: couldn't be told: {error}");
                self.talk.cuts(said, now)
            }
        }
    }

    fn act(&mut self, acts: Vec<Act>) {
        for act in acts {
            let written = match act {
                Act::Prompt(text) => {
                    self.next.doing = None;
                    self.question = None;
                    self.waiting.clear();
                    self.begins(&text);
                    match &self.doer {
                        Some(doer) if self.acting() && self.session.is_some() => {
                            // Given once the screen is seen.
                            doer.begin(self.request(&text));
                            doer.look();
                            self.looks += 1;
                            self.watching = true;
                            self.asked = Some(text);
                        }
                        _ => {
                            let waited = if self.talk.follows().waited { acting::WAITED } else { "" };
                            let acts = self.send(Message {
                                text: format!("{waited}{text}"),
                                said: text,
                                picture: None,
                            });
                            self.act(acts);
                        }
                    }
                    Ok(())
                }
                Act::Cancel => {
                    self.question = None;
                    self.waiting.clear();
                    self.stop_acting();
                    let stopping = match self.session.as_mut().map(Session::interrupt) {
                        Some(Ok(stopping)) => stopping,
                        Some(Err(error)) => {
                            log::warn!("agent: couldn't be asked to stop: {error}");
                            false
                        }
                        None => false,
                    };
                    if !stopping {
                        // It has nothing to say the end of.
                        let acts = self.over(Instant::now());
                        self.act(acts);
                    }
                    Ok(())
                }
                Act::Hold => {
                    if let Some(doer) = &self.doer {
                        doer.set_aside();
                    }
                    Ok(())
                }
                Act::Meanwhile => {
                    let acts = self.meanwhile(Instant::now());
                    self.act(acts);
                    self.asks_next(Instant::now());
                    Ok(())
                }
                Act::Answer(question, answer) if acting::is_own(&question) => {
                    if let Some(doer) = &self.doer {
                        doer.answer(answer != Answer::Deny);
                    }
                    self.asks_next(Instant::now());
                    Ok(())
                }
                Act::Answer(question, answer) => {
                    let written = self
                        .session
                        .as_mut()
                        .map_or(Ok(()), |session| session.answer(&question, answer));
                    self.answered(&question, answer);
                    self.asks_next(Instant::now());
                    written
                }
                Act::Warm => {
                    if self.talk.reads
                        && let Some(voice) = self.voice(self.speaks())
                    {
                        let _ = voice.send(Say::Soon);
                    }
                    Ok(())
                }
                Act::Say { turn, text } => {
                    log::debug!("answer: a piece of {} characters is whole", text.chars().count());
                    self.done = None;
                    if std::mem::take(&mut self.trying)
                        && let Some(audio) = &self.audio
                    {
                        // The answer comes before a sentence tried.
                        audio.player.stop();
                    }
                    self.say(Say::Piece { turn, text });
                    Ok(())
                }
                Act::SaidAll { turn } => {
                    self.say(Say::End { turn });
                    Ok(())
                }
                Act::Hush { turn } => {
                    self.floor.give(turn);
                    self.done = None;
                    self.trying = false;
                    if let Some(audio) = &self.audio {
                        audio.player.stop();
                    }
                    Ok(())
                }
                Act::Pause => {
                    if let Some(audio) = &self.audio {
                        audio.player.pause();
                    }
                    Ok(())
                }
                Act::Resume => {
                    if let Some(audio) = &self.audio {
                        audio.player.resume();
                    }
                    Ok(())
                }
                Act::Writes(writes) => {
                    self.settings.writes = writes;
                    self.next.switched = (self.next.switched.0 + 1, writes);
                    self.next.missing = self.missing();
                    if !writes && self.local.is_none() || self.settings.who() == Voice::Natural {
                        self.start_voices();
                    }
                    Ok(())
                }
                Act::FallBack(why) => {
                    self.failing = Some(match why {
                        // Until the user does something about it.
                        Failure::Key | Failure::Credits => None,
                        Failure::Unreachable | Failure::Other(_) => {
                            Some(Instant::now() + TRIED_AGAIN)
                        }
                    });
                    Ok(())
                }
            };
            if let Err(error) = written {
                log::warn!("agent: couldn't be written to: {error}");
            }
        }
    }

    fn install(&mut self) {
        if matches!(self.next.agent, Agent::Installing(_)) {
            return;
        }
        // On Windows, a program that runs can't be replaced.
        self.session = None;
        self.runs += 1;
        self.next.agent = Agent::Installing(install::Progress::Installing);
        self.end_compaction();
        let (kind, root, told): (AgentKind, PathBuf, _) = (
            self.settings.agent(),
            self.places.agents.clone(),
            self.told.clone(),
        );
        std::thread::spawn(move || {
            let installed = install::install(kind, &root, &Https, &mut |progress| {
                let _ = told.send(Input::Installing(progress));
            });
            let _ = told.send(Input::Installed(installed.map(|_| ())));
        });
    }

    /// Downloads what is missing, after what is being downloaded already.
    fn download(&mut self) {
        self.next.missing = self.missing();
        let asked = self.next.missing.clone();
        if self.next.downloading.is_some() {
            self.next.coming.extend(
                asked
                    .into_iter()
                    .filter(|model| !self.next.coming.contains(model))
                    .collect::<Vec<_>>(),
            );
        } else {
            self.fetch(asked);
        }
    }

    /// Downloads those of `asked` that are still needed.
    fn fetch(&mut self, mut asked: Vec<Model>) {
        let getting = self.next.getting.clone().unwrap_or_default().models;
        asked.retain(|model| self.next.missing.contains(model) && !getting.contains(model));
        if asked.is_empty() {
            return;
        }
        self.next.downloading = Some(0.0);
        self.next.coming.clone_from(&asked);
        self.bring(asked, Input::Downloading, Input::Downloaded);
    }

    /// Downloads what the user chose to add, one thing after the other.
    fn get(&mut self) {
        if self.next.getting.is_some() || self.next.downloading.is_some() {
            return;
        }
        let mut asked = Vec::new();
        for model in std::mem::take(&mut self.to_get) {
            if model.comes() && !self.models.has(model) && !asked.contains(&model) {
                asked.push(model);
            }
        }
        if asked.is_empty() {
            return;
        }
        self.next.getting = Some(Getting {
            models: asked.clone(),
            part: 0.0,
        });
        self.bring(asked, Input::Getting, Input::Got);
    }

    /// Which models are there, for the user to be told.
    fn see_there(&mut self) {
        self.next.there = Model::ALL.into_iter().filter(|model| self.models.has(*model)).collect();
        self.next.natural_comes =
            Model::NATURAL.iter().all(|model| model.comes() || self.next.there.contains(model));
    }

    fn look_for_card(&self) {
        let told = self.told.clone();
        std::thread::spawn(move || {
            let _ = told.send(Input::Card(natural::has_card()));
        });
    }

    /// Downloads `missing`, from another thread: how far it is, then how it
    /// went.
    fn bring(&self, missing: Vec<Model>, how_far: fn(f32) -> Input, done: fn(Result<(), String>) -> Input) {
        let (models, told) = (self.models.clone(), self.told.clone());
        std::thread::spawn(move || {
            let whole: u64 = missing.iter().map(|model| model.size()).sum();
            let mut before = 0;
            let mut downloaded = Ok(());
            for model in missing {
                let mut shown = 0;
                let fetch = |url: &str, file: &Path| {
                    Https.go_on_into(url, file, model.size() + 1, &mut |done, _| {
                        let done = before + done;
                        // A step that can be seen.
                        if done >= shown + whole / 400 {
                            shown = done;
                            let _ = told.send(how_far(done as f32 / whole as f32));
                        }
                    })
                };
                downloaded = models.download(model, fetch);
                if downloaded.is_err() {
                    break;
                }
                before += model.size();
            }
            if downloaded.is_ok() {
                models.forget_former();
            }
            let _ = told.send(done(downloaded));
        });
    }

    fn sign_in(&mut self) {
        let kind = self.settings.agent();
        let how = kind
            .find()
            .and_then(|program| sign_in::how(kind, &program, &self.logins));
        let signing = match how {
            Some(sign_in::How::Quietly {
                command,
                environment,
                ..
            }) => sign_in::run_quietly(&command, &environment).map(|(quiet, mut heard)| {
                let told = self.told.clone();
                std::thread::spawn(move || {
                    // Kept until it ends, which it does by itself.
                    let _quiet = quiet;
                    futures::executor::block_on(async {
                        while let Some(heard) = heard.next().await {
                            if let sign_in::Heard::Ended { signed_in, said } = heard {
                                if !signed_in {
                                    log::warn!("agent: not signed in: {said}");
                                }
                                let _ = told.send(Input::SignedIn(signed_in));
                            }
                        }
                    });
                });
            }),
            Some(sign_in::How::InTerminal(command)) => sign_in::open_terminal(&command),
            None => {
                let why = self.told_in(&kind.signed_out());
                self.talk.notice(why);
                return;
            }
        };
        match signing {
            Ok(()) => self.next.agent = Agent::SigningIn,
            Err(error) => self.next.agent = Agent::Failed(error.to_string()),
        }
    }
}

/// The voices offered by the account of `key`. Waits on the network.
pub fn elevenlabs_voices(
    key: &str,
) -> Result<Vec<elevenlabs::Offered>, speech::voices::Failure> {
    elevenlabs::voices(&elevenlabs::Place::default(), key)
}
