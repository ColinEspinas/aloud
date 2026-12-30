//! The rules of the conversation.
//!
//! It is told what happens and answers with what is to be done, a list of
//! [`Act`]. The user comes first: what they say stops the voice, and
//! replaces the answer the agent was giving.
//!
//! But not what it is doing. While it runs a tool, or does steps on the
//! screen, a word of approval changes nothing. Anything else is told to it at
//! once, with nothing stopped or dropped: the agent knows whether that
//! changes its task.
//!
//! Nor while the agent compacts what it remembers. Stopped then, it has
//! it all to do again at the next message, which the user, who hears
//! nothing, stops by speaking again: it never answers. What they say
//! meanwhile is kept, and is all that is answered then: what they asked
//! before is old, and an answer to it would come late. But a task it had begun
//! goes on, and is told what they said.
//!
//! Someone else may talk to it too, once the user lets them. What they say
//! neither stops nor joins what the user asked: it waits for that to be done.

use crate::{
    acting,
    approval::{self, Verdict},
    consent::{self, Weight},
    french,
    guests::{self, Guest},
    itself,
    library::{self, Who},
    notes::{self, saying::{self, OfVoices}},
    writing::{self, Writing, Written},
};
use agents::{Answer, Ask, Event, Question, Said};
use speech::{Language, hearing::Heard, pieces::Pieces, voices::Failure};
use std::time::{Duration, Instant, SystemTime};

/// What is to be done.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    /// Give the agent this message.
    Prompt(String),
    /// Ask the agent to stop.
    Cancel,
    /// Set aside the steps it wrote that are left, without stopping it.
    Hold,
    /// Tell it what is next while it acts, without stopping anything.
    Meanwhile,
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
    /// The user said to answer in writing from now on, or aloud.
    Writes(bool),
    /// They said to stop, and it is what this one of those beside the
    /// conversation does that they mean; the only one, with no number.
    Ends(Option<u64>),
    /// They stopped it all: what the agent left to go on by itself ends as
    /// well. All of it, when it did nothing else.
    EndsLeft(bool),
    /// They asked this of the application itself.
    Itself(itself::Asked),
    /// The user takes back what the application just told it did.
    Undo,
    /// They said to take notes of what is said, or to end them.
    Notes(bool),
    /// They said who is there, or whose a voice is.
    OfVoices(OfVoices),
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
    /// Someone else said it, and not the user: what they are called.
    pub who: Option<String>,
    /// It was said to someone else, as the agent told: it is neither shown nor
    /// kept.
    aside: bool,
    /// The tool's call.
    id: String,
    at: SystemTime,
    /// It was given to be written down.
    kept: bool,
}

impl Line {
    pub fn new(by: By, text: impl Into<String>) -> Self {
        Self {
            by,
            text: text.into(),
            going: false,
            failed: false,
            who: None,
            aside: false,
            id: String::new(),
            at: SystemTime::now(),
            kept: false,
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
    /// When it was given to the agent, once the screen was seen.
    pub given: Option<Duration>,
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
    /// What is answered in writing.
    pub written: Option<Written>,
}

/// What a request of the user's completes: another that was cut short, or
/// what the agent asked in its answer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Follows {
    pub cut: bool,
    pub question: Option<String>,
    /// The agent had done a part of the one that was cut.
    pub midway: bool,
    /// It was said while the agent couldn't answer, and what was asked before
    /// was dropped for it.
    pub waited: bool,
    /// The agent's program stopped while it answered this, and it is asked
    /// again: what it had said.
    pub again: Option<String>,
    /// Nobody said it: what the agent waited for has come.
    pub woken: bool,
    /// Nor is any of it for them: the agent only ends what it had left.
    pub unseen: bool,
}

/// The conversation.
pub struct Talk {
    lines: Vec<Line>,
    pieces: Pieces,
    /// The turn being said, or the next to be.
    turn: u64,
    /// The pieces of the turn, for another voice to say them again, and
    /// where each begins in what the agent wrote.
    said: Vec<String>,
    starts: Vec<usize>,
    /// The one the voice is in.
    reached: usize,
    /// Where it was, when the user cut it off.
    unsaid: Option<usize>,
    /// What it had left to say then, and whether that was the end of it: what
    /// was taken for words may be none.
    left: (Vec<(usize, String)>, bool),
    writing: Writing,
    /// The rest of what is written is there for the asking.
    offers: bool,
    /// What the voice was saying when the user started to speak: what is
    /// left of it in the microphone may be taken for the user's words. Then the
    /// same with the sentences around: where it is isn't known to the word.
    overlapped: (String, String),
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
    /// What it was asked, until it has answered.
    asked: Option<String>,
    /// What to tell the agent once it has stopped. Or, when it isn't asked
    /// to, once it is done.
    next: Option<String>,
    /// That is so of what is next.
    kept: bool,
    /// The agent was told something during its turn, which may prove to be
    /// over.
    steered: bool,
    /// It has steps to do on the screen.
    at_steps: bool,
    /// It did something of what it was asked.
    did: bool,
    /// Since when the agent compacts what it remembers, and whether the
    /// user, who spoke meanwhile, was told so.
    compacting: Option<Instant>,
    excused: bool,
    tools: usize,
    /// It acts on the screen.
    acting: bool,
    yielding: bool,
    /// It is the user who does something: what they are shown.
    teaching: bool,
    question: Option<(Question, Ask)>,
    /// When the question came.
    question_at: Option<Instant>,
    /// When what the user says, or said last, began.
    began: Option<Instant>,
    /// Their yes to nothing that was asked yet.
    agreed: Option<Agreed>,
    asked_at: Option<Instant>,
    /// What the user's last request completes.
    follows: Follows,
    timing: Timing,
    /// What was last said of the voice, said once.
    trouble: Option<Failure>,
    /// What is under way was asked by nobody, and comes at a time when it is
    /// better not said out loud: it is written.
    quietly: bool,
    pub reads: bool,
    pub approves_aloud: bool,
    pub language: Language,
    /// How many tasks go on in windows behind the user's.
    pub behind: usize,
    /// The user is shown something they can take back.
    pub undoes: bool,
    /// Notes are being taken.
    pub noting: bool,
    /// They are asked who is with them.
    pub asks_who: bool,
    /// Those whose voices were heard for the notes, now or the last time.
    pub there: Vec<notes::By>,
    /// Something was just heard and left alone, as not from the user.
    pub refused: bool,
    /// The names of those whose voice it knows.
    pub knows: Vec<String>,
    /// It listens to someone whose name it doesn't know.
    pub nameless: bool,
    /// The name they said to call it, before what comes: the agent is told
    /// that they did.
    pub called: Option<String>,
    /// The key is held for what comes: it is for nobody else.
    pub held: bool,
    /// So was what it was last asked, or it was written.
    sure: bool,
    /// Who speaks, when it isn't the user.
    by: Option<Guest>,
    /// What someone else said while it was at something of the user's.
    later: Option<String>,
}

impl Default for Talk {
    fn default() -> Self {
        Self {
            lines: Vec::new(),
            pieces: Pieces::default(),
            turn: 1,
            said: Vec::new(),
            starts: Vec::new(),
            reached: 0,
            unsaid: None,
            left: Default::default(),
            writing: Writing::default(),
            offers: false,
            overlapped: Default::default(),
            sounded: false,
            ended: false,
            ready: false,
            muted: false,
            hearing: false,
            speaking: false,
            working: false,
            cancelled: false,
            asked: None,
            next: None,
            kept: false,
            steered: false,
            at_steps: false,
            did: false,
            compacting: None,
            excused: false,
            tools: 0,
            acting: false,
            yielding: false,
            teaching: false,
            question: None,
            question_at: None,
            began: None,
            agreed: None,
            asked_at: None,
            follows: Follows::default(),
            timing: Timing::default(),
            trouble: None,
            quietly: false,
            reads: true,
            approves_aloud: true,
            language: Language::default(),
            behind: 0,
            undoes: false,
            noting: false,
            asks_who: false,
            there: Vec::new(),
            refused: false,
            knows: Vec::new(),
            nameless: false,
            called: None,
            held: false,
            sure: false,
            by: None,
            later: None,
        }
    }
}

/// The most lines kept to be shown.
const MOST_LINES: usize = 200;
/// The most characters of its own answer the agent is told again.
const MOST_TOLD: usize = 600;
/// The least time a user takes to know they are asked something. A yes that
/// began sooner is one all the same, but to what can't be undone.
const NOTICED: Duration = Duration::from_millis(300);
/// How long before a question a yes to what the agent said it would do is one
/// to that question too.
const EARLY: Duration = Duration::from_secs(2);

/// Whether that is only who they may be.
fn is_likely(by: &notes::By) -> bool {
    matches!(by, notes::By::Maybe(_))
}

/// A yes that came before the question.
#[derive(Clone, Copy, Debug)]
struct Agreed {
    at: Instant,
    /// The agent had asked it in its own words. Otherwise it only said what it
    /// would do.
    asked: bool,
}
/// The longest a compaction is believed to last. It takes a minute or two:
/// one that isn't over by then is one whose end was never told.
const LONGEST_COMPACTION: Duration = Duration::from_secs(300);
/// How long the user waits for one before they are told why: it may also fail
/// at once.
const EXCUSED: Duration = Duration::from_millis(1500);

impl Talk {
    pub fn view(&self) -> View {
        View {
            status: self.status(),
            lines: self.lines.iter().filter(|line| !line.aside).cloned().collect(),
            asked: self
                .question
                .as_ref()
                .map(|(question, ask)| (ask.clone(), question.offers_always())),
            compacting: self.compacting.is_some(),
            timing: self.timing,
            written: self.writing.view(self.listens()),
        }
    }

    pub fn status(&self) -> Status {
        let working = self.working && !self.follows.unseen;
        if self.hearing {
            Status::Hearing
        } else if self.question.is_some() {
            Status::Asking
        } else if working && self.yielding {
            Status::Yielding
        } else if self.speaking && self.sounded || self.writes_now() {
            Status::Speaking
        } else if working && self.teaching {
            if self.muted { Status::Muted } else { Status::Listening }
        } else if working && (self.tools > 0 || self.acting) {
            Status::Working
        } else if working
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

    /// Whether it is in the middle of an answer given in writing.
    fn writes_now(&self) -> bool {
        !self.reads
            && self.listens()
            && self.writing.is_shown()
            && self.lines[..self.end()]
                .last()
                .is_some_and(|line| line.by == By::Agent && line.going)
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

    /// What was said since this was last asked for, to be written down, and
    /// what may still change: what the agent is saying, and what it may tell was
    /// said to someone else.
    pub fn to_keep(&mut self) -> (Vec<library::Said>, Vec<library::Said>) {
        let is_said = |line: &Line| {
            matches!(line.by, By::User | By::Agent) && !line.aside && !line.text.trim().is_empty()
        };
        let said = |line: &Line| library::Said {
            at: line.at,
            who: match (line.by, &line.who) {
                (By::User, Some(name)) => Who::Other(name.clone()),
                (By::User, None) => Who::User,
                _ => Who::Aloud,
            },
            text: line.text.trim().into(),
        };
        let end = self.end();
        // Only the last of the agent's can still be added to.
        let going = self.lines[..end].iter().rposition(is_said).filter(|at| self.lines[*at].going);
        let answers = self.listens() || self.next.is_some();
        let answered = self.lines[..end].iter().rposition(|line| line.by == By::Agent).map_or(0, |at| at + 1);
        let going = going.unwrap_or(if answers { answered } else { end });
        let whole: Vec<library::Said> = self.lines[..going]
            .iter_mut()
            .filter(|line| !line.kept && is_said(line))
            .map(|line| {
                line.kept = true;
                said(line)
            })
            .collect();
        let going = self.lines[going..end].iter().filter(|line| !line.kept && is_said(line));
        (whole, going.map(said).collect())
    }

    /// What it was just told was said to someone else: nothing of it is shown
    /// any more, nor kept. Whether it may have been.
    pub fn was_aside(&mut self) -> bool {
        if self.sure {
            return false;
        }
        let asked = self.asked.as_deref().map(guests::whole).unwrap_or_default();
        let end = self.end();
        let since = self.lines[..end].iter().rposition(|line| line.by == By::Agent).map_or(0, |at| at + 1);
        let last = self.lines[since..end].iter().rposition(|line| line.by == By::User);
        let said = self.lines[since..].iter_mut().take(last.map_or(0, |at| at + 1)).rev();
        // One that came before, and was left for this, stays.
        for line in said.take_while(|line| line.by != By::Tool) {
            line.aside |= line.by == By::User && asked.contains(line.text.trim());
        }
        true
    }

    /// Another conversation, whose turns come after those of this one.
    pub fn anew(&self) -> Self {
        Self {
            turn: self.turn + 1,
            ready: self.ready,
            muted: self.muted,
            writing: self.writing.anew(),
            knows: self.knows.clone(),
            nameless: self.nameless,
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
        self.pieces = Pieces::default();
        self.left = Default::default();
        self.writing.flushed();
        self.silence()
    }

    /// The same, in the middle of a sentence of the agent's.
    fn silence(&mut self) -> Act {
        self.turn += 1;
        self.said.clear();
        self.starts.clear();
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
            // Nobody spoke to it: that is for who runs it.
            Heard::Another { .. } | Heard::Voice(_) | Heard::By(_) => Vec::new(),
            Heard::Started => {
                self.by = None;
                self.line(By::User, "", true);
                self.hearing = true;
                self.unsaid = None;
                self.left = Default::default();
                self.began = Some(now);
                // Only what it is saying now can be heard again: an "OK" it
                // said three sentences ago isn't in the user's.
                self.overlapped = if self.speaking && self.sounded {
                    let last = self.said.len().saturating_sub(1);
                    let at = self.reached.min(last);
                    let pieces = |from: usize, to: usize| {
                        approval::plain(&self.said.get(from..=to).unwrap_or_default().join(" "))
                    };
                    (pieces(at, at), pieces(at.saturating_sub(1), (at + 1).min(last)))
                } else {
                    Default::default()
                };
                // It may be a cough: the voice goes on after it.
                vec![Act::Pause, Act::Warm]
            }
            Heard::Partly(text) => {
                let words = worded(&text);
                let stays = writing::may_leave_it(&text) || !text.trim().contains(' ');
                let along = self.goes_along() && approval::may_go_along(&text);
                if let Some(line) = self.user_line() {
                    line.text = text;
                }
                // These are words: what was being said is over.
                if words && self.speaking && !along {
                    self.unsaid = self.voice_is_at();
                    self.left = (self.unheard(), self.ended);
                    vec![self.silence()]
                } else {
                    if words && !stays {
                        self.writing.put_away();
                    }
                    Vec::new()
                }
            }
            Heard::Said { text, .. } => {
                self.hearing = false;
                self.sure = std::mem::take(&mut self.held);
                self.lines.retain(|line| !(line.by == By::User && line.going));
                let mut acts = if worded(&text) {
                    self.take(text, now)
                } else {
                    // What waited for them to be done, and what was cut for
                    // nothing.
                    let (left, ended) = std::mem::take(&mut self.left);
                    let mut acts = self.says_again(left, ended);
                    acts.extend(self.give(now));
                    acts
                };
                acts.push(Act::Resume);
                acts
            }
        }
    }

    /// It is `guest` who speaks, until they are done.
    pub fn is_by(&mut self, guest: Guest) {
        let who = guest.shown(self.language);
        if let Some(line) = self.user_line() {
            line.who = Some(who);
        }
        self.by = Some(guest);
    }

    /// Whether a word that it is all right may be said over what goes on: the
    /// agent is busy, or the voice still says what it wrote. To a question, it
    /// is an answer.
    fn goes_along(&self) -> bool {
        self.listens() || self.speaking && self.sounded && self.last_question().is_none()
    }

    /// Whether `asked` is for the application: who it was is an answer when
    /// the agent asks them, and otherwise is about what was just heard.
    fn is_for_itself(&self, asked: &itself::Asked) -> bool {
        use itself::{Asked, Voice};
        match asked {
            Asked::Voice(Voice::WasMe) => self.refused,
            Asked::Voice(Voice::WasNotMe) => {
                let said = self.lines.iter().any(|line| line.by == By::User);
                said && self.question.is_none() && self.last_question().is_none()
            }
            // Of someone it doesn't know, that isn't about who talks to it.
            Asked::Others(itself::Others::LetsOut(Some(name))) => {
                self.nameless || self.knows.iter().any(|known| crate::name::sound_alike(known, name))
            }
            _ => true,
        }
    }

    /// What the voice was given and hasn't said, from the piece it is in.
    fn unheard(&self) -> Vec<(usize, String)> {
        let from = if self.sounded { self.reached } else { 0 };
        self.starts.iter().copied().zip(self.said.iter().cloned()).skip(from).collect()
    }

    /// Says `left`, then what came since, as a turn of its own: nothing of
    /// the one before is mixed with it. `ended` when that was all.
    fn says_again(&mut self, left: Vec<(usize, String)>, ended: bool) -> Vec<Act> {
        if left.is_empty() {
            return Vec::new();
        }
        let ended = ended || self.ended;
        let since = std::mem::take(&mut self.starts).into_iter().zip(std::mem::take(&mut self.said));
        let since: Vec<(usize, String)> = since.collect();
        let mut acts = vec![self.silence()];
        for (start, text) in left.into_iter().chain(since) {
            acts.extend(self.say_from(start, text));
        }
        self.ended = ended;
        if ended && self.speaking {
            acts.push(Act::SaidAll { turn: self.turn });
        }
        acts
    }

    /// Whether `text` may be what the voice was saying; with `around`, or was
    /// about to say or had just said.
    fn is_echo(&self, text: &str, around: bool) -> bool {
        let said = if around { &self.overlapped.1 } else { &self.overlapped.0 };
        format!(" {said} ").contains(&format!(" {} ", approval::plain(text)))
    }

    /// Whether a yes that began when the last one did is one to `question`: to
    /// what can't be undone, only once the user could know they were asked.
    fn may_allow(&self, question: &Question, ask: &Ask) -> bool {
        consent::weighs(question, ask) != Weight::Grave
            || self.question_at.zip(self.began).is_some_and(|(asked, began)| {
                began.saturating_duration_since(asked) >= NOTICED
            })
    }

    /// Whether the user said yes to this before it was asked: to the agent's
    /// own words for it, or just now to what it said it would do. It is one
    /// yes, for one thing.
    pub fn agreed_before(&mut self, question: &Question, ask: &Ask, now: Instant) -> bool {
        let Some(agreed) = self.agreed.filter(|_| self.approves_aloud && !self.hearing) else {
            return false;
        };
        let agrees = match consent::weighs(question, ask) {
            Weight::Light => agreed.asked || now.saturating_duration_since(agreed.at) <= EARLY,
            Weight::Matters => agreed.asked,
            Weight::Grave => false,
        };
        if agrees {
            self.agreed = None;
        }
        agrees
    }

    fn user_line(&mut self) -> Option<&mut Line> {
        self.lines
            .iter_mut()
            .rev()
            .find(|line| line.by == By::User && line.going)
    }

    /// Takes in a message the user typed.
    pub fn told(&mut self, text: String, now: Instant) -> Vec<Act> {
        self.told_by(None, text, now)
    }

    /// The same of `by`, when it isn't the user's.
    pub fn told_by(&mut self, by: Option<Guest>, text: String, now: Instant) -> Vec<Act> {
        self.overlapped = Default::default();
        self.began = Some(now);
        // Someone may be speaking meanwhile.
        let speaks = std::mem::replace(&mut self.by, by);
        self.called = None;
        self.sure = true;
        let acts = self.take(text, now);
        self.by = speaks;
        acts
    }

    /// Whether what it is at was asked by someone else.
    fn is_at_guests(&self) -> bool {
        self.asked.as_deref().is_some_and(|asked| guests::last(asked).is_some())
    }

    /// Takes in a message of someone else's. It answers them, and what is the
    /// user's stays theirs: what it is asked, what it is doing for them, and
    /// what it does by itself.
    fn take_from(&mut self, guest: &Guest, text: String, now: Instant) -> Vec<Act> {
        let theirs = self.working && self.is_at_guests();
        let busy = self.question.is_some() || self.working && !theirs || self.compacting.is_some();
        let question = self.last_question();
        // Who has a name keeps it, unless the user says otherwise.
        let says = itself::name_in(&text).filter(|_| guest.name.is_none());
        let guest = Guest { name: guest.name.clone().or(says.clone()), ..*guest };
        self.line(By::User, text.clone(), false).who = Some(guest.shown(self.language));
        let named: Vec<Act> = says.map(|name| Act::Itself(itself::Asked::Others(itself::Others::Is(name)))).into_iter().collect();
        if !named.is_empty() && itself::asked_by_guest(&text).is_some() {
            return named;
        }
        let (left, ended) = std::mem::take(&mut self.left);
        if approval::stops(&text) {
            // What it does for the user goes on, in silence.
            return if theirs { self.stop() } else { vec![self.hush()] };
        }
        if self.goes_along() && question.is_none() && approval::goes_along(&text) {
            return self.says_again(left, ended);
        }
        let said = guests::said_by(guest.name.as_deref(), &text);
        if busy {
            self.later = Some(match self.later.take() {
                Some(before) => format!("{before}\n{said}"),
                None => said,
            });
            return named.into_iter().chain(self.says_again(left, ended)).collect();
        }
        self.writing.put_away();
        named.into_iter().chain(self.is_asked(said, question, now)).collect()
    }

    /// Whether someone else waits for it to be done with the user.
    pub fn owes_guests(&self) -> bool {
        self.later.is_some() && !self.working && !self.hearing && self.question.is_none() && self.compacting.is_none()
    }

    /// It is done: they have their turn.
    pub fn turns_to_guests(&mut self, now: Instant) -> Vec<Act> {
        if self.owes_guests() { self.give(now) } else { Vec::new() }
    }

    /// Takes in a message of the user's.
    fn take(&mut self, text: String, now: Instant) -> Vec<Act> {
        let (by, called) = (self.by.take(), self.called.take());
        if let Some(guest) = by.as_ref().filter(|guest| !guest.as_user) {
            return self.take_from(guest, text, now);
        }
        let who = by.map(|guest| guest.shown(self.language));
        let agreed = self.agreed.take();
        // These are for the application itself.
        if self.undoes && self.question.is_none() && approval::undoes(&text, self.listens()) {
            return vec![Act::Undo];
        }
        if let Some(writes) = writing::switches(&text)
            && writes == self.reads
        {
            let mut acts = vec![Act::Writes(writes)];
            acts.extend(self.writes(writes));
            return acts;
        }
        let named = self.question().filter(|question| acting::is_to_let_in(question)).and_then(|_| itself::yes_it_is(&text));
        let named = named.map(|name| itself::Asked::Others(itself::Others::LetsIn(name)));
        // Who they are with, unless the agent asked who something is.
        let is = self.nameless && self.question.is_none() && self.last_question().is_none();
        let is = is.then(|| itself::they_are(&text)).flatten();
        let named = named.or(is.map(|name| itself::Asked::Others(itself::Others::Is(name))));
        if let Some(asked) = named.or_else(|| itself::asked(&text).filter(|asked| self.is_for_itself(asked))) {
            self.line(By::User, text, false).who = who;
            return vec![Act::Itself(asked)];
        }
        if let Some(with) = saying::takes_with(&text) {
            return vec![Act::Notes(true), Act::OfVoices(OfVoices::With(with))];
        }
        if let Some(of_voices) = self.of_voices(&text) {
            self.line(By::User, text, false);
            return vec![Act::OfVoices(of_voices)];
        }
        if !self.reads && self.question.is_none() && writing::asks_to_hear(&text) && self.last_answer().is_some() {
            return self.says_last();
        }
        if let Some(takes) = saying::asks(&text).filter(|takes| *takes || self.noting) {
            return vec![Act::Notes(takes)];
        }
        if self.offers && self.question.is_none() && writing::asks_for_more(&text) {
            self.offers = false;
            self.writing.shows_more();
            return Vec::new();
        }
        let question = self.last_question();
        self.line(By::User, text.clone(), false).who = who;
        let another = self.question.as_ref().is_some_and(|(_, ask)| {
            approval::is_of_another(&text, &format!("{} {}", asking(ask, self.language), ask.name))
        });
        let verdict = match &self.question {
            Some((_, ask)) => approval::answers(&text, &asking(ask, self.language)),
            None => approval::verdict(&text),
        };
        let verdict = verdict.filter(|_| !approval::stops(&text) && !another);
        if let (Some((asked, ask)), Some(verdict), true) =
            (&self.question, verdict, self.approves_aloud)
        {
            // What the voice itself was saying allows nothing.
            let echo = self.is_echo(&text, consent::weighs(asked, ask) == Weight::Grave);
            if verdict == Verdict::Deny || !echo && self.may_allow(asked, ask) {
                return self.answer(match verdict {
                    Verdict::Allow => Answer::Allow,
                    Verdict::Deny => Answer::Deny,
                });
            }
            // It may have answered something else: it is asked again.
            let again = asking(ask, self.language);
            let mut acts = vec![self.hush()];
            acts.extend(self.say(again));
            if !self.working {
                acts.extend(self.said_all());
            }
            return acts;
        }
        // What it is a yes to may be asked next.
        if verdict == Some(Verdict::Allow) && self.question.is_none() {
            let echo = self.is_echo(&text, true);
            let before = self.lines.iter().rev().skip(1);
            let said = before.take_while(|line| line.by != By::User).any(|line| line.by == By::Agent);
            self.agreed = (!echo && (question.is_some() || said && self.listens()))
                .then_some(Agreed { at: now, asked: question.is_some() })
                .or(agreed.filter(|_| approval::goes_along(&text)));
        }
        // Whoever asks beside the conversation asks again, once what they say
        // instead is answered; those of its own wait for no turn.
        let beside = self.question().and_then(acting::is_beside);
        // Who writes needs no microphone to be.
        let waits = |question: &Question| {
            acting::is_to_hear(question)
                || acting::is_to_learn(question)
                || acting::is_to_let_in(question)
                || acting::is_of_names(question)
                || acting::is_of_sent(question).is_some()
        };
        if beside.is_some() || self.question().is_some_and(waits) {
            self.close_question();
        }
        if approval::stops(&text) {
            let idle = !self.works() && !self.speaking && self.compacting.is_none();
            if beside.is_some() || idle && self.behind == 1 {
                return vec![self.hush(), Act::Ends(beside)];
            }
            // The agent knows them, and asks which.
            if !idle || self.behind == 0 {
                return self.stops_all();
            }
        }
        // To "one moment", they may say "all right".
        if self.goes_along() && question.is_none() && self.question.is_none() && approval::goes_along(&text) {
            return Vec::new();
        }
        self.writing.put_away();
        let text = match called {
            Some(name) => format!("{name}, {text}"),
            None => text,
        };
        if self.compacting.is_some() {
            return self.keep(text, question);
        }
        self.is_asked(text, question, now)
    }

    /// It is asked `text`, after `question` of its own when it asked one: that
    /// comes before anything else.
    fn is_asked(&mut self, text: String, question: Option<String>, now: Instant) -> Vec<Act> {
        // One of the agent's own questions ends with its turn: they said
        // something else than an answer.
        let asked = self.question.as_ref().is_some_and(|(question, _)| !acting::is_own(question));
        if self.listens() && !asked && (self.tools > 0 || self.at_steps) {
            return self.meanwhile(text);
        }
        self.asked_at = Some(now);
        self.timing = Timing::default();
        // One that was stopped isn't gone on with.
        let cut = if self.follows.unseen {
            false
        } else if self.working {
            !self.cancelled || self.next.is_some()
        } else {
            self.next.is_some() && self.follows.cut
        };
        self.did &= cut;
        self.follows = Follows {
            cut,
            question,
            midway: self.did,
            waited: self.follows.waited && self.next.is_some(),
            again: self.follows.again.take().filter(|_| self.next.is_some()),
            woken: false,
            unseen: false,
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

    /// What `text` says of who speaks, when it is of someone who does: anything
    /// else is for the agent.
    fn of_voices(&self, text: &str) -> Option<OfVoices> {
        let asked = self.question.is_some() || self.last_question().is_some();
        let is_there = |by: &notes::By| self.there.contains(by);
        let is_called = |name: &String| self.there.iter().any(|by| by.is_called(name));
        let of = saying::of_voices(text).filter(|of| match of {
            OfVoices::Is(number, _) | OfVoices::IsMe(number) => is_there(&notes::By::Voice(*number)),
            OfVoices::Are(names) => {
                !asked && names.iter().all(|name| self.there.iter().any(|by| is_likely(by) && by.is_called(name)))
            }
            // To the question of who was there, it is an answer.
            OfVoices::IsNot(name) => {
                let theirs = self.question().is_some_and(acting::is_of_names);
                (theirs || !asked) && is_called(name)
            }
            OfVoices::With(_) | OfVoices::Instead(_) => false,
        });
        let of_one = self.question.as_ref().is_some_and(|(question, ask)| acting::is_of_names(question) && acting::asks_of_one(ask));
        let of = of_one.then(|| saying::instead(text)).flatten().map(OfVoices::Instead).or(of);
        let with = || saying::with(text, self.asks_who).filter(|_| self.asks_who || self.noting && !asked);
        of.or_else(|| with().map(OfVoices::With))
    }

    /// The last answer, when nothing was said since but by the user.
    fn last_answer(&self) -> Option<&str> {
        let line = self.lines[..self.end()].iter().rev().find(|line| line.by == By::Agent)?;
        (!line.going && !line.failed && !line.text.trim().is_empty()).then_some(line.text.as_str())
    }

    /// Says the last answer, though it answers in writing: that once.
    fn says_last(&mut self) -> Vec<Act> {
        let Some(answer) = self.last_answer().map(String::from) else { return Vec::new() };
        let mut acts = vec![self.silence()];
        let mut pieces = Pieces::default();
        let mut all = pieces.push(&answer);
        all.extend(pieces.finish());
        let reads = std::mem::replace(&mut self.reads, true);
        for piece in all {
            acts.extend(self.say(piece));
        }
        self.reads = reads;
        acts.extend(self.said_all());
        acts
    }

    /// Takes in what the user said while the agent acts: it is told, and goes
    /// on or not.
    fn meanwhile(&mut self, text: String) -> Vec<Act> {
        self.follows = Follows {
            cut: true,
            ..Follows::default()
        };
        self.close_question();
        self.kept = true;
        self.then(text);
        vec![self.hush(), Act::Meanwhile]
    }

    /// What is next, to be told to the agent during its turn.
    pub fn steers(&mut self, now: Instant) -> Option<String> {
        let text = self.next.take()?;
        self.given(now);
        self.asks_too(&text);
        self.steered = true;
        Some(text)
    }

    /// The agent is asked `text` too, before it has answered.
    fn asks_too(&mut self, text: &str) {
        self.asked = Some(match self.asked.take() {
            Some(before) => format!("{before}\n{text}"),
            None => text.into(),
        });
    }

    /// The agent can't be told `text` during its turn: it is stopped, and
    /// told after.
    pub fn cuts(&mut self, text: String, now: Instant) -> Vec<Act> {
        self.steered = false;
        self.follows.midway = self.did;
        self.then(text);
        let mut acts: Vec<Act> = self.cancel().into_iter().collect();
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
        let Some(text) = self.next.take().or_else(|| self.takes_later(now)) else {
            return Vec::new();
        };
        self.working = true;
        self.given(now);
        self.asked = Some(text.clone());
        vec![Act::Prompt(text)]
    }

    /// What someone else asked while it was at something of the user's, once
    /// nothing of theirs is left.
    fn takes_later(&mut self, now: Instant) -> Option<String> {
        let text = self.later.take()?;
        self.did = false;
        self.follows = Follows::default();
        self.asked_at = Some(now);
        self.timing = Timing::default();
        Some(text)
    }

    /// What the user said leaves for the agent.
    pub fn leaves(&mut self, now: Instant) {
        if self.timing.given.is_none()
            && let Some(asked) = self.asked_at
        {
            self.timing.given = Some(now - asked);
            log::info!("answer: given to the agent after {:?}", now - asked);
        }
    }

    /// What was next is given to the agent.
    fn given(&mut self, now: Instant) {
        self.quietly = false;
        self.writing.begins(!self.reads);
        self.offers = false;
        self.unsaid = None;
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
        acts.extend(self.excuses());
        acts
    }

    /// Tells the user why they wait. Once: they know, whatever else they say.
    fn excuses(&mut self) -> Vec<Act> {
        if std::mem::replace(&mut self.excused, true) {
            return Vec::new();
        }
        let excuse = self.language.pick(
            "One moment, I'm tidying up my memory. I'll answer you right after.",
            "Un instant, je range ma mémoire. Je vous réponds juste après.",
        );
        self.explains(excuse)
    }

    /// Tells the user `why` they wait for the answer, which comes after it.
    pub fn explains(&mut self, why: &str) -> Vec<Act> {
        if self.reads && !self.quietly {
            return self.say(why.into());
        }
        self.writing.parts();
        self.writing.adds(why);
        self.writing.parts();
        self.writing.flushed();
        Vec::new()
    }

    /// Has the agent go on with `text`, which nobody said, while nothing is
    /// said nor asked: what it waited for has come. Its answer is only written
    /// when it isn't to be `aloud`.
    pub fn wakes(&mut self, text: String, aloud: bool, now: Instant) -> Vec<Act> {
        let mut acts = vec![self.hush()];
        self.did = false;
        self.asked_at = Some(now);
        self.timing = Timing::default();
        self.follows = Follows { woken: true, ..Follows::default() };
        self.then(text);
        acts.extend(self.give(now));
        self.is_quiet_of(aloud);
        acts
    }

    /// The agent goes on by itself, while nothing is said nor asked: what it
    /// says and does next is a turn as any other.
    pub fn begins_itself(&mut self, aloud: bool, now: Instant) -> Vec<Act> {
        if self.working {
            return Vec::new();
        }
        let acts = vec![self.hush()];
        self.working = true;
        self.cancelled = false;
        self.did = false;
        self.asked = None;
        self.asked_at = None;
        self.timing = Timing::default();
        self.follows = Follows::default();
        self.given(now);
        self.is_quiet_of(aloud);
        acts
    }

    fn is_quiet_of(&mut self, aloud: bool) {
        self.quietly = !aloud;
        if self.quietly && self.reads {
            self.writing.begins(true);
        }
    }

    /// Whether the user is speaking.
    pub fn hears(&self) -> bool {
        self.hearing
    }

    /// Takes in whether the agent has steps to do on the screen.
    pub fn at_steps(&mut self, at_steps: bool) {
        self.at_steps = at_steps;
        self.did |= at_steps;
    }

    /// What is kept, for it to be given with what came of the agent's
    /// steps, which it was to go on from.
    pub fn joins(&mut self, now: Instant) -> Option<String> {
        if !self.listens() || self.hearing {
            return None;
        }
        let text = self.next.take()?;
        self.given(now);
        self.asks_too(&text);
        self.follows.cut = true;
        Some(text)
    }

    /// Takes in that the agent compacts what it remembers, or is done.
    fn compacts(&mut self, going: bool, now: Instant) -> Vec<Act> {
        if !going {
            let waited = self.compacting.is_some() && self.next.is_some();
            self.compacted();
            if !waited || !self.listens() {
                return self.give(now);
            }
            if self.did {
                // In the middle of a task, it goes on, and is told. If they are
                // speaking, it is once it is done.
                return if self.hearing { Vec::new() } else { vec![Act::Meanwhile] };
            }
            // It would answer what they asked before they waited.
            self.follows.waited = true;
            let mut acts: Vec<Act> = self.cancel().into_iter().collect();
            acts.extend(self.give(now));
            return acts;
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

    /// Whether the user waits for an answer without being told why. While they
    /// speak, they don't wait.
    fn owes_excuse(&self) -> bool {
        self.listens() && !self.excused && !self.hearing
    }

    /// When something is to be done of a compaction that lasts: see
    /// [`Talk::late`].
    pub fn due(&self) -> Option<Instant> {
        self.compacting
            .map(|since| since + if self.owes_excuse() { EXCUSED } else { LONGEST_COMPACTION })
    }

    /// Tells the user what they wait for, once they do. And goes on without the
    /// end of a compaction that was never told.
    pub fn late(&mut self, now: Instant) -> Vec<Act> {
        if self.due().is_some_and(|due| due <= now) {
            if self.owes_excuse() {
                return self.excuses();
            }
            log::warn!("agent: the end of its compaction was never told");
            return self.compacts(false, now);
        }
        Vec::new()
    }

    /// What the agent's last words ask, when nothing was said since.
    fn last_question(&self) -> Option<String> {
        let being_said = |line: &Line| line.by == By::User && line.going;
        let line = self.lines.iter().rev().find(|line| line.by != By::Notice && !being_said(line))?;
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
        self.at_steps = false;
        self.acting = false;
        self.yielding = false;
        self.teaching = false;
        for line in &mut self.lines {
            if line.going && line.by != By::User {
                line.going = false;
                line.failed = true;
            }
        }
        Some(Act::Cancel)
    }

    /// The user stops it all, what the agent left to go on as well.
    pub fn stops_all(&mut self) -> Vec<Act> {
        if self.working && self.follows.unseen {
            // That is what it does.
            return vec![self.hush()];
        }
        let (works, speaks) = (self.works(), self.speaking);
        let mut acts = self.stop();
        // When it only speaks, they want it to be quiet.
        if works || !speaks {
            acts.push(Act::EndsLeft(!works));
        }
        acts
    }

    /// The agent is given `text`, to end what it left. They stopped it all, and
    /// see nothing of that.
    pub fn ends_left(&mut self, text: String, now: Instant) -> Vec<Act> {
        self.did = false;
        self.follows = Follows { woken: true, unseen: true, ..Follows::default() };
        self.then(text);
        self.give(now)
    }

    /// Stops the voice and the agent.
    pub fn stop(&mut self) -> Vec<Act> {
        self.later = None;
        self.next = None;
        self.asked = None;
        self.steered = false;
        self.writing.put_away();
        let mut acts = vec![self.hush()];
        if self.working {
            acts.extend(self.cancel());
        } else if self.compacting.is_some() {
            self.compacted();
            acts.push(Act::Cancel);
        }
        acts
    }

    /// Takes in which piece of what it was given the voice is in.
    pub fn reaches(&mut self, piece: usize) {
        self.reached = piece;
    }

    /// Where the voice is in what the agent wrote: at the beginning of what
    /// it is saying.
    fn voice_is_at(&self) -> Option<usize> {
        let last = self.starts.len().checked_sub(1)?;
        let at = if self.sounded { self.reached.min(last) } else { 0 };
        self.speaking.then(|| self.starts[at])
    }

    /// Whether the rest of what is written can be asked for.
    pub fn offers(&mut self, offers: bool) {
        self.offers = offers;
    }

    /// Answers in writing from now on, or aloud. The answer under way goes on
    /// the other way: a sentence the voice is cut in is written whole, one
    /// that is being written is so to its end.
    pub fn writes(&mut self, writes: bool) -> Vec<Act> {
        if writes != self.reads {
            return Vec::new();
        }
        self.reads = !writes;
        if writes {
            let from = self.unsaid.take().or_else(|| self.voice_is_at());
            self.writing.written_from(from.unwrap_or(self.writing.cut()));
            return vec![self.silence()];
        }
        self.writing.said();
        if self.working {
            vec![Act::Warm]
        } else {
            Vec::new()
        }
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
        self.question.take().map(|(question, _)| question)
    }

    /// What the user is asked can't wait for them any more.
    pub fn puts_off(&mut self) {
        self.close_question();
    }

    /// Whether the user is being asked something.
    pub fn asks(&self) -> bool {
        self.question.is_some()
    }

    /// Whether what it said last ends with a question to the user.
    pub fn asked_last(&self) -> bool {
        self.last_question().is_some()
    }

    /// How an answer to what they are asked out loud is known, and whether it
    /// can be taken at once.
    pub fn awaits(&self) -> Option<(String, bool)> {
        let (question, ask) = self.question.as_ref().filter(|_| self.approves_aloud)?;
        Some((asking(ask, self.language), consent::weighs(question, ask) != Weight::Grave))
    }

    /// What they are asked.
    pub fn question(&self) -> Option<&Question> {
        self.question.as_ref().map(|(question, _)| question)
    }

    /// Whether nothing is said nor heard, and something may be asked of the
    /// user beside what the agent does.
    pub fn is_quiet(&self) -> bool {
        !self.hearing && !self.speaking && self.compacting.is_none() && self.question.is_none()
    }

    /// Tells the user something by itself, out loud when it is `aloud`.
    pub fn tells(&mut self, text: &str, aloud: bool) -> Vec<Act> {
        self.line(By::Agent, text, false);
        self.says_beside(text, aloud)
    }

    /// Says `text`, that isn't of the answer under way when there is one.
    fn says_beside(&mut self, text: &str, aloud: bool) -> Vec<Act> {
        if !aloud {
            return Vec::new();
        }
        // The rest of the answer comes after it.
        if self.working {
            let mut acts = self.flush();
            acts.extend(self.say(text.into()));
            return acts;
        }
        let mut acts = vec![self.hush()];
        acts.extend(self.say(text.into()));
        acts.extend(self.said_all());
        acts
    }

    /// Asks the user what is asked beside the conversation.
    pub fn asks_beside(&mut self, question: Question, ask: Ask, aloud: bool, now: Instant) -> Vec<Act> {
        let sentence = asking(&ask, self.language);
        self.question = Some((question, ask));
        self.question_at = Some(now);
        self.says_beside(&sentence, aloud)
    }

    /// Whether it is in the middle of something that is lost when it stops.
    pub fn is_at_work(&self) -> bool {
        self.working && (self.tools > 0 || self.at_steps || self.question.is_some())
    }

    /// Whether it was stopped, and isn't done yet.
    pub fn is_stopping(&self) -> bool {
        self.working && self.cancelled && self.next.is_none()
    }

    /// Whether the agent has something to do.
    pub fn works(&self) -> bool {
        self.working || self.next.is_some()
    }

    /// Whether the agent is busy compacting what it remembers.
    pub fn tidies(&self) -> bool {
        self.compacting.is_some()
    }

    /// Whether what the agent writes is still wanted.
    pub fn listens(&self) -> bool {
        self.working && !self.cancelled
    }

    /// Whether the agent acts on the screen, for the user to be shown so.
    pub fn acts(&mut self, acting: bool) {
        self.acting = acting;
    }

    /// The user is shown what to do, and it waits for them, or no longer.
    pub fn teaches(&mut self, teaching: bool) {
        self.teaching = teaching;
    }

    pub fn is_teaching(&self) -> bool {
        self.working && self.teaching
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
            Event::TooLate(text) => {
                // Unless they stopped it all since.
                if !std::mem::take(&mut self.steered) {
                    return Vec::new();
                }
                self.kept = true;
                self.then(text);
                return self.give(now);
            }
            Event::Asked(..)
            | Event::Options(_)
            | Event::Logins(_)
            | Event::Ready
            | Event::Lost
            | Event::Forgot
            | Event::ByItself
            | Event::AskedBehind(..)
            | Event::Titled(_) => return Vec::new(),
        };
        if let Said::Ended { failed, text, .. } = said {
            return self.agent_ended(failed, text, now);
        }
        if self.cancelled || !self.working || self.follows.unseen {
            return Vec::new();
        }
        // It writes and uses its tools again: it is done compacting, whether
        // it said so or not.
        let again = match &said {
            Said::Text { text, .. } => !text.trim().is_empty(),
            Said::ToolCalled { .. } => true,
            _ => false,
        };
        if again && self.compacting.is_some() {
            let mut acts = self.compacts(false, now);
            acts.extend(self.agent(Event::Said(said), now));
            return acts;
        }
        match said {
            Said::Text { text, .. } => {
                if self.timing.first_word.is_none() {
                    self.timing.first_word = self.asked_at.map(|at| now - at);
                }
                let end = self.end();
                let mut begins = false;
                match self.lines[..end].last_mut() {
                    Some(line) if line.by == By::Agent && line.going => line.text.push_str(&text),
                    // Between two tools, an agent may write only blanks.
                    _ if text.trim().is_empty() => {}
                    _ => {
                        self.line(By::Agent, text.trim_start(), true);
                        self.writing.parts();
                        begins = true;
                    }
                }
                self.writing.adds(&text);
                let pieces = self.pieces.push(&text);
                if begins && pieces.is_empty() && self.reads && !self.quietly {
                    // Its first sentence is whole in a moment.
                    return vec![Act::Warm];
                }
                pieces
                    .into_iter()
                    .flat_map(|piece| self.is_whole(piece))
                    .collect()
            }
            Said::ToolCalled { id, name, .. } => {
                // What was said before the tool is said while it runs.
                let acts = self.flush();
                self.end_agent_line();
                self.tools += 1;
                self.did = true;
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
        self.agreed = None;
        self.at_steps = false;
        self.acting = false;
        self.yielding = false;
        self.teaching = false;
        let of_the_agent = |question| {
            let others = acting::is_to_learn(question)
                || acting::is_to_let_in(question)
                || acting::is_of_names(question);
            acting::is_beside(question).is_none() && acting::is_of_sent(question).is_none() && !others
        };
        if self.question().is_some_and(of_the_agent) {
            self.close_question();
        }
        let cancelled = std::mem::take(&mut self.cancelled);
        if cancelled || !failed {
            self.asked = None;
        }
        self.end_agent_line();
        self.end_tools();
        if cancelled {
            return self.give(now);
        }
        let mut acts = self.flush();
        if failed {
            // They may not be looking.
            acts.extend(self.say(aloud(&why)));
            self.notice(why);
        }
        if self.next.is_some() || self.later.is_some() && !self.hearing && self.question.is_none() {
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

    /// The agent's program is gone, and why. What it was asked is kept, for
    /// [`Talk::asks_again`].
    pub fn agent_gone(&mut self, why: String) -> Vec<Act> {
        self.asked.take_if(|_| !self.working || self.cancelled);
        if let Some(next) = self.next.take() {
            self.asks_too(&next);
        }
        let asked = self.asked.take();
        self.steered = false;
        self.cancelled = false;
        self.compacted();
        let mut acts = Vec::new();
        if asked.is_some() {
            // They wait for an answer.
            acts.extend(self.flush());
            acts.extend(self.say(aloud(&why)));
        }
        self.notice(why);
        if self.working {
            acts.extend(self.agent_ended(false, String::new(), Instant::now()));
        } else {
            acts.extend(self.said_all());
        }
        self.asked = asked;
        acts
    }

    /// Another program of the agent's took up the conversation: what the one
    /// before was asked and didn't answer is asked again.
    pub fn asks_again(&mut self, now: Instant) -> Vec<Act> {
        self.compacted();
        self.steered = false;
        if self.cancelled {
            return self.agent_ended(false, String::new(), now);
        }
        let Some(asked) = self.asked.take() else {
            // What it did by itself is over with it.
            return if self.working { self.agent_ended(false, String::new(), now) } else { self.give(now) };
        };
        self.follows = Follows {
            cut: true,
            midway: self.did,
            again: Some(self.answered_so_far()),
            woken: self.follows.woken,
            ..Follows::default()
        };
        self.close_question();
        // It says the rest of a sentence it was in from its beginning.
        self.pieces = Pieces::default();
        self.writing.flushed();
        self.end_agent_line();
        for line in &mut self.lines {
            line.failed |= line.by == By::Tool && line.going;
        }
        self.end_tools();
        if !std::mem::take(&mut self.working) {
            self.asked_at = Some(now);
            self.timing = Timing::default();
        }
        self.at_steps = false;
        self.acting = false;
        self.yielding = false;
        self.teaching = false;
        let since = self.next.replace(asked);
        if let Some(since) = since {
            self.then(since);
        }
        if self.hearing {
            // They may want something else.
            return Vec::new();
        }
        // The same answer goes on.
        self.working = true;
        self.asked = self.next.take();
        self.asked.clone().map(Act::Prompt).into_iter().collect()
    }

    /// The end of what the agent wrote since the user last spoke.
    fn answered_so_far(&self) -> String {
        let since = self.lines.iter().rposition(|line| line.by == By::User && !line.going);
        let answer = self.lines[since.map_or(0, |at| at + 1)..].iter().filter(|line| line.by == By::Agent);
        let answer = answer.map(|line| line.text.trim()).collect::<Vec<_>>().join(" ");
        let long = answer.chars().count();
        answer.chars().skip(long.saturating_sub(MOST_TOLD)).collect()
    }

    /// What is written and not said yet is said.
    fn flush(&mut self) -> Vec<Act> {
        let acts = match self.pieces.finish() {
            Some(piece) => self.is_whole(piece),
            None => Vec::new(),
        };
        self.writing.flushed();
        acts
    }

    /// Takes in that a piece of what the agent writes is whole.
    fn is_whole(&mut self, piece: String) -> Vec<Act> {
        match self.writing.piece(&piece) {
            Some(start) => self.say_from(start, piece),
            None => Vec::new(),
        }
    }

    fn say(&mut self, text: String) -> Vec<Act> {
        self.say_from(self.writing.cut(), text)
    }

    /// Says `text`, that begins at `start` in what the agent wrote.
    fn say_from(&mut self, start: usize, text: String) -> Vec<Act> {
        if !self.reads || self.quietly {
            return Vec::new();
        }
        self.speaking = true;
        self.ended = false;
        self.said.push(text.clone());
        self.starts.push(start);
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
                "answer: given to the agent after {:?}, first word after {:?}, first sound after {:?}",
                self.timing.given.unwrap_or_default(),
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
            self.starts.clear();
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
        let mut acts = vec![Act::FallBack(why.clone())];
        let (left, ended) = (self.unheard(), self.ended);
        if left.is_empty() {
            acts.push(self.silence());
            self.ended = ended;
            return acts;
        }
        self.said.clear();
        self.starts.clear();
        acts.extend(self.says_again(left, ended));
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
            Failure::Other(why) => french::told_in(self.language, why),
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
pub(crate) fn worded(text: &str) -> bool {
    approval::plain(text)
        .split_whitespace()
        .any(|word| !HESITATIONS.contains(&word))
}

/// `why` something failed, as it is said: what a program reported in its own
/// words is only written.
fn aloud(why: &str) -> String {
    let is_plain = |text: &str| {
        !text.contains(|c: char| c.is_ascii_digit() || "«_/\\{}|·<>=[]".contains(c))
            && !text.split_whitespace().any(|word| word.chars().filter(|c| c.is_uppercase()).count() > 1)
    };
    let text = match why.split_once(": ") {
        Some((what, reported)) if !is_plain(reported) => format!("{}.", what.trim_end()),
        _ => why.into(),
    };
    speech::pieces::spoken(&text)
}

/// What is said to ask for `ask`.
fn asking(ask: &Ask, language: Language) -> String {
    let given = |name: &str| ask.input.get(name).and_then(serde_json::Value::as_str);
    let who = given(acting::FOR).map(|who| format!("{who}. ")).unwrap_or_default();
    // One that is a sentence already.
    if let Some(question) = given(QUESTION) {
        return format!("{who}{}", speech::pieces::spoken(question));
    }
    let asks = asking_to(ask, language);
    format!("{who}{asks}")
}

/// The same, of a tool of the agent's.
fn asking_to(ask: &Ask, language: Language) -> String {
    let short = |text: &str| -> Option<String> {
        let text = speech::pieces::spoken(text);
        let text = text.trim_end_matches(['.', ' ']);
        (!text.is_empty() && text.chars().count() <= LONGEST_ASKED).then(|| text.to_string())
    };
    let given = |name: &str| ask.input.get(name).and_then(serde_json::Value::as_str);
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
