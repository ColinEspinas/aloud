//! Who is there, for the notes of what is said around the user.
//!
//! - Those whose voice is known have their name at once, and nothing is asked.
//! - Of someone it can't place, the user is asked who is with them, once and
//!   for a few seconds. They may answer, or not.
//! - Once the notes are made, they are asked whether the names that the words
//!   gave are right. Only then is a voice known by it. With no answer, the
//!   name stays likely, and nothing is learnt.

use super::{own::Back, *};
use crate::{
    library::Before,
    name::Name,
    notes::{
        self, By, Found, Taken,
        saying::OfVoices,
        who::Said,
    },
    people::{People, called},
    under_way::Then,
};
use speech::{Language, prints::Print, scribe::Hears};

/// How long they are asked who is with them.
const ASKED: Duration = Duration::from_secs(10);
/// How long the question of who it was waits for an answer.
const WAITS: Duration = Duration::from_secs(300);
/// How long a voice that has no name can still be given one.
const REMEMBERED: Duration = Duration::from_secs(24 * 3600);
/// How long after a call something is to be said in the room for its notes to
/// go on.
const AFTER: Duration = Duration::from_secs(60);
/// For how long what the user told the application may still come as something
/// said around them.
const LATE: Duration = Duration::from_secs(20);
/// How long it is told that someone is too far.
const TOLD: Duration = Duration::from_secs(20);

/// What is known of the room.
#[derive(Default)]
pub(super) struct Room {
    known: notes::Known,
    /// What they told the application of late.
    told: VecDeque<(Instant, String)>,
    /// The last meeting whose notes were made.
    last: Option<Last>,
    /// What tells one voice from another is being downloaded.
    comes: bool,
}

/// Where it is with asking who is there, for one of the notes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Asks {
    #[default]
    NotYet,
    Until(Instant),
    Over,
}

/// A meeting that is over.
#[derive(Clone)]
struct Last {
    id: String,
    began: SystemTime,
    ended: Instant,
    language: Language,
    voices: Vec<Heard_>,
    /// The names to ask about, and since when they are asked.
    found: Vec<Found>,
    asked: Option<Instant>,
}

/// Someone who was heard in it.
#[derive(Clone)]
struct Heard_ {
    number: u32,
    by: By,
    print: Option<Print>,
}

/// What there was before someone was given a name.
pub(super) struct Names {
    people: People,
    last: Option<Last>,
    /// What was written of it, the last changed last.
    files: Vec<Before>,
    said: Option<Said>,
}

impl Room {
    /// The meeting `id` is deleted.
    pub fn lets_go(&mut self, id: &str) {
        self.last.take_if(|last| last.id == id);
    }

    /// There are names to ask about.
    pub fn asks(&self) -> bool {
        self.last.as_ref().is_some_and(|last| last.asked.is_none() && !last.found.is_empty())
    }

    /// Those who were heard in the last meeting.
    pub fn there(&self) -> Vec<By> {
        self.last.iter().flat_map(|last| &last.voices).map(|voice| voice.by.clone()).collect()
    }
}

impl Running {
    /// Whose voices it knows, for the notes.
    fn known(&self) -> notes::Known {
        notes::Known { yours: self.voices.yours().cloned(), people: self.voices.people().clone() }
    }

    /// Notes are being taken in the room: those who are heard are there.
    pub(super) fn is_in_a_room(&self) -> bool {
        self.noting.takes() && !self.next.in_call
    }

    /// Notes begin: who is there is known as far as it can be.
    pub(super) fn begins_in_the_room(&mut self) {
        let (known, call) = (self.known(), self.next.in_call);
        self.noting.room.known = known.clone();
        self.noting.room.told.clear();
        if let Some(taking) = self.noting.takes_down() {
            taking.knows(known);
            taking.is_in_a_call(call);
        }
        self.brings_apart();
    }

    /// Downloads what tells one voice from another, when it isn't there. Until
    /// it is, what is said is written down with no name.
    fn brings_apart(&mut self) {
        let mut missing = self.models.missing(&Model::APART);
        missing.retain(|model| !self.next.coming.contains(model));
        if self.voices.brings() {
            missing.retain(|model| *model != Model::Speaker);
        }
        if self.audio.is_none() || self.noting.room.comes || missing.is_empty() {
            return;
        }
        self.noting.room.comes = true;
        self.bring(
            missing,
            |_| Input::Noting(noting::Happened::Comes),
            |came| Input::Noting(noting::Happened::Came(came)),
        );
    }

    pub(super) fn apart_came(&mut self, came: Result<(), String>) {
        self.noting.room.comes = false;
        self.see_there();
        match came {
            Ok(()) => self.tell_voice(),
            Err(why) => log::warn!("notes: what tells the voices apart couldn't be downloaded: {why}"),
        }
    }

    /// What the user said to the application isn't for the notes, whichever is
    /// known first.
    pub(super) fn is_for_it(&mut self, text: &str) {
        if !self.noting.takes() || text.trim().is_empty() {
            return;
        }
        self.noting.room.told.push_back((Instant::now(), text.into()));
        let name = Name::new(&self.settings.name);
        if let Some(Err(error)) = self.noting.takes_down().map(|taking| taking.was_for_it(text, |said| is_name(&name, said))) {
            log::warn!("notes: what is said isn't kept yet: {error}");
        }
    }

    /// `text`, that was heard near the user, without what was for the
    /// application. Nothing when all of it was.
    pub(super) fn is_for_the_notes(&mut self, text: String) -> Option<String> {
        let name = Name::new(&self.settings.name);
        self.noting.room.told.retain(|(at, _)| at.elapsed() < LATE);
        if is_name(&name, &text) {
            return None;
        }
        let told = self.noting.room.told.iter();
        let left = told.rev().find_map(|(_, told)| notes::without(&text, told, &|said: &str| is_name(&name, said)));
        Some(left.unwrap_or(text)).filter(|text| !text.is_empty())
    }

    /// Something was said: who is there may be asked, once, when a voice near
    /// the user can't be placed.
    pub(super) fn looks_at_who_is_there(&mut self, now: Instant) {
        let in_a_room = self.is_in_a_room();
        let Some(noted) = self.noting.heard() else { return };
        let stranger = noted.taking.as_ref().is_some_and(notes::Taking::has_a_stranger);
        if in_a_room && noted.asks == Asks::NotYet && stranger {
            noted.asks = Asks::Until(now + ASKED);
        }
    }

    /// Whether the user is being asked who is with them.
    pub(super) fn asks_who(&self) -> bool {
        self.noting.asks() != Asks::NotYet && self.noting.asks() != Asks::Over
    }

    /// Some of them are too far to be heard: the user is told once.
    pub(super) fn hears_the_room(&mut self, hears: Hears) {
        let in_a_room = self.is_in_a_room();
        let Some(noted) = self.noting.heard() else { return };
        if hears == Hears::Badly && in_a_room && !std::mem::replace(&mut noted.told_far, true) {
            let text = self.words().pick(
                "I don't hear everyone. Move me closer?",
                "Je n'entends pas tout le monde. Vous me rapprochez ?",
            );
            self.has_news(text.into(), Then::Nothing, None, TOLD);
        }
    }

    /// The call is over. Whether its notes go on: they do for a while when it
    /// was in a room where others are, and longer if something is said there.
    pub(super) fn stays_in_the_room(&mut self) -> bool {
        let Some(noted) = self.noting.heard() else { return false };
        let Some(taking) = noted.taking.as_mut().filter(|taking| taking.is_a_room()) else { return false };
        taking.is_in_a_call(false);
        noted.call = None;
        noted.ends = Some(Instant::now() + AFTER);
        true
    }

    /// The notes of `taken` are made, or never will be: who was there is
    /// remembered for a while, and `found` is asked about.
    pub(super) fn remembers_who(&mut self, taken: &Taken, found: Vec<Found>, language: Option<Language>) {
        let now = SystemTime::now();
        let mut voices: Vec<Heard_> = taken
            .voices()
            .iter()
            .map(|one| Heard_ { number: one.number, by: one.by.clone(), print: Some(one.print.clone()) })
            .collect();
        // Of what an application that stopped left, there are only the words.
        for one in &found {
            if !voices.iter().any(|voice| voice.number == one.voice) {
                voices.push(Heard_ { number: one.voice, by: By::Maybe(one.name.clone()), print: None });
            }
        }
        self.people_are(|people| {
            voices.iter().fold(false, |new, voice| {
                let (By::Named(name), Some(print)) = (&voice.by, &voice.print) else { return new };
                let id = people.named(name).map(|one| one.id);
                id.is_some_and(|id| people.says(id, print, now)) || new
            })
        });
        self.noting.room.last = Some(Last {
            id: taken.id().into(),
            began: taken.began(),
            ended: Instant::now(),
            language: language.unwrap_or(self.words()),
            voices,
            found,
            asked: None,
        });
    }

    /// After anything happened: what is asked is asked, or no longer.
    pub(super) fn goes_on_in_the_room(&mut self, now: Instant) {
        let known = self.known();
        if self.noting.takes() && known != self.noting.room.known {
            self.noting.room.known = known.clone();
            if let Some(taking) = self.noting.takes_down() {
                taking.knows(known);
            }
        }
        if let Some(noted) = self.noting.heard() {
            if let Asks::Until(until) = noted.asks
                && until <= now
            {
                noted.asks = Asks::Over;
            }
            if noted.ends.is_some_and(|ends| ends <= now) {
                let id = noted.id;
                self.ends_notes(id);
            }
        }
        let asks = self.talk.question().is_some_and(acting::is_of_names);
        let quiet = self.talk.is_quiet() && !self.is_among_others() && self.next.news.is_none();
        let words = self.words();
        let Some(last) = &mut self.noting.room.last else { return };
        match last.asked {
            None if !last.found.is_empty() && quiet => {
                last.asked = Some(now);
                let (question, ask) = acting::asked_who(&last.found, words);
                let acts = self.talk.asks_beside(question, ask, false, now);
                self.act(acts);
            }
            Some(asked) if asks && now.saturating_duration_since(asked) >= WAITS => self.talk.puts_off(),
            _ if now.saturating_duration_since(last.ended) >= REMEMBERED => self.noting.room.last = None,
            _ => {}
        }
    }

    /// The user answered that it was them, or not.
    pub(super) fn may_name(&mut self, yes: bool) {
        let Some(last) = &mut self.noting.room.last else { return };
        let found = std::mem::take(&mut last.found);
        let names = found.into_iter().map(|one| (one.voice, one.name));
        if yes {
            self.names_voices(names.collect());
        } else {
            for (number, _) in names {
                self.was_nobody(number);
            }
        }
    }

    /// The user says who is there, or whose a voice is.
    pub(super) fn says_of_voices(&mut self, said: OfVoices, now: Instant) {
        // Of the meeting there is, or of the last one.
        let live = self.noting.takes_down().is_some_and(|taking| match &said {
            OfVoices::Is(number, _) | OfVoices::IsMe(number) => taking.called().contains(&By::Voice(*number)),
            OfVoices::Are(names) => names.iter().all(|name| taking.number_of(name).is_some()),
            OfVoices::IsNot(name) => taking.number_of(name).is_some(),
            OfVoices::With(_) => true,
            OfVoices::Instead(_) => false,
        });
        let asked = self.noting.room.last.as_ref().map_or(0, |last| last.found.len());
        match said {
            OfVoices::With(with) => {
                let Some(noted) = self.noting.heard() else { return };
                noted.asks = Asks::Over;
                if let Some(taking) = &mut noted.taking {
                    taking.with(with);
                }
            }
            OfVoices::Is(number, name) => self.names_all(live, vec![(number, name)]),
            OfVoices::IsMe(number) => self.is_them(live, number),
            OfVoices::Are(names) => {
                let number = |name: &String| {
                    if live {
                        return self.noting.takes_down_now()?.number_of(name);
                    }
                    let voices = &self.noting.room.last.as_ref()?.voices;
                    voices.iter().find(|voice| voice.by.is_called(name)).map(|voice| voice.number)
                };
                let numbered = names.iter().filter_map(|name| Some((number(name)?, name.clone()))).collect();
                self.names_all(live, numbered);
            }
            OfVoices::IsNot(name) => self.is_not(live, &name),
            OfVoices::Instead(name) => {
                let one = self.noting.room.last.as_ref().and_then(|last| last.found.first());
                let number = one.map(|one| one.voice);
                self.names_voices(number.into_iter().map(|number| (number, name.clone())).collect());
            }
        }
        self.asks_the_rest(asked, now);
    }

    /// Some of the names they were `asked` about were just said otherwise: only
    /// the rest is asked.
    fn asks_the_rest(&mut self, asked: usize, now: Instant) {
        if let Some(last) = self.noting.room.last.as_mut().filter(|last| last.found.len() < asked)
            && self.talk.question().is_some_and(acting::is_of_names)
        {
            last.asked = None;
            self.talk.puts_off();
            self.goes_on_in_the_room(now);
        }
    }

    /// In the meeting `id`, however old, whoever is called `from` is called `to`,
    /// or is someone else. The names are words: only the voice is forgotten
    /// after a while, and it is known by its name when it isn't yet.
    pub(super) fn says_who_it_was(&mut self, id: &str, from: &By, to: Option<By>, now: Instant) {
        let to = match to {
            Some(By::Named(name)) => called(&name).map(By::Named),
            Some(to) => Some(to),
            None => self.a_number_in(id, from),
        };
        // They would be written with the names there were.
        let Some(to) = to.filter(|to| to != from && !self.noting.is_at(id)) else { return };
        let mut before = self.names_now();
        let words = self.words();
        let last = self.noting.room.last.as_mut().filter(|last| last.id == id);
        match self.noting.library.calls(id, from, &to, last.as_ref().map_or(words, |last| last.language)) {
            Ok(was) => before.files.push(was),
            Err(error) => {
                log::warn!("notes: a name couldn't be written in them: {error}");
                return;
            }
        }
        self.next.renamed += 1;
        let (mut prints, mut asked, mut began) = (Vec::new(), 0, None);
        if let Some(last) = last {
            (asked, began) = (last.found.len(), Some(last.began));
            for voice in last.voices.iter_mut().filter(|voice| voice.by == *from) {
                voice.by = to.clone();
                last.found.retain(|one| one.voice != voice.number);
                prints.extend(voice.print.clone());
            }
        }
        // It was learnt there under the wrong name.
        if let (By::Named(was), Some(began)) = (from, began)
            && let Some(id) = self.voices.people().named(was).filter(|one| one.since >= began).map(|one| one.id)
        {
            self.forgets_someone(id);
        }
        match &to {
            By::Named(name) if !prints.is_empty() => {
                let named: Vec<_> = prints.into_iter().map(|print| (name.clone(), print)).collect();
                self.knows_them(&named, before);
            }
            to => self.tells(was(from, to, words), Some(Back::Names(Box::new(before)))),
        }
        self.asks_the_rest(asked, now);
    }

    /// The number of whoever is called `from` in the meeting `id`: the one they
    /// had, or one that nobody has.
    fn a_number_in(&self, id: &str, from: &By) -> Option<By> {
        let last = self.noting.room.last.as_ref().filter(|last| last.id == id);
        if let Some(voice) = last.and_then(|last| last.voices.iter().find(|voice| voice.by == *from)) {
            return Some(By::Voice(voice.number));
        }
        let said = self.noting.library.read(id)?.said;
        (1..).map(By::Voice).find(|by| !said.iter().any(|said| said.who == by.who()))
    }

    fn names_all(&mut self, live: bool, names: Vec<(u32, String)>) {
        if !live {
            self.names_voices(names);
            return;
        }
        let mut before = self.names_now();
        let Some(taking) = self.noting.takes_down() else { return };
        before.said = Some(taking.names());
        let named = names.into_iter().filter_map(|(number, name)| {
            let print = taking.is(number, By::Named(name.clone()))?;
            Some((name, print))
        });
        let named: Vec<(String, Print)> = named.collect();
        self.knows_them(&named, before);
    }

    /// Those of the last meeting who have these numbers are called that, in
    /// what is kept of it and wherever they are heard from now on.
    fn names_voices(&mut self, names: Vec<(u32, String)>) {
        let mut before = self.names_now();
        let Some(last) = &mut self.noting.room.last else { return };
        last.found.retain(|one| !names.iter().any(|(number, _)| *number == one.voice));
        let mut named = Vec::new();
        for (number, name) in names {
            let Some(voice) = last.voices.iter_mut().find(|voice| voice.number == number) else { continue };
            let is = By::Named(name.clone());
            match self.noting.library.calls(&last.id, &voice.by, &is, last.language) {
                Ok(was) => before.files.push(was),
                Err(error) => log::warn!("notes: a name couldn't be written in them: {error}"),
            }
            voice.by = is;
            named.extend(voice.print.clone().map(|print| (name, print)));
        }
        self.next.renamed += 1;
        self.knows_them(&named, before);
    }

    fn names_now(&self) -> Names {
        Names {
            people: self.voices.people().clone(),
            last: self.noting.room.last.clone(),
            files: Vec::new(),
            said: None,
        }
    }

    /// The voices of all of these are known by their name, until it is undone.
    fn knows_them(&mut self, named: &[(String, Print)], before: Names) {
        if named.is_empty() {
            return;
        }
        let now = SystemTime::now();
        self.people_are(|people| {
            for (name, print) in named {
                people.is_voice_of(print, name, now);
            }
            true
        });
        log::info!("voice: {} are known by their name", named.len());
        let names: Vec<&str> = named.iter().map(|(name, _)| name.as_str()).collect();
        self.tells(knows(&names, self.words()), Some(Back::Names(Box::new(before))));
    }

    /// The voice with this number is the user's own.
    fn is_them(&mut self, live: bool, number: u32) {
        let mut before = self.names_now();
        if live {
            let Some(taking) = self.noting.takes_down() else { return };
            before.said = Some(taking.names());
            taking.is(number, By::You);
        } else {
            let Some(last) = &mut self.noting.room.last else { return };
            let Some(voice) = last.voices.iter_mut().find(|voice| voice.number == number) else { return };
            match self.noting.library.calls(&last.id, &voice.by, &By::You, last.language) {
                Ok(was) => before.files.push(was),
                Err(error) => log::warn!("notes: a name couldn't be written in them: {error}"),
            }
            voice.by = By::You;
            last.found.retain(|one| one.voice != number);
            self.next.renamed += 1;
        }
        let text = self.words().pick(format!("Voice {number} is you"), format!("Voix {number}, c'est vous"));
        self.tells(text, Some(Back::Names(Box::new(before))));
    }

    /// Nobody there is called `name`. What was learnt of them there is
    /// forgotten.
    fn is_not(&mut self, live: bool, name: &str) {
        let mut began = None;
        if live {
            began = self.noting.heard().map(|noted| noted.since);
            if let Some(taking) = self.noting.takes_down() {
                taking.is_not(name);
            }
        } else if let Some(last) = &mut self.noting.room.last {
            began = Some(last.began);
            last.found.retain(|one| !By::Named(one.name.clone()).is_called(name));
            let number = last.voices.iter().find(|voice| voice.by.is_called(name)).map(|voice| voice.number);
            if let Some(number) = number {
                self.was_nobody(number);
            }
        }
        let learnt = |since| began.is_some_and(|began| since >= began);
        let person = self.voices.people().named(name).filter(|one| learnt(one.since)).map(|one| one.id);
        if let Some(id) = person {
            self.forgets_someone(id);
        }
    }

    /// Whoever has this number in the last meeting has no name any more.
    fn was_nobody(&mut self, number: u32) {
        let Some(last) = &mut self.noting.room.last else { return };
        let Some(voice) = last.voices.iter_mut().find(|voice| voice.number == number) else { return };
        let is = By::Voice(number);
        if let Err(error) = self.noting.library.calls(&last.id, &voice.by, &is, last.language) {
            log::warn!("notes: a name couldn't be taken out of them: {error}");
        }
        voice.by = is;
        self.next.renamed += 1;
    }

    /// The names are as they were before the user gave some.
    pub(super) fn names_were(&mut self, before: Names) {
        for file in before.files.iter().rev() {
            if let Err(error) = self.noting.library.puts_back(file) {
                log::warn!("notes: a name couldn't be taken out of them: {error}");
            }
        }
        if let (Some(said), Some(taking)) = (before.said, self.noting.takes_down()) {
            taking.names_were(said);
        }
        self.noting.room.last = before.last;
        self.next.renamed += 1;
        self.people_were(before.people);
    }
}

/// Whether `said` is only the name it is called by.
fn is_name(name: &Name, said: &str) -> bool {
    name.called(said).is_some_and(|rest| rest.is_empty())
}

/// That whoever was called `from` in some notes is `to`.
fn was(from: &By, to: &By, language: Language) -> String {
    let (who, is) = (from.shown(language), to.shown(language));
    match (from, to) {
        (By::Voice(_), By::You) => language.pick(format!("{who} is you"), format!("{who}, c'est vous")),
        (By::Voice(_), _) => language.pick(format!("{who} is {is}"), format!("{who}, c'est {is}")),
        (_, By::You) => language.pick("It was you", "C'était vous").into(),
        (By::Named(who) | By::Maybe(who), By::Voice(_)) => {
            language.pick(format!("It wasn't {who}"), format!("Ce n'était pas {who}"))
        }
        _ => language.pick(format!("It was {is}"), format!("C'était {is}")),
    }
}

/// That the voices of these people are known.
fn knows(names: &[&str], language: Language) -> String {
    let theirs: Vec<String> = names
        .iter()
        .map(|name| match language {
            Language::English => format!("{name}'s"),
            Language::French if name.starts_with(is_vowel) => format!("d'{name}"),
            Language::French => format!("de {name}"),
        })
        .collect();
    let theirs = acting::both(&theirs.iter().map(String::as_str).collect::<Vec<_>>(), language);
    match (language, names.len()) {
        (Language::English, 1) => format!("I know {theirs} voice"),
        (Language::English, _) => format!("I know {theirs} voices"),
        (Language::French, 1) => format!("Je connais la voix {theirs}"),
        (Language::French, _) => format!("Je connais les voix {theirs}"),
    }
}

fn is_vowel(letter: char) -> bool {
    "aeiouyhàâéèêëîïôûüœ".contains(letter.to_lowercase().next().unwrap_or(letter))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_it_was_is_told_in_both_languages() {
        let named = |name: &str| By::Named(name.into());
        for (from, to, english, french) in [
            (By::Voice(1), named("Nora"), "Voice 1 is Nora", "Voix 1, c'est Nora"),
            (By::Voice(2), By::You, "Voice 2 is you", "Voix 2, c'est vous"),
            (By::Maybe("Lina".into()), named("Lina"), "It was Lina", "C'était Lina"),
            (named("Tom"), By::You, "It was you", "C'était vous"),
            (named("Tom"), By::Voice(3), "It wasn't Tom", "Ce n'était pas Tom"),
            (By::Others, named("Nora"), "It was Nora", "C'était Nora"),
        ] {
            assert_eq!((was(&from, &to, Language::English), was(&from, &to, Language::French)), (english.into(), french.into()));
        }
    }

    #[test]
    fn whose_voices_are_known_is_told_in_both_languages() {
        assert_eq!(knows(&["Nora"], Language::English), "I know Nora's voice");
        assert_eq!(knows(&["Lina", "Tom", "Marc"], Language::English), "I know Lina's, Tom's and Marc's voices");
        assert_eq!(knows(&["Éloïse"], Language::French), "Je connais la voix d'Éloïse");
        assert_eq!(knows(&["Lina", "Tom"], Language::French), "Je connais les voix de Lina et de Tom");
    }
}
