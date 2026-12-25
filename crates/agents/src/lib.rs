//! The coding agents the user already runs: Claude and Codex through their
//! adapters, Gemini CLI, opencode.
//!
//! Every agent is spoken to the same way, in the Agent Client Protocol
//! ([`acp`]): an [`AgentKind`] says only where its program is found and
//! how it is started. The protocol is sans-IO: it says which lines to
//! write and reads the lines the agent writes back. A [`Session`] puts it
//! together with the program, run by a [`process::Runner`]: the
//! application's runs the real program, and the tests here a fake agent
//! that answers as the real ones do.

pub mod acp;
mod gate;
pub mod install;
mod life;
mod memory;
pub mod process;
mod proxy;
pub mod registry;
pub mod said;
pub mod sign_in;
mod spare;
pub mod user_path;

use futures::channel::mpsc;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    ffi::OsString,
    io,
    path::{Path, PathBuf},
    sync::OnceLock,
    time::{Duration, Instant, SystemTime},
};

pub use gate::Gate;
pub use process::{Heard, Launch, Process, Runner, System};
pub use said::Said;

/// Where the application installs agents, once it said so.
static INSTALLED_IN: OnceLock<PathBuf> = OnceLock::new();

/// Says where the application installs agents, for [`AgentKind::find`] to
/// look there first. The first answer is kept.
pub fn installed_in(root: PathBuf) {
    let _ = INSTALLED_IN.set(root);
}

/// An agent asks whether a tool may run: what it is called, and what it is
/// given.
#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    pub tool: String,
    pub input: Value,
    /// What it does, as the protocol names it: `read`, `edit`, `delete`,
    /// `move`, `search`, `execute`, `think`, `fetch`. Empty when the agent
    /// doesn't say.
    pub kind: String,
    /// The tool's own name, as `Bash` or `mcp__mail__send`. Empty when the
    /// agent doesn't say.
    pub name: String,
}

/// What the agent is given at once.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Message {
    pub text: String,
    /// A picture in JPEG, for an agent that takes some.
    pub picture: Option<Vec<u8>>,
    /// What is worth keeping of it later: what the user said, without the
    /// screen they said it before. All of it when empty.
    pub said: String,
}

impl From<&str> for Message {
    fn from(text: &str) -> Self {
        Self {
            text: text.into(),
            ..Self::default()
        }
    }
}

/// A coding agent the chat can run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AgentKind {
    ClaudeCode,
    Gemini,
    OpenCode,
    Codex,
}

impl AgentKind {
    /// Every agent, in the order the chat picks one when the user chose
    /// none: Claude Code first, as before there was a choice.
    pub const ALL: [AgentKind; 4] = [
        AgentKind::ClaudeCode,
        AgentKind::Gemini,
        AgentKind::OpenCode,
        AgentKind::Codex,
    ];

    /// How the settings name it.
    pub fn id(self) -> &'static str {
        match self {
            AgentKind::ClaudeCode => "claude-code",
            AgentKind::Gemini => "gemini",
            AgentKind::OpenCode => "opencode",
            AgentKind::Codex => "codex",
        }
    }

    /// The agent the settings name `id`.
    pub fn of(id: &str) -> Option<AgentKind> {
        Self::ALL.into_iter().find(|kind| kind.id() == id)
    }

    /// Its name, as the user knows it.
    pub fn name(self) -> &'static str {
        match self {
            AgentKind::ClaudeCode => "Claude",
            AgentKind::Gemini => "Gemini CLI",
            AgentKind::OpenCode => "opencode",
            AgentKind::Codex => "Codex",
        }
    }

    /// The arguments its program speaks the protocol with.
    pub fn arguments(self) -> &'static [&'static str] {
        match self {
            AgentKind::Gemini => &["--acp"],
            AgentKind::OpenCode => &["acp"],
            // Claude Code and Codex speak it through their adapters,
            // programs of their own (npm's @agentclientprotocol/
            // claude-agent-acp and codex-acp) that speak nothing else.
            AgentKind::ClaudeCode | AgentKind::Codex => &[],
        }
    }

    /// The names of its program, the first found taken.
    fn programs(self) -> &'static [&'static str] {
        match (self, cfg!(windows)) {
            (AgentKind::ClaudeCode, false) => &["claude-agent-acp"],
            (AgentKind::ClaudeCode, true) => &["claude-agent-acp.cmd", "claude-agent-acp.exe"],
            (AgentKind::Gemini, false) => &["gemini"],
            (AgentKind::Gemini, true) => &["gemini.cmd", "gemini.exe"],
            (AgentKind::OpenCode, false) => &["opencode"],
            (AgentKind::OpenCode, true) => &["opencode.exe", "opencode.cmd"],
            (AgentKind::Codex, false) => &["codex-acp"],
            (AgentKind::Codex, true) => &["codex-acp.exe", "codex-acp.cmd"],
        }
    }

    /// Where its program is, when it is installed.
    /// The one the application installed comes first (see [`install`]), then
    /// the user's own, found where its installers put it.
    pub fn find(self) -> Option<PathBuf> {
        if let Some(installed) = self.installed_here() {
            return Some(installed.program);
        }
        let mut also = Vec::new();
        if let Some(home) = process::home() {
            also.push(home.join(".local").join("bin"));
            match self {
                AgentKind::OpenCode => also.push(home.join(".opencode").join("bin")),
                AgentKind::Codex | AgentKind::Gemini => {
                    also.push(home.join(".cargo").join("bin"));
                }
                _ => {}
            }
        }
        if cfg!(windows)
            && let Some(app_data) = std::env::var_os("APPDATA")
        {
            also.push(PathBuf::from(app_data).join("npm"));
        }
        process::find_program(self.programs(), &also)
    }

    /// The agent as the application installed it, when it did.
    fn installed_here(self) -> Option<install::Installed> {
        INSTALLED_IN
            .get()
            .and_then(|root| install::installed(self, root))
    }

    /// The arguments and the environment its program at `program` runs
    /// with: the registry's, for the one the application installed.
    fn run_with(self, program: &Path) -> (Vec<OsString>, Vec<(String, OsString)>) {
        match self.installed_here() {
            Some(installed) if installed.program == program => (
                installed.arguments.into_iter().map(Into::into).collect(),
                installed
                    .environment
                    .into_iter()
                    .map(|(name, value)| (name, value.into()))
                    .collect(),
            ),
            _ => (
                self.arguments().iter().map(Into::into).collect(),
                Vec::new(),
            ),
        }
    }

    /// What installing it takes, said before it is installed.
    pub fn install_note(self) -> &'static str {
        match self {
            // The registry has them as npm packages alone, and Claude's for
            // Windows.
            AgentKind::Gemini | AgentKind::Codex => "Requires Node.js",
            AgentKind::ClaudeCode if cfg!(windows) => "Requires Node.js",
            _ => "",
        }
    }

    /// Whether the application can run its sign-in from its program.
    pub fn signs_in(self) -> bool {
        self != AgentKind::Codex
    }

    /// What the chat says when the agent answers that no one is signed in.
    pub fn signed_out(self) -> String {
        let line = match self {
            AgentKind::ClaudeCode => "claude",
            AgentKind::Gemini => "gemini",
            AgentKind::OpenCode => "opencode auth login",
            AgentKind::Codex => "codex login",
        };
        if self.signs_in() {
            format!("{} isn't signed in. Sign in, then try again.", self.name())
        } else {
            format!(
                "{} isn't signed in. Run `{line}` in a terminal, then try again.",
                self.name()
            )
        }
    }

    /// How its program at `program` is run for a conversation set up as
    /// `setup`.
    pub fn launch(self, program: &Path, setup: &Setup) -> Launch {
        let (arguments, environment) = self.run_with(program);
        Launch {
            program: program.to_path_buf(),
            arguments,
            environment,
            folder: setup.folder.clone(),
        }
    }
}

/// The agents installed on this computer, in the order of [`AgentKind::ALL`].
pub fn installed() -> Vec<(AgentKind, PathBuf)> {
    AgentKind::ALL
        .into_iter()
        .filter_map(|kind| kind.find().map(|program| (kind, program)))
        .collect()
}

/// What the agent is given for a conversation.
#[derive(Clone, Debug, Default)]
pub struct Setup {
    /// The folder it works in.
    pub folder: PathBuf,
    /// How it is to behave, besides its own instructions.
    pub instructions: String,
    /// The MCP servers it is given, as the protocol writes them.
    pub servers: Vec<Value>,
    /// The session's options to set, in order, each with its value. They
    /// are set before the agent is given anything.
    pub options: Vec<(String, String)>,
    /// The conversation to take up again. A new one is started when it can't
    /// be.
    pub resumes: Option<Past>,
    /// It only writes: the instructions given are all it has, and its tools
    /// aren't there, where the agent can do without. What it reads before each
    /// answer is a tenth of what it is otherwise.
    pub bare: bool,
    /// What was said before, told with the first message of a new one: this
    /// agent wasn't there, or remembers none of it.
    pub before: String,
    /// Has it ask before its tools, when it has to.
    pub gate: Option<Gate>,
}

/// A conversation to take up again: which one, and what is to be known of it
/// that the agent doesn't tell then. None of its words are written with it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Past {
    /// The id the agent gave it.
    pub session: String,
    /// How the agent was told to behave, and whether that was changed since it
    /// was started.
    behaves: String,
    changed: bool,
    /// How much it remembers, of how much it can, and how much it did at the
    /// first message.
    used: Option<(u64, u64)>,
    first: Option<u64>,
    /// How much it must remember to be made shorter.
    after: u64,
    /// When it was last asked something.
    asked: Option<SystemTime>,
    /// What it is to be told with the next message.
    #[serde(skip)]
    since: Option<String>,
}

impl Past {
    /// The agent was told since to behave in another way.
    pub fn behaves_otherwise(&mut self) {
        self.changed = true;
    }
}

impl From<String> for Past {
    fn from(session: String) -> Self {
        Self { session, ..Self::default() }
    }
}

/// What the user is asked by the agent itself, through its protocol: the
/// request to answer, and the answers it takes.
#[derive(Clone, Debug, PartialEq)]
pub struct Question {
    /// The request's id, as the agent gave it.
    pub id: Value,
    /// The answers it offers, by their id, and their kind.
    pub options: Vec<(String, OptionKind)>,
}

impl Question {
    /// Whether the agent offers to stop asking for this.
    pub fn offers_always(&self) -> bool {
        self.options
            .iter()
            .any(|(_, kind)| *kind == OptionKind::AllowAlways)
    }

    /// The id of the answer of kind `kind`, when it is offered.
    pub fn option(&self, kind: OptionKind) -> Option<&str> {
        self.options
            .iter()
            .find(|(_, offered)| *offered == kind)
            .map(|(id, _)| id.as_str())
    }
}

/// What an answer the agent offers does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OptionKind {
    AllowOnce,
    AllowAlways,
    RejectOnce,
    RejectAlways,
}

/// The user's answer to a question.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Deny,
    Allow,
    /// Allow it, and this kind of thing again in this conversation.
    AlwaysAllow,
}

/// A choice the agent offers for its session, such as its model or how
/// hard it thinks, by its id, as the protocol's session config options
/// give it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigOption {
    pub id: String,
    pub name: String,
    /// What it is about: `model`, `thought_level` (its effort), `mode`, or
    /// another the agent names.
    pub category: Option<String>,
    /// The value chosen now.
    pub current: String,
    /// The values it takes, each with its name.
    pub choices: Vec<(String, String)>,
}

/// What the chat takes from an agent's line.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Said(Said),
    /// The agent asks the user, through its protocol.
    Asked(Question, Ask),
    /// One that the agent sent, which works by itself, asks the user. It waits
    /// for the answer whatever becomes of the turn.
    AskedBehind(Question, Ask),
    /// The choices the agent offers for the session, as they stand now.
    Options(Vec<ConfigOption>),
    /// The ways the agent says it is signed in to, in a terminal.
    Logins(Vec<Login>),
    /// The agent shortens what it remembers of the conversation, which it
    /// does by itself once it is long, or is done with it. It answers
    /// nothing meanwhile, and stopped, it has it all to do again.
    Compacting(bool),
    /// What the user said during a turn, that the agent didn't take: the turn
    /// was over. It is to be given as another message.
    TooLate(String),
    /// The session is there, its options set: the agent is signed in.
    Ready,
    /// It has the conversation no more, and answers nothing in it: another
    /// program of its own can take it up.
    Lost,
    /// The conversation it was to take up couldn't be: this is another.
    Forgot,
    /// The title it gives to the conversation, by itself.
    Titled(String),
    /// It goes on with nothing asked: a command that it left to go on is over.
    /// What it says and does then comes next, and ends as any turn does.
    ByItself,
}

/// A sign-in the agent offers, run in a terminal: its own program with
/// these arguments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Login {
    pub id: String,
    pub name: String,
    pub arguments: Vec<String>,
}

/// What a line of the agent's comes to: what the chat shows of it, and the
/// lines that answer it.
#[derive(Debug, Default, PartialEq)]
pub struct Reading {
    pub events: Vec<Event>,
    pub replies: Vec<String>,
}

/// A coding agent running for one conversation.
pub struct Session {
    kind: AgentKind,
    process: Box<dyn Process>,
    protocol: acp::Acp,
}

impl Session {
    /// Starts `kind`'s program at `program` for a conversation set up as `setup`:
    /// what it says is heard on the receiver, to be given to
    /// [`Session::heard`].
    pub fn start(
        runner: &dyn Runner,
        kind: AgentKind,
        program: &Path,
        setup: &Setup,
    ) -> Result<(Self, mpsc::UnboundedReceiver<Heard>), String> {
        let (process, heard) = runner
            .start(&kind.launch(program, setup))
            .map_err(|error| format!("{} couldn't be started: {error}", kind.name()))?;
        let mut protocol = acp::Acp::new(kind, setup);
        // One that only writes has nothing to read them with.
        if kind == AgentKind::ClaudeCode && !setup.bare {
            protocol.notes = runner.memory().and_then(|claude| memory::Notes::of(&setup.folder, &claude));
        }
        let mut session = Self { kind, process, protocol };
        let opening = session.protocol.open();
        session
            .write(&opening)
            .map_err(|error| format!("{} couldn't be started: {error}", kind.name()))?;
        Ok((session, heard))
    }

    pub fn kind(&self) -> AgentKind {
        self.kind
    }

    fn write(&mut self, lines: &[String]) -> io::Result<()> {
        for line in lines {
            self.process.send(line)?;
        }
        Ok(())
    }

    /// Whether the agent takes pictures, once it is ready.
    pub fn sees(&self) -> bool {
        self.protocol.sees()
    }

    /// Gives the agent the user's message.
    pub fn send(&mut self, message: Message) -> io::Result<()> {
        let lines = self.protocol.prompt(message);
        self.write(&lines)
    }

    /// Gives the agent what the user `said` during its turn, as it is `told`:
    /// it goes on, and reads it between two of its tools. Whether it can be.
    pub fn steer(&mut self, told: String, said: String) -> io::Result<bool> {
        match self.protocol.steer(told, said) {
            Some(lines) => self.write(&lines).map(|()| true),
            None => Ok(false),
        }
    }

    /// Keeps the conversation short enough for the user never to wait for it
    /// to be made so. To be called while nothing is asked of the agent, and
    /// `busy` while something is about to be. Whether it went on in a
    /// shorter copy: the agent knows what was said, and nothing of the
    /// screens it was given.
    pub fn tidy(&mut self, busy: bool) -> io::Result<bool> {
        let (over, lines) = self.protocol.tidy(busy);
        self.write(&lines).map(|()| over)
    }

    /// Whether it is to be made shorter once the user was away for a while:
    /// [`Session::tidy`] is then to be called now and then, by the clock.
    pub fn awaits(&self) -> bool {
        self.protocol.awaits()
    }

    /// How long the agent has given no sign for, that owes one: what it is
    /// asked may never be answered.
    pub fn quiet(&self) -> Option<Duration> {
        self.protocol.quiet(Instant::now())
    }

    /// Whether it left something to go on by itself: that ends with its
    /// program.
    pub fn is_busy_behind(&self) -> bool {
        self.protocol.is_busy_behind()
    }

    /// The same, of what it left since it was last asked something.
    pub fn left_behind(&self) -> bool {
        self.protocol.left_behind()
    }

    /// Whether one that it sent still waits for the answer to `question`.
    pub fn waits_for(&self, question: &Question) -> bool {
        self.protocol.waits_for(question)
    }

    /// The conversation as it is, for another program of the agent's to take
    /// it up. `None` before anything was said in it.
    pub fn past(&self) -> Option<Past> {
        self.protocol.past()
    }

    /// Has the agent delete what it keeps of another conversation, by the id it
    /// gave. An agent that can't is let be: whether this one can.
    pub fn forget(&mut self, session: String) -> io::Result<bool> {
        let lines = self.protocol.forget(session);
        self.write(&lines).map(|()| !lines.is_empty())
    }

    /// The ids the agent knows the conversation by.
    pub fn sessions(&self) -> Vec<String> {
        self.protocol.sessions()
    }

    /// Asks the agent to stop the turn under way. Whether there is one,
    /// whose end it will say: a message it wasn't given yet is taken back.
    pub fn interrupt(&mut self) -> io::Result<bool> {
        let under_way = self.protocol.under_way();
        let lines = self.protocol.interrupt();
        self.write(&lines)?;
        Ok(under_way)
    }

    /// Takes in a line the agent wrote, answering what the protocol
    /// answers by itself: what the chat shows of it.
    pub fn heard(&mut self, line: &str) -> Vec<Event> {
        let reading = self.protocol.read(line);
        if let Err(error) = self.write(&reading.replies) {
            log::warn!("agents: {} couldn't be answered: {error}", self.kind.name());
        }
        reading.events
    }

    /// Sets the agent's option `id` to `value`, for the session.
    pub fn set_option(&mut self, id: &str, value: &str) -> io::Result<()> {
        let lines = self.protocol.set_option(id, value);
        self.write(&lines)
    }

    /// Gives the agent the user's answer to a question it asked.
    pub fn answer(&mut self, question: &Question, answer: Answer) -> io::Result<()> {
        let lines = self.protocol.answer(question, answer);
        self.write(&lines)
    }

    /// Ends the program.
    pub fn end(&mut self) {
        self.process.end();
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.end();
    }
}

#[cfg(test)]
mod tests;
