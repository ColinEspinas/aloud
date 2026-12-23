//! What the user learns to do themselves, one step after the other, for the
//! engine: it is said and shown, and is over with the turn it is of.

use super::*;
use crate::under_way::{Stands, What};

/// The lesson under way.
pub(super) struct Lesson {
    id: u64,
    /// The first it was given: it doesn't change on the way.
    name: Option<String>,
    far: Option<(usize, usize)>,
    /// Which one the agent said this step is, and how many were done before
    /// it began to count again.
    counted: usize,
    passed: usize,
    /// The step they were last shown, and whether it waits for them.
    step: String,
    waits: bool,
}

impl Running {
    /// The user is shown this step, or it doesn't wait for them any more.
    pub(super) fn teaches(&mut self, step: Option<screen::script::Lesson>) -> Vec<Act> {
        self.talk.teaches(step.is_some());
        let Some(step) = step else {
            if let Some(lesson) = &mut self.lesson {
                lesson.waits = false;
            }
            return Vec::new();
        };
        // It is the user who does something.
        self.next.doing = None;
        self.talk.acts(false);
        let before = self.lesson.take();
        // Shown again once they were answered, it isn't said again.
        let same = before.as_ref().is_some_and(|before| before.step == step.text);
        let (id, name, counted, mut passed) = match before {
            Some(before) => (before.id, before.name, before.counted, before.passed),
            None => (self.another(), None, 0, 0),
        };
        let at = step.far.map_or(counted, |(at, _)| at);
        if at < counted {
            passed += counted;
        }
        self.lesson = Some(Lesson {
            id,
            name: name.or(step.name),
            far: step.far.map(|(at, of)| (at + passed, of + passed)),
            counted: at,
            passed,
            step: step.text.clone(),
            waits: true,
        });
        if same { Vec::new() } else { self.talk.tells(&step.text, true) }
    }

    /// Does the step they are shown for them.
    pub(super) fn does_step(&self, id: u64) {
        if let (Some(doer), Some(lesson)) = (&self.doer, &self.lesson)
            && lesson.id == id
            && lesson.waits
        {
            doer.does_it();
        }
    }

    /// Whether `id` was the lesson, that ends with all that is done for it.
    pub(super) fn ends_lesson(&mut self, id: u64) -> bool {
        let is = self.lesson.as_ref().is_some_and(|lesson| lesson.id == id);
        if is {
            let acts = self.talk.stop();
            self.act(acts);
        }
        is
    }

    pub(super) fn lesson_under_way(&self) -> Option<UnderWay> {
        let Lesson { id, name, far, step, waits, .. } = self.lesson.as_ref()?;
        Some(UnderWay {
            id: *id,
            what: What::Lesson,
            name: name.clone().unwrap_or_else(|| self.words().pick("Step by step", "Pas à pas").into()),
            now: if *waits { step.clone() } else { String::new() },
            far: *far,
            stands: Stands::Goes,
        })
    }
}
