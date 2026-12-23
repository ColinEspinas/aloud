//! The lines of `said.txt`:
//!
//! ```text
//! 2026-12-23 11:46:05  You: Go through the invoices of May
//! 2026-12-23 11:46:09  Aloud: There are twelve.
//!     The last one is from the 28th.
//! ```
//!
//! In the time of this computer. A line that goes on under itself is set in.

use jiff::{Zoned, civil::DateTime, tz::TimeZone};
use std::{fmt::Write as _, time::SystemTime};

/// Who said something.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Who {
    User,
    /// The agent.
    Aloud,
    /// Someone else, by their name, or what stands for it.
    Other(String),
}

/// What someone said, once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Said {
    pub at: SystemTime,
    pub who: Who,
    pub text: String,
}

const USER: &str = "You";
const ALOUD: &str = "Aloud";
const WHEN: &str = "%Y-%m-%d %H:%M:%S";
/// How many letters that takes.
const LONG: usize = 19;
const SET_IN: &str = "    ";

/// `said`, as it is written.
pub fn write(said: &Said) -> String {
    let who = match &said.who {
        Who::User => USER.into(),
        Who::Aloud => ALOUD.into(),
        // What ends a name isn't in one.
        Who::Other(name) => name.replace([':', '\n', '\r'], " "),
    };
    let when = Zoned::try_from(said.at).map(|at| at.strftime(WHEN).to_string()).unwrap_or_default();
    let mut lines = said.text.trim().lines();
    let mut line = format!("{when}  {}: {}\n", who.trim(), lines.next().unwrap_or_default().trim_end());
    for more in lines {
        let _ = writeln!(line, "{SET_IN}{}", more.trim_end());
    }
    line
}

/// What was said, in a file that may be cut in the middle, or changed by hand.
pub fn read(text: &[u8]) -> Vec<Said> {
    let zone = TimeZone::system();
    let mut all: Vec<Said> = Vec::new();
    for line in String::from_utf8_lossy(text).lines() {
        if let Some(said) = one(line, &zone) {
            all.push(said);
        } else if let Some(last) = all.last_mut() {
            last.text.push('\n');
            last.text.push_str(line.strip_prefix(SET_IN).unwrap_or(line));
        }
    }
    for said in &mut all {
        said.text.truncate(said.text.trim_end().len());
    }
    all.retain(|said| !said.text.is_empty());
    all
}

fn one(line: &str, zone: &TimeZone) -> Option<Said> {
    let (when, rest) = line.split_at_checked(LONG)?;
    let when = DateTime::strptime(WHEN, when).ok()?;
    let (who, text) = rest.strip_prefix("  ")?.split_once(':')?;
    let who = match who {
        USER => Who::User,
        ALOUD => Who::Aloud,
        name => Who::Other(name.into()),
    };
    let at = when.to_zoned(zone.clone()).ok()?.into();
    Some(Said { at, who, text: text.trim_start().into() })
}
