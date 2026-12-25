//! Who says what of what is written down.
//!
//! - The user is told by their voice when it is known. In a call, what the
//!   microphone hears is theirs, unless someone beside them is heard in it.
//! - Someone whose voice is known has their name. Anyone else has a number:
//!   no name is better than a wrong one.
//! - It is a guess while people speak, each voice being given to who it is
//!   the closest to. Once it is over, all of them are sorted again, which
//!   settles the numbers.

use super::saying::With;
use crate::{library, people::People};
use speech::{
    Language,
    apart::sorts,
    prints::Print,
    scribe::{Voice, Who},
    whose::SURE,
};
use std::collections::HashMap;

/// Who said something, as far as it is known.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum By {
    /// The user.
    You,
    /// Everyone else, when nothing tells them apart.
    Others,
    /// Someone whose name isn't known, by their number.
    Voice(u32),
    Named(String),
    /// Someone who may be called that: nobody said so yet.
    Maybe(String),
}

/// What the others are called in what is kept, as the library has names, and
/// what is before a number.
const OTHERS: &str = "Others";
const VOICE: (&str, &str) = ("Voice", "Voix");

impl By {
    /// As the user reads it.
    pub fn shown(&self, language: Language) -> String {
        match self {
            Self::You => language.pick("You", "Vous").into(),
            Self::Others => language.pick("Others", "Autres").into(),
            Self::Voice(number) => format!("{} {number}", language.pick(VOICE.0, VOICE.1)),
            Self::Named(name) => name.clone(),
            Self::Maybe(name) => format!("{name}?"),
        }
    }

    /// As it is kept, and as the agent reads it.
    pub fn kept(&self) -> String {
        match self {
            Self::Others => OTHERS.into(),
            by => by.shown(Language::English),
        }
    }

    /// Whether they are called that, or may be.
    pub fn is_called(&self, name: &str) -> bool {
        matches!(self, Self::Named(of) | Self::Maybe(of) if is_name(of, name))
    }

    pub fn who(&self) -> library::Who {
        match self {
            Self::You => library::Who::User,
            by => library::Who::Other(by.kept()),
        }
    }

    pub fn of(who: &library::Who) -> Self {
        let library::Who::Other(name) = who else { return Self::You };
        if name == OTHERS {
            return Self::Others;
        }
        if let Some(number) = name.strip_prefix(VOICE.0).and_then(|number| number.trim().parse().ok()) {
            return Self::Voice(number);
        }
        match name.strip_suffix('?') {
            Some(name) => Self::Maybe(name.into()),
            None => Self::Named(name.clone()),
        }
    }
}

/// Whose voices are known already.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Known {
    pub yours: Option<Print>,
    pub people: People,
}

/// How alike a voice and what is known of someone are for it to be theirs,
/// while it goes on.
const JOINS: f32 = 0.35;
/// How many seconds of a voice there are at least for it to say whose it is,
/// and for it to be someone new.
const LEAST: f32 = 1.0;
pub(super) const NEW: f32 = 2.0;
/// Someone beside the user in a call: how unlike them their voice is, and how
/// long they speak at least. The user's own sounds otherwise at times.
const BESIDE: f32 = 0.3;
const SPEAKS: f32 = 10.0;

/// One of those who speak.
#[derive(Clone, Debug)]
struct Someone {
    who: Who,
    print: Print,
}

/// Whose a line is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Of {
    /// Nothing tells one voice from another.
    All(Who),
    Someone(usize),
}

/// What the user said of whose voices those are.
#[derive(Clone, Debug, Default)]
pub struct Said {
    are: Vec<(Print, By)>,
    /// Who they aren't, whatever their voice says.
    not: Vec<String>,
}

/// All of those who speak.
#[derive(Debug, Default)]
pub(super) struct There {
    known: Known,
    said: Said,
    with: With,
    /// It is a call, and others are heard beside the user all the same.
    call: bool,
    room: bool,
    /// Nothing more comes: what is only likely is for the notes to say.
    over: bool,
    all: Vec<Someone>,
    /// Which of them has each voice.
    of: HashMap<u32, usize>,
    /// Who each of them is, and the number they have or would with no name.
    by: Vec<By>,
    numbers: Vec<u32>,
}

fn is_name(one: &str, other: &str) -> bool {
    crate::approval::plain(one) == crate::approval::plain(other)
}

impl There {
    pub fn knows(&mut self, known: Known) {
        self.known = known;
        self.names();
    }

    /// The user said who is there.
    pub fn with(&mut self, with: With) {
        for name in with.names {
            if !self.with.names.iter().any(|there| is_name(there, &name)) {
                self.with.names.push(name);
            }
        }
        // Those they name are all of them, unless they say how many.
        self.with.many = with.many.or(Some(self.with.names.len() + 1)).filter(|many| *many > 0);
        self.names();
    }

    pub fn told(&self) -> &With {
        &self.with
    }

    /// It is a call from now on, or none any more.
    pub fn is_in_a_call(&mut self, call: bool) {
        self.room = self.is_a_room();
        self.call = call;
        self.names();
    }

    /// Whether others than the user are heard in the microphone.
    pub fn is_a_room(&self) -> bool {
        let near = self.all.iter().zip(&self.by).filter(|(one, _)| one.who == Who::You);
        self.room && self.call || near.filter(|(_, by)| **by != By::You).count() > 0
    }

    /// Whether someone near the user is heard, and nothing says who they are.
    pub fn has_a_stranger(&self) -> bool {
        let told = !self.with.names.is_empty() || self.with.many.is_some();
        !self.call && !told && self.all.iter().zip(&self.by).any(|(one, by)| {
            one.who == Who::You && matches!(by, By::Voice(_)) && one.print.heard() >= NEW
        })
    }

    /// The voice with that number is `by`'s, the user says: what it is like.
    pub fn is(&mut self, number: u32, by: By) -> Option<Print> {
        let mut all = self.by.iter().zip(&self.numbers);
        let at = all.position(|(by, of)| *by != By::You && *of == number)?;
        let print = self.all[at].print.clone();
        if let By::Named(name) = &by {
            self.said.not.retain(|not| !is_name(not, name));
        }
        self.said.are.push((print.clone(), by));
        self.names();
        Some(print)
    }

    fn yours(&self) -> Option<&Print> {
        let said = self.said.are.iter().rev().find(|(_, by)| *by == By::You);
        self.known.yours.as_ref().or(said.map(|(print, _)| print))
    }

    /// The number of who is called that, or may be.
    pub fn number_of(&self, name: &str) -> Option<u32> {
        let at = self.by.iter().position(|by| by.is_called(name))?;
        Some(self.numbers[at])
    }

    /// Nobody there is called that: the number of who was.
    pub fn is_not(&mut self, name: &str) -> Option<u32> {
        let number = self.number_of(name)?;
        self.said.are.retain(|(_, by)| !by.is_called(name));
        self.said.not.push(name.into());
        self.with.names.retain(|there| !is_name(there, name));
        self.names();
        Some(number)
    }

    pub fn names_said(&self) -> Said {
        self.said.clone()
    }

    pub fn names_were(&mut self, said: Said) {
        self.said = said;
        self.names();
    }

    /// All of them that the user can speak of.
    pub fn called(&self) -> Vec<By> {
        self.by.clone()
    }

    pub fn by(&self, of: Of) -> By {
        match of {
            Of::Someone(at) => self.by[at].clone(),
            Of::All(Who::You) if self.is_a_room() => By::Others,
            Of::All(Who::You) => By::You,
            Of::All(Who::Others) => By::Others,
        }
    }

    /// Whose `voice` is, heard by `who`: as well as can be told now.
    pub fn hears(&mut self, who: Who, voice: Option<&Voice>) -> Of {
        let Some(Voice { id, print }) = voice else { return Of::All(who) };
        if let Some(at) = self.of.get(id) {
            return Of::Someone(*at);
        }
        let known = (print.heard() >= LEAST).then(|| self.whose(who, print)).flatten();
        let near = |at: &usize| self.all[*at].who == who;
        let same = known.as_ref().and_then(|known| (0..self.all.len()).filter(near).find(|at| self.by[*at] == *known));
        let like = |at: &usize| self.all[*at].print.like(print);
        let closest = (0..self.all.len()).filter(near).max_by(|one, other| like(one).total_cmp(&like(other)));
        let joins = same.or(closest.filter(|at| known.is_none() && (like(at) >= JOINS || print.heard() < NEW)));
        let at = joins.unwrap_or(self.all.len());
        match self.all.get_mut(at) {
            // Too little of a voice says little of whose it is.
            Some(one) if print.heard() >= LEAST => {
                one.print = Print::of_all([&one.print, print]).unwrap_or_else(|| print.clone());
            }
            Some(_) => {}
            None => self.all.push(Someone { who, print: print.clone() }),
        }
        self.of.insert(*id, at);
        self.names();
        Of::Someone(at)
    }

    /// All that was heard is sorted again, now that it is over.
    pub fn settles<'a>(&mut self, heard: impl Iterator<Item = (Who, &'a Voice)>) {
        self.over = true;
        let mut voices: Vec<(Who, &Voice)> = Vec::new();
        for (who, voice) in heard {
            if !voices.iter().rev().take(16).any(|(_, other)| other.id == voice.id) {
                voices.push((who, voice));
            }
        }
        (self.all, self.of) = (Vec::new(), HashMap::new());
        for who in [Who::You, Who::Others] {
            let theirs: Vec<&Voice> = voices.iter().filter(|(of, _)| *of == who).map(|(_, voice)| *voice).collect();
            let prints: Vec<&Print> = theirs.iter().map(|voice| &voice.print).collect();
            // How many they are was said of those in the room.
            let people = self.with.many.filter(|_| who == Who::You && !self.call);
            let sorted = sorts(&prints, people);
            let before = self.all.len();
            let mut at: HashMap<usize, usize> = HashMap::new();
            for (voice, one) in theirs.iter().zip(&sorted) {
                let next = before + at.len();
                let at = *at.entry(*one).or_insert(next);
                self.of.insert(voice.id, at);
                if at == self.all.len() {
                    let own = prints.iter().zip(&sorted).filter(|(_, of)| *of == one).map(|(print, _)| *print);
                    let print = Print::of_all(own).unwrap_or_else(|| voice.print.clone());
                    self.all.push(Someone { who, print });
                }
            }
        }
        // Their numbers are in the order they are first heard in.
        let mut order: Vec<usize> = Vec::new();
        for (_, voice) in &voices {
            let at = self.of[&voice.id];
            if !order.contains(&at) {
                order.push(at);
            }
        }
        self.all = order.iter().map(|at| self.all[*at].clone()).collect();
        for at in self.of.values_mut() {
            *at = order.iter().position(|of| of == at).unwrap_or_default();
        }
        self.names();
    }

    /// Whose voice it is, when that is known.
    fn whose(&self, who: Who, print: &Print) -> Option<By> {
        // What the user said goes before all else, the last first.
        let said = self.said.are.iter().rev().find(|(theirs, _)| theirs.like(print) >= SURE);
        if let Some((_, by)) = said {
            return Some(by.clone());
        }
        let is_yours = who == Who::You && self.yours().is_some_and(|yours| yours.like(print) >= SURE);
        if is_yours {
            return Some(By::You);
        }
        let name = self.known.people.of(print)?.name.clone()?;
        (!self.said.not.iter().any(|not| is_name(not, &name))).then_some(By::Named(name))
    }

    /// Says who each of them is.
    fn names(&mut self) {
        let mut by: Vec<Option<By>> = self.all.iter().map(|one| self.whose(one.who, &one.print)).collect();
        // What the computer plays comes back in the microphone at times.
        let again = |at: usize| {
            let one = &self.all[at];
            let near = by[at].is_none() && one.who == Who::You;
            let mut others = self.all.iter();
            near.then(|| others.position(|other| other.who == Who::Others && other.print.like(&one.print) >= SURE))?
        };
        let again: Vec<Option<usize>> = (0..self.all.len()).map(again).collect();
        let near = self.all.iter().filter(|one| one.who == Who::You).count();
        for (at, one) in self.all.iter().enumerate() {
            let yours = one.who == Who::You
                && match self.yours() {
                    _ if self.call && self.room => false,
                    Some(yours) if self.call => yours.like(&one.print) >= BESIDE || one.print.heard() < SPEAKS,
                    Some(_) => false,
                    // Alone, it is theirs.
                    None => self.call || near == 1,
                };
            if yours && by[at].is_none() && again[at].is_none() {
                by[at] = Some(By::You);
            }
        }
        // The user has no number, and what is one person's has one.
        (self.numbers, self.by) = (Vec::new(), Vec::new());
        let mut last = 0;
        for (at, by) in by.iter().enumerate() {
            let same = self.by.iter().position(|other| by.as_ref() == Some(other));
            if by != &Some(By::You) && again[at].is_none() && same.is_none() {
                last += 1;
            }
            self.numbers.push(same.map_or(last, |same| self.numbers[same]));
            self.by.push(by.clone().unwrap_or(By::Voice(last)));
        }
        for (at, again) in again.into_iter().enumerate() {
            if let Some(again) = again {
                (self.by[at], self.numbers[at]) = (self.by[again].clone(), self.numbers[again]);
            }
        }
        self.guesses();
    }

    /// The only one there who has no name is who the user said is there and
    /// wasn't recognised.
    fn guesses(&mut self) {
        if self.yours().is_none() || self.over {
            return;
        }
        let missing: Vec<&String> = self.with.names.iter().filter(|name| {
            !self.by.iter().any(|by| matches!(by, By::Named(of) if is_name(of, name)))
        }).collect();
        let unknown: Vec<usize> = (0..self.all.len())
            .filter(|at| matches!(self.by[*at], By::Voice(_)) && self.all[*at].print.heard() >= NEW)
            .collect();
        if let ([name], [at]) = (&missing[..], &unknown[..]) {
            self.by[*at] = By::Maybe((*name).clone());
        }
    }

    /// What is known of each of the others once it is over, the user left out.
    pub fn spoke(&self) -> Vec<Spoke> {
        let mut all: Vec<Spoke> = Vec::new();
        for (at, one) in self.all.iter().enumerate() {
            if self.by[at] == By::You {
                continue;
            }
            // Two groups of one person's voices are that person.
            if let Some(same) = all.iter_mut().find(|other| other.by == self.by[at]) {
                if let Some(both) = Print::of_all([&same.print, &one.print]) {
                    same.print = both;
                }
                continue;
            }
            all.push(Spoke { number: self.numbers[at], by: self.by[at].clone(), print: one.print.clone() });
        }
        all
    }
}

/// One of those who were there.
#[derive(Clone, Debug)]
pub struct Spoke {
    /// The number they have, or would with no name.
    pub number: u32,
    pub by: By,
    pub print: Print,
}

/// A name that is likely someone's, and the words that show it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    /// Their number.
    pub voice: u32,
    pub name: String,
    /// They were called by it, and what they answered.
    pub asked: String,
    pub said: String,
}

/// `text` with whoever is called `from` in it called `to`.
pub(crate) fn renamed(text: &str, from: &str, to: &str) -> String {
    let ends = |letter: Option<char>| !letter.is_some_and(char::is_alphanumeric);
    let (mut renamed, mut done) = (String::with_capacity(text.len()), 0);
    for (at, _) in text.match_indices(from).filter(|_| !from.is_empty()) {
        let after = at + from.len();
        if ends(text[..at].chars().next_back()) && ends(text[after..].chars().next()) {
            renamed.push_str(&text[done..at]);
            renamed.push_str(to);
            done = after;
        }
    }
    renamed.push_str(&text[done..]);
    renamed
}
