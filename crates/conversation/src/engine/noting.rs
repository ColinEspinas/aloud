//! Notes of what is said around the user, for the engine: they are begun and
//! ended here, and made once it is over.
//!
//! Nothing is written down before the user has said once that the others
//! know. A call that ends ends its notes, and another is another meeting.

use super::{room::{Asks, Room}, *};
use crate::{
    library::Library,
    notes::{self, Taken, Taking, making, making::Making},
    under_way::{self, Stands, Then, What},
};
use screen::script::Step;
use speech::{
    audio::Nearby,
    calls::{self, Call, Watching},
    scribe::{Hears, Scribe, Who, Wrote},
};
use std::sync::atomic::AtomicBool;

/// How many of the last lines are shown.
const SHOWN: usize = 6;
/// How many times an agent is asked for the notes, and how long after the
/// one before failed: the computer may just have woken, with no network yet.
const TRIES: usize = 3;
const AGAIN: Duration = Duration::from_secs(30);
/// How long it stays told that they are ready.
const STAYS: Duration = Duration::from_secs(20);
/// The same when they are to be asked who was there, which comes after.
const STAYS_BEFORE: Duration = Duration::from_secs(8);
/// The longest it takes to make them.
const LONGEST: Duration = Duration::from_secs(300);

/// What happens to the notes.
pub enum Happened {
    /// A call began or changed, or there is none any more.
    Call(Option<Call>),
    /// To those with this number.
    Wrote(u64, Wrote),
    /// The computer can't be heard for them, and why, or can again.
    Deaf(u64, Option<String>),
    /// What the program that makes them says, and which one it is.
    Making(u64, usize, agents::Heard),
    /// The application stopped before the notes of these were made.
    Left(Vec<String>),
    /// What tells one voice from another is being downloaded, or was.
    Comes,
    Came(Result<(), String>),
}

/// All the notes under way: those being taken, and those of before that are
/// still being made.
pub struct Noting {
    pub(super) library: Library,
    /// The call the user is in.
    call: Option<Call>,
    watching: Option<Watching>,
    all: Vec<Noted>,
    /// Where those made since the agent was last told are.
    made: Vec<PathBuf>,
    /// The user talks to the application.
    pub(super) aside: bool,
    /// Those of the last time that wait for an agent to make them.
    left: Vec<String>,
    pub(super) room: Room,
}

/// One of them.
pub(super) struct Noted {
    pub id: u64,
    pub since: SystemTime,
    /// The call it is of, when it is of one.
    pub call: Option<Call>,
    /// It is still heard. What was said last is written after.
    heard: bool,
    scribe: Option<Scribe>,
    pub taking: Option<Taking>,
    hears: Hears,
    /// Whether the user is asked who is with them, and was told that someone is
    /// too far to be heard.
    pub asks: Asks,
    pub told_far: bool,
    /// When it is over, unless something is said in the room.
    pub ends: Option<Instant>,
    deaf: Option<String>,
    /// It is over, and all of it is written.
    taken: Option<Taken>,
    making: Option<Making>,
    /// When it is asked for again, or is no longer waited for.
    due: Option<Instant>,
}

impl Noting {
    pub fn new(library: Library) -> Self {
        Self {
            library,
            call: None,
            watching: None,
            all: Vec::new(),
            made: Vec::new(),
            aside: false,
            left: Vec::new(),
            room: Room::default(),
        }
    }

    /// The one being taken.
    pub(super) fn heard(&mut self) -> Option<&mut Noted> {
        self.all.iter_mut().find(|noted| noted.heard)
    }

    fn of(&mut self, id: u64) -> Option<&mut Noted> {
        self.all.iter_mut().find(|noted| noted.id == id)
    }

    /// What is written down now.
    pub(super) fn takes_down(&mut self) -> Option<&mut Taking> {
        self.heard()?.taking.as_mut()
    }

    pub(super) fn takes_down_now(&self) -> Option<&Taking> {
        self.all.iter().find(|noted| noted.heard)?.taking.as_ref()
    }

    /// Where it is with asking who is there.
    pub(super) fn asks(&self) -> Asks {
        self.all.iter().find(|noted| noted.heard).map_or(Asks::NotYet, |noted| noted.asks)
    }

    /// Whether notes are being taken: it answers in writing then, as in a call.
    pub fn takes(&self) -> bool {
        self.all.iter().any(|noted| noted.heard)
    }

    /// The user talks to the application: what they say isn't for the notes.
    pub fn aside(&mut self, aside: bool) {
        self.aside = aside;
        if let Some(scribe) = self.heard().and_then(|noted| noted.scribe.as_ref()) {
            scribe.aside(aside);
        }
    }

    /// The agent remembers none of what it was told.
    pub fn forgotten(&mut self) {
        if let Some(taking) = self.heard().and_then(|noted| noted.taking.as_mut()) {
            taking.forgotten();
        }
    }

    /// What the agent is told of them, before anything else.
    pub fn told(&mut self) -> String {
        let mut told: String = self
            .made
            .drain(..)
            .map(|place| {
                format!(
                    "What was said around the user is over. Its notes are in \"{}\", and all of it in \"{}\".\n",
                    place.join("notes.md").display(),
                    place.join("said.txt").display(),
                )
            })
            .collect();
        if let Some(taking) = self.heard().and_then(|noted| noted.taking.as_mut()) {
            told.push_str(&taking.told());
        }
        told
    }

    /// The meeting `id` is deleted: its notes aren't made any more.
    pub fn lets_go(&mut self, id: &str) {
        self.all.retain(|noted| noted.heard || !noted.is(id));
        self.room.lets_go(id);
    }

    /// The notes of `id` are taken, or still to be made.
    pub(super) fn is_at(&self, id: &str) -> bool {
        self.all.iter().any(|noted| noted.is(id))
    }

    /// How long until something is to be looked at.
    pub fn waits(&self) -> Option<Duration> {
        let due = |noted: &Noted| {
            let asks = if let Asks::Until(until) = noted.asks { Some(until) } else { None };
            noted.due.into_iter().chain(noted.ends.into_iter().chain(asks).filter(|_| noted.heard)).min()
        };
        let next = self.all.iter().filter_map(due).min();
        next.map(|next| next.saturating_duration_since(Instant::now()))
    }
}

impl Running {
    /// Notices from now on that a call begins, or ends.
    pub(super) fn watches_calls(&mut self) {
        if self.audio.is_none() {
            return;
        }
        let told = self.told.clone();
        let watching = calls::watch(move |call| {
            let _ = told.send(Input::Noting(Happened::Call(call)));
        });
        self.noting.watching =
            watching.map_err(|error| log::warn!("calls: they can't be noticed: {error}")).ok();
    }

    /// Looks for the notes that the application stopped before the end of.
    pub(super) fn looks_for_left(&self) {
        let (library, told) = (self.noting.library.clone(), self.told.clone());
        let looks = std::thread::Builder::new().name("notes".into()).spawn(move || {
            let left = notes::left(&library);
            if !left.is_empty() {
                let _ = told.send(Input::Noting(Happened::Left(left)));
            }
        });
        if let Err(error) = looks {
            log::warn!("notes: {error}");
        }
    }

    /// Has those of the last time made, unless they were given up.
    fn makes_left(&mut self) {
        for id in std::mem::take(&mut self.noting.left) {
            // Begun since they were looked for.
            if self.noting.all.iter().any(|noted| noted.is(&id)) {
                continue;
            }
            let Some(taken) = Taken::left(&self.noting.library, &id, self.words()) else { continue };
            if taken.tries() >= TRIES || !taken.says_something() {
                taken.as_it_is();
                continue;
            }
            let mut noted = Noted::new(self.another(), taken.began());
            noted.taken = Some(taken);
            let number = noted.id;
            self.noting.all.push(noted);
            self.makes_notes(number);
        }
    }

    /// Does `step` when it is about notes. What is left for the screen.
    pub(super) fn does_notes(&mut self, step: Step) -> Result<(), Step> {
        match step {
            Step::Notes => self.takes_notes(),
            Step::Jot(text) => self.jots(&text),
            step => return Err(step),
        }
        Ok(())
    }

    /// Takes notes from now on, unless it does already.
    pub(super) fn takes_notes(&mut self) {
        if !self.noting.takes() {
            self.begins_notes();
        }
    }

    fn begins_notes(&mut self) {
        let id = self.another();
        let taking = Taking::begin(&self.noting.library, self.words());
        let mut noted = Noted::new(id, taking.began());
        (noted.call, noted.heard, noted.taking) = (self.noting.call.clone(), true, Some(taking));
        self.noting.all.push(noted);
        self.begins_in_the_room();
        if self.audio.is_none() {
            return;
        }
        let told = self.told.clone();
        let scribe = Scribe::start(self.models.clone(), move |wrote| {
            let _ = told.send(Input::Noting(Happened::Wrote(id, wrote)));
        });
        match scribe {
            Ok(scribe) => {
                // They may be talking to it already.
                scribe.aside(self.noting.aside);
                if let Some(noted) = self.noting.of(id) {
                    noted.scribe = Some(scribe);
                }
                self.hears_around(id);
            }
            Err(error) => {
                log::warn!("notes: {error}");
                self.can_t_take(id);
            }
        }
    }

    /// Has the call of `id` heard for it, or all that the computer plays.
    fn hears_around(&mut self, id: u64) {
        let Some(audio) = self.audio.clone() else { return };
        let Some((scribe, call)) = self.noting.of(id).and_then(|noted| Some((noted.scribe.as_ref()?, &noted.call)))
        else {
            return;
        };
        let (ear, told, deaf) = (scribe.ear(), self.told.clone(), AtomicBool::new(false));
        let says = move |why| {
            let _ = told.send(Input::Noting(Happened::Deaf(id, why)));
        };
        let heard = audio.hear_around(call.as_ref().and_then(|call| call.process), move |nearby| match nearby {
            Nearby::Said(who, sound) => {
                if who == Who::Others && deaf.swap(false, Ordering::Relaxed) {
                    says(None);
                }
                ear.hear(who, sound);
            }
            Nearby::Deaf(why) => {
                deaf.store(true, Ordering::Relaxed);
                says(Some(why));
            }
        });
        if let Err(error) = heard {
            log::warn!("notes: {error}");
            self.can_t_take(id);
        }
    }

    /// What hears isn't there: there are no notes.
    fn can_t_take(&mut self, id: u64) {
        if let Some(audio) = &self.audio {
            audio.hear_less();
        }
        self.noting.all.retain(|noted| noted.id != id);
        self.talk.notice(self.words().pick(
            "Notes can't be taken now: what understands speech isn't ready.",
            "Impossible de prendre des notes pour l'instant : la reconnaissance de la parole n'est pas prête.",
        ));
    }

    pub(super) fn jots(&mut self, text: &str) {
        if let Some(taking) = self.noting.heard().and_then(|noted| noted.taking.as_mut())
            && let Err(error) = taking.jots(text)
        {
            log::warn!("notes: what was jotted down isn't kept yet: {error}");
        }
    }

    /// Ends the ones being taken.
    pub(super) fn ends_the_notes(&mut self) -> Vec<Act> {
        if let Some(id) = self.noting.heard().map(|noted| noted.id) {
            self.ends_notes(id);
        }
        Vec::new()
    }

    /// Ends `id`, when it is notes: they are made then. Those that are being
    /// made are given up, and what was said is kept.
    pub(super) fn ends_notes(&mut self, id: u64) {
        let Some(noted) = self.noting.of(id) else { return };
        if !noted.heard {
            if let Some(taken) = noted.taken.take() {
                self.noted(id, taken.as_it_is());
            }
            return;
        }
        noted.heard = false;
        // It writes what is left, then tells that it is over.
        let writes = noted.scribe.take().is_some();
        if let Some(audio) = &self.audio {
            audio.hear_less();
        }
        if !writes {
            self.all_is_written(id);
        }
    }

    fn all_is_written(&mut self, id: u64) {
        let taken = self.noting.of(id).and_then(|noted| noted.taking.take()).and_then(Taking::ends);
        match taken {
            Some(taken) if taken.says_something() => {
                if let Some(noted) = self.noting.of(id) {
                    noted.taken = Some(taken);
                }
                self.makes_notes(id);
            }
            taken => {
                let entry = taken.and_then(Taken::as_it_is);
                if entry.is_none() {
                    let text = self.words().pick("Nothing was said: there are no notes", "Rien n'a été dit : pas de notes");
                    self.has_news(text.into(), Then::Nothing, None, STAYS);
                }
                self.noted(id, entry);
            }
        }
    }

    /// Has the notes of `id` made, by an agent of their own.
    fn makes_notes(&mut self, id: u64) {
        let kind = self.settings.agent();
        let program = (self.finds)(kind);
        // It is to do nothing, whatever the user lets the other do: what was
        // said could ask for it.
        let careful: &[&str] = match kind {
            AgentKind::ClaudeCode => &["default"],
            _ => &["default", "read-only", "plan"],
        };
        let mut options: Vec<(String, String)> = self
            .settings
            .chosen()
            .filter(|(id, _)| *id != "mode")
            .chain(careful.iter().map(|mode| ("mode", *mode)))
            .map(|(id, value)| (id.to_string(), value.to_string()))
            .collect();
        options.sort_by_key(|(id, _)| id != "model");
        let Some(noted) = self.noting.of(id) else { return };
        let Some(taken) = &mut noted.taken else { return };
        taken.tried();
        noted.due = Some(Instant::now() + LONGEST);
        let tried = taken.tries();
        let setup = Setup {
            // Not one of the user's: nothing in it is for this.
            folder: taken.place(),
            instructions: making::INSTRUCTIONS.into(),
            options,
            // Not even what asks nothing before it is used.
            bare: true,
            ..Setup::default()
        };
        let made = program
            .ok_or_else(|| "the agent isn't there".to_string())
            .and_then(|program| Session::start(self.runner.as_ref(), kind, &program, &setup))
            .and_then(|(session, mut hearing)| {
                noted.making = Some(Making::begin(session, taken).map_err(|error| error.to_string())?);
                let told = self.told.clone();
                let hears = async move {
                    while let Some(heard) = hearing.next().await {
                        if told.send(Input::Noting(Happened::Making(id, tried, heard))).is_err() {
                            break;
                        }
                    }
                };
                std::thread::Builder::new()
                    .name("notes".into())
                    .spawn(move || futures::executor::block_on(hears))
                    .map_err(|error| error.to_string())
            });
        if let Err(why) = made {
            self.not_made(id, &why);
        }
    }

    /// They couldn't be made: it is tried again, or what was said is kept
    /// without them.
    fn not_made(&mut self, id: u64, why: &str) {
        let Some(noted) = self.noting.of(id) else { return };
        log::warn!("notes: they couldn't be made: {why}");
        noted.making = None;
        noted.due = None;
        let tries = noted.tries();
        if tries < TRIES {
            noted.due = Some(Instant::now() + AGAIN * tries as u32);
            return;
        }
        let taken = noted.taken.take();
        if let Some(taken) = &taken {
            self.remembers_who(taken, Vec::new(), None);
        }
        let entry = taken.and_then(Taken::as_it_is);
        self.noted(id, entry);
        self.tells_notes(self.words().pick(
            "The notes couldn't be made. What was said is kept.",
            "Les notes n'ont pas pu être faites. Ce qui a été dit est gardé.",
        ));
    }

    /// `id` is over, and is in the list as `entry`.
    fn noted(&mut self, id: u64, entry: Option<Entry>) {
        self.noting.all.retain(|noted| noted.id != id);
        if let Some(entry) = entry {
            self.own.files(entry);
        }
    }

    fn tells_notes(&mut self, text: &str) {
        let stays = if self.noting.room.asks() { STAYS_BEFORE } else { STAYS };
        self.has_news(text.into(), Then::Open, None, stays);
    }

    /// Takes in what happened to the notes.
    pub(super) fn notes_happened(&mut self, happened: Happened) {
        match happened {
            Happened::Left(left) => self.noting.left = left,
            Happened::Comes => {}
            Happened::Came(came) => self.apart_came(came),
            Happened::Call(call) => self.is_in(call),
            Happened::Wrote(id, wrote) => self.wrote(id, wrote),
            Happened::Deaf(id, why) => {
                if let Some(why) = &why {
                    log::warn!("notes: the computer can't be heard: {why}");
                }
                if let Some(noted) = self.noting.of(id) {
                    noted.deaf = why;
                }
            }
            Happened::Making(id, tried, heard) => {
                let Some(noted) = self.noting.of(id).filter(|noted| noted.tries() == tried) else { return };
                let made = noted.making.as_mut().and_then(|making| making.heard(heard));
                // What the agent keeps of it goes with it, if it is deleted.
                if let (Some(making), Some(taken)) = (&noted.making, &mut noted.taken)
                    && let Err(error) = taken.is_known_by(making.session())
                {
                    log::warn!("notes: which session makes them couldn't be kept: {error}");
                }
                match made {
                    None => {}
                    Some(Err(why)) => self.not_made(id, &why),
                    Some(Ok(notes)) => {
                        noted.making = None;
                        let Some(mut taken) = noted.taken.take() else { return };
                        self.noting.made.push(taken.place());
                        let found = taken.finds(&notes.voices);
                        self.remembers_who(&taken, found, notes.language);
                        let entry = taken.noted(notes).unwrap_or_else(|error| {
                            log::warn!("notes: they couldn't be kept: {error}");
                            None
                        });
                        self.noted(id, entry);
                        self.tells_notes(self.words().pick("The notes are ready", "Les notes sont prêtes"));
                    }
                }
            }
        }
    }

    /// The user is in `call`, or in none.
    fn is_in(&mut self, call: Option<Call>) {
        self.next.in_call = call.is_some();
        self.noting.call.clone_from(&call);
        let Some(noted) = self.noting.heard() else { return };
        let id = noted.id;
        if call.is_none() {
            if noted.call.is_some() {
                if self.stays_in_the_room() {
                    self.hears_around(id);
                } else {
                    self.ends_notes(id);
                }
            }
        } else if noted.call != call {
            // What they were in is a call from now on, or the program plays
            // from elsewhere.
            noted.call = call;
            noted.ends = None;
            if let Some(taking) = &mut noted.taking {
                taking.is_in_a_call(true);
            }
            self.hears_around(id);
        }
    }

    fn wrote(&mut self, id: u64, mut wrote: Wrote) {
        if let Wrote::Said(said) = &mut wrote
            && said.who == Who::You
        {
            let Some(text) = self.is_for_the_notes(std::mem::take(&mut said.text)) else { return };
            said.text = text;
        }
        let Some(noted) = self.noting.of(id) else { return };
        match wrote {
            Wrote::Ready => {}
            Wrote::Said(said) => {
                if said.who == Who::You {
                    noted.ends = None;
                }
                if let Some(Err(error)) = noted.taking.as_mut().map(|taking| taking.says(said)) {
                    log::warn!("notes: what is said isn't kept yet: {error}");
                }
                self.looks_at_who_is_there(Instant::now());
            }
            Wrote::Hears(hears) => {
                noted.hears = hears;
                self.hears_the_room(hears);
            }
            Wrote::Stops(why) => {
                log::info!("notes: over by themselves: {why:?}");
                if noted.heard {
                    self.ends_notes(id);
                }
            }
            Wrote::Failed => self.can_t_take(id),
            Wrote::Over => self.all_is_written(id),
        }
    }

    /// What failed is tried again.
    pub(super) fn goes_on_noting(&mut self, now: Instant) {
        self.goes_on_in_the_room(now);
        // Before it is ready, asking for them would be a try for nothing.
        if self.next.agent == Agent::Ready && !self.noting.left.is_empty() {
            self.makes_left();
        }
        let due: Vec<(u64, bool)> = self
            .noting
            .all
            .iter()
            .filter(|noted| noted.due.is_some_and(|due| due <= now))
            .map(|noted| (noted.id, noted.making.is_some()))
            .collect();
        for (id, making) in due {
            if making {
                self.not_made(id, "it took too long");
            } else {
                self.makes_notes(id);
            }
        }
    }

    /// The notes are in the list of what goes on, with what was just said.
    pub(super) fn gathers_notes(&mut self) {
        let words = self.words();
        self.next.under_way.retain(|one| !matches!(one.what, What::Notes { .. }));
        self.next.notes = None;
        self.talk.noting = self.noting.takes();
        self.talk.asks_who = self.asks_who();
        self.talk.there = self.noting.takes_down_now().map_or_else(|| self.noting.room.there(), Taking::called);
        for noted in &self.noting.all {
            let (name, stands) = if noted.heard {
                (words.pick("Taking notes", "Prise de notes"), Stands::Goes)
            } else {
                (words.pick("Writing the notes", "Rédaction des notes"), Stands::Ends)
            };
            self.next.under_way.push(UnderWay {
                id: noted.id,
                what: What::Notes { since: noted.since },
                name: name.into(),
                now: noted.trouble(words),
                far: None,
                stands,
            });
            if let Some(taking) = noted.taking.as_ref().filter(|_| noted.heard) {
                let mut said: Vec<_> = taking
                    .lines()
                    .rev()
                    .take(SHOWN)
                    .map(|line| under_way::Said {
                        at: noted.since + line.at,
                        by: line.who,
                        text: line.text,
                    })
                    .collect();
                said.reverse();
                self.next.notes = Some(under_way::Notes {
                    said,
                    wrote: taking.jotted().to_vec(),
                    deaf: noted.hears == Hears::NoWords,
                    asks_who: self.talk.asks_who,
                    both: noted.call.is_some() && taking.is_a_room(),
                });
            }
        }
    }
}

impl Noted {
    fn new(id: u64, since: SystemTime) -> Self {
        Self {
            id,
            since,
            call: None,
            heard: false,
            scribe: None,
            taking: None,
            hears: Hears::Well,
            asks: Asks::NotYet,
            told_far: false,
            ends: None,
            deaf: None,
            taken: None,
            making: None,
            due: None,
        }
    }

    /// Whether it is kept as `id`.
    fn is(&self, id: &str) -> bool {
        self.taking.as_ref().map(Taking::id).or(self.taken.as_ref().map(Taken::id)) == Some(id)
    }

    /// How many times they were asked for.
    fn tries(&self) -> usize {
        self.taken.as_ref().map_or(0, Taken::tries)
    }

    /// What stands in the way of the notes, for the user.
    fn trouble(&self, words: speech::Language) -> String {
        // Outside a call, nothing may be playing.
        let nobody = self.hears == Hears::NoOthers && self.call.is_some();
        match () {
            () if !self.heard => "",
            // The system says nothing when it refuses: all it gives is silence.
            () if (nobody || self.deaf.is_some()) && cfg!(target_os = "macos") => words.pick(
                "I can't hear the others. Allow Aloud in System Settings, Privacy & Security, Screen & System Audio Recording.",
                "Je n'entends pas les autres. Autorisez Aloud dans Réglages Système, Confidentialité et sécurité, Enregistrement de l'écran et de l'audio du système.",
            ),
            () if self.deaf.is_some() => {
                words.pick("I can't hear the computer.", "Je n'entends pas l'ordinateur.")
            }
            () if nobody => words.pick("I don't hear the others yet.", "Je n'entends pas encore les autres."),
            () if self.hears == Hears::NoWords && self.call.is_some() => {
                words.pick("I hear the call, but no words.", "J'entends l'appel, mais aucun mot.")
            }
            () if self.hears == Hears::NoWords => {
                words.pick("I hear the sound, but no words.", "J'entends le son, mais aucun mot.")
            }
            () => "",
        }
        .into()
    }
}
