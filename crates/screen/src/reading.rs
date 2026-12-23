//! What is written in the picture of a window, for those that say little of
//! what is in them: the agent is given its words with their places, and
//! doesn't have to guess them from the picture.
//!
//! The system reads the picture, on this computer. Only short words are kept,
//! as the names of tabs and buttons are, and only where the window says
//! nothing of itself.

use crate::machine::{Area, Element, Machine, Pixels};

/// A word read in a picture, and where it is on the desktop.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Word {
    pub text: String,
    pub area: Area,
}

/// What a thing found in a picture is called.
pub const ROLE: &str = "words";
/// The most given of a window.
const MOST: usize = 70;
/// More letters are a sentence, not a name.
const LONG: usize = 42;
/// Two words further apart than this many times their height aren't of the
/// same thing: a line may go from a list through the page beside it.
const APART: f32 = 1.5;
/// A window that names fewer things than this isn't trusted to name all it
/// has.
const FEW: usize = 30;
/// The narrowest side of a window that is read alone, in points.
const NARROW: f32 = 90.;
/// Where the window names something this near, it says what is there: in
/// times the height of the words, across and down.
const NEAR: (i32, i32) = (9, 4);

/// The words that go together among those of the same line.
fn together(line: Vec<Word>) -> Vec<Word> {
    let mut found: Vec<Word> = Vec::new();
    for word in line {
        let text = word.text.trim();
        if text.is_empty() {
            continue;
        }
        if let Some(last) = found.last_mut() {
            let tall = last.area.height.max(word.area.height);
            let gap = word.area.x - (last.area.x + last.area.width);
            if (gap as f32) < tall as f32 * APART && gap > -tall {
                let right = (last.area.x + last.area.width).max(word.area.x + word.area.width);
                let bottom = (last.area.y + last.area.height).max(word.area.y + word.area.height);
                last.area.x = last.area.x.min(word.area.x);
                last.area.y = last.area.y.min(word.area.y);
                last.area.width = right - last.area.x;
                last.area.height = bottom - last.area.y;
                last.text.push(' ');
                last.text.push_str(text);
                continue;
            }
        }
        found.push(Word { text: text.into(), area: word.area });
    }
    found
}

/// Whether it reads as a name, not as a sentence nor as an icon taken for
/// letters.
fn is_name(text: &str) -> bool {
    let letters = text.chars().filter(|letter| letter.is_alphanumeric()).count();
    letters >= 2 && letters * 2 >= text.chars().count() && text.chars().count() <= LONG
}

/// Where the things a window names are.
fn named(known: &[Element], window: Area) -> Vec<Area> {
    // One as large as a part of the window holds others: it names none.
    let large = i64::from(window.width) * i64::from(window.height) / 8;
    known
        .iter()
        .filter(|one| !one.name.is_empty() || !one.value.is_empty())
        .filter_map(|one| one.area.within(window))
        .filter(|area| i64::from(area.width) * i64::from(area.height) < large)
        .collect()
}

/// The part of a window that says nothing of itself, when there is one: all
/// of it, or a side of it, as the list of tabs beside a page.
fn silent(known: &[Element], window: Area, scale: f32) -> Option<Area> {
    let named = named(known, window);
    if named.len() < FEW {
        return Some(window);
    }
    // Under its title, whose buttons are named by the system.
    let title = (44. * scale) as i32;
    let under = named.iter().filter(|area| area.y > window.y + title);
    let left = under.clone().map(|area| area.x).min()? - window.x;
    let right = window.x + window.width - under.map(|area| area.x + area.width).max()?;
    let narrow = (NARROW * scale) as i32;
    if left.max(right) < narrow {
        return None;
    }
    Some(if left >= right {
        Area { width: left, ..window }
    } else {
        Area { x: window.x + window.width - right, width: right, ..window }
    })
}

/// The part `part` of `pixels`, which are of `area`.
fn cut(pixels: &Pixels, area: Area, part: Area) -> Pixels {
    let long = pixels.width as usize * 4;
    let (left, top) = ((part.x - area.x) as usize * 4, (part.y - area.y) as usize);
    let (width, height) = (part.width as usize * 4, part.height as usize);
    let rows = pixels.bytes.chunks_exact(long).skip(top).take(height);
    Pixels {
        width: part.width as u32,
        height: part.height as u32,
        bytes: rows.flat_map(|row| &row[left..left + width]).copied().collect(),
    }
}

/// A number that is another's for another picture.
fn seal(pixels: &Pixels) -> u64 {
    let turned = |seal: u64, more: u64| (seal.rotate_left(5) ^ more).wrapping_mul(0x517c_c1b7_2722_0a95);
    pixels
        .bytes
        .as_chunks::<8>()
        .0
        .iter()
        .fold(0, |seal, eight| turned(seal, u64::from_le_bytes(*eight)))
}

/// Reads the windows, and keeps what it read last: a picture that didn't
/// change isn't read twice.
#[derive(Debug, Default)]
pub struct Reader {
    last: Option<(Area, u64, Vec<Vec<Word>>)>,
}

impl Reader {
    /// What is read in the window `window` where it says nothing of itself.
    /// `pixels` are those of `area`, a screen of this scale, when they were
    /// just taken.
    pub fn read(
        &mut self,
        machine: &dyn Machine,
        pixels: Option<&Pixels>,
        (area, scale): (Area, f32),
        window: Area,
        known: &[Element],
    ) -> Vec<Element> {
        let seen = window.within(area);
        let Some(part) = seen.and_then(|seen| silent(known, seen, scale)) else {
            return Vec::new();
        };
        let whole = |pixels: &&Pixels| {
            (pixels.width as i32, pixels.height as i32) == (area.width, area.height)
        };
        let pixels = match pixels.filter(whole) {
            Some(pixels) => cut(pixels, area, part),
            None => match machine.pixels(part) {
                Ok(pixels) => pixels,
                Err(_) => return Vec::new(),
            },
        };
        let seal = seal(&pixels);
        let same = |(at, was, _): &&(Area, u64, _)| *at == part && *was == seal;
        let lines = match self.last.as_ref().filter(same) {
            Some((.., lines)) => lines.clone(),
            None => {
                let lines = machine.read(&pixels, part, scale);
                // Nothing read isn't kept: there may have been no time to.
                self.last = (!lines.is_empty()).then(|| (part, seal, lines.clone()));
                lines
            }
        };
        untold(lines, known, window)
    }
}

/// What was read in the picture of a window that isn't told by the window
/// itself, whose elements are `known`.
pub fn untold(lines: Vec<Vec<Word>>, known: &[Element], window: Area) -> Vec<Element> {
    let named = named(known, window);
    lines
        .into_iter()
        .flat_map(together)
        .filter(|word| is_name(&word.text))
        .filter(|word| {
            let tall = word.area.height.max(8);
            let around = Area {
                x: word.area.x - tall * NEAR.0,
                y: word.area.y - tall * NEAR.1,
                width: word.area.width + 2 * tall * NEAR.0,
                height: word.area.height + 2 * tall * NEAR.1,
            };
            !named.iter().any(|area| area.within(around).is_some())
        })
        .take(MOST)
        .map(|word| Element {
            role: ROLE,
            name: word.text,
            value: String::new(),
            area: word.area,
            enabled: true,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: Area = Area { x: 0, y: 0, width: 1400, height: 900 };

    fn word(text: &str, x: i32, y: i32, width: i32) -> Word {
        Word { text: text.into(), area: Area { x, y, width, height: 14 } }
    }

    fn button(name: &str, x: i32, y: i32) -> Element {
        Element {
            role: "button",
            name: name.into(),
            value: String::new(),
            area: Area { x, y, width: 90, height: 24 },
            enabled: true,
        }
    }

    fn names(found: &[Element]) -> Vec<&str> {
        found.iter().map(|one| one.name.as_str()).collect()
    }

    #[test]
    fn a_line_is_cut_where_another_thing_begins() {
        let line = vec![word("Work", 20, 100, 34), word("tabs", 59, 100, 28), word("Welcome", 400, 100, 60)];
        let found = untold(vec![line], &[], WINDOW);
        assert_eq!(names(&found), ["Work tabs", "Welcome"]);
        assert_eq!(found[0].area, Area { x: 20, y: 100, width: 67, height: 14 });
        assert_eq!(found[0].role, ROLE);
    }

    #[test]
    fn what_the_window_says_is_not_read_again() {
        let lines = vec![
            vec![word("Inbox", 20, 100, 40)],
            vec![word("Send", 910, 105, 34)],
            vec![word("Cancel", 1010, 105, 44)],
        ];
        // All of the window is in a document: it says nothing of the parts.
        let page = Element { role: "document", area: WINDOW, ..button("Page", 0, 0) };
        let found = untold(lines, &[button("Send", 900, 100), page], WINDOW);
        assert_eq!(names(&found), ["Inbox"]);
    }

    #[test]
    fn only_the_side_that_says_nothing_is_read() {
        assert_eq!(silent(&[button("Back", 300, 60)], WINDOW, 1.), Some(WINDOW));
        let mut page: Vec<Element> = (0..40).map(|at| button("Link", 280 + at * 20, 90 + at * 18)).collect();
        // The buttons of its title are at the other end.
        page.push(button("Close", 1310, 2));
        let side = silent(&page, WINDOW, 1.);
        assert_eq!(side, Some(Area { width: 280, ..WINDOW }));
        page.push(button("Tab", 4, 400));
        page.push(button("Scroll", 1310, 400));
        assert_eq!(silent(&page, WINDOW, 1.), None);
    }

    #[test]
    fn a_part_of_a_picture_is_cut_where_it_is() {
        let area = Area { x: -4, y: 10, width: 4, height: 3 };
        let bytes = (0..12_u8).flat_map(|pixel| [pixel; 4]).collect();
        let pixels = Pixels { width: 4, height: 3, bytes };
        let part = cut(&pixels, area, Area { x: -3, y: 11, width: 2, height: 2 });
        assert_eq!((part.width, part.height), (2, 2));
        let firsts: Vec<u8> = part.bytes.chunks(4).map(|pixel| pixel[0]).collect();
        assert_eq!(firsts, [5, 6, 9, 10]);
    }

    #[test]
    fn sentences_and_icons_are_left_out() {
        let long = "This is a sentence of a page, which is not the name of anything.";
        let lines = vec![
            vec![word(long, 20, 100, 500)],
            vec![word("|", 20, 140, 4)],
            vec![word("×", 20, 160, 10)],
            vec![word("7", 20, 180, 8)],
            vec![word("Été 2026", 20, 200, 60)],
        ];
        assert_eq!(names(&untold(lines, &[], WINDOW)), ["Été 2026"]);
    }
}
