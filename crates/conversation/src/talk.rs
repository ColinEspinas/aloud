//! The rules of the conversation.
//!
//! It is told what happens and answers with what is to be done, a list of
//! [`Act`]. The user comes first: what they say stops the voice, and
//! replaces what the agent was doing.
//!
//! But not while the agent compacts what it remembers. Stopped then, it has
//! it all to do again at the next message, which the user, who hears
//! nothing, stops by speaking again: it never answers. What they say
//! meanwhile is kept, and given to it once its turn is over.

use crate::approval::{self, Verdict};
use agents::{Answer, Ask, Event, Question, Said};
use speech::{Language, hearing::Heard, pieces::Pieces, voices::Failure};
use std::time::{Duration, Instant};

/// What is to be done.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    /// Give the agent this message.
    Prompt(String),
    /// Ask the agent to stop.
    Cancel,
    /// Do none of the steps it wrote that are left, without stopping it.
    Hold,
    Answer(Question, Answer),
    /// Open what the voice needs: it speaks soon.
    Warm,
    Say { turn: u64, text: String },
    /// The turn has no other piece.
    SaidAll { turn: u64 },
    /// Every turn before this one is over: silence, and nothing kept.
    Hush { turn: u64 },
    /// Silence, for as long as the user speaks.
    Pause,
    /// The user is done: what was kept is said.
    Resume,
    /// The voice asked for can't speak, for this: this computer's does.
    FallBack(Failure),
}

/// Who a line of the conversation is by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    User,
    Agent,
    /// A tool the agent uses.
    Tool,
    /// The application itself.
    Notice,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub by: By,
    pub text: String,
    /// It is still being said, written or run.
    pub going: bool,
    /// It failed, or was cut.
    pub failed: bool,
    /// The tool's call.
    id: String,
}

impl Line {
    pub fn new(by: By, text: impl Into<String>) -> Self {
        Self {
            by,
            text: text.into(),
            going: false,
            failed: false,
            id: String::new(),
        }
    }
}

/// What is happening, the most pressing first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Status {
    /// What it needs is not loaded.
    #[default]
    Starting,
    Listening,
    /// The user speaks.
    Hearing,
    /// The agent was told, and hasn't answered.
    Thinking,
    /// It uses a tool.
    Working,
    Speaking,
    /// It asks to be allowed.
    Asking,
    /// It waits for the user to be done with the pointer or the keyboard.
    Yielding,
    Muted,
}

/// How long the last answer took to come, from the end of the user's words.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Timing {
    pub first_word: Option<Duration>,
    pub first_sound: Option<Duration>,
}

/// What the window shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct View {
    pub status: Status,
    pub lines: Vec<Line>,
    /// What the agent asks to use, and whether it can be allowed for good.
    pub asked: Option<(Ask, bool)>,
    /// The agent compacts what it remembers: that is what it is busy with.
    pub compacting: bool,
    pub timing: Timing,
}

/// What a request of the user's completes: another that was cut short, or
/// what the agent asked in its answer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Follows {
    pub cut: bool,
    pub question: Option<String>,
    /// The agent wrote steps without knowing of it, which weren't done for
    /// it to know first.
    pub undone: bool,
}

/// The conversation.
pub struct Talk {
    lines: Vec<Line>,
    pieces: Pieces,
    /// The turn being said, or the next to be.
    turn: u64,
    /// The pieces of the turn, for another voice to say them again.
    said: Vec<String>,
    /// What the voice was saying when the user started to speak: what is
    /// left of it in the microphone may be taken for the user's words.
    overlapped: String,
    /// The turn made a sound.
    sounded: bool,
    ended: bool,
    ready: bool,
    muted: bool,
    hearing: bool,
    /// The voice has pieces it hasn't finished.
    speaking: bool,
    /// The agent works on a prompt.
    working: bool,
    /// The prompt was cancelled: what it still says is let go of.
    cancelled: bool,
    /// What to tell the agent once it has stopped. Or, when it isn't asked
    /// to, once it is done.
    next: Option<String>,
    /// That is so of what is next.
    kept: bool,
    /// Steps weren't done, for what is kept to be known first.
    undone: bool,
    /// Since when the agent compacts what it remembers, and whether the
    /// user, who spoke meanwhile, was told so.
    compacting: Option<Instant>,
    excused: bool,
    tools: usize,
    /// It acts on the screen.
    acting: bool,
    yielding: bool,
    question: Option<(Question, Ask)>,
    /// When the question came, and whether the user spoke once they could
    /// know of it.
    question_at: Option<Instant>,
    knowing: bool,
    asked_at: Option<Instant>,
    /// What the user's last request completes.
    follows: Follows,
    timing: Timing,
    /// What was last said of the voice, said once.
    trouble: Option<Failure>,
    pub reads: bool,
    pub approves_aloud: bool,
    pub language: Language,
}

impl Default for Talk {
    fn default() -> Self {
        Self {
            lines: Vec::new(),
            pieces: Pieces::default(),
            turn: 1,
            said: Vec::new(),
            overlapped: String::new(),
            sounded: false,
            ended: false,
            ready: false,
            muted: false,
            hearing: false,
            speaking: false,
            working: false,
            cancelled: false,
            next: None,
            kept: false,
            undone: false,
            compacting: None,
            excused: false,
            tools: 0,
            acting: false,
            yielding: false,
            question: None,
            question_at: None,
            knowing: false,
            asked_at: None,
            follows: Follows::default(),
            timing: Timing::default(),
            trouble: None,
            reads: true,
            approves_aloud: true,
            language: Language::default(),
        }
    }
}

/// The most lines kept to be shown.
const MOST_LINES: usize = 200;
/// The least time a user takes to know they are asked something: what they
/// say sooner answers something else.
const NOTICED: Duration = Duration::from_millis(600);
/// The longest a compaction is believed to last. It takes a minute or two:
/// one that isn't over by then is one whose end was never told.
const LONGEST_COMPACTION: Duration = Duration::from_secs(300);

impl Talk {
    pub fn view(&self) -> View {
        View {
            status: self.status(),
            lines: self.lines.clone(),
            asked: self
                .question
                .as_ref()
                .map(|(question, ask)| (ask.clone(), question.offers_always())),
            compacting: self.compacting.is_some(),
            timing: self.timing,
        }
    }

    pub fn status(&self) -> Status {
        if self.hearing {
            Status::Hearing
        } else if self.question.is_some() {
            Status::Asking
        } else if self.working && self.yielding {
            Status::Yielding
        } else if self.speaking && self.sounded {
            Status::Speaking
        } else if self.working && (self.tools > 0 || self.acting) {
            Status::Working
        } else if self.working
            || self.speaking
            || self.next.is_some()
            // It compacts by itself too, long after a turn.
            || self.compacting.is_some() && !self.muted
        {
            Status::Thinking
        } else if self.muted {
            Status::Muted
        } else if self.ready {
            Status::Listening
        } else {
            Status::Starting
        }
    }

    /// Where the next line goes: what the user is saying stays the last.
    fn end(&self) -> usize {
        let last = self.lines.last();
        self.lines.len() - usize::from(last.is_some_and(|line| line.by == By::User && line.going))
    }

    fn line(&mut self, by: By, text: impl Into<String>, going: bool) -> &mut Line {
        if self.lines.len() >= MOST_LINES {
            self.lines.remove(0);
        }
        let at = self.end();
        let line = Line {
            going,
            ..Line::new(by, text)
        };
        self.lines.insert(at, line);
        &mut self.lines[at]
    }

    /// Says something of the application's own to the user, in writing.
    pub fn notice(&mut self, text: impl Into<String>) {
        let text = text.into();
        let repeated = self
            .lines
            .last()
            .is_some_and(|line| line.by == By::Notice && line.text == text);
        if !repeated {
            self.line(By::Notice, text, false).failed = true;
        }
    }

    /// Another conversation, whose turns come after those of this one.
    pub fn anew(&self) -> Self {
        Self {
            turn: self.turn + 1,
            ready: self.ready,
            muted: self.muted,
            ..Self::default()
        }
    }

    /// Whether the user takes their turn out loud.
    pub fn muted(&mut self, muted: bool) {
        self.muted = muted;
    }

    /// Another voice was chosen: what fails of it is news.
    pub fn voice_changed(&mut self) {
        self.trouble = None;
    }

    /// The voice is silent from now on, and the next turn is another.
    fn hush(&mut self) -> Act {
        self.turn += 1;
        self.pieces = Pieces::default();
        self.said.clear();
        self.sounded = false;
        self.ended = false;
        self.speaking = false;
        Act::Hush { turn: self.turn }
    }

    /// Takes in what the microphone heard.
    pub fn heard(&mut self, heard: Heard, now: Instant) -> Vec<Act> {
        match heard {
            Heard::Ready => {
                self.ready = true;
                Vec::new()
            }
            Heard::Failed => {
                self.notice(self.language.pick(
                    "The model that hears you can't be read. Close the application, delete its models folder, and download it again.",
                    "Le modèle qui vous entend est illisible. Fermez l'application, supprimez son dossier models, et téléchargez-le à nouveau.",
                ));
                Vec::new()
            }
            Heard::Started => {
                self.line(By::User, "", true);
                self.hearing = true;
                self.knowing = self.noticed(now);
                self.overlapped = if self.speaking && self.sounded {
                    approval::plain(&self.said.join(" "))
                } else {
                    String::new()
                };
                // It may be a cough: the voice goes on after it.
                vec![Act::Pause, Act::Warm]
            }
            Heard::Partly(text) => {
                let words = worded(&text);
                if let Some(line) = self.user_line() {
                    line.text = text;
                }
                // These are words: what was being said is over.
                if words && self.speaking {
                    vec![self.hush()]
                } else {
                    Vec::new()
                }
            }
            Heard::Said { text, .. } => {
                self.hearing = false;
                self.lines.retain(|line| !(line.by == By::User && line.going));
                let mut acts = if worded(&text) {
                    let knowing = self.knowing;
                    self.take(text, knowing, now)
                } else {
                    // What waited for them to be done.
                    self.give(now)
                };
                acts.push(Act::Resume);
                acts
            }
        }
    }

    /// Whether the user can know that they are asked something.
    fn noticed(&self, now: Instant) -> bool {
        self.question_at
            .is_some_and(|asked| now.saturating_duration_since(asked) >= NOTICED)
    }

    fn user_line(&mut self) -> Option<&mut Line> {
        self.lines
            .iter_mut()
            .rev()
            .find(|line| line.by == By::User && line.going)
    }

    /// Takes in a message the user typed.
    pub fn told(&mut self, text: String, now: Instant) -> Vec<Act> {
        self.overlapped.clear();
        let knowing = self.noticed(now);
        self.take(text, knowing, now)
    }

    /// Takes in a message of the user's, who was `knowing` of the question
    /// when they began it.
    fn take(&mut self, text: String, knowing: bool, now: Instant) -> Vec<Act> {
        let question = self.last_question();
        self.line(By::User, text.clone(), false);
        let verdict = approval::verdict(&text).filter(|_| !approval::stops(&text));
        if let (Some((_, ask)), Some(verdict), true) =
            (&self.question, verdict, self.approves_aloud)
        {
            // What the voice itself was saying allows nothing.
            let echo = verdict == Verdict::Allow
                && format!(" {} ", self.overlapped)
                    .contains(&format!(" {} ", approval::plain(&text)));
            if knowing && !echo {
                return self.answer(match verdict {
                    Verdict::Allow => Answer::Allow,
                    Verdict::Deny => Answer::Deny,
                });
            }
            // It may have answered something else: it is asked again.
            let again = asking(ask, self.language);
            let mut acts = vec![self.hush()];
            acts.extend(self.say(again));
            return acts;
        }
        if approval::stops(&text) {
            return self.stop();
        }
        if self.compacting.is_some() {
            return self.keep(text, question);
        }
        self.asked_at = Some(now);
        self.timing = Timing::default();
        self.follows = Follows {
            // One that was stopped isn't gone on with.
            cut: if self.working {
                !self.cancelled || self.next.is_some()
            } else {
                self.next.is_some() && self.follows.cut
            },
            question,
            undone: false,
        };
        self.kept = false;
        self.then(text);
        let mut acts = vec![self.hush()];
        if self.working {
            acts.extend(self.cancel());
        }
        acts.extend(self.give(now));
        acts
    }

    /// What the agent is told next ends with `text`.
    fn then(&mut self, text: String) {
        self.next = Some(match self.next.take() {
            Some(before) => format!("{before}\n{text}"),
            None => text,
        });
    }

    /// Gives the agent what is next, if it can be told: when it isn't busy
    /// already, and the user isn't adding to it.
    fn give(&mut self, now: Instant) -> Vec<Act> {
        if self.working || self.hearing || self.compacting.is_some() {
            return Vec::new();
        }
        let Some(text) = self.next.take() else {
            return Vec::new();
        };
        self.working = true;
        self.given(now);
        vec![Act::Prompt(text)]
    }

    /// What was next is given to the agent.
    fn given(&mut self, now: Instant) {
        let undone = std::mem::take(&mut self.undone);
        self.follows.cut |= undone;
        self.follows.undone = undone;
        if std::mem::take(&mut self.kept) {
            // How long it takes to answer is counted from here.
            self.asked_at = Some(now);
            self.timing = Timing::default();
        }
    }

    /// Takes in what the user said while the agent compacts.
    fn keep(&mut self, text: String, question: Option<String>) -> Vec<Act> {
        if self.next.is_none() {
            self.kept = true;
            self.follows = Follows {
                question,
                ..Follows::default()
            };
        }
        self.then(text);
        let mut acts = vec![Act::Hold];
        if self.speaking {
            acts.push(self.hush());
        }
        // Said once: they know, whatever else they say.
        if !std::mem::replace(&mut self.excused, true) {
            let excuse = self.language.pick(
                "One moment, I'm tidying up my memory. I'll answer you right after.",
                "Un instant, je range ma mémoire. Je vous réponds juste après.",
            );
            acts.extend(self.say(excuse.into()));
        }
        acts
    }

    /// Whether the user said something the agent is only told once its turn
    /// is over: what it does until then, it does without knowing.
    pub fn keeps(&self) -> bool {
        self.listens() && self.next.is_some()
    }

    /// Takes in that a step isn't done, for what is kept to be known first.
    pub fn undone(&mut self) {
        self.undone = true;
    }

    /// What is kept, for it to be given with what came of the agent's
    /// steps, which it was to go on from.
    pub fn joins(&mut self, now: Instant) -> Option<String> {
        if !self.keeps() || self.hearing {
            return None;
        }
        let text = self.next.take();
        self.given(now);
        self.follows.cut = true;
        text
    }

    /// Takes in that the agent compacts what it remembers, or is done.
    fn compacts(&mut self, going: bool, now: Instant) -> Vec<Act> {
        if !going {
            self.compacted();
            return self.give(now);
        }
        // What is left of a turn that was stopped, or said again.
        if self.cancelled || self.compacting.is_some() {
            return Vec::new();
        }
        self.compacting = Some(now);
        self.excused = false;
        // What was written before is said while it lasts.
        let acts = self.flush();
        self.end_agent_line();
        acts
    }

    fn compacted(&mut self) {
        if let Some(since) = self.compacting.take() {
            log::info!("agent: done compacting, after {:?}", since.elapsed());
        }
    }

    /// When a compaction is no longer waited for.
    pub fn due(&self) -> Option<Instant> {
        self.compacting.map(|since| since + LONGEST_COMPACTION)
    }

    /// Goes on without the end of a compaction that was never told.
    pub fn late(&mut self, now: Instant) -> Vec<Act> {
        if self.due().is_some_and(|due| due <= now) {
            log::warn!("agent: the end of its compaction was never told");
            return self.compacts(false, now);
        }
        Vec::new()
    }

    /// What the agent's last words ask, when nothing was said since.
    fn last_question(&self) -> Option<String> {
        let line = self.lines.iter().rev().find(|line| line.by != By::Notice)?;
        let said = line.text.trim_end();
        if line.by != By::Agent || line.failed || !said.ends_with('?') {
            return None;
        }
        let whole = said.trim_end_matches(['?', ' ', '\u{a0}', '\u{202f}']);
        let start = whole.rfind(['.', '!', '?', '\n', ':']).map_or(0, |at| at + 1);
        Some(said[start..].trim().into())
    }

    /// What the user's last request completes.
    pub fn follows(&self) -> &Follows {
        &self.follows
    }

    fn cancel(&mut self) -> Option<Act> {
        self.close_question();
        if self.cancelled {
            return None;
        }
        self.cancelled = true;
        self.compacted();
        self.tools = 0;
        self.acting = false;
        self.yielding = false;
        for line in &mut self.lines {
            if line.going && line.by != By::User {
                line.going = false;
                line.failed = true;
            }
        }
        Some(Act::Cancel)
    }

    /// Stops the voice and the agent.
    pub fn stop(&mut self) -> Vec<Act> {
        self.next = None;
        self.undone = false;
        let mut acts = vec![self.hush()];
        if self.working {
            acts.extend(self.cancel());
        } else if self.compacting.is_some() {
            self.compacted();
            acts.push(Act::Cancel);
        }
        acts
    }

    /// Answers what the agent asked.
    pub fn answer(&mut self, answer: Answer) -> Vec<Act> {
        let Some(question) = self.close_question() else {
            return Vec::new();
        };
        // What was still being asked is answered.
        vec![self.hush(), Act::Answer(question, answer)]
    }

    fn close_question(&mut self) -> Option<Question> {
        self.question_at = None;
        self.knowing = false;
        self.question.take().map(|(question, _)| question)
    }

    /// Whether the agent has something to do.
    pub fn works(&self) -> bool {
        self.working || self.next.is_some()
    }

    /// Whether what the agent writes is still wanted.
    pub fn listens(&self) -> bool {
        self.working && !self.cancelled
    }

    /// Whether the agent acts on the screen, for the user to be shown so.
    pub fn acts(&mut self, acting: bool) {
        self.acting = acting;
    }

    pub fn yields(&mut self, yielding: bool) {
        self.yielding = yielding;
    }

    /// The agent wrote a whole message, and goes on with another once it
    /// has seen what its steps did: what it said is said.
    pub fn goes_on(&mut self) -> Vec<Act> {
        if !self.listens() {
            return Vec::new();
        }
        let acts = self.flush();
        self.end_agent_line();
        acts
    }

    /// The agent wrote its last message, whose steps are still to be done:
    /// it uses no tool of its own any more.
    pub fn wrote(&mut self) -> Vec<Act> {
        let acts = self.goes_on();
        self.end_tools();
        acts
    }

    /// Takes in what the agent said.
    pub fn agent(&mut self, event: Event, now: Instant) -> Vec<Act> {
        let said = match event {
            Event::Said(said) => said,
            Event::Asked(question, ask) if !self.cancelled => {
                let mut acts = self.flush();
                let sentence = asking(&ask, self.language);
                self.question = Some((question, ask));
                self.question_at = Some(now);
                acts.extend(self.say(sentence));
                return acts;
            }
            Event::Compacting(going) => return self.compacts(going, now),
            Event::Asked(..) | Event::Options(_) | Event::Logins(_) | Event::Ready => {
                return Vec::new();
            }
        };
        if let Said::Ended { failed, text, .. } = said {
            return self.agent_ended(failed, text, now);
        }
        if self.cancelled || !self.working {
            return Vec::new();
        }
        // It writes and uses its tools again: it is done compacting, whether
        // it said so or not.
        let again = match &said {
            Said::Text { text, .. } => !text.trim().is_empty(),
            Said::ToolCalled { .. } => true,
            _ => false,
        };
        if again {
            self.compacted();
        }
        match said {
            Said::Text { text, .. } => {
                if self.timing.first_word.is_none() {
                    self.timing.first_word = self.asked_at.map(|at| now - at);
                }
                let end = self.end();
                match self.lines[..end].last_mut() {
                    Some(line) if line.by == By::Agent && line.going => line.text.push_str(&text),
                    // Between two tools, an agent may write only blanks.
                    _ if text.trim().is_empty() => {}
                    _ => {
                        self.line(By::Agent, text.trim_start(), true);
                    }
                }
                self.pieces
                    .push(&text)
                    .into_iter()
                    .flat_map(|piece| self.say(piece))
                    .collect()
            }
            Said::ToolCalled { id, name, .. } => {
                // What was said before the tool is said while it runs.
                let acts = self.flush();
                self.end_agent_line();
                self.tools += 1;
                self.line(By::Tool, name, true).id = id;
                acts
            }
            Said::ToolNamed { id, name } => {
                if let Some(line) = self.tool_line(&id) {
                    line.text = name;
                }
                Vec::new()
            }
            Said::ToolAnswered { id, failed, .. } => {
                self.tools = self.tools.saturating_sub(1);
                if let Some(line) = self.tool_line(&id) {
                    line.going = false;
                    line.failed = failed;
                }
                Vec::new()
            }
            Said::TextDone { .. } | Said::Ended { .. } => Vec::new(),
        }
    }

    fn tool_line(&mut self, id: &str) -> Option<&mut Line> {
        self.lines
            .iter_mut()
            .rev()
            .find(|line| line.by == By::Tool && line.id == id)
    }

    fn end_agent_line(&mut self) {
        if let Some(line) = self
            .lines
            .iter_mut()
            .rev()
            .find(|line| line.by == By::Agent && line.going)
        {
            line.going = false;
        }
    }

    /// None of the agent's tools outlives its turn, whether it told how each
    /// ended or not, nor does its compaction.
    fn end_tools(&mut self) {
        self.tools = 0;
        for line in &mut self.lines {
            if line.by == By::Tool {
                line.going = false;
            }
        }
        self.compacted();
    }

    fn agent_ended(&mut self, failed: bool, why: String, now: Instant) -> Vec<Act> {
        if !self.working {
            // It failed by itself, with nothing asked: the window says so.
            return Vec::new();
        }
        self.working = false;
        self.acting = false;
        self.yielding = false;
        self.close_question();
        let cancelled = std::mem::take(&mut self.cancelled);
        self.end_agent_line();
        self.end_tools();
        if cancelled {
            return self.give(now);
        }
        let mut acts = self.flush();
        if failed {
            self.notice(why);
        }
        if self.next.is_some() {
            // What was kept comes after it, in one breath.
            acts.extend(self.give(now));
            return acts;
        }
        acts.extend(self.said_all());
        acts
    }

    /// The voice was given all there is to say.
    fn said_all(&mut self) -> Option<Act> {
        let more = !std::mem::replace(&mut self.ended, true) && !self.said.is_empty();
        more.then_some(Act::SaidAll { turn: self.turn })
    }

    /// The agent's program is gone, and why.
    pub fn agent_gone(&mut self, why: String) -> Vec<Act> {
        self.next = None;
        self.undone = false;
        self.cancelled = false;
        self.compacted();
        self.notice(why);
        if self.working {
            self.agent_ended(false, String::new(), Instant::now())
        } else {
            self.said_all().into_iter().collect()
        }
    }

    /// What is written and not said yet is said.
    fn flush(&mut self) -> Vec<Act> {
        match self.pieces.finish() {
            Some(piece) => self.say(piece),
            None => Vec::new(),
        }
    }

    fn say(&mut self, text: String) -> Vec<Act> {
        if !self.reads {
            return Vec::new();
        }
        self.speaking = true;
        self.ended = false;
        self.said.push(text.clone());
        vec![Act::Say {
            turn: self.turn,
            text,
        }]
    }

    /// Takes in that the voice made a sound of `turn`.
    pub fn sound(&mut self, turn: u64, now: Instant) {
        if turn != self.turn {
            return;
        }
        // It may have been quiet since its last piece.
        self.speaking = true;
        if self.sounded {
            return;
        }
        self.sounded = true;
        if self.timing.first_sound.is_none()
            && let Some(asked) = self.asked_at
        {
            self.timing.first_sound = Some(now - asked);
            log::info!(
                "answer: first word after {:?}, first sound after {:?}",
                self.timing.first_word.unwrap_or_default(),
                now - asked
            );
        }
    }

    /// Whether the voice is in the middle of an answer that isn't whole.
    pub fn sounds(&self) -> bool {
        self.speaking && self.sounded && !self.ended
    }

    /// The voice said all it was given so far, and waits: for a tool, for
    /// the next message, for the end of a compaction. What the agent does is
    /// shown again, until the next sound.
    pub fn waits(&mut self) {
        self.speaking = false;
    }

    /// Everything the voice was given has been played.
    pub fn quiet(&mut self) {
        // Between two pieces of an answer still being written, the turn
        // goes on.
        self.speaking = false;
        if self.ended {
            self.sounded = false;
            self.said.clear();
        }
    }

    /// Takes in that the voice couldn't say `turn`, or no more of it.
    /// `last` when it is this computer's: there is no other to turn to.
    pub fn voice_failed(&mut self, turn: u64, why: &Failure, last: bool) -> Vec<Act> {
        if turn != self.turn {
            return Vec::new();
        }
        if self.trouble.as_ref() != Some(why) {
            self.trouble = Some(why.clone());
            self.say_trouble(why, !last);
        }
        if last {
            self.speaking = false;
            return Vec::new();
        }
        let again = if self.sounded {
            Vec::new()
        } else {
            std::mem::take(&mut self.said)
        };
        let ended = self.ended;
        // A turn of its own: what is left of the one that failed is not
        // mixed with it.
        self.turn += 1;
        self.speaking = false;
        self.sounded = false;
        let mut acts = vec![
            Act::FallBack(why.clone()),
            Act::Hush { turn: self.turn },
        ];
        for text in again {
            acts.extend(self.say(text));
        }
        self.ended = ended;
        if ended && self.speaking {
            acts.push(Act::SaidAll { turn: self.turn });
        }
        acts
    }

    /// What the voice was given of the turn, a piece after the other.
    pub fn said(&self) -> &[String] {
        &self.said
    }

    /// Whether an answer is being said.
    pub fn speaking(&self) -> bool {
        self.speaking
    }

    /// Says what is wrong with a voice, and who speaks when `replaced`.
    pub fn say_trouble(&mut self, why: &Failure, replaced: bool) {
        let what = match why {
            Failure::Key => self
                .language
                .pick("ElevenLabs refused the key.", "ElevenLabs a refusé la clé.")
                .to_string(),
            Failure::Credits => self
                .language
                .pick(
                    "Your ElevenLabs account has no credits left.",
                    "Votre compte ElevenLabs n'a plus de crédits.",
                )
                .to_string(),
            Failure::Unreachable => self
                .language
                .pick("ElevenLabs can't be reached.", "ElevenLabs est injoignable.")
                .to_string(),
            Failure::Other(why) => why.clone(),
        };
        self.notice(if replaced {
            let who = self.language.pick(
                "The voice of this computer speaks for now.",
                "La voix de cet ordinateur parle pour l'instant.",
            );
            format!("{what} {who}")
        } else {
            what
        });
    }
}

/// What is let out while thinking, and what a hum or a breath is taken for.
const HESITATIONS: [&str; 14] = [
    "uh", "um", "er", "erm", "ah", "oh", "hm", "hmm", "mm", "mmm", "euh", "heu", "hum", "eh",
];

/// Whether there are words in `text`.
fn worded(text: &str) -> bool {
    approval::plain(text)
        .split_whitespace()
        .any(|word| !HESITATIONS.contains(&word))
}

/// What is said to ask for `ask`.
fn asking(ask: &Ask, language: Language) -> String {
    let short = |text: &str| -> Option<String> {
        let text = speech::pieces::spoken(text);
        let text = text.trim_end_matches(['.', ' ']);
        (!text.is_empty() && text.chars().count() <= LONGEST_ASKED).then(|| text.to_string())
    };
    let given = |name: &str| ask.input.get(name).and_then(serde_json::Value::as_str);
    // One that is a sentence already.
    if let Some(question) = given(QUESTION) {
        return speech::pieces::spoken(question);
    }
    // A command means nothing read aloud: what it is for is said, and the
    // window shows it.
    if given("command").is_some() {
        return match (given("description").and_then(short), language) {
            (Some(what), Language::English) => {
                format!("I need your permission to run a command: {what}. Is that all right?")
            }
            (Some(what), Language::French) => {
                format!("Il me faut votre autorisation pour lancer une commande : {what}. Cela vous convient ?")
            }
            (None, Language::English) => {
                "I need your permission to run the command you see. Is that all right?".into()
            }
            (None, Language::French) => {
                "Il me faut votre autorisation pour lancer la commande affichée. Cela vous convient ?".into()
            }
        };
    }
    match (short(&ask.tool), language) {
        (Some(tool), Language::English) => {
            format!("I need your permission: {tool}. Is that all right?")
        }
        (Some(tool), Language::French) => {
            format!("Il me faut votre autorisation : {tool}. Cela vous convient ?")
        }
        (None, Language::English) => {
            "I need your permission for what you see. Is that all right?".into()
        }
        (None, Language::French) => {
            "Il me faut votre autorisation pour ce qui est affiché. Cela vous convient ?".into()
        }
    }
}

/// What holds a question asked in whole words, in what is asked.
pub const QUESTION: &str = "question";

/// The most characters read aloud of what is asked.
const LONGEST_ASKED: usize = 110;

#[cfg(test)]
mod tests;
