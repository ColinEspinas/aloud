//! What the bar shows, worked out from what goes on: one thing at a time,
//! what waits for the user first.

use super::{
    approval::Approval,
    bar,
    learns::Sentence,
    one::{self, Part},
    setup::{self, Does, Step},
    written,
};
use crate::{
    ball::{Calls, Says, Spot},
    dot::Dot,
    orb::Mood,
    window::when,
    words,
};
use conversation::{
    Settings, Status,
    engine::{Agent, Shown},
    talk::By,
    under_way::{News, Stands, Then, UnderWay, What},
};
use speech::Language;
use std::time::{Duration, Instant, SystemTime};

/// How long what the application tells is shown, and an answer once it is
/// over: the time to read it.
const TOLD: Duration = Duration::from_secs(12);
fn read_in(text: &str) -> Duration {
    Duration::from_millis((text.chars().count() as u64 * 60).clamp(8_000, 40_000))
}
/// How long the last words said stay, and the ball is pleased with what it
/// did, and what was changed is said.
const LINGERS: Duration = Duration::from_millis(1100);
const PLEASED: Duration = Duration::from_millis(1700);
const CHANGED: Duration = Duration::from_millis(1700);
/// How long what is under way is told, as it begins or stands otherwise: then
/// only the ball stays, with its dot. And what is left of that once the
/// pointer leaves it.
const MOMENT: Duration = Duration::from_secs(5);
const LEFT: Duration = Duration::from_millis(1200);
/// After how long the time it takes to tidy up its memory is told.
const LONG: Duration = Duration::from_secs(3);
/// The most letters of an error that is told on the line.
const SHORT: usize = 46;
/// The last words heard may still change.
const UNSURE: usize = 2;

/// What is at the end of the words, or alone beside the ball.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum End {
    /// The window it is about, by its title: it isn't pressed.
    Window,
    /// The key that is held.
    Key,
    Stop,
    /// Ends one of what is under way.
    Ends(u64),
    Retry,
    ShowMe(u64),
    Undo(u64),
    /// What was left alone was from the user.
    WasMe(u64),
    /// The window, on the notes that are ready.
    Open,
    TakeNotes,
    /// The step a lesson is at is done for the user.
    DoIt(u64),
    /// Turns the microphone off, or on again.
    Microphone,
}

/// What is beside the ball, before the words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    /// How it answers: the speaker, or the two letters.
    Answers,
    /// Notes are taken.
    Red,
}

/// What the bar becomes when a line isn't enough.
#[derive(Clone, Debug, PartialEq)]
pub enum Card {
    /// What waits for a yes, in the one form every question has.
    Approval(Approval),
    Step(Step),
    /// What the user reads aloud, for their voice to be known.
    Reads(Sentence),
    Told(String),
    Answer(String),
    /// The field to write in, and all there is behind the ball.
    One(Vec<Part>),
}

impl Card {
    /// Whether it is the same one, with something new in it.
    pub fn is_as(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Step(one), Self::Step(other)) => one.title == other.title,
            (Self::Answer(_), Self::Answer(_)) | (Self::One(_), Self::One(_)) | (Self::Reads(_), Self::Reads(_)) => true,
            (Self::Approval(one), Self::Approval(other)) => one.is_as(other),
            _ => self == other,
        }
    }
}

impl Card {
    /// How wide it is.
    pub fn wide(&self) -> f32 {
        match self {
            Self::Approval(_) | Self::Reads(_) | Self::One(_) => bar::ONE,
            Self::Step(_) | Self::Told(_) | Self::Answer(_) => bar::CARD,
        }
    }

    /// What is asked, on a card of its own or over the field.
    pub fn asked(&self) -> Option<&Approval> {
        match self {
            Self::Approval(asked) => Some(asked),
            Self::One(parts) => parts.iter().find_map(|part| match part {
                Part::Asks(asked) => Some(asked),
                _ => None,
            }),
            _ => None,
        }
    }

    /// All of its words, for who doesn't see it.
    fn read(&self, language: Language) -> Option<String> {
        let all = match self {
            Self::Approval(asked) => asked.read(language),
            Self::Step(step) => [step.title.as_str(), &step.why].join("\n"),
            Self::Reads(sentence) => sentence.read(language),
            Self::Told(words) | Self::Answer(words) => words.clone(),
            // Each of its parts says what it holds. That a question came is
            // told all the same.
            Self::One(_) => self.asked()?.read(language),
        };
        Some(all.trim().to_string())
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Show {
    pub mood: Mood,
    pub says: Says,
    /// They are about what waits, or goes on by itself: they are fainter.
    pub quiet: bool,
    /// The words come one by one: room is made ahead of them.
    pub leads: bool,
    /// How long it has been, how far it is, or what else there is to say.
    pub since: Option<String>,
    /// The user is asked that, and can answer or not.
    pub asks: bool,
    pub mark: Option<Mark>,
    /// The title of the window it is about.
    pub window: Option<String>,
    pub ends: Vec<End>,
    pub card: Option<Card>,
    /// What the ball has at its side.
    pub dot: Option<Dot>,
}

impl Show {
    /// Whether something of it is there for the user to read or answer, and
    /// would be lost to them if it went away. What is left to set up would be
    /// there again.
    pub fn waits(&self) -> bool {
        let lost = |end: &End| {
            matches!(end, End::ShowMe(_) | End::Undo(_) | End::WasMe(_) | End::Open | End::TakeNotes | End::DoIt(_))
        };
        let card = self.card.as_ref().is_some_and(|card| !matches!(card, Card::Step(_)));
        card || self.asks || self.ends.iter().any(lost)
    }

    /// What a screen reader finds in the pill, and whether it says it as it
    /// comes: what waits for the user, or went wrong. What is heard, or said
    /// by the voice, isn't said a second time.
    pub fn read(&self, status: Status, language: Language) -> Option<(String, bool)> {
        if let Some(card) = &self.card {
            let comes = !matches!(card, Card::Answer(_));
            return card.read(language).map(|words| (words, comes));
        }
        let calls = self.ends.iter().any(|end| {
            matches!(
                end,
                End::Retry | End::ShowMe(_) | End::Undo(_) | End::WasMe(_) | End::Open | End::TakeNotes
            )
        });
        let words = match (self.says.text.trim(), &self.says.who) {
            ("", _) => words::status(status, language).to_string(),
            (words, None) => words.to_string(),
            (words, Some(who)) => format!("{who}{} {words}", language.pick(":", " :")),
        };
        if let Some(asks) = self.since.as_ref().filter(|_| self.asks) {
            return Some((format!("{words}. {asks}"), true));
        }
        let dot = match self.dot {
            None => return Some((words, calls)),
            Some(Dot::Goes) => language.pick("Something is under way", "Quelque chose est en cours"),
            Some(Dot::Notes) => language.pick("Taking notes", "Prise de notes"),
        };
        Some((format!("{words}. {dot}"), calls))
    }
}

/// What is looked at.
#[derive(Clone, Copy)]
pub struct Seen<'a> {
    pub shown: &'a Shown,
    pub settings: &'a Settings,
    /// What the application itself had to tell.
    pub news: &'a [String],
    /// How many conversations the user began after the first.
    pub begun: u32,
    pub hidden: bool,
    /// The user's pointer is on the bar.
    pub over: bool,
    /// They write, in the one card.
    pub writing: bool,
    /// Which of what is under way they look at there.
    pub opened: Option<u64>,
    /// What time it is.
    pub clock: SystemTime,
    /// The ball is out: what it says is beside it.
    pub out: bool,
}

/// What the user changed, said for a moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Changed {
    /// How the answers come.
    Answers,
    /// The conversation is another.
    Conversation,
}

/// What was, and for how long it still counts.
#[derive(Debug, Default)]
pub struct Past {
    /// How many times the application told something, and the last.
    tellings: usize,
    told: Option<(String, Instant)>,
    /// How much of the application's own news was told.
    news: usize,
    /// The pill was put away.
    away: bool,
    /// The answer that is over, until it is read, and the one put away.
    over: Option<(String, Instant)>,
    read: Option<String>,
    /// The step put away.
    declined: Option<String>,
    status: Status,
    saying: Option<String>,
    said: Option<(String, Instant)>,
    /// It did something for what was last asked.
    asked: usize,
    worked: bool,
    pleased: Option<Instant>,
    tidies: Option<Instant>,
    writes: Option<bool>,
    aloud: bool,
    changed: Option<(Changed, Instant)>,
    begun: u32,
    /// What was asked for at the first start and is under way, and why it
    /// didn't come.
    awaited: Option<Does>,
    failed: Option<(Does, String)>,
    /// How each of what is under way stood, the one that is told, and until
    /// when, once it could be read.
    stood: Vec<(u64, Stands, String)>,
    tells: Option<(u64, Option<Instant>)>,
    /// A call began: notes are offered, once, until then.
    in_call: bool,
    offers: Option<Option<Instant>>,
    /// The news the user did something about.
    done: Option<News>,
}

/// What the bar tells by itself, between two sentences of the conversation:
/// some news, or what is under way.
struct Beside {
    says: Says,
    quiet: bool,
    since: Option<String>,
    asks: bool,
    red: bool,
    window: Option<String>,
    ends: Vec<End>,
    mood: Mood,
}

impl Beside {
    fn new(text: impl Into<String>, mood: Mood, ends: Vec<End>) -> Self {
        Self {
            says: Says { text: text.into(), ..Says::default() },
            quiet: false,
            since: None,
            asks: false,
            red: false,
            window: None,
            ends,
            mood,
        }
    }
}

/// Whether nothing goes on until what is missing is there.
fn is_first(shown: &Shown) -> bool {
    !setup::hears(shown) || shown.agent != Agent::Ready
}

fn busy(status: Status) -> bool {
    matches!(
        status,
        Status::Thinking | Status::Working | Status::Speaking | Status::Asking | Status::Yielding
    )
}

fn calm(status: Status) -> bool {
    matches!(status, Status::Listening | Status::Muted)
}

/// Whether the agent compacts what it remembers, and nothing else goes on.
fn tidies(shown: &Shown) -> bool {
    shown.view.compacting && matches!(shown.view.status, Status::Thinking | Status::Working)
}

impl Past {
    /// Takes in that something changed.
    pub fn follows(&mut self, seen: &Seen, now: Instant) {
        let view = &seen.shown.view;
        let count = |by: By| view.lines.iter().filter(|line| line.by == by).count();
        let notices = count(By::Notice);
        let more = notices > self.tellings;
        if more
            && let Some(last) = view.lines.iter().rfind(|line| line.by == By::Notice)
        {
            self.told = Some((last.text.clone(), now + TOLD));
        }
        self.tellings = notices;
        self.follows_what_is_missing(seen, more);
        if seen.hidden && !std::mem::replace(&mut self.away, seen.hidden) {
            // What it told as it went isn't told as it comes back.
            self.told = None;
        }
        self.away = seen.hidden;
        // Its time begins once it can be read.
        if self.news < seen.news.len()
            && !seen.hidden
            && !matches!(self.step(seen), Some((step, true)) if step.progress.is_none())
        {
            self.told = Some((seen.news[self.news..].join(" "), now + TOLD));
            self.news = seen.news.len();
        }

        // An answer that is over stays for as long as it takes to read, and
        // not less while the user is on it.
        match self.answer(seen) {
            Some(answer) if calm(view.status) => match &mut self.over {
                Some((over, until)) if *over == answer => {
                    if seen.over {
                        *until = (*until).max(now + TOLD / 4);
                    } else if now >= *until {
                        self.read = Some(answer);
                        self.over = None;
                    }
                }
                _ => {
                    let until = now + read_in(&answer);
                    self.over = Some((answer, until));
                }
            },
            _ => self.over = None,
        }

        let users = count(By::User);
        if users != self.asked {
            (self.asked, self.worked, self.pleased) = (users, false, None);
        }
        if view.status == Status::Working && !view.compacting {
            self.worked = true;
        }
        if calm(view.status) && busy(self.status) {
            self.said = self.saying.take().map(|said| (said, now + LINGERS));
            let failed = view
                .lines
                .iter()
                .rev()
                .take_while(|line| line.by != By::User)
                .any(|line| line.failed);
            if std::mem::take(&mut self.worked) && !failed {
                self.pleased = Some(now + PLEASED);
            }
        }
        if !calm(view.status) {
            (self.said, self.pleased) = (None, None);
        }
        self.status = view.status;
        self.saying.clone_from(&seen.shown.saying);
        self.tidies = tidies(seen.shown).then(|| self.tidies.unwrap_or(now));

        // In a call it is asked to be heard, or to write again, with no setting
        // changed. That it is over isn't told.
        let asked = std::mem::replace(&mut self.aloud, seen.shown.aloud) != seen.shown.aloud;
        if self
            .writes
            .is_some_and(|writes| writes != seen.settings.writes)
            || asked && seen.shown.is_among_others()
        {
            self.changed = Some((Changed::Answers, now + CHANGED));
        }
        if std::mem::replace(&mut self.begun, seen.begun) != seen.begun {
            self.changed = Some((Changed::Conversation, now + CHANGED));
            // It was of the one before.
            (self.said, self.pleased) = (None, None);
        }
        self.writes = Some(seen.settings.writes);
        self.forgets(now);
        self.follows_what_goes_on(seen, now);
    }

    /// Has what begins, or stands otherwise, told for a moment.
    fn follows_what_goes_on(&mut self, seen: &Seen, now: Instant) {
        let shown = seen.shown;
        let stands = |one: &UnderWay| {
            // A lesson is told again at each of its steps.
            let step = if one.what == What::Lesson { one.now.clone() } else { String::new() };
            (one.id, one.stands, step)
        };
        for one in &shown.under_way {
            // The rest is told by who runs it.
            let told = matches!(one.what, What::Behind { .. } | What::Notes { .. } | What::Lesson)
                && matches!(one.stands, Stands::Goes | Stands::GivesWay);
            if told && !self.stood.contains(&stands(one)) {
                self.tells = Some((one.id, None));
            }
        }
        self.stood = shown.under_way.iter().map(stands).collect();
        self.tells = self.tells.filter(|(id, _)| shown.under_way.iter().any(|one| one.id == *id));
        if std::mem::replace(&mut self.in_call, shown.in_call) != shown.in_call {
            self.offers = shown.in_call.then_some(None);
        }
        let taken = shown.under_way.iter().any(|one| matches!(one.what, What::Notes { .. }));
        if taken {
            self.offers = None;
        }
        if self.done.is_some() && self.done != shown.news {
            self.done = None;
        }

        // Its time begins once it can be read, and waits under the pointer.
        let read = calm(shown.view.status)
            && !(seen.hidden || seen.writing)
            && shown.view.asked.is_none()
            && self.told.is_none()
            && self.said.is_none()
            && self.news(seen).is_none();
        let goes_on = |until: Option<Instant>, long: Duration| match until {
            None => Some(read.then_some(now + long)),
            Some(until) if seen.over && now < until => Some(Some(until.max(now + LEFT))),
            Some(until) => (now < until).then_some(Some(until)),
        };
        self.tells = self.tells.and_then(|(id, until)| Some((id, goes_on(until, MOMENT)?)));
        self.offers = self.offers.and_then(|until| goes_on(until, TOLD));
    }

    /// What it says by itself, until the user did something about it.
    fn news<'a>(&self, seen: &Seen<'a>) -> Option<&'a News> {
        seen.shown.news.as_ref().filter(|news| self.done.as_ref() != Some(*news))
    }

    /// The user did what there was to do about it.
    pub fn is_done(&mut self, news: Option<&News>) {
        self.done = news.cloned();
    }

    /// What the bar tells by itself now.
    fn beside(&self, seen: &Seen) -> Option<Beside> {
        let (shown, status) = (seen.shown, seen.shown.view.status);
        let language = seen.settings.manner.language;
        if seen.hidden || shown.view.asked.is_some() || self.is_first(seen) {
            return None;
        }
        // What is heard takes its place, word by word.
        let heard = shown.view.lines.last().is_some_and(|line| line.by == By::User && line.going);
        if shown.held && (calm(status) || status == Status::Hearing && !heard) {
            let words = language.pick("Let go to send", "Relâchez pour envoyer");
            let key = words::one_key(&seen.settings.key, language);
            let ends = if key.is_empty() { Vec::new() } else { vec![End::Key] };
            return Some(Beside { quiet: true, ..Beside::new(words, Mood::Listens, ends) });
        }
        // At the first start, what it needs isn't there yet.
        let first = matches!(self.step(seen), Some((_, true)));
        if let Some(news) = self.news(seen)
            && (calm(status) || status == Status::Speaking || first)
        {
            let ends = match news.then {
                Then::Nothing => Vec::new(),
                Then::ShowMe => vec![End::ShowMe(news.id)],
                Then::Undo => vec![End::Undo(news.id)],
                Then::Open => vec![End::Open],
                // It goes on as it was: it is said in passing.
                Then::WasMe => {
                    let ends = vec![End::WasMe(news.id)];
                    let mood = if calm(status) { Mood::Waits } else { Mood::Speaks };
                    return Some(Beside { quiet: true, ..Beside::new(news.text.clone(), mood, ends) });
                }
            };
            let mood = match status {
                Status::Speaking => Mood::Speaks,
                // It would like something, and goes on without it.
                _ if news.text.ends_with('?') => Mood::Asks,
                _ => Mood::Pleased,
            };
            return Some(Beside::new(news.text.clone(), mood, ends));
        }
        if !calm(status) || self.changed.is_some() || self.said.is_some() {
            return None;
        }
        if let Some(beside) = shown.under_way.iter().find_map(|one| self.stays(one, seen)) {
            return Some(beside);
        }
        if let Some((id, _)) = self.tells
            && let Some(one) = shown.under_way.iter().find(|one| one.id == id)
        {
            return Some(told(one, seen));
        }
        self.offers.is_some().then(|| {
            let words = language.pick("Quiet during your call", "En silence pendant votre appel");
            Beside::new(words, Mood::Sleeps, vec![End::TakeNotes])
        })
    }

    /// What is told of one of them for as long as it is so: what the user
    /// waits for, follows, or couldn't know.
    fn stays(&self, one: &UnderWay, seen: &Seen) -> Option<Beside> {
        let language = seen.settings.manner.language;
        match (&one.what, one.stands) {
            (What::Notes { .. }, Stands::Ends) => {
                let mut beside = Beside::new(one.name.clone(), Mood::Thinks, Vec::new());
                beside.says.shimmers = true;
                Some(beside)
            }
            // Why nothing more is written down. What there is to do about it
            // is in the card.
            (What::Notes { .. }, Stands::Goes) if !one.now.is_empty() => {
                let why = one.now.split(". ").next().unwrap_or_default().trim_end_matches('.');
                Some(Beside { red: true, ..Beside::new(why, Mood::Waits, vec![End::Ends(one.id)]) })
            }
            // They may say it, or not: it goes by itself.
            (What::Notes { .. }, Stands::Goes) if seen.shown.notes.as_ref().is_some_and(|notes| notes.asks_who) => {
                let asks = language.pick("Who is with you?", "Qui est avec vous\u{a0}?");
                Some(Beside { since: Some(asks.into()), asks: true, ..told(one, seen) })
            }
            (What::Lesson, Stands::Goes) if !one.now.is_empty() => {
                // It says the step, then waits for the user to do it.
                let says = self.tells.is_some_and(|(id, _)| id == one.id);
                let mood = if says { Mood::Speaks } else { Mood::Waits };
                let beside = Beside::new(one.now.clone(), mood, vec![End::DoIt(one.id)]);
                Some(Beside { since: one::steps(one.far, language), ..beside })
            }
            _ => None,
        }
    }

    /// Keeps why what was asked for at the first start didn't come: its card
    /// stands before all that is told, and the reason would never be seen.
    fn follows_what_is_missing(&mut self, seen: &Seen, told: bool) {
        let shown = seen.shown;
        let Some((does, under_way)) = setup::wanted(shown).filter(|_| is_first(shown)) else {
            (self.awaited, self.failed) = (None, None);
            return;
        };
        let ended = !under_way && self.awaited == Some(does);
        self.awaited = under_way.then_some(does);
        self.failed = self.failed.take().filter(|(of, _)| *of == does && !under_way);
        if under_way || !(told || ended) {
            return;
        }
        // The same reason twice in a row is one line of the conversation.
        let last = shown.view.lines.last().filter(|line| line.by == By::Notice);
        let why = match last {
            Some(line) => Some(line.text.clone()),
            None if does == Does::SignIn && ended => {
                Some(setup::not_signed_in(seen.settings.manner.language).into())
            }
            None => None,
        };
        if let Some(why) = why {
            self.failed = Some((does, why));
            self.told = None;
        }
    }

    /// What had its time is no longer.
    fn forgets(&mut self, now: Instant) {
        self.told = self.told.take().filter(|(_, until)| now < *until);
        self.said = self.said.take().filter(|(_, until)| now < *until);
        self.pleased = self.pleased.filter(|until| now < *until);
        self.changed = self.changed.filter(|(_, until)| now < *until);
    }

    /// The user puts `card` away.
    pub fn puts_away(&mut self, card: &Card) {
        match card {
            Card::Told(_) => self.told = None,
            Card::Answer(answer) => self.read = Some(answer.clone()),
            Card::Step(step) => self.declined = Some(step.title.clone()),
            Card::Approval(_) | Card::Reads(_) | Card::One(_) => {}
        }
    }

    /// The answer to read, when there is one.
    fn answer(&self, seen: &Seen) -> Option<String> {
        // It is written on the screen itself.
        let silent = seen.settings.writes || seen.shown.is_written();
        if silent && crate::native::WRITES_ON_SCREEN {
            return None;
        }
        written::answer(&seen.shown.view.lines, silent)
            .filter(|answer| self.read.as_ref() != Some(answer))
    }

    /// What is missing, and whether nothing goes on until it is there. A
    /// voice that is to come isn't that: another speaks until then.
    fn step(&self, seen: &Seen) -> Option<(Step, bool)> {
        let first = is_first(seen.shown);
        let language = seen.settings.manner.language;
        let step = setup::step(seen.shown, seen.settings)
            .map(|step| match (&self.failed, step.action) {
                (Some((failed, why)), Some((_, does))) if *failed == does => {
                    (step.failed(why, language), first)
                }
                _ => (step, first),
            })
            .or_else(|| Some((setup::no_sound(seen.shown, seen.settings)?, false)))?;
        (step.1 || self.declined.as_ref() != Some(&step.0.title)).then_some(step)
    }

    /// Whether what is missing stands before all that is told. What it did of
    /// the user's voice is told while the rest downloads.
    fn is_first(&self, seen: &Seen) -> bool {
        match self.step(seen) {
            Some((step, true)) => step.progress.is_none() || self.news(seen).is_none(),
            _ => false,
        }
    }

    /// The card there is, whatever the words.
    fn card(&self, seen: &Seen) -> Option<Card> {
        let status = seen.shown.view.status;
        let asked = Approval::of(seen.shown, seen.settings);
        if asked.is_none()
            && let Some(sentence) = Sentence::of(seen.shown)
        {
            return Some(Card::Reads(sentence));
        }
        if seen.writing {
            let language = seen.settings.manner.language;
            let parts = one::parts(seen.shown, seen.opened, seen.clock, language);
            return Some(Card::One(one::asked_over(parts, asked)));
        }
        if let Some(asked) = asked {
            return Some(Card::Approval(asked));
        }
        if self.is_first(seen)
            && let Some((step, _)) = self.step(seen)
        {
            // What comes can wait for what is told to be read.
            return match &self.told {
                Some((told, _)) if step.progress.is_some() => Some(Card::Told(told.clone())),
                _ => (!is_short(&step)).then_some(Card::Step(step)),
            };
        }
        // What the user says is what matters while they say it.
        if status == Status::Hearing {
            return None;
        }
        if let Some((told, _)) = &self.told {
            return Some(Card::Told(told.clone()));
        }
        // The news is gone in a moment, and the answer is still there.
        if seen.out || self.news(seen).is_some() {
            return None;
        }
        if (calm(status) || status == Status::Speaking)
            && let Some(answer) = self.answer(seen)
        {
            return Some(Card::Answer(answer));
        }
        match self.step(seen) {
            Some((step, _)) if calm(status) && (step.action.is_some() || step.wrong) => {
                Some(Card::Step(step))
            }
            _ => None,
        }
    }

    /// What the ball does.
    fn mood(&self, seen: &Seen) -> Mood {
        let shown = seen.shown;
        if seen.hidden {
            return Mood::Away;
        }
        if shown.view.asked.is_some() {
            return Mood::Asks;
        }
        if shown.knows.reads.is_some() {
            return Mood::Listens;
        }
        let status = shown.view.status;
        match self.step(seen) {
            Some((step, first)) if first && self.is_first(seen) || !first && calm(status) => {
                if step.wrong {
                    return Mood::Wrong;
                }
                if first {
                    return if step.action.is_some() {
                        Mood::Asks
                    } else {
                        Mood::Works
                    };
                }
            }
            _ => {}
        }
        if self.told.is_some() && status != Status::Hearing {
            return Mood::Wrong;
        }
        if tidies(shown) {
            return Mood::Tidies;
        }
        if let Some(beside) = self.beside(seen) {
            return beside.mood;
        }
        if self.pleased.is_some() {
            return Mood::Pleased;
        }
        // It hears what is said around the user, quiet as it is meanwhile.
        if calm(status) && one::takes_notes(shown) {
            return Mood::Listens;
        }
        if status == Status::Listening {
            let works = |one: &UnderWay| {
                matches!(one.what, What::Behind { .. }) && one.stands == Stands::Goes
            };
            if shown.under_way.iter().any(works) {
                return Mood::Works;
            }
        }
        match status {
            Status::Starting | Status::Thinking => Mood::Thinks,
            // Only its name, or its key, wakes it.
            Status::Listening if shown.dozes => Mood::Sleeps,
            Status::Listening | Status::Yielding => Mood::Waits,
            Status::Hearing => Mood::Listens,
            Status::Working => Mood::Works,
            Status::Speaking => Mood::Speaks,
            Status::Asking => Mood::Asks,
            Status::Muted => Mood::Sleeps,
        }
    }

    /// The words, and how long it has been or how far it is.
    fn words(&self, seen: &Seen, now: Instant) -> (Says, Option<String>) {
        let language = seen.settings.manner.language;
        let view = &seen.shown.view;
        let plain = |text: &str| Says {
            text: text.into(),
            ..Says::default()
        };
        let under_way = |text: String| Says {
            text,
            shimmers: true,
            ..Says::default()
        };
        let status = words::status(view.status, language);
        if let Some((step, true)) = self.step(seen)
            && is_short(&step)
        {
            return (plain(&step.why), None);
        }
        let says = match view.status {
            // The words as they are heard.
            Status::Hearing => match view.lines.last() {
                Some(line) if line.by == By::User => Says {
                    who: line.who.clone(),
                    text: line.text.trim().to_string(),
                    unsure: if line.going { UNSURE } else { 0 },
                    shimmers: false,
                },
                _ => Says::default(),
            },
            Status::Speaking => plain(seen.shown.saying.as_deref().unwrap_or_default()),
            Status::Working | Status::Thinking if view.compacting => {
                let gone = self
                    .tidies
                    .map_or(Duration::ZERO, |since| now.saturating_duration_since(since));
                let seconds = gone.as_secs();
                let text = if seconds % 8 < 5 {
                    words::compacting(language)
                } else {
                    words::keep_talking(language)
                };
                let since = (gone >= LONG).then(|| format!("{}:{:02}", seconds / 60, seconds % 60));
                return (under_way(text.into()), since);
            }
            Status::Working | Status::Thinking => {
                let tool = view
                    .lines
                    .iter()
                    .rev()
                    .find(|line| line.by == By::Tool && line.going)
                    .map(|line| words::tool(&line.text));
                under_way(
                    seen.shown
                        .doing
                        .clone()
                        .or(tool)
                        .unwrap_or_else(|| status.into()),
                )
            }
            Status::Starting => under_way(status.into()),
            Status::Asking | Status::Yielding => plain(status),
            Status::Listening | Status::Muted => {
                if let Some((changed, _)) = self.changed {
                    plain(match changed {
                        Changed::Answers => {
                            words::answers(seen.settings.writes || seen.shown.is_written(), language)
                        }
                        Changed::Conversation => words::begun(language),
                    })
                } else if let Some((said, _)) = &self.said {
                    plain(said)
                } else if let Some((step, false)) = self.step(seen) {
                    let far = step.progress.flatten();
                    let far = far.map(|far| format!("{}%", (far * 100.).round()));
                    return (under_way(step.title), far);
                } else if view.status == Status::Muted && !seen.shown.is_among_others() {
                    // In a call, the ball asleep says it; and it isn't quiet
                    // that notes are taken.
                    plain(status)
                } else {
                    Says::default()
                }
            }
        };
        (says, None)
    }

    fn ends(&self, seen: &Seen) -> Vec<End> {
        let status = seen.shown.view.status;
        let mut ends = Vec::new();
        if let Some((step, true)) = self.step(seen)
            && is_short(&step)
        {
            ends.push(End::Retry);
        }
        match status {
            Status::Working | Status::Speaking | Status::Yielding if !tidies(seen.shown) => {
                ends.push(End::Stop);
            }
            Status::Thinking if seen.out => ends.push(End::Stop),
            _ if seen.over && busy(status) => ends.push(End::Stop),
            _ => {}
        }
        // Beside another, it would have that one move away from the pointer.
        if seen.over && ends.is_empty() && calm(status) {
            ends.push(End::Microphone);
        }
        ends
    }

    pub fn shows(&self, seen: &Seen, now: Instant) -> Show {
        let mood = self.mood(seen);
        let card = self.card(seen);
        // What others say is written down: it is seen whatever goes on.
        let red = one::takes_notes(seen.shown).then_some(Dot::Notes);
        if card.is_some() {
            // There, its line says it.
            let dot = red.filter(|_| !matches!(card, Some(Card::One(_))));
            return Show {
                mood,
                card,
                dot,
                ..Show::default()
            };
        }
        let beside = self.beside(seen).unwrap_or_else(|| {
            let (says, since) = self.words(seen, now);
            Beside { says, since, ..Beside::new("", mood, self.ends(seen)) }
        });
        let Beside { says, quiet, since, asks, red: is_red, window, ends, .. } = beside;
        let status = seen.shown.view.status;
        let bare = seen.out || says.text.is_empty();
        let answers = if seen.out {
            ends.is_empty()
        } else {
            bare && seen.settings.writes || matches!(self.changed, Some((Changed::Answers, _)))
        };
        let mark = match is_red && !seen.out {
            true => Some(Mark::Red),
            false => answers.then_some(Mark::Answers),
        };
        // Something is behind the ball that nothing else says.
        let alone = !seen.out && ends.is_empty() && (bare || status == Status::Muted && !says.shimmers);
        let goes = (alone && !seen.shown.under_way.is_empty()).then_some(Dot::Goes);
        Show {
            mood,
            quiet,
            leads: matches!(status, Status::Hearing | Status::Speaking),
            says,
            since: since.filter(|_| !seen.out),
            asks: asks && !seen.out,
            window,
            dot: red.or(goes).filter(|_| mark != Some(Mark::Red)),
            mark,
            ends,
            card: None,
        }
    }

    /// What calls the ball. `pointer` is where the agent's is now.
    pub fn calls(&self, seen: &Seen, pointer: Option<Spot>, written: Option<(Spot, f32)>) -> Calls {
        let shown = seen.shown;
        let works = shown.doing.is_some()
            || matches!(
                shown.view.status,
                Status::Thinking | Status::Working | Status::Yielding
            );
        Calls {
            needed: seen.hidden
                || seen.writing
                || shown.view.asked.is_some()
                || shown.knows.reads.is_some()
                || self.told.is_some()
                || self
                    .step(seen)
                    .is_some_and(|(step, first)| first || step.wrong),
            written,
            pointer: pointer.filter(|_| works),
        }
    }
}

/// What is told of one of what is under way, for a moment.
fn told(one: &UnderWay, seen: &Seen) -> Beside {
    let language = seen.settings.manner.language;
    let ends = vec![End::Ends(one.id)];
    match (&one.what, one.stands) {
        (What::Notes { since }, _) => {
            // More than their call is written down: they are told so.
            let both = seen.shown.notes.as_ref().is_some_and(|notes| notes.both);
            let both = both.then(|| language.pick("The room and your call", "La pièce et votre appel"));
            Beside {
                since: Some(both.map_or_else(|| when::counted(*since, seen.clock), Into::into)),
                red: true,
                ..Beside::new(one.name.clone(), Mood::Listens, ends)
            }
        }
        (What::Behind { window }, stands) => {
            let paused = stands == Stands::GivesWay;
            let words = if paused {
                language.pick("Paused while you're in it", "En pause tant que vous y êtes").into()
            } else {
                one.name.clone()
            };
            let mood = if paused { Mood::Waits } else { Mood::Works };
            let mut beside = Beside::new(words, mood, vec![End::Window, End::Ends(one.id)]);
            (beside.quiet, beside.says.shimmers) = (paused, !paused);
            if window.is_empty() {
                beside.ends.remove(0);
            }
            Beside { window: Some(window.clone()), ..beside }
        }
        _ => Beside::new(one.name.clone(), Mood::Works, ends),
    }
}

/// Whether what went wrong is told on the line, with its button: that one
/// starts the agent again.
fn is_short(step: &Step) -> bool {
    step.wrong
        && step.action.is_some_and(|(_, does)| does == Does::TryAgain)
        && step.why.chars().count() <= SHORT
}

#[cfg(test)]
mod tests {
    use super::*;
    use agents::Ask;
    use conversation::{Line, View};
    use serde_json::json;
    use speech::models::Model;

    fn shown(status: Status, lines: Vec<Line>) -> Shown {
        Shown {
            view: View {
                status,
                lines,
                ..View::default()
            },
            agent: Agent::Ready,
            ..Shown::default()
        }
    }

    fn seen<'a>(shown: &'a Shown, settings: &'a Settings) -> Seen<'a> {
        Seen {
            shown,
            settings,
            news: &[],
            begun: 0,
            hidden: false,
            over: false,
            writing: false,
            opened: None,
            clock: SystemTime::UNIX_EPOCH,
            out: false,
        }
    }

    fn show(shown: &Shown) -> Show {
        let settings = Settings::default();
        let mut past = Past::default();
        let seen = seen(shown, &settings);
        let now = Instant::now();
        past.follows(&seen, now);
        past.shows(&seen, now)
    }

    #[test]
    fn it_isn_t_taken_away_from_who_has_to_read_or_answer_it() {
        let with = |ends: &[End]| Show { ends: ends.to_vec(), ..Show::default() };
        assert!(!Show::default().waits());
        // What stays there until something is done isn't lost.
        assert!(!with(&[End::Retry, End::Microphone]).waits());
        assert!(with(&[End::Microphone, End::Undo(3)]).waits() && with(&[End::ShowMe(1)]).waits());
        assert!(Show { asks: true, ..Show::default() }.waits());
        assert!(Show { card: Some(Card::Answer("Done.".into())), ..Show::default() }.waits());
    }

    #[test]
    fn each_state_has_its_mood() {
        for (status, mood) in [
            (Status::Starting, Mood::Thinks),
            (Status::Listening, Mood::Waits),
            (Status::Hearing, Mood::Listens),
            (Status::Thinking, Mood::Thinks),
            (Status::Working, Mood::Works),
            (Status::Speaking, Mood::Speaks),
            (Status::Yielding, Mood::Waits),
            (Status::Muted, Mood::Sleeps),
        ] {
            assert_eq!(show(&shown(status, Vec::new())).mood, mood, "{status:?}");
        }
        // It listens for nothing but its name.
        let mut dozes = shown(Status::Listening, Vec::new());
        dozes.dozes = true;
        assert_eq!(show(&dozes).mood, Mood::Sleeps);
        let mut other = shown(Status::Thinking, Vec::new());
        other.view.compacting = true;
        assert_eq!(show(&other).mood, Mood::Tidies);
        // It hears all the same.
        other.view.status = Status::Hearing;
        assert_eq!(show(&other).mood, Mood::Listens);
        other.agent = Agent::Failed("It can't be reached".into());
        assert_eq!(show(&other).mood, Mood::Wrong);
        other.agent = Agent::Missing;
        assert_eq!(show(&other).mood, Mood::Asks);
        other.agent = Agent::Ready;
        other.view.asked = Some((ask(json!({ "command": "ls" })), false));
        assert_eq!(show(&other).mood, Mood::Asks);
        let settings = Settings::default();
        let hidden = Seen {
            hidden: true,
            ..seen(&other, &settings)
        };
        assert_eq!(
            Past::default().shows(&hidden, Instant::now()).mood,
            Mood::Away
        );
    }

    fn ask(input: serde_json::Value) -> Ask {
        Ask {
            tool: String::new(),
            input,
            kind: String::new(),
            name: String::new(),
        }
    }

    #[test]
    fn every_question_has_the_same_form() {
        let mut asks = shown(Status::Asking, Vec::new());
        for (input, lasting) in [
            (json!({ "question": "Can I send it?" }), false),
            (json!({ "question": "Can I delete this for good?" }), false),
            (json!({ "question": "Can I send it?" }), true),
            (json!({ "command": "ls" }), false),
            // Whose answers had other words, or a card of its own.
            (json!({ "question": "Can I?", "front": "Registration" }), false),
        ] {
            asks.view.asked = Some((ask(input.clone()), lasting));
            let show = show(&asks);
            // Its answers are in it, and nothing is beside it.
            assert!(matches!(show.card, Some(Card::Approval(_))), "{input}");
            assert_eq!((show.card.map(|card| card.wide()), show.ends, show.says), (Some(bar::ONE), vec![], Says::default()));
        }
    }

    #[test]
    fn what_waits_for_the_user_comes_first() {
        let now = Instant::now();
        let settings = Settings::default();
        let mut past = Past::default();
        let code = Line::new(By::Agent, "This:\n```\nls\n```");
        let mut all = shown(
            Status::Listening,
            vec![code, Line::new(By::Notice, "No network.")],
        );
        all.view.asked = Some((ask(json!({ "command": "ls" })), false));
        past.follows(&seen(&all, &settings), now);
        let card = |past: &Past, shown: &Shown, writing: bool| {
            let seen = Seen {
                writing,
                ..seen(shown, &settings)
            };
            past.shows(&seen, now).card
        };
        // While they write, it comes over that.
        let over = card(&past, &all, true).expect("the field");
        assert!(matches!(&over, Card::One(parts) if parts.contains(&Part::Field { jots: false })));
        let alone = card(&past, &all, false).expect("a question");
        assert!(matches!(alone, Card::Approval(_)) && alone.asked() == over.asked());
        all.view.asked = None;
        let told = card(&past, &all, false).expect("what was told");
        assert_eq!(told, Card::Told("No network.".into()));
        // The words of the user are never behind it.
        all.view.status = Status::Hearing;
        assert_eq!(card(&past, &all, false), None);
        all.view.status = Status::Listening;
        past.puts_away(&told);
        let answer = card(&past, &all, false).expect("the answer");
        assert!(matches!(answer, Card::Answer(_)));
        past.puts_away(&answer);
        assert_eq!(card(&past, &all, false), None);
    }

    #[test]
    fn an_answer_goes_once_it_is_read_and_not_under_the_pointer() {
        let start = Instant::now();
        let settings = Settings::default();
        let mut past = Past::default();
        let over = shown(
            Status::Listening,
            vec![Line::new(By::Agent, "This:\n```\nls\n```")],
        );
        let mut card = |seconds: u64, pointed: bool| {
            let seen = Seen {
                over: pointed,
                ..seen(&over, &settings)
            };
            let now = start + Duration::from_secs(seconds);
            past.follows(&seen, now);
            past.shows(&seen, now).card.is_some()
        };
        assert!(card(0, false) && card(7, true) && card(9, true));
        assert!(card(11, false));
        assert!(!card(13, false) && !card(14, false));
    }

    #[test]
    fn asked_to_be_heard_during_a_call_it_says_so_and_not_that_the_call_is_over() {
        let (start, settings) = (Instant::now(), Settings::default());
        let mut past = Past::default();
        let mut says = |second: u64, in_call: bool, aloud: bool| {
            let shown = Shown { in_call, aloud, ..shown(Status::Listening, Vec::new()) };
            let (seen, now) = (seen(&shown, &settings), start + Duration::from_secs(second));
            past.follows(&seen, now);
            past.words(&seen, now).0.text
        };
        assert_eq!(says(0, true, false), "");
        assert_eq!(says(20, true, true), words::answers(false, Language::English));
        assert_eq!(says(40, true, true), "");
        assert_eq!(says(60, true, false), words::answers(true, Language::English));
        assert_eq!(says(80, true, true), words::answers(false, Language::English));
        assert_eq!(says(100, false, false), "");
    }

    #[test]
    fn it_is_pleased_with_what_it_did_and_its_last_words_linger() {
        let start = Instant::now();
        let settings = Settings::default();
        let mut past = Past::default();
        let mut now = shown(Status::Working, vec![Line::new(By::User, "Empty the bin")]);
        let mut at = |shown: &Shown, millis: u64| {
            let now = start + Duration::from_millis(millis);
            past.follows(&seen(shown, &settings), now);
            past.shows(&seen(shown, &settings), now)
        };
        at(&now, 0);
        now.view.status = Status::Speaking;
        now.saying = Some("The bin is empty".into());
        assert_eq!(at(&now, 500).mood, Mood::Speaks);
        now.view.status = Status::Listening;
        now.saying = None;
        let done = at(&now, 1500);
        assert_eq!(
            (done.mood, done.says.text.as_str()),
            (Mood::Pleased, "The bin is empty")
        );
        let later = at(&now, 4000);
        assert_eq!((later.mood, later.says.text.as_str()), (Mood::Waits, ""));
        assert_eq!(
            later,
            Show {
                mood: Mood::Waits,
                ..Show::default()
            }
        );
    }

    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn how_much_there_is_to_install_is_said_before() {
        let mut settings = Settings::default();
        let missing = Shown { agent: Agent::Missing, ..shown(Status::Starting, Vec::new()) };
        let why = |settings: &Settings| setup::step(&missing, settings).expect("a step").why;
        assert!(why(&settings).ends_with(" MB to download."), "{}", why(&settings));
        settings.manner.language = Language::French;
        assert!(why(&settings).ends_with("\u{a0}Mo à télécharger."), "{}", why(&settings));
        // How much npm fetches isn't known before.
        settings.agent = "codex".into();
        assert!(!why(&settings).contains("Mo"));
    }

    #[test]
    fn a_new_conversation_is_said() {
        let start = Instant::now();
        let settings = Settings::default();
        let mut past = Past::default();
        let calm = shown(Status::Listening, Vec::new());
        let first = seen(&calm, &settings);
        past.follows(&first, start);
        assert_eq!(past.shows(&first, start).says.text, "");
        let another = Seen { begun: 1, ..first };
        past.follows(&another, start);
        assert_eq!(past.shows(&another, start).says.text, "New conversation");
        let later = start + CHANGED;
        past.follows(&another, later);
        assert_eq!(past.shows(&another, later).says.text, "");
    }

    #[test]
    fn written_answers_have_their_mark() {
        let start = Instant::now();
        let mut settings = Settings::default();
        let mut past = Past::default();
        let calm = shown(Status::Listening, Vec::new());
        past.follows(&seen(&calm, &settings), start);
        assert_eq!(past.shows(&seen(&calm, &settings), start).mark, None);
        settings.writes = true;
        past.follows(&seen(&calm, &settings), start);
        let changed = past.shows(&seen(&calm, &settings), start);
        let mark = Some(Mark::Answers);
        assert!(changed.mark == mark && changed.says.text == "Answers in writing");
        let later = start + CHANGED;
        past.follows(&seen(&calm, &settings), later);
        let rests = past.shows(&seen(&calm, &settings), later);
        assert!(rests.mark == mark && rests.says.text.is_empty());
    }

    #[test]
    fn stop_is_there_while_it_works_and_the_microphone_comes_under_the_pointer_when_it_rests() {
        let settings = Settings::default();
        let past = Past::default();
        let mut works = shown(Status::Working, Vec::new());
        let ends = |works: &Shown, over, out| {
            let seen = Seen {
                over,
                out,
                ..seen(works, &settings)
            };
            past.shows(&seen, Instant::now()).ends
        };
        for (over, out) in [(false, false), (false, true), (true, false), (true, true)] {
            assert_eq!(ends(&works, over, out), [End::Stop]);
        }
        // It has nothing to say while it thinks: stop comes with the pointer.
        works.view.status = Status::Thinking;
        assert_eq!((ends(&works, false, false), ends(&works, true, false)), (vec![], vec![End::Stop]));
        for status in [Status::Listening, Status::Muted] {
            works.view.status = status;
            assert_eq!((ends(&works, false, false), ends(&works, true, false)), (vec![], vec![End::Microphone]));
        }
        assert_eq!(show(&works).says.text, "Quiet");
    }

    fn under_way(id: u64, what: What, name: &str) -> UnderWay {
        UnderWay { id, what, name: name.into(), now: String::new(), far: None, stands: Stands::Goes }
    }

    fn form() -> UnderWay {
        under_way(1, What::Behind { window: "Registration".into() }, "Filling in the form")
    }

    /// What is shown at those instants, in seconds, of what is given for each.
    fn over_time(all: &[(f32, &Shown)], clock: SystemTime) -> Vec<Show> {
        let (start, settings) = (Instant::now(), Settings::default());
        let mut past = Past::default();
        let mut shows = Vec::new();
        for (at, shown) in all {
            let now = start + Duration::from_secs_f32(*at);
            let seen = Seen { clock: clock + Duration::from_secs_f32(*at), ..seen(shown, &settings) };
            past.follows(&seen, now);
            shows.push(past.shows(&seen, now));
        }
        shows
    }

    #[test]
    fn what_is_under_way_is_told_for_a_moment_then_only_the_ball_stays_with_a_dot() {
        let mut goes = shown(Status::Speaking, Vec::new());
        goes.saying = Some("I'm on it".into());
        goes.under_way = vec![form()];
        let mut calm = goes.clone();
        (calm.view.status, calm.saying) = (Status::Listening, None);
        let mut paused = calm.clone();
        paused.under_way[0].stands = Stands::GivesWay;
        let shows = over_time(
            &[(0., &goes), (9., &calm), (11., &calm), (15., &calm), (16.5, &calm), (17., &paused), (23., &paused)],
            SystemTime::UNIX_EPOCH,
        );
        assert_eq!((shows[0].says.text.as_str(), shows[0].dot), ("I'm on it", None));
        // The last words linger: its own time begins after them.
        assert_eq!(shows[1].says.text, "I'm on it");
        let told = &shows[2];
        assert_eq!((told.says.text.as_str(), told.window.as_deref()), ("Filling in the form", Some("Registration")));
        assert_eq!((told.ends.as_slice(), told.dot, told.mood), ([End::Window, End::Ends(1)].as_slice(), None, Mood::Works));
        assert_eq!(shows[3].says, told.says);
        assert_eq!((shows[4].says.text.as_str(), shows[4].dot, shows[4].ends.len()), ("", Some(Dot::Goes), 0));
        // It stands otherwise: it is told again.
        assert!(shows[5].quiet && shows[5].says.text == "Paused while you're in it");
        assert_eq!((shows[6].says.text.as_str(), shows[6].dot), ("", Some(Dot::Goes)));
    }

    #[test]
    fn what_is_told_stays_under_the_pointer() {
        let (start, settings) = (Instant::now(), Settings::default());
        let mut goes = shown(Status::Listening, Vec::new());
        goes.under_way = vec![form()];
        let mut past = Past::default();
        let mut ends = |seconds: f32, over| {
            let seen = Seen { over, ..seen(&goes, &settings) };
            let now = start + Duration::from_secs_f32(seconds);
            past.follows(&seen, now);
            past.shows(&seen, now).ends.len()
        };
        assert_eq!((ends(0., false), ends(4.5, true), ends(5.5, true), ends(6.5, false)), (2, 2, 2, 2));
        assert_eq!(ends(8., false), 0);
    }

    #[test]
    fn the_dot_is_red_whatever_goes_on_while_notes_are_taken() {
        let began = SystemTime::UNIX_EPOCH;
        let mut notes = shown(Status::Listening, Vec::new());
        notes.under_way = vec![form(), under_way(2, What::Notes { since: began }, "Taking notes")];
        let clock = began + Duration::from_secs(761);
        let shows = over_time(&[(0., &notes), (6., &notes)], clock);
        // It is told last, as it began last. Its dot is in its words, then on
        // the ball.
        let told = &shows[0];
        assert_eq!((told.says.text.as_str(), told.since.as_deref()), ("Taking notes", Some("12:41")));
        assert_eq!((told.mark, told.dot, told.ends.as_slice()), (Some(Mark::Red), None, [End::Ends(2)].as_slice()));
        assert_eq!((shows[1].says.text.as_str(), shows[1].dot), ("", Some(Dot::Notes)));
        let red = |shown: &Shown| over_time(&[(0., &notes), (6., shown)], clock)[1].dot;
        for status in [Status::Hearing, Status::Thinking, Status::Working, Status::Speaking, Status::Muted] {
            let shown = Shown { view: View { status, ..View::default() }, ..notes.clone() };
            assert_eq!(red(&shown), Some(Dot::Notes), "{status:?}");
        }
        let mut asks = notes.clone();
        asks.view.asked = Some((ask(json!({ "command": "ls" })), false));
        assert_eq!(red(&asks), Some(Dot::Notes));
        // Its line says it in the one card, and nothing is heard any more once
        // the notes are written.
        let settings = Settings::default();
        let open = Seen { writing: true, ..seen(&notes, &settings) };
        assert_eq!(Past::default().shows(&open, Instant::now()).dot, None);
        (notes.under_way[1].stands, notes.under_way[1].name) = (Stands::Ends, "Writing the notes".into());
        let writes = show(&notes);
        assert_eq!((writes.says.text.as_str(), writes.mood, writes.mark), ("Writing the notes", Mood::Thinks, None));
        assert_ne!(writes.dot, Some(Dot::Notes));
    }

    #[test]
    fn who_is_there_is_asked_for_as_long_as_it_is_and_no_longer() {
        let began = SystemTime::UNIX_EPOCH;
        let clock = began + Duration::from_secs(761);
        let of = |asks_who, both| {
            let mut notes = shown(Status::Listening, Vec::new());
            notes.under_way = vec![under_way(2, What::Notes { since: began }, "Taking notes")];
            notes.notes = Some(conversation::under_way::Notes { asks_who, both, ..Default::default() });
            notes
        };
        let (takes, asks, both) = (of(false, false), of(true, false), of(false, true));
        // It comes back for it once it was told, and nothing has to be done.
        let shows = over_time(&[(0., &takes), (60., &asks), (69., &asks), (70., &takes)], clock);
        for show in &shows[1..3] {
            assert_eq!((show.says.text.as_str(), show.since.as_deref()), ("Taking notes", Some("Who is with you?")));
            assert_eq!((show.mark, show.ends.as_slice(), show.card.is_none()), (Some(Mark::Red), [End::Ends(2)].as_slice(), true));
            let read = show.read(Status::Listening, Language::English);
            assert_eq!(read, Some(("Taking notes. Who is with you?".into(), true)));
        }
        assert_eq!((shows[3].says.text.as_str(), shows[3].dot), ("", Some(Dot::Notes)));
        // What the user says to it is what matters.
        let mut hears = asks.clone();
        hears.view.status = Status::Hearing;
        assert_eq!(over_time(&[(0., &hears)], clock)[0].since, None);
        // That their call isn't all of it is told as it begins.
        let shows = over_time(&[(0., &both), (6., &both)], clock);
        assert_eq!((shows[0].since.as_deref(), shows[0].asks), (Some("The room and your call"), false));
        assert_eq!(shows[1].says.text, "");
    }

    #[test]
    fn what_stands_in_the_way_of_the_notes_is_said_for_as_long_as_it_does() {
        let mut notes = shown(Status::Listening, Vec::new());
        notes.under_way = vec![under_way(2, What::Notes { since: SystemTime::UNIX_EPOCH }, "Taking notes")];
        let of = |now: &str| {
            let mut notes = notes.clone();
            notes.under_way[0].now = now.into();
            notes
        };
        let words = of("I hear the call, but no words.");
        let refused = of("I can't hear the others. Allow Aloud in System Settings.");
        let shows = over_time(&[(0., &notes), (60., &words), (600., &words), (700., &refused)], SystemTime::UNIX_EPOCH);
        for (show, says) in shows[1..].iter().zip([
            "I hear the call, but no words",
            "I hear the call, but no words",
            // What there is to do about it is in the card.
            "I can't hear the others",
        ]) {
            assert_eq!((show.says.text.as_str(), show.mark), (says, Some(Mark::Red)));
            assert_eq!(show.ends, [End::Ends(2)]);
        }
    }

    #[test]
    fn notes_are_offered_once_as_a_call_begins() {
        let calm = shown(Status::Listening, Vec::new());
        let call = Shown { in_call: true, muted: true, ..shown(Status::Muted, Vec::new()) };
        let shows = over_time(&[(0., &calm), (1., &call), (10., &call), (14., &call), (60., &call)], SystemTime::UNIX_EPOCH);
        assert_eq!(shows[1].says.text, "Quiet during your call");
        assert_eq!(shows[2].ends, [End::TakeNotes]);
        // Left, it goes, and the ball sleeps for as long as the call lasts.
        for show in &shows[3..] {
            assert_eq!((show.says.text.as_str(), show.ends.len(), show.mood), ("", 0, Mood::Sleeps));
        }
        // Notes are taken already: there is nothing to offer.
        let mut notes = call.clone();
        notes.under_way = vec![under_way(2, What::Notes { since: SystemTime::UNIX_EPOCH }, "")];
        let shows = over_time(&[(0., &calm), (1., &notes), (9., &notes)], SystemTime::UNIX_EPOCH);
        assert!(shows.iter().all(|show| !show.ends.contains(&End::TakeNotes)));
    }

    #[test]
    fn it_listens_while_notes_are_taken_quiet_as_it_is() {
        // Of a lecture: there is no call.
        let calm = shown(Status::Listening, Vec::new());
        let mut notes = Shown { muted: true, notes: Some(conversation::under_way::Notes::default()), ..shown(Status::Muted, Vec::new()) };
        notes.under_way = vec![under_way(2, What::Notes { since: SystemTime::UNIX_EPOCH }, "")];
        let shows = over_time(&[(0., &calm), (1., &notes), (9., &notes), (600., &notes)], SystemTime::UNIX_EPOCH);
        assert_eq!(shows[1].ends, [End::Ends(2)]);
        for show in &shows[2..] {
            assert_eq!((show.says.text.as_str(), show.dot, show.mood), ("", Some(Dot::Notes), Mood::Listens));
        }
    }

    #[test]
    fn what_it_says_by_itself_has_one_button_at_most() {
        for (then, end) in [
            (Then::Nothing, None),
            (Then::ShowMe, Some(End::ShowMe(7))),
            (Then::Undo, Some(End::Undo(7))),
            (Then::Open, Some(End::Open)),
        ] {
            let mut told = shown(Status::Listening, Vec::new());
            let news = News { id: 7, text: "The export is over".into(), then };
            told.news = Some(news.clone());
            let calm = show(&told);
            assert_eq!((calm.says.text.as_str(), calm.mood), ("The export is over", Mood::Pleased));
            if let Some(news) = &mut told.news {
                news.text = "Move me closer?".into();
            }
            assert_eq!(show(&told).mood, Mood::Asks);
            told.news = Some(news.clone());
            assert_eq!(calm.ends, Vec::from_iter(end));
            // Said aloud, it is the same.
            told.view.status = Status::Speaking;
            told.saying = Some("The export is over".into());
            assert_eq!((show(&told).ends, show(&told).mood), (Vec::from_iter(end), Mood::Speaks));
            // What the user says, and what they asked for, come before.
            told.view.status = Status::Working;
            assert_eq!(show(&told).ends, [End::Stop]);
            // Once pressed, it goes without waiting for who told it.
            told.view.status = Status::Listening;
            let settings = Settings::default();
            let mut past = Past::default();
            past.is_done(Some(&news));
            assert_eq!(past.shows(&seen(&told, &settings), Instant::now()).says.text, "");
        }
    }

    #[test]
    fn what_wasn_t_the_user_is_told_in_passing() {
        let mut told = shown(Status::Listening, Vec::new());
        told.news = Some(News { id: 7, text: "That wasn't you".into(), then: Then::WasMe });
        let calm = show(&told);
        assert_eq!((calm.says.text.as_str(), calm.quiet, calm.mood), ("That wasn't you", true, Mood::Waits));
        assert_eq!(calm.ends, [End::WasMe(7)]);
        assert!(calm.read(Status::Listening, Language::English).expect("words").1, "it is said as it comes");
        // What it was saying goes on.
        told.view.status = Status::Speaking;
        assert_eq!(show(&told).mood, Mood::Speaks);
    }

    #[test]
    fn a_voice_is_learnt_while_the_rest_downloads() {
        use conversation::engine::{Knows, Reads};
        let settings = Settings::default();
        let mut first = shown(Status::Starting, Vec::new());
        first.missing = vec![Model::Recogniser];
        first.coming = first.missing.clone();
        first.downloading = Some(0.24);
        assert!(matches!(show(&first).card, Some(Card::Step(_))));
        // What it asks stands before the download, which goes on under it.
        let mut asks = first.clone();
        let ask = json!({ "question": "Can I learn your voice? Never the sound.", "why": "Never the sound.", "learns": true });
        asks.view.asked = Some((Ask { tool: String::new(), input: ask, kind: String::new(), name: String::new() }, false));
        let asked = Approval::of(&asks, &settings).expect("a question");
        assert_eq!(asked.comes, Some(Some(0.24)));
        asks.downloading = Some(0.3);
        let further = Approval::of(&asks, &settings).expect("a question");
        assert!(asked.is_as(&further) && asked != further, "it stays as it is, and the bar goes on");
        assert_eq!(show(&asks).card, Some(Card::Approval(further)));
        // Then what is read, whatever else is open.
        let reads = |at| Some(Reads { text: "The train was late.".into(), at, of: 3, again: false });
        let mut read = first.clone();
        read.knows = Knows { reads: reads(1), ..Knows::default() };
        let one = show(&read);
        let card = one.card.expect("a card");
        assert_eq!((one.mood, card.wide()), (Mood::Listens, bar::ONE));
        assert!(card.read(Language::English).expect("words").contains("The train was late."));
        let mut writing = seen(&read, &settings);
        writing.writing = true;
        assert_eq!(Past::default().shows(&writing, Instant::now()).card, Some(card.clone()));
        let mut next = read.clone();
        next.knows.reads = reads(2);
        assert!(card.is_as(&show(&next).card.expect("a card")), "the card stays, and its sentence goes");
        // It is known: that is told before the download is seen again.
        let mut knows = first.clone();
        knows.news = Some(News { id: 3, text: "I know your voice".into(), then: Then::Undo });
        let told = show(&knows);
        assert_eq!((told.card, told.ends, told.mood), (None, vec![End::Undo(3)], Mood::Pleased));
        // What is still to be answered comes first.
        knows.coming.clear();
        assert!(matches!(show(&knows).card, Some(Card::Step(_))));
    }

    #[test]
    fn a_lesson_says_its_step_until_it_is_done() {
        let mut lesson = under_way(4, What::Lesson, "Hide the background");
        (lesson.now, lesson.far) = ("Add a mask".into(), Some((2, 4)));
        let mut first = shown(Status::Listening, Vec::new());
        first.under_way = vec![lesson];
        let mut lost = first.clone();
        (lost.under_way[0].now, lost.under_way[0].far) = ("Go back to Layers first".into(), None);
        let shows = over_time(&[(0., &first), (100., &first), (101., &lost)], SystemTime::UNIX_EPOCH);
        for show in &shows[..2] {
            assert_eq!((show.says.text.as_str(), show.since.as_deref()), ("Add a mask", Some("2 of 4")));
            assert_eq!(show.ends, [End::DoIt(4)]);
        }
        // It says each step, then waits.
        assert_eq!([shows[0].mood, shows[1].mood, shows[2].mood], [Mood::Speaks, Mood::Waits, Mood::Speaks]);
        assert_eq!((shows[2].says.text.as_str(), shows[2].since.as_deref()), ("Go back to Layers first", None));
    }

    #[test]
    fn the_key_is_named_until_words_are_heard() {
        let mut held = shown(Status::Hearing, Vec::new());
        held.held = true;
        let show_of = |shown: &Shown| show(shown);
        assert_eq!((show_of(&held).says.text.as_str(), show_of(&held).ends), ("Let go to send", vec![End::Key]));
        let mut line = Line::new(By::User, "Make this");
        line.going = true;
        held.view.lines = vec![line];
        assert_eq!((show_of(&held).says.text.as_str(), show_of(&held).ends.len()), ("Make this", 0));
    }

    #[test]
    fn who_else_speaks_is_named_before_their_words() {
        let mut line = Line::new(By::User, "Is there one in English?");
        (line.who, line.going) = (Some("Lina".into()), true);
        let shown = shown(Status::Hearing, vec![line]);
        let show = show(&shown);
        assert_eq!((show.says.who.as_deref(), show.says.text.as_str()), (Some("Lina"), "Is there one in English?"));
        let read = show.read(Status::Hearing, Language::French).expect("words").0;
        assert_eq!(read, "Lina : Is there one in English?");
    }

    #[test]
    fn what_is_missing_waits_unless_it_can_do_without() {
        let mut missing = shown(Status::Starting, Vec::new());
        missing.missing = Model::needed(true).to_vec();
        assert!(matches!(show(&missing).card, Some(Card::Step(_))));
        // It hears already: the voice comes by itself, and says how far it is.
        let mut comes = shown(Status::Listening, Vec::new());
        comes.missing = vec![Model::Voice];
        comes.coming = vec![Model::Voice];
        comes.downloading = Some(0.4);
        let line = show(&comes);
        assert_eq!((line.card, line.since.as_deref()), (None, Some("40%")));
        comes.view.status = Status::Speaking;
        comes.saying = Some("Hello".into());
        assert_eq!(show(&comes).says.text, "Hello");
    }

    #[test]
    fn what_failed_at_the_first_start_is_on_its_card() {
        let now = Instant::now();
        let settings = Settings::default();
        let mut past = Past::default();
        let mut card = |shown: &Shown| {
            past.follows(&seen(shown, &settings), now);
            match past.shows(&seen(shown, &settings), now).card {
                Some(Card::Step(step)) => step,
                other => panic!("{other:?}"),
            }
        };
        let mut missing = shown(Status::Starting, Vec::new());
        missing.missing = Model::needed(false).to_vec();
        assert!(!card(&missing).wrong);
        missing.coming = missing.missing.clone();
        assert!(card(&missing).action.is_none());
        let why = "The download didn't finish. Check your connection.";
        missing.coming = Vec::new();
        missing.view.lines = vec![Line::new(By::Notice, why)];
        let failed = card(&missing);
        assert!(failed.wrong && failed.why == why);
        assert_eq!(failed.action, Some(("Try again", Does::DownloadModels)));
        // It is no longer said while it comes again, and is when it fails
        // again for the same reason: that isn't told twice.
        missing.coming = missing.missing.clone();
        let comes = card(&missing);
        assert!(!comes.wrong && comes.progress.is_some());
        missing.coming = Vec::new();
        assert_eq!(card(&missing).why, why);
        // Nor of what is missing next.
        missing.agent = Agent::SignedOut;
        let next = card(&missing);
        assert!(!next.wrong && next.action == Some(("Sign in", Does::SignIn)));
        missing.agent = Agent::SigningIn;
        card(&missing);
        missing.agent = Agent::SignedOut;
        assert!(card(&missing).wrong);
    }

    #[test]
    fn what_is_told_while_the_first_models_come_is_seen() {
        let now = Instant::now();
        let settings = Settings::default();
        let mut past = Past::default();
        let mut comes = shown(Status::Starting, Vec::new());
        comes.missing = Model::needed(false).to_vec();
        comes.coming = comes.missing.clone();
        comes.view.lines = vec![Line::new(By::Notice, "No network.")];
        past.follows(&seen(&comes, &settings), now);
        let told = |past: &Past| past.shows(&seen(&comes, &settings), now).card;
        assert_eq!(told(&past), Some(Card::Told("No network.".into())));
        past.puts_away(&Card::Told(String::new()));
        assert!(matches!(told(&past), Some(Card::Step(_))));
    }

    #[test]
    fn the_news_of_the_application_waits_until_it_can_be_read() {
        let start = Instant::now();
        let settings = Settings::default();
        let news = ["Another program uses it.".to_string()];
        let mut past = Past::default();
        let mut card = |shown: &Shown, seconds| {
            let seen = Seen {
                news: &news,
                ..seen(shown, &settings)
            };
            let now = start + Duration::from_secs(seconds);
            past.follows(&seen, now);
            past.shows(&seen, now).card
        };
        let mut missing = shown(Status::Starting, Vec::new());
        missing.agent = Agent::Missing;
        assert!(matches!(card(&missing, 0), Some(Card::Step(_))));
        missing.agent = Agent::Ready;
        let told = Some(Card::Told(news[0].clone()));
        assert_eq!(card(&missing, 60), told);
        assert_eq!(card(&missing, 70), told);
        assert_eq!(card(&missing, 73), None);
    }

    #[test]
    fn how_to_sign_in_to_codex_is_on_its_card() {
        let mut out = shown(Status::Starting, Vec::new());
        out.agent = Agent::SignedOut;
        let mut settings = Settings {
            agent: "codex".into(),
            ..Settings::default()
        };
        let mut card = |language| {
            settings.manner.language = language;
            let seen = seen(&out, &settings);
            Past::default().shows(&seen, Instant::now()).card
        };
        for language in Language::ALL {
            let Some(Card::Step(step)) = card(language) else {
                panic!("a card");
            };
            assert!(step.why.contains("`codex login`"), "{}", step.why);
            assert_eq!(step.action.map(|(_, does)| does), Some(Does::TryAgain));
        }
    }

    #[test]
    fn an_error_is_on_the_line_when_it_is_short() {
        let mut fails = shown(Status::Starting, Vec::new());
        fails.agent = Agent::Failed("Claude can't be reached".into());
        let line = show(&fails);
        assert_eq!(
            (line.card, line.ends.as_slice()),
            (None, [End::Retry].as_slice())
        );
        assert_eq!(line.says.text, "Claude can't be reached");
        fails.agent = Agent::Failed("why ".repeat(20));
        assert!(matches!(show(&fails).card, Some(Card::Step(_))));
    }

    #[test]
    fn the_ball_is_called_home_for_what_needs_the_user() {
        let settings = Settings::default();
        let past = Past::default();
        let mut works = shown(Status::Working, Vec::new());
        let at = Some((5., 5.));
        let calls = past.calls(&seen(&works, &settings), at, None);
        assert_eq!((calls.needed, calls.pointer), (false, at));
        works.view.asked = Some((ask(json!({ "command": "ls" })), false));
        assert!(past.calls(&seen(&works, &settings), at, None).needed);
        // The pointer that stays there while it talks isn't at work.
        let talks = shown(Status::Speaking, Vec::new());
        assert_eq!(past.calls(&seen(&talks, &settings), at, None).pointer, None);
    }

    #[test]
    fn a_screen_reader_says_what_waits_for_the_user_and_finds_the_rest() {
        let read = |shown: &Shown| {
            show(shown).read(shown.view.status, Language::English).expect("some words")
        };
        let mut is = shown(Status::Listening, Vec::new());
        assert_eq!(read(&is), ("Listening".into(), false));
        is.view.lines = vec![Line::new(By::Notice, "No network.")];
        assert_eq!(read(&is), ("No network.".into(), true));
        let mut asks = shown(Status::Asking, Vec::new());
        asks.view.asked = Some((ask(json!({ "question": "Can I send it?" })), false));
        assert_eq!(read(&asks), ("Can I send it?\nClaude is asking. You can say yes or no.".into(), true));
        asks.view.asked = Some((ask(json!({ "command": "ls -a" })), false));
        let (words, says) = read(&asks);
        assert!(says && words.contains("ls -a\nClaude is asking."), "{words}");
        // While they write too.
        let settings = Settings::default();
        let writes = Seen { writing: true, ..seen(&asks, &settings) };
        let over = Past::default().shows(&writes, Instant::now());
        assert_eq!(over.read(Status::Asking, Language::English), Some((words, true)));
        let nothing = Seen { shown: &is, ..writes };
        let over = Past::default().shows(&nothing, Instant::now());
        assert_eq!(over.read(Status::Listening, Language::English), None);
        // The voice says these.
        let mut speaks = shown(Status::Speaking, Vec::new());
        speaks.saying = Some("Hello".into());
        assert_eq!(read(&speaks), ("Hello".into(), false));
        // The dot is said too.
        is.view.lines.clear();
        is.under_way = vec![under_way(3, What::Watch, "When the export is over")];
        assert_eq!(read(&is), ("Listening. Something is under way".into(), false));
    }

    #[test]
    fn both_languages_are_spoken() {
        let mut settings = Settings::default();
        settings.manner.language = Language::French;
        let past = Past::default();
        let mut tidies = shown(Status::Thinking, Vec::new());
        tidies.view.compacting = true;
        let line = past.shows(&seen(&tidies, &settings), Instant::now());
        assert_eq!(line.says.text, "Je range ma mémoire");
        assert!(line.says.shimmers && line.ends.is_empty());
    }
}
