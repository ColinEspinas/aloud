//! The steps an agent writes among its words: `/click #12`, a line each.
//!
//! What it writes comes in pieces of any length. A line that begins with a
//! slash and the name of a step is one, once it is whole; anything else is
//! words, given on as it comes.

use crate::{
    machine::{Button, Chord, Handling, Key, Modifier},
    marks::Color,
};
use std::time::Duration;

/// What a step is about: an element of the last view by its number, or a
/// place of its picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    Element(u32),
    Place(f64, f64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Up,
    Down,
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drawn {
    Circle,
    Box,
    Highlight,
    Arrow,
}

/// What is looked at next.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Look {
    /// The screen as it is now.
    #[default]
    Again,
    /// The screen of this number, from one.
    Screen(usize),
    /// A part of the picture, from one corner to the other, up close.
    Closer((f64, f64), (f64, f64)),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    Click {
        at: Target,
        button: Button,
        times: u8,
        held: Vec<Modifier>,
    },
    Hover(Target),
    Drag(Target, Target),
    Scroll {
        at: Option<Target>,
        way: Way,
        by: u8,
    },
    Type(String),
    /// Puts this in a field, in place of what it holds.
    Set(Target, String),
    Keys(Vec<Chord>),
    Open(String),
    /// Of the window with this title, or of the one in front.
    Window(Handling, Option<String>),
    Wait(Duration),
    Look(Look),
    /// Everything written in the window in front.
    Read,
    Ask(String),
    Draw {
        what: Drawn,
        at: Target,
        text: String,
        color: Color,
    },
    Note {
        text: String,
        at: Option<Target>,
        color: Color,
    },
    Path(Vec<(f64, f64)>, Color),
    Clear,
    /// Shows this step to the user, who does it themselves.
    Teach(Option<Target>, Lesson),
    /// Does what was left when the user spoke, as it was written.
    Continue,
    /// Writes down what is said around the user, from now on.
    Notes,
    /// Adds this to what is written down.
    Jot(String),
    /// What the user asked is done.
    Done,
    /// Nothing on the screen: the application itself does it.
    Own(Own),
    /// A line that names a step but can't be read, and why.
    Wrong(String, &'static str),
}

/// What the user is to be told of once it has come.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Awaited {
    /// Something of the window with this title.
    Window(String, Sign),
    /// This file is there, and nothing more is written in it.
    File(String),
    /// This program has ended.
    Program(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sign {
    /// This is written in it.
    Has(String),
    /// This isn't any more.
    Lacks(String),
    Closes,
    /// Its picture doesn't change any more.
    Still,
}

/// What is done once something has come.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Once {
    /// The user is told this, or that it has come when it is empty.
    Say(String),
    /// The agent goes on with this.
    Go(String),
}

impl Once {
    pub fn text(&self) -> &str {
        match self {
            Self::Say(text) | Self::Go(text) => text,
        }
    }
}

/// What the agent asks of the application itself. It can with no screen too.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Own {
    /// What it was just told was said to someone else: nothing is done of it.
    Aside,
    /// Keeps this in mind, from one conversation to the next.
    Remember(String),
    /// No longer. "everything" is all there is.
    Forget(String),
    /// Changes a setting of its own, by its name and what it is to be. Both
    /// are empty when it asks which there are.
    Setting(String, String),
    /// Goes on with an earlier conversation, by what the user says of it.
    Resume(String),
    /// Has something done in the window with this title, while the user goes
    /// on elsewhere: what it is called, and all there is to know of it.
    Behind {
        window: String,
        name: String,
        task: String,
    },
    /// Does this once what it is about has come.
    When(Awaited, Once),
    /// Does it at that time, as it was written.
    Remind(String, Once),
    /// Ends one of these, by the name it has.
    End(String),
}

/// One step of what the user learns to do themselves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lesson {
    pub text: String,
    /// Which it is, of how many.
    pub far: Option<(usize, usize)>,
    /// What they learn to do, when it is said.
    pub name: Option<String>,
}

/// A part of what the agent writes.
#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    Words(String),
    Do(Step),
}

const VERBS: [&str; 24] = [
    "click", "move", "drag", "scroll", "type", "set", "key", "open", "front", "minimize",
    "maximize", "restore", "close", "wait", "look", "read", "ask", "circle", "box", "highlight",
    "arrow", "note", "draw", "teach",
];
const ALONE: [&str; 3] = ["clear", "continue", "done"];
/// Those the application does by itself, with a screen or not.
const OWN: [&str; 12] = [
    "aside", "remember", "forget", "setting", "settings", "resume", "notes", "jot", "behind", "when", "remind", "end",
];

/// The names of the steps there are, or of the application's `own` only.
fn verbs(own: bool) -> impl Iterator<Item = &'static str> {
    let screen = VERBS.iter().chain(&ALONE).filter(move |_| !own);
    screen.chain(&OWN).copied()
}

fn names_a_step(verb: &str, own: bool) -> bool {
    verbs(own).any(|known| known == verb)
}

/// Tells the steps from the words, whatever pieces they come in.
#[derive(Debug, Default)]
pub struct Splitter {
    /// The end of the line being written that isn't given on yet: it may be
    /// a step.
    kept: String,
    /// Words of this line were given on.
    begun: bool,
    /// Inside a block of code: what is there is shown, never done.
    code: bool,
    /// It was told of no screen: only of what the application itself does.
    own: bool,
}

impl Splitter {
    /// For an agent that isn't given the screen, unless it `acts` on it.
    pub fn of(acts: bool) -> Self {
        Self { own: !acts, ..Self::default() }
    }

    pub fn push(&mut self, text: &str) -> Vec<Part> {
        let mut parts = Vec::new();
        for piece in text.split_inclusive('\n') {
            self.kept.push_str(piece);
            if self.kept.ends_with('\n') {
                self.line(&mut parts);
            } else {
                self.give_on(&mut parts);
            }
        }
        joined(parts)
    }

    /// The agent has written everything.
    pub fn finish(&mut self) -> Vec<Part> {
        let mut parts = Vec::new();
        if !self.kept.is_empty() {
            self.line(&mut parts);
        }
        *self = Self::of(!self.own);
        joined(parts)
    }

    /// The line is whole.
    fn line(&mut self, parts: &mut Vec<Part>) {
        let line = std::mem::take(&mut self.kept);
        let begun = std::mem::take(&mut self.begun);
        if !begun && line.trim_start().starts_with("```") {
            self.code = !self.code;
            parts.push(Part::Words(line));
            return;
        }
        if self.code {
            parts.push(Part::Words(line));
            return;
        }
        match step_in(&line, begun, self.own) {
            Some((before, step)) => {
                if !before.trim().is_empty() {
                    parts.push(Part::Words(before.to_string()));
                }
                // The words before it are whole.
                parts.push(Part::Words("\n".into()));
                parts.push(Part::Do(step));
            }
            None => parts.push(Part::Words(line)),
        }
    }

    /// Gives on what can't be the beginning of a step.
    fn give_on(&mut self, parts: &mut Vec<Part>) {
        if self.code {
            parts.push(Part::Words(std::mem::take(&mut self.kept)));
            return;
        }
        let from = if self.begun {
            slash(&self.kept, self.own)
        } else {
            let blank = self.kept.len() - unmarked(&self.kept).len();
            if self.kept[blank..].is_empty() || self.kept[blank..].starts_with('/') {
                may_be_a_step(&self.kept[blank..], self.own).then_some(0)
            } else {
                slash(&self.kept, self.own)
            }
        };
        let kept = match from {
            Some(from) => self.kept.split_off(from),
            None => String::new(),
        };
        let words = std::mem::replace(&mut self.kept, kept);
        if !words.is_empty() {
            self.begun = true;
            parts.push(Part::Words(words));
        }
    }
}

/// The words that follow one another, as one.
fn joined(parts: Vec<Part>) -> Vec<Part> {
    let mut joined: Vec<Part> = Vec::with_capacity(parts.len());
    for part in parts {
        match (joined.last_mut(), part) {
            (Some(Part::Words(before)), Part::Words(words)) => before.push_str(&words),
            (_, part) => joined.push(part),
        }
    }
    joined
}

/// Without the marks some agents put before a command.
fn unmarked(line: &str) -> &str {
    line.trim_start_matches([' ', '\t', '`', '>', '*', '-'])
}

/// Whether `text`, from a slash on, may still become a step.
fn may_be_a_step(text: &str, own: bool) -> bool {
    let Some(said) = text.strip_prefix('/') else {
        return text.is_empty();
    };
    let verb: String = said.chars().take_while(char::is_ascii_alphabetic).collect();
    if verb.len() < said.len() {
        return names_a_step(&verb, own) && said[verb.len()..].starts_with([' ', '\t', '`', '\r']);
    }
    verbs(own).any(|known| known.starts_with(verb.as_str()))
}

/// Where a step may begin after words, on the same line.
fn slash(text: &str, own: bool) -> Option<usize> {
    text.match_indices([' ', '\t'])
        .map(|(at, _)| at)
        .find(|at| text[at + 1..].starts_with('/') && may_be_a_step(&text[at + 1..], own))
        .or_else(|| text.ends_with([' ', '\t']).then(|| text.len() - 1))
}

/// The step in a whole line, and the words before it.
fn step_in(line: &str, begun: bool, own: bool) -> Option<(&str, Step)> {
    let whole = line.trim_end();
    if !begun && unmarked(whole).starts_with('/') {
        return Some(("", read(unmarked(whole), own)?));
    }
    // After words on the line, only one that reads well: the words may be
    // about a step.
    whole
        .match_indices([' ', '\t'])
        .filter(|(at, _)| whole[at + 1..].starts_with('/'))
        .find_map(|(at, _)| {
            let step = read(&whole[at + 1..], own)?;
            (!matches!(step, Step::Wrong(..))).then(|| (&line[..at], step))
        })
}

/// Reads a line that begins with a slash. `None` when it names no step.
fn read(line: &str, own: bool) -> Option<Step> {
    let said = line.strip_prefix('/')?.trim_end_matches('`').trim_end();
    let verb: String = said.chars().take_while(char::is_ascii_alphabetic).collect();
    let rest = &said[verb.len()..];
    if !names_a_step(&verb, own) || !(rest.is_empty() || rest.starts_with([' ', '\t'])) {
        return None;
    }
    let rest = rest.trim();
    Some(step(&verb, rest).unwrap_or_else(|why| Step::Wrong(line.to_string(), why)))
}

const A_TARGET: &str = "it needs a target, #12 or 640,400";
const A_TEXT: &str = "its text needs to be between two quotes, on one line";
const AWAITED: &str = "it needs a window, its sign and what to say: \"Export\" has \"100 %\" \"The export is over\"";

fn step(verb: &str, rest: &str) -> Result<Step, &'static str> {
    let mut words = Words::of(rest);
    let step = match verb {
        "click" => {
            let at = words.target().ok_or(A_TARGET)?;
            let (mut button, mut times, mut held) = (Button::Left, 1, Vec::new());
            while let Some(word) = words.word() {
                match word.as_str() {
                    "double" => times = 2,
                    "triple" => times = 3,
                    "right" => button = Button::Right,
                    "middle" => button = Button::Middle,
                    "left" => {}
                    keys => match Chord::read(&format!("{keys}+a")) {
                        Some(chord) => held.extend(chord.held),
                        None => return Err("after the target: double, right, middle or keys held"),
                    },
                }
            }
            Step::Click {
                at,
                button,
                times,
                held,
            }
        }
        "move" => Step::Hover(words.target().ok_or(A_TARGET)?),
        "drag" => {
            let from = words.target().ok_or(A_TARGET)?;
            if words.next_is("to") {
                words.word();
            }
            Step::Drag(from, words.target().ok_or("it needs two targets")?)
        }
        "scroll" => {
            let at = words.target();
            let way = match words.word().as_deref() {
                Some("up") => Way::Up,
                Some("down") | None => Way::Down,
                Some("left") => Way::Left,
                Some("right") => Way::Right,
                Some(_) => return Err("it goes up, down, left or right"),
            };
            let by = match words.word() {
                Some(by) => by.parse().map_err(|_| "how far is a number")?,
                None => 5,
            };
            Step::Scroll {
                at: at.or_else(|| words.target()),
                way,
                by,
            }
        }
        "type" => Step::Type(words.text().ok_or(A_TEXT)?),
        "set" => {
            let at = words.target().ok_or(A_TARGET)?;
            Step::Set(at, words.text().ok_or(A_TEXT)?)
        }
        "key" => {
            let mut chords = Vec::new();
            for said in rest.split_whitespace() {
                let (keys, times) = match said.rsplit_once('*') {
                    Some((keys, times)) if !keys.is_empty() => {
                        (keys, times.parse::<usize>().map_err(|_| "how often is a number")?)
                    }
                    _ => (said, 1),
                };
                let chord = Chord::read(keys).ok_or("there is no such key")?;
                chords.extend(std::iter::repeat_n(chord, times.clamp(1, 50)));
            }
            if chords.is_empty() {
                return Err("it needs a key");
            }
            Step::Keys(chords)
        }
        "open" => {
            let what = words.text().unwrap_or_default();
            if what.trim().is_empty() {
                return Err("it needs an application, an address or a file");
            }
            Step::Open(what)
        }
        "front" | "minimize" | "maximize" | "restore" | "close" => {
            let title = words.text().filter(|title| !title.trim().is_empty());
            let handling = match verb {
                "front" => Handling::Front,
                "minimize" => Handling::Minimise,
                "maximize" => Handling::Maximise,
                "restore" => Handling::Restore,
                _ => Handling::Close,
            };
            if handling == Handling::Front && title.is_none() {
                return Err("it needs the title of a window");
            }
            Step::Window(handling, title)
        }
        "wait" => {
            let said = rest.trim_end_matches("ms").trim_end_matches('s').trim();
            let time: f64 = said.parse().map_err(|_| "how long is a number")?;
            // Seconds or their thousandths: nobody waits for 20 of these.
            let time = if time < 20. { time * 1000. } else { time };
            Step::Wait(Duration::from_millis(time.clamp(0., 15_000.) as u64))
        }
        "look" => Step::Look(match (words.place(), words.place()) {
            (Some(from), Some(to)) => Look::Closer(from, to),
            (None, _) => words
                .number()
                .map_or(Look::Again, |number| Look::Screen(number as usize)),
            _ => return Err("a part of the screen needs two corners"),
        }),
        "read" => Step::Read,
        "ask" => Step::Ask(words.text().ok_or(A_TEXT)?),
        "circle" | "box" | "highlight" | "arrow" => {
            let at = words.target().ok_or(A_TARGET)?;
            let (text, color) = words.label();
            Step::Draw {
                what: match verb {
                    "circle" => Drawn::Circle,
                    "box" => Drawn::Box,
                    "highlight" => Drawn::Highlight,
                    _ => Drawn::Arrow,
                },
                at,
                text,
                color,
            }
        }
        "note" => {
            let mut at = words.target();
            let (text, mut color) = words.label();
            if text.is_empty() {
                return Err(A_TEXT);
            }
            at = at.or_else(|| words.target());
            if let Some(named) = words.word().and_then(|word| Color::named(&word)) {
                color = named;
            }
            Step::Note { text, at, color }
        }
        "draw" => {
            let mut points = Vec::new();
            while let Some(point) = words.place() {
                points.push(point);
            }
            if points.len() < 2 {
                return Err("it needs two places or more");
            }
            Step::Path(points, words.label().1)
        }
        "behind" => {
            let [window, name, task] = words
                .texts()
                .ok_or("it needs a window, a name and the task, each between two quotes")?;
            Step::Own(Own::Behind { window, name, task })
        }
        "end" => Step::Own(Own::End(words.text().filter(|name| !name.trim().is_empty()).ok_or(A_TEXT)?)),
        "teach" => {
            let at = words.target();
            let (text, far) = match words.counted() {
                Some((text, far)) => (Some(text), Some(far)),
                None => (words.text(), None),
            };
            let text = text.filter(|text| !text.trim().is_empty()).ok_or(A_TEXT)?;
            Step::Teach(at, Lesson { text, far, name: words.text().filter(|name| !name.trim().is_empty()) })
        }
        "when" => {
            let then = words.then();
            let once = |say: String| then.clone().map_or(Once::Say(say), Once::Go);
            let of = words.peek().to_lowercase();
            if matches!(of.as_str(), "file" | "program") {
                words.pass(words.peek());
                let [what, say] = words.said_or_not().ok_or(AWAITED)?;
                let what = if of == "file" {
                    // No path has a new line in it.
                    Awaited::File(what.replace('\n', "\\n").replace('\t', "\\t"))
                } else {
                    Awaited::Program(what)
                };
                return Ok(Step::Own(Own::When(what, once(say))));
            }
            let window = words.quoted().filter(|window| !window.trim().is_empty()).ok_or(AWAITED)?;
            let (sign, say) = match words.word().as_deref() {
                Some(sign @ ("has" | "lacks")) => {
                    let [text, say] = words.said_or_not().ok_or(AWAITED)?;
                    (if sign == "has" { Sign::Has(text) } else { Sign::Lacks(text) }, say)
                }
                Some("closes") => (Sign::Closes, words.text().unwrap_or_default()),
                Some("still") => (Sign::Still, words.text().unwrap_or_default()),
                _ => return Err(AWAITED),
            };
            Step::Own(Own::When(Awaited::Window(window, sign), once(say)))
        }
        "remind" => {
            const NEEDS: &str = "it needs a time, and what to say between two quotes";
            if let Some(then) = words.then() {
                let when = words.left.trim().to_lowercase();
                return if when.is_empty() { Err(NEEDS) } else { Ok(Step::Own(Own::Remind(when, Once::Go(then)))) };
            }
            let when = words.left.find(['"', '“']).map(|at| words.left[..at].trim()).ok_or(NEEDS)?;
            words.pass(when);
            let say = words.text().filter(|say| !say.trim().is_empty() && !when.is_empty()).ok_or(NEEDS)?;
            Step::Own(Own::Remind(when.to_lowercase(), Once::Say(say)))
        }
        "clear" => Step::Clear,
        "continue" => Step::Continue,
        "notes" => Step::Notes,
        "jot" => Step::Jot(words.text().ok_or(A_TEXT)?),
        "done" => Step::Done,
        "aside" => Step::Own(Own::Aside),
        "remember" => Step::Own(Own::Remember(words.text().ok_or(A_TEXT)?)),
        "forget" => Step::Own(Own::Forget(words.text().ok_or(A_TEXT)?)),
        "setting" | "settings" => {
            let name = words.word().unwrap_or_default();
            Step::Own(Own::Setting(name, words.text().unwrap_or_default()))
        }
        "resume" => Step::Own(Own::Resume(words.text().unwrap_or_default())),
        _ => return Err("there is no such step"),
    };
    Ok(step)
}

/// What is left to read of a line.
struct Words<'a> {
    left: &'a str,
}

impl<'a> Words<'a> {
    fn of(left: &'a str) -> Self {
        Self { left: left.trim() }
    }

    fn peek(&self) -> &'a str {
        self.left.split_whitespace().next().unwrap_or_default()
    }

    fn pass(&mut self, word: &str) {
        self.left = self.left[word.len()..].trim_start();
    }

    fn next_is(&self, word: &str) -> bool {
        self.peek() == word
    }

    fn word(&mut self) -> Option<String> {
        let word = self.peek();
        if word.is_empty() || word.starts_with('"') {
            return None;
        }
        self.pass(word);
        Some(word.to_lowercase())
    }

    fn number(&mut self) -> Option<u32> {
        let word = self.peek();
        let number = word.parse().ok()?;
        self.pass(word);
        Some(number)
    }

    fn place(&mut self) -> Option<(f64, f64)> {
        let word = self.peek();
        let (x, y) = word.trim_matches(['(', ')', '@']).split_once(',')?;
        let place = (x.parse().ok()?, y.parse().ok()?);
        self.pass(word);
        Some(place)
    }

    fn target(&mut self) -> Option<Target> {
        let word = self.peek();
        if let Some(number) = word.strip_prefix('#') {
            let target = Target::Element(number.parse().ok()?);
            self.pass(word);
            return Some(target);
        }
        self.place().map(|(x, y)| Target::Place(x, y))
    }

    /// The text between the first quote and the last, or all that is left
    /// when there is none: agents forget to mark those inside.
    fn text(&mut self) -> Option<String> {
        let Some(inside) = self.left.strip_prefix(['"', '“']) else {
            let text = std::mem::take(&mut self.left);
            return (!text.is_empty()).then(|| text.to_string());
        };
        let end = inside.rfind(['"', '”'])?;
        let after = &inside[end..];
        self.left = after[after.chars().next()?.len_utf8()..].trim_start();
        Some(unescaped(&inside[..end]))
    }

    /// The text between two quotes that which it is of how many comes after:
    /// `"Press it" 1/4`.
    fn counted(&mut self) -> Option<(String, (usize, usize))> {
        let inside = self.left.strip_prefix(['"', '“'])?;
        for (at, quote) in inside.match_indices(['"', '”']) {
            let after = inside[at + quote.len()..].trim_start();
            let word = after.split_whitespace().next().unwrap_or_default();
            let far = word.split_once('/').and_then(|(is, of)| Some((is.parse().ok()?, of.parse().ok()?)));
            if let Some(far) = far {
                self.left = after[word.len()..].trim_start();
                return Some((unescaped(&inside[..at]), far));
            }
        }
        None
    }

    /// The text up to the first quote that a space comes after.
    fn quoted(&mut self) -> Option<String> {
        let inside = self.left.strip_prefix(['"', '“'])?;
        let (at, quote) = inside.match_indices(['"', '”']).find(|(at, quote)| {
            !inside[..*at].ends_with('\\') && inside[at + quote.len()..].starts_with(char::is_whitespace)
        })?;
        self.left = inside[at + quote.len()..].trim_start();
        Some(unescaped(&inside[..at]))
    }

    /// What comes after `then`, between two quotes: it is taken off the end.
    fn then(&mut self) -> Option<String> {
        const THEN: &str = "then";
        let (at, _) = self.left.match_indices(THEN).find(|(at, _)| {
            let (before, after) = (&self.left[..*at], &self.left[at + THEN.len()..]);
            let quotes = before.match_indices(['"', '“', '”']).filter(|(at, _)| !before[..*at].ends_with('\\')).count();
            // Not one that is in what comes before it.
            quotes % 2 == 0
                && before.ends_with(char::is_whitespace)
                && after.starts_with(char::is_whitespace)
                && after.trim_start().starts_with(['"', '“'])
        })?;
        let text = Self { left: self.left[at + THEN.len()..].trim_start() }.text().filter(|text| !text.trim().is_empty())?;
        self.left = self.left[..at].trim_end();
        Some(text)
    }

    /// Two texts, or the first alone.
    fn said_or_not(&mut self) -> Option<[String; 2]> {
        self.texts().or_else(|| Some([self.text().filter(|text| !text.trim().is_empty())?, String::new()]))
    }

    /// As many texts, each between its own quotes. Only the last may have
    /// some inside that aren't marked.
    fn texts<const MANY: usize>(&mut self) -> Option<[String; MANY]> {
        let mut texts = Vec::with_capacity(MANY);
        for _ in 1..MANY {
            let inside = self.left.strip_prefix(['"', '“'])?;
            let (at, quote) = inside.match_indices(['"', '”']).find(|(at, quote)| {
                !inside[..*at].ends_with('\\')
                    && inside[at + quote.len()..].trim_start().starts_with(['"', '“'])
            })?;
            texts.push(unescaped(&inside[..at]));
            self.left = inside[at + quote.len()..].trim_start();
        }
        if !self.left.starts_with(['"', '“']) {
            return None;
        }
        texts.push(self.text()?);
        let whole = texts.iter().all(|text| !text.trim().is_empty());
        texts.try_into().ok().filter(|_| whole)
    }

    /// A text that may be there, and a color.
    fn label(&mut self) -> (String, Color) {
        let text = if self.left.starts_with(['"', '“']) {
            self.text().unwrap_or_default()
        } else {
            String::new()
        };
        let word = self.peek();
        let color = Color::named(word);
        if color.is_some() {
            self.pass(word);
        }
        (text, color.unwrap_or_default())
    }
}

/// `\n`, `\t`, `\"` and `\\` as what they stand for. Any other is itself: a
/// path of Windows is full of them.
fn unescaped(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut letters = text.chars().peekable();
    while let Some(letter) = letters.next() {
        let meant = (letter == '\\')
            .then(|| match letters.peek() {
                Some('n') => Some('\n'),
                Some('t') => Some('\t'),
                Some('"') => Some('"'),
                Some('\\') => Some('\\'),
                _ => None,
            })
            .flatten();
        if meant.is_some() {
            letters.next();
        }
        plain.push(meant.unwrap_or(letter));
    }
    plain
}

impl Step {
    /// Whether it changes what is on the screen, and is worth looking at
    /// once done.
    pub fn acts(&self) -> bool {
        matches!(
            self,
            Self::Click { .. }
                | Self::Hover(_)
                | Self::Drag(..)
                | Self::Scroll { .. }
                | Self::Type(_)
                | Self::Set(..)
                | Self::Keys(_)
                | Self::Open(_)
                | Self::Window(..)
        )
    }

    /// The step as it is told back to the agent.
    pub fn told(&self) -> String {
        let target = |at: &Target| match at {
            Target::Element(number) => format!("#{number}"),
            Target::Place(x, y) => format!("{x},{y}"),
        };
        let short = |text: &str| {
            let mut short: String = text.chars().take(40).collect();
            if short.len() < text.len() {
                short.push('…');
            }
            short.replace('\n', "\\n")
        };
        match self {
            Self::Click { at, .. } => format!("/click {}", target(at)),
            Self::Hover(at) => format!("/move {}", target(at)),
            Self::Drag(from, to) => format!("/drag {} {}", target(from), target(to)),
            Self::Scroll { .. } => "/scroll".into(),
            Self::Type(text) => format!("/type \"{}\"", short(text)),
            Self::Set(at, text) => format!("/set {} \"{}\"", target(at), short(text)),
            Self::Keys(_) => "/key".into(),
            Self::Open(what) => format!("/open {}", short(what)),
            Self::Window(handling, _) => format!("/{handling:?}").to_lowercase(),
            Self::Wait(_) => "/wait".into(),
            Self::Look(_) => "/look".into(),
            Self::Read => "/read".into(),
            Self::Ask(what) => format!("/ask \"{}\"", short(what)),
            Self::Draw { .. } | Self::Note { .. } | Self::Path(..) => "the drawing".into(),
            Self::Clear => "/clear".into(),
            Self::Teach(_, lesson) => format!("/teach \"{}\"", short(&lesson.text)),
            Self::Continue => "/continue".into(),
            Self::Own(Own::Behind { name, .. }) => format!("/behind \"{}\"", short(name)),
            Self::Own(Own::End(name)) => format!("/end \"{}\"", short(name)),
            Self::Own(Own::When(_, once)) => format!("/when \"{}\"", short(once.text())),
            Self::Own(Own::Remind(when, once)) => format!("/remind {when} \"{}\"", short(once.text())),
            Self::Notes => "/notes".into(),
            Self::Jot(_) => "/jot".into(),
            Self::Done => "/done".into(),
            Self::Own(Own::Aside) => "/aside".into(),
            Self::Own(Own::Remember(what)) => format!("/remember \"{}\"", short(what)),
            Self::Own(Own::Forget(what)) => format!("/forget \"{}\"", short(what)),
            Self::Own(Own::Setting(name, what)) => format!("/setting {name} {}", short(what)),
            Self::Own(Own::Resume(what)) => format!("/resume \"{}\"", short(what)),
            Self::Wrong(line, _) => short(line),
        }
    }
}

/// Whether a key alone makes a line, or presses what is chosen.
pub fn is_enter(chord: &Chord) -> bool {
    chord.key == Key::Enter
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(text: &str) -> Vec<Part> {
        let mut splitter = Splitter::default();
        let mut parts = splitter.push(text);
        parts.extend(splitter.finish());
        joined(parts)
    }

    fn steps(text: &str) -> Vec<Step> {
        all(text)
            .into_iter()
            .filter_map(|part| match part {
                Part::Do(step) => Some(step),
                Part::Words(_) => None,
            })
            .collect()
    }

    fn words(text: &str) -> String {
        all(text)
            .into_iter()
            .filter_map(|part| match part {
                Part::Words(words) => Some(words),
                Part::Do(_) => None,
            })
            .collect()
    }

    #[test]
    fn what_the_application_itself_does_is_a_step_with_no_screen_too() {
        let said = "I will.\n/aside\n/remember \"I use Firefox\"\n/forget everything\n/setting speed slower\n/setting private \"+My bank\"\n/settings\n/resume \"yesterday's\"\n/clear";
        let own = [
            Own::Aside,
            Own::Remember("I use Firefox".into()),
            Own::Forget("everything".into()),
            Own::Setting("speed".into(), "slower".into()),
            Own::Setting("private".into(), "+My bank".into()),
            Own::Setting(String::new(), String::new()),
            Own::Resume("yesterday's".into()),
        ]
        .map(Step::Own);
        assert_eq!(steps(said), [&own[..], &[Step::Clear]].concat());
        // Told of no screen, what it writes about one of its steps is words.
        for piece in [1, 7, 400] {
            let mut splitter = Splitter::of(false);
            let letters: Vec<char> = said.chars().collect();
            let mut parts: Vec<Part> = letters.chunks(piece).flat_map(|piece| splitter.push(&piece.iter().collect::<String>())).collect();
            parts.extend(splitter.finish());
            let (steps, words): (Vec<Part>, Vec<Part>) = joined(parts).into_iter().partition(|part| matches!(part, Part::Do(_)));
            assert_eq!(steps, own.clone().map(Part::Do));
            let words: String = words.iter().map(|part| if let Part::Words(words) = part { words.as_str() } else { "" }).collect();
            assert!(words.starts_with("I will.") && words.trim_end().ends_with("/clear"), "{words}");
        }
    }

    #[test]
    fn steps_are_told_from_the_words() {
        let said = "Sure, opening it.\n\n/open Notepad\n/type \"Hello\\nyou\"\nThere you are.\n/done";
        assert_eq!(
            steps(said),
            [
                Step::Open("Notepad".into()),
                Step::Type("Hello\nyou".into()),
                Step::Done
            ]
        );
        assert_eq!(
            words(said).split_whitespace().collect::<Vec<_>>().join(" "),
            "Sure, opening it. There you are."
        );
    }

    #[test]
    fn whatever_the_pieces_the_parts_are_the_same() {
        let said = "Opening it. /open \"Google Chrome\"\nIn /usr/bin and/or here, or /home.\n  `/click #3 double`\n/scroll down 3\n/key ctrl+l enter*2\n```\n/click #1\n```\nDone /then.";
        let whole = all(said);
        for size in 1..9 {
            let letters: Vec<char> = said.chars().collect();
            let mut splitter = Splitter::default();
            let mut parts = Vec::new();
            for piece in letters.chunks(size) {
                parts.extend(splitter.push(&piece.iter().collect::<String>()));
            }
            parts.extend(splitter.finish());
            assert_eq!(joined(parts), whole, "by {size}");
        }
        assert_eq!(steps(said).len(), 4);
        assert!(words(said).contains("/usr/bin and/or here, or /home."));
        assert!(words(said).contains("```\n/click #1\n```"));
        assert!(words(said).contains("Done /then."));
    }

    #[test]
    fn words_are_given_on_before_their_line_is_whole() {
        let mut splitter = Splitter::default();
        assert_eq!(
            splitter.push("Sure, I am"),
            [Part::Words("Sure, I am".into())]
        );
        assert_eq!(splitter.push(" on it"), [Part::Words(" on it".into())]);
        assert_eq!(splitter.push(".\n/cl"), [Part::Words(".\n".into())]);
        assert_eq!(splitter.push("ick #4"), []);
        assert!(matches!(
            splitter.push("\n").last(),
            Some(Part::Do(Step::Click {
                at: Target::Element(4),
                ..
            }))
        ));
    }

    #[test]
    fn every_step_is_read() {
        let one = |line: &str| steps(line).pop().expect(line);
        assert_eq!(
            one("/click 640,400 right ctrl+shift"),
            Step::Click {
                at: Target::Place(640., 400.),
                button: Button::Right,
                times: 1,
                held: vec![Modifier::Control, Modifier::Shift],
            }
        );
        assert_eq!(
            one("/drag #3 to 10,20"),
            Step::Drag(Target::Element(3), Target::Place(10., 20.))
        );
        assert_eq!(
            one("/scroll #7 up 12"),
            Step::Scroll {
                at: Some(Target::Element(7)),
                way: Way::Up,
                by: 12
            }
        );
        assert_eq!(
            one(r#"/set #2 "C:\Users\new "quoted" one""#),
            Step::Set(Target::Element(2), "C:\\Users\new \"quoted\" one".into())
        );
        assert_eq!(one("/type no quotes at all"), Step::Type("no quotes at all".into()));
        assert_eq!(one("/wait 2"), Step::Wait(Duration::from_secs(2)));
        assert_eq!(one("/wait 300"), Step::Wait(Duration::from_millis(300)));
        assert_eq!(one("/look"), Step::Look(Look::Again));
        assert_eq!(one("/look 2"), Step::Look(Look::Screen(2)));
        assert_eq!(
            one("/look 10,20 300,400"),
            Step::Look(Look::Closer((10., 20.), (300., 400.)))
        );
        assert_eq!(
            one("/circle #4 \"Here\" red"),
            Step::Draw {
                what: Drawn::Circle,
                at: Target::Element(4),
                text: "Here".into(),
                color: Color::Red
            }
        );
        assert_eq!(
            one("/note \"Three steps\" #5 blue"),
            Step::Note {
                text: "Three steps".into(),
                at: Some(Target::Element(5)),
                color: Color::Blue
            }
        );
        assert_eq!(
            one("/draw 1,2 3,4 5,6 green"),
            Step::Path(vec![(1., 2.), (3., 4.), (5., 6.)], Color::Green)
        );
        assert_eq!(
            one("/close \"Untitled\""),
            Step::Window(Handling::Close, Some("Untitled".into()))
        );
        assert_eq!(one("/close"), Step::Window(Handling::Close, None));
        assert_eq!(
            one(r#"/behind "Registration" "Filling in the form" "Milo Arden, "Milo" for short.\nDoctor: Oka""#),
            Step::Own(Own::Behind {
                window: "Registration".into(),
                name: "Filling in the form".into(),
                task: "Milo Arden, \"Milo\" for short.\nDoctor: Oka".into(),
            })
        );
        assert_eq!(one("/end \"Call Lina\""), Step::Own(Own::End("Call Lina".into())));
        let lesson = |text: &str, far, name: Option<&str>| Lesson { text: text.into(), far, name: name.map(Into::into) };
        assert_eq!(
            one(r#"/teach #12 "Click "Share" at the top" 1/4 "Share the album""#),
            Step::Teach(Some(Target::Element(12)), lesson("Click \"Share\" at the top", Some((1, 4)), Some("Share the album")))
        );
        assert_eq!(
            one(r#"/teach 200,40 "Click here" 2/4"#),
            Step::Teach(Some(Target::Place(200., 40.)), lesson("Click here", Some((2, 4)), None))
        );
        assert_eq!(one(r#"/teach "Press "Ctrl+S"""#), Step::Teach(None, lesson("Press \"Ctrl+S\"", None, None)));
        assert!(matches!(one("/teach #12"), Step::Wrong(..)));
        let window = |sign| Awaited::Window("Export (2)".into(), sign);
        assert_eq!(
            one(r#"/when "Export (2)" has "100 %" "The export is over""#),
            Step::Own(Own::When(window(Sign::Has("100 %".into())), Once::Say("The export is over".into())))
        );
        assert_eq!(
            one(r#"/when "Export (2)" lacks "Exporting" "The export is over""#),
            Step::Own(Own::When(window(Sign::Lacks("Exporting".into())), Once::Say("The export is over".into())))
        );
        assert_eq!(one(r#"/when "Export (2)" closes "It is closed""#), Step::Own(Own::When(window(Sign::Closes), Once::Say("It is closed".into()))));
        assert_eq!(one(r#"/when "Export (2)" still "It is over""#), Step::Own(Own::When(window(Sign::Still), Once::Say("It is over".into()))));
        // It goes on by itself, whatever it waits for.
        let goes = |task: &str| Once::Go(task.into());
        assert_eq!(
            one(r#"/when "Export (2)" has "100 %" then "send it to Léa""#),
            Step::Own(Own::When(window(Sign::Has("100 %".into())), goes("send it to Léa")))
        );
        assert_eq!(
            one(r#"/when "Export (2)" still then "read \"what then\" it says""#),
            Step::Own(Own::When(window(Sign::Still), goes("read \"what then\" it says")))
        );
        assert_eq!(
            one(r#"/when file "C:\films\new.mp4" then "play it""#),
            Step::Own(Own::When(Awaited::File("C:\\films\\new.mp4".into()), goes("play it")))
        );
        assert_eq!(one(r#"/remind 30s then "see whether it answered""#), Step::Own(Own::Remind("30s".into(), goes("see whether it answered"))));
        // It is a word like any other in what they are told.
        assert_eq!(
            one(r#"/remind 20m "Call Lina then Ada""#),
            Step::Own(Own::Remind("20m".into(), Once::Say("Call Lina then Ada".into())))
        );
        // What to say goes without saying.
        assert_eq!(one(r#"/when "Export (2)" closes"#), Step::Own(Own::When(window(Sign::Closes), Once::Say(String::new()))));
        assert_eq!(one(r#"/when "Export (2)" has "100 %""#), Step::Own(Own::When(window(Sign::Has("100 %".into())), Once::Say(String::new()))));
        assert_eq!(one("/when program \"ffmpeg\""), Step::Own(Own::When(Awaited::Program("ffmpeg".into()), Once::Say(String::new()))));
        assert_eq!(
            one(r#"/when file "C:\films\new.mp4" "The film is there""#),
            Step::Own(Own::When(Awaited::File("C:\\films\\new.mp4".into()), Once::Say("The film is there".into())))
        );
        assert_eq!(
            one(r#"/when program "ffmpeg" "It is over""#),
            Step::Own(Own::When(Awaited::Program("ffmpeg".into()), Once::Say("It is over".into())))
        );
        assert_eq!(one(r#"/remind Tomorrow 9:00 "Call "Lina"""#), Step::Own(Own::Remind("tomorrow 9:00".into(), Once::Say("Call \"Lina\"".into()))));
        for wrong in ["/when \"Export\" \"It is over\"", "/when \"Export\" has", "/remind \"Call Lina\""] {
            assert!(matches!(one(wrong), Step::Wrong(..)), "{wrong}");
        }
        assert!(matches!(one("/key ctrl+s enter"), Step::Keys(keys) if keys.len() == 2));
    }

    #[test]
    fn a_step_that_can_t_be_read_is_told_and_not_guessed() {
        for line in [
            "/click",
            "/click the button",
            "/type \"never closed",
            "/key hyper+q",
            "/drag #3",
            "/draw 1,2",
            "/front",
            "/behind \"Registration\"",
            "/behind the form \"Filling it in\" \"Milo\"",
            "/behind \"Registration\" \"\" \"Milo\"",
            "/end",
        ] {
            assert!(
                matches!(steps(line).as_slice(), [Step::Wrong(told, _)] if told == line),
                "{line}: {:?}",
                steps(line)
            );
        }
        // Words that name one aren't one.
        assert_eq!(steps("You can write /click to press a button."), []);
        assert_eq!(steps("/clicks are fun"), []);
        assert_eq!(steps("/etc/hosts"), []);
    }
}
