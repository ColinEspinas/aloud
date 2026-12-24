//! What an agent does that nobody sees: how long it has given no sign for, and
//! what it left to go on by itself.

use serde_json::Value;
use std::time::{Duration, Instant, SystemTime};

/// How long an agent takes to give a sign before it is worth a line in the
/// log.
const SLOW: Duration = Duration::from_secs(5);
/// How long Claude lets a command go on by itself, at most, unless it asks for
/// more.
const LASTS: Duration = Duration::from_secs(30 * 60);

/// Since when an agent owes a sign that it is there.
///
/// One whose connection died, as while the computer slept, says nothing of it
/// and waits for minutes for an answer that can't come. Cut off and asked
/// something else, it waits as much again: what it owed before is counted.
#[derive(Debug, Default)]
pub struct Quiet {
    since: Option<Instant>,
    /// How long it owed one for, before it was cut off.
    before: Duration,
}

impl Quiet {
    /// It has something to answer.
    pub fn owes(&mut self, now: Instant) {
        self.since.get_or_insert(now);
    }

    /// It gave a sign: how long it took, when that was long.
    pub fn sign(&mut self, now: Instant) -> Option<Duration> {
        let lasted = self.lasts(now);
        *self = Self::default();
        lasted.filter(|lasted| *lasted >= SLOW)
    }

    /// It is asked nothing any more: how long it had given none for.
    pub fn cut(&mut self, now: Instant) -> Option<Duration> {
        let lasted = self.lasts(now);
        self.before = lasted.unwrap_or(self.before);
        self.since = None;
        lasted
    }

    /// How long it has owed one for. `None` when it owes none.
    pub fn lasts(&self, now: Instant) -> Option<Duration> {
        Some(self.before + now.saturating_duration_since(self.since?))
    }
}

/// What an agent left to go on by itself: commands, and others that it sent.
#[derive(Debug, Default)]
pub struct Behind(Vec<Left>);

#[derive(Debug)]
struct Left {
    /// The session of one it sent. A command has none.
    session: Option<String>,
    began: SystemTime,
    /// The requests it waits for an answer to.
    asks: Vec<Value>,
}

impl Behind {
    /// A command goes on.
    pub fn begins(&mut self, now: SystemTime) {
        self.0.push(Left { session: None, began: now, asks: Vec::new() });
    }

    /// The oldest command is over: which one is isn't told.
    pub fn ends(&mut self) {
        self.drops(None);
    }

    /// One it sent works, in `session`. Whether that is new.
    pub fn sends(&mut self, session: &str, now: SystemTime) -> bool {
        let new = !self.knows(session);
        if new {
            self.0.push(Left { session: Some(session.into()), began: now, asks: Vec::new() });
        }
        new
    }

    /// The one it sent in `session` is done.
    pub fn returns(&mut self, session: &str) {
        self.drops(Some(session));
    }

    fn drops(&mut self, session: Option<&str>) {
        if let Some(at) = self.0.iter().position(|left| left.session.as_deref() == session) {
            self.0.remove(at);
        }
    }

    pub fn knows(&self, session: &str) -> bool {
        self.0.iter().any(|left| left.session.as_deref() == Some(session))
    }

    /// The one in `session` waits for the answer to the request `id`.
    pub fn asks(&mut self, session: &str, id: Value) {
        if let Some(left) = self.0.iter_mut().find(|left| left.session.as_deref() == Some(session)) {
            left.asks.push(id);
        }
    }

    pub fn waits_for(&self, id: &Value) -> bool {
        self.0.iter().any(|left| left.asks.contains(id))
    }

    /// The request `id` is answered. Whether one of them waited for it.
    pub fn answered(&mut self, id: &Value) -> bool {
        let waited = self.waits_for(id);
        self.0.iter_mut().for_each(|left| left.asks.retain(|one| one != id));
        waited
    }

    /// Whether something goes on. A command whose end was never told has one
    /// all the same.
    pub fn goes(&self, now: SystemTime) -> bool {
        self.goes_since(SystemTime::UNIX_EPOCH, now)
    }

    /// The same, of what began since `from`.
    pub fn goes_since(&self, from: SystemTime, now: SystemTime) -> bool {
        self.0.iter().any(|left| {
            let lasts = left.session.is_some() || now.duration_since(left.began).is_ok_and(|since| since < LASTS);
            lasts && left.began >= from
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_it_owed_before_it_was_cut_off_is_counted_until_it_gives_a_sign() {
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        let mut quiet = Quiet::default();
        assert_eq!(quiet.lasts(at(0)), None);
        quiet.owes(at(0));
        quiet.owes(at(2));
        assert_eq!(quiet.lasts(at(3)), Some(Duration::from_secs(3)));
        assert_eq!(quiet.cut(at(4)), Some(Duration::from_secs(4)));
        // Nobody waits for it meanwhile.
        assert_eq!(quiet.lasts(at(60)), None);
        quiet.owes(at(60));
        assert_eq!(quiet.lasts(at(63)), Some(Duration::from_secs(7)));
        assert_eq!(quiet.sign(at(63)), Some(Duration::from_secs(7)));
        quiet.owes(at(70));
        assert_eq!(quiet.sign(at(71)), None, "that is nothing");
    }

    #[test]
    fn a_command_whose_end_was_never_told_ends_all_the_same() {
        let start = SystemTime::now();
        let mut behind = Behind::default();
        assert!(!behind.goes(start));
        behind.begins(start);
        behind.begins(start);
        behind.ends();
        assert!(behind.goes(start + Duration::from_secs(60)));
        assert!(!behind.goes(start + LASTS));
        behind.ends();
        behind.ends();
        assert!(!behind.goes(start));
    }

    #[test]
    fn one_it_sent_is_known_until_it_returns_with_what_it_asks() {
        let start = SystemTime::now();
        let later = start + Duration::from_secs(1);
        let mut behind = Behind::default();
        assert!(behind.sends("a", start));
        assert!(!behind.sends("a", later), "it is the same");
        behind.begins(later);
        // A command that ends isn't the one it sent.
        behind.ends();
        assert!(behind.knows("a") && behind.goes(start + LASTS * 3));
        assert!(behind.goes_since(start, later) && !behind.goes_since(later, later));
        behind.asks("a", 7.into());
        behind.asks("b", 8.into());
        assert!(behind.waits_for(&7.into()) && !behind.waits_for(&8.into()));
        assert!(behind.answered(&7.into()) && !behind.answered(&7.into()));
        behind.asks("a", 9.into());
        behind.returns("a");
        assert!(!behind.waits_for(&9.into()) && !behind.goes(later));
    }
}
