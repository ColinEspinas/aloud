//! What the bar shows, worked out from what goes on: one thing at a time,
//! what waits for the user first.

use super::{
    approval::Approval,
    setup::{self, Step},
    written,
};
use crate::{
    ball::{Calls, Says, Spot},
    orb::Mood,
    words,
};
use conversation::{
    Settings, Status,
    engine::{Agent, Shown},
    talk::By,
};
use std::time::{Duration, Instant};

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
/// After how long the time it takes to tidy up its memory is told.
const LONG: Duration = Duration::from_secs(3);
/// The most letters of an error that is told on the line.
const SHORT: usize = 46;
/// The last words heard may still change.
const UNSURE: usize = 2;

/// What is at the end of the words, or alone beside the ball.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum End {
    Stop,
    /// Answers said, or written.
    Switch,
    /// A thin line between two groups.
    Between,
    Microphone,
    Settings,
    Hide,
    Retry,
    No,
    Yes,
}

/// What the bar becomes when a line isn't enough.
#[derive(Clone, Debug, PartialEq)]
pub enum Card {
    Approval(Approval),
    Step(Step),
    Told(String),
    Answer(String),
    /// The field to write in.
    Writes,
}

impl Card {
    /// Whether it is the same one, with something new in it.
    pub fn is_as(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Step(one), Self::Step(other)) => one.title == other.title,
            (Self::Answer(_), Self::Answer(_)) | (Self::Writes, Self::Writes) => true,
            _ => self == other,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Show {
    pub mood: Mood,
    pub says: Says,
    /// The words come one by one: room is made ahead of them.
    pub leads: bool,
    /// How long it has been, or how far it is.
    pub since: Option<String>,
    /// The speaker or the two letters, beside the ball.
    pub mark: bool,
    pub ends: Vec<End>,
    pub card: Option<Card>,
}

/// What is looked at.
#[derive(Clone, Copy)]
pub struct Seen<'a> {
    pub shown: &'a Shown,
    pub settings: &'a Settings,
    pub hidden: bool,
    /// The user's pointer is on the bar.
    pub over: bool,
    /// They write.
    pub writing: bool,
    /// The ball is out: what it says is beside it.
    pub out: bool,
}

/// What was, and for how long it still counts.
#[derive(Debug, Default)]
pub struct Past {
    /// How many times the application told something, and the last.
    tellings: usize,
    told: Option<(String, Instant)>,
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
    changed: Option<Instant>,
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
        if notices > self.tellings
            && let Some(last) = view.lines.iter().rfind(|line| line.by == By::Notice)
        {
            self.told = Some((last.text.clone(), now + TOLD));
        }
        self.tellings = notices;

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

        if self
            .writes
            .is_some_and(|writes| writes != seen.settings.writes)
        {
            self.changed = Some(now + CHANGED);
        }
        self.writes = Some(seen.settings.writes);
        self.forgets(now);
    }

    /// What had its time is no longer.
    fn forgets(&mut self, now: Instant) {
        self.told = self.told.take().filter(|(_, until)| now < *until);
        self.said = self.said.take().filter(|(_, until)| now < *until);
        self.pleased = self.pleased.filter(|until| now < *until);
        self.changed = self.changed.filter(|until| now < *until);
    }

    /// The user puts `card` away.
    pub fn puts_away(&mut self, card: &Card) {
        match card {
            Card::Told(_) => self.told = None,
            Card::Answer(answer) => self.read = Some(answer.clone()),
            Card::Step(step) => self.declined = Some(step.title.clone()),
            Card::Approval(_) | Card::Writes => {}
        }
    }

    /// The answer to read, when there is one.
    fn answer(&self, seen: &Seen) -> Option<String> {
        // It is written on the screen itself.
        if seen.settings.writes && crate::native::WRITES_ON_SCREEN {
            return None;
        }
        let silent = seen.settings.writes;
        written::answer(&seen.shown.view.lines, silent)
            .filter(|answer| self.read.as_ref() != Some(answer))
    }

    /// What is missing, and whether nothing goes on until it is there. A
    /// voice that is to come isn't that: another speaks until then.
    fn step(&self, seen: &Seen) -> Option<(Step, bool)> {
        let first = !setup::hears(seen.shown) || seen.shown.agent != Agent::Ready;
        let step = setup::step(seen.shown, seen.settings)
            .map(|step| (step, first))
            .or_else(|| Some((setup::no_sound(seen.shown, seen.settings)?, false)))?;
        (step.1 || self.declined.as_ref() != Some(&step.0.title)).then_some(step)
    }

    /// The card there is, whatever the words.
    fn card(&self, seen: &Seen) -> Option<Card> {
        let status = seen.shown.view.status;
        if seen.writing {
            return Some(Card::Writes);
        }
        if let Some(asked) = Approval::of(seen.shown, seen.settings) {
            return (!asked.is_small()).then_some(Card::Approval(asked));
        }
        if let Some((step, true)) = self.step(seen) {
            return (!is_short(&step)).then_some(Card::Step(step));
        }
        // What the user says is what matters while they say it.
        if status == Status::Hearing {
            return None;
        }
        if let Some((told, _)) = &self.told {
            return Some(Card::Told(told.clone()));
        }
        if seen.out {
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
        let status = shown.view.status;
        match self.step(seen) {
            Some((step, first)) if first || calm(status) => {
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
        if self.pleased.is_some() {
            return Mood::Pleased;
        }
        match status {
            Status::Starting | Status::Thinking => Mood::Thinks,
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
            unsure: 0,
            shimmers: true,
        };
        let status = words::status(view.status, language);
        if let Some(asked) = Approval::of(seen.shown, seen.settings) {
            return (plain(&asked.title), None);
        }
        if let Some((step, true)) = self.step(seen)
            && is_short(&step)
        {
            return (plain(&step.why), None);
        }
        let says = match view.status {
            // The words as they are heard.
            Status::Hearing => match view.lines.last() {
                Some(line) if line.by == By::User => Says {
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
                if self.changed.is_some() {
                    plain(words::answers(seen.settings.writes, language))
                } else if let Some((said, _)) = &self.said {
                    plain(said)
                } else if let Some((step, false)) = self.step(seen) {
                    let far = step.progress.flatten();
                    let far = far.map(|far| format!("{}%", (far * 100.).round()));
                    return (under_way(step.title), far);
                } else if view.status == Status::Muted {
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
        if let Some(asked) = Approval::of(seen.shown, seen.settings) {
            return if asked.is_small() {
                vec![End::No, End::Yes]
            } else {
                Vec::new()
            };
        }
        let mut ends = Vec::new();
        if let Some((step, true)) = self.step(seen)
            && is_short(&step)
        {
            ends.push(End::Retry);
        }
        if seen.over {
            if busy(status) {
                ends.push(End::Stop);
            }
            ends.extend([
                End::Switch,
                End::Between,
                End::Microphone,
                End::Settings,
                End::Hide,
            ]);
            return ends;
        }
        match status {
            Status::Working | Status::Speaking | Status::Yielding if !tidies(seen.shown) => {
                ends.push(End::Stop);
            }
            Status::Thinking if seen.out => ends.push(End::Stop),
            Status::Muted if self.pleased.is_none() => ends.push(End::Microphone),
            _ => {}
        }
        ends
    }

    pub fn shows(&self, seen: &Seen, now: Instant) -> Show {
        let mood = self.mood(seen);
        let card = self.card(seen);
        if card.is_some() {
            return Show {
                mood,
                card,
                ..Show::default()
            };
        }
        let (says, since) = self.words(seen, now);
        let ends = self.ends(seen);
        let quiet = seen.out || says.text.is_empty();
        let mark = !seen.over
            && if seen.out {
                ends.is_empty()
            } else {
                quiet && seen.settings.writes || self.changed.is_some()
            };
        Show {
            mood,
            leads: matches!(seen.shown.view.status, Status::Hearing | Status::Speaking),
            says,
            since: since.filter(|_| !seen.out),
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
                || self.told.is_some()
                || self
                    .step(seen)
                    .is_some_and(|(step, first)| first || step.wrong),
            written,
            pointer: pointer.filter(|_| works),
        }
    }
}

/// Whether what went wrong is told on the line, with its button.
fn is_short(step: &Step) -> bool {
    step.wrong && step.action.is_some() && step.why.chars().count() <= SHORT
}

#[cfg(test)]
mod tests {
    use super::*;
    use agents::Ask;
    use conversation::{Line, View};
    use serde_json::json;
    use speech::{Language, models::Model};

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
            hidden: false,
            over: false,
            writing: false,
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
    fn a_small_question_is_on_the_line_and_a_grave_one_a_card() {
        let mut asks = shown(Status::Asking, Vec::new());
        asks.view.asked = Some((ask(json!({ "question": "Can I send it?" })), false));
        let small = show(&asks);
        assert_eq!(
            (small.card, small.says.text.as_str()),
            (None, "Can I send it?")
        );
        assert_eq!(small.ends, [End::No, End::Yes]);
        for (input, lasting) in [
            (json!({ "question": "Can I delete this for good?" }), false),
            (json!({ "command": "ls" }), false),
            (json!({ "question": "Can I send it?" }), true),
        ] {
            asks.view.asked = Some((ask(input), lasting));
            assert!(matches!(show(&asks).card, Some(Card::Approval(_))));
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
        assert_eq!(card(&past, &all, true), Some(Card::Writes));
        assert!(matches!(card(&past, &all, false), Some(Card::Approval(_))));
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

    #[test]
    fn written_answers_have_their_mark() {
        let start = Instant::now();
        let mut settings = Settings::default();
        let mut past = Past::default();
        let calm = shown(Status::Listening, Vec::new());
        past.follows(&seen(&calm, &settings), start);
        assert!(!past.shows(&seen(&calm, &settings), start).mark);
        settings.writes = true;
        past.follows(&seen(&calm, &settings), start);
        let changed = past.shows(&seen(&calm, &settings), start);
        assert!(changed.mark && changed.says.text == "Answers in writing");
        let later = start + CHANGED;
        past.follows(&seen(&calm, &settings), later);
        let rests = past.shows(&seen(&calm, &settings), later);
        assert!(rests.mark && rests.says.text.is_empty());
        // Under the pointer, it is the switch.
        let over = past.shows(
            &Seen {
                over: true,
                ..seen(&calm, &settings)
            },
            later,
        );
        assert!(!over.mark && over.ends.contains(&End::Switch));
    }

    #[test]
    fn stop_is_there_while_it_works_and_the_rest_under_the_pointer() {
        let settings = Settings::default();
        let past = Past::default();
        let works = shown(Status::Working, Vec::new());
        let ends = |over, out| {
            let seen = Seen {
                over,
                out,
                ..seen(&works, &settings)
            };
            past.shows(&seen, Instant::now()).ends
        };
        assert_eq!(ends(false, false), [End::Stop]);
        assert_eq!(ends(false, true), [End::Stop]);
        assert_eq!(ends(true, false)[0], End::Stop);
        assert!(ends(true, true).contains(&End::Microphone));
        // The microphone is turned on again from where it says it is off.
        assert_eq!(
            show(&shown(Status::Muted, Vec::new())).ends,
            [End::Microphone]
        );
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
