//! Finds one again, by what was said in it: as the user types in the window,
//! or by what they say of it, "yesterday's", "the one about the invoices".

use super::{ABOUT, Entry, Library, Of, at_once};
use jiff::{
    ToSpan as _, Zoned,
    civil::{Date, Weekday},
};
use std::{
    collections::HashMap,
    time::{Duration, Instant, SystemTime},
};

/// One that has the words that are looked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub entry: Entry,
    /// Where they were said, when its title doesn't have them.
    pub line: Option<String>,
}

/// What the user means by what they say of one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Meant {
    One(Entry),
    /// None is about that: the last ones there are.
    None(Vec<Entry>),
}

/// The words of one, as they are looked for: small letters without accents, a
/// space before each word.
struct Words {
    entry: Entry,
    /// When it was read.
    changed: Option<SystemTime>,
    title: String,
    /// A line for each thing said, then for each of the notes.
    said: String,
}

/// Looks among all there is. It keeps what it read: the first time takes a
/// moment, not on the thread of the windows.
pub struct Finder {
    library: Library,
    all: HashMap<String, Words>,
    pub(super) looked: Option<Instant>,
}

/// How long what was read is believed to be all there is.
const FRESH: Duration = Duration::from_secs(2);
/// The most of them whose line is given.
const MOST_LINES: usize = 40;
/// The most letters of one.
const LONG: usize = 120;
/// How many are told when none is meant.
const LAST: usize = 8;

impl Finder {
    pub fn new(library: Library) -> Self {
        Self {
            library,
            all: HashMap::new(),
            looked: None,
        }
    }

    /// Reads what changed.
    fn look(&mut self) {
        if self.looked.is_some_and(|looked| looked.elapsed() < FRESH) {
            return;
        }
        let library = &self.library;
        let ids = library.ids();
        let known = &self.all;
        let read = |id: &String| {
            let changed = std::fs::metadata(library.place(id).join(ABOUT)).and_then(|about| about.modified()).ok();
            if known.get(id).is_some_and(|known| changed.is_some() && known.changed == changed) {
                return None;
            }
            let whole = library.read(id)?;
            let mut said = String::new();
            for text in whole.said.iter().map(|said| said.text.as_str()).chain(whole.notes.lines()).chain(whole.jotted.lines()) {
                fold(text, &mut said);
                said.push('\n');
            }
            let mut title = String::new();
            fold(&whole.entry.title, &mut title);
            Some((id.clone(), Words { entry: whole.entry, changed, title, said }))
        };
        let fresh = at_once(&ids, read);
        self.all.retain(|id, _| ids.contains(id));
        self.all.extend(fresh);
        self.looked = Some(Instant::now());
    }

    /// Those that have all of `words`, or begin them: by their title first,
    /// and the newest first. All of them when there are none.
    pub fn find(&mut self, words: &str) -> Vec<Found> {
        self.look();
        let mut folded = String::new();
        fold(words, &mut folded);
        let words: Vec<String> = folded.split_whitespace().map(|word| format!(" {word}")).collect();
        let mut found: Vec<(bool, &Words)> = self
            .all
            .values()
            .filter_map(|one| {
                let titled = words.iter().all(|word| one.title.contains(word.as_str()));
                let has = |word: &String| one.title.contains(word.as_str()) || one.said.contains(word.as_str());
                (titled || words.iter().all(has)).then_some((titled, one))
            })
            .collect();
        found.sort_by_key(|(titled, one)| std::cmp::Reverse((*titled, one.entry.last)));
        let line = |at: usize, titled: bool, one: &Words| {
            (!titled && at < MOST_LINES).then(|| self.line(one, &words)).flatten()
        };
        found
            .into_iter()
            .enumerate()
            .map(|(at, (titled, one))| Found { entry: one.entry.clone(), line: line(at, titled, one) })
            .collect()
    }

    /// The first line of `one` that has the most of `words`.
    fn line(&self, one: &Words, words: &[String]) -> Option<String> {
        let has = |line: &str| words.iter().filter(|word| line.contains(word.as_str())).count();
        // The last of the best is the first when they are read backwards.
        let lines: Vec<&str> = one.said.lines().collect();
        let (at, line) = lines.iter().enumerate().rev().max_by_key(|(_, line)| has(line))?;
        let word = words.iter().filter_map(|word| line.find(word.as_str())).min()?;
        // As many words come before it as it was said.
        let before = line[..word].split_whitespace().count();
        let whole = self.library.read(&one.entry.id)?;
        let said = whole.said.iter().map(|said| said.text.as_str());
        let text = said.chain(whole.notes.lines()).chain(whole.jotted.lines()).nth(at)?;
        Some(around(text, before))
    }

    /// The one the user means by what they `said` of it, `now`, when it isn't
    /// `but` that: the one going on.
    pub fn meant(&mut self, said: &str, now: &Zoned, but: Option<&str>) -> Meant {
        self.look();
        let mut folded = String::new();
        fold(said, &mut folded);
        let mut words: Vec<&str> = folded.split_whitespace().collect();
        let days = days(&mut words, now.date());
        let meeting = words.iter().any(|word| MEETING.contains(word));
        words.retain(|word| !SMALL.contains(word) && !MEETING.contains(word));
        let mut all: Vec<&Words> = self.all.values().filter(|one| Some(one.entry.id.as_str()) != but).collect();
        all.sort_by_key(|one| std::cmp::Reverse(one.entry.last));
        let then = |one: &&Words| {
            days.is_some_and(|(from, to)| {
                [one.entry.began, one.entry.last].into_iter().filter_map(|at| Zoned::try_from(at).ok()).any(|at| (from..=to).contains(&at.date()))
            })
        };
        let of_then: Vec<&Words> = all.iter().copied().filter(then).collect();
        let is_meeting = |one: &&&Words| !meeting || one.entry.of == Of::Meeting;
        let one = if words.is_empty() {
            // The last one, of that day.
            let among = if days.is_some() { &of_then } else { &all };
            among.iter().find(is_meeting).or(among.first()).copied()
        } else {
            // They may be wrong about the day.
            best(&of_then, &words, meeting).or_else(|| best(&all, &words, meeting)).or(match of_then.as_slice() {
                [only] => Some(only),
                _ => None,
            })
        };
        match one {
            Some(one) => Meant::One(one.entry.clone()),
            None => Meant::None(all.iter().take(LAST).map(|one| one.entry.clone()).collect()),
        }
    }
}

/// The one of `among`, the newest first, that is the most about `words`.
fn best<'a>(among: &[&'a Words], words: &[&str], meeting: bool) -> Option<&'a Words> {
    // One of them is said as well as several: "invoice", "invoices".
    let words: Vec<String> = words
        .iter()
        .map(|word| format!(" {}", if word.len() > 4 { word.trim_end_matches(['s', 'x', 'e']) } else { word }))
        .collect();
    let has = |one: &Words, word: &str| one.title.contains(word) || one.said.contains(word);
    // A word that few of them have says more.
    let weights: Vec<f32> = words
        .iter()
        .map(|word| (1. + among.len() as f32 / (1 + among.iter().filter(|one| has(one, word)).count()) as f32).ln())
        .collect();
    let most: f32 = weights.iter().sum();
    let mut best: Option<(f32, &Words)> = None;
    for one in among {
        let mut score = 0.;
        let mut found = 0.;
        for (word, weight) in words.iter().zip(&weights) {
            let times = one.said.matches(word.as_str()).take(20).count() as f32;
            let titled = if one.title.contains(word.as_str()) { 2. } else { 0. };
            if times + titled > 0. {
                found += weight;
                score += weight * (1. + titled + (1. + times).ln() / 4.);
            }
        }
        if meeting && one.entry.of == Of::Meeting {
            score *= 1.5;
        }
        if found >= most * 0.4 && best.is_none_or(|(before, _)| score > before * 1.05) {
            best = Some((score, one));
        }
    }
    best.map(|(_, one)| one)
}

/// Adds `text` to `folded`: small letters without accents, a space before each
/// word, and nothing else.
pub fn fold(text: &str, folded: &mut String) {
    let mut inside = false;
    for letter in text.chars() {
        if !letter.is_alphanumeric() {
            // Accents written apart belong to the letter before them.
            inside &= ('\u{300}'..='\u{36f}').contains(&letter);
            continue;
        }
        if !std::mem::replace(&mut inside, true) {
            folded.push(' ');
        }
        if letter.is_ascii() {
            folded.push(letter.to_ascii_lowercase());
            continue;
        }
        for letter in letter.to_lowercase() {
            match letter {
                'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' => folded.push('a'),
                'ç' | 'ć' | 'č' => folded.push('c'),
                'ď' | 'đ' => folded.push('d'),
                'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ė' | 'ę' | 'ě' => folded.push('e'),
                'ğ' | 'ģ' => folded.push('g'),
                'ì' | 'í' | 'î' | 'ï' | 'ī' | 'į' | 'ı' => folded.push('i'),
                'ĺ' | 'ļ' | 'ľ' | 'ł' => folded.push('l'),
                'ñ' | 'ń' | 'ņ' | 'ň' => folded.push('n'),
                'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ő' => folded.push('o'),
                'ŕ' | 'ř' => folded.push('r'),
                'ś' | 'ş' | 'š' | 'ș' => folded.push('s'),
                'ţ' | 'ť' | 'ț' => folded.push('t'),
                'ù' | 'ú' | 'û' | 'ü' | 'ū' | 'ů' | 'ű' | 'ų' => folded.push('u'),
                'ý' | 'ÿ' => folded.push('y'),
                'ź' | 'ż' | 'ž' => folded.push('z'),
                'œ' => folded.push_str("oe"),
                'æ' => folded.push_str("ae"),
                'ß' => folded.push_str("ss"),
                '\u{300}'..='\u{36f}' => {}
                letter => folded.push(letter),
            }
        }
    }
}

/// `text` around its word numbered `at`, short.
fn around(text: &str, at: usize) -> String {
    // Each word where one begins, as `fold` tells them.
    let mut inside = false;
    let starts: Vec<usize> = text
        .char_indices()
        .filter(|(_, letter)| {
            let is = letter.is_alphanumeric() || inside && ('\u{300}'..='\u{36f}').contains(letter);
            is && !std::mem::replace(&mut inside, is) || {
                inside = is;
                false
            }
        })
        .map(|(at, _)| at)
        .collect();
    let from = starts.get(at.saturating_sub(4)).copied().filter(|_| at > 6).unwrap_or(0);
    let part: String = text[from..].split_whitespace().collect::<Vec<_>>().join(" ");
    let mut short: String = part.chars().take(LONG).collect();
    if short.len() < part.len() {
        short.truncate(short.trim_end().len());
        short.push('…');
    }
    if from > 0 { format!("…{short}") } else { short }
}

/// What says a meeting is meant.
const MEETING: [&str; 10] =
    ["meeting", "meetings", "call", "lecture", "reunion", "reunions", "appel", "cours", "conference", "visio"];

/// What is said to go on with one, and says nothing of which.
const SMALL: &[&str] = &[
    "a", "about", "again", "an", "and", "at", "back", "before", "carry", "chat", "continue",
    "conversation", "conversations", "did", "discussed", "discussion", "earlier", "from", "go", "going",
    "had", "i", "in", "it", "just", "last", "left", "let", "ll", "me", "my", "of", "off", "on", "one",
    "open", "other", "our", "pick", "please", "previous", "re", "recent", "resume", "return", "s",
    "said", "say", "saying", "something", "speak", "speaking", "spoke", "take", "talk", "talked",
    "talking", "that", "the", "thing", "things", "this", "time", "to", "up", "us", "was", "we", "were",
    "what", "when", "where", "which", "with", "you", "ai", "as", "au", "autre", "avait", "avec",
    "avions", "c", "ca", "ce", "cela", "celle", "celui", "cette", "continuer", "d", "de", "dernier",
    "derniere", "derniers", "des", "disais", "disait", "discutait", "discutions", "disions", "dit", "dont",
    "du", "en", "est", "et", "etait", "fois", "heure", "j", "je", "l", "la", "le", "les", "ma", "mon",
    "nous", "ou", "parlait", "parle", "parler", "parlions", "precedent", "precedente", "qu", "que", "qui",
    "quoi", "reprendre", "reprends", "retourner", "revenir", "revenons", "se", "sur", "tout", "tu",
    "un", "une", "vous",
];

const DAYS: [(&str, &str, Weekday); 7] = [
    ("monday", "lundi", Weekday::Monday),
    ("tuesday", "mardi", Weekday::Tuesday),
    ("wednesday", "mercredi", Weekday::Wednesday),
    ("thursday", "jeudi", Weekday::Thursday),
    ("friday", "vendredi", Weekday::Friday),
    ("saturday", "samedi", Weekday::Saturday),
    ("sunday", "dimanche", Weekday::Sunday),
];

const MONTHS: [(&str, &str); 12] = [
    ("january", "janvier"),
    ("february", "fevrier"),
    ("march", "mars"),
    ("april", "avril"),
    ("may", "mai"),
    ("june", "juin"),
    ("july", "juillet"),
    ("august", "aout"),
    ("september", "septembre"),
    ("october", "octobre"),
    ("november", "novembre"),
    ("december", "decembre"),
];

/// The days that `words` tell of, from the first to the last, taken from them.
fn days(words: &mut Vec<&str>, today: Date) -> Option<(Date, Date)> {
    let ago = |days: i64| today.checked_sub(days.days()).unwrap_or(today);
    let monday = ago(i64::from(today.weekday().to_monday_zero_offset()));
    let has = |words: &[&str], known: &[&str]| words.iter().any(|word| known.contains(word));
    let before = has(words, &["before", "avant"]);
    let last = has(words, &["last", "previous", "derniere", "dernier", "passee", "passe"]);
    for at in 0..words.len() {
        let day = |date: Date| Some((date, date));
        let number = |at: usize| {
            let word = words.get(at)?;
            // "22nd"
            word.trim_end_matches(char::is_alphabetic).parse::<i16>().ok()
        };
        let month = |at: usize| {
            let word = words.get(at)?;
            let month = MONTHS.iter().position(|(english, french)| word == english || word == french)?;
            i8::try_from(month + 1).ok()
        };
        // The last there was, when no year is said.
        let dated = |month: i8, day: i16| {
            let day = i8::try_from(day).ok()?;
            let of = |year: i16| Date::new(year, month, day).ok();
            of(today.year()).filter(|date| *date <= today).or_else(|| of(today.year() - 1))
        };
        let (found, long) = match words[at] {
            "today" | "aujourd" | "tonight" | "tantot" => (day(today), 1),
            "matin" | "morning" | "afternoon" | "midi" | "soir" | "evening"
                if !has(words, &["yesterday", "hier"]) && !DAYS.iter().any(|(en, fr, _)| has(words, &[en, fr])) =>
            {
                (day(today), 1)
            }
            "night" if last => (day(ago(1)), 1),
            "yesterday" | "hier" => (day(ago(if before { 2 } else { 1 })), 1),
            "week" | "semaine" if last => {
                let from = monday.checked_sub(7.days()).unwrap_or(monday);
                (Some((from, monday.yesterday().unwrap_or(monday))), 1)
            }
            "week" | "semaine" => (Some((monday, today)), 1),
            "month" | "mois" if last => {
                let to = today.first_of_month().yesterday().unwrap_or(today);
                (Some((to.first_of_month(), to)), 1)
            }
            "month" | "mois" => (Some((today.first_of_month(), today)), 1),
            word => {
                let of_week = DAYS.iter().find(|(english, french, _)| word == *english || word == *french);
                if let Some((.., weekday)) = of_week {
                    let since = (today.weekday().to_monday_zero_offset() - weekday.to_monday_zero_offset()).rem_euclid(7);
                    (day(ago(if since == 0 { 7 } else { i64::from(since) })), 1)
                } else if let (Some(year @ 2000..), Some(month), Some(of_month)) = (number(at), number(at + 1), number(at + 2)) {
                    let date = i8::try_from(month).ok().zip(i8::try_from(of_month).ok());
                    (date.and_then(|(month, of_month)| Date::new(year, month, of_month).ok()).and_then(day), 3)
                } else if let (Some(of_month), Some(month)) = (number(at), month(at + 1)) {
                    (dated(month, of_month).and_then(day), 2)
                } else if let (Some(month), Some(of_month)) = (month(at), number(at + 1)) {
                    (dated(month, of_month).and_then(day), 2)
                } else {
                    (None, 1)
                }
            }
        };
        if found.is_some() {
            words.drain(at..at + long);
            words.retain(|word| !["hui", "yesterday", "hier", "avant", "day", "jour", "matin", "morning", "soir", "evening", "afternoon", "night"].contains(word));
            return found;
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_day_is_told_from_the_rest_of_what_is_said() {
        // A Wednesday.
        let today = Date::constant(2026, 12, 23);
        for (said, from, to, left) in [
            ("go on with yesterday's", "2026-12-22", "2026-12-22", "go on with s"),
            ("celle d'hier soir", "2026-12-22", "2026-12-22", "celle d"),
            ("avant-hier", "2026-12-21", "2026-12-21", ""),
            ("the day before yesterday", "2026-12-21", "2026-12-21", "the before"),
            ("this morning's", "2026-12-23", "2026-12-23", "this s"),
            ("d'aujourd'hui", "2026-12-23", "2026-12-23", "d"),
            ("Monday's", "2026-12-21", "2026-12-21", "s"),
            ("mercredi", "2026-12-16", "2026-12-16", ""),
            ("la semaine dernière", "2026-12-14", "2026-12-20", "la derniere"),
            ("last month, the boiler", "2026-11-01", "2026-11-30", "last the boiler"),
            ("2026-11-30", "2026-11-30", "2026-11-30", ""),
            ("celle du 3 mars", "2026-03-03", "2026-03-03", "celle du"),
            ("December 24th", "2025-12-24", "2025-12-24", ""),
        ] {
            let mut folded = String::new();
            fold(said, &mut folded);
            let mut words: Vec<&str> = folded.split_whitespace().collect();
            let found = days(&mut words, today).map(|(from, to)| (from.to_string(), to.to_string()));
            assert_eq!(found, Some((from.into(), to.into())), "{said}");
            assert_eq!(words.join(" "), left, "{said}");
        }
        // A month alone is what it was about.
        let mut words = vec!["invoices", "may"];
        assert_eq!(days(&mut words, today), None);
        assert_eq!(words, ["invoices", "may"]);
    }

    #[test]
    fn letters_are_the_same_with_and_without_their_accents() {
        for (text, is) in [
            ("L'Été, à Nîmes", " l ete a nimes"),
            ("e\u{301}te\u{301}", " ete"),
            ("Œuvre — ÇA", " oeuvre ca"),
            ("", ""),
        ] {
            let mut folded = String::new();
            fold(text, &mut folded);
            assert_eq!(folded, is);
        }
    }

    #[test]
    fn a_line_is_shown_around_the_word() {
        assert_eq!(around("The chairs are rented.", 1), "The chairs are rented.");
        let long = format!("{}the budget is approved {}", "one two ".repeat(20), "and more ".repeat(20));
        let shown = around(&long, 41);
        assert!(shown.starts_with("…") && shown.contains("budget is approved") && shown.ends_with('…'), "{shown}");
        assert!(shown.chars().count() <= LONG + 2);
    }
}
