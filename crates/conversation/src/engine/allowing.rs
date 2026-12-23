//! What the user has to let the application do on the systems that ask them.
//!
//! - The microphone is asked for at the first start, and nothing else. Who
//!   says no writes instead, until they press the microphone.
//! - The rest is asked for by the steps that can't be done without it (see
//!   [`doer`]). The system only lets the screen be seen from the next start:
//!   what they had asked for is written down before, and gone on with then.

use super::*;
use crate::consent;
use screen::access::{Lets, Need};
use serde::{Deserialize, Serialize};
use std::fs;

/// How old what waited may be: it is gone on with as the application comes
/// back, never as a surprise.
const OLD: Duration = Duration::from_secs(10 * 60);
/// How often it is seen whether the microphone is allowed, and for how long.
const SEEN: Duration = Duration::from_millis(400);
const WAITED: Duration = Duration::from_secs(5 * 60);

/// What the agent is told before what waited.
const SEES_NOW: &str = "The user has just let you see their screen, and the application had to start again for it. What they say below is what you were on, and it waited: go on with it from where you were, with the screen as it is now. Say nothing of the restart.";
/// Why what goes on beside the conversation isn't begun.
pub(super) const WINDOWS_FIRST: &str = "the user hasn't let you use their windows yet: write /look, which asks them, then this again";
pub(super) const NOT_THE_WINDOWS: &str = "the user said no to using their windows";

/// What the user asked for, that waits for the application to start again.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Waiting {
    /// The conversation, by the id the agent gave it.
    pub session: String,
    /// In their words.
    pub said: String,
    /// When it was written down, in seconds.
    at: u64,
}

fn file(home: &Path) -> PathBuf {
    home.join("waiting.json")
}

fn seconds(at: SystemTime) -> u64 {
    at.duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_secs()
}

impl Waiting {
    fn write(&self, home: &Path) -> std::io::Result<()> {
        let file = file(home);
        let partial = file.with_extension("partial");
        fs::write(&partial, serde_json::to_vec(self)?)?;
        fs::rename(partial, file)
    }

    /// Takes what waited in `home`: it is only gone on with once, if `machine`
    /// may see the screen now and it was a moment ago.
    pub fn take(home: &Path, machine: Option<&dyn Machine>, now: SystemTime) -> Option<Self> {
        let kept = fs::read(file(home)).ok()?;
        drops(home);
        let kept: Self = serde_json::from_slice(&kept).ok()?;
        let ago = seconds(now).checked_sub(kept.at);
        if ago.is_none_or(|ago| ago > OLD.as_secs()) {
            log::info!("allowing: what waited is too old to be gone on with");
            return None;
        }
        if machine.is_none_or(|machine| machine.lets(Need::Screen) != Lets::Yes) {
            log::info!("allowing: the screen still can't be seen, nothing is gone on with");
            return None;
        }
        Some(kept)
    }
}

/// Nothing waits any more.
fn drops(home: &Path) {
    let file = file(home);
    if file.exists()
        && let Err(error) = fs::remove_file(file)
    {
        log::warn!("allowing: what waited couldn't be let go of: {error}");
    }
}

/// How it stands with the microphone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Ear {
    #[default]
    Open,
    /// The user is asked, by the application.
    Asked,
    /// By the system, since then. Whether it had been told no before: its
    /// settings are open.
    Awaited(Instant, bool),
    /// They write instead.
    Without,
}

/// Where it is kept that they do.
fn without(home: &Path) -> PathBuf {
    home.join("without.txt")
}
const MICROPHONE: &str = "microphone";

/// Whether the microphone can be opened: macOS asks about it as soon as it is,
/// which is to come after the application's own question.
pub(super) fn may_hear(machine: Option<&dyn Machine>) -> bool {
    machine.is_none_or(|machine| machine.lets(Need::Microphone) == Lets::Yes)
}

impl Running {
    /// The user is asked for the microphone when it isn't allowed, unless they
    /// chose to write.
    pub(super) fn asks_to_hear(&mut self, now: Instant) {
        if may_hear(self.machine.as_deref()) {
            self.keeps_without(false);
            return;
        }
        let writes = fs::read_to_string(without(&self.places.home))
            .is_ok_and(|without| without.lines().any(|line| line == MICROPHONE));
        if writes {
            self.is_written_to();
            return;
        }
        log::info!("allowing: the microphone is asked for");
        self.ear = Ear::Asked;
        let (question, ask) = acting::asked_to_hear(self.words());
        let acts = self.talk.asks_beside(question, ask, false, now);
        self.act(acts);
    }

    /// The user answered whether they can be heard.
    pub(super) fn may_be_heard(&mut self, yes: bool, now: Instant) {
        if yes {
            self.opens_ear(now);
        } else {
            self.keeps_without(true);
            self.writes_instead();
        }
    }

    /// Has the system ask for the microphone.
    pub(super) fn opens_ear(&mut self, now: Instant) {
        let refused = self.lets_hear() == Lets::No;
        if let Some(machine) = &self.machine {
            machine.has_asked(Need::Microphone);
        }
        self.ear = Ear::Awaited(now, refused);
        let text = if refused { acting::switches_on(self.words()) } else { acting::asks_too(self.words()) };
        self.tells(text.into(), None);
    }

    /// The user writes, and is told so.
    fn writes_instead(&mut self) {
        self.is_written_to();
        let text = self.words().pick("You can write to me instead", "Vous pouvez m'écrire à la place");
        self.tells(text.into(), None);
    }

    /// What they say isn't heard: nothing is downloaded for it, and they are
    /// answered as they ask.
    fn is_written_to(&mut self) {
        self.ear = Ear::Without;
        self.mutes(true);
        self.next.by_hand = true;
        self.next.missing = self.missing();
    }

    /// Whether they write for want of a microphone.
    pub(super) fn is_by_hand(&self) -> bool {
        self.ear == Ear::Without
    }

    fn keeps_without(&self, without_it: bool) {
        let file = without(&self.places.home);
        let kept = if without_it {
            fs::write(&file, format!("{MICROPHONE}\n"))
        } else if file.exists() {
            fs::remove_file(&file)
        } else {
            Ok(())
        };
        if let Err(error) = kept {
            log::warn!("allowing: whether they write couldn't be kept: {error}");
        }
    }

    /// How long until the microphone is to be looked at.
    pub(super) fn ear_waits(&self) -> Option<Duration> {
        matches!(self.ear, Ear::Awaited(..)).then_some(SEEN)
    }

    fn lets_hear(&self) -> Lets {
        self.machine.as_ref().map_or(Lets::Yes, |machine| machine.lets(Need::Microphone))
    }

    /// Sees what became of the microphone.
    pub(super) fn notices_ear(&mut self, now: Instant) {
        match self.ear {
            Ear::Open => {}
            // They allowed it in the system since: they press it to talk.
            Ear::Without if self.lets_hear() == Lets::Yes => {
                self.is_heard();
                self.mutes(true);
            }
            Ear::Without => {}
            // They wrote rather than answer: they are asked at the next start.
            Ear::Asked if !self.talk.question().is_some_and(acting::is_to_hear) => self.writes_instead(),
            Ear::Asked => {}
            Ear::Awaited(since, refused) => match self.lets_hear() {
                Lets::Yes => self.is_heard(),
                Lets::No if !refused => {
                    self.keeps_without(true);
                    self.writes_instead();
                }
                _ if now.saturating_duration_since(since) > WAITED => self.writes_instead(),
                // The no of before is forgotten, and the system asks again.
                Lets::NotYet if refused => self.ear = Ear::Awaited(since, false),
                _ => {}
            },
        }
    }

    /// The microphone is allowed: it is opened, and what it takes to
    /// understand them is needed.
    fn is_heard(&mut self) {
        log::info!("allowing: the microphone is allowed");
        self.keeps_without(false);
        self.ear = Ear::Open;
        self.next.by_hand = false;
        if let Some(audio) = &self.audio {
            audio.choose(self.devices());
        }
        self.next.missing = self.missing();
        self.mutes(self.settings.starts_muted);
        self.start_hearing();
    }

    /// Writes down what the user asked for before the application starts again.
    pub(super) fn waits_for_the_screen(&mut self) {
        // Its last words are kept with it.
        self.keep();
        let session = self.session.as_ref().and_then(Session::past).map(|past| past.session);
        let said = self.consent.said().last().cloned();
        let (Some(session), Some(said)) = (session, said) else {
            log::warn!("allowing: nothing says what waits, it won't be gone on with");
            return;
        };
        let waiting = Waiting { session, said, at: seconds(SystemTime::now()) };
        if let Err(error) = waiting.write(&self.places.home) {
            log::warn!("allowing: what waits couldn't be written down: {error}");
        }
    }

    /// It doesn't wait any more.
    pub(super) fn waits_no_more(&self) {
        drops(&self.places.home);
    }

    /// Goes on with what waited, in the conversation it is of.
    pub(super) fn goes_on_with(&mut self, waiting: Waiting, now: Instant) {
        log::info!("allowing: the screen can be seen, what waited is gone on with");
        self.own.is_first(SEES_NOW);
        self.returns = true;
        let acts = self.talk.told(waiting.said, now);
        self.act(acts);
    }

    /// Whether the user lets their windows be used, for what goes on beside the
    /// conversation: why it isn't begun when they don't.
    pub(super) fn may_use_windows(&self) -> Result<(), &'static str> {
        match self.machine.as_ref().map_or(Lets::Yes, |machine| machine.lets(Need::Acting)) {
            Lets::Yes => Ok(()),
            _ if self.refused_windows => Err(NOT_THE_WINDOWS),
            _ => Err(WINDOWS_FIRST),
        }
    }

    /// The user said no: they are told what goes on without it.
    pub(super) fn goes_without(&mut self, without: doer::Without) {
        self.refused_windows |= !matches!(without, doer::Without::Picture);
        let (english, french) = acting::without(without);
        self.answers_with(english, french);
    }

    /// The user answered what the system asks them too.
    pub(super) fn is_allowed(&mut self, yes: bool) {
        let screen = self.question.as_ref().is_some_and(|(_, ask)| consent::is_for_the_screen(ask));
        if screen && yes {
            self.waits_for_the_screen();
        }
    }
}
