//! Where each word of an answer goes, and how much of it is shown.
//!
//! A word never moves as others come after it: lines are filled from the
//! left, and none is balanced nor filled again.

use super::reading::{Kind, Line, Mark, Word, ends_a_sentence};

/// How large something is written: its letters, and its lines.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hand {
    pub letters: f32,
    pub line: f32,
}

/// What is said, one of a list, and code.
pub const LARGE: Hand = Hand {
    letters: 22.,
    line: 32.,
};
pub const ITEM: Hand = Hand {
    letters: 18.,
    line: 27.,
};
pub const CODE: Hand = Hand {
    letters: 14.,
    line: 21.,
};

/// From the left of a list to its words.
pub const INDENT: f32 = 30.;
/// Around the code, inside its surface.
pub const AROUND_CODE: f32 = 12.;
/// Between two paragraphs, before a list, between two of its lines.
const APART: f32 = 10.;
const BEFORE_LIST: f32 = 6.;
const IN_LIST: f32 = 5.;

/// The lines shown at first.
pub const MOST: usize = 5;
/// The sentence the last of them is in goes on to its end, in this many more
/// at most.
const ENDS_IN: usize = 3;

#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    pub word: Word,
    pub hand: Hand,
    /// Its left, and the top of its line, from the first word.
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub row: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Row {
    pub top: f32,
    pub height: f32,
    pub code: bool,
    /// What a list's line begins with.
    pub mark: Option<Mark>,
}

/// An answer with every word in its place.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Page {
    pub words: Vec<Placed>,
    pub rows: Vec<Row>,
    /// Where each sentence ends, in words, and whether it is whole.
    sentences: Vec<(usize, bool)>,
}

/// How much of a page is shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cut {
    pub words: usize,
    /// The lines there are besides, to be asked for.
    pub left: usize,
}

/// Lays `lines` out in `width`. `measure` tells how wide a word is, and
/// `space` what is between two.
pub fn lay(
    lines: &[Line],
    width: f32,
    measure: &mut dyn FnMut(&Word, Hand) -> f32,
    space: &mut dyn FnMut(Hand) -> f32,
) -> Page {
    let mut page = Page::default();
    let mut bottom = 0.;
    let mut before: Option<Kind> = None;
    for line in lines {
        let (hand, indent, mark) = match line.kind {
            Kind::Text => (LARGE, 0., None),
            Kind::Item(mark) => (ITEM, INDENT, Some(mark)),
            Kind::Code => (CODE, AROUND_CODE, None),
        };
        let code = line.kind == Kind::Code;
        let was_code = before == Some(Kind::Code);
        bottom += match (before, line.kind) {
            (None, Kind::Code) => AROUND_CODE,
            (None, _) | (Some(Kind::Code), Kind::Code) => 0.,
            (Some(Kind::Item(_)), Kind::Item(_)) => IN_LIST,
            (Some(Kind::Text), Kind::Item(_)) => BEFORE_LIST,
            _ => {
                let inside = usize::from(code) + usize::from(was_code);
                APART + AROUND_CODE * inside as f32
            }
        };
        before = Some(line.kind);
        page.rows.push(Row {
            top: bottom,
            height: hand.line,
            code,
            mark,
        });
        let most = if code {
            width - 2. * AROUND_CODE
        } else {
            width
        };
        let mut x = indent;
        for (at, word) in line.words.iter().enumerate() {
            let mut word = word.clone();
            let mut wide = measure(&word, hand);
            if code && wide > most {
                // It has letters of one width.
                let count = word.text.chars().count();
                let fits = (count as f32 * most / wide) as usize;
                word.text = word.text.chars().take(fits.saturating_sub(1)).collect();
                word.text.push('…');
                wide = measure(&word, hand);
            }
            let gap = match (at, word.close, word.glued) {
                (0, ..) | (_, true, _) => 0.,
                (_, _, true) if word.text.starts_with([',', '.']) => 0.,
                // The thin space French has there.
                (_, _, true) => space(hand) * 0.8,
                _ => space(hand),
            };
            if at > 0 && !word.glued && x + gap + wide > most {
                bottom += hand.line;
                page.rows.push(Row {
                    top: bottom,
                    height: hand.line,
                    code,
                    mark: None,
                });
                x = indent;
            } else {
                x += gap;
            }
            let next = line.words.get(at + 1);
            let last = next.is_none();
            let ends = !code && ends_a_sentence(&word) && next.is_none_or(|next| !next.glued);
            page.words.push(Placed {
                word,
                hand,
                x,
                y: bottom,
                width: wide,
                row: page.rows.len() - 1,
            });
            x += wide;
            // Each line of a list is read as one.
            if last || ends && mark.is_none() {
                page.sentences.push((page.words.len(), line.whole || ends));
            }
        }
        bottom += hand.line;
    }
    page
}

impl Page {
    /// How much is shown when about `most` lines are to be, from the word
    /// `from`: up to the end of a sentence. `whole` once nothing is added.
    /// More of it is shown as more comes, and never less.
    pub fn cut(&self, from: usize, most: usize, whole: bool) -> Cut {
        let first = self.words.get(from).map_or(0, |word| word.row);
        // Sentences that begin in the last lines wait for their end.
        let early = first + most.saturating_sub(2);
        let last = first + most;
        let mut words = from;
        let mut begins = 0;
        let mut waits = false;
        for &(end, ended) in &self.sentences {
            let start = std::mem::replace(&mut begins, end);
            if end <= from {
                continue;
            }
            let start = start.max(from);
            let (top, bottom) = (self.words[start].row, self.words[end - 1].row);
            if bottom < last && (ended || top < early) {
                words = end;
                continue;
            }
            if bottom < last {
                waits = true;
            } else if top < early {
                // It was being shown already.
                let rest = &self.words[start..end];
                words = start + rest.partition_point(|word| word.row < last + ENDS_IN);
            }
            break;
        }
        let shown = words
            .checked_sub(1)
            .map_or(0, |last| self.words[last].row + 1);
        let left = self.rows.len().saturating_sub(shown);
        if whole && left <= 1 {
            // It would take as much room to say that there is one.
            return Cut {
                words: self.words.len(),
                left: 0,
            };
        }
        let left = if waits || words == self.words.len() || !whole && left < 2 {
            0
        } else {
            left
        };
        Cut { words, left }
    }

    /// Where the row of the word `word` begins.
    pub fn top(&self, word: usize) -> f32 {
        let row = self
            .words
            .get(word)
            .and_then(|word| self.rows.get(word.row));
        row.map_or(0., |row| row.top - if row.code { AROUND_CODE } else { 0. })
    }

    /// Where the row `row` ends.
    pub fn bottom(&self, row: usize) -> f32 {
        self.rows.get(row).map_or(0., |row| {
            row.top + row.height + if row.code { AROUND_CODE } else { 0. }
        })
    }

    /// The parts that are code, among the first `rows`: from which row to
    /// which.
    pub fn codes(&self, rows: usize) -> Vec<(usize, usize)> {
        let mut codes: Vec<(usize, usize)> = Vec::new();
        for (at, _) in self
            .rows
            .iter()
            .enumerate()
            .take(rows)
            .filter(|(_, row)| row.code)
        {
            match codes.last_mut() {
                Some((_, last)) if *last + 1 == at => *last = at,
                _ => codes.push((at, at)),
            }
        }
        codes
    }
}

/// `lines` as they are copied.
pub fn copied(lines: &[Line]) -> String {
    let mut text = String::new();
    let mut before = None;
    for line in lines {
        if let Some(before) = before {
            let apart = matches!((before, line.kind), (Kind::Text, Kind::Text));
            text.push_str(if apart { "\n\n" } else { "\n" });
        }
        before = Some(line.kind);
        match line.kind {
            Kind::Item(Mark::Dot) => text.push_str("- "),
            Kind::Item(Mark::Number(number)) => text.push_str(&format!("{number}. ")),
            Kind::Text | Kind::Code => {}
        }
        for (at, word) in line.words.iter().enumerate() {
            let close = word.close || word.glued && word.text.starts_with([',', '.']);
            if at > 0 && !close {
                text.push(if word.glued { '\u{a0}' } else { ' ' });
            }
            text.push_str(&word.text);
            // A link is copied with where it leads.
            if let Some(link) = &word.link
                && word.leads
                && !link.is_empty()
            {
                text.push_str(&format!(" ({link})"));
            }
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::super::reading::{End, read};
    use super::*;

    /// Letters of ten points, in lines of sixty of them.
    fn laid(text: &str, going: bool) -> Page {
        lay(
            &read(text, if going { End::Going } else { End::Over }),
            600.,
            &mut |word, _| word.text.chars().count() as f32 * 10.,
            &mut |_| 10.,
        )
    }

    const LONG: &str = "Four issues are open. The webhook retries are waiting for your review, due Friday. The pressing one is the usage alerts that fire twice: it was due yesterday, and Lucas is on it. The dark mode tooltips and the invitations haven’t been started. If you only do one thing today, review the webhooks: they hold back the release, and Daniel has already answered your two questions.";

    fn last(page: &Page, cut: Cut) -> &str {
        &page.words[cut.words - 1].word.text
    }

    #[test]
    fn words_never_move_as_others_come() {
        let whole = laid(LONG, false);
        let mut shown = 0;
        for (at, _) in LONG.char_indices() {
            let so_far = laid(&LONG[..at], true);
            assert_eq!(so_far.words, whole.words[..so_far.words.len()]);
            let cut = so_far.cut(0, MOST, false);
            assert!(cut.words >= shown, "at {at}");
            shown = cut.words;
        }
        assert!(whole.cut(0, MOST, true).words >= shown);
    }

    #[test]
    fn past_five_lines_it_stops_at_the_end_of_a_sentence() {
        let page = laid(LONG, false);
        assert_eq!(page.rows.len(), 7);
        let cut = page.cut(0, MOST, true);
        assert_eq!(last(&page, cut), "started.");
        assert_eq!(cut.left, 2);
        // The rest is after it.
        let rest = page.cut(cut.words, 20, true);
        assert_eq!((rest.words, rest.left), (page.words.len(), 0));
    }

    #[test]
    fn a_sentence_in_the_last_lines_waits_for_its_end() {
        let begun = LONG.find("tooltips").expect("there");
        let page = laid(&LONG[..begun], true);
        let cut = page.cut(0, MOST, false);
        assert_eq!(last(&page, cut), "it.");
        // Nothing is offered as long as it may still fit.
        assert_eq!(cut.left, 0);
        let page = laid(&LONG[..LONG.find("questions.").expect("there")], true);
        assert_eq!(last(&page, page.cut(0, MOST, false)), "started.");
        assert_eq!(page.cut(0, MOST, false).left, 2);
    }

    #[test]
    fn a_long_sentence_is_shown_as_it_comes_and_to_its_end() {
        let long = "word ".repeat(80).trim_end().to_string() + ". Then" + &" more".repeat(30) + ".";
        let page = laid(&long, false);
        let cut = page.cut(0, MOST, true);
        assert_eq!(last(&page, cut), "word.");
        assert_eq!(page.words[cut.words - 1].row, 6);
        // One that never ends is cut.
        let page = laid(&"word ".repeat(300), false);
        let cut = page.cut(0, MOST, true);
        assert_eq!(page.words[cut.words - 1].row, MOST + ENDS_IN - 1);
        assert_eq!(cut.left, page.rows.len() - MOST - ENDS_IN);
    }

    #[test]
    fn a_line_more_is_shown_with_the_others() {
        let list = "Six things:\n- one\n- two\n- three\n- four\n- five";
        let page = laid(list, false);
        assert_eq!(
            page.cut(0, MOST, true),
            Cut {
                words: page.words.len(),
                left: 0
            }
        );
        let page = laid(&format!("{list}\n- six"), false);
        let cut = page.cut(0, MOST, true);
        assert_eq!((last(&page, cut), cut.left), ("four", 2));
    }

    #[test]
    fn a_list_has_its_marks_and_code_its_surface() {
        let page = laid(
            "Do this:\n1. First\n2. Second\n```\nlet a = 1;\nb();\n```\nDone.",
            false,
        );
        let marks: Vec<_> = page.rows.iter().filter_map(|row| row.mark).collect();
        assert_eq!(marks, [Mark::Number(1), Mark::Number(2)]);
        assert_eq!(page.codes(page.rows.len()), [(3, 4)]);
        assert!(
            page.rows
                .is_sorted_by(|one, next| one.top + one.height <= next.top)
        );
        assert_eq!(page.words.last().map(|word| word.x), Some(0.));
        // A line of code is never on two.
        let page = laid(&format!("```\n{}\n```", "x".repeat(99)), false);
        assert_eq!(page.rows.len(), 1);
        assert!(page.words[0].word.text.ends_with('…') && page.words[0].width <= 576.);
    }

    #[test]
    fn french_marks_stay_with_their_word() {
        // It goes a little past the line: its word, shown already, stays.
        let page = laid(&format!("{} oui ?", "a".repeat(56)), false);
        assert_eq!(page.words.last().map(|word| word.row), Some(0));
        let page = laid(&format!("{} oui ?", "a".repeat(57)), false);
        assert_eq!(page.words.last().map(|word| word.row), Some(1));
    }

    #[test]
    fn it_is_copied_without_its_marks() {
        let text = "**Three** things :\n\n1. Read [the guide](https://a.example), now.\n2. Go\n\nBye.\n\nSee you.";
        assert_eq!(
            copied(&read(text, End::Over)),
            "Three things\u{a0}:\n1. Read the guide (https://a.example), now.\n2. Go\nBye.\n\nSee you."
        );
    }
}
