//! The buttons at the end of the bar, or alone in it: those that stay slide
//! to their new place, the others pop in one after the other, from the end:
//! there is room there first, as the bar widens.

use super::show::End;
use crate::motion::{How, Value};
use std::time::{Duration, Instant};

/// Between two buttons, and the time between one and the next.
const BETWEEN: f32 = 2.;
const APART: Duration = Duration::from_millis(34);
const FIRST: Duration = Duration::from_millis(70);

pub struct Slot {
    pub end: End,
    pub gone: bool,
    /// How wide it is, once it was measured.
    wide: Option<f32>,
    /// From the end of the row to its own.
    at: Value,
    shown: Value,
    grown: Value,
}

impl Slot {
    /// How much of it is there, and how large it is.
    pub fn now(&mut self, now: Instant) -> (f32, f32) {
        (self.shown.value(now), self.grown.value(now))
    }

    pub fn is_settled(&self) -> bool {
        !self.grown.moves()
    }

    /// From the end of the row to its beginning.
    pub fn reach(&mut self, now: Instant) -> f32 {
        self.at.value(now) + self.wide.unwrap_or(0.)
    }
}

#[derive(Default)]
pub struct Row {
    pub slots: Vec<Slot>,
}

impl Row {
    /// Takes in which ones there are.
    pub fn holds(&mut self, ends: &[End], still: bool, now: Instant) {
        self.slots
            .retain_mut(|slot| !(slot.gone && slot.shown.value(now) <= 0.01));
        for slot in &mut self.slots {
            if !slot.gone && !ends.contains(&slot.end) {
                slot.gone = true;
                slot.shown.go(0., How::HIDE, now);
                if !still {
                    slot.grown.go(0.8, How::HIDE, now);
                }
            }
        }
        let mut gone: Vec<Slot> = Vec::new();
        let mut here: Vec<Slot> = Vec::new();
        for slot in self.slots.drain(..) {
            if slot.gone {
                gone.push(slot)
            } else {
                here.push(slot)
            }
        }
        let mut fresh = ends
            .iter()
            .filter(|end| here.iter().all(|slot| slot.end != **end))
            .count() as u32;
        for end in ends {
            if let Some(at) = here.iter().position(|slot| slot.end == *end) {
                let slot = here.remove(at);
                self.slots.push(slot);
                continue;
            }
            fresh -= 1;
            let wait = FIRST + APART * fresh;
            let mut slot = Slot {
                end: *end,
                gone: false,
                wide: None,
                at: Value::new(0.),
                shown: Value::new(0.),
                grown: Value::new(if still { 1. } else { 0.7 }),
            };
            slot.shown.go_after(wait, 1., How::SHOW, now);
            slot.grown.go_after(wait, 1., How::POP, now);
            self.slots.push(slot);
        }
        self.slots.extend(gone);
    }

    /// Takes in how wide each is, in the order of the slots, and how wide
    /// they are together.
    pub fn measured(&mut self, wide: &[f32], still: bool, now: Instant) -> f32 {
        let mut from_end = 0.;
        let count = self.slots.iter().filter(|slot| !slot.gone).count();
        for (at, (slot, wide)) in self.slots.iter_mut().zip(wide).enumerate().rev() {
            if slot.gone {
                continue;
            }
            if slot.wide.is_none() || still {
                slot.at.set(from_end);
            } else {
                slot.at.go(from_end, How::WORD_MOVE, now);
            }
            slot.wide = Some(*wide);
            from_end += wide + if at > 0 && count > 1 { BETWEEN } else { 0. };
        }
        from_end
    }

    pub fn moves(&self) -> bool {
        self.slots
            .iter()
            .any(|slot| slot.gone || [slot.at, slot.shown, slot.grown].iter().any(Value::moves))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_button_that_stays_slides_as_others_come() {
        let start = Instant::now();
        let later = |millis: u64| start + Duration::from_millis(millis);
        let mut row = Row::default();
        row.holds(&[End::Stop], false, start);
        assert_eq!(row.measured(&[28.], false, start), 28.);
        row.holds(&[End::Stop, End::Settings, End::Hide], false, later(900));
        assert_eq!(row.measured(&[28., 28., 28.], false, later(900)), 88.);
        assert_eq!(row.slots[0].reach(later(900)), 28.);
        assert!((row.slots[0].reach(later(1900)) - 88.).abs() < 0.01);
        // The others came one after the other.
        let mut again = Row::default();
        again.holds(&[End::Settings, End::Hide], false, start);
        assert!(again.slots[1].now(later(120)).0 > again.slots[0].now(later(120)).0);
    }

    #[test]
    fn what_goes_stays_where_it_was_until_it_is_gone() {
        let start = Instant::now();
        let later = |millis: u64| start + Duration::from_millis(millis);
        let mut row = Row::default();
        row.holds(&[End::Stop], false, start);
        row.measured(&[28.], false, start);
        row.holds(&[], false, later(900));
        assert_eq!(row.measured(&[28.], false, later(900)), 0.);
        assert_eq!((row.slots.len(), row.slots[0].reach(later(950))), (1, 28.));
        assert!(row.moves());
        row.holds(&[], false, later(1100));
        assert!(row.slots.is_empty());
    }
}
