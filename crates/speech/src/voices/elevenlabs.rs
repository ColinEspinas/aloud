//! The voices of ElevenLabs, the user's own and cloned ones included, with
//! the user's key.
//!
//! The text goes over one WebSocket kept open, a context for each turn: the
//! sound of a piece comes while the next is still being written, and a turn
//! that is cut is closed without closing the connection. The key goes in a
//! header, never in an address, which would be logged.

use super::{Failure, Floor, Manner, Say, Spoken};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    io,
    net::{TcpStream, ToSocketAddrs as _},
    sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel},
    time::{Duration, Instant},
};
use tungstenite::{
    HandshakeError, Message, WebSocket,
    client::IntoClientRequest as _,
    handshake::client::Request,
    http::HeaderValue,
    stream::MaybeTlsStream,
};

/// The models that answer soon enough to talk with, quickest first, each
/// with its name.
pub const MODELS: [(&str, &str); 2] = [
    ("eleven_flash_v2_5", "Flash v2.5"),
    ("eleven_multilingual_v2", "Multilingual v2"),
];

/// Where ElevenLabs is.
#[derive(Clone, Debug)]
pub struct Place {
    pub socket: String,
    pub web: String,
}

impl Default for Place {
    fn default() -> Self {
        Self {
            socket: "wss://api.elevenlabs.io".into(),
            web: "https://api.elevenlabs.io".into(),
        }
    }
}

/// The samples in a second of what is asked for: every plan has it.
const RATE: u32 = 24_000;
/// How long a connection is kept with nothing said, the most it can be.
const KEPT: Duration = Duration::from_secs(170);
/// How long the socket is waited on before what is to be said is looked at.
const GLANCE: Duration = Duration::from_millis(8);
/// How long it is given to answer a new connection: the user waits, and
/// another voice can speak.
const CONNECTS_WITHIN: Duration = Duration::from_secs(4);
/// How long the sound of a piece is waited for.
const LONGEST_WAIT: Duration = Duration::from_secs(12);
/// Past it, it may never come: another voice is to be ready.
const LATE: Duration = Duration::from_millis(1500);

type Socket = WebSocket<MaybeTlsStream<TcpStream>>;

/// Starts the voices of ElevenLabs with `key`: what is said is told to
/// `spoken`.
pub fn start(
    place: Place,
    key: String,
    floor: Floor,
    spoken: impl Fn(Spoken) + Send + 'static,
) -> io::Result<Sender<Say>> {
    let (sender, receiver) = channel();
    std::thread::Builder::new()
        .name("elevenlabs".into())
        .spawn(move || {
            Voice {
                place,
                key,
                floor,
                spoken: Box::new(spoken),
                manner: Manner::default(),
                connection: None,
                failed: None,
                current: None,
                works: false,
            }
            .run(&receiver);
        })?;
    Ok(sender)
}

/// A connection, for the voice and the model in its address.
struct Connection {
    socket: Socket,
    /// The turns begun, and not yet done.
    turns: HashSet<u64>,
    used: Instant,
}

/// The turn being said, for it to be said again when a connection that had
/// been left alone turns out to be gone.
struct Current {
    turn: u64,
    pieces: Vec<String>,
    ended: bool,
    /// The connection was there before the turn.
    left_alone: bool,
    sounded: bool,
}

struct Voice {
    place: Place,
    key: String,
    floor: Floor,
    spoken: Box<dyn Fn(Spoken) + Send>,
    manner: Manner,
    connection: Option<Connection>,
    /// The turn that failed: its other pieces are let go of.
    failed: Option<u64>,
    current: Option<Current>,
    /// What was last told of it.
    works: bool,
}

impl Voice {
    /// It can't be counted on from now on.
    fn fails(&mut self) {
        if std::mem::take(&mut self.works) {
            (self.spoken)(Spoken::Works(false));
        }
    }

    fn run(mut self, told: &Receiver<Say>) {
        loop {
            let busy = self
                .connection
                .as_ref()
                .is_some_and(|connection| !connection.turns.is_empty());
            // With a turn under way, the socket is what is waited on.
            let say = if busy {
                match told.try_recv() {
                    Ok(say) => Some(say),
                    Err(TryRecvError::Empty) => None,
                    Err(TryRecvError::Disconnected) => return,
                }
            } else {
                match told.recv_timeout(Duration::from_secs(5)) {
                    Ok(say) => Some(say),
                    Err(RecvTimeoutError::Timeout) => {
                        if self
                            .connection
                            .as_ref()
                            .is_some_and(|connection| connection.used.elapsed() > KEPT)
                        {
                            self.connection = None;
                        }
                        // It is answered when it asks whether anyone is
                        // there, and seen to leave.
                        self.listen();
                        None
                    }
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            };
            if let Some(say) = say {
                self.told(say);
                continue;
            }
            if busy {
                self.listen();
            }
        }
    }

    fn told(&mut self, say: Say) {
        match say {
            Say::Soon => {
                if self.connection.is_none()
                    && let Err(why) = self.connect()
                {
                    log::warn!("elevenlabs: not connected ahead: {why:?}");
                    self.fails();
                }
            }
            Say::Rest => {}
            Say::Manner(manner) => {
                let same = manner.elevenlabs_voice == self.manner.elevenlabs_voice
                    && manner.elevenlabs_model == self.manner.elevenlabs_model
                    && manner.language == self.manner.language;
                self.manner = manner;
                if !same {
                    self.connection = None;
                }
            }
            Say::Piece { turn, text } => {
                if !self.floor.has(turn) || self.failed == Some(turn) {
                    return;
                }
                // Its fast models read figures no better.
                let text = super::as_said(&text, self.manner.language);
                if self.current.as_ref().is_none_or(|current| current.turn != turn) {
                    self.current = Some(Current {
                        turn,
                        pieces: Vec::new(),
                        ended: false,
                        left_alone: self.connection.is_some(),
                        sounded: false,
                    });
                }
                if let Some(current) = &mut self.current {
                    current.pieces.push(text.clone());
                }
                if let Err(why) = self.piece(turn, &text) {
                    self.broke(turn, why);
                }
            }
            Say::End { turn } => {
                if !self.floor.has(turn) || self.failed == Some(turn) {
                    return;
                }
                let begun = self
                    .connection
                    .as_ref()
                    .is_some_and(|connection| connection.turns.contains(&turn));
                if !begun {
                    // Nothing of it was said.
                    (self.spoken)(Spoken::Done { turn });
                    return;
                }
                if let Some(current) = &mut self.current {
                    current.ended = true;
                }
                if let Err(why) = self.close(turn) {
                    self.broke(turn, why);
                }
            }
        }
    }

    fn piece(&mut self, turn: u64, text: &str) -> Result<(), Failure> {
        if self.connection.is_none() {
            self.connect()?;
        }
        let begins = self
            .connection
            .as_mut()
            .is_some_and(|connection| connection.turns.insert(turn));
        if begins {
            self.write(&json!({
                "text": " ",
                "context_id": context(turn),
                "voice_settings": {
                    "stability": self.manner.stability.clamp(0.0, 1.0),
                    "similarity_boost": self.manner.similarity.clamp(0.0, 1.0),
                    "style": self.manner.style.clamp(0.0, 1.0),
                    // It takes time, for little that is heard.
                    "use_speaker_boost": false,
                    "speed": self.manner.speed.clamp(0.7, 1.2),
                },
            }))?;
        }
        // A piece is whole: it is said without waiting for the next.
        self.write(&json!({
            "text": format!("{text} "),
            "context_id": context(turn),
            "flush": true,
        }))
    }

    /// The turn has no other piece, or none that is still wanted.
    fn close(&mut self, turn: u64) -> Result<(), Failure> {
        self.write(&json!({ "context_id": context(turn), "close_context": true }))
    }

    fn connect(&mut self) -> Result<(), Failure> {
        if self.key.is_empty() {
            return Err(Failure::Key);
        }
        let voice = &self.manner.elevenlabs_voice;
        if voice.is_empty() || !voice.chars().all(|c| c.is_ascii_alphanumeric()) {
            return Err(Failure::Other("Choose a voice of ElevenLabs.".into()));
        }
        let model = &self.manner.elevenlabs_model;
        // Multilingual v2 finds the language itself, and refuses to be told.
        let language = if model == "eleven_multilingual_v2" {
            String::new()
        } else {
            format!("&language_code={}", self.manner.language.code())
        };
        let address = format!(
            "{}/v1/text-to-speech/{voice}/multi-stream-input?model_id={model}&output_format=pcm_{RATE}&inactivity_timeout=180&auto_mode=true{language}",
            self.place.socket
        );
        let mut request = address
            .into_client_request()
            .map_err(|_| Failure::Other("The voice's address can't be read.".into()))?;
        let mut key = HeaderValue::from_str(&self.key).map_err(|_| Failure::Key)?;
        key.set_sensitive(true);
        request.headers_mut().insert("xi-api-key", key);
        let stream = reach(&request).map_err(|error| {
            log::warn!("elevenlabs: couldn't be reached: {error}");
            Failure::Unreachable
        })?;
        let (socket, _) = tungstenite::client_tls(request, stream).map_err(|error| match error {
            HandshakeError::Failure(tungstenite::Error::Http(answer)) => {
                failure(answer.status().as_u16(), answer.body().as_deref())
            }
            error => {
                log::warn!("elevenlabs: couldn't connect: {error}");
                Failure::Unreachable
            }
        })?;
        let stream = match socket.get_ref() {
            MaybeTlsStream::Plain(stream) => Some(stream),
            MaybeTlsStream::NativeTls(stream) => Some(stream.get_ref()),
            _ => None,
        };
        if let Some(stream) = stream {
            stream
                .set_read_timeout(Some(GLANCE))
                .map_err(|_| Failure::Unreachable)?;
        }
        self.connection = Some(Connection {
            socket,
            turns: HashSet::new(),
            used: Instant::now(),
        });
        Ok(())
    }

    fn write(&mut self, message: &Value) -> Result<(), Failure> {
        let connection = self.connection.as_mut().ok_or(Failure::Unreachable)?;
        connection.used = Instant::now();
        connection
            .socket
            .send(Message::text(message.to_string()))
            .map_err(|error| {
                log::warn!("elevenlabs: couldn't write: {error}");
                Failure::Unreachable
            })
    }

    /// The connection let the turn down. One that had been left alone may
    /// have been gone for long: the turn is said again on another, once.
    fn broke(&mut self, turn: u64, why: Failure) {
        let again = self.current.as_mut().filter(|current| {
            current.turn == turn
                && why == Failure::Unreachable
                && current.left_alone
                && !current.sounded
        });
        let Some(current) = again else {
            return self.fail(turn, why);
        };
        current.left_alone = false;
        let (pieces, ended) = (current.pieces.clone(), current.ended);
        self.fails();
        log::info!("elevenlabs: the connection was gone, another is made");
        self.connection = None;
        let said = pieces
            .iter()
            .try_for_each(|piece| self.piece(turn, piece))
            .and_then(|()| if ended { self.close(turn) } else { Ok(()) });
        if let Err(why) = said {
            self.fail(turn, why);
        }
    }

    /// The turn can't be said: nor can the others on the connection.
    fn fail(&mut self, turn: u64, why: Failure) {
        self.failed = Some(turn);
        self.connection = None;
        self.fails();
        (self.spoken)(Spoken::Failed { turn, why });
    }

    /// Takes in what the connection has, for a moment.
    fn listen(&mut self) {
        // The turns that were cut are closed: what is left of them is not
        // made, and not paid for.
        let cut: Vec<u64> = self
            .connection
            .iter()
            .flat_map(|connection| &connection.turns)
            .copied()
            .filter(|turn| !self.floor.has(*turn))
            .collect();
        for turn in cut {
            let _ = self.close(turn);
            if let Some(connection) = &mut self.connection {
                connection.turns.remove(&turn);
            }
        }
        let Some(connection) = &mut self.connection else {
            return;
        };
        let read = connection.socket.read();
        let turn = connection.turns.iter().max().copied();
        match read {
            Ok(Message::Text(text)) => {
                connection.used = Instant::now();
                self.heard(text.as_str());
            }
            Ok(Message::Close(frame)) => {
                let reason = frame.map(|frame| frame.reason.to_string()).unwrap_or_default();
                log::warn!("elevenlabs: closed: {reason}");
                match turn {
                    // Said no more of: as good as gone.
                    Some(turn) if reason.is_empty() => self.broke(turn, Failure::Unreachable),
                    Some(turn) => self.fail(turn, failure(0, Some(reason.as_bytes()))),
                    None => self.connection = None,
                }
            }
            Ok(_) => {}
            Err(tungstenite::Error::Io(error))
                if matches!(
                    error.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) =>
            {
                let waited = connection.used.elapsed();
                if waited > LATE && self.current.as_ref().is_some_and(|current| !current.sounded) {
                    self.fails();
                }
                if let Some(turn) = turn
                    && waited > LONGEST_WAIT
                {
                    log::warn!("elevenlabs: nothing came");
                    self.fail(turn, Failure::Unreachable);
                }
            }
            Err(error) => {
                log::warn!("elevenlabs: couldn't read: {error}");
                match turn {
                    Some(turn) => self.broke(turn, Failure::Unreachable),
                    None => self.connection = None,
                }
            }
        }
    }

    fn heard(&mut self, text: &str) {
        let Ok(message) = serde_json::from_str::<Value>(text) else {
            return;
        };
        let turn = message
            .get("contextId")
            .and_then(Value::as_str)
            .and_then(turn_of);
        let Some(turn) = turn else {
            // Said of no turn: an error, of the one under way.
            if message.get("audio").is_none()
                && let Some(turn) = self
                    .connection
                    .as_ref()
                    .and_then(|connection| connection.turns.iter().max().copied())
                && (message.get("error").is_some() || message.get("detail").is_some())
            {
                self.fail(turn, failure(0, Some(text.as_bytes())));
            }
            return;
        };
        if let Some(sound) = message.get("audio").and_then(Value::as_str)
            && self.floor.has(turn)
            && let Ok(bytes) = STANDARD.decode(sound)
        {
            let samples: Vec<f32> = bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| f32::from(i16::from_le_bytes(*pair)) / 32_768.0)
                .collect();
            if !samples.is_empty() {
                if let Some(current) = &mut self.current {
                    current.sounded = true;
                }
                (self.spoken)(Spoken::Sound {
                    turn,
                    rate: RATE,
                    samples,
                });
            }
        }
        if message.get("isFinal").and_then(Value::as_bool) == Some(true) {
            let was_there = self
                .connection
                .as_mut()
                .is_some_and(|connection| connection.turns.remove(&turn));
            if was_there && self.floor.has(turn) {
                (self.spoken)(Spoken::Done { turn });
                if self.current.as_ref().is_some_and(|current| current.sounded) {
                    self.works = true;
                    (self.spoken)(Spoken::Works(true));
                }
            }
        }
    }
}

/// A stream to where `request` goes, that gives up on time.
fn reach(request: &Request) -> io::Result<TcpStream> {
    let uri = request.uri();
    let host = uri.host().unwrap_or_default().trim_matches(['[', ']']);
    let port = uri.port_u16().unwrap_or(match uri.scheme_str() {
        Some("ws") => 80,
        _ => 443,
    });
    let mut last = io::Error::from(io::ErrorKind::NotFound);
    for address in (host, port).to_socket_addrs()? {
        match TcpStream::connect_timeout(&address, CONNECTS_WITHIN) {
            Ok(stream) => {
                stream.set_nodelay(true)?;
                stream.set_read_timeout(Some(CONNECTS_WITHIN))?;
                stream.set_write_timeout(Some(CONNECTS_WITHIN))?;
                return Ok(stream);
            }
            Err(error) => last = error,
        }
    }
    Err(last)
}

/// The name a turn goes by on the connection.
fn context(turn: u64) -> String {
    format!("turn-{turn}")
}

fn turn_of(context: &str) -> Option<u64> {
    context.strip_prefix("turn-")?.parse().ok()
}

/// What an answer of `status` means, from what it says.
fn failure(status: u16, body: Option<&[u8]>) -> Failure {
    let text = String::from_utf8_lossy(body.unwrap_or_default()).into_owned();
    let said = |words: &[&str]| words.iter().any(|word| text.contains(word));
    if status == 401 || said(&["invalid_api_key", "missing_api_key", "authentication_error"]) {
        Failure::Key
    } else if status == 402 || said(&["insufficient_credits", "quota_exceeded", "payment_required"])
    {
        Failure::Credits
    } else {
        let message = serde_json::from_str::<Value>(&text)
            .ok()
            .and_then(|body| {
                ["/detail/message", "/message", "/detail", "/error"]
                    .iter()
                    .find_map(|at| body.pointer(at)?.as_str().map(str::to_string))
            })
            .unwrap_or_else(|| "ElevenLabs couldn't say this.".into());
        Failure::Other(message)
    }
}

/// A voice of the user's account.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offered {
    pub id: String,
    pub name: String,
    /// What it is: `cloned`, `professional`, `premade`, `generated`.
    pub category: String,
    /// Its accent, age and the like, as ElevenLabs says them.
    pub about: String,
    /// A recording of it.
    pub preview: Option<String>,
}

/// The voices of the account of `key`, the user's own first. Waits on the
/// network.
pub fn voices(place: &Place, key: &str) -> Result<Vec<Offered>, Failure> {
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(20))
        .build();
    let mut all = Vec::new();
    let mut next: Option<String> = None;
    // An account has a few hundred at the most.
    for _ in 0..20 {
        let mut request = agent
            .get(&format!("{}/v2/voices", place.web))
            .query("page_size", "100")
            .query("include_total_count", "false")
            .set("xi-api-key", key);
        if let Some(next) = &next {
            request = request.query("next_page_token", next);
        }
        let page: Value = match request.call() {
            Ok(answer) => answer
                .into_string()
                .ok()
                .and_then(|text| serde_json::from_str(&text).ok())
                .ok_or(Failure::Unreachable)?,
            Err(ureq::Error::Status(status, answer)) => {
                let body = answer.into_string().unwrap_or_default();
                return Err(failure(status, Some(body.as_bytes())));
            }
            Err(ureq::Error::Transport(_)) => return Err(Failure::Unreachable),
        };
        for voice in page["voices"].as_array().into_iter().flatten() {
            if let Some(voice) = offered(voice)
                && !all.contains(&voice)
            {
                all.push(voice);
            }
        }
        next = page["next_page_token"].as_str().map(str::to_string);
        if page["has_more"] != true || next.is_none() {
            break;
        }
    }
    all.sort_by_key(|voice| (voice.category == "premade", voice.name.to_lowercase()));
    Ok(all)
}

fn offered(voice: &Value) -> Option<Offered> {
    let labels = &voice["labels"];
    let about: Vec<&str> = ["gender", "age", "accent", "description"]
        .iter()
        .filter_map(|label| labels[*label].as_str())
        .collect();
    Some(Offered {
        id: voice["voice_id"].as_str()?.to_string(),
        name: voice["name"].as_str()?.to_string(),
        category: voice["category"].as_str().unwrap_or_default().to_string(),
        about: about.join(", "),
        preview: voice["preview_url"].as_str().map(str::to_string),
    })
}

#[cfg(test)]
mod tests;
