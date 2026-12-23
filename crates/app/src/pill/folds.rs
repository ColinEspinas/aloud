//! What is in the one card, from top to bottom: a line that comes makes its
//! room, one that goes gives it back, and all of them move with the edge of
//! the card, none by a jump.

use super::one::{Key, Part};
use crate::motion::{How, Value};
use std::time::{Duration, Instant};

/// How long before what comes among others is seen: its room is made first.
const FIRST: Duration = Duration::from_millis(70);

pub struct Fold {
    pub part: Part,
    /// How high it is, once it was measured.
    high: Option<Value>,
    shown: Value,
    /// It was there as the card opened: it comes with it.
    anew: bool,
    pub gone: bool,
}

impl Fold {
    /// How high it is now, and how much of it is there.
    pub fn now(&mut self, now: Instant) -> (f32, f32) {
        let high = self.high.as_mut().map_or(0., |high| high.value(now).max(0.));
        (high, self.shown.value(now))
    }
}

#[derive(Default)]
pub struct Folds(pub Vec<Fold>);

impl Folds {
    /// Takes in what there is, as the card opens when it is `anew`.
    pub fn holds(&mut self, parts: Vec<Part>, anew: bool, now: Instant) {
        if anew {
            self.0.clear();
        }
        self.0.retain_mut(|fold| {
            let (high, shown) = fold.now(now);
            !(fold.gone && high < 0.5 && shown <= 0.01)
        });
        let mut old = std::mem::take(&mut self.0);
        // What goes stays after what it was after.
        let mut gone: Vec<(Option<Key>, Fold)> = Vec::new();
        let mut after = None;
        let mut here = Vec::new();
        for mut fold in old.drain(..) {
            let key = fold.part.key();
            if parts.iter().any(|part| part.key() == key) {
                after = Some(key);
                here.push(fold);
            } else {
                if !fold.gone {
                    fold.gone = true;
                    fold.shown.go(0., How::HIDE, now);
                }
                gone.push((after.clone(), fold));
            }
        }
        let mut takes = |after: Option<&Key>, into: &mut Vec<Fold>| {
            let mut at = 0;
            while at < gone.len() {
                if gone[at].0.as_ref() == after {
                    into.push(gone.remove(at).1);
                } else {
                    at += 1;
                }
            }
        };
        takes(None, &mut self.0);
        for part in parts {
            let key = part.key();
            let fold = match here.iter().position(|fold| fold.part.key() == key) {
                Some(at) => {
                    let mut fold = here.remove(at);
                    if std::mem::take(&mut fold.gone) {
                        fold.shown.go(1., How::SHOW, now);
                    }
                    Fold { part, ..fold }
                }
                None => {
                    let mut shown = Value::new(if anew { 1. } else { 0. });
                    shown.go_after(FIRST, 1., How::SHOW, now);
                    Fold { part, high: None, shown, anew, gone: false }
                }
            };
            self.0.push(fold);
            takes(Some(&key), &mut self.0);
        }
    }

    /// Takes in how high each wants to be, in their order, and how high they
    /// are together once nothing moves any more.
    pub fn measured(&mut self, high: &[f32], still: bool, now: Instant) -> f32 {
        let mut all = 0.;
        for (fold, high) in self.0.iter_mut().zip(high) {
            let to = if fold.gone { 0. } else { *high };
            all += to;
            match &mut fold.high {
                Some(value) if !still => value.go(to, How::ROOM, now),
                None if !still && !fold.anew => {
                    let mut value = Value::new(0.);
                    value.go(to, How::ROOM, now);
                    fold.high = Some(value);
                }
                _ => fold.high = Some(Value::new(to)),
            }
        }
        all
    }

    pub fn moves(&self) -> bool {
        self.0.iter().any(|fold| fold.gone || fold.shown.moves() || fold.high.is_some_and(|high| high.moves()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pill::one::Title;

    fn titles(all: &[Title]) -> Vec<Part> {
        all.iter().map(|title| Part::Title(*title)).collect()
    }

    #[test]
    fn a_line_that_comes_makes_its_room_and_one_that_goes_gives_it_back() {
        let start = Instant::now();
        let later = |millis| start + Duration::from_millis(millis);
        let mut folds = Folds::default();
        folds.holds(titles(&[Title::UnderWay]), true, start);
        // With the card, it is there at once.
        assert_eq!(folds.measured(&[30.], false, start), 30.);
        assert_eq!(folds.0[0].now(start), (30., 1.));
        folds.holds(titles(&[Title::UnderWay, Title::Earlier]), false, later(500));
        assert_eq!(folds.measured(&[30., 40.], false, later(500)), 70.);
        assert_eq!(folds.0[1].now(later(500)), (0., 0.));
        assert_eq!(folds.0[1].now(later(1500)), (40., 1.));
        // The first goes: it stays first until it is gone.
        folds.holds(titles(&[Title::Earlier]), false, later(1500));
        assert_eq!(folds.measured(&[30., 40.], false, later(1500)), 40.);
        assert_eq!((folds.0.len(), folds.0[0].now(later(1500)).0), (2, 30.));
        assert!(folds.0[0].gone && !folds.0[1].gone && folds.moves());
        folds.holds(titles(&[Title::Earlier]), false, later(3000));
        assert_eq!(folds.0.len(), 1);
        // It comes back on its way out: it is the same one.
        folds.holds(titles(&[]), false, later(3000));
        folds.measured(&[40.], false, later(3000));
        folds.holds(titles(&[Title::Earlier]), false, later(3050));
        assert!(folds.0.len() == 1 && !folds.0[0].gone && folds.0[0].now(later(3050)).0 > 10.);
    }

    #[test]
    fn with_less_motion_they_are_where_they_will_be_at_once() {
        let start = Instant::now();
        let mut folds = Folds::default();
        folds.holds(titles(&[Title::UnderWay]), true, start);
        folds.measured(&[30.], true, start);
        folds.holds(titles(&[Title::Earlier]), false, start);
        assert_eq!(folds.measured(&[30., 40.], true, start), 40.);
        let high: Vec<f32> = folds.0.iter_mut().map(|fold| fold.now(start).0).collect();
        assert_eq!(high, [0., 40.]);
    }

    #[test]
    fn together_they_are_as_high_as_the_card_at_each_instant() {
        let start = Instant::now();
        let later = |millis| start + Duration::from_millis(millis);
        let mut folds = Folds::default();
        let mut card = Value::new(0.);
        let mut goes = |folds: &mut Folds, titles: Vec<Part>, high: &[f32], anew, at| {
            folds.holds(titles, anew, at);
            let all = folds.measured(high, false, at);
            if anew { card.set(all) } else { card.go(all, How::ROOM, at) }
            card
        };
        goes(&mut folds, titles(&[Title::UnderWay]), &[60.], true, start);
        goes(&mut folds, titles(&[Title::UnderWay, Title::Earlier]), &[60., 90.], false, later(20));
        // In the middle of that, one goes and the other grows.
        let mut card = goes(&mut folds, titles(&[Title::Earlier]), &[60., 120.], false, later(120));
        for after in (120..1200).step_by(8) {
            let all: f32 = folds.0.iter_mut().map(|fold| fold.now(later(after)).0).sum();
            // Never below nothing, where a spring may go for an instant.
            assert!((all - card.value(later(after))).abs() < 0.6, "{after}: {all}");
        }
    }
}
