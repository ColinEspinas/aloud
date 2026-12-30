//! Shows the user how to do what they do themselves: where it is, in a few
//! words, one step at a time. The next comes by itself once they did it, and
//! the agent is told when they did something else, to say how to come back.

use super::*;

/// Between two looks at what they do.
const LOOKED: Duration = Duration::from_millis(40);
/// What is pressed a little beside is pressed.
const NEAR: i32 = 8;
/// A press may be the first of two, and what comes of it a moment away.
const PRESSED: Duration = Duration::from_millis(if cfg!(test) { 60 } else { 450 });
/// They are done writing once they wrote nothing for this long, or once they
/// only went where it is written for that long.
const WRITTEN: Duration = Duration::from_millis(if cfg!(test) { 600 } else { 2500 });
const ENTERED: Duration = Duration::from_millis(if cfg!(test) { 1200 } else { 6000 });
/// What is shown may come a moment after the step before, and be out of sight
/// for this long.
const COMES: Duration = Duration::from_millis(if cfg!(test) { 300 } else { 2500 });
const GONE: Duration = Duration::from_millis(if cfg!(test) { 800 } else { 2000 });
/// They are at something else by then.
const LONGEST: Duration = Duration::from_secs(600);

const THEIRS: &str = "the user wants you to do this step for them: do it, then go on with the next";

/// What is shown, and where.
struct Shown {
    mark: Option<u64>,
    area: Option<Area>,
    about: Option<Element>,
    /// How often they had pressed something then, and the pointer.
    presses: u64,
    clicked: u64,
}

impl Working {
    pub(super) fn teach(&mut self, at: Option<Target>, lesson: Lesson, round: u64) -> Result<(), Not> {
        // The one that was set aside for what they said.
        self.puts_down();
        let (area, about) = at.map(|at| self.find(at)).transpose()?.unzip();
        let about = about.flatten();
        if self.batch.acted {
            self.comes(area, about.as_ref(), round)?;
        }
        self.watch(true);
        self.shared.does.store(false, Ordering::SeqCst);
        // Before it is shown: they may be quick.
        let (presses, clicked) = (self.machine.hands().presses, self.machine.clicked().0);
        let mut shown = Shown { mark: None, area, about, presses, clicked };
        if let Some(area) = area {
            self.draw(Shape::Circle(area), lesson.text.clone(), Color::default(), shown.about.clone());
            shown.mark = Some(self.drawn);
            self.lesson = shown.mark;
        }
        self.tell(Happened::Teaches(Some(lesson)));
        let done = self.waits_for_them(&mut shown, round);
        // It is still shown while they are answered.
        if !matches!(done, Err(Not::Aside(_))) {
            self.puts_down();
        }
        self.tell(Happened::Teaches(None));
        // What they pressed was for it, and it goes as they do.
        self.batch.acted = true;
        self.batch.presses = None;
        self.acted = Some(Instant::now());
        self.unsure();
        (self.rounds, self.same) = (0, 0);
        done
    }

    /// What was shown for a step isn't any more.
    pub(super) fn puts_down(&mut self) {
        if let Some(mark) = self.lesson.take() {
            self.drawings.remove(mark);
        }
    }

    /// Waits for what comes of the step before to be there.
    fn comes(&self, area: Option<Area>, about: Option<&Element>, round: u64) -> Result<(), Not> {
        let (Some(area), Some(about)) = (area, about.filter(|about| !about.name.trim().is_empty())) else {
            return Ok(());
        };
        let since = Instant::now();
        while !self.is_at(about, area.middle()) {
            if since.elapsed() > COMES {
                return failed("it isn't there any more: see what there is now");
            }
            self.wait(LOOKED, round)?;
        }
        Ok(())
    }

    /// Whether `about` is what is at `at`.
    fn is_at(&self, about: &Element, at: Point) -> bool {
        self.machine.element_at(at).is_some_and(|there| is(&there, about))
    }

    fn waits_for_them(&mut self, shown: &mut Shown, round: u64) -> Result<(), Not> {
        let since = Instant::now();
        let field = shown.about.as_ref().is_some_and(|about| matches!(about.role, "field" | "number field"));
        // How often they pressed the pointer, and a key.
        let (mut clicks, mut keys) = (0, 0);
        let mut seen = Instant::now();
        // Since when they are where it is written, and last wrote.
        let (mut entered, mut wrote): (Option<Instant>, Option<Instant>) = (None, None);
        let mut has_keyboard = false;
        loop {
            self.wait(LOOKED, round)?;
            if self.aside() {
                return Err(Not::Aside(None));
            }
            if self.shared.does.swap(false, Ordering::SeqCst) {
                return self.does_it(shown, field, round);
            }
            if self.writes_theirs(round) {
                (entered, wrote) = (entered.or(Some(Instant::now())), Some(Instant::now()));
            }
            if let Some(area) = shown.mark.and_then(|mark| self.drawings.area(mark)) {
                (shown.area, seen) = (Some(area), Instant::now());
            } else if shown.mark == Some(self.shared.away.load(Ordering::SeqCst)) {
                // They know where it is.
                seen = Instant::now();
            }
            // The presses first: they count those of the pointer too.
            let presses = self.machine.hands().presses.wrapping_sub(shown.presses);
            let (all, place) = self.machine.clicked();
            let all = all.wrapping_sub(shown.clicked);
            if all != clicks {
                clicks = all;
                if !shown.has(place) && !self.is_known_at(shown, place) {
                    if wrote.is_some() {
                        // They are done here, and went on.
                        return self.lets_them_end(round);
                    }
                    let name = self.machine.element_at(place).map(|there| harmless(&there.name, 40));
                    self.lets_them_end(round)?;
                    return match name.filter(|name| !name.is_empty()) {
                        Some(name) => failed(format!("the user pressed \"{name}\" instead: say how to come back, then /teach this step again")),
                        None => failed("the user pressed elsewhere: say how to come back, then /teach this step again"),
                    };
                }
                if shown.area.is_none() {
                    wrote = Some(Instant::now());
                } else if !field {
                    return self.lets_them_end(round);
                } else {
                    entered = Some(Instant::now());
                }
            }
            if presses.saturating_sub(clicks) > keys {
                keys = presses.saturating_sub(clicks);
                let had = has_keyboard;
                let focused = self.machine.focused();
                has_keyboard = shown.about.as_ref().zip(focused.as_ref()).is_some_and(|(about, there)| is(there, about));
                if shown.area.is_none() || field && (has_keyboard || entered.is_some()) {
                    (entered, wrote) = (entered.or(Some(Instant::now())), Some(Instant::now()));
                } else if !field && had {
                    // Pressed from the keyboard, once they were on it.
                    return self.lets_them_end(round);
                }
            }
            let long = |since: Option<Instant>, time: Duration| since.is_some_and(|since| since.elapsed() >= time);
            if long(wrote, WRITTEN) || wrote.is_none() && long(entered, ENTERED) {
                return self.lets_them_end(round);
            }
            if shown.mark.is_some() && entered.is_none() && seen.elapsed() > GONE {
                return failed("what you showed can't be seen any more: see where they are, say how to come back, then /teach this step again");
            }
            if since.elapsed() > LONGEST {
                return failed("they didn't do it for ten minutes: write only /done");
            }
        }
    }

    /// Whether what they pressed at `place` is what is shown, that went there.
    fn is_known_at(&self, shown: &Shown, place: Point) -> bool {
        shown.about.as_ref().is_some_and(|about| !about.name.trim().is_empty() && self.is_at(about, place))
    }

    /// Waits for them to be done with what they are at, and with what they say.
    fn lets_them_end(&mut self, round: u64) -> Result<(), Not> {
        self.puts_down();
        let (mut presses, mut since) = (self.machine.hands().presses, Instant::now());
        while since.elapsed() < PRESSED || self.shared.held.load(Ordering::SeqCst) && !self.aside() {
            self.wait(LOOKED, round)?;
            let now = self.machine.hands().presses;
            if now != presses {
                (presses, since) = (now, Instant::now());
            }
        }
        Ok(())
    }

    /// Does the step for them, when it is only to press something.
    fn does_it(&mut self, shown: &Shown, field: bool, round: u64) -> Result<(), Not> {
        self.puts_down();
        self.tell(Happened::Teaches(None));
        let (Some(area), Some(about), false) = (shown.area, &shown.about, field) else {
            return failed(THEIRS);
        };
        if !self.is_at(about, area.middle()) {
            return failed(THEIRS);
        }
        // The hand that asked for it leaves by itself.
        self.answered = Some(Instant::now());
        self.batch.presses = None;
        self.wait_for_the_user(round)?;
        match self.click(area, Some(about.clone()), Button::Left, 1, &[], round) {
            Err(Not::Failed(why)) => failed(format!("{THEIRS}. Pressing it didn't do: {why}")),
            done => done,
        }
    }
}

impl Shown {
    /// Whether `place` is on it. Without one, all that they do may be it.
    fn has(&self, place: Point) -> bool {
        self.area.is_none_or(|area| around(area, NEAR).has(place))
    }
}

fn is(one: &Element, other: &Element) -> bool {
    one.role == other.role && one.name == other.name
}
