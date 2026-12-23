//! What is written in the picture of a window, for those that say little of
//! what is in them: the agent is given its words with their places, and
//! doesn't have to guess them from the picture.
//!
//! The system reads the picture, on this computer. Only short words are kept,
//! as the names of tabs and buttons are, and only where the window says
//! nothing of itself.

use crate::{
    change::CARET,
    given::Print,
    machine::{Area, Element, Machine, Pixels},
};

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
/// What is read above and below what changed, in points: letters at the edge of
/// a picture are read badly.
const MARGIN: f32 = 24.;
/// How many times only what changed is read before all of it is again: a word
/// may be read otherwise with all that is around it.
const MOST_PARTS: usize = 8;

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

/// The rows of `part` to read again, when these squares of it changed since
/// `words` were read there. `None` when reading all of it is as well.
fn bands(changed: &[Area], words: &[Vec<Word>], part: Area, scale: f32) -> Option<Vec<Area>> {
    let margin = (MARGIN * scale) as i32;
    let mut rows: Vec<(i32, i32)> = changed.iter().map(|one| (one.y, one.y + one.height)).collect();
    rows.dedup();
    let high = |rows: &[(i32, i32)]| rows.iter().map(|(top, bottom)| bottom - top).sum::<i32>();
    if high(&rows) * 2 > part.height {
        return None;
    }
    // A word is read whole.
    let touched = words.iter().flatten().filter(|word| touches(word, changed));
    rows.extend(touched.map(|word| (word.area.y, word.area.y + word.area.height)));
    rows.sort_unstable();
    let mut bands: Vec<(i32, i32)> = Vec::new();
    for (top, bottom) in rows {
        let (top, bottom) = (top - margin, bottom + margin);
        match bands.last_mut() {
            Some(last) if top <= last.1 => last.1 = last.1.max(bottom),
            _ => bands.push((top, bottom)),
        }
    }
    let areas = bands.iter().filter_map(|&(top, bottom)| {
        Area { y: top, height: bottom - top, ..part }.within(part)
    });
    (high(&bands) * 2 <= part.height).then(|| areas.collect())
}

fn touches(word: &Word, changed: &[Area]) -> bool {
    changed.iter().any(|one| one.within(word.area).is_some())
}

/// `old` with what was `read` again where these squares changed.
fn put_together(old: &[Vec<Word>], read: Vec<Vec<Word>>, changed: &[Area]) -> Vec<Vec<Word>> {
    // What is beside is as it was, and its letters may have been cut.
    let read: Vec<_> =
        read.into_iter().filter(|line| line.iter().any(|word| touches(word, changed))).collect();
    let again = |old: &Word| {
        let is = |new: &Word| new.area.has(old.area.middle()) || old.area.has(new.area.middle());
        read.iter().flatten().any(is)
    };
    let mut lines: Vec<Vec<Word>> = old
        .iter()
        .map(|line| {
            let stays = line.iter().filter(|word| !touches(word, changed) && !again(word));
            stays.cloned().collect()
        })
        .filter(|line: &Vec<Word>| !line.is_empty())
        .collect();
    let top = |line: &[Word]| line.first().map_or(0, |word| word.area.y);
    for line in read {
        let at = lines.iter().position(|other| top(other) > top(&line)).unwrap_or(lines.len());
        lines.insert(at, line);
    }
    lines
}

/// What was read last.
#[derive(Debug)]
struct Read {
    print: Print,
    lines: Vec<Vec<Word>>,
    /// How many times only a part was read since all of it was.
    parts: usize,
}

/// Reads the windows, and keeps what it read last: only what changed in the
/// picture is read again.
#[derive(Debug, Default)]
pub struct Reader {
    last: Option<Read>,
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
        let lines = self.lines(&pixels, part, scale, &|pixels, part| machine.read(pixels, part, scale));
        untold(lines, known, window)
    }

    /// The lines written in `pixels`, which are of `part`.
    fn lines(
        &mut self,
        pixels: &Pixels,
        part: Area,
        scale: f32,
        read: &dyn Fn(&Pixels, Area) -> Vec<Vec<Word>>,
    ) -> Vec<Vec<Word>> {
        let print = Print::of(part, pixels);
        if let Some(last) = self.last.as_mut().filter(|last| last.print.area() == part) {
            // A caret that blinks is nothing to read.
            if print.change(&last.print, part, CARET, |_| true).is_none() {
                return last.lines.clone();
            }
            let others = print.others(&last.print);
            let mut changed: Vec<Area> = Vec::new();
            for square in (0..others.len()).filter(|at| others[*at]).map(|at| print.square(at)) {
                match changed.last_mut() {
                    Some(last) if last.y == square.y && last.x + last.width == square.x => {
                        last.width += square.width;
                    }
                    _ => changed.push(square),
                }
            }
            let bands = (last.parts < MOST_PARTS)
                .then(|| bands(&changed, &last.lines, part, scale))
                .flatten();
            if let Some(bands) = bands {
                let found: Vec<Vec<Vec<Word>>> =
                    bands.iter().map(|&band| read(&cut(pixels, part, band), band)).collect();
                let sure = found.iter().all(|lines| !lines.is_empty());
                let found = found.into_iter().flatten().collect();
                let lines = put_together(&last.lines, found, &changed);
                let parts = last.parts + 1;
                // Nothing read isn't kept: there may have been no time to.
                self.last = sure.then(|| Read { print, lines: lines.clone(), parts });
                return lines;
            }
        }
        let lines = read(pixels, part);
        self.last = (!lines.is_empty()).then(|| Read { print, lines: lines.clone(), parts: 0 });
        lines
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

    /// The picture of `words`, each in colors of its own.
    fn picture(words: &[Word], area: Area) -> Pixels {
        let mut bytes = vec![255; (area.width * area.height * 4) as usize];
        for word in words {
            let Area { x, y, width, height } = word.area;
            for row in y..y + height {
                for column in x..x + width {
                    // One letter every ten.
                    let letter = word.text.as_bytes().get(((column - x) / 10) as usize).copied();
                    let at = ((row * area.width + column) * 4) as usize;
                    bytes[at] = letter.unwrap_or_default().wrapping_add(((column + row) % 3) as u8);
                }
            }
        }
        Pixels { width: area.width as u32, height: area.height as u32, bytes }
    }

    /// Reads `words` in their picture: the lines, and the parts that were read.
    fn reads(reader: &mut Reader, words: &[Word]) -> (Vec<String>, Vec<Area>) {
        let parts = std::cell::RefCell::new(Vec::new());
        let area = Area { width: 600, height: 400, ..WINDOW };
        let read = |pixels: &Pixels, part: Area| {
            assert_eq!((pixels.width as i32, pixels.height as i32), (part.width, part.height));
            parts.borrow_mut().push(part);
            let mut lines: Vec<Vec<Word>> = Vec::new();
            for word in words {
                let Some(seen) = word.area.within(part) else { continue };
                // One that is cut is read as something else.
                let cut = seen != word.area;
                let word = Word { text: if cut { "%".into() } else { word.text.clone() }, area: seen };
                match lines.last_mut().filter(|line| line[0].area.y == word.area.y) {
                    Some(line) => line.push(word),
                    None => lines.push(vec![word]),
                }
            }
            lines
        };
        let lines = reader.lines(&picture(words, area), area, 1., &read);
        let texts = |line: &Vec<Word>| {
            line.iter().map(|word| word.text.as_str()).collect::<Vec<_>>().join(" ")
        };
        (lines.iter().map(texts).collect(), parts.into_inner())
    }

    #[test]
    fn only_what_changed_is_read_again() {
        let mut reader = Reader::default();
        let mut words: Vec<Word> =
            (0..12).map(|line| word(&format!("line{line:02}"), 20, 10 + line * 30, 60)).collect();
        words.insert(6, word("beside", 300, 10 + 5 * 30, 60));
        let (before, parts) = reads(&mut reader, &words);
        assert_eq!((before.len(), parts.len()), (12, 1));
        assert_eq!(before[5], "line05 beside");
        assert_eq!(reads(&mut reader, &words), (before.clone(), vec![]));
        // One more word at the end of a line, and the word before is longer.
        words[5] = word("line05th", 20, 160, 80);
        words.insert(7, word("more", 380, 160, 40));
        let (now, parts) = reads(&mut reader, &words);
        assert_eq!(now[5], "line05th beside more");
        assert_eq!([&now[..5], &now[6..]].concat(), [&before[..5], &before[6..]].concat());
        assert_eq!(parts.len(), 1);
        assert!(parts[0].height < 120 && parts[0].width == 600, "{parts:?}");
        // One that is gone, and one far from it that wasn't there.
        words.retain(|word| word.text != "line01");
        words.push(word("last", 20, 380, 40));
        let (now, parts) = reads(&mut reader, &words);
        assert_eq!((now[1].as_str(), now[11].as_str(), now.len()), ("line02", "last", 12));
        assert_eq!(parts.len(), 2);
        // Another page is read at once.
        let words: Vec<Word> =
            (0..12).map(|line| word(&format!("page{line:02}"), 20, 14 + line * 30, 60)).collect();
        assert_eq!(reads(&mut reader, &words).1, [Area { width: 600, height: 400, ..WINDOW }]);
    }

    #[test]
    fn all_of_it_is_read_again_in_time() {
        let mut reader = Reader::default();
        let mut words: Vec<Word> =
            (0..12).map(|line| word(&format!("line{line:02}"), 20, 10 + line * 30, 60)).collect();
        reads(&mut reader, &words);
        let mut whole = 0;
        for time in 0..=MOST_PARTS {
            words[4].text = format!("time{time:02}");
            let (now, parts) = reads(&mut reader, &words);
            assert_eq!(now[4], words[4].text);
            whole += usize::from(parts[0].height == 400);
        }
        assert_eq!(whole, 1);
        // A caret is nothing to read.
        words.push(word("|", 300, 130, 2));
        assert_eq!(reads(&mut reader, &words).1, []);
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
