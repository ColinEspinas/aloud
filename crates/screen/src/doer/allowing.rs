//! What the user has to let the application do on the systems that ask them.
//!
//! It isn't asked for ahead of time: the first step that can't be done without
//! it has them asked, waits for them to allow it in the system, and is then
//! done. A no holds for the whole conversation, and the agent goes on with
//! what it has.

use super::*;
use crate::view;

/// How often it is seen whether they allowed it, and the same for what another
/// run of the application is asked about.
const SEEN: Duration = Duration::from_millis(if cfg!(test) { 10 } else { 400 });
const ASKED: Duration = Duration::from_millis(if cfg!(test) { 10 } else { 1500 });
/// How long they are waited for: it is a switch to find in the settings of the
/// system, which may want their password.
const WAITED: Duration = Duration::from_secs(if cfg!(test) { 2 } else { 300 });
/// How long the system's own offer to start again is let be answered, before
/// the same is offered here.
const OFFERED: Duration = Duration::from_millis(if cfg!(test) { 60 } else { 12_000 });
/// How long the application takes to end, once it is to start again.
const ENDS_IN: Duration = Duration::from_secs(20);
/// How long a window takes to be in front again.
const COMES_BACK: Duration = Duration::from_millis(200);
/// A window with fewer letters than this says nothing but the names of its
/// buttons: what it shows is a picture.
const SAYS: usize = 40;

/// Why a step isn't done.
const REFUSED: &str = "the user said no to that, and was told that you do without: go on with what you have, and don't ask them again";
const NOT_YET: &str = "the user hasn't allowed it so far: go on with what you have, and say so in a few words";

/// What the agent goes without, once they said no.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Without {
    /// Pressing and typing for them.
    Acting,
    /// Knowing what is in front of them at all.
    Seeing,
    /// The picture: it has the words of the windows.
    Picture,
    /// Writing their own words where their cursor is.
    Writing,
}

/// What the windows say of themselves, for want of a picture that tells a
/// change.
#[derive(PartialEq)]
struct Says {
    front: Option<(isize, String)>,
    elements: Vec<Element>,
    words: Option<Arc<str>>,
}

impl Working {
    /// What the user lets be done of `need`, as far as they said in this
    /// conversation.
    pub(super) fn lets(&self, need: Need) -> Lets {
        if self.refused.contains(&need) { Lets::No } else { self.machine.lets(need) }
    }

    pub(super) fn allowed(&self) -> Allowed {
        Allowed { acting: self.lets(Need::Acting), screen: self.lets(Need::Screen) }
    }

    /// Has the user allow what `step` can't be done without.
    pub(super) fn allows(&mut self, step: &Step, round: u64) -> Result<(), Not> {
        match step {
            Step::Click { .. }
            | Step::Hover(_)
            | Step::Drag(..)
            | Step::Scroll { .. }
            | Step::Type(_)
            | Step::Set(..)
            | Step::Keys(_)
            | Step::Window(..)
            | Step::Teach(..) => self.needs(Need::Acting, Without::Acting, round),
            Step::Read => self.needs(Need::Acting, Without::Seeing, round),
            Step::Look(look) => self.may_look(look, round),
            // Opening something takes no leave, nor does what is drawn.
            _ => Ok(()),
        }
    }

    /// What the windows say is asked for first: it counts at once, and is
    /// enough most often. The picture is, once they said all they have.
    fn may_look(&mut self, look: &Look, round: u64) -> Result<(), Not> {
        let pictures = self.manners.pictures && self.lets(Need::Screen) == Lets::NotYet;
        if matches!(look, Look::Closer(..)) && self.manners.pictures {
            return self.needs(Need::Screen, self.but_the_picture(), round);
        }
        match (self.lets(Need::Acting), self.lets(Need::Screen)) {
            (Lets::NotYet, screen) => {
                self.needs(Need::Acting, Without::Seeing, round)?;
                if pictures && screen == Lets::NotYet && !self.says_something() {
                    self.needs(Need::Screen, Without::Picture, round)?;
                }
                Ok(())
            }
            // After steps, it is to see what came of them.
            (Lets::Yes, Lets::NotYet) if pictures && !self.batch.acted => {
                self.needs(Need::Screen, Without::Picture, round)
            }
            (Lets::No, _) if self.manners.pictures => self.needs(Need::Screen, Without::Seeing, round),
            (Lets::No, _) => failed(REFUSED),
            _ => Ok(()),
        }
    }

    fn but_the_picture(&self) -> Without {
        if self.lets(Need::Acting) == Lets::Yes { Without::Picture } else { Without::Seeing }
    }

    /// Whether there is something to read in the window in front.
    fn says_something(&self) -> bool {
        let Some(front) = self.front() else { return false };
        // What is written in a field may be told by the field alone.
        let fields = self.machine.elements(front.id, front.area).into_iter().filter(|one| one.role == "field");
        let written = fields.map(|field| field.value).chain([self.machine.text(front.id)]);
        written.map(|text| text.trim().chars().take(SAYS).count()).sum::<usize>() >= SAYS
    }

    /// Goes on once the user allowed `need`: at once, most often. They are
    /// asked for it the first time, and told what goes on `without` it if they
    /// say no.
    pub(super) fn needs(&mut self, need: Need, without: Without, round: u64) -> Result<(), Not> {
        match self.lets(need) {
            Lets::Yes => return Ok(()),
            Lets::No => return failed(REFUSED),
            // One no is enough for what they asked.
            Lets::NotYet if self.no => return failed(REFUSED),
            Lets::NotYet => {}
        }
        let front = self.front();
        if !self.agreed_to.contains(&need) {
            let program = front.as_ref().map(|front| harmless(&front.program, 40)).unwrap_or_default();
            match self.asked(Question::Allow(need, program), round) {
                Err(Not::Failed(_)) => return self.goes_without(need, without),
                answered => answered?,
            }
            self.agreed_to.push(need);
        }
        self.tell(Happened::Awaits(Some(need)));
        let allowed = self.waits_for(need, without, round);
        self.tell(Happened::Awaits(None));
        if matches!(allowed, Err(Not::Aside(_) | Not::Stopped)) {
            return allowed;
        }
        self.looked = None;
        // The settings of the system are in front: what the step is for isn't.
        if let Some(front) = front
            && self.lets(Need::Acting) == Lets::Yes
            && self.front().is_none_or(|now| now.id != front.id)
        {
            if let Err(why) = self.machine.handle(front.id, Handling::Front) {
                log::info!("screen: their window couldn't be put back in front: {why}");
            }
            self.wait(COMES_BACK, round)?;
        }
        allowed?;
        log::info!("screen: {need:?} is allowed, the step goes on");
        // It is told of the user's hands from now on.
        if self.watching {
            self.machine.watch(false);
            self.machine.watch(true);
        }
        self.goes_on_after_them(round)
    }

    /// What they pressed to answer isn't in the way of the step.
    fn goes_on_after_them(&mut self, round: u64) -> Result<(), Not> {
        self.answered = Some(Instant::now());
        self.batch.presses = None;
        self.wait_for_the_user(round)
    }

    fn goes_without(&mut self, need: Need, without: Without) -> Result<(), Not> {
        log::info!("screen: {need:?} was refused, for this conversation");
        self.refused.push(need);
        self.no = true;
        self.answered = Some(Instant::now());
        self.batch.presses = None;
        self.tell(Happened::Without(without));
        failed(REFUSED)
    }

    /// Waits for the user to allow `need` in the system.
    fn waits_for(&mut self, need: Need, without: Without, round: u64) -> Result<(), Not> {
        self.machine.has_asked(need);
        self.tell(Happened::Doing(Doing::Allowing(need)));
        let until = Instant::now() + WAITED;
        // Since when it only waits for the application to start again.
        let mut later: Option<Instant> = None;
        loop {
            match self.lets(need) {
                Lets::Yes => return Ok(()),
                Lets::No => return self.goes_without(need, without),
                Lets::NotYet => {}
            }
            if self.aside() {
                return Err(Not::Aside(None));
            }
            if Instant::now() > until {
                self.agreed_to.retain(|other| *other != need);
                return failed(NOT_YET);
            }
            match later {
                None if self.machine.will_let(need) => {
                    log::info!("screen: {need:?} is allowed from the next start");
                    later = Some(Instant::now());
                    self.tell(Happened::Doing(Doing::Reopening));
                }
                // They put the system's own offer off.
                Some(since) if since.elapsed() >= OFFERED => {
                    match self.asked(Question::StartAgain, round) {
                        Err(Not::Failed(_)) => return self.goes_without(need, without),
                        answered => answered?,
                    }
                    self.tell(Happened::StartsAgain);
                    self.wait(ENDS_IN, round)?;
                    return failed(NOT_YET);
                }
                _ => {}
            }
            self.wait(if need == Need::Screen { ASKED } else { SEEN }, round)?;
        }
    }

    /// Whether the picture of the screen tells what changes on it.
    pub(super) fn goes_by_words(&self) -> bool {
        self.lets(Need::Screen) != Lets::Yes
    }

    fn says(&self, area: Area) -> Says {
        let front = self.front();
        Says {
            words: front.as_ref().and_then(|front| view::written(&*self.machine, front.id)),
            elements: front.as_ref().map(|front| view::chosen(self.machine.elements(front.id, area))).unwrap_or_default(),
            front: front.map(|front| (front.id, front.title)),
        }
    }

    /// What [`Working::settle`] does, by what the windows say of themselves:
    /// waits for it to be another than what was last seen, and to stay so.
    /// Whether it is.
    pub(super) fn settles_in_words(&mut self, opened: bool, round: u64) -> Result<bool, Not> {
        let Some((area, before)) = self.view.as_ref().map(|view| {
            let front = view.front.as_ref().map(|front| (front.id, front.title.clone()));
            let elements = view.elements.iter().map(|one| one.element.clone()).collect();
            (view.sight.area, Says { front, elements, words: view.words.clone() })
        }) else {
            return Ok(true);
        };
        let most = if opened { SETTLES * 2 } else { SETTLES };
        // What opens says itself in several times.
        let mut stills = if opened { 3 } else { 1 };
        let start = self.acted.unwrap_or_else(Instant::now);
        self.wait(Duration::from_millis(80).saturating_sub(start.elapsed()), round)?;
        let mut last = self.says(area);
        while start.elapsed() < most {
            self.wait(LASTS, round)?;
            let now = self.says(area);
            if now == last && now != before {
                stills -= 1;
                if stills == 0 {
                    return Ok(true);
                }
            }
            last = now;
        }
        Ok(last != before)
    }
}
