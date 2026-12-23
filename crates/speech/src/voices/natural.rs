//! The voices a graphics card makes: they speak both languages as their own,
//! and nothing said leaves the computer.
//!
//! The model (Qwen3-TTS) is run by a program of its own (qwentts.cpp), which
//! is started for as long as one of its voices is chosen, and spoken to over
//! an address only this computer reaches. It takes a moment to load: until
//! it did, another voice speaks.
//!
//! A voice is the recording of someone who never was, made once from a few
//! words about it. It is recorded in each language, for it to speak both as
//! its own: made to speak French from English, it would have an accent.

use super::{Failure, Floor, Manner, Say, Spoken, as_said, trim::Trim};
use crate::{
    Language,
    models::{Model, Models},
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{
    io::{self, BufRead as _, Read as _, Write as _},
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    process::{Child, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    time::{Duration, Instant},
};

/// The samples in a second of what it makes.
const RATE: u32 = 24_000;
/// What it makes at once: 80 ms of sound.
const FRAMES: f32 = 12.5;
/// How much faster than speech it must be, for no silence to be heard in what
/// it says when the card has something else to do.
const FASTER: f32 = 1.5;
/// What it is told to say to know it, unheard.
const TRIED: [&str; 2] = [
    "Sure, let me have a look at that for you.",
    "Bien sûr, je regarde ça tout de suite.",
];
/// How long it may take to load.
const LOADS_WITHIN: Duration = Duration::from_secs(90);
/// How long it is given to make some sound: the user waits, and another voice
/// can speak.
const SPEAKS_WITHIN: Duration = Duration::from_secs(4);
/// How long a sentence tried is given: past it, the card is too slow.
const SLOW: Duration = Duration::from_secs(8);
/// How long the sound is waited for before the user having cut it is looked
/// at.
const GLANCE: Duration = Duration::from_millis(15);
/// A card with nothing to do slows down within a second, and takes a third of
/// one to be quick again: it is given something this often while the agent
/// thinks.
const AWAKE: Duration = Duration::from_millis(1000);
/// How much it is given, in [`FRAMES`]: with less it doesn't stay awake, even
/// more often.
const NUDGE: u32 = 12;
/// How many times, before it is let be.
const WAKES: u32 = 60;
/// It is started again when it ended by itself, that many times.
const STARTS: u32 = 2;
/// How long after it is worth another try: the card may have been taken by a
/// game.
const LATER: Duration = Duration::from_secs(300);

/// One of [`super::known::NATURAL`].
struct Recorded {
    /// The voice itself, the same in both languages.
    timbre: &'static [u8],
    /// It saying [`WORDS`], for each to be spoken as its own.
    codes: [&'static [u8]; 2],
}

/// What each says in its recordings, in the order of [`Language::ALL`].
const WORDS: [&str; 2] = [
    "Sure, let me have a look at that for you. There are three messages from this morning, and \
     one of them looks fairly urgent.",
    "Bien sûr, je regarde ça tout de suite. Il y a trois messages de ce matin, et l'un d'entre \
     eux a l'air plutôt urgent.",
];

macro_rules! recorded {
    ($($name:literal),*) => {
        [$(Recorded {
            timbre: include_bytes!(concat!("../../voices/", $name, ".spk")),
            codes: [
                include_bytes!(concat!("../../voices/", $name, "-en.rvq")),
                include_bytes!(concat!("../../voices/", $name, "-fr.rvq")),
            ],
        }),*]
    };
}

/// In the order of [`super::known::NATURAL`].
const RECORDED: [Recorded; super::known::NATURAL.len()] =
    recorded!("camille", "ines", "hugo", "nora", "theo");

/// The voices, started.
pub struct Natural {
    pub say: Sender<Say>,
    loading: Arc<AtomicBool>,
    over: Arc<AtomicBool>,
}

impl Drop for Natural {
    fn drop(&mut self) {
        self.over.store(true, Ordering::Release);
    }
}

impl Natural {
    /// Whether it is too early to speak. Past it, what is said is said, or
    /// told not to be.
    pub fn is_loading(&self) -> bool {
        self.loading.load(Ordering::Acquire)
    }
}

/// Whether all it needs is there.
pub fn speaks(models: &Models) -> bool {
    Model::NATURAL.iter().all(|model| models.has(*model))
}

/// Starts the voices of `models`: what is said is told to `spoken`. The model
/// is loaded once they are told their manner, and let go of with what this
/// gives.
pub fn start(
    models: Models,
    floor: Floor,
    spoken: impl Fn(Spoken) + Send + 'static,
) -> io::Result<Natural> {
    let (say, told) = channel();
    let loading = Arc::new(AtomicBool::new(true));
    let over = Arc::new(AtomicBool::new(false));
    let voice = Voice {
        models,
        floor,
        spoken: Box::new(spoken),
        manner: Manner::default(),
        server: None,
        starts: 0,
        started: Instant::now(),
        loading: loading.clone(),
        over: over.clone(),
        failed: None,
    };
    std::thread::Builder::new()
        .name("natural".into())
        .spawn(move || voice.run(&told))?;
    Ok(Natural { say, loading, over })
}

struct Voice {
    models: Models,
    floor: Floor,
    spoken: Box<dyn Fn(Spoken) + Send>,
    manner: Manner,
    server: Option<Server>,
    /// How many times it was started in a row without speaking.
    starts: u32,
    /// When it last was.
    started: Instant,
    loading: Arc<AtomicBool>,
    /// Another voice was chosen.
    over: Arc<AtomicBool>,
    /// The turn that failed: its other pieces are let go of.
    failed: Option<u64>,
}

impl Voice {
    fn run(mut self, told: &Receiver<Say>) {
        // How many times the card is still to be woken.
        let mut wakes = 0;
        // What was told while it was.
        let mut came = None;
        loop {
            let say = if let Some(say) = came.take() {
                Ok(say)
            } else if wakes > 0 {
                told.recv_timeout(AWAKE)
            } else {
                told.recv().map_err(|_| RecvTimeoutError::Disconnected)
            };
            match say {
                Err(RecvTimeoutError::Disconnected) => return,
                Err(RecvTimeoutError::Timeout) => {
                    wakes -= 1;
                    came = self.wake(told);
                }
                Ok(Say::Soon) => {
                    wakes = WAKES;
                    came = self.wake(told);
                }
                Ok(Say::Manner(manner)) => {
                    self.manner = manner;
                    // The first time, or something was changed: it is
                    // worth another try.
                    if self.server.is_none() {
                        self.starts = 0;
                        self.serve();
                    }
                }
                Ok(Say::End { turn }) => {
                    wakes = 0;
                    if self.failed != Some(turn) && self.floor.has(turn) {
                        (self.spoken)(Spoken::Done { turn });
                    }
                }
                Ok(Say::Piece { turn, text }) => {
                    // The rest may be long to come.
                    wakes = WAKES;
                    if self.failed == Some(turn) || !self.floor.has(turn) {
                        continue;
                    }
                    if let Err(error) = self.say(turn, &text) {
                        log::warn!("voice: the graphics card couldn't speak: {error}");
                        self.failed = Some(turn);
                        (self.spoken)(Spoken::Failed {
                            turn,
                            why: Failure::Other("The graphics card couldn't speak.".into()),
                        });
                        self.again();
                    }
                }
            }
        }
    }

    /// Starts the program, and waits for it to be ready.
    fn serve(&mut self) {
        self.loading.store(true, Ordering::Release);
        while self.server.is_none() && self.starts < STARTS && !self.is_over() {
            self.starts += 1;
            self.started = Instant::now();
            match Server::start(&self.models, &self.over) {
                Ok(server) => {
                    log::info!("voice: the graphics card is ready after {:?}", self.started.elapsed());
                    self.server = Some(server);
                }
                // Nobody waits for it any more.
                Err(_) if self.is_over() => {}
                Err(error) => {
                    log::warn!("voice: the graphics card can't speak: {error}");
                    // Trying again wouldn't make it faster.
                    if error.kind() == io::ErrorKind::Unsupported {
                        self.starts = STARTS;
                    }
                }
            }
        }
        self.loading.store(false, Ordering::Release);
    }

    fn is_over(&self) -> bool {
        self.over.load(Ordering::Acquire)
    }

    /// Starts it again if it ended.
    fn again(&mut self) {
        if self.server.as_mut().is_some_and(Server::is_running) {
            return;
        }
        self.server = None;
        if self.started.elapsed() > LATER {
            self.starts = 0;
        }
        self.serve();
    }

    /// Gives the card a little to do, unheard, until something is told: what
    /// was.
    fn wake(&mut self, told: &Receiver<Say>) -> Option<Say> {
        let server = self.server.as_ref()?;
        let mut asked = said(TRIED[0], &self.manner);
        asked["max_new_tokens"] = json!(NUDGE);
        let made = server.ask("/v1/audio/speech", &asked).and_then(|mut sound| {
            while sound.next()?.is_some() {
                match told.try_recv() {
                    // Another would only begin it again.
                    Ok(Say::Soon) | Err(_) => {}
                    Ok(say) => return Ok(Some(say)),
                }
                if sound.begun.elapsed() > SPEAKS_WITHIN {
                    return Err(io::ErrorKind::TimedOut.into());
                }
            }
            Ok(None)
        });
        made.unwrap_or_else(|error| {
            log::debug!("voice: the graphics card couldn't be woken: {error}");
            self.again();
            None
        })
    }

    fn say(&mut self, turn: u64, text: &str) -> io::Result<()> {
        let Some(server) = &self.server else {
            return Err(io::ErrorKind::NotConnected.into());
        };
        let text = as_said(text, self.manner.language);
        if !text.chars().any(char::is_alphanumeric) {
            return Ok(());
        }
        let mut sound = server.ask("/v1/audio/speech", &said(&text, &self.manner))?;
        let mut trim = Trim::new(RATE as i32);
        let mut odd = None;
        let mut first = None;
        let mut last = Instant::now();
        while let Some(bytes) = sound.next()? {
            // Dropped, the program stops making it.
            if !self.floor.has(turn) || self.is_over() {
                return Ok(());
            }
            if !bytes.is_empty() {
                last = Instant::now();
            } else if last.elapsed() > SPEAKS_WITHIN {
                return Err(io::ErrorKind::TimedOut.into());
            }
            let samples = trim.push(&samples_of(&bytes, &mut odd));
            if !samples.is_empty() {
                first.get_or_insert_with(|| sound.begun.elapsed());
                (self.spoken)(Spoken::Sound {
                    turn,
                    rate: RATE,
                    samples,
                });
            }
        }
        self.starts = 0;
        log::debug!(
            "voice: {} characters made in {:?}, heard after {:?}",
            text.chars().count(),
            sound.begun.elapsed(),
            first.unwrap_or_default()
        );
        Ok(())
    }
}

/// What the program is asked for `text` to be said.
fn said(text: &str, manner: &Manner) -> Value {
    // It may go on after the last word: no speech is that slow.
    let longest = text.chars().count() as f32 / 7. + 3.;
    json!({
        "input": text,
        "voice": named(manner.natural_one(), manner.language),
        "language": manner.language.pick("English", "French"),
        "response_format": "pcm",
        // The same sentence is always said the same.
        "seed": 7,
        "max_new_tokens": (longest * FRAMES) as u32,
    })
}

/// How the program is told of a voice.
fn named(at: usize, language: Language) -> String {
    format!("{at}-{}", language.code())
}

/// The samples of `bytes`, two for each, and what is left of one for the next.
fn samples_of(bytes: &[u8], odd: &mut Option<u8>) -> Vec<f32> {
    let mut samples = Vec::with_capacity(bytes.len() / 2 + 1);
    for &byte in bytes {
        match odd.take() {
            Some(low) => samples.push(f32::from(i16::from_le_bytes([low, byte])) / 32768.),
            None => *odd = Some(byte),
        }
    }
    samples
}

/// The program, running with its voices known.
struct Server {
    child: Child,
    at: SocketAddr,
    /// It ends with the application, however that one ends.
    _tied: Option<Tied>,
}

impl Server {
    fn start(models: &Models, over: &AtomicBool) -> io::Result<Self> {
        let program = models.program().ok_or(io::ErrorKind::NotFound)?;
        // One that is free: it is taken a moment later.
        let at = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?.local_addr()?;
        let mut command = Command::new(&program);
        command
            .arg("--model")
            .arg(models.path(Model::Natural))
            .arg("--codec")
            .arg(models.path(Model::NaturalCodec))
            .args(["--host", "127.0.0.1", "--port", &at.port().to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        if let Some(folder) = program.parent() {
            command.current_dir(folder);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt as _;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = command.spawn()?;
        let tied = Tied::to_this(&child);
        // Read to its end, or it would wait for someone to.
        if let Some(told) = child.stderr.take() {
            std::thread::spawn(move || {
                for line in io::BufReader::new(told).lines().map_while(Result::ok) {
                    log::debug!("voice: {}", line.chars().take(300).collect::<String>());
                }
            });
        }
        let mut server = Self {
            child,
            at,
            _tied: tied,
        };
        let asked = Instant::now();
        while !server.is_ready() {
            if !server.is_running() {
                return Err(io::Error::other("it ended as it started"));
            }
            if asked.elapsed() > LOADS_WITHIN || over.load(Ordering::Acquire) {
                return Err(io::ErrorKind::TimedOut.into());
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        for (at, recorded) in RECORDED.iter().enumerate() {
            for (said, language) in Language::ALL.into_iter().enumerate() {
                server.ask(
                    "/v1/audio/voices",
                    &json!({
                        "name": named(at, language),
                        "ref_text": WORDS[said],
                        "spk_b64": STANDARD.encode(recorded.timbre),
                        "rvq_b64": STANDARD.encode(recorded.codes[said]),
                    }),
                )?;
            }
        }
        server.try_out()?;
        Ok(server)
    }

    /// Has it speak in both languages: the first time takes longer, and it
    /// may be too slow on this card.
    fn try_out(&self) -> io::Result<()> {
        let mut manner = Manner::default();
        for (language, text) in Language::ALL.into_iter().zip(TRIED) {
            manner.language = language;
            // The first of them only warms it up.
            for heard in [false, true] {
                let mut sound = self.ask("/v1/audio/speech", &said(text, &manner))?;
                let mut made = 0;
                while let Some(bytes) = sound.next()? {
                    made += bytes.len();
                    if sound.begun.elapsed() > SLOW {
                        break;
                    }
                }
                let speech = made as f32 / 2. / RATE as f32;
                let faster = speech / sound.begun.elapsed().as_secs_f32();
                if heard && faster < FASTER {
                    return Err(io::Error::new(
                        io::ErrorKind::Unsupported,
                        format!("it is only {faster:.1} times as fast as speech"),
                    ));
                }
            }
        }
        Ok(())
    }

    fn is_running(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    fn is_ready(&self) -> bool {
        let asked = || {
            let mut stream = TcpStream::connect_timeout(&self.at, Duration::from_millis(500))?;
            stream.set_read_timeout(Some(Duration::from_secs(2)))?;
            stream.write_all(b"GET /health HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")?;
            let mut status = [0; 12];
            stream.read_exact(&mut status)?;
            io::Result::Ok(status.ends_with(b"200"))
        };
        asked().unwrap_or_default()
    }

    /// Asks for something: what it answers comes as it is made.
    fn ask(&self, path: &str, asked: &Value) -> io::Result<Answer> {
        let begun = Instant::now();
        let mut stream = TcpStream::connect_timeout(&self.at, Duration::from_secs(1))?;
        stream.set_nodelay(true)?;
        stream.set_read_timeout(Some(GLANCE))?;
        let asked = asked.to_string();
        stream.write_all(
            format!(
                "POST {path} HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{asked}",
                asked.len()
            )
            .as_bytes(),
        )?;
        let mut answer = Answer {
            stream,
            begun,
            held: Vec::new(),
            chunks: Chunks::Head,
        };
        // Anything but a sound is answered at once, and whole.
        if path != "/v1/audio/speech" {
            while answer.next()?.is_some() {
                if begun.elapsed() > SPEAKS_WITHIN {
                    return Err(io::ErrorKind::TimedOut.into());
                }
            }
        }
        Ok(answer)
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// What the program answers, as it comes.
struct Answer {
    stream: TcpStream,
    begun: Instant,
    /// What came and wasn't read yet.
    held: Vec<u8>,
    chunks: Chunks,
}

/// Where an answer is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Chunks {
    /// Its status, and what is said of it.
    Head,
    /// The size of the next part.
    Size,
    /// What is left of the part, and of the end of its line.
    Part(usize),
    /// What is left of an answer in one part.
    Whole(usize),
    End,
}

impl Answer {
    /// What came of it: nothing yet when it is empty, and nothing more once
    /// it is `None`.
    fn next(&mut self) -> io::Result<Option<Vec<u8>>> {
        loop {
            let came = self.chunks.read(&mut self.held)?;
            if !came.is_empty() {
                return Ok(Some(came));
            }
            if self.chunks == Chunks::End {
                return Ok(None);
            }
            let mut room = [0; 16 * 1024];
            match self.stream.read(&mut room) {
                Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                Ok(read) => self.held.extend_from_slice(&room[..read]),
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) =>
                {
                    return Ok(Some(Vec::new()));
                }
                Err(error) => return Err(error),
            }
        }
    }
}

impl Chunks {
    /// Takes out of `held` what can be read of the answer.
    fn read(&mut self, held: &mut Vec<u8>) -> io::Result<Vec<u8>> {
        let wrong = || io::Error::from(io::ErrorKind::InvalidData);
        let mut came = Vec::new();
        loop {
            match *self {
                Self::Head => {
                    let Some(end) = held.windows(4).position(|four| four == b"\r\n\r\n") else {
                        return Ok(came);
                    };
                    let head = String::from_utf8_lossy(&held[..end]).to_lowercase();
                    held.drain(..end + 4);
                    let status = head.split(' ').nth(1).unwrap_or_default();
                    if status != "200" {
                        return Err(io::Error::other(format!("it answered {status}")));
                    }
                    let whole = head.lines().find_map(|line| line.strip_prefix("content-length:"));
                    *self = match whole {
                        Some(length) => Self::Whole(length.trim().parse().map_err(|_| wrong())?),
                        None => Self::Size,
                    };
                }
                Self::Size => {
                    let Some(end) = held.windows(2).position(|two| two == b"\r\n") else {
                        return Ok(came);
                    };
                    let size = String::from_utf8_lossy(&held[..end]).into_owned();
                    held.drain(..end + 2);
                    let size = size.split(';').next().unwrap_or_default().trim();
                    *self = match usize::from_str_radix(size, 16).map_err(|_| wrong())? {
                        0 => Self::End,
                        size => Self::Part(size + 2),
                    };
                }
                Self::Part(left) => {
                    let taken = left.min(held.len());
                    // The two last are the end of the line.
                    came.extend_from_slice(&held[..taken.min(left.saturating_sub(2))]);
                    held.drain(..taken);
                    if taken < left {
                        *self = Self::Part(left - taken);
                        return Ok(came);
                    }
                    *self = Self::Size;
                }
                Self::Whole(left) => {
                    let taken = left.min(held.len());
                    came.extend(held.drain(..taken));
                    if taken < left {
                        *self = Self::Whole(left - taken);
                        return Ok(came);
                    }
                    *self = Self::End;
                }
                Self::End => return Ok(came),
            }
        }
    }
}

#[cfg(windows)]
mod system {
    use std::{os::windows::io::AsRawHandle as _, process::Child};
    use windows::Win32::{
        Foundation::{CloseHandle, HANDLE},
        Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1},
        System::JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
            SetInformationJobObject,
        },
    };

    /// The memory a card needs to hold the model, with what the screens take.
    const MEMORY: u64 = 5_500_000_000;

    /// What ends a program when this one ends: the system closes what an
    /// application held, even when it failed.
    pub struct Tied(HANDLE);

    // SAFETY: a handle is only a number, which any thread may use.
    unsafe impl Send for Tied {}

    impl Tied {
        pub fn to_this(child: &Child) -> Option<Self> {
            let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            // SAFETY: the child's handle is open for as long as it is held,
            // and the limits are read before this returns.
            unsafe {
                let tied = Self(CreateJobObjectW(None, None).ok()?);
                SetInformationJobObject(
                    tied.0,
                    JobObjectExtendedLimitInformation,
                    (&raw const limits).cast(),
                    size_of_val(&limits) as u32,
                )
                .ok()?;
                AssignProcessToJobObject(tied.0, HANDLE(child.as_raw_handle())).ok()?;
                Some(tied)
            }
        }
    }

    impl Drop for Tied {
        fn drop(&mut self) {
            // SAFETY: it was opened by this, and is closed once.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }

    pub fn has_card() -> bool {
        // SAFETY: what is asked is only read.
        unsafe {
            let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() else {
                return false;
            };
            (0..)
                .map_while(|at| factory.EnumAdapters1(at).ok())
                .filter_map(|card| card.GetDesc1().ok())
                // One that shares the computer's memory has next to none.
                .any(|card| card.DedicatedVideoMemory as u64 >= MEMORY)
        }
    }
}

#[cfg(not(windows))]
mod system {
    use std::process::Child;

    /// It is ended with the voice.
    pub struct Tied;

    impl Tied {
        pub fn to_this(_: &Child) -> Option<Self> {
            Some(Self)
        }
    }

    pub fn has_card() -> bool {
        // The program is only made for Windows so far.
        false
    }
}

use system::Tied;

/// Whether a graphics card of this computer has the memory to make them. It
/// is told once they are started whether it is fast enough.
pub fn has_card() -> bool {
    system::has_card()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_is_read_however_it_is_cut() {
        let answer = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\nabcd\r\n3;x=1\r\ne\r\n\r\n0\r\n\r\n";
        for size in 1..answer.len() {
            let (mut held, mut chunks, mut all) = (Vec::new(), Chunks::Head, Vec::new());
            for part in answer.chunks(size) {
                held.extend_from_slice(part);
                all.extend(chunks.read(&mut held).expect("read"));
            }
            assert_eq!(all, b"abcde\r\n", "by {size}");
            assert_eq!(chunks, Chunks::End);
        }
    }

    #[test]
    fn an_answer_in_one_part_is_read_and_a_refusal_is_known() {
        let mut held = b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nabc".to_vec();
        let mut chunks = Chunks::Head;
        assert_eq!(chunks.read(&mut held).expect("read"), b"abc");
        assert_eq!(chunks, Chunks::End);
        let mut held = b"HTTP/1.1 400 Bad Request\r\nContent-Length: 2\r\n\r\n{}".to_vec();
        assert!(Chunks::Head.read(&mut held).is_err());
    }

    #[test]
    fn a_sample_cut_in_two_is_made_whole() {
        let mut odd = None;
        assert!(samples_of(&[0], &mut odd).is_empty());
        assert_eq!(samples_of(&[0x40, 0, 0xc0], &mut odd), [0.5, -0.5]);
        assert_eq!(odd, None);
    }

    #[test]
    fn each_language_has_its_own_recording() {
        for recorded in &RECORDED {
            // As many numbers as the model takes: 2048, of four bytes.
            assert_eq!(recorded.timbre.len(), 8192);
            assert!(recorded.codes.iter().all(|codes| !codes.is_empty()));
            assert_ne!(recorded.codes[0], recorded.codes[1]);
        }
        // They are taken in the order of the languages.
        assert_eq!(Language::ALL, [Language::English, Language::French]);
        let mut manner = Manner { natural: 4, natural_in_french: 1, ..Manner::default() };
        assert_eq!(said("Hi.", &manner)["voice"], "4-en");
        manner.language = Language::French;
        assert_eq!(said("Oui.", &manner)["voice"], "1-fr");
    }
}
