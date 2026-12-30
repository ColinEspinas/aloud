//! What the application does by itself in a conversation: it keeps what is
//! said, goes on with an earlier one, remembers what the user asks it to, and
//! changes its own settings.
//!
//! The agent asks for these with steps of its own ([`Step`]). They are done
//! here as they come, and it is told only what couldn't be. Each is shown to
//! the user with Undo beside it.

use super::{Act, Input, Places, Running, doer};
use crate::{
    acting, approval,
    library::{Entry, Finder, Library, Meant, Of, Record, Titled, retold},
    own::{self, Not, There},
    remembers::{self, Remembers},
    settings::Asks,
    under_way::{News, Then},
};
use agents::Message;
use jiff::Zoned;
use screen::script::Own as Step;
use serde_json::{Map, Value};
use speech::audio;
use std::{
    collections::VecDeque,
    path::PathBuf,
    time::{Duration, Instant},
};

/// How long what it says by itself is shown. For a conversation it went on
/// with, the user hears first what is said in it.
const SHOWN: Duration = Duration::from_secs(10);
const SHOWN_LONG: Duration = Duration::from_secs(30);
/// How often what is being said is written down, until it is whole.
const OFTEN: Duration = Duration::from_secs(2);
/// The most of the earlier ones that are shown.
const LAST: usize = 20;
/// The most settings the window is told of at once.
const CHANGES: usize = 16;
/// How many times in a turn the agent is told what its steps came to: one that
/// doesn't manage isn't let go on for ever.
const ROUNDS: usize = 3;

/// Before the words that took a conversation up again.
const BACK: &str = "The earlier conversation the user speaks of below is this one, all that was said above: they asked for it from another, and were just brought back here. Write no /resume. If they ask what was said, tell them in a few words. Otherwise go on from where you were.";
const HERE: &str = "You are in it: the earlier conversation is this one, what was said above. Answer the user from that, without a word about looking for it.";
/// Before what came of its own steps.
const CAME: &str = "This is from the application, about your steps. The user doesn't see it.";
const TO_YOU: &str = "The user said that to you, and to nobody else: answer it.";
const NOT_ASKED: &str = "Not remembered: only what the user asks you to remember is. If it is worth it, ask them first.";
const SECRET: &str = "Not remembered: a password, a card's number or a code never is. Tell the user.";
const FULL: &str = "Not remembered: there is no room left. The user can take some away, in the settings window or by telling you to forget it.";
const NOT_THEIRS: &str = "Not changed: this lowers what protects the user, and they didn't ask for it in their own words.";

const ASKS: &str = "The application now asks the user before everything you do: it is set, and you have no line to write for it.";
const REFUSED: &str = "The user was asked whether to change that setting, and said no: it is as it was.";
const UNDONE: &str = "The user undid what was last changed of the settings.";

/// What takes back what was told last.
pub(super) enum Back {
    /// The settings that were changed, as they were, and whether it was heard
    /// though others are there, when that changed.
    Settings(Map<String, Value>, Option<bool>),
    Remembers(Vec<String>),
    /// What the user had selected, and what was written over it.
    Replaced(doer::Replaced),
    /// The conversation there was, if it is kept, and whether the user asked
    /// for this one in words: they are the first said in it.
    Goes(Option<String>, bool),
    /// What was known of their voice, if it was.
    Voice(Option<Box<crate::voice::Voice>>),
    /// Who else it knew, and listened to.
    People(Box<crate::people::People>),
    /// Who was known, and the notes, before others were given a name.
    Names(Box<super::room::Names>),
}

pub(super) struct Own {
    pub library: Library,
    /// The conversation going on.
    record: Record,
    /// All of them but that one, the newest first.
    earlier: Vec<Entry>,
    /// `None` while it is looking.
    finder: Option<Box<Finder>>,
    /// The meeting this conversation is about, for the agent to be told.
    meeting: Option<String>,
    /// When what is said was last written down, how much there was of what is
    /// still being said, and whether there is more.
    written: Option<Instant>,
    going: usize,
    owes: bool,
    /// The disk refused some of it.
    troubled: bool,
    remembers: Remembers,
    /// The same, as the agent was last told it.
    remembered: String,
    /// What is to be told before the next message.
    first: Option<&'static str>,
    /// The words being answered took this conversation up again: there is no
    /// other to look for.
    arrived: bool,
    /// What came of its steps, for it to be told, and how many times it was
    /// since the user spoke.
    pub told: Vec<String>,
    rounds: usize,
    /// The settings that wait for the user's yes, with how they are told.
    sure: VecDeque<(Map<String, Value>, String)>,
    /// The agent waits for a conversation to be found, or it is.
    looks: bool,
    found: Option<Entry>,
    /// What the user, or the application for them, did about its settings since
    /// the agent was last told: it would go on as if it hadn't.
    since: Vec<&'static str>,
    /// The settings that start the agent again: once its turn is over.
    later: Option<(Map<String, Value>, String)>,
    /// The number of the last thing told, and what takes it back until it is
    /// too old.
    number: u64,
    back: Option<(u64, Back)>,
    old: Option<Instant>,
    /// How many settings were changed since the user spoke: one Undo is for
    /// all of them.
    together: usize,
    /// What agents keep of what the user deleted: which one, and its session.
    to_forget: Vec<(String, String)>,
}

impl Own {
    pub fn new(places: &Places, resumes: Option<&str>) -> Self {
        let library = Library::of(&places.home);
        let known = resumes.and_then(|session| library.of_session(session));
        let record = known.and_then(|id| library.take_up(&id));
        let to_forget = std::fs::read(gone(places)).ok().and_then(|text| serde_json::from_slice(&text).ok());
        Self {
            record: record.unwrap_or_else(|| library.begin(Of::Conversation)),
            earlier: Vec::new(),
            finder: Some(Box::new(Finder::new(library.clone()))),
            meeting: None,
            written: None,
            going: 0,
            owes: false,
            troubled: false,
            remembers: Remembers::of(&places.home),
            remembered: String::new(),
            first: None,
            arrived: false,
            told: Vec::new(),
            rounds: 0,
            sure: VecDeque::new(),
            looks: false,
            found: None,
            since: Vec::new(),
            later: None,
            number: 0,
            back: None,
            old: None,
            together: 0,
            to_forget: to_forget.unwrap_or_default(),
            library,
        }
    }

    /// Whether what the agent asked for waits for the user, or for the disk.
    pub fn waits(&self) -> bool {
        self.looks || !self.sure.is_empty()
    }

    /// Whether the agent's turn isn't over with what it wrote.
    pub fn goes_on(&self) -> bool {
        self.waits() || self.found.is_some() || !self.told.is_empty()
    }

    /// Whether the agent asked to go elsewhere: what it says after that is of
    /// no use here.
    pub fn leaves(&self) -> bool {
        self.looks || self.found.is_some()
    }

    /// What the agent asked for is dropped, with the rest of its turn.
    pub fn drops(&mut self) {
        self.sure.clear();
        self.told.clear();
        (self.looks, self.found, self.rounds, self.together) = (false, None, 0, 0);
    }

    /// This is to be told before the next message.
    pub fn is_first(&mut self, told: &'static str) {
        self.first = Some(told);
    }

    /// The agent remembers nothing of what it was told.
    pub fn forgets(&mut self) {
        self.remembered.clear();
    }

    /// What is written down of the conversation going on.
    #[cfg(test)]
    pub fn kept(&self) -> String {
        std::fs::read_to_string(self.record.place().join("said.txt")).expect("it is kept")
    }

    #[cfg(test)]
    pub fn make_old(&mut self) {
        self.old = Some(Instant::now());
    }

    /// When there is something to do though nothing happens.
    pub fn due(&self) -> Option<Instant> {
        let writes = self.written.filter(|_| self.owes).map(|written| written + OFTEN);
        writes.into_iter().chain(self.old).min()
    }

    /// What came of its steps, for the agent to go on from.
    fn tells(&mut self) -> Option<String> {
        let told = std::mem::take(&mut self.told);
        self.rounds += usize::from(!told.is_empty());
        (!told.is_empty() && self.rounds <= ROUNDS).then(|| format!("{CAME}\n{}\n", told.join("\n")))
    }

    /// Puts `entry` in the list.
    pub fn files(&mut self, entry: Entry) {
        self.earlier.retain(|other| other.id != entry.id);
        let at = self.earlier.partition_point(|other| other.last > entry.last);
        self.earlier.insert(at, entry);
    }
}

/// Where what is still to be deleted by agents is kept.
fn gone(places: &Places) -> PathBuf {
    places.home.join("before").join("gone.json")
}

/// In place of the title of one that has none.
fn untitled(language: speech::Language) -> &'static str {
    language.pick("An earlier conversation", "Une conversation d'avant")
}

/// What the agent is told when nothing is what the user means.
fn none_is(last: &[Entry]) -> String {
    if last.is_empty() {
        return "There is no earlier conversation.".into();
    }
    let day = |entry: &Entry| {
        Zoned::try_from(entry.last).map_or(String::new(), |at| at.strftime("%A %-d %B, %H:%M").to_string())
    };
    let last: String = last.iter().map(|entry| format!("- \"{}\", {}\n", entry.title, day(entry))).collect();
    format!("None is about that. The last ones are:\n{last}Go on with one of these if it is what they mean, or ask them which.")
}

impl Running {
    /// Reads what there was before, away from the conversation.
    pub(super) fn looks_back(&self) {
        let (library, told) = (self.own.library.clone(), self.told.clone());
        std::thread::spawn(move || {
            library.sweep();
            let _ = told.send(Input::Earlier(library.list()));
        });
    }

    pub(super) fn earlier(&mut self, all: Vec<Entry>) {
        let since = std::mem::replace(&mut self.own.earlier, all);
        for entry in since {
            self.own.files(entry);
        }
        let now = self.own.record.entry().id.clone();
        self.own.earlier.retain(|entry| entry.id != now);
    }

    /// What was said since is written down. What the user has to show for it is
    /// up to date.
    pub(super) fn records(&mut self) {
        let (said, going) = self.talk.to_keep();
        let long = going.iter().map(|going| going.text.len()).sum();
        let more = long != self.own.going;
        let soon = self.own.written.is_some_and(|written| written.elapsed() < OFTEN);
        self.own.owes = said.is_empty() && more && soon;
        if !said.is_empty() || more && !soon {
            (self.own.written, self.own.going) = (Some(Instant::now()), long);
            let written = self.own.record.says(said, &going);
            self.tells_trouble(written);
        }
        let record = &self.own.record;
        if record.is_empty() || !record.is_asked() {
            self.next.goes_on = None;
        } else if self.next.goes_on.as_ref() != Some(record.entry()) {
            self.next.goes_on = Some(record.entry().clone());
        }
        let last = &self.own.earlier[..self.own.earlier.len().min(LAST)];
        if self.next.earlier != last {
            self.next.earlier = last.to_vec();
        }
        if self.next.remembers != *self.own.remembers.lines() {
            self.next.remembers = self.own.remembers.lines().clone();
        }
    }

    /// The conversation goes on whatever the disk says, once in the log.
    fn tells_trouble(&mut self, written: std::io::Result<()>) {
        let troubled = written.is_err();
        if let Err(error) = written
            && !self.own.troubled
        {
            log::warn!("library: what is said couldn't be kept: {error}");
        }
        self.own.troubled = troubled;
    }

    /// Nothing more is said nor done in the conversation.
    fn silences(&mut self) {
        let acts = self.talk.stop();
        // Its agent goes with it.
        self.act(acts.into_iter().filter(|act| matches!(act, Act::Hush { .. })).collect());
        self.stop_acting();
    }

    /// The conversation is over: it goes in the list. Which one it is, when it
    /// is kept. One where all that was `asked` is another leaves nothing.
    pub(super) fn leaves(&mut self, asked: bool) -> Option<String> {
        self.silences();
        let (said, _) = self.talk.to_keep();
        let written = self.own.record.says(said, &[]);
        self.tells_trouble(written);
        let blank = self.own.library.begin(Of::Conversation);
        let record = std::mem::replace(&mut self.own.record, blank);
        (self.own.meeting, self.own.first, self.own.written, self.own.going) = (None, None, None, 0);
        self.own.since.clear();
        if matches!(self.own.back, Some((_, Back::Goes(..)))) {
            // It is of the conversation that is over.
            self.is_told();
        }
        let only_asked = asked && !record.is_more();
        let entry = self.lets_go(record, |record| {
            if only_asked {
                record.vanishes();
                return None;
            }
            record.ends()
        })?;
        let id = entry.id.clone();
        self.own.files(entry);
        Some(id)
    }

    /// Has done with `record` as `ends` does: what goes in the list. The agent
    /// keeps nothing either of one that leaves nothing.
    fn lets_go(&mut self, record: Record, ends: impl FnOnce(Record) -> Option<Entry>) -> Option<Entry> {
        let sessions = self.own.library.sessions(&record.entry().id);
        let entry = ends(record);
        if entry.is_none() && !sessions.is_empty() {
            self.own.to_forget.extend(sessions);
            // It is told once it is there again.
            self.keeps_to_forget();
        }
        entry
    }

    /// The next conversation is `id`: it isn't started.
    fn takes_up(&mut self, id: &str) {
        let of = self.own.library.entry(id).map(|entry| entry.of);
        if of == Some(Of::Meeting) {
            // Another conversation, about it.
            self.own.meeting = Some(id.into());
        } else if let Some(record) = self.own.library.take_up(id) {
            self.past = record.past(self.settings.agent().id());
            self.own.record = record;
            self.own.earlier.retain(|entry| entry.id != id);
        }
    }

    /// Goes on with `id`, that the user `asked` for in this conversation, or
    /// chose in the list. Whether it can.
    pub(super) fn goes_on(&mut self, id: &str, asked: bool) -> bool {
        if self.own.record.entry().id == id {
            return false;
        }
        let Some(entry) = self.own.library.entry(id) else {
            self.own.earlier.retain(|entry| entry.id != id);
            self.talk.notice(self.words().pick(
                "This conversation isn't on this computer any more.",
                "Cette conversation n'est plus sur cet ordinateur.",
            ));
            return false;
        };
        let before = self.leaves(asked);
        self.renew();
        self.takes_up(id);
        self.start_agent();
        let title = if entry.title.is_empty() { untitled(self.words()).into() } else { entry.title };
        self.tells(title, Some(Back::Goes(before, asked)));
        true
    }

    /// Goes on with the one that was found, where the user's words are answered.
    fn goes_on_as_asked(&mut self, entry: &Entry, now: Instant) -> Vec<Act> {
        let said = self.consent.said().last().cloned();
        if !self.goes_on(&entry.id, true) {
            return self.over(now);
        }
        let Some(said) = said else { return Vec::new() };
        self.own.first = Some(BACK);
        self.talk.told(said, now)
    }

    /// What was said before, for an agent that wasn't there.
    pub(super) fn before(&self) -> String {
        let record = &self.own.record;
        let id = if record.is_answered() { Some(&record.entry().id) } else { self.own.meeting.as_ref() };
        let id = id.filter(|id| !id.is_empty());
        id.and_then(|id| Some(retold(&self.own.library.read(id)?, &self.own.library.place(id)))).unwrap_or_default()
    }

    /// Keeps how the agent takes the conversation up again.
    pub(super) fn keeps_session(&mut self) {
        let Some(session) = &self.session else { return };
        if let Some(past) = session.past() {
            let written = self.own.record.is_with(session.kind().id(), past, session.sessions());
            self.tells_trouble(written);
        }
    }

    /// The agent found a title.
    pub(super) fn titled(&mut self, title: &str) {
        // That of a copy says that it is one.
        if !title.trim_end().ends_with("(fork)") {
            self.own.record.is_titled(title, Titled::Agent);
        }
    }

    pub(super) fn renames(&mut self, id: &str, title: &str) {
        if self.own.record.entry().id == id {
            self.own.record.is_titled(title, Titled::User);
            return;
        }
        if let Err(error) = self.own.library.rename(id, title) {
            log::warn!("library: {id} couldn't be renamed: {error}");
        }
        if let Some(entry) = self.own.library.entry(id) {
            self.own.files(entry);
        }
    }

    /// Deletes `id` for good, and what agents keep of it. The one going on is
    /// over: another begins.
    pub(super) fn deletes(&mut self, id: &str) {
        let sessions = self.own.library.sessions(id);
        if self.own.record.entry().id == id {
            // Nothing of it is to be written any more.
            self.silences();
            self.talk.to_keep();
            let blank = self.own.library.begin(Of::Conversation);
            std::mem::replace(&mut self.own.record, blank).vanishes();
            self.renew();
            self.start_agent();
        } else {
            self.noting.lets_go(id);
            if let Err(error) = self.own.library.delete(id) {
                log::warn!("library: {id} couldn't be deleted: {error}");
            }
        }
        if self.own.library.entry(id).is_none() {
            self.own.earlier.retain(|entry| entry.id != id);
        }
        self.own.back.take_if(|(_, back)| matches!(back, Back::Goes(Some(before), _) if before == id));
        self.own.to_forget.extend(sessions);
        self.forgets_for_good();
    }

    /// Has the agent delete what it keeps of what the user deleted. Another
    /// agent does once it is there: which it is may be another day.
    pub(super) fn forgets_for_good(&mut self) {
        let Some(session) = self.session.as_mut().filter(|_| self.next.agent == super::Agent::Ready) else {
            return self.keeps_to_forget();
        };
        let agent = session.kind().id();
        let mut left = Vec::new();
        for (of, id) in std::mem::take(&mut self.own.to_forget) {
            if of != agent {
                left.push((of, id));
            } else if let Err(error) = session.forget(id) {
                log::warn!("agent: couldn't be written to: {error}");
            }
        }
        self.own.to_forget = left;
        self.keeps_to_forget();
    }

    fn keeps_to_forget(&self) {
        let file = gone(&self.places);
        let kept = if self.own.to_forget.is_empty() {
            if file.exists() { std::fs::remove_file(file) } else { Ok(()) }
        } else {
            serde_json::to_vec(&self.own.to_forget).map_err(Into::into).and_then(|text| std::fs::write(file, text))
        };
        if let Err(error) = kept {
            log::warn!("library: what agents are to delete couldn't be kept: {error}");
        }
    }

    /// Does what the agent asks of the application.
    pub(super) fn does(&mut self, step: Step, now: Instant) -> Vec<Act> {
        match step {
            Step::Aside => self.leaves_it_to_them(),
            Step::Remember(text) => self.remembers_it(&text),
            Step::Forget(text) => self.forgets_it(&text),
            Step::Setting(name, asked) => return self.puts_setting(&name, &asked, now),
            Step::Resume(which) => self.looks_for(which),
            step => self.does_aside(step),
        }
        Vec::new()
    }

    /// What it was just told was said to someone else, as the agent tells.
    fn leaves_it_to_them(&mut self) {
        if !self.talk.was_aside() {
            self.own.told.push(TO_YOU.into());
            return;
        }
        log::info!("heard: it was said to someone else");
        // It allows nothing, of what it goes on with either.
        if !self.talk.follows().cut {
            self.is_for_nobody();
        }
    }

    /// Whether the user asked for it, in words that `ask` for just that, or by
    /// a yes to a question that does.
    fn is_asked(&self, asks: fn(&str) -> bool) -> bool {
        let said = self.consent.said();
        let agreed = said.last().is_some_and(|said| approval::verdict(said) == Some(approval::Verdict::Allow));
        said.iter().any(|said| asks(said)) || agreed && self.talk.follows().question.as_deref().is_some_and(asks)
    }

    fn remembers_it(&mut self, text: &str) {
        if !self.is_asked(remembers::asks_to_remember) {
            self.own.told.push(NOT_ASKED.into());
            return;
        }
        match self.own.remembers.with(text) {
            Ok(lines) => {
                let news = self.words().pick("I'll remember", "Je m'en souviendrai");
                self.remembers_now(&lines, news);
            }
            Err(remembers::Not::Secret) => self.own.told.push(SECRET.into()),
            Err(remembers::Not::Full) => self.own.told.push(FULL.into()),
            Err(remembers::Not::Known | remembers::Not::Empty) => {}
        }
    }

    fn forgets_it(&mut self, text: &str) {
        if !self.is_asked(remembers::asks_to_forget) {
            self.own.told.push("Not forgotten: only the user asks for that.".into());
            return;
        }
        match self.own.remembers.without(text) {
            Some(lines) => {
                let news = self.words().pick("Forgotten", "C'est oublié");
                self.remembers_now(&lines, news);
            }
            None => self.own.told.push("Nothing you remember is about that.".into()),
        }
    }

    fn remembers_now(&mut self, lines: &[String], news: &str) {
        let before = self.own.remembers.lines().to_vec();
        if let Err(error) = self.own.remembers.puts(lines) {
            log::warn!("remembers: it couldn't be written: {error}");
            self.own.told.push(format!("It couldn't be kept: {error}. Tell the user."));
            return;
        }
        // It was there when that was said.
        self.own.remembered = self.own.remembers.told();
        self.tells(news.into(), Some(Back::Remembers(before)));
    }

    /// The user corrected what is remembered.
    pub(super) fn corrects(&mut self, lines: &[String]) {
        if let Err(error) = self.own.remembers.puts(lines) {
            log::warn!("remembers: it couldn't be written: {error}");
        }
    }

    /// Looks for the conversation the user means, away from this one.
    fn looks_for(&mut self, which: String) {
        if self.own.arrived {
            self.own.told.push(HERE.into());
            return;
        }
        let Some(mut finder) = self.own.finder.take() else {
            self.own.told.push("It is still looking. Try again.".into());
            return;
        };
        let (told, now) = (self.told.clone(), self.own.record.entry().id.clone());
        let looks = std::thread::Builder::new().name("library".into()).spawn(move || {
            let meant = finder.meant(&which, &Zoned::now(), Some(&now));
            let _ = told.send(Input::Found(finder, meant));
        });
        self.own.looks = looks.is_ok();
        if let Err(error) = looks {
            log::warn!("library: {error}");
            self.own.finder = Some(Box::new(Finder::new(self.own.library.clone())));
        }
    }

    pub(super) fn found(&mut self, finder: Box<Finder>, meant: Meant) {
        self.own.finder = Some(finder);
        if !std::mem::take(&mut self.own.looks) {
            // They want something else since.
            return;
        }
        match meant {
            Meant::One(entry) => self.own.found = Some(entry),
            Meant::None(last) => self.own.told.push(none_is(&last)),
        }
    }

    /// Changes a setting, or asks the user first when it takes away some of
    /// what protects them.
    fn puts_setting(&mut self, name: &str, asked: &str, now: Instant) -> Vec<Act> {
        let there = There {
            options: &self.next.options,
            microphones: &audio::microphones,
            speakers: &audio::speakers,
            usual: &audio::usual,
        };
        if name.is_empty() {
            self.own.told.push(own::listed(&self.answers(), &there));
            return Vec::new();
        }
        // In a call it writes though it is set to speak: it isn't that already.
        let as_it_is = |not| if name == own::ANSWERS && self.is_among_others() { own::put(&self.answers(), name, asked, &there) } else { Err(not) };
        let put = match own::put(&self.settings, name, asked, &there).or_else(as_it_is) {
            Ok(put) => put,
            Err(Not(why)) => {
                // Said first: a list of what there is reads like a success.
                self.own.told.push(format!("Nothing was changed. {why}"));
                return Vec::new();
            }
        };
        let values = own::changes(&self.settings, &put.settings);
        let Some(lowers) = own::lowers(&self.settings, &put.settings) else {
            let was_aloud = self.next.aloud;
            self.sets(values, put.news);
            if name == own::ANSWERS {
                self.is_heard_by_all(!put.settings.writes);
                if let Some((_, Back::Settings(_, aloud))) = &mut self.own.back {
                    aloud.get_or_insert(was_aloud);
                }
            }
            return Vec::new();
        };
        if !lowers.is_asked_by(self.consent.said().iter()) {
            log::warn!("settings: {name} was to be {asked}, which the user didn't ask for");
            self.own.told.push(NOT_THEIRS.into());
            return Vec::new();
        }
        self.own.sure.push_back((values, put.news));
        let (question, ask) = acting::sure(lowers.question);
        self.asks(question, ask, now)
    }

    /// The user answered whether a setting is to be changed.
    pub(super) fn is_sure(&mut self, yes: bool) {
        match self.own.sure.pop_front() {
            Some((values, news)) if yes => self.sets(values, news),
            Some(_) => self.own.since.push(REFUSED),
            None => {}
        }
    }

    /// Changes these settings at once. One that starts the agent again waits
    /// for the end of its turn.
    pub(super) fn sets(&mut self, values: Map<String, Value>, news: String) {
        if values.contains_key("acts") && self.talk.works() {
            self.own.later = Some((values, news));
            return;
        }
        let (mut before, mut aloud) = (self.has_set(&values), None);
        self.own.together += 1;
        let more = match self.own.back.take() {
            Some((_, Back::Settings(first, first_aloud))) if self.own.together > 1 => {
                before.extend(first);
                aloud = first_aloud;
                true
            }
            _ => false,
        };
        let many = self.own.together;
        let news = if more {
            self.words().pick(format!("{many} settings changed"), format!("{many} réglages changés"))
        } else {
            self.own.together = 1;
            news
        };
        self.tells(news, Some(Back::Settings(before, aloud)));
    }

    /// Changes these settings, here and in the window: the values there were.
    fn has_set(&mut self, values: &Map<String, Value>) -> Map<String, Value> {
        let settings = own::changed(&self.settings, values);
        let before = own::changes(&settings, &self.settings);
        self.tells_settings(values.clone());
        let acts = self.change(settings);
        self.act(acts);
        before
    }

    /// The window has these settings follow.
    pub(super) fn tells_settings(&mut self, values: Map<String, Value>) {
        let number = self.next.set.last().map_or(0, |(number, _)| *number) + 1;
        self.next.set.push((number, values));
        let old = self.next.set.len().saturating_sub(CHANGES);
        self.next.set.drain(..old);
    }

    /// The user said to answer in writing, or aloud. `before` is whether the
    /// setting was to write, and whether it was heard though others are there.
    pub(super) fn has_switched(&mut self, writes: bool, before: (bool, bool)) {
        let values = |writes: bool| Map::from_iter([("writes".to_string(), Value::from(writes))]);
        self.tells_settings(values(writes));
        self.tells(own::answers(writes, self.words()), Some(Back::Settings(values(before.0), Some(before.1))));
    }

    /// They are asked before everything once they say so, whatever the agent
    /// makes of it.
    pub(super) fn asks_from_now_on(&mut self, said: &str) {
        if self.settings.asks != Asks::Always && own::is_to_ask(said) {
            let values = Map::from_iter([("asks".to_string(), Value::from("always"))]);
            let news = own::asks_always(self.words());
            self.sets(values, news);
            self.own.since.push(ASKS);
        }
    }

    /// Tells the user something in a few words, with what takes it back.
    pub(super) fn tells(&mut self, text: String, back: Option<Back>) {
        let long = if matches!(back, Some(Back::Goes(..))) { SHOWN_LONG } else { SHOWN };
        let then = if back.is_some() { Then::Undo } else { Then::Nothing };
        self.has_news(text, then, back, long);
    }

    /// The same for all that is told beside the conversation: one thing at a
    /// time, for as `long`. What was told before can't be taken back any more.
    pub(super) fn has_news(&mut self, text: String, then: Then, back: Option<Back>, long: Duration) {
        let id = self.another();
        self.has_news_of(id, text, then, back, long);
    }

    /// The same, about what has the number `id` already.
    pub(super) fn has_news_of(&mut self, id: u64, text: String, then: Then, back: Option<Back>, long: Duration) {
        self.talk.undoes = back.is_some();
        self.next.news = Some(News { id, text, then });
        self.own.back = back.map(|back| (id, back));
        self.own.old = Some(Instant::now() + long);
    }

    /// A number for what is told next, or for what goes on beside the
    /// conversation: no two of them have the same.
    pub(super) fn another(&mut self) -> u64 {
        self.own.number += 1;
        self.own.number
    }

    /// What was told is too old to be taken back, or was.
    fn is_told(&mut self) {
        self.next.news = None;
        (self.own.back, self.own.old, self.talk.undoes) = (None, None, false);
    }

    /// Takes back what was told last, or nothing when that isn't `id` any more.
    pub(super) fn undoes(&mut self, id: Option<u64>) {
        let Some((_, back)) = self.own.back.take_if(|(of, _)| id.is_none_or(|id| id == *of)) else {
            return;
        };
        self.is_told();
        match back {
            Back::Settings(values, aloud) => {
                self.has_set(&values);
                if let Some(aloud) = aloud {
                    self.is_heard_by_all(aloud);
                }
                self.own.since.push(UNDONE);
            }
            Back::Remembers(lines) => self.corrects(&lines),
            Back::Voice(before) => self.voice_was(before.map(|voice| *voice)),
            Back::People(before) => self.people_were(*before),
            Back::Names(before) => self.names_were(*before),
            Back::Replaced(replaced) => {
                if let Some(doer) = &self.doer {
                    doer.put_back(replaced);
                }
            }
            Back::Goes(before, asked) => {
                self.silences();
                let (said, _) = self.talk.to_keep();
                let written = self.own.record.says(said, &[]);
                self.tells_trouble(written);
                let blank = self.own.library.begin(Of::Conversation);
                let record = std::mem::replace(&mut self.own.record, blank);
                // As if they had never come back to it, unless they said more
                // there since: that is kept.
                let more = record.since() > usize::from(asked);
                if let Some(entry) = self.lets_go(record, if more { Record::ends } else { Record::reverts }) {
                    self.own.files(entry);
                }
                self.renew();
                if let Some(before) = before {
                    self.takes_up(&before);
                }
                self.start_agent();
            }
        }
    }

    /// What is to be told to the agent before its next message.
    pub(super) fn tells_first(&mut self) -> String {
        let mut first = String::new();
        let remembers = self.own.remembers.told();
        if remembers != self.own.remembered {
            first.push_str(if remembers.is_empty() {
                "What you were told to remember of the user no longer counts: they took it away themselves. There is nothing to do nor say about it.\n"
            } else {
                &remembers
            });
            first.push('\n');
            self.own.remembered = remembers;
        }
        let since = std::mem::take(&mut self.own.since);
        if !since.is_empty() {
            first.push_str(&since.join("\n"));
            first.push_str("\n\n");
        }
        let before = self.own.first.take();
        self.own.arrived = before.is_some();
        if let Some(before) = before {
            first.push_str(before);
            first.push_str("\n\n");
        }
        first
    }

    /// The agent is told what came of its own steps, when there is nothing on
    /// the screen to go on from.
    pub(super) fn tells_own(&mut self) -> Option<Message> {
        let text = self.own.tells()?;
        Some(Message { text, said: String::new(), picture: None })
    }

    pub(super) fn came_of_own(&mut self) -> String {
        self.own.tells().map(|told| format!("{told}\n")).unwrap_or_default()
    }

    /// The one that was found is gone on with, once the agent is done.
    pub(super) fn goes_on_found(&mut self, now: Instant) -> Option<Vec<Act>> {
        let entry = self.own.found.take()?;
        Some(self.goes_on_as_asked(&entry, now))
    }

    /// After anything happened: what waited goes on, and what is old goes.
    pub(super) fn rests(&mut self, now: Instant) {
        self.records();
        if self.finishing
            && !self.own.waits()
            && !self.talk.hears()
            && let Some(outcome) = self.finished.take()
        {
            let acts = self.screen(doer::Happened::Finished(outcome), now);
            self.act(acts);
        }
        if !self.talk.works()
            && let Some((values, news)) = self.own.later.take()
        {
            self.sets(values, news);
        }
        if self.own.old.is_some_and(|old| old <= now) {
            self.is_told();
        }
    }
}
