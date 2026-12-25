//! The Agent Client Protocol (agentclientprotocol.com), as it is spoken to
//! every agent. JSON-RPC 2.0, a message a line, the application the client
//! and the agent the server.
//!
//! What the application says, in order:
//!
//! - `initialize`, with protocol version 1, and no file system or terminal
//!   of the client's: the agent uses its own;
//! - `session/new`, in the folder the user works in, with the MCP servers
//!   the agent is given. Its instructions go with it to an agent that takes
//!   some, and before the first message to one that doesn't;
//! - `session/prompt` for each message;
//! - `_session/steering` for what the user says during a turn, to an agent
//!   that takes it: it reads it between two of its tools, and none is
//!   stopped;
//! - `session/cancel` when the user stops the turn;
//! - `session/fork`, once the conversation is long, to an agent that copies
//!   one and has a command to shorten it: the copy is made shorter while the
//!   first one answers, and the conversation goes on in it ([`spare`]).
//!
//! What the agent says that is used: `session/update` notifications (text
//! as it is written, its tools' calls and their ends, the compaction of what
//! it remembers, how much that is, the title it gives), its
//! `session/request_permission` requests, which the user answers, and the
//! end of each prompt with its stop reason. Anything else is let be, and a
//! request that isn't served is answered that it isn't there: a newer agent
//! may say more than this reads.
//!
//! Claude also goes on by itself, with no prompt, once a command that it left
//! to go on is over. That ends with a `usage_update` that has a cost.

use super::{
    AgentKind, Answer, Ask, ConfigOption, Event, Gate, Login, Message, OptionKind, Past, Question,
    Reading, Said, Setup,
    life::{Behind, Quiet},
    memory::Notes,
    spare::{self, Since, Spare, Stage},
};
use base64::{Engine as _, prelude::BASE64_STANDARD};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::PathBuf,
    time::{Duration, Instant, SystemTime},
};

/// The version of the protocol the chat speaks.
pub const PROTOCOL_VERSION: u64 = 1;
/// JSON-RPC's code for a method that isn't there.
const NO_SUCH_METHOD: i64 = -32601;
/// The protocol's code for a request refused until the user signs in.
const AUTH_REQUIRED: i64 = -32000;
/// The protocol's code for a session, or another thing, that isn't there.
const NOT_FOUND: i64 = -32002;
/// And for a limit of the user's account that is reached.
const QUOTA_EXCEEDED: i64 = -32003;

/// What the chat's requests to the agent were, by their id.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Asked {
    Initialize,
    NewSession,
    /// The session taken up again, and what a new one is started with when
    /// it can't be.
    Resumes(String, Value),
    Prompt,
    /// What the user said during a turn.
    Steer(String),
    SetOption,
    /// The session's model, as the older `session/set_model` sets it.
    SetModel(String),
    /// A copy of the session.
    Copy,
    /// An option of the copy's.
    CopySet,
    /// The copy, made shorter.
    Shorten,
    /// A session that isn't used any more, let go of.
    Close,
    /// One the user deleted.
    Delete,
}

/// The id the session's models are given when an agent lists them the
/// older way (`models` in `session/new`'s answer, set by
/// `session/set_model`), not as a config option.
pub const SESSION_MODEL: &str = "session-model";

/// How Claude's agent names, in the `_meta` of a tool's call, the compaction
/// it tells as one: to a client that doesn't say it takes compactions, and
/// before the protocol had them.
const COMPACT: &str = "compact";
/// How it names what it goes on for by itself: one of its commands is over.
const NOTIFIED: &str = "task-notification";
/// The command that has an agent shorten what it remembers.
const SHORTEN: &str = "compact";
/// How long Claude waits for a command before it lets it go on by itself. The
/// user takes about as long to say something: they are answered at once.
const ASIDE: Duration = Duration::from_secs(3);
/// The same for a tool of a server. Those of a browser often take a few
/// seconds, and what comes next needs what they found.
const SERVED_ASIDE: Duration = Duration::from_secs(5);
/// Before how it is to behave, for one that takes up a conversation it was
/// told otherwise in, or may have been: it keeps what it was started with.
const TOLD_AGAIN: &str = "How you are to behave in this conversation, which replaces all you were told of it before:\n";

/// The agent spoken to in the Agent Client Protocol.
pub struct Acp {
    kind: AgentKind,
    folder: PathBuf,
    /// The MCP servers it is given.
    servers: Vec<Value>,
    /// What Claude noted in the user's other sessions there.
    pub notes: Option<Notes>,
    /// What has it ask before its tools, when it has to.
    gate: Option<Gate>,
    /// How it is to behave, until it was told.
    instructions: Option<String>,
    /// That is all it is given.
    bare: bool,
    /// The same, kept with the conversation.
    behaves: String,
    next_id: u64,
    requests: Vec<(u64, Asked)>,
    /// The session, once the agent made it.
    session: Option<String>,
    /// The one to take up again.
    resumes: Option<Past>,
    /// The options still to be set before the agent is given a message.
    to_set: VecDeque<(String, String)>,
    /// The session is there, its options set.
    settled: bool,
    /// The messages written before the session was settled.
    waiting: Vec<Message>,
    /// The number of the prompt under way, to tell its text apart.
    turn: u64,
    /// The questions the agent asked that the user hasn't answered.
    pending: Vec<Value>,
    /// The turn under way was asked to stop: what it still asks is answered
    /// with that.
    stopping: bool,
    /// The session's options as the agent last gave them.
    options: Vec<ConfigOption>,
    /// The agent takes pictures.
    pictures: bool,
    /// It takes what the user says during a turn.
    steers: bool,
    /// What the tools called in this turn do, by their call: a request to
    /// use one doesn't say it again.
    kinds: HashMap<String, String>,
    /// The names of those tools, the same way.
    names: HashMap<String, String>,
    /// The compaction told as a tool's call, by its call.
    compacts: Option<String>,
    /// The last compaction that ended: what is still said of it is old.
    compacted: Option<String>,
    /// What the session was started with, for a copy to be too.
    started: Value,
    /// How it is to behave, when that was told with the first message: a
    /// shortened copy may have forgotten it.
    told: Option<String>,
    /// It couldn't go on from the conversation it was to take up.
    forgot: bool,
    /// The agent copies a session, and lets go of one.
    copies: bool,
    closes: bool,
    /// It deletes what it keeps of one.
    deletes: bool,
    /// What was said before in a conversation it doesn't have, for it to be told.
    before: Option<String>,
    /// It has a command that shortens what it remembers.
    shortens: bool,
    /// How much it remembers, of how much it can.
    used: Option<(u64, u64)>,
    /// How much it did at the first message, its instructions and tools.
    first: Option<u64>,
    /// When it was last asked something. By the clock, which goes on while the
    /// computer sleeps.
    asked: Option<SystemTime>,
    /// It took in something of what it was asked: the conversation can be
    /// taken up again.
    begun: bool,
    /// Its instructions aren't those it was started with.
    changed: bool,
    /// How much it must remember for a copy to be made, after one that came
    /// to nothing.
    after: u64,
    /// The copy the conversation is to go on in.
    spare: Option<Spare>,
    /// What was said last.
    last: Since,
    /// What the copy it goes on in is to be told with the next message.
    since: Option<String>,
    /// Since when it has given no sign, asked something.
    quiet: Quiet,
    /// The tools it uses now, by their call.
    uses: HashSet<String>,
    /// Its commands that go on by themselves.
    behind: Behind,
    /// It goes on by itself, with nothing asked: one of those is over.
    itself: bool,
    /// The message it writes, and the one it was cut off in while it went on by
    /// itself: what still comes of that one is let go of.
    message: String,
    dropped: Option<String>,
    /// What it says now begins another message, in the same turn.
    apart: bool,
    /// What the conversation cost, as it last said.
    cost: Option<Value>,
    /// When it was last given a message.
    prompted: Option<SystemTime>,
}

impl Acp {
    /// The agent of a conversation set up as `setup`.
    pub fn new(kind: AgentKind, setup: &Setup) -> Self {
        Self {
            kind,
            folder: setup.folder.clone(),
            servers: setup.servers.clone(),
            notes: None,
            gate: setup.gate.clone(),
            instructions: (!setup.instructions.is_empty()).then(|| setup.instructions.clone()),
            bare: setup.bare,
            behaves: setup.instructions.clone(),
            next_id: 0,
            requests: Vec::new(),
            session: None,
            resumes: setup.resumes.clone(),
            to_set: setup.options.iter().cloned().collect(),
            settled: false,
            waiting: Vec::new(),
            turn: 0,
            pending: Vec::new(),
            stopping: false,
            options: Vec::new(),
            pictures: false,
            steers: false,
            kinds: HashMap::new(),
            names: HashMap::new(),
            compacts: None,
            compacted: None,
            started: Value::Null,
            told: None,
            forgot: false,
            copies: false,
            closes: false,
            deletes: false,
            before: (!setup.before.is_empty()).then(|| setup.before.clone()),
            shortens: false,
            used: None,
            first: None,
            asked: None,
            begun: false,
            changed: false,
            after: 0,
            spare: None,
            last: Since::default(),
            since: None,
            quiet: Quiet::default(),
            uses: HashSet::new(),
            behind: Behind::default(),
            itself: false,
            message: String::new(),
            dropped: None,
            apart: false,
            cost: None,
            prompted: None,
        }
    }

    pub fn sees(&self) -> bool {
        self.pictures
    }

    fn request(&mut self, asked: Asked, method: &str, params: Value) -> String {
        let id = self.next_id;
        self.next_id += 1;
        self.requests.push((id, asked));
        json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }).to_string()
    }

    fn send_prompt(&mut self, message: Message) -> String {
        let Some(session) = self.session.clone() else {
            return String::new();
        };
        self.turn += 1;
        self.stopping = false;
        self.itself = false;
        self.uses.clear();
        self.message.clear();
        self.quiet.owes(Instant::now());
        self.kinds.clear();
        self.names.clear();
        self.last = self.last.end();
        self.asked = Some(SystemTime::now());
        self.prompted = self.asked;
        let said = if message.said.is_empty() { &message.text } else { &message.said };
        self.note(|since| since.asks(said));
        let mut prompt = Vec::new();
        if let Some(instructions) = self.instructions.take() {
            prompt.push(json!({ "type": "text", "text": instructions }));
            self.told = Some(instructions);
        }
        if let Some(since) = self.since.take() {
            prompt.push(json!({ "type": "text", "text": since }));
        }
        prompt.push(json!({ "type": "text", "text": message.text }));
        if let Some(picture) = message.picture.filter(|_| self.pictures) {
            prompt.push(json!({
                "type": "image",
                "mimeType": "image/jpeg",
                "data": BASE64_STANDARD.encode(picture),
            }));
        }
        self.request(
            Asked::Prompt,
            "session/prompt",
            json!({ "sessionId": session, "prompt": prompt }),
        )
    }

    /// Sets the next option to be, one at a time: what one offers may hang
    /// on another, as a model's efforts do. Once there is none, the agent is
    /// ready, and given what waited.
    fn settle(&mut self) -> Reading {
        if self.settled {
            return Reading::default();
        }
        while let Some((id, value)) = self.to_set.pop_front() {
            let offered = self.options.iter().any(|option| {
                option.id == id
                    && option.current != value
                    && option.choices.iter().any(|(choice, _)| *choice == value)
            });
            if offered {
                return Reading {
                    events: Vec::new(),
                    replies: self.option_lines(&id, &value),
                };
            }
        }
        self.settled = true;
        let waiting = std::mem::take(&mut self.waiting);
        Reading {
            events: vec![Event::Ready],
            replies: waiting
                .into_iter()
                .map(|message| self.send_prompt(message))
                .collect(),
        }
    }

    /// Whether the agent works on a message.
    pub fn under_way(&self) -> bool {
        self.requests
            .iter()
            .any(|(_, asked)| *asked == Asked::Prompt)
    }

    /// The turn ends badly, for `why`.
    fn failed(why: String) -> Event {
        Event::Said(Said::Ended {
            failed: true,
            text: why,
            cost_usd: None,
        })
    }

    /// Why a request failed, as the user reads it: a sign-in to make, or
    /// what the agent said.
    fn why(&self, error: &Value) -> String {
        let code = error.get("code").and_then(Value::as_i64);
        let message = error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default();
        // Said by what carries the message, and nothing of it.
        let message = message.trim().trim_start_matches("Internal error: ");
        let lower = message.to_lowercase();
        let name = self.kind.name();
        let limit = code == Some(QUOTA_EXCEEDED)
            || lower.contains("usage limit")
            || lower.contains("hit your") && lower.contains("limit");
        if limit {
            // It tells when it can be used again.
            if message.is_empty() || lower == "quota exceeded" {
                format!("{name} reached your usage limit.")
            } else {
                format!("{name} reached your usage limit: {message}")
            }
        } else if code == Some(AUTH_REQUIRED)
            || lower.contains("auth")
            || lower.contains("login")
            || lower.contains("log in")
            || lower.contains("sign in")
        {
            self.kind.signed_out()
        } else if message.is_empty() {
            format!("{name} couldn't answer.")
        } else {
            format!("{name} couldn't answer: {message}")
        }
    }

    /// Whether `error`, of a message, says that the agent has the conversation
    /// no more. Claude's adapter outlives Claude, and says so each time.
    fn is_lost(error: &Value) -> bool {
        let why = text_of(error.get("message")).to_lowercase();
        let missing = error.get("code").and_then(Value::as_i64) == Some(NOT_FOUND);
        missing && why.contains("session") || why.contains("start a new session")
    }

    /// What an answer to one of the chat's requests says.
    fn answered(&mut self, id: u64, line: &Value) -> Reading {
        let Some(at) = self.requests.iter().position(|(of, _)| *of == id) else {
            return Reading::default();
        };
        let (_, asked) = self.requests.remove(at);
        // Cut off, it still owes the sign it didn't give.
        if asked == Asked::Prompt && !self.stopping {
            self.signs();
        }
        if let Some(error) = line.get("error") {
            if asked == Asked::Prompt && Self::is_lost(error) {
                log::warn!("agents: {} lost the conversation: {}", self.kind.name(), text_of(error.get("message")));
                return Reading {
                    events: vec![Event::Lost],
                    replies: Vec::new(),
                };
            }
            let why = match asked {
                Asked::Steer(said) => {
                    log::warn!("agents: {} couldn't be told during its turn", self.kind.name());
                    return Reading {
                        events: vec![Event::TooLate(said)],
                        replies: Vec::new(),
                    };
                }
                Asked::Resumes(_, params) => {
                    log::warn!(
                        "agents: {} couldn't take up the conversation: {}",
                        self.kind.name(),
                        error.get("message").and_then(Value::as_str).unwrap_or("")
                    );
                    self.begins(params.get("systemPrompt").is_some());
                    // Told what was said, it goes on with it all the same.
                    self.forgot = self.before.is_none();
                    self.since = self.before.take();
                    return Reading {
                        events: Vec::new(),
                        replies: vec![self.request(Asked::NewSession, "session/new", params)],
                    };
                }
                Asked::Initialize => format!(
                    "{} couldn't start: {}",
                    self.kind.name(),
                    error
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("it gave no reason.")
                ),
                Asked::NewSession | Asked::Prompt => self.why(error),
                // The conversation goes on as it was.
                Asked::Copy | Asked::CopySet | Asked::Shorten => {
                    let why = error.get("message").and_then(Value::as_str).unwrap_or("");
                    return Reading {
                        events: Vec::new(),
                        replies: self.drops_spare(why),
                    };
                }
                Asked::Close => return Reading::default(),
                Asked::Delete => {
                    let why = error.get("message").and_then(Value::as_str).unwrap_or("");
                    log::warn!("agents: {} couldn't delete a conversation: {why}", self.kind.name());
                    return Reading::default();
                }
                // The option stays as it was, which the chat still shows.
                // The options stay as they were: said again, for what
                // showed the change to take it back.
                Asked::SetOption | Asked::SetModel(_) => {
                    log::warn!(
                        "agents: {} refused an option: {}",
                        self.kind.name(),
                        error.get("message").and_then(Value::as_str).unwrap_or("")
                    );
                    let mut reading = self.settle();
                    reading
                        .events
                        .push(Event::Options(self.options.clone()));
                    return reading;
                }
            };
            self.waiting.clear();
            return Reading {
                events: vec![Self::failed(why)],
                replies: Vec::new(),
            };
        }
        let result = line.get("result").unwrap_or(&Value::Null);
        match asked {
            Asked::Initialize => {
                let version = result.get("protocolVersion").and_then(Value::as_u64);
                if version != Some(PROTOCOL_VERSION) {
                    self.waiting.clear();
                    return Reading {
                        events: vec![Self::failed(format!(
                            "{} speaks another version of the Agent Client Protocol. Update it, or this application.",
                            self.kind.name()
                        ))],
                        replies: Vec::new(),
                    };
                }
                self.pictures = result
                    .pointer("/agentCapabilities/promptCapabilities/image")
                    .and_then(Value::as_bool)
                    .unwrap_or_default();
                self.steers = result
                    .pointer("/_meta/steering/supported")
                    .and_then(Value::as_bool)
                    .unwrap_or_default();
                let can = |what: &str| {
                    result
                        .pointer("/agentCapabilities/sessionCapabilities")
                        .and_then(|sessions| sessions.get(what))
                        .is_some_and(|can| !can.is_null())
                };
                (self.copies, self.closes, self.deletes) = (can("fork"), can("close"), can("delete"));
                let mut params = json!({
                    "cwd": self.folder,
                    "mcpServers": self.servers,
                });
                if self.kind == AgentKind::ClaudeCode {
                    // A user may have every session of theirs followed from
                    // Claude's own applications: these, and their copies,
                    // would fill the list there. Forbidden rather than not
                    // asked for, the agent would tell of it in its answers.
                    //
                    // And it adds to its own notes on the user, though nobody
                    // asked for it: they have one place where they read,
                    // correct and empty what is remembered of them. Those
                    // there are already are told below.
                    let mut apart = json!({ "remoteControlAtStartup": false, "autoMemoryEnabled": false });
                    if let Some(notes) = &self.notes {
                        apart["permissions"] = notes.rules();
                    }
                    if let Some(gate) = &self.gate {
                        apart["hooks"] = gate.hooks();
                    }
                    params["_meta"] = json!({ "claudeCode": { "options": { "settings": apart } } });
                    let options = &mut params["_meta"]["claudeCode"]["options"];
                    if !self.bare {
                        // What the user says is read between two tools: one
                        // that lasts goes on by itself, and the agent is told
                        // once it is over.
                        options["env"] = json!({
                            "CLAUDE_CODE_AUTO_BACKGROUND_TIMEOUT_MS": ASIDE.as_millis().to_string(),
                            // The tools of the servers do so only with the
                            // second of these.
                            "CLAUDE_CODE_MCP_AUTO_BACKGROUND_MS": SERVED_ASIDE.as_millis().to_string(),
                            "CLAUDE_AUTO_BACKGROUND_TASKS": "1",
                        });
                    }
                    if self.bare {
                        options["tools"] = json!([]);
                        options["skills"] = json!([]);
                        // Nor what the user wrote for it to read, nor their
                        // own servers, which would be started for nothing.
                        options["env"] = json!({ "CLAUDE_CODE_DISABLE_CLAUDE_MDS": "1" });
                        options["strictMcpConfig"] = json!(true);
                        options["settingSources"] = json!(["user"]);
                        // Nobody takes it up again.
                        options["persistSession"] = json!(false);
                    }
                }
                // Added to the agent's own: replaced, it would forget how
                // to use its tools. Unless it has none.
                if can("systemPrompt") {
                    let notes = self.notes.as_ref().map(Notes::told);
                    let told: Vec<String> = self.instructions.take().into_iter().chain(notes).collect();
                    if !told.is_empty() {
                        params["systemPrompt"] = json!({
                            "mode": if self.bare { "override" } else { "append" },
                            "content": [{ "type": "text", "text": told.join("\n\n") }],
                        });
                    }
                }
                self.started = params.clone();
                let logins = logins_of(result.get("authMethods"));
                self.forgot = self.resumes.is_some() && !can("resume") && self.before.is_none();
                let asks = match self.resumes.take().filter(|_| can("resume")) {
                    Some(past) => {
                        let new = params.clone();
                        let session = past.session.clone();
                        params["sessionId"] = json!(session);
                        self.takes_up(past);
                        self.request(Asked::Resumes(session, new), "session/resume", params)
                    }
                    None => {
                        self.since = self.before.take();
                        self.request(Asked::NewSession, "session/new", params)
                    }
                };
                Reading {
                    events: if logins.is_empty() {
                        Vec::new()
                    } else {
                        vec![Event::Logins(logins)]
                    },
                    replies: vec![asks],
                }
            }
            Asked::Resumes(session, _) => {
                log::info!(
                    "agents: {} took up the conversation, {} tokens, last asked {:?} ago",
                    self.kind.name(),
                    self.used.map_or(0, |(used, _)| used),
                    self.asked.and_then(|asked| asked.elapsed().ok()).unwrap_or_default()
                );
                self.session = Some(session);
                self.settle_with(session_options(result))
            }
            Asked::NewSession => {
                let Some(session) = result.get("sessionId").and_then(Value::as_str) else {
                    self.waiting.clear();
                    return Reading {
                        events: vec![Self::failed(format!(
                            "{} didn't start a conversation.",
                            self.kind.name()
                        ))],
                        replies: Vec::new(),
                    };
                };
                self.session = Some(session.to_string());
                let mut reading = self.settle_with(session_options(result));
                if std::mem::take(&mut self.forgot) {
                    reading.events.insert(0, Event::Forgot);
                }
                reading
            }
            Asked::Steer(said) => {
                let taken = result.get("outcome").and_then(Value::as_str) == Some("injected");
                Reading {
                    events: if taken { Vec::new() } else { vec![Event::TooLate(said)] },
                    replies: Vec::new(),
                }
            }
            Asked::SetOption => self.settle_with(options_of(result.get("configOptions"))),
            Asked::Copy => Reading {
                events: Vec::new(),
                replies: self.copied(result),
            },
            Asked::CopySet => {
                if let (Some(spare), Some(options)) =
                    (&mut self.spare, options_of(result.get("configOptions")))
                {
                    spare.options = options;
                }
                Reading {
                    events: Vec::new(),
                    replies: self.shorten(),
                }
            }
            Asked::Shorten => Reading {
                events: Vec::new(),
                replies: self.shortened(),
            },
            Asked::Close | Asked::Delete => Reading::default(),
            Asked::SetModel(model) => {
                let mut options = self.options.clone();
                if let Some(option) = options.iter_mut().find(|option| option.id == SESSION_MODEL) {
                    option.current = model;
                }
                self.settle_with(Some(options))
            }
            Asked::Prompt => {
                self.pending.clear();
                self.begun = true;
                let reason = result
                    .get("stopReason")
                    .and_then(Value::as_str)
                    .unwrap_or("end_turn");
                let name = self.kind.name();
                let (failed, text) = match reason {
                    "max_tokens" => (true, format!("{name} reached its limit and stopped.")),
                    "max_turn_requests" => {
                        (true, format!("{name} took too many steps and stopped."))
                    }
                    "refusal" => (true, format!("{name} declined to answer this.")),
                    // The end of a turn, or of one the user stopped.
                    _ => (false, String::new()),
                };
                Reading {
                    events: vec![Event::Said(Said::Ended {
                        failed,
                        text,
                        cost_usd: None,
                    })],
                    replies: Vec::new(),
                }
            }
        }
    }

    /// Takes in the options the agent gave, and goes on settling.
    fn settle_with(&mut self, options: Option<Vec<ConfigOption>>) -> Reading {
        if let Some(options) = &options {
            self.options.clone_from(options);
        }
        let mut reading = self.settle();
        reading.events.extend(options.map(Event::Options));
        reading
    }

    /// Goes on from `past`, if the agent has it.
    fn takes_up(&mut self, past: Past) {
        self.changed = past.changed || past.behaves != self.behaves;
        if self.changed && !self.behaves.is_empty() {
            self.instructions = Some(format!("{TOLD_AGAIN}{}", self.behaves));
        }
        // All of it counts as said, when that isn't known.
        (self.used, self.first, self.after) = (past.used, past.first.or(Some(0)), past.after);
        (self.asked, self.since, self.begun) = (past.asked, past.since, true);
    }

    /// It has nothing to go on from: it is told how to behave, unless it was
    /// `told` as it starts.
    fn begins(&mut self, told: bool) {
        self.instructions = (!told && !self.behaves.is_empty()).then(|| self.behaves.clone());
        (self.used, self.first, self.after) = (None, None, 0);
        (self.asked, self.since) = (None, None);
        (self.begun, self.changed) = (false, false);
    }

    /// The conversation as it is, to be taken up again by another program.
    /// `None` before anything was said in it.
    pub fn past(&self) -> Option<Past> {
        let session = self.session.clone().filter(|_| self.begun)?;
        Some(Past {
            session,
            behaves: self.behaves.clone(),
            changed: self.changed,
            used: self.used,
            first: self.first,
            // A copy that was being made comes to nothing.
            after: match (&self.spare, self.used) {
                (Some(_), Some((used, _))) => spare::again(used),
                _ => self.after,
            },
            asked: self.asked,
            since: self.since.clone(),
        })
    }

    /// Notes what was said, for a copy to be told.
    fn note(&mut self, said: impl Fn(&mut Since)) {
        said(&mut self.last);
        if let Some(spare) = &mut self.spare {
            said(&mut spare.since);
        }
    }

    /// The lines that go on with the copy the agent made.
    fn copied(&mut self, result: &Value) -> Vec<String> {
        let session = result.get("sessionId").and_then(Value::as_str);
        let Some(spare) = &mut self.spare else {
            // It was let go of meanwhile.
            return session.map(|session| self.lets_go(session.into())).unwrap_or_default();
        };
        let Some(session) = session else {
            return self.drops_spare("it made no copy");
        };
        spare.session = Some(session.into());
        spare.options = session_options(result).unwrap_or_default();
        spare.stage = Stage::Setting;
        self.shorten()
    }

    /// The lines that have the copy made shorter, once its options are the
    /// first one's.
    fn shorten(&mut self) -> Vec<String> {
        let Some(spare) = self.spare.as_mut().filter(|spare| spare.stage == Stage::Setting) else {
            return Vec::new();
        };
        let Some(session) = spare.session.clone() else {
            return Vec::new();
        };
        let differs = spare.differs(&self.options);
        if let Some((id, value)) = differs.into_iter().find(|(id, _)| id != SESSION_MODEL) {
            // Not asked for again if it isn't set.
            spare.options.retain(|option| option.id != id);
            return vec![self.request(
                Asked::CopySet,
                "session/set_config_option",
                json!({ "sessionId": session, "configId": id, "value": value }),
            )];
        }
        spare.stage = Stage::Shortening;
        vec![self.request(
            Asked::Shorten,
            "session/prompt",
            json!({ "sessionId": session, "prompt": [{ "type": "text", "text": format!("/{SHORTEN}") }] }),
        )]
    }

    /// The copy is done being made shorter: the lines that let go of one
    /// that isn't.
    fn shortened(&mut self) -> Vec<String> {
        match &mut self.spare {
            Some(spare) if spare.shorter => {
                spare.stage = Stage::Ready;
                Vec::new()
            }
            Some(_) => self.drops_spare("it wasn't made shorter"),
            None => Vec::new(),
        }
    }

    /// Lets go of the copy, for `why`: the lines that say so. Another is made
    /// once there is more to remember.
    fn drops_spare(&mut self, why: &str) -> Vec<String> {
        let Some(spare) = self.spare.take() else {
            return Vec::new();
        };
        log::warn!("agents: {} has no shorter copy of the conversation: {why}", self.kind.name());
        self.after = spare::again(self.used.map_or(0, |(used, _)| used));
        spare.session.map(|session| self.lets_go(session)).unwrap_or_default()
    }

    /// The lines that let go of a copy nothing was ever said in: it is of no
    /// use to anyone.
    fn lets_go(&mut self, copy: String) -> Vec<String> {
        if self.deletes { self.forget(copy) } else { self.close(copy) }
    }

    /// The lines that have the agent delete what it keeps of `session`, if it
    /// can: none otherwise.
    pub fn forget(&mut self, session: String) -> Vec<String> {
        if !self.deletes || self.session.as_ref() == Some(&session) {
            return Vec::new();
        }
        vec![self.request(Asked::Delete, "session/delete", json!({ "sessionId": session }))]
    }

    /// The ids of the conversation, and of its copy.
    pub fn sessions(&self) -> Vec<String> {
        self.session.iter().chain(self.spare.iter().filter_map(|spare| spare.session.as_ref())).cloned().collect()
    }

    fn close(&mut self, session: String) -> Vec<String> {
        if !self.closes {
            return Vec::new();
        }
        vec![self.request(Asked::Close, "session/close", json!({ "sessionId": session }))]
    }

    /// Whether a copy may be made as it is, of a conversation that is long, or
    /// that will be once the user left it: `since` it was last asked something,
    /// or whenever that is.
    fn wants_spare(&self, since: Option<Duration>) -> bool {
        self.copies
            && self.shortens
            && self.spare.is_none()
            && self.used.is_some_and(|(used, size)| {
                used >= self.after
                    && (spare::is_long(used, size) && since.is_none_or(|since| spare::is_calm(since, used, size))
                        || spare::is_long_away(used, size, self.first.unwrap_or_default())
                            && since.is_none_or(spare::is_away))
            })
    }

    /// Whether the conversation is to be made shorter once the user was away
    /// for a while: [`Acp::tidy`] is to be called now and then.
    pub fn awaits(&self) -> bool {
        self.settled && self.wants_spare(None)
    }

    /// How long it has given no sign for, that owes one: it was asked
    /// something, or its last tool is done. `None` for an agent that says
    /// nothing while it thinks.
    pub fn quiet(&self, now: Instant) -> Option<Duration> {
        self.quiet.lasts(now).filter(|_| self.kind == AgentKind::ClaudeCode)
    }

    /// Whether it left something to go on by itself: that ends with it.
    pub fn is_busy_behind(&self) -> bool {
        self.behind.goes(SystemTime::now())
    }

    /// The same, of what it left since it was last asked something.
    pub fn left_behind(&self) -> bool {
        self.prompted.is_some_and(|from| self.behind.goes_since(from, SystemTime::now()))
    }

    /// Whether one that it sent still waits for the answer to `question`.
    pub fn waits_for(&self, question: &Question) -> bool {
        self.behind.waits_for(&question.id)
    }

    pub fn tidy(&mut self, busy: bool) -> (bool, Vec<String>) {
        self.tidy_at(busy, SystemTime::now())
    }

    /// Goes on in the copy, if it is ready. Or has one made, once the
    /// conversation is long, or the user left it, unless `busy`. To be called
    /// while nothing is asked of the agent: whether it goes on in the copy,
    /// which knows what was said and none of the screens, and the lines to
    /// write.
    pub fn tidy_at(&mut self, busy: bool, now: SystemTime) -> (bool, Vec<String>) {
        // Its commands that go on are of this session: a copy knows nothing of
        // them.
        if !self.settled || self.under_way() || self.itself || self.behind.goes(now) {
            return (false, Vec::new());
        }
        if self.spare.as_ref().is_some_and(Spare::is_old) {
            return (false, self.drops_spare("too much was said since"));
        }
        if self.spare.as_ref().is_some_and(|spare| spare.stage == Stage::Ready) {
            return (true, self.goes_over());
        }
        // Never asked anything, it is calm enough.
        let since = self.asked.map_or(spare::CALM, |asked| now.duration_since(asked).unwrap_or_default());
        let wanted = !busy && self.wants_spare(Some(since));
        let Some(session) = self.session.clone().filter(|_| wanted) else {
            return (false, Vec::new());
        };
        log::info!(
            "agents: {} makes a shorter copy of the conversation, {} tokens, last asked {since:?} ago",
            self.kind.name(),
            self.used.map_or(0, |(used, _)| used)
        );
        let mut params = self.started.clone();
        params["sessionId"] = json!(session);
        if self.kind == AgentKind::ClaudeCode {
            // The copy's own record begins at its summary: all that was said
            // before is in the first one's, which stays.
            params["_meta"]["claudeCode"]["options"]["env"]["CLAUDE_CODE_TRANSCRIPT_LOCAL_GC"] = json!("1");
        }
        self.spare = Some(Spare::new(&self.last));
        (false, vec![self.request(Asked::Copy, "session/fork", params)])
    }

    /// The conversation goes on in the copy: the lines that let go of the
    /// first one, and set what was changed there since.
    fn goes_over(&mut self) -> Vec<String> {
        let Some(mut spare) = self.spare.take() else {
            return Vec::new();
        };
        let Some(session) = spare.session.take() else {
            return Vec::new();
        };
        let before = self.used.map_or(0, |(used, _)| used);
        let size = self.used.map_or(0, |(_, size)| size);
        let used = spare.used.unwrap_or_default();
        log::info!(
            "agents: {} goes on in a shorter copy, {session}: {before} tokens before, {used} after",
            self.kind.name()
        );
        self.used = Some((used, size));
        self.first = None;
        // One that isn't much shorter would be copied again at once.
        self.after = if spare::is_long(used, size) { spare::again(used) } else { 0 };
        let mut lines = self
            .session
            .replace(session)
            .map(|first| self.close(first))
            .unwrap_or_default();
        self.pending.clear();
        (self.compacts, self.compacted) = (None, None);
        self.instructions = self.told.take();
        for (id, value) in spare.differs(&self.options) {
            lines.extend(self.option_lines(&id, &value));
        }
        self.since = spare.told();
        lines
    }

    /// Takes in what is said of the copy, or of a session let go of.
    fn aside(&mut self, session: &str, update: &Value) {
        if self.behind.knows(session) {
            match update.get("sessionUpdate").and_then(Value::as_str) {
                // What it asks for next is told by its kind.
                Some("tool_call" | "tool_call_update") => {
                    self.keep_kind(&text_of(update.get("toolCallId")), update);
                }
                // It sends others too.
                Some("subagent_update") => {
                    self.sent(update);
                }
                _ => {}
            }
            return;
        }
        let Some(spare) = self
            .spare
            .as_mut()
            .filter(|spare| spare.session.as_deref() == Some(session))
        else {
            return;
        };
        match update.get("sessionUpdate").and_then(Value::as_str) {
            Some("compaction_update") => {
                spare.shorter |= update.get("status").and_then(Value::as_str) == Some("completed");
            }
            Some("usage_update") => spare.used = update.get("used").and_then(Value::as_u64),
            _ => {}
        }
    }

    fn keep_kind(&mut self, call: &str, update: &Value) {
        if let Some(kind) = update.get("kind").and_then(Value::as_str) {
            self.kinds.insert(call.to_string(), kind.to_string());
        }
        if let Some(name) = update.pointer("/_meta/claudeCode/toolName").and_then(Value::as_str) {
            self.names.insert(call.to_string(), name.to_string());
        }
    }

    /// Whether `update`, of a tool's call, is of a compaction.
    fn is_compaction(&self, update: &Value) -> bool {
        let named = update
            .pointer("/_meta/claudeCode/toolName")
            .and_then(Value::as_str);
        let id = update.get("toolCallId").and_then(Value::as_str);
        named == Some(COMPACT) || id.is_some() && id == self.compacts.as_deref()
    }

    /// Takes in how far the compaction `id` is: whether it goes on. One that
    /// begins says nothing else when `begins`.
    fn compaction(&mut self, id: &str, update: &Value, begins: bool) -> Vec<Event> {
        let status = update.get("status").and_then(Value::as_str);
        let goes = match status {
            Some("in_progress" | "pending") => true,
            // Completed, failed, cancelled, or a word a newer agent has for
            // one that is no longer under way.
            Some(_) => false,
            // Only more of what is known of it.
            None if !begins || self.compacted.as_deref() == Some(id) => return Vec::new(),
            None => true,
        };
        if !goes {
            if status == Some("failed") {
                let why = text_of(update.get("error"));
                log::warn!("agents: {} couldn't compact: {why}", self.kind.name());
            }
            self.compacts = None;
            self.compacted = Some(id.to_string());
        }
        vec![Event::Compacting(goes)]
    }

    /// Takes in that the agent gives a sign.
    fn signs(&mut self) {
        if let Some(lasted) = self.quiet.sign(Instant::now()) {
            log::info!("agents: {} gives its first sign after {lasted:.1?}", self.kind.name());
        }
    }

    /// Takes in what `update` tells of the life of the agent: whether it
    /// works, on what it was asked or by itself. `None` when it is of nothing any
    /// more, and otherwise what it comes to before anything else.
    fn lives(&mut self, update: &Value) -> Option<Vec<Event>> {
        let mut events = Vec::new();
        let kind = update.get("sessionUpdate").and_then(Value::as_str);
        // What one it sent does isn't what it does itself.
        let sent = update.pointer("/_meta/claudeCode/parentToolUseId").is_some_and(|of| !of.is_null());
        if sent {
            return Some(Vec::new());
        }
        let call = text_of(update.get("toolCallId"));
        let mut begins = false;
        match kind {
            Some("agent_message_chunk") => {
                let message = text_of(update.get("messageId"));
                if !message.is_empty() && self.dropped.as_ref() == Some(&message) {
                    return None;
                }
                let answers = self.under_way() || self.itself;
                self.apart = answers && !message.is_empty() && !self.message.is_empty() && message != self.message;
                self.message = message;
                begins = !text_of(update.pointer("/content/text")).trim().is_empty();
                self.signs();
                events = self.goes_past_sent();
            }
            Some("tool_call" | "tool_call_update") if self.is_compaction(update) => self.signs(),
            Some("tool_call") => {
                begins = true;
                self.signs();
                events = self.goes_past_sent();
                self.uses.insert(call);
            }
            Some("subagent_update") => {
                let sent = text_of(update.get("sessionId"));
                match self.sent(update) {
                    Some(true) => {
                        begins = true;
                        self.signs();
                        events = self.goes_past_sent();
                        let title = text_of(update.get("title"));
                        events.push(Event::Said(Said::ToolCalled { id: sent.clone(), name: title, input: json!({}) }));
                        self.uses.insert(sent);
                    }
                    Some(false) if self.uses.remove(&sent) => {
                        let why = update.pointer("/state/stopReason").and_then(Value::as_str);
                        let failed = matches!(why, Some("error" | "cancelled"));
                        events.push(Event::Said(Said::ToolAnswered { id: sent, failed, text: String::new() }));
                        if self.uses.is_empty() && self.under_way() {
                            self.quiet.owes(Instant::now());
                        }
                    }
                    _ => {}
                }
            }
            Some("tool_call_update") => {
                let came = update.pointer("/_meta/claudeCode/toolResponse");
                let goes_on = came.is_some_and(|came| {
                    came.get("backgroundTaskId").is_some_and(Value::is_string)
                        || came.get("status").and_then(Value::as_str) == Some("async_launched")
                });
                if goes_on {
                    self.behind.begins(SystemTime::now());
                }
                if tool_ended(&call, update).is_some() && self.uses.remove(&call) && self.uses.is_empty() && self.under_way() {
                    self.quiet.owes(Instant::now());
                }
            }
            Some("agent_thought_chunk" | "compaction_update" | "compaction_summary_chunk") => self.signs(),
            Some("usage_update") => {
                // Told again as it was, it is of a request that was stopped.
                let used = update.get("used").and_then(Value::as_u64);
                if used.is_some() && used != self.used.map(|(used, _)| used) {
                    self.signs();
                }
                let cost = update.get("cost").filter(|cost| !cost.is_null());
                let over = cost.is_some();
                // One that cost nothing more says nothing: it comes before the
                // one that does, and after what one it sent came back with.
                let new = over && cost != self.cost.as_ref();
                if new && update.pointer("/_meta/_claude~1origin/kind").and_then(Value::as_str) == Some(NOTIFIED) {
                    self.behind.ends();
                }
                self.cost = cost.cloned().or(self.cost.take());
                if over && !self.under_way() && std::mem::take(&mut self.itself) {
                    return Some(vec![Event::Said(Said::Ended { failed: false, text: String::new(), cost_usd: None })]);
                }
            }
            _ => {}
        }
        let itself = begins && self.kind == AgentKind::ClaudeCode && self.settled && !self.under_way() && !self.itself;
        if itself {
            log::info!("agents: {} goes on by itself", self.kind.name());
            (self.itself, self.stopping) = (true, false);
            self.turn += 1;
        }
        Some(itself.then_some(Event::ByItself).into_iter().chain(events).collect())
    }

    /// Takes in how one that it sent is: whether it begins, or is done.
    fn sent(&mut self, update: &Value) -> Option<bool> {
        let session = text_of(update.get("sessionId"));
        match update.pointer("/state/state").and_then(Value::as_str)? {
            "running" | "requires_action" => self.behind.sends(&session, SystemTime::now()).then_some(true),
            _ => {
                self.behind.returns(&session);
                Some(false)
            }
        }
    }

    /// It goes on while those it sent still work: it doesn't wait for them, and
    /// nothing else does.
    fn goes_past_sent(&mut self) -> Vec<Event> {
        let (sent, uses): (HashSet<_>, _) =
            std::mem::take(&mut self.uses).into_iter().partition(|call| self.behind.knows(call));
        self.uses = uses;
        sent.into_iter()
            .map(|id| Event::Said(Said::ToolAnswered { id, failed: false, text: String::new() }))
            .collect()
    }

    /// Takes in what a `session/update` says, and what it comes to.
    fn told_of(&mut self, update: &Value) -> Reading {
        let Some(mut events) = self.lives(update) else {
            return Reading::default();
        };
        events.extend(self.update(update));
        self.begun |= self.under_way() && events.iter().any(|event| matches!(event, Event::Said(_)));
        // It is being shortened where it is: the copy comes too late.
        let late = events.contains(&Event::Compacting(true));
        Reading {
            replies: if late { self.drops_spare("it is made shorter itself") } else { Vec::new() },
            events,
        }
    }

    /// What a `session/update` says.
    fn update(&mut self, update: &Value) -> Vec<Event> {
        let kind = update.get("sessionUpdate").and_then(Value::as_str);
        let compacts = self.is_compaction(update);
        match kind {
            Some("agent_message_chunk") => {
                let text = text_of(update.pointer("/content/text"));
                self.note(|since| since.says(&text));
            }
            Some("tool_call") if !compacts => {
                let tool = tool_name(update);
                self.note(|since| since.uses(&tool));
            }
            _ => {}
        }
        let said = match kind {
            Some(kind @ ("compaction_update" | "compaction_summary_chunk")) => {
                let id = text_of(update.get("compactionId"));
                // A summary may be the first thing said of one.
                return self.compaction(&id, update, kind == "compaction_summary_chunk");
            }
            Some(kind @ ("tool_call" | "tool_call_update")) if self.is_compaction(update) => {
                let id = text_of(update.get("toolCallId"));
                self.compacts = Some(id.clone());
                return self.compaction(&id, update, kind == "tool_call");
            }
            Some("agent_message_chunk") => {
                let content = update.get("content").unwrap_or(&Value::Null);
                let text = match content.get("type").and_then(Value::as_str) {
                    Some("text") => text_of(content.get("text")),
                    _ => String::new(),
                };
                if text.is_empty() {
                    return Vec::new();
                }
                // Two messages in a row are two paragraphs.
                let text = if std::mem::take(&mut self.apart) { format!("\n\n{text}") } else { text };
                vec![Said::Text {
                    message: format!("acp-{}", self.turn),
                    text,
                }]
            }
            Some("tool_call") => {
                let id = text_of(update.get("toolCallId"));
                self.keep_kind(&id, update);
                let mut said = vec![Said::ToolCalled {
                    id: id.clone(),
                    name: tool_name(update),
                    input: update.get("rawInput").cloned().unwrap_or_else(|| json!({})),
                }];
                said.extend(tool_ended(&id, update));
                said
            }
            Some("tool_call_update") => {
                let id = text_of(update.get("toolCallId"));
                self.keep_kind(&id, update);
                let title = text_of(update.get("title"));
                let named = (!title.trim().is_empty()).then(|| Said::ToolNamed {
                    id: id.clone(),
                    name: title.trim().to_string(),
                });
                named.into_iter().chain(tool_ended(&id, update)).collect()
            }
            Some("notice") => {
                // What follows its title may be an address of the user's.
                let title = text_of(update.get("title"));
                match update.get("severity").and_then(Value::as_str) {
                    Some("info") => log::info!("agents: {}: {title}", self.kind.name()),
                    _ => log::warn!("agents: {}: {title}", self.kind.name()),
                }
                Vec::new()
            }
            Some("usage_update") => {
                let count = |of: &str| update.get(of).and_then(Value::as_u64);
                self.used = count("used").zip(count("size")).or(self.used);
                if self.under_way() {
                    // It is told as each of its requests begins.
                    self.asked = Some(SystemTime::now());
                    self.begun = true;
                    self.first = self.first.or(self.used.map(|(used, _)| used));
                }
                Vec::new()
            }
            Some("available_commands_update") => {
                let commands = update.get("availableCommands").and_then(Value::as_array);
                self.shortens = commands.into_iter().flatten().any(|command| {
                    command.get("name").and_then(Value::as_str) == Some(SHORTEN)
                });
                Vec::new()
            }
            Some("session_info_update") => {
                let title = text_of(update.get("title"));
                return (!title.trim().is_empty()).then_some(Event::Titled(title)).into_iter().collect();
            }
            Some("config_option_update") => {
                return options_of(update.get("configOptions"))
                    .map(Event::Options)
                    .into_iter()
                    .collect();
            }
            // Its thinking, its plan and modes: not shown yet.
            _ => Vec::new(),
        };
        said.into_iter().map(Event::Said).collect()
    }
}

impl Acp {
    /// The lines written as the program starts, before any message.
    pub fn open(&mut self) -> Vec<String> {
        let params = json!({
            "protocolVersion": PROTOCOL_VERSION,
            "clientCapabilities": {
                "fs": { "readTextFile": false, "writeTextFile": false },
                "terminal": false,
                // It tells when it compacts, and always how that ended. And what
                // its program has to say it tells apart from its own words, which
                // are read out.
                "session": { "compaction": {}, "notices": {} },
                // A turn is over while those it sent still work, and stopping
                // one doesn't stop them.
                "subagents": {},
                // The application runs a sign-in in a terminal of the system's,
                // for the agents that say which.
                "auth": { "terminal": true },
            },
            "clientInfo": { "name": "aloud", "title": "Aloud", "version": env!("CARGO_PKG_VERSION") },
        });
        vec![self.request(Asked::Initialize, "initialize", params)]
    }

    /// The lines that give the agent the user's message, once the session
    /// is settled: until then it waits.
    pub fn prompt(&mut self, message: Message) -> Vec<String> {
        if !self.settled {
            self.waiting.push(message);
            return Vec::new();
        }
        vec![self.send_prompt(message)]
    }

    /// The lines that give the agent what the user `said` during its turn, as
    /// it is `told`, without stopping anything. `None` when it can't be: it
    /// takes none, or has no turn under way.
    pub fn steer(&mut self, told: String, said: String) -> Option<Vec<String>> {
        let session = self.session.clone()?;
        if self.itself && !self.under_way() {
            // It was asked nothing: this is, and it reads it as soon.
            return Some(vec![self.send_prompt(Message { text: told, said, picture: None })]);
        }
        if !self.steers || !self.under_way() {
            return None;
        }
        self.note(|since| since.asks(&said));
        let params = json!({
            "sessionId": session,
            "prompt": [{ "type": "text", "text": told }],
            // Its turn may end first: it is then given as any other message.
            "_meta": { "steering": { "idleBehavior": "promptRequired" } },
        });
        Some(vec![self.request(Asked::Steer(said), "_session/steering", params)])
    }

    /// The lines that ask the agent to stop the turn under way, keeping
    /// the conversation.
    pub fn interrupt(&mut self) -> Vec<String> {
        self.waiting.clear();
        let Some(session) = self.session.clone() else {
            return Vec::new();
        };
        // The questions left unanswered are cancelled with the turn, as the
        // protocol asks.
        let mut lines: Vec<String> = self
            .pending
            .drain(..)
            .map(|id| withdrawn(&id))
            .collect();
        self.stopping = self.under_way() || self.itself;
        if std::mem::take(&mut self.itself) {
            self.dropped = Some(std::mem::take(&mut self.message)).filter(|message| !message.is_empty());
        }
        if let Some(lasted) = self.quiet.cut(Instant::now()) {
            log::info!("agents: {} is cut off before it gave a sign, after {lasted:.1?}", self.kind.name());
        }
        lines.push(
            json!({ "jsonrpc": "2.0", "method": "session/cancel", "params": { "sessionId": session } })
                .to_string(),
        );
        lines
    }

    /// Reads a line the agent wrote.
    pub fn read(&mut self, line: &str) -> Reading {
        let reading = self.read_line(line);
        if let Some(options) = reading.events.iter().rev().find_map(|event| match event {
            Event::Options(options) => Some(options.clone()),
            _ => None,
        }) {
            self.options = options;
        }
        reading
    }

    fn read_line(&mut self, line: &str) -> Reading {
        let Ok(line) = serde_json::from_str::<Value>(line.trim()) else {
            return Reading::default();
        };
        let method = line.get("method").and_then(Value::as_str);
        let id = line.get("id").filter(|id| !id.is_null());
        let of = line.pointer("/params/sessionId").and_then(Value::as_str);
        let sent = of.filter(|of| self.behind.knows(of));
        match (method, id) {
            // An answer to one of the chat's requests.
            (None, Some(id)) => match id.as_u64() {
                Some(id) => self.answered(id, &line),
                None => Reading::default(),
            },
            (Some("session/update"), None) => {
                let update = line.pointer("/params/update").unwrap_or(&Value::Null);
                match (of, &self.session) {
                    (Some(of), Some(session)) if of != session => {
                        self.aside(of, update);
                        Reading::default()
                    }
                    _ => self.told_of(update),
                }
            }
            (Some("session/request_permission"), Some(id))
                if sent.is_none()
                    && (self.stopping
                        || of.is_some_and(|of| self.session.as_deref().is_some_and(|session| of != session))) =>
            {
                // It crossed the user's stop. Or the copy asks, that has
                // nothing to do but be shorter.
                Reading {
                    events: Vec::new(),
                    replies: vec![withdrawn(id)],
                }
            }
            (Some("session/request_permission"), Some(id)) => {
                let params = line.get("params").unwrap_or(&Value::Null);
                let call = params.get("toolCall").unwrap_or(&Value::Null);
                let options = params
                    .get("options")
                    .and_then(Value::as_array)
                    .map(|options| {
                        options
                            .iter()
                            .filter_map(|option| {
                                let id = option.get("optionId")?.as_str()?.to_string();
                                let kind = match option.get("kind")?.as_str()? {
                                    "allow_once" => OptionKind::AllowOnce,
                                    "allow_always" => OptionKind::AllowAlways,
                                    "reject_once" => OptionKind::RejectOnce,
                                    "reject_always" => OptionKind::RejectAlways,
                                    _ => return None,
                                };
                                Some((id, kind))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let question = Question {
                    id: id.clone(),
                    options,
                };
                let title = text_of(call.get("title"));
                self.keep_kind(&text_of(call.get("toolCallId")), call);
                let ask = Ask {
                    name: self
                        .names
                        .get(&text_of(call.get("toolCallId")))
                        .cloned()
                        .unwrap_or_default(),
                    kind: self
                        .kinds
                        .get(&text_of(call.get("toolCallId")))
                        .cloned()
                        .unwrap_or_default(),
                    tool: if title.trim().is_empty() {
                        "a tool".to_string()
                    } else {
                        title.trim().chars().take(200).collect()
                    },
                    input: call.get("rawInput").cloned().unwrap_or(Value::Null),
                };
                let event = if let Some(sent) = sent {
                    self.behind.asks(sent, id.clone());
                    Event::AskedBehind(question, ask)
                } else {
                    self.pending.push(id.clone());
                    Event::Asked(question, ask)
                };
                Reading { events: vec![event], replies: Vec::new() }
            }
            // A request the chat doesn't serve: the file system and the
            // terminal it said it hasn't, and what a newer agent asks.
            (Some(_), Some(id)) => Reading {
                events: Vec::new(),
                replies: vec![
                    json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "error": { "code": NO_SUCH_METHOD, "message": "This client doesn't offer this." },
                    })
                    .to_string(),
                ],
            },
            _ => Reading::default(),
        }
    }

    /// The lines that set the session's option `id` to `value`: it is set
    /// with the others while the session is being settled.
    pub fn set_option(&mut self, id: &str, value: &str) -> Vec<String> {
        if !self.settled {
            self.to_set.push_back((id.to_string(), value.to_string()));
            return Vec::new();
        }
        self.option_lines(id, value)
    }

    fn option_lines(&mut self, id: &str, value: &str) -> Vec<String> {
        let Some(session) = self.session.clone() else {
            return Vec::new();
        };
        if id == SESSION_MODEL {
            return vec![self.request(
                Asked::SetModel(value.to_string()),
                "session/set_model",
                json!({ "sessionId": session, "modelId": value }),
            )];
        }
        vec![self.request(
            Asked::SetOption,
            "session/set_config_option",
            json!({ "sessionId": session, "configId": id, "value": value }),
        )]
    }

    /// The lines that give the agent the user's answer to `question`.
    pub fn answer(&mut self, question: &Question, answer: Answer) -> Vec<String> {
        if let Some(at) = self.pending.iter().position(|id| *id == question.id) {
            self.pending.remove(at);
        } else if !self.behind.answered(&question.id) {
            // Asked of a turn that was stopped since: answered then.
            return Vec::new();
        }
        let wanted: &[OptionKind] = match answer {
            Answer::Allow => &[OptionKind::AllowOnce, OptionKind::AllowAlways],
            Answer::AlwaysAllow => &[OptionKind::AllowAlways, OptionKind::AllowOnce],
            Answer::Deny => &[OptionKind::RejectOnce, OptionKind::RejectAlways],
        };
        match wanted.iter().find_map(|wanted| question.option(*wanted)) {
            Some(option) => vec![selected(&question.id, option)],
            // Nothing to deny with: the question is withdrawn.
            None => vec![withdrawn(&question.id)],
        }
    }
}

/// The sign-ins in `value`, the agent's `authMethods`, that run in a
/// terminal: the agent's own program, with their arguments.
fn logins_of(value: Option<&Value>) -> Vec<Login> {
    value
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|method| method.get("type").and_then(Value::as_str) == Some("terminal"))
        .filter_map(|method| {
            Some(Login {
                id: method.get("id")?.as_str()?.to_string(),
                name: text_of(method.get("name")),
                arguments: method
                    .get("args")
                    .and_then(Value::as_array)
                    .map(|args| {
                        args.iter()
                            .filter_map(Value::as_str)
                            .map(str::to_string)
                            .collect()
                    })
                    .unwrap_or_default(),
            })
        })
        .collect()
}

/// The options `session/new` answered with: its config options, and its
/// models when it lists them the older way, as one more.
fn session_options(result: &Value) -> Option<Vec<ConfigOption>> {
    let mut options = options_of(result.get("configOptions")).unwrap_or_default();
    let has_models = options
        .iter()
        .any(|option| option.category.as_deref() == Some("model"));
    if !has_models
        && let Some(models) = result.get("models")
        && let Some(available) = models.get("availableModels").and_then(Value::as_array)
    {
        let choices: Vec<(String, String)> = available
            .iter()
            .filter_map(|model| {
                let id = model.get("modelId")?.as_str()?.to_string();
                let name = model
                    .get("name")
                    .and_then(Value::as_str)
                    .filter(|name| !name.is_empty())
                    .map_or_else(|| id.clone(), str::to_string);
                Some((id, name))
            })
            .collect();
        if !choices.is_empty() {
            options.push(ConfigOption {
                id: SESSION_MODEL.to_string(),
                name: "Model".to_string(),
                category: Some("model".to_string()),
                current: text_of(models.get("currentModelId")),
                choices,
            });
        }
    }
    (!options.is_empty() || result.get("configOptions").is_some()).then_some(options)
}

/// The session's options in `value`, as the protocol lists them: each a
/// select of values, flat or in groups. `None` when the agent gave none.
fn options_of(value: Option<&Value>) -> Option<Vec<ConfigOption>> {
    let options = value?.as_array()?;
    Some(
        options
            .iter()
            .filter_map(|option| {
                if option.get("type").and_then(Value::as_str) != Some("select") {
                    return None;
                }
                let mut choices = Vec::new();
                for choice in option.get("options")?.as_array()? {
                    match choice.get("options").and_then(Value::as_array) {
                        // A group: its values, by their own names.
                        Some(grouped) => choices.extend(grouped.iter().filter_map(choice_of)),
                        None => choices.extend(choice_of(choice)),
                    }
                }
                Some(ConfigOption {
                    id: option.get("id")?.as_str()?.to_string(),
                    name: text_of(option.get("name")),
                    category: option
                        .get("category")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    current: text_of(option.get("currentValue")),
                    choices,
                })
            })
            .collect(),
    )
}

fn choice_of(choice: &Value) -> Option<(String, String)> {
    let value = choice.get("value")?.as_str()?.to_string();
    let name = choice
        .get("name")
        .and_then(Value::as_str)
        .filter(|name| !name.is_empty())
        .map_or_else(|| value.clone(), str::to_string);
    Some((value, name))
}

/// The answer to the request `id` that picks the option `option`.
fn selected(id: &Value, option: &str) -> String {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": { "outcome": { "outcome": "selected", "optionId": option } },
    })
    .to_string()
}

/// The answer to the request `id` when it has none.
fn withdrawn(id: &Value) -> String {
    json!({ "jsonrpc": "2.0", "id": id, "result": { "outcome": { "outcome": "cancelled" } } })
        .to_string()
}

fn text_of(value: Option<&Value>) -> String {
    value
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The name a tool call is shown by: the title the agent gave, or its name.
fn tool_name(call: &Value) -> String {
    let title = text_of(call.get("title"));
    let name = if title.trim().is_empty() {
        text_of(call.get("name"))
    } else {
        title
    };
    name.trim().to_string()
}

/// The end of a tool's call, when `update` says it ended: done or failed,
/// with the text of what it gave.
fn tool_ended(id: &str, update: &Value) -> Option<Said> {
    let failed = match update.get("status").and_then(Value::as_str)? {
        "completed" => false,
        "failed" => true,
        _ => return None,
    };
    let mut text: Vec<String> = update
        .get("content")
        .and_then(Value::as_array)
        .map(|content| {
            content
                .iter()
                .filter_map(|item| match item.get("type")?.as_str()? {
                    "content" => {
                        let block = item.get("content")?;
                        match block.get("type")?.as_str()? {
                            "text" => block.get("text")?.as_str().map(str::to_string),
                            "image" => Some("[a picture]".to_string()),
                            _ => None,
                        }
                    }
                    "diff" => item
                        .get("path")
                        .and_then(Value::as_str)
                        .map(|path| format!("Changed {path}")),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default();
    if text.is_empty()
        && let Some(output) = update.get("rawOutput").filter(|output| !output.is_null())
    {
        text.push(match output.as_str() {
            Some(output) => output.to_string(),
            None => output.to_string(),
        });
    }
    Some(Said::ToolAnswered {
        id: id.to_string(),
        failed,
        text: text.join("\n"),
    })
}
