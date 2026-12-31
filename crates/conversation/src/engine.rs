//! The conversation, run with a real agent, microphone and voice.
//!
//! One thread takes in everything that happens, a thing at a time, and does
//! what [`Talk`] answers. Whatever waits (the network, the models, a
//! program) is on a thread of its own, and tells this one.

use crate::{
    acting, approval,
    beside::{self, Beside},
    consent::Consent,
    french, instructions, kept,
    settings::{Asks, Pace, Settings, Voice},
    subtitles,
    library::{Entry, Finder, Meant},
    notes::By,
    people::May,
    talk::{Act, Status, Talk, View},
    under_way::{News, Notes, Peek, UnderWay},
    voice::Keeps,
};
use agents::{
    AgentKind, Answer, Ask, ConfigOption, Event, Login, Message, Past, Question, Runner, Said,
    Session, Setup, System,
    install::{self, Https},
    sign_in,
};
use futures::StreamExt as _;
use screen::{
    access::Need,
    doer::{self, Doer, Doing},
    leave::Request,
    machine::{Area, Machine, Point},
    marks::Mark,
    picture::Sharpness,
    quiet::Quiet,
    script::{Part, Splitter, Step},
};
use speech::{
    audio::{Audio, Chosen, Happened, Trouble},
    hearing::{self, Clean, Heard, Key, Listen},
    models::{Model, Models},
    turns::Patience,
    voices::{Failure, Floor, Say, Spoken, elevenlabs, local, natural},
    whose::Yours,
};
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    time::{Duration, Instant, SystemTime},
};

pub use voices::{Knows, Other, Reads};

/// What the window asks for.
pub enum Command {
    /// A message, typed.
    Tell(String),
    Stop,
    Answer(Answer),
    Mute(bool),
    /// Answers in writing from now on, or aloud: to be heard by others too,
    /// when they are there.
    Writes(bool),
    Settings(Box<Settings>),
    /// The key of ElevenLabs. Empty when there is none.
    Key(String),
    InstallAgent,
    DownloadModels,
    SignIn,
    /// Starts the agent again, and goes on with the conversation.
    TryAgain,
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
    /// The key is down: what is said counts from now on, if it is held. Or it
    /// was for something else, and nothing was said with it.
    Pressing(bool),
    /// The key is held to talk, or let go of.
    Held(bool),
    /// The key was pressed once: quiet, or listening again.
    Quiet,
    /// Ends one of what is under way, by its number.
    End(u64),
    /// Brings what it is about to the front.
    ShowMe(u64),
    /// Puts back what was before the last thing told in [`Shown::news`], by its
    /// number.
    Undo(u64),
    /// Shows what it sees of its window for as long as the user looks at it.
    Peek(Option<u64>),
    /// Writes down what is said around the user, from now on.
    TakeNotes,
    /// What the user jots down while that goes on.
    Jot(String),
    /// Takes up a conversation of before, by its id.
    GoOn(String),
    /// Gives one the title the user wants.
    Rename(String, String),
    /// In a meeting that is over, by its id, whoever has that name has another:
    /// with none, it was someone else.
    Names(String, By, Option<By>),
    /// Deletes one for good, even the one going on.
    Delete(String),
    /// What it remembers, as the user corrected it.
    Remembers(Vec<String>),
    /// Does the step a lesson is at instead of the user, by its number.
    DoIt(u64),
    /// Learns the user's voice from sentences they read, shown in
    /// [`Shown::knows`], and goes on to the next of them.
    LearnVoice,
    SkipSentence,
    ForgetVoice,
    /// What someone else it knows may do, by their number, and to forget them.
    May(u64, May),
    ForgetSomeone(u64),
    /// What was left alone, as told in [`Shown::news`], was from the user.
    WasMe,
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
    /// The settings changed by saying it, numbered from one, the last ones:
    /// those of the window follow, with [`crate::own::changed`].
    pub set: Vec<(u64, serde_json::Map<String, serde_json::Value>)>,
    /// What goes on beside the conversation, the oldest first.
    pub under_way: Vec<UnderWay>,
    pub peek: Option<Peek>,
    /// Which of them asks what is asked, when it isn't the conversation.
    pub asks_for: Option<u64>,
    /// What it says by itself. Whoever tells it takes it back once it is old.
    pub news: Option<News>,
    /// What was just said and jotted down, while notes are taken.
    pub notes: Option<Notes>,
    /// The last of what was before, the newest first.
    pub earlier: Vec<Entry>,
    /// The conversation going on, which isn't one of them, once something was
    /// said in it.
    pub goes_on: Option<Entry>,
    /// What the user asked it to remember, a line each.
    pub remembers: Arc<[String]>,
    /// The user is in a call: it keeps quiet, and may offer to take notes.
    pub in_call: bool,
    /// The user asked to hear its answers since others are there: it does as
    /// they say until these leave.
    pub aloud: bool,
    /// The key is held: what is said goes as it is let go of.
    pub held: bool,
    /// It hears nothing that is for it until it is called by its name, or its
    /// key is held.
    pub dozes: bool,
    /// The user writes to it, for want of a microphone it may listen to.
    pub by_hand: bool,
    /// The application is to start again, for what the user allowed to count.
    pub starts_again: bool,
    /// The user's voice, as far as it is known.
    pub knows: Knows,
    /// How many times what someone else said was left alone.
    pub left_alone: u64,
    /// How many times the names in notes that are kept were changed: whoever
    /// shows them reads them again.
    pub renamed: u64,
}

impl Shown {
    /// Whether others are there, or notes are taken: what it says is written,
    /// not to be heard by them nor written down. So it is for who writes to it.
    pub fn is_among_others(&self) -> bool {
        self.in_call || self.notes.is_some() || self.by_hand
    }

    /// Whether it writes for that, whatever the settings say: not when the user
    /// asked to hear it all the same.
    pub fn is_written(&self) -> bool {
        self.by_hand || self.is_among_others() && !self.aloud
    }
}

/// Where the engine keeps what it downloads, and where it left off.
#[derive(Clone, Debug, Default)]
pub struct Places {
    /// The folder of the application: what was said before is in it, and what
    /// it remembers.
    pub home: PathBuf,
    pub models: PathBuf,
    pub agents: PathBuf,
    /// The conversation it begins with, by the id the agent gave it: a new
    /// one when `None`.
    pub resumes: Option<String>,
    /// Who keeps the secret that the user's voice is written with: it is
    /// forgotten with the end of the program when `None`.
    pub voice: Option<Arc<dyn Keeps>>,
    /// The languages the computer is set to.
    pub languages: Vec<speech::Language>,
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
    /// To what goes on beside the conversation, by its number.
    Beside(u64, beside::Happened),
    /// The same, to what is waited for.
    Waits(u64, waiting::Happened),
    /// What was before.
    Earlier(Vec<Entry>),
    /// The conversation the user means.
    Found(Box<Finder>, Meant),
    Noting(noting::Happened),
    Voices(voices::Happened),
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
        let mut places = places;
        let waited = allowing::Waiting::take(&places.home, machine.as_deref(), SystemTime::now());
        if let Some(waited) = &waited {
            places.resumes = Some(waited.session.clone());
        }
        agents::user_path::start_reading();
        agents::installed_in(places.agents.clone());
        let (told, receiver) = channel();
        let shown = Arc::new(Mutex::new(Shown::default()));
        let listen: Arc<Mutex<Option<Sender<Listen>>>> = Arc::default();
        let reads: Arc<Mutex<Option<Sender<Clean>>>> = Arc::default();
        let audio = if sound {
            let (listen, reads, told) = (listen.clone(), reads.clone(), told.clone());
            Some(Arc::new(Audio::open(
                Chosen { deaf: !allowing::may_hear(machine.as_deref()), ..chosen(&settings) },
                move |sound| {
                    // What they read aloud isn't for the conversation.
                    if let Some(reads) = reads.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
                        let _ = reads.send(sound);
                        return;
                    }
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
        let doer = machine.clone().and_then(|machine| {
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
                    shown: showing,
                    changed: Box::new(changed),
                    audio: playing,
                    key,
                    listen,
                    reads,
                    answering,
                    doer,
                    machine,
                    waited,
                    ..Running::new(telling, places, settings)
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
        deaf: false,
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

/// How often it is seen whether the user left for long enough. By the clock:
/// the computer may have slept.
const LOOKED_AT: Duration = Duration::from_secs(30);

/// The longest nothing is looked at: that the computer slept is noticed soon
/// after.
const NOTICED: Duration = Duration::from_secs(60);
/// How long a look taken as someone began to speak does for the next time: a
/// room that isn't quiet doesn't have the screen looked at all along.
const BEGAN: Duration = Duration::from_secs(2);
/// The silence after which a yes is over: "yes, but not that one" goes on
/// sooner.
const AT_ONCE: Duration = Duration::from_millis(250);

/// How long a natural voice waits at most before its first word, on a computer
/// that is busy: on a Mac, it was up to 90 ms late in it.
const LEADS: Duration = Duration::from_millis(100);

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
    /// Who has the sound instead while the user reads aloud.
    reads: Arc<Mutex<Option<Sender<Clean>>>>,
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
    /// Runs the agent's program, and finds it.
    runner: Box<dyn Runner>,
    finds: fn(AgentKind) -> Option<PathBuf>,
    session: Option<Session>,
    /// The conversation the agent's program takes up as it starts.
    past: Option<Past>,
    /// It was started again by itself, and hasn't answered since: once is
    /// enough.
    restarted: bool,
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
    machine: Option<Arc<dyn Machine>>,
    /// The work done behind the user's window, and the window it is in as a
    /// computer of its own.
    beside: Beside,
    only: Box<dyn Fn(isize) -> Option<Arc<dyn Machine>>>,
    aside: aside::Aside,
    /// What the user learns to do themselves.
    lesson: Option<lesson::Lesson>,
    /// What the user is to be told later.
    waiting_for: waiting::Waiting,
    /// What they last asked for, in their words.
    request: Request,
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
    /// When it was last looked at as they began to speak.
    began: Option<Instant>,
    /// What the hearing knows the user is asked, whether an answer is taken at
    /// once, and whether only they can give it.
    awaits: Option<(String, bool, bool)>,
    /// How the agent was told to answer.
    told_how: instructions::Told,
    /// The user's hands are watched, for the agent to give way to them.
    watching: bool,
    /// What the user agreed to, for their task.
    consent: Consent,
    /// The agent's question that they are asked, and those that come after.
    question: Option<(Question, Ask)>,
    waiting: VecDeque<(Question, Ask)>,
    /// What of all that is said is for it.
    attending: attending::Attending,
    /// What it does by itself.
    own: own::Own,
    noting: noting::Noting,
    voices: voices::Voices,
    /// Who else talks to it.
    guests: guests::Guests,
    /// Whether the agent is there.
    alive: alive::Alive,
    /// How it stands with the microphone.
    ear: allowing::Ear,
    /// What waited for the application to start again, and whether it is only
    /// now gone on with.
    waited: Option<allowing::Waiting>,
    returns: bool,
    /// The user said no to their windows being used.
    refused_windows: bool,
    next: Shown,
}

impl Running {
    /// With no window, sound nor screen.
    fn new(told: Sender<Input>, mut places: Places, settings: Settings) -> Self {
        let resumes = places.resumes.take();
        let happens = told.clone();
        let beside = Beside::new(Arc::new(move |id, happened| {
            let _ = happens.send(Input::Beside(id, happened));
        }));
        let own = own::Own::new(&places, resumes.as_deref());
        Self {
            noting: noting::Noting::new(own.library.clone()),
            voices: voices::Voices::new(&places, &told),
            guests: guests::Guests::default(),
            own,
            told,
            shown: Arc::default(),
            changed: Box::new(|| ()),
            audio: None,
            models: Models::new(&places.models),
            past: resumes.map(|session| kept::read(&kept::file(&places.agents), session)),
            places,
            talk: Talk::default(),
            settings,
            key: String::new(),
            floor: Floor::default(),
            listen: Arc::default(),
            reads: Arc::default(),
            answering: Arc::default(),
            local: None,
            natural: None,
            elevenlabs: None,
            to_get: Vec::new(),
            failing: None,
            voiced: (0, Voice::Computer),
            given: (0, 0.),
            runner: Box::new(System),
            finds: AgentKind::find,
            session: None,
            restarted: false,
            runs: 0,
            logins: Vec::new(),
            done: None,
            silent: None,
            trial: TRIALS,
            trying: false,
            doer: None,
            machine: None,
            beside,
            only: Box::new(screen::only),
            aside: aside::Aside::default(),
            lesson: None,
            waiting_for: waiting::Waiting::default(),
            request: Request::default(),
            splitter: Splitter::default(),
            steps: 0,
            finishing: false,
            finished: None,
            asked: None,
            looks: 0,
            began: None,
            awaits: None,
            told_how: instructions::Told::default(),
            watching: false,
            consent: Consent::default(),
            question: None,
            waiting: VecDeque::new(),
            attending: attending::Attending::default(),
            alive: alive::Alive::default(),
            ear: allowing::Ear::default(),
            waited: None,
            returns: false,
            refused_windows: false,
            next: Shown::default(),
        }
    }

    fn run(&mut self, receiver: &Receiver<Input>) {
        self.settle();
        if self.settings.starts_muted {
            self.next.muted = true;
            self.talk.muted(true);
        }
        if self.audio.is_some() {
            self.asks_to_hear(Instant::now());
        }
        self.next.missing = self.missing();
        self.see_there();
        self.look_for_card();
        self.looks_back();
        self.watches_calls();
        self.looks_for_left();
        // First, for it to be there first: it takes the longest.
        self.start_agent();
        self.start_hearing();
        self.start_voices();
        self.attends(Instant::now());
        self.takes_up_waits();
        if let Some(waited) = self.waited.take() {
            self.goes_on_with(waited, Instant::now());
        }
        self.show();
        loop {
            // Looked at often only while something plays, for its end.
            let plays = self.done.is_some()
                || self.answering.load(Ordering::Relaxed)
                || self.talk.sounds();
            let longest = if self.session.as_ref().is_some_and(Session::awaits) {
                LOOKED_AT
            } else {
                Duration::from_secs(3600)
            };
            let longest = self.alive_waits().map_or(longest, |waits| waits.min(longest)).min(NOTICED);
            let longest = self.aside_waits().map_or(longest, |waits| waits.min(longest));
            let longest = self.noting.waits().map_or(longest, |waits| waits.min(longest));
            let longest = self.ear_waits().map_or(longest, |waits| waits.min(longest));
            let wait = if plays {
                Duration::from_millis(40)
            } else {
                let now = Instant::now();
                let due = self.talk.due().into_iter().chain(self.own.due()).chain(self.attends_at(now));
                let due = due.chain(self.voices.due()).chain(self.guests.due()).min();
                due.map_or(longest, |due| {
                    due.saturating_duration_since(now).min(longest)
                })
            };
            let since = SystemTime::now();
            let heard = receiver.recv_timeout(wait);
            // By the clock: the other one stops while a Mac sleeps.
            self.notices_sleep(since.elapsed().unwrap_or_default(), wait);
            match heard {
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
            self.goes_on_aside(Instant::now());
            self.goes_on_noting(Instant::now());
            self.notices_ear(Instant::now());
            self.goes_on_with_voices(Instant::now());
            self.goes_on_alive(Instant::now());
            self.tidy();
            self.attends(Instant::now());
            self.rests(Instant::now());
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
        self.gathers();
        self.gathers_notes();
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
        if self.settings.asks == Asks::Always || self.guests.asked() {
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
    fn asks(&mut self, question: Question, mut ask: Ask, now: Instant) -> Vec<Act> {
        if self.talk.asks() {
            self.waiting.push_back((question, ask));
            return Vec::new();
        }
        let guests = self.guests.asked();
        if guests {
            self.names_guest(&mut ask, false);
        }
        // They said so already, and are asked nothing.
        if self.settings.asks != Asks::Always && !guests && self.talk.agreed_before(&question, &ask, now) {
            log::info!("asked: the user said yes just before");
            self.question = Some((question.clone(), ask));
            return vec![Act::Answer(question, Answer::Allow)];
        }
        self.question = Some((question.clone(), ask.clone()));
        self.talk.agent(Event::Asked(question, ask), now)
    }

    /// The user answered `question`.
    fn answered(&mut self, question: &Question, answer: Answer) {
        let asked = self.question.take_if(|(asked, _)| asked.id == question.id);
        if self.guests.asked() {
            if asked.is_some() {
                self.is_answered_for_guest(answer != Answer::Deny);
            }
            return;
        }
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
            let own = acting::is_own(&question) || acting::is_sure(&question);
            let settled = if own { None } else { self.settles(&ask) };
            let acts = if let Some(answer) = settled {
                vec![Act::Answer(question, answer)]
            } else {
                self.asks(question, ask, now)
            };
            self.act(acts);
        }
    }

    /// The user asks for something else, or for more of the same.
    fn begins(&mut self, said: &str, adds: bool) {
        let follows = self.talk.follows();
        let goes_on = follows.cut || follows.question.is_some();
        self.is_for(said, adds || follows.cut);
        // Someone else's words allow nothing, and are no part of the user's.
        let said = crate::guests::users(said);
        self.consent.begins(&said, goes_on && !self.guests.asked());
        self.request = self.request(&said);
        self.asks_from_now_on(&said);
    }

    /// Drops what is being done on the screen.
    fn stop_acting(&mut self) {
        self.asked = None;
        self.finishing = false;
        self.finished = None;
        self.steps = 0;
        self.own.drops();
        self.splitter = Splitter::of(self.acting());
        self.next.doing = None;
        self.returns = false;
        self.waits_no_more();
        self.lesson = None;
        if let Some(doer) = &self.doer {
            doer.stop();
        }
    }

    fn tell_doer(&self) {
        if let Some(doer) = &self.doer {
            doer.manners(self.manners(self.session.as_ref().is_some_and(Session::sees)));
        }
    }

    /// How the agent goes about the screen, given `pictures` or not.
    fn manners(&self, pictures: bool) -> doer::Manners {
        doer::Manners {
            pace: match self.settings.pace {
                Pace::Calm => doer::Pace::Calm,
                Pace::Usual => doer::Pace::Usual,
                Pace::Fast => doer::Pace::Fast,
            },
            asks: self.settings.asks != Asks::Never || self.guests.asked(),
            sharpness: match self.settings.agent() {
                AgentKind::ClaudeCode => Sharpness::FINE,
                _ => Sharpness::USUAL,
            },
            pictures,
        }
    }

    /// The language the user is told things in.
    fn words(&self) -> speech::Language {
        self.settings.manner.language
    }

    /// The settings the rules follow.
    fn settle(&mut self) {
        self.talk.reads = !self.writes();
        self.talk.approves_aloud = self.settings.approves_aloud;
        self.talk.language = self.settings.manner.language;
        screen::private::keep(&self.settings.private);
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
        if self.is_by_hand() {
            // Nor is anything heard.
            missing.clear();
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
        self.hear(Listen::Muted(self.is_deaf()));
        self.hear(Listen::Called(self.called()));
        self.tell_voice();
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
        let stays = holds && self.natural.is_some();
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
        // Until another is known to work, this computer's own is ready.
        if !stays
            && !self.settings.writes
            && let Some(local) = &self.local
        {
            let _ = local.send(Say::Soon);
        }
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

    /// Starts the agent, in the conversation as it is.
    fn start_agent(&mut self) {
        self.keeps_past();
        self.launch_agent();
        self.end_compaction();
    }

    /// The conversation is to be taken up by the agent's next program.
    fn keeps_past(&mut self) {
        let Some(mut past) = self.session.as_ref().and_then(Session::past) else {
            // It has nothing new of it.
            return;
        };
        if self.told_how.changes(&self.settings, self.acting()).is_some() {
            past.behaves_otherwise();
        }
        self.past = Some(past);
    }

    /// The agent's program stopped, or has the conversation no more. Another
    /// takes it up, once: one that stops again is for the user to start.
    fn agent_lost(&mut self, now: Instant) -> Vec<Act> {
        self.keeps_past();
        self.session = None;
        // What it still says is of nothing.
        self.runs += 1;
        self.stop_acting();
        match self.next.agent {
            Agent::SignedOut | Agent::SigningIn => Vec::new(),
            // It said why, and what it was told is still unanswered.
            Agent::Failed(_) => self.over(now),
            Agent::Ready if !self.restarted => {
                self.restarted = true;
                self.launch_agent();
                self.talk.asks_again(now)
            }
            _ => {
                let name = self.settings.agent().name();
                let why = self.told_in(&format!("{name} stopped."));
                self.next.agent = Agent::Failed(why.clone());
                self.talk.agent_gone(why)
            }
        }
    }

    /// The agent's program is another, or none: the one before won't say
    /// that it is done compacting.
    fn end_compaction(&mut self) {
        let acts = self.talk.agent(Event::Compacting(false), Instant::now());
        self.act(acts);
    }

    /// What a session of the agent's starts with, told `instructions`.
    fn setup(&self, instructions: String) -> Setup {
        // The model first: the other options are the model's.
        let mut options: Vec<(String, String)> = self
            .settings
            .chosen()
            .map(|(id, value)| (id.to_string(), value.to_string()))
            .collect();
        options.sort_by_key(|(id, _)| id != "model");
        Setup {
            folder: self
                .settings
                .folder
                .clone()
                .filter(|folder| folder.is_dir())
                .or_else(agents::process::home)
                .unwrap_or_default(),
            instructions,
            options,
            ..Setup::default()
        }
    }

    fn launch_agent(&mut self) {
        let kind = self.settings.agent();
        self.session = None;
        self.alive.forgets_left();
        self.next.options.clear();
        self.runs += 1;
        let Some(program) = (self.finds)(kind) else {
            self.next.agent = Agent::Missing;
            return;
        };
        self.next.agent = Agent::Starting;
        let setup = Setup {
            // Kept until it is taken up: this program may stop before.
            resumes: self.past.clone(),
            before: self.before(),
            gate: self.gate(),
            ..self.setup(instructions::for_agent(&self.settings, self.acting()))
        };
        self.told_how.starts(&self.settings, self.acting());
        self.forgets();
        self.ends_held();
        match Session::start(self.runner.as_ref(), kind, &program, &setup) {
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
        self.takes(input);
        self.tell_asked();
        self.rests(Instant::now());
    }

    /// Has a short answer heard as soon as it is over, while the user is asked
    /// something.
    fn tell_asked(&mut self) {
        // What only the user can say yes to: when it knows someone else, that
        // one's yes is told from theirs.
        let theirs = !self.voices.people().is_empty();
        let awaits = self.talk.awaits().map(|(asked, at_once)| (asked, at_once, theirs));
        if awaits == self.awaits {
            return;
        }
        self.awaits.clone_from(&awaits);
        self.hear(Listen::Asked(awaits.map(|(asked, at_once, theirs)| hearing::Asked {
            answers: Arc::new(move |said| approval::answers(said, &asked).is_some()),
            silence: if at_once { AT_ONCE } else { Duration::MAX },
            theirs,
        })));
    }

    fn takes(&mut self, input: Input) {
        let now = Instant::now();
        let acts = match input {
            Input::Command(command) => self.command(command, now),
            Input::Heard(Heard::Another { text, print, who }) => self.leaves_alone(text, print, who, now),
            Input::Heard(Heard::Voice(print)) => {
                self.learns_from(print);
                Vec::new()
            }
            Input::Heard(heard) => {
                self.attending.heard(&heard, now);
                if let Heard::Said { text, .. } = &heard {
                    self.is_for_it(text);
                    if crate::talk::worded(text) && self.attending.was_called() {
                        let name = &self.settings.name;
                        // One that may be another word is still in it.
                        let is_in_it = crate::name::Name::new(name).is_nearly(text);
                        self.talk.called = (!is_in_it).then(|| name.clone());
                    }
                    self.talk.held = self.next.held || self.attending.lets_go();
                }
                match &heard {
                    Heard::Started => self.voices.by = None,
                    Heard::By(id) => self.voices.by = Some(*id),
                    _ => {}
                }
                // The user is let speak before anything else is done.
                let hold = match heard {
                    Heard::Started => Some(true),
                    Heard::Said { .. } => Some(false),
                    _ => None,
                };
                // From their first word, and in each silence after it.
                let ahead = match &heard {
                    Heard::Started => {
                        log::info!("heard: someone begins to speak");
                        self.began.is_none_or(|began| now - began >= BEGAN)
                    }
                    Heard::Partly(_) => true,
                    Heard::Said { text, deciphered_in } => {
                        let what = if text.trim().is_empty() { "it was no words" } else { "they are done" };
                        log::info!("heard: {what}, deciphered in {deciphered_in:?}");
                        false
                    }
                    _ => false,
                };
                if hold == Some(true) && ahead {
                    self.began = Some(now);
                }
                self.tell_reached();
                let by = if let Heard::By(id) = &heard { Some(*id) } else { None };
                let acts = self.talk.heard(heard, now);
                if let Some(id) = by {
                    self.is_by(id);
                }
                if ahead {
                    self.looks_ahead();
                }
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
            Input::Beside(id, happened) => {
                self.beside_happened(id, happened);
                Vec::new()
            }
            Input::Waits(id, happened) => {
                self.wait_happened(id, happened);
                Vec::new()
            }
            Input::Noting(happened) => {
                self.notes_happened(happened);
                Vec::new()
            }
            Input::Voices(happened) => {
                self.voice_happened(happened);
                Vec::new()
            }
            Input::Spoken(spoken) => self.spoken(spoken, now),
            Input::Agent(run, _) if run != self.runs => Vec::new(),
            Input::Agent(_, agents::Heard::Line(line)) => self.agent_said(&line, now),
            Input::Agent(_, agents::Heard::Ended(errors)) => {
                let name = self.settings.agent().name();
                if !errors.is_empty() {
                    log::warn!("agent: {name} ended: {errors}");
                }
                let mut acts = self.agent_lost(now);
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
                let mut coming = std::mem::take(&mut self.next.coming);
                // It is only tried again if the user has their voice learnt.
                coming.retain(|model| *model != Model::Speaker);
                self.has_downloaded(downloaded.is_ok());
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
                if happened.microphone.is_some() && self.talk.hears() {
                    // Nothing more comes to end the sentence they were in.
                    self.hear(Listen::Muted(true));
                    self.hear(Listen::Muted(self.is_deaf()));
                }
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
            Input::Earlier(all) => {
                self.earlier(all);
                Vec::new()
            }
            Input::Found(finder, meant) => {
                self.found(finder, meant);
                Vec::new()
            }
        };
        self.act(acts);
    }

    fn agent_said(&mut self, line: &str, now: Instant) -> Vec<Act> {
        let Some(session) = &mut self.session else {
            return Vec::new();
        };
        let events = session.heard(line);
        let (mut acts, run) = (Vec::new(), self.runs);
        for event in events {
            if let Some(event) = self.keeps_for_later(event, now) {
                acts.extend(self.agent_does(event, now));
            }
            // What it still says is of nothing.
            if self.runs != run {
                break;
            }
        }
        acts
    }

    /// Takes in what the agent says or does.
    fn agent_does(&mut self, mut event: Event, now: Instant) -> Vec<Act> {
        let kind = self.settings.agent();
        let mut acts = Vec::new();
        let language = self.settings.manner.language;
        match &mut event {
            Event::Said(Said::Text { .. } | Said::ToolCalled { .. }) => self.is_there(),
            // Of what it was given before, it keeps a summary.
            Event::Compacting(false) => self.forgets(),
            Event::Ready => {
                self.next.agent = Agent::Ready;
                self.past = None;
                self.tell_doer();
                self.forgets_for_good();
            }
            Event::Titled(title) => self.titled(title),
            Event::Forgot => {
                let name = kind.name();
                self.talk.notice(language.pick(
                    format!("{name} couldn't take up the conversation, and starts a new one."),
                    format!("{name} n'a pas pu reprendre la conversation, et en commence une nouvelle."),
                ));
            }
            Event::Lost => return self.agent_lost(now),
            Event::Said(agents::Said::Ended { failed: false, .. }) if self.talk.listens() => {
                self.restarted = false;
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
            Event::AskedBehind(question, ask) => return self.sent_asks(question.clone(), ask.clone()),
            Event::Asked(question, ask) if self.talk.listens() => {
                if let Some(answer) = self.settles(ask) {
                    return vec![Act::Answer(question.clone(), answer)];
                }
                return self.asks(question.clone(), ask.clone(), now);
            }
            _ => {}
        }
        let ended = matches!(event, Event::Said(Said::Ended { .. }));
        if self.talk.listens() {
            acts.extend(self.written(event, now));
        } else {
            acts.extend(self.talk.agent(event, now));
        }
        if ended {
            self.keep();
        }
        acts
    }

    /// Keeps how far the conversation is, for it to be taken up another day.
    fn keep(&mut self) {
        self.keeps_session();
        if let Some(past) = self.session.as_ref().and_then(Session::past)
            && let Err(error) = kept::write(&kept::file(&self.places.agents), &past)
        {
            log::warn!("conversation: how far it is couldn't be kept: {error}");
        }
    }

    /// Takes in what the agent said, the steps among its words done.
    fn written(&mut self, event: Event, now: Instant) -> Vec<Act> {
        let mut acts = Vec::new();
        let parts = match &event {
            Event::Said(Said::Text { text, .. }) => {
                self.returns = false;
                self.splitter.push(text)
            }
            Event::Said(Said::ToolCalled { .. } | Said::Ended { .. })
            | Event::Compacting(true) => self.splitter.finish(),
            _ => Vec::new(),
        };
        for part in parts {
            match part {
                Part::Words(_) if self.own.leaves() => {}
                Part::Words(text) => {
                    let said = Said::Text {
                        message: String::new(),
                        text,
                    };
                    acts.extend(self.talk.agent(Event::Said(said), now));
                }
                Part::Do(Step::Own(step)) => {
                    let step = Step::Own(step);
                    log::debug!("own: {}", step.told());
                    match (self.is_not_theirs(&step), step) {
                        (Some(why), _) => self.own.told.push(why),
                        (None, Step::Own(step)) => acts.extend(self.does(step, now)),
                        _ => {}
                    }
                }
                Part::Do(step) => {
                    log::debug!("screen: {}", step.told());
                    if let Some(why) = self.is_not_theirs(&step) {
                        self.own.told.push(why);
                        continue;
                    }
                    let Err(step) = self.does_notes(step) else { continue };
                    // What was written before it is said while it is done.
                    acts.extend(self.talk.goes_on());
                    self.talk.at_steps(true);
                    let first = self.asks_first(&step);
                    for step in first.into_iter().chain([step]) {
                        self.steps += 1;
                        if let Some(doer) = &self.doer {
                            doer.step(step);
                        }
                    }
                }
            }
        }
        match event {
            Event::Said(Said::Text { .. }) => {}
            Event::Said(Said::Ended { failed: false, .. }) if self.steps > 0 || self.own.goes_on() => {
                // The turn goes on until its steps are done.
                let steps = std::mem::take(&mut self.steps);
                self.finishing = true;
                acts.extend(self.talk.wrote());
                match &self.doer {
                    Some(doer) if steps > 0 => doer.finish(),
                    // Nothing on the screen: the rest of what it asked is.
                    _ => self.finished = Some(Box::default()),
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
                        let before = format!("{}{}", self.told_aside(), acting::before(self.talk.follows()));
                        self.gives(seen.as_ref().as_ref().ok());
                        let woken = self.talk.follows().woken;
                        self.send(acting::message(&asked, *seen, &before, woken))
                    }
                    None => Vec::new(),
                }
            }
            // Ahead of what they are still saying: nothing is done for them yet.
            Of::Doing(Doing::Looking) if !self.talk.works() => Vec::new(),
            Of::Doing(doing) => {
                self.next.doing = acting::caption(&doing, language)
                    .or_else(|| self.returns.then(|| acting::returns(language).into()));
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
                let (question, ask) = match self.asked_for_guest(&question) {
                    Some(Err(answer)) => {
                        if let Some(doer) = &self.doer {
                            doer.answer(answer);
                        }
                        return Vec::new();
                    }
                    Some(Ok(asked)) => asked,
                    None => acting::asked(question, language),
                };
                self.asks(question, ask, now)
            }
            // Of steps that were stopped since.
            Of::Finished(_) if !self.finishing => Vec::new(),
            // What they are saying may change what comes next.
            Of::Finished(outcome) if self.talk.hears() || self.own.waits() => {
                self.finished = Some(outcome);
                Vec::new()
            }
            Of::Finished(outcome) => {
                self.finishing = false;
                self.steps_are_over();
                self.talk.at_steps(false);
                if let Some(doer) = &self.doer {
                    doer.takes_up();
                }
                self.next.doing = None;
                self.talk.acts(false);
                if outcome.next.is_none() {
                    self.lesson = None;
                }
                if let Some(acts) = self.goes_on_found(now) {
                    return acts;
                }
                if let Some((told, view)) = outcome.next {
                    self.tells_the_yes(true);
                    let told = format!("{}{told}", self.came_of_own());
                    self.next.room = view.quiet;
                    // What the user said meanwhile comes with it.
                    let said = self.talk.joins(now);
                    if let Some(said) = &said {
                        self.begins(said, true);
                        if let Some(doer) = &self.doer {
                            doer.join(self.request.clone());
                        }
                    }
                    if !self.sees_for_them() {
                        return self.send(acting::outcome_unseen(told, said.as_deref()));
                    }
                    self.gives(Some(&view));
                    return self.send(acting::outcome(told, view, said.as_deref()));
                }
                if let Some(message) = self.tells_own().or_else(|| self.tells_the_yes(false)) {
                    return self.send(message);
                }
                if outcome.lost {
                    self.talk.notice(language.pick(
                        "It was getting nowhere, and stopped.",
                        "Il n'avançait plus, et s'est arrêté.",
                    ));
                }
                self.over(now)
            }
            // Of its steps, the agent is told how many were done.
            Of::Did(_) => Vec::new(),
            Of::Teaches(step) => self.teaches(step),
            Of::Wrote(wrote) => {
                self.their_words(wrote);
                Vec::new()
            }
            Of::Replaced(replaced) => {
                self.replaced(replaced);
                Vec::new()
            }
            Of::PutBack(back) => {
                self.put_back(back);
                Vec::new()
            }
            Of::Stopped => {
                self.stops_all();
                self.talk.stops_all()
            }
            Of::Awaits(Some(Need::Screen)) => {
                self.waits_for_the_screen();
                Vec::new()
            }
            Of::Awaits(_) => {
                self.waits_no_more();
                Vec::new()
            }
            Of::Without(without) => {
                self.goes_without(without);
                Vec::new()
            }
            Of::StartsAgain => {
                // From now: it may have been a while.
                self.waits_for_the_screen();
                self.next.starts_again = true;
                Vec::new()
            }
        }
    }

    /// Looks at the screen as the user begins to speak, and in each of their
    /// silences, in case they are done: it is looked at again once they are,
    /// which takes a moment only when little of it changed. The agent isn't
    /// given anything before.
    fn looks_ahead(&mut self) {
        if let Some(doer) = &self.doer
            && self.settings.acts
            && self.session.is_some()
            && !self.talk.works()
            && self.looks == 0
        {
            doer.look();
            self.looks += 1;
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
        self.told_how.forgets();
        self.own.forgets();
        self.guests.forgets();
        self.noting.forgotten();
        if let Some(doer) = &self.doer {
            doer.forgotten();
        }
    }

    /// Has the conversation made shorter ahead of time, while nothing is
    /// asked: the user never waits for it.
    fn tidy(&mut self) {
        if self.talk.works() || self.talk.tidies() || self.is_left() {
            return;
        }
        self.shortens(self.talk.hears());
    }

    /// Goes on in the shorter copy, if there is one. Or has it made, unless
    /// `busy`.
    fn shortens(&mut self, busy: bool) {
        match self.session.as_mut().map(|session| session.tidy(busy)) {
            Some(Ok(true)) => {
                self.forgets();
                self.keep();
            }
            Some(Err(error)) => log::warn!("agent: couldn't be written to: {error}"),
            Some(Ok(false)) | None => {}
        }
    }

    /// Gives the agent a message.
    fn send(&mut self, mut message: Message) -> Vec<Act> {
        let acts = self.acting();
        let answers = self.answers();
        self.splitter = Splitter::of(acts);
        self.steps = 0;
        if self.session.is_some() {
            let mut first = self.tells_first();
            if let Some(changed) = self.told_how.changes(&answers, acts) {
                first.push_str(&format!("{changed}\n\n"));
            }
            first.push_str(&self.noting.told());
            first.push_str(&self.tells_of_guests());
            if !first.is_empty() {
                // With the screen, the user's words are told from the rest.
                let nobody = message.said.is_empty() || self.talk.follows().woken || self.guests.asked();
                let says = if acts || nobody { "" } else { "The user says: " };
                message.text = format!("{first}{says}{}", message.text);
            }
        }
        match &mut self.session {
            Some(session) => {
                self.talk.leaves(Instant::now());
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

    /// Whether what a voice says of `turn` is still to be heard.
    fn wanted(&self, turn: u64) -> bool {
        if turn >= TRIALS {
            self.trying && turn == self.trial
        } else {
            self.floor.has(turn)
        }
    }

    fn spoken(&mut self, spoken: Spoken, now: Instant) -> Vec<Act> {
        match &spoken {
            Spoken::Sound {
                turn,
                rate,
                samples,
            } => {
                if self.wanted(*turn) && !samples.is_empty() {
                    if let Some(audio) = &self.audio {
                        let natural = self.settings.who() == Voice::Natural;
                        audio.player.leads(if natural { LEADS } else { Duration::ZERO });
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
                if self.wanted(*turn)
                    && let Some(audio) = &self.audio
                {
                    audio.player.finish();
                }
                if *turn < TRIALS && self.floor.has(*turn) {
                    self.done = Some(*turn);
                }
                Vec::new()
            }
            // One that works leaves nothing to do to this computer's own.
            Spoken::Works(works) => {
                let rests = *works && self.settings.who() != Voice::Computer;
                if let Some(local) = &self.local {
                    let _ = local.send(if rests { Say::Rest } else { Say::Soon });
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
                // The other says the rest.
                self.tell_reached();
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
            Command::Stop => self.talk.stops_all(),
            Command::Answer(answer) => self.talk.answer(answer),
            Command::Mute(muted) => {
                self.mutes(muted);
                Vec::new()
            }
            Command::Writes(writes) => {
                self.is_heard_by_all(!writes);
                Vec::new()
            }
            Command::Offers(offers) => {
                self.talk.offers(offers);
                Vec::new()
            }
            Command::Quiet => self.quiets(),
            Command::Pressing(down) => {
                self.presses(down);
                Vec::new()
            }
            Command::Held(held) => {
                self.holds(held);
                Vec::new()
            }
            Command::End(id) => {
                self.ends(id);
                Vec::new()
            }
            Command::ShowMe(id) => {
                self.shows(id);
                Vec::new()
            }
            Command::Peek(id) => {
                self.peeks(id);
                Vec::new()
            }
            Command::TakeNotes => {
                self.takes_notes();
                Vec::new()
            }
            Command::Jot(text) => {
                self.jots(&text);
                Vec::new()
            }
            Command::DoIt(id) => {
                self.does_step(id);
                Vec::new()
            }
            Command::LearnVoice => {
                self.reads_aloud();
                Vec::new()
            }
            Command::SkipSentence => {
                self.skips();
                Vec::new()
            }
            Command::ForgetVoice => {
                self.forgets_voice();
                Vec::new()
            }
            Command::May(id, may) => {
                self.people_are(|people| people.may(id, may));
                Vec::new()
            }
            Command::ForgetSomeone(id) => {
                self.forgets_someone(id);
                Vec::new()
            }
            Command::WasMe => self.was_me(false, now),
            Command::Undo(id) => {
                self.undoes(Some(id));
                Vec::new()
            }
            Command::GoOn(id) => {
                self.goes_on(&id, false);
                Vec::new()
            }
            Command::Rename(id, title) => {
                self.renames(&id, &title);
                Vec::new()
            }
            Command::Names(id, from, to) => {
                self.says_who_it_was(&id, &from, to, now);
                Vec::new()
            }
            Command::Delete(id) => {
                self.deletes(&id);
                Vec::new()
            }
            Command::Remembers(lines) => {
                self.corrects(&lines);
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
            Command::TryAgain => {
                self.restarted = false;
                self.start_agent();
                self.talk.asks_again(now)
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
                    audio.player.finish();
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
                let sound = Clean { voice: sound.clone(), words: sound };
                // As the microphone's does, while the user reads.
                let reads = self.reads.lock().unwrap_or_else(|error| error.into_inner()).clone();
                match reads {
                    Some(reads) => drop(reads.send(sound)),
                    None => self.hear(Listen::Sound(sound)),
                }
                Vec::new()
            }
        }
    }

    /// The conversation is another, its turns after those there were.
    fn renew(&mut self) {
        self.leaves(false);
        self.refused_windows = false;
        if let Some(doer) = &self.doer {
            doer.clear();
            doer.anew();
        }
        self.talk = self.talk.anew();
        self.session = None;
        self.past = None;
        self.restarted = false;
        self.settle();
    }

    /// Starts the agent again as the settings are now, in the conversation as
    /// it is. What it was doing is stopped.
    fn restarts(&mut self, now: Instant) {
        let acts = self.talk.stop();
        self.act(acts);
        self.restarted = false;
        self.start_agent();
        // It won't say that it stopped.
        let acts = self.over(now);
        self.act(acts);
    }

    /// The devices to use, as the settings and the user's leave are now.
    fn devices(&self) -> Chosen {
        Chosen { deaf: self.ear != allowing::Ear::Open, ..chosen(&self.settings) }
    }

    fn change(&mut self, settings: Settings) -> Vec<Act> {
        let before = std::mem::replace(&mut self.settings, settings);
        self.tell_reached();
        if before.writes != self.settings.writes {
            self.is_heard_by_all(!self.settings.writes);
        }
        let switched = self.talk.writes(self.writes());
        self.act(switched);
        self.settle();
        if chosen(&before) != chosen(&self.settings)
            && let Some(audio) = &self.audio
        {
            audio.choose(self.devices());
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
        let another = before.folder != self.settings.folder || before.acts != self.settings.acts;
        let acts = self.acting();
        // Whether it writes or speaks is told with the next message: nobody
        // waits for the agent to start again for it. So is the rest, once
        // something was said.
        let before_it = Settings {
            writes: self.settings.writes,
            ..before.clone()
        };
        if before.agent() != self.settings.agent() {
            let talked = !self.talk.view().lines.is_empty();
            self.renew();
            self.start_agent();
            if talked {
                let name = self.settings.agent().name();
                self.talk.notice(self.words().pick(
                    format!("{name} starts a new conversation."),
                    format!("{name} commence une nouvelle conversation."),
                ));
            }
        } else if another
            || instructions::for_agent(&before_it, acts)
                != instructions::for_agent(&self.settings, acts)
        {
            if another || self.talk.view().lines.is_empty() {
                self.restarts(Instant::now());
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
        self.begins(&said, true);
        let steered = self
            .session
            .as_mut()
            .map_or(Ok(false), |session| session.steer(acting::meanwhile(&said), crate::guests::whole(&said)));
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
                    // Before it is asked more of a long one, even when they
                    // never leave it a moment.
                    self.shortens(true);
                    self.own.drops();
                    self.next.doing = None;
                    self.question = None;
                    self.waiting.clear();
                    // What nobody said allows nothing.
                    if self.talk.follows().woken {
                        self.is_for_nobody();
                    } else {
                        self.begins(&text, false);
                    }
                    self.puts_off_held(Instant::now());
                    self.knows_aside();
                    match &self.doer {
                        Some(doer) if self.acting() && self.session.is_some() && self.guests.asked() => {
                            doer.begin(self.request.clone());
                            self.watching = true;
                            let before = acting::before(self.talk.follows());
                            let acts = self.send(acting::unseen(&text, &before));
                            self.act(acts);
                        }
                        Some(doer) if self.acting() && self.session.is_some() => {
                            // Given once the screen is seen.
                            doer.begin(self.request.clone());
                            doer.look();
                            self.looks += 1;
                            self.watching = true;
                            self.asked = Some(text);
                        }
                        _ => {
                            let follows = self.talk.follows();
                            let before = if follows.waited || follows.again.is_some() {
                                acting::before(follows)
                            } else {
                                String::new()
                            };
                            let guests = self.guests.asked();
                            let told = if guests { crate::guests::told(&text) } else { text.clone() };
                            let acts = self.send(Message {
                                text: format!("{before}{told}"),
                                said: crate::guests::whole(&text),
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
                Act::Ends(id) => {
                    self.ends_behind(id);
                    Ok(())
                }
                Act::EndsLeft(all) => {
                    self.alive.ends = self.session.as_ref().is_some_and(|session| {
                        if all { session.is_busy_behind() } else { session.left_behind() }
                    });
                    Ok(())
                }
                Act::Itself(asked) => {
                    self.does_itself(asked);
                    Ok(())
                }
                Act::Answer(question, answer) if let Some(id) = acting::is_beside(&question) => {
                    self.beside.answer(id, answer != Answer::Deny);
                    self.asks_next(Instant::now());
                    Ok(())
                }
                Act::Answer(question, answer) if let Some(own) = acting::is_of_sent(&question) => {
                    let written = self.answers_sent(&question, &own, answer);
                    self.asks_next(Instant::now());
                    written
                }
                Act::Answer(question, answer) if acting::is_sure(&question) => {
                    self.question = None;
                    self.is_sure(answer != Answer::Deny);
                    self.asks_next(Instant::now());
                    Ok(())
                }
                Act::Answer(question, answer) if acting::is_to_hear(&question) => {
                    self.may_be_heard(answer != Answer::Deny, Instant::now());
                    self.asks_next(Instant::now());
                    Ok(())
                }
                Act::Answer(question, answer) if acting::is_to_learn(&question) => {
                    self.may_learn(answer != Answer::Deny);
                    self.asks_next(Instant::now());
                    Ok(())
                }
                Act::Answer(question, answer) if acting::is_to_let_in(&question) => {
                    self.may_come_in(answer != Answer::Deny, Instant::now());
                    self.asks_next(Instant::now());
                    Ok(())
                }
                Act::Answer(question, answer) if acting::is_of_names(&question) => {
                    self.may_name(answer != Answer::Deny);
                    self.asks_next(Instant::now());
                    Ok(())
                }
                Act::Answer(question, answer) if acting::is_own(&question) => {
                    self.is_answered_for_guest(answer != Answer::Deny);
                    self.is_allowed(answer != Answer::Deny);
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
                Act::Notes(takes) => {
                    if takes {
                        self.takes_notes();
                    } else {
                        let acts = self.ends_the_notes();
                        self.act(acts);
                    }
                    Ok(())
                }
                Act::OfVoices(said) => {
                    self.says_of_voices(said, Instant::now());
                    Ok(())
                }
                Act::Writes(writes) => {
                    let before = (std::mem::replace(&mut self.settings.writes, writes), self.next.aloud);
                    self.is_heard_by_all(!writes);
                    self.has_switched(writes, before);
                    self.next.missing = self.missing();
                    if !writes && self.local.is_none() || self.settings.who() == Voice::Natural {
                        self.start_voices();
                    }
                    Ok(())
                }
                Act::Undo => {
                    self.undoes(None);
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
        self.keeps_past();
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
        let mut asked = self.next.missing.clone();
        // Before the rest, for the user's voice to be learnt while it comes.
        // Nothing waits for it, and it isn't told as missing.
        let first = asked.contains(&Model::Recogniser);
        if first && !self.models.has(Model::Speaker) {
            let at = usize::from(asked.first() == Some(&Model::Activity));
            asked.insert(at, Model::Speaker);
        }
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
        if first && self.audio.is_some() {
            self.offers_to_learn(false, Instant::now());
        }
    }

    /// Downloads those of `asked` that are still needed.
    fn fetch(&mut self, mut asked: Vec<Model>) {
        let getting = self.next.getting.clone().unwrap_or_default().models;
        let needed = |model: &Model| {
            self.next.missing.contains(model) || *model == Model::Speaker && !self.models.has(*model)
        };
        asked.retain(|model| needed(model) && !getting.contains(model));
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
            let others = missing.iter().any(|model| *model != Model::Speaker);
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
                match models.download(model, fetch) {
                    // The user is heard and answered all the same.
                    Err(why) if model == Model::Speaker && others => {
                        log::warn!("voice: what it takes couldn't be downloaded: {why}");
                    }
                    Err(why) => {
                        downloaded = Err(why);
                        break;
                    }
                    Ok(()) => {}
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

mod alive;
mod allowing;
mod attending;
mod aside;
mod guests;
mod voices;
mod lesson;
mod noting;
mod room;
mod own;

#[cfg(test)]
mod tests;
mod waiting;
