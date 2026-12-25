//! The user's voice, for what others say near them to be left alone, and those
//! of the others it knows.
//!
//! - It is only learnt if they say yes: they are asked while the first
//!   download goes on, or once they say that something wasn't from them.
//! - They read three sentences, or skip them: it is then learnt from what they
//!   say to it. Until it is known, everyone is listened to, as without it.
//! - What is known of it is written away from the conversation, which never
//!   waits for the disk, nor for the system to give the secret.

use super::{own::Back, *};
use crate::{
    settings::{Offered, Others},
    name::Name,
    people::{May, People, Person},
    under_way::Then,
    voice::{All, How, Keeps, Kept, Voice},
};
use speech::{
    Language,
    learning::{self, Read},
    prints::Print,
};

/// How much of the voice there is in what was read for it to be known, when
/// some of the sentences were skipped.
const ENOUGH: f32 = 8.0;
/// For how long what was left alone can still be said to be from the user.
const REMEMBERED: Duration = Duration::from_secs(30);
/// How many times they are told that something was, and for how long.
const TOLD: u8 = 3;
const TOLD_FOR: Duration = Duration::from_secs(4);
/// How alike what was left alone and the user's voice are at least to learn
/// from it, when only a voice says that it was them.
const PERHAPS: f32 = 0.15;

/// What they read, in English and in French: about five seconds each, with
/// most of the sounds of the language in the three of them.
const SENTENCES: [(&str, &str); 3] = [
    (
        "On Sunday we walked along the river, and the children counted eleven boats.",
        "Dimanche, nous avons longé la rivière, et les enfants ont compté onze bateaux.",
    ),
    (
        "The train was late, so I bought two coffees and a paper.",
        "Le train avait du retard, alors j'ai pris deux cafés et un journal.",
    ),
    (
        "My aunt grows tomatoes on her roof, and gives most of them away every summer.",
        "Ma tante cultive des tomates sur son toit, et en donne presque toutes chaque été.",
    ),
];

/// What it knows of the user's voice, for the window.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Knows {
    /// How it was learnt, once it is known.
    pub how: Option<How>,
    /// It is being learnt from what they say.
    pub learns: bool,
    /// What they are to read aloud, while they do.
    pub reads: Option<Reads>,
    /// How much is there of what it takes, while that is downloaded alone.
    pub comes: Option<f32>,
    /// The others it knows, and those who talk to it today.
    pub people: Vec<Other>,
}

/// Someone else it knows, for the window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Other {
    pub id: u64,
    pub name: Option<String>,
    pub may: May,
    pub since: SystemTime,
    pub heard: SystemTime,
}

impl From<&Person> for Other {
    fn from(person: &Person) -> Self {
        let Person { id, name, may, since, heard, .. } = person;
        Self { id: *id, name: name.clone(), may: *may, since: *since, heard: *heard }
    }
}

/// A sentence to read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reads {
    pub text: String,
    /// Which one it is, from 1, and how many there are.
    pub at: usize,
    pub of: usize,
    /// Someone else was heard in it.
    pub again: bool,
}

/// What happened to it, away from the conversation.
pub(super) enum Happened {
    /// What was kept was read.
    Kept(Box<All>),
    /// The user read, the time numbered.
    Read(u64, Read),
    Comes(f32),
    Came(Result<(), String>),
}

/// What is done with what is kept.
enum Keeping {
    Reads,
    Writes(Box<All>),
    /// Some of it is forgotten: a copy of the file, wherever it may be, says
    /// nothing any more.
    Forgets(Box<All>),
}

/// The sentences being read.
struct Reading {
    texts: Vec<&'static str>,
    at: usize,
    again: bool,
    skipped: bool,
    print: Option<Print>,
}

/// What was left alone.
struct Refused {
    text: String,
    print: Option<Print>,
    at: Instant,
}

/// Starts to listen to who reads.
type Starts = fn(Models, Box<dyn Fn(Read) + Send>) -> std::io::Result<Sender<Clean>>;

pub(super) struct Voices {
    pub starts: Starts,
    keeping: Option<Sender<Keeping>>,
    voice: Option<Voice>,
    people: People,
    /// Who of them says what is being said, or was last. The user when nobody.
    pub by: Option<u64>,
    reading: Option<Reading>,
    /// Which time they read.
    number: u64,
    /// The user is offered to have it learnt, and is at the first start.
    offered: bool,
    at_first: bool,
    refused: Option<Refused>,
    /// How much of what it takes is there, while it is downloaded alone.
    comes: Option<f32>,
    languages: Vec<Language>,
}

/// Does what is asked of `kept`, one thing after the other, on a thread of its
/// own: the system may take its time to give the secret.
fn keeps(kept: Kept, told: Sender<Input>) -> Option<Sender<Keeping>> {
    if !kept.keeps() {
        return None;
    }
    let (sender, receiver) = channel();
    let started = std::thread::Builder::new().name("voice".into()).spawn(move || {
        for keeping in receiver {
            let done = match keeping {
                Keeping::Reads => {
                    if let Some(all) = kept.read() {
                        let _ = told.send(Input::Voices(Happened::Kept(Box::new(all))));
                    }
                    Ok(())
                }
                Keeping::Writes(all) => kept.write(&all),
                Keeping::Forgets(left) => kept.forget().and_then(|()| kept.write(&left)),
            };
            if let Err(error) = done {
                log::warn!("voice: {error}");
            }
        }
    });
    started.map_err(|error| log::warn!("voice: {error}")).ok().map(|_| sender)
}

impl Voices {
    pub fn new(places: &Places, told: &Sender<Input>) -> Self {
        let by: Option<Arc<dyn Keeps>> = places.voice.clone();
        let kept = Kept::new(&places.home, by);
        let there = kept.is_there();
        let keeping = keeps(kept, told.clone());
        if there && let Some(keeping) = &keeping {
            let _ = keeping.send(Keeping::Reads);
        }
        Self {
            starts: |models, read| learning::start(models, read),
            keeping,
            voice: None,
            people: People::default(),
            by: None,
            reading: None,
            number: 0,
            offered: false,
            at_first: false,
            refused: None,
            comes: None,
            languages: places.languages.clone(),
        }
    }

    fn keep(&self, keeping: Keeping) {
        if let Some(keeper) = &self.keeping {
            let _ = keeper.send(keeping);
        }
    }

    /// Writes down all that is known, with nothing left of what was `forgotten`.
    fn writes(&self, forgotten: bool) {
        let all = Box::new(All { yours: self.voice.clone(), people: self.people.clone() });
        self.keep(if forgotten { Keeping::Forgets(all) } else { Keeping::Writes(all) });
    }

    pub fn people(&self) -> &People {
        &self.people
    }

    /// The user's voice, once it is known.
    pub fn yours(&self) -> Option<&Print> {
        self.voice.as_ref()?.print()
    }

    /// Whether what tells a voice from another is being downloaded.
    pub fn brings(&self) -> bool {
        self.comes.is_some()
    }

    #[cfg(test)]
    pub fn number(&self) -> u64 {
        self.number
    }

    #[cfg(test)]
    pub fn voice(&self) -> Option<&Voice> {
        self.voice.as_ref()
    }

    /// Whether it knows the user's voice from anyone's.
    pub fn tells_apart(&self) -> bool {
        self.voice.as_ref().is_some_and(|voice| voice.known)
    }

    #[cfg(test)]
    pub fn is_known(&mut self, voice: Voice) {
        self.voice = Some(voice);
    }

    /// When what was left alone is to be let go of.
    pub fn due(&self) -> Option<Instant> {
        self.refused.as_ref().map(|refused| refused.at + REMEMBERED)
    }

    pub fn knows(&self) -> Knows {
        let reads = self.reading.as_ref().and_then(|reading| {
            let text = (*reading.texts.get(reading.at)?).into();
            Some(Reads { text, at: reading.at + 1, of: reading.texts.len(), again: reading.again })
        });
        Knows {
            how: self.voice.as_ref().filter(|voice| voice.known).map(|voice| voice.how),
            learns: self.voice.as_ref().is_some_and(|voice| !voice.known),
            reads,
            comes: self.comes,
            people: self.people.iter().map(Other::from).collect(),
        }
    }
}

/// What they read, in the language they are talked to in. When the computer is
/// set to the other too, the second one is in it.
fn sentences(language: Language, languages: &[Language]) -> Vec<&'static str> {
    let both = Language::ALL.iter().all(|one| *one == language || languages.contains(one));
    let of = |(at, (english, french)): (usize, &(&'static str, &'static str))| {
        let french_one = (language == Language::French) != (both && at == 1);
        if french_one { *french } else { *english }
    };
    SENTENCES.iter().enumerate().map(of).collect()
}

impl Running {
    /// What the hearing is to know of the user's voice.
    pub(super) fn tell_voice(&self) {
        let voice = self.voices.voice.as_ref().filter(|_| self.models.has(Model::Speaker));
        let alone = self.settings.others != Others::Heard;
        let yours = voice.filter(|_| alone).and_then(|voice| {
            let others = self.voices.people.known();
            Some(Yours { print: voice.print()?.clone(), stricter: voice.stricter, others })
        });
        let learns = voice.is_some_and(|voice| voice.learns() && (alone || !voice.known));
        self.hear(Listen::Learns(learns));
        self.hear(Listen::Yours(yours));
    }

    /// What is known of the voice is another thing.
    fn voice_is(&mut self, voice: Option<Voice>) {
        self.voices.voice = voice;
        self.voices.writes(self.voices.voice.is_none());
        self.tell_voice();
    }

    /// Who else is known is `changed`, and what of it: whether anything was, and
    /// it is told and written if so.
    pub(super) fn people_are(&mut self, change: impl FnOnce(&mut People) -> bool) -> bool {
        let changed = change(&mut self.voices.people);
        if changed {
            self.voices.writes(false);
            self.tell_voice();
        }
        changed
    }

    /// Those who are known are these again: nothing is left of the others.
    pub(super) fn people_were(&mut self, people: People) {
        self.guests.expects_nobody();
        self.voices.people = people;
        self.voices.writes(true);
        self.tell_voice();
    }

    /// Nothing is left of someone else's voice.
    pub(super) fn forgets_someone(&mut self, id: u64) {
        if self.voices.people.forgets(id) {
            log::info!("voice: someone is forgotten");
            self.voices.writes(true);
            self.tell_voice();
        }
    }

    /// Offers to learn the user's voice, unless they were already.
    pub(super) fn offers_to_learn(&mut self, aloud: bool, now: Instant) {
        let voices = &self.voices;
        let known = voices.voice.is_some() || voices.reading.is_some() || voices.offered;
        // At the first start, they are once.
        let was = if aloud { Offered::Over } else { Offered::Unanswered };
        let asked = self.settings.learns == Offered::Over || self.settings.learns == was;
        if known || asked || self.ear != allowing::Ear::Open || self.talk.asks() {
            return;
        }
        log::info!("voice: they are offered to have it learnt");
        (self.voices.offered, self.voices.at_first) = (true, !aloud);
        let (question, ask) = acting::asked_to_learn(self.words());
        let acts = self.talk.asks_beside(question, ask, aloud, now);
        self.act(acts);
    }

    /// They answered that, or something else came before they did.
    fn was_offered(&mut self, answered: bool) {
        self.voices.offered = false;
        let is = if answered || self.settings.learns == Offered::Unanswered {
            Offered::Over
        } else {
            Offered::Unanswered
        };
        self.settings.learns = is;
        let is = serde_json::to_value(is).unwrap_or_default();
        self.tells_settings(serde_json::Map::from_iter([("learns".to_string(), is)]));
    }

    pub(super) fn may_learn(&mut self, yes: bool) {
        self.was_offered(true);
        if yes {
            self.reads_aloud();
        }
    }

    /// The first download is over: nothing waits for an answer any more.
    pub(super) fn has_downloaded(&mut self, done: bool) {
        if self.voices.offered && self.voices.at_first {
            self.talk.puts_off();
            // Asked again with the next try.
            self.voices.offered = done;
        }
        if self.voices.voice.is_some() || self.voices.reading.is_some() {
            self.brings_speaker();
        }
        self.tell_voice();
    }

    /// Downloads what tells a voice from another, when it isn't there.
    fn brings_speaker(&mut self) {
        let mut missing = self.models.missing(&[Model::Activity, Model::Speaker]);
        missing.retain(|model| !self.next.coming.contains(model));
        if self.voices.comes.is_none() && !missing.is_empty() {
            self.voices.comes = Some(0.0);
            self.bring(
                missing,
                |far| Input::Voices(Happened::Comes(far)),
                |came| Input::Voices(Happened::Came(came)),
            );
        }
    }

    /// The user reads a few sentences, for their voice to be known from them.
    /// What they say meanwhile isn't for the conversation.
    pub(super) fn reads_aloud(&mut self) {
        self.stops_reading();
        if self.ear != allowing::Ear::Open {
            return self.can_t_learn();
        }
        self.brings_speaker();
        self.voices.number += 1;
        let (number, told) = (self.voices.number, self.told.clone());
        let read = move |read| {
            let _ = told.send(Input::Voices(Happened::Read(number, read)));
        };
        let started = (self.voices.starts)(self.models.clone(), Box::new(read));
        let sounds = match started {
            Ok(sounds) => sounds,
            Err(error) => {
                log::warn!("voice: {error}");
                return self.can_t_learn();
            }
        };
        // Nothing more comes to end the sentence they were in.
        self.hear(Listen::Muted(true));
        self.hear(Listen::Muted(self.is_deaf()));
        *self.reads.lock().unwrap_or_else(|error| error.into_inner()) = Some(sounds);
        self.voices.reading = Some(Reading {
            texts: sentences(self.words(), &self.voices.languages),
            at: 0,
            again: false,
            skipped: false,
            print: None,
        });
    }

    /// They read no more: what is heard is for the conversation again.
    fn stops_reading(&mut self) -> Option<Reading> {
        *self.reads.lock().unwrap_or_else(|error| error.into_inner()) = None;
        self.voices.reading.take()
    }

    fn can_t_learn(&mut self) {
        self.stops_reading();
        let text = self.words().pick("I couldn't learn your voice", "Je n'ai pas pu apprendre votre voix");
        self.tells(text.into(), None);
    }

    /// Goes on to the next sentence.
    pub(super) fn skips(&mut self) {
        if let Some(reading) = &mut self.voices.reading {
            reading.skipped = true;
            self.next_sentence();
        }
    }

    /// They want to talk, or not to be heard, rather than to read.
    pub(super) fn reads_no_more(&mut self) {
        if let Some(reading) = &mut self.voices.reading {
            (reading.at, reading.skipped) = (reading.texts.len(), true);
            self.next_sentence();
        }
    }

    fn next_sentence(&mut self) {
        let Some(reading) = &mut self.voices.reading else { return };
        (reading.at, reading.again) = (reading.at + 1, false);
        if reading.at < reading.texts.len() {
            return;
        }
        let Some(reading) = self.stops_reading() else { return };
        let enough = |print: &Print| !reading.skipped || print.heard() >= ENOUGH;
        match reading.print {
            Some(print) if enough(&print) => {
                let before = self.voices.voice.take();
                self.voice_is(Some(Voice::read(print)));
                self.knows_it(self.words().pick("I know your voice", "Je connais votre voix"), before);
            }
            // It is known already, and stays as it is.
            _ if self.voices.voice.as_ref().is_some_and(|voice| voice.known) => {}
            // The rest is learnt from what they say to it.
            print => self.voice_is(Some(Voice::begun(print))),
        }
    }

    fn knows_it(&mut self, text: &str, before: Option<Voice>) {
        log::info!("voice: it is known");
        self.tells(text.into(), Some(Back::Voice(before.filter(|voice| voice.known).map(Box::new))));
    }

    /// It is known as it was before.
    pub(super) fn voice_was(&mut self, before: Option<Voice>) {
        self.voice_is(before);
    }

    /// What they said to it, for it to know their voice better.
    pub(super) fn learns_from(&mut self, print: Print) {
        if let Some(by) = self.voices.by {
            self.people_are(|people| people.says(by, &print, SystemTime::now()));
            return;
        }
        let Some(mut voice) = self.voices.voice.clone() else { return };
        let before = voice.known;
        if !voice.says(print) {
            return;
        }
        let now_known = voice.known && !before;
        self.voice_is(Some(voice));
        if now_known {
            self.knows_it(self.words().pick("I know your voice now", "Je connais votre voix, maintenant"), None);
        }
    }

    /// Someone else spoke: nothing is done of it, and the user is told so the
    /// first times.
    pub(super) fn leaves_alone(&mut self, text: String, print: Option<Print>, who: Option<u64>, now: Instant) -> Vec<Act> {
        if let Some(acts) = self.calls_it(&text, print.as_ref(), who, now) {
            return acts;
        }
        log::info!("heard: it wasn't the user, it is left alone");
        self.next.left_alone += 1;
        self.voices.refused = Some(Refused { text, print, at: now });
        self.talk.refused = true;
        // What was just told may be taken back: it stays.
        if self.settings.left_alone >= TOLD || self.next.news.is_some() || self.talk.asks() {
            return Vec::new();
        }
        self.settings.left_alone += 1;
        let told = self.settings.left_alone.into();
        self.tells_settings(serde_json::Map::from_iter([("left_alone".to_string(), told)]));
        let text = self.words().pick("That wasn't you", "Ce n'était pas vous");
        self.has_news(text.into(), Then::WasMe, None, TOLD_FOR);
        Vec::new()
    }

    /// It was the user after all: what they said is taken up, and how their
    /// voice sounded is learnt. When only a voice says so, it has to be
    /// something like theirs.
    pub(super) fn was_me(&mut self, said: bool, now: Instant) -> Vec<Act> {
        let Some(Refused { text, print, .. }) = self.refuses_no_more() else { return Vec::new() };
        // It was heard as anyone's: its name is still there.
        let text = Name::new(&self.settings.name).called(&text).unwrap_or(text);
        if let (Some(voice), Some(print)) = (&self.voices.voice, print) {
            let like = voice.print().is_some_and(|known| known.like(&print) >= PERHAPS);
            if like || !said {
                let mut voice = voice.clone();
                voice.was_them(&print);
                self.voice_is(Some(voice));
            }
        }
        self.talk.told(text, now)
    }

    fn refuses_no_more(&mut self) -> Option<Refused> {
        self.talk.refused = false;
        if self.next.news.as_ref().is_some_and(|news| news.then == Then::WasMe) {
            self.next.news = None;
        }
        self.voices.refused.take()
    }

    /// What it is doing was asked by someone else: it drops it, and is harder
    /// to take in, or offers to know the user.
    fn was_not_me(&mut self, now: Instant) {
        let acts = self.talk.stop();
        self.act(acts);
        if let Some(mut voice) = self.voices.voice.clone().filter(|voice| voice.known) {
            voice.was_another();
            self.voice_is(Some(voice));
        } else {
            self.offers_to_learn(true, now);
            if self.voices.offered {
                return;
            }
        }
        self.answers_with("Dropped, then.", "D'accord, j'oublie.");
    }

    /// Nothing is left of their voice, here nor on the disk.
    pub(super) fn forgets_voice(&mut self) {
        self.stops_reading();
        self.refuses_no_more();
        self.voice_is(None);
        // It takes the place of what would bring it back.
        self.tells(self.words().pick("Your voice is forgotten", "Votre voix est oubliée").into(), None);
    }

    /// What they said of their voice.
    pub(super) fn says_of_voice(&mut self, said: crate::itself::Voice, now: Instant) {
        use crate::itself::Voice as Said;
        match said {
            Said::WasMe => {
                let acts = self.was_me(true, now);
                self.act(acts);
            }
            Said::WasNotMe => self.was_not_me(now),
            Said::Forget => self.forgets_voice(),
            Said::Learn => self.reads_aloud(),
        }
    }

    pub(super) fn voice_happened(&mut self, happened: Happened) {
        match happened {
            Happened::Kept(all) => {
                let All { yours, mut people } = *all;
                if let Some(yours) = yours {
                    self.voices.voice.get_or_insert(yours);
                }
                let old = people.forgets_old(SystemTime::now());
                self.voices.people = people;
                if old {
                    self.voices.writes(true);
                }
                self.brings_speaker();
                self.tell_voice();
            }
            Happened::Read(number, _) if number != self.voices.number => {}
            Happened::Read(_, read) => {
                let Some(reading) = &mut self.voices.reading else { return };
                match read {
                    Read::Sentence(print) => {
                        reading.print = Some(print);
                        self.next_sentence();
                    }
                    Read::NotAlone => reading.again = true,
                    Read::Failed => self.can_t_learn(),
                }
            }
            Happened::Comes(far) => self.voices.comes = Some(far),
            Happened::Came(came) => {
                self.voices.comes = None;
                self.see_there();
                if let Err(why) = came {
                    log::warn!("voice: what it takes couldn't be downloaded: {why}");
                    if self.voices.reading.is_some() {
                        self.can_t_learn();
                    }
                }
                self.tell_voice();
            }
        }
    }

    /// After anything happened: what they were asked is over once they did
    /// something else, and what was left alone is let go of.
    pub(super) fn goes_on_with_voices(&mut self, now: Instant) {
        if self.voices.offered && !self.talk.question().is_some_and(acting::is_to_learn) {
            self.was_offered(false);
        }
        if self.voices.due().is_some_and(|due| due <= now) {
            self.refuses_no_more();
        }
        if self.voices.people.forgets_old(SystemTime::now()) {
            self.voices.writes(true);
            self.tell_voice();
        }
        self.goes_on_with_guests(now);
        self.next.knows = self.voices.knows();
    }
}
