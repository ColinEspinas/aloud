//! The notes made of what was said, and the file they are kept in: Markdown,
//! that a person can read and change without the application.

use super::Found;
use jiff::Zoned;
use speech::Language;
use std::{fmt::Write as _, time::SystemTime};

/// Something to do.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Task {
    pub what: String,
    /// Who does it, when that was said.
    pub who: String,
    /// For when, when that was said, in the words it was.
    pub when: String,
    pub done: bool,
}

/// The notes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Notes {
    /// What most of it was said in, when it is one of ours.
    pub language: Option<Language>,
    pub title: String,
    /// What it was about, and what came of it.
    pub summary: String,
    /// What is worth keeping of a lecture, a video or thoughts.
    pub points: Vec<String>,
    pub decided: Vec<String>,
    pub todo: Vec<Task>,
    /// What the user jotted down.
    pub wrote: Vec<String>,
    /// The names found of those who have only a number: they aren't in the
    /// file as such.
    pub voices: Vec<Found>,
}

/// The headings of the file, in one language.
struct Headings {
    decided: &'static str,
    todo: &'static str,
    wrote: &'static str,
    nobody: &'static str,
}

const ENGLISH: Headings = Headings {
    decided: "Decided",
    todo: "To do",
    wrote: "What you wrote",
    nobody: "nobody yet",
};
const FRENCH: Headings = Headings {
    decided: "Décidé",
    todo: "À faire",
    wrote: "Ce que vous avez écrit",
    nobody: "personne pour l'instant",
};

/// What is between a task and who does it.
const BY: &str = " · ";

/// The day, and from when to when.
fn day(began: SystemTime, ended: SystemTime, language: Language) -> Option<String> {
    let (began, ended) = (Zoned::try_from(began).ok()?, Zoned::try_from(ended).ok()?);
    let english = || {
        let day = began.strftime("%A %-d %B %Y, %H:%M");
        format!("{day} to {}", ended.strftime("%H:%M"))
    };
    let french = || {
        const DAYS: [&str; 7] =
            ["Lundi", "Mardi", "Mercredi", "Jeudi", "Vendredi", "Samedi", "Dimanche"];
        const MONTHS: [&str; 12] = [
            "janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre",
            "octobre", "novembre", "décembre",
        ];
        let day = DAYS[began.weekday().to_monday_zero_offset() as usize];
        let month = MONTHS[began.month() as usize - 1];
        let number = if began.day() == 1 { "1er".into() } else { began.day().to_string() };
        let hour = |at: &Zoned| at.strftime("%-H h %M").to_string();
        let year = began.year();
        format!("{day} {number} {month} {year}, de {} à {}", hour(&began), hour(&ended))
    };
    Some(match language {
        Language::English => english(),
        Language::French => french(),
    })
}

impl Notes {
    /// Leaves in it, of the times it gives in parentheses for something to be
    /// looked up, those of `hours` alone: something was said then.
    pub fn refers_only_to(&mut self, hours: &[String]) {
        let tasks = self.todo.iter_mut().flat_map(|task| [&mut task.what, &mut task.when]);
        let texts = self.points.iter_mut().chain(&mut self.decided).chain(tasks);
        for text in texts.chain([&mut self.summary]) {
            *text = referred(text, hours);
        }
    }

    /// The file, in `language`.
    pub fn written(&self, began: SystemTime, ended: SystemTime, language: Language) -> String {
        let headings = language.pick(ENGLISH, FRENCH);
        let mut file = format!("# {}\n", line(&self.title));
        if let Some(day) = day(began, ended, language) {
            let _ = writeln!(file, "{day}");
        }
        if !self.summary.trim().is_empty() {
            let _ = write!(file, "\n{}\n", self.summary.trim());
        }
        let mut list = |heading: Option<&str>, items: Vec<String>| {
            if items.is_empty() {
                return;
            }
            if let Some(heading) = heading {
                let _ = write!(file, "\n## {heading}\n");
            }
            file.push('\n');
            for item in items {
                let _ = writeln!(file, "- {item}");
            }
        };
        let lines = |of: &[String]| of.iter().map(|one| line(one)).collect();
        list(None, lines(&self.points));
        list(Some(headings.decided), lines(&self.decided));
        list(
            Some(headings.todo),
            self.todo.iter().map(|task| task.written(headings.nobody)).collect(),
        );
        if !self.wrote.is_empty() {
            let _ = write!(file, "\n## {}\n\n{}\n", headings.wrote, self.wrote.join(BY));
        }
        file
    }

    /// Reads such a file, even one the user changed: what isn't known in it
    /// goes with the summary.
    pub fn read(file: &str) -> Self {
        #[derive(PartialEq)]
        enum In {
            Summary,
            Decided,
            Todo,
            Wrote,
        }
        let mut notes = Self::default();
        let mut at = In::Summary;
        let mut summary: Vec<&str> = Vec::new();
        let mut dated = false;
        for text in file.lines() {
            if let Some(title) = text.strip_prefix("# ")
                && notes.title.is_empty()
            {
                notes.title = title.trim().into();
                continue;
            }
            // The day is under the title.
            if !dated && !notes.title.is_empty() {
                dated = true;
                if !text.trim().is_empty() {
                    continue;
                }
            }
            if let Some(heading) = text.strip_prefix("## ") {
                let is = |of: fn(&Headings) -> &'static str| {
                    [ENGLISH, FRENCH].iter().any(|language| of(language) == heading.trim())
                };
                at = match () {
                    () if is(|of| of.decided) => In::Decided,
                    () if is(|of| of.todo) => In::Todo,
                    () if is(|of| of.wrote) => In::Wrote,
                    () => In::Summary,
                };
                if at == In::Summary {
                    summary.push(text);
                }
                continue;
            }
            let item = text.trim_start().strip_prefix("- ").map(str::trim);
            match (&at, item) {
                (In::Summary, Some(item)) => notes.points.push(item.into()),
                (In::Decided, Some(item)) => notes.decided.push(item.into()),
                (In::Todo, Some(item)) => notes.todo.push(Task::read(item)),
                (In::Wrote, _) if text.trim().is_empty() => {}
                (In::Wrote, _) => {
                    notes.wrote.extend(text.split(BY).map(|one| one.trim().to_string()));
                }
                _ => summary.push(text),
            }
        }
        notes.summary = summary.join("\n").trim().into();
        notes
    }

    /// The file with the task numbered `at` done, or not: nothing else of it
    /// changes. `None` when there is no such task.
    pub fn ticked(file: &str, at: usize, done: bool) -> Option<String> {
        let boxes = ["- [ ] ", "- [x] ", "- [X] "];
        let mut tasks = 0;
        let mut found = false;
        let lines: Vec<String> = file
            .split_inclusive('\n')
            .map(|text| {
                let Some(rest) = boxes.iter().find_map(|is| text.trim_start().strip_prefix(is)) else {
                    return text.into();
                };
                tasks += 1;
                if tasks != at + 1 {
                    return text.into();
                }
                found = true;
                format!("- [{}] {rest}", if done { 'x' } else { ' ' })
            })
            .collect();
        found.then(|| lines.concat())
    }
}

impl Task {
    fn written(&self, nobody: &str) -> String {
        let who = if self.who.trim().is_empty() { nobody } else { &self.who };
        let by: Vec<String> =
            [who, &self.when].iter().map(|one| line(one)).filter(|one| !one.is_empty()).collect();
        let done = if self.done { 'x' } else { ' ' };
        format!("[{done}] {}{BY}{}", line(&self.what), by.join(", "))
    }

    fn read(item: &str) -> Self {
        let done = item.starts_with("[x]") || item.starts_with("[X]");
        let item = item.get(3..).filter(|_| item.starts_with('[')).unwrap_or(item).trim();
        let (what, by) = item.rsplit_once(BY).unwrap_or((item, ""));
        let (who, when) = by.split_once(", ").unwrap_or((by, ""));
        let nobody = [ENGLISH, FRENCH].iter().any(|language| language.nobody == who);
        Self {
            what: what.into(),
            who: if nobody { String::new() } else { who.into() },
            when: when.into(),
            done,
        }
    }
}

/// `text` with none of the times between parentheses that aren't of `hours`.
fn referred(text: &str, hours: &[String]) -> String {
    let is_hour = |word: &str| {
        let digits = |of: &str| of.len() == 2 && of.bytes().all(|digit| digit.is_ascii_digit());
        word.split_once(':').is_some_and(|(hour, minute)| digits(hour) && digits(minute))
    };
    let mut kept = String::with_capacity(text.len());
    let mut left = text;
    while let Some((before, after)) = left.split_once('(') {
        let Some((inside, rest)) = after.split_once(')') else { break };
        kept.push_str(before);
        let words: Vec<&str> =
            inside.split([' ', ',']).filter(|word| !matches!(*word, "" | "and" | "et")).collect();
        if words.is_empty() || !words.iter().all(|word| is_hour(word)) {
            kept.push('(');
            left = after;
            continue;
        }
        let there: Vec<&str> =
            words.into_iter().filter(|word| hours.iter().any(|hour| hour == word)).collect();
        if there.is_empty() {
            kept.truncate(kept.trim_end().len());
        } else {
            kept.push_str(&format!("({})", there.join(", ")));
        }
        left = rest;
    }
    kept.push_str(left);
    kept
}

/// `text` on one line.
fn line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}
