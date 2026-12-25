//! Who else it knows by their voice, and what each of them may ask of it.
//!
//! - Someone is only known once the user said yes to it: to let them talk to
//!   it, or to have their name in the notes.
//! - Who has no name is forgotten within the day, and is never written down.
//!   Who has one is, a year after they were last heard.
//! - What is known of a voice is what is known of the user's: a few hundred
//!   numbers, and never the sound.

use crate::{approval::plain, name::sound_alike};
use speech::{
    prints::{NUMBERS, Print},
    whose::{Known, SURE},
};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// What someone may do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum May {
    /// Their voice gives their name in the notes, and nothing more.
    #[default]
    BeNamed,
    /// What they say is for it. What is the user's waits for the user's yes.
    Ask,
    /// The same, as if the user said it.
    AskAsUser,
}

impl May {
    pub const ALL: [Self; 3] = [Self::BeNamed, Self::Ask, Self::AskAsUser];

    pub fn is_heard(self) -> bool {
        self != Self::BeNamed
    }
}

/// Someone else.
#[derive(Clone, Debug, PartialEq)]
pub struct Person {
    pub id: u64,
    pub name: Option<String>,
    pub may: May,
    /// When they were first known, and last heard.
    pub since: SystemTime,
    pub heard: SystemTime,
    print: Print,
}

const DAY: Duration = Duration::from_secs(24 * 3600);
const YEAR: Duration = Duration::from_secs(365 * 24 * 3600);
/// From how much of a voice nothing more is learnt of it.
const WHOLE: f32 = 60.0;
/// The least that is learnt from at once.
const LEAST: f32 = 1.5;
/// How alike two voices are at least that the user says are one person's.
const PERHAPS: f32 = 0.3;
/// The longest a name is.
const LONGEST: usize = 40;

impl Person {
    pub fn print(&self) -> &Print {
        &self.print
    }

    /// Whether there is more to learn of their voice.
    fn learns(&self) -> bool {
        self.print.heard() < WHOLE
    }

    fn to_bytes(&self) -> Option<Vec<u8>> {
        let name = self.name.as_ref()?;
        let may = May::ALL.iter().position(|may| *may == self.may)? as u8;
        let mut bytes = self.id.to_le_bytes().to_vec();
        bytes.push(may);
        for at in [self.since, self.heard] {
            bytes.extend(at.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs().to_le_bytes());
        }
        bytes.extend(self.print.to_bytes());
        bytes.extend(name.as_bytes());
        Some(bytes)
    }

    fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let (id, bytes) = bytes.split_first_chunk::<8>()?;
        let (may, bytes) = bytes.split_first()?;
        let (since, bytes) = bytes.split_first_chunk::<8>()?;
        let (heard, bytes) = bytes.split_first_chunk::<8>()?;
        let (print, name) = bytes.split_at_checked(4 * (NUMBERS + 1))?;
        let at = |seconds: &[u8; 8]| UNIX_EPOCH.checked_add(Duration::from_secs(u64::from_le_bytes(*seconds)));
        Some(Self {
            id: u64::from_le_bytes(*id),
            name: Some(called(std::str::from_utf8(name).ok()?)?),
            may: *May::ALL.get(usize::from(*may))?,
            since: at(since)?,
            heard: at(heard)?,
            print: Print::from_bytes(print)?,
        })
    }
}

/// `name` as it is written, if it is one. What the user and the application
/// are called in what is written down is nobody else's.
pub fn called(name: &str) -> Option<String> {
    const TAKEN: [&str; 4] = ["You", "Vous", "User", "Aloud"];
    let word = |word: &str| -> Option<String> {
        let mut letters = word.trim_matches(|letter: char| !letter.is_alphanumeric()).chars();
        Some(letters.next()?.to_uppercase().chain(letters).collect())
    };
    let name: Vec<String> = name.split_whitespace().filter_map(word).collect();
    let name: String = name.join(" ").chars().take(LONGEST).collect();
    (!name.is_empty() && !TAKEN.contains(&name.as_str())).then_some(name)
}

/// All of them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct People {
    all: Vec<Person>,
    /// The last number given to one.
    last: u64,
}

impl People {
    pub fn is_empty(&self) -> bool {
        self.all.is_empty()
    }

    /// The first known first.
    pub fn iter(&self) -> impl Iterator<Item = &Person> {
        self.all.iter()
    }

    pub fn get(&self, id: u64) -> Option<&Person> {
        self.all.iter().find(|one| one.id == id)
    }

    /// The one of that name, however it is written.
    pub fn named(&self, name: &str) -> Option<&Person> {
        let name = plain(name);
        self.all.iter().find(|one| one.name.as_deref().is_some_and(|theirs| plain(theirs) == name))
    }

    /// The same, or else the only one whose name may have been heard for it.
    pub fn heard_as(&self, name: &str) -> Option<&Person> {
        self.named(name).or_else(|| {
            let mut alike = self.all.iter().filter(|one| one.name.as_deref().is_some_and(|is| sound_alike(is, name)));
            alike.next().filter(|_| alike.next().is_none())
        })
    }

    /// Who `print` is the voice of, without a doubt.
    pub fn of(&self, print: &Print) -> Option<&Person> {
        let like = |one: &Person| one.print.like(print);
        let closest = self.all.iter().max_by(|one, other| like(one).total_cmp(&like(other)))?;
        (like(closest) >= SURE).then_some(closest)
    }

    /// Someone else is known from now on, and by which number.
    pub fn adds(&mut self, name: Option<&str>, may: May, print: Print, now: SystemTime) -> u64 {
        let name = name.and_then(called);
        // Another voice of the same name takes the place of the one before.
        if let Some(before) = name.as_deref().and_then(|name| self.named(name)).map(|one| one.id) {
            self.forgets(before);
        }
        self.last += 1;
        self.all.push(Person { id: self.last, name, may, since: now, heard: now, print });
        self.last
    }

    /// `print` is the voice of `name`, the user says. What they may do stays, if
    /// it sounds like what there was of them.
    pub fn is_voice_of(&mut self, print: &Print, name: &str, now: SystemTime) {
        // Someone who had no name yet.
        if let Some(id) = self.of(print).filter(|one| one.name.is_none()).map(|one| one.id)
            && self.names(id, name)
        {
            return;
        }
        let id = self.named(name).filter(|one| one.print.like(print) >= PERHAPS).map(|one| one.id);
        let Some(one) = self.all.iter_mut().find(|one| Some(one.id) == id) else {
            self.adds(Some(name), May::BeNamed, print.clone(), now);
            return;
        };
        one.heard = now;
        if let Some(both) = Print::of_all([&one.print, print]) {
            one.print = both;
        }
    }

    /// They are called that. Whether anything changed: a name is one person's.
    pub fn names(&mut self, id: u64, name: &str) -> bool {
        let Some(name) = called(name) else { return false };
        if self.named(&name).is_some_and(|one| one.id != id) {
            return false;
        }
        let Some(one) = self.all.iter_mut().find(|one| one.id == id) else { return false };
        one.name.replace(name.clone()) != Some(name)
    }

    /// The same, as someone said it: who was known by that name before isn't any
    /// more.
    pub fn is_called(&mut self, id: u64, name: &str) -> bool {
        if let Some(before) = self.named(name).map(|one| one.id).filter(|before| *before != id) {
            self.forgets(before);
        }
        self.names(id, name)
    }

    pub fn may(&mut self, id: u64, may: May) -> bool {
        let one = self.all.iter_mut().find(|one| one.id == id);
        one.is_some_and(|one| std::mem::replace(&mut one.may, may) != may)
    }

    /// They said something: it is known when, and their voice a little better.
    /// Whether that is worth writing down.
    pub fn says(&mut self, id: u64, print: &Print, now: SystemTime) -> bool {
        let Some(one) = self.all.iter_mut().find(|one| one.id == id) else { return false };
        let is_new = now.duration_since(one.heard).is_ok_and(|since| since > DAY);
        one.heard = now;
        // Only from what is theirs without a doubt, as for the user's.
        let learns = one.learns() && print.heard() >= LEAST && one.print.like(print) >= SURE;
        if learns && let Some(both) = Print::of_all([&one.print, print]) {
            one.print = both;
        }
        learns || is_new
    }

    /// Whether they were there to be forgotten.
    pub fn forgets(&mut self, id: u64) -> bool {
        let before = self.all.len();
        self.all.retain(|one| one.id != id);
        self.all.len() < before
    }

    /// Those who weren't heard for too long are forgotten. Whether some were.
    pub fn forgets_old(&mut self, now: SystemTime) -> bool {
        let before = self.all.len();
        self.all.retain(|one| {
            let kept = if one.name.is_some() { YEAR } else { DAY };
            now.duration_since(one.heard).is_ok_and(|since| since < kept) || one.heard > now
        });
        self.all.len() < before
    }

    /// What the hearing is to know of them.
    pub fn known(&self) -> Vec<Known> {
        let known = |one: &Person| Known {
            id: one.id,
            print: one.print.clone(),
            heard: one.may.is_heard(),
            learns: true,
        };
        self.all.iter().map(known).collect()
    }

    /// Those who have a name, each after how long it is.
    pub fn to_bytes(&self) -> Vec<u8> {
        let all = self.all.iter().filter_map(Person::to_bytes);
        all.flat_map(|one| [&(one.len() as u32).to_le_bytes()[..], &one].concat()).collect()
    }

    /// Those that can be read: another version may write one otherwise.
    pub fn from_bytes(mut bytes: &[u8]) -> Self {
        let mut people = Self::default();
        while let Some((long, rest)) = bytes.split_first_chunk::<4>()
            && let Some((one, rest)) = rest.split_at_checked(u32::from_le_bytes(*long) as usize)
        {
            people.all.extend(Person::from_bytes(one).filter(|one| people.get(one.id).is_none()));
            bytes = rest;
        }
        people.last = people.all.iter().map(|one| one.id).max().unwrap_or_default();
        people
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::voice::tests::print;

    fn day(at: u64) -> SystemTime {
        UNIX_EPOCH + DAY * 20_000 + DAY * at as u32
    }

    #[test]
    fn a_name_is_one_person_s_however_it_is_said() {
        let mut people = People::default();
        let lina = people.adds(Some(" lina."), May::Ask, print(1, 5.0), day(0));
        let guest = people.adds(None, May::Ask, print(2, 5.0), day(0));
        assert_eq!(people.get(lina).and_then(|one| one.name.as_deref()), Some("Lina"));
        assert_eq!(people.named("LINA!").map(|one| one.id), Some(lina));
        assert_eq!((people.named("Lena"), people.heard_as("Lena").map(|one| one.id)), (None, Some(lina)));
        assert_eq!(people.heard_as("Laura"), None);
        assert!(!people.names(guest, "Lina") && people.names(guest, "Tom") && !people.names(guest, "tom"));
        assert!(!people.names(guest, " .. ") && !people.names(guest, "you"));
        assert_eq!(called("jean-marc  dupont,").as_deref(), Some("Jean-marc Dupont"));
        // Learnt again, there is one of her.
        let again = people.adds(Some("Lina"), May::BeNamed, print(3, 5.0), day(1));
        assert_eq!(people.iter().map(|one| one.id).collect::<Vec<_>>(), [guest, again]);
        assert_eq!((people.of(&print(3, 1.0)).map(|one| one.id), people.of(&print(9, 1.0))), (Some(again), None));
    }

    #[test]
    fn who_has_no_name_is_gone_the_next_day_and_who_has_one_a_year_after() {
        let mut people = People::default();
        let lina = people.adds(Some("Lina"), May::Ask, print(1, 5.0), day(0));
        people.adds(None, May::Ask, print(2, 5.0), day(0));
        assert!(!people.forgets_old(day(0)));
        assert!(people.forgets_old(day(1)));
        assert_eq!(people.iter().map(|one| one.id).collect::<Vec<_>>(), [lina]);
        assert!(people.says(lina, &print(5, 1.0), day(300)), "it is written when they were heard");
        assert!(!people.says(lina, &print(5, 1.0), day(300)));
        assert!(!people.forgets_old(day(600)) && people.forgets_old(day(700)) && people.is_empty());
    }

    #[test]
    fn a_voice_is_learnt_from_what_is_theirs_and_no_further_than_enough() {
        let mut people = People::default();
        let lina = people.adds(Some("Lina"), May::Ask, print(1, 5.0), day(0));
        let heard = |people: &People| people.get(lina).expect("there").print().heard();
        assert!(!people.says(lina, &print(2, 5.0), day(0)) && !people.says(lina, &print(1, 1.0), day(0)));
        assert_eq!(heard(&people), 5.0);
        while people.says(lina, &print(1, 10.0), day(0)) {}
        assert_eq!(heard(&people), 65.0);
    }

    #[test]
    fn only_those_with_a_name_are_written_and_what_can_t_be_read_is_left() {
        let mut people = People::default();
        people.adds(Some("Lina"), May::Ask, print(1, 5.0), day(0));
        people.adds(None, May::Ask, print(2, 5.0), day(0));
        people.adds(Some("Éloïse"), May::BeNamed, print(3, 5.0), day(3));
        let bytes = people.to_bytes();
        let read = People::from_bytes(&bytes);
        let named: Vec<Person> = people.iter().filter(|one| one.name.is_some()).cloned().collect();
        assert_eq!(read.iter().cloned().collect::<Vec<_>>(), named);
        assert_eq!(People::from_bytes(&bytes[..bytes.len() - 1]).iter().count(), 1);
        // One written otherwise takes nobody with it.
        let mut other = [&3u32.to_le_bytes()[..], &[1, 2, 3]].concat();
        other.extend(&bytes);
        assert_eq!(People::from_bytes(&other), read);
        assert!(People::from_bytes(&[]).is_empty());
    }
}
