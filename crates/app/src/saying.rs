//! A line of text whose words change one by one: those both texts have stay
//! and slide to their new place, those that go rise out, those that come rise
//! in one after the other. The eye follows what remains.
//!
//! It draws its glyphs itself. GPUI puts text on whole pixels from top to
//! bottom, and can't blur it: a word on its way up is drawn on the two pixels
//! it is between, and one that comes or goes several times around its place,
//! fainter, which looks as soft as a blur. A word at rest is drawn once, as
//! any text.

use crate::motion::{APART, How, Value};
use fndn::{ActiveTheme as _, tabular_figures};
use gpui::{
    App, Font, FontWeight, Hsla, Pixels, Point, ShapedLine, TextRun, Window, point, px,
};
use std::time::{Duration, Instant};

/// How far words come from, and go, in points.
const FROM: f32 = 9.;
const TO: f32 = -7.;
/// How soft they are as they come, and once gone.
const SOFT: f32 = 4.;
const SOFTER: f32 = 3.;
/// From unsure to sure, and the light over what is under way: how long it
/// takes to come, and to go over the words.
const SURE: How = How::Over(
    Duration::from_millis(260),
    fndn::motion::CubicBezier {
        x1: 0.25,
        y1: 0.1,
        x2: 0.25,
        y2: 1.,
    },
);
const SWEEP: f32 = 1.4;
/// The words the light isn't on.
const DIM: f32 = 0.56;
/// The edges where a long text fades, and how far before the text the left
/// one starts.
const LEFT: f32 = 26.;
const RIGHT: f32 = 18.;
const BEFORE: f32 = 10.;
/// How much more than a space there is between who said it and the words.
const NAMED: f32 = 6.;

/// What a letter drawn softly is made of: how far around its place, by how
/// soft it is, and how much of it. The shares make 1.
const AROUND: [(f32, f32, f32); 9] = [
    (0., 0., 0.2),
    (1., 0., 0.13),
    (-1., 0., 0.13),
    (0., 1., 0.13),
    (0., -1., 0.13),
    (0.7, 0.7, 0.07),
    (-0.7, 0.7, 0.07),
    (0.7, -0.7, 0.07),
    (-0.7, -0.7, 0.07),
];

struct Word {
    text: String,
    line: Option<ShapedLine>,
    wide: f32,
    /// Its place in the text, and how far it still is from it.
    x: f32,
    off: Value,
    rise: Value,
    shown: Value,
    soft: Value,
    sure: Value,
    /// It is who said it.
    names: bool,
    gone: bool,
}

/// How it is written.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ink {
    pub color: Hsla,
    /// Of the words that aren't sure yet.
    pub unsure: Hsla,
    /// Of who said it.
    pub name: Hsla,
}

/// What can be seen of a long text.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Seen {
    /// How far it went to the left, for its end to be there.
    pub gone: f32,
    /// The room it has, when it is short of it.
    pub room: Option<f32>,
}

pub struct Saying {
    size: f32,
    line: f32,
    weight: FontWeight,
    /// Letter by letter, for figures.
    letters: bool,
    still: bool,
    who: String,
    text: String,
    unsure: usize,
    words: Vec<Word>,
    width: f32,
    light: Value,
    span: Value,
    began: Option<Instant>,
}

fn bare(word: &str) -> String {
    word.to_lowercase()
        .trim_end_matches(['.', ',', '!', '?', '…', ':', ';'])
        .to_string()
}

/// What both have, in order: for each of `to`, which of `from` it is.
fn kept(from: &[&str], to: &[&str]) -> Vec<Option<usize>> {
    let from: Vec<String> = from.iter().map(|word| bare(word)).collect();
    let to: Vec<String> = to.iter().map(|word| bare(word)).collect();
    // The beginning is mostly the same, as words are heard.
    let same = from
        .iter()
        .zip(&to)
        .take_while(|(from, to)| from == to)
        .count();
    let (a, b) = (&from[same..], &to[same..]);
    let mut best = vec![vec![0u16; b.len() + 1]; a.len() + 1];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            best[i][j] = if a[i] == b[j] {
                best[i + 1][j + 1] + 1
            } else {
                best[i + 1][j].max(best[i][j + 1])
            };
        }
    }
    let mut kept: Vec<Option<usize>> = (0..to.len()).map(|at| (at < same).then_some(at)).collect();
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        if a[i] == b[j] {
            kept[same + j] = Some(same + i);
            (i, j) = (i + 1, j + 1);
        } else if best[i + 1][j] >= best[i][j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    kept
}

fn times(delay: Duration, count: usize, share: f32) -> Duration {
    delay.mul_f32(count as f32 * share)
}

impl Saying {
    pub fn new(size: f32, line: f32, weight: FontWeight) -> Self {
        Self {
            size,
            line,
            weight,
            letters: false,
            still: false,
            who: String::new(),
            text: String::new(),
            unsure: 0,
            words: Vec::new(),
            width: 0.,
            light: Value::new(0.),
            span: Value::new(0.),
            began: None,
        }
    }

    /// For figures: each of them changes by itself.
    pub fn letters(mut self) -> Self {
        self.letters = true;
        self
    }

    /// Under reduced motion the words are at once in their place, and only
    /// fade.
    pub fn keeps_still(&mut self, still: bool) {
        self.still = still;
    }

    /// Says `text` from now on, whose last `unsure` words may change.
    pub fn says(&mut self, text: &str, unsure: usize, now: Instant, window: &Window, cx: &App) {
        self.says_of(None, text, unsure, now, window, cx);
    }

    /// The same, with `who` said it before it.
    pub fn says_of(&mut self, who: Option<&str>, text: &str, unsure: usize, now: Instant, window: &Window, cx: &App) {
        let font = Font {
            family: cx.theme().font_family(),
            weight: self.weight,
            features: if self.letters {
                tabular_figures()
            } else {
                Default::default()
            },
            ..window.text_style().font()
        };
        let size = px(self.size);
        self.tells(who, text, unsure, now, |word| {
            let run = TextRun {
                len: word.len(),
                font: font.clone(),
                color: gpui::black(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let line = window
                .text_system()
                .shape_line(word.to_string().into(), size, &[run], None);
            (f32::from(line.width), Some(line))
        });
    }

    fn tells(
        &mut self,
        who: Option<&str>,
        text: &str,
        unsure: usize,
        now: Instant,
        mut measured: impl FnMut(&str) -> (f32, Option<ShapedLine>),
    ) {
        let who = who.filter(|_| !text.is_empty()).unwrap_or_default();
        if self.text == text && self.unsure == unsure && self.who == who {
            return;
        }
        (self.text, self.unsure, self.who) = (text.to_string(), unsure, who.to_string());
        let named = who.split_whitespace().count();
        let words: Vec<&str> = if self.letters {
            text.split("").filter(|letter| !letter.is_empty()).collect()
        } else {
            who.split_whitespace().chain(text.split_whitespace()).collect()
        };
        let (mut before, gone): (Vec<Word>, Vec<Word>) = std::mem::take(&mut self.words)
            .into_iter()
            .partition(|word| !word.gone);
        self.words = gone;
        let was: Vec<&str> = before.iter().map(|word| word.text.as_str()).collect();
        let same = kept(&was, &words);
        let leaving = same.iter().flatten().count() < before.len();
        let grows = !leaving && !before.is_empty();

        let space = if self.letters { 0. } else { measured(" ").0 };
        let mut x = 0.;
        let places: Vec<(f32, f32, Option<ShapedLine>)> = words
            .iter()
            .zip(&same)
            .enumerate()
            .map(|(place, (word, same))| {
                if place > 0 && place == named {
                    x += NAMED;
                }
                // The same word is as it was shaped.
                let (wide, line) = match same.map(|at| &before[at]) {
                    Some(old) if old.text == *word => (old.wide, old.line.clone()),
                    _ => measured(word),
                };
                let at = x;
                x += wide + space;
                (at, wide, line)
            })
            .collect();
        self.width = (x - space).max(0.);
        let shifts = same
            .iter()
            .zip(&places)
            .any(|(same, place)| same.is_some_and(|at| (before[at].x - place.0).abs() > 12.));

        let sure = words.len().saturating_sub(unsure);
        let mut before: Vec<Option<Word>> = before.drain(..).map(Some).collect();
        let mut fresh = 0;
        let mut next: Vec<Word> = Vec::with_capacity(words.len());
        for (at, ((text, same), (x, wide, line))) in words.iter().zip(&same).zip(places).enumerate()
        {
            let is_sure = if at < sure { 1. } else { 0. };
            if let Some(mut word) = same.and_then(|at| before[at].take()) {
                if self.still {
                    word.off.set(0.);
                } else {
                    word.off.shift(word.x - x);
                    word.off.go_after(
                        times(Duration::from_millis(8), at.min(6), 1.),
                        0.,
                        How::WORD_MOVE,
                        now,
                    );
                }
                word.sure.go(is_sure, SURE, now);
                (word.x, word.wide, word.line, word.names) = (x, wide, line, at < named);
                word.text = (*text).to_string();
                next.push(word);
                continue;
            }
            let first = match (grows, leaving) {
                (true, _) => 40,
                (_, true) => 24,
                _ if words.len() > 1 && !self.letters => 60,
                _ => 0,
            } + if shifts && !grows { 40 } else { 0 };
            let apart = match (self.letters, grows) {
                (true, _) => 0.,
                (_, true) => 0.6,
                _ => 1.,
            };
            let wait = Duration::from_millis(first) + times(APART, fresh.min(7), apart);
            fresh += 1;
            let mut word = Word {
                text: (*text).to_string(),
                line,
                wide,
                x,
                off: Value::new(0.),
                rise: Value::new(if self.still { 0. } else { FROM }),
                shown: Value::new(0.),
                soft: Value::new(if self.still { 0. } else { SOFT }),
                sure: Value::new(is_sure),
                names: at < named,
                gone: false,
            };
            word.rise.go_after(wait, 0., How::WORD_IN, now);
            word.shown.go_after(wait, 1., How::WORD_SHOW, now);
            word.soft.go_after(wait, 0., How::WORD_SHOW, now);
            next.push(word);
        }
        for mut word in before.into_iter().flatten() {
            word.gone = true;
            word.shown.go(0., How::WORD_OUT, now);
            if !self.still {
                word.rise.go(TO, How::WORD_OUT, now);
                word.soft.go(SOFTER, How::WORD_OUT, now);
            }
            self.words.push(word);
        }
        self.words.extend(next);
        if self.span.target() == 0. || self.still {
            self.span.set(self.width);
        } else if self.width > 0. {
            self.span.go(self.width, How::GROW, now);
        }
    }

    /// A light goes over the words, or no longer.
    pub fn shimmers(&mut self, shimmers: bool, now: Instant) {
        self.light.go(if shimmers { 1. } else { 0. }, SURE, now);
        if shimmers {
            self.began.get_or_insert(now);
        }
    }

    /// How wide the text is, once every word is in its place.
    pub fn width(&self) -> f32 {
        self.width
    }

    /// How far under the top of its line the feet of its letters are.
    pub fn feet(&self) -> f32 {
        let line = self.words.iter().find_map(|word| word.line.as_ref());
        line.map_or(0., |line| {
            let (over, under) = (f32::from(line.ascent), f32::from(line.descent));
            (self.line - over - under) / 2. + over
        })
    }

    /// How far the words that can be seen go, now.
    pub fn reach(&mut self, now: Instant) -> f32 {
        self.words
            .iter_mut()
            .map(|word| {
                if word.shown.value(now) > 0.12 {
                    word.x + word.off.value(now) + word.wide
                } else {
                    0.
                }
            })
            .fold(0., f32::max)
    }

    /// Whether words are on their way: a light over them isn't.
    pub fn goes(&self) -> bool {
        self.words.iter().any(|word| word.gone || word.off.moves() || word.rise.moves() || word.shown.moves())
    }

    /// Whether it has yet to be drawn again.
    pub fn moves(&self) -> bool {
        self.light.moves()
            || self.light.target() > 0. && !self.words.is_empty()
            || self.words.iter().any(|word| {
                word.gone
                    || [word.off, word.rise, word.shown, word.soft, word.sure]
                        .iter()
                        .any(Value::moves)
            })
    }

    /// Draws it, the top left of its line at `at`, `opacity` of it.
    pub fn paint(
        &mut self,
        at: Point<Pixels>,
        ink: Ink,
        seen: Seen,
        opacity: f32,
        now: Instant,
        window: &mut Window,
    ) {
        self.words
            .retain_mut(|word| !(word.gone && word.shown.value(now) <= 0.01));
        let light = self.light.value(now);
        if light <= 0. {
            self.began = self.began.filter(|_| self.light.moves());
        }
        // The light, as fndn's Shimmer has it: it goes from before the text
        // to after it.
        let swept = self.began.map_or(0., |began| {
            now.saturating_duration_since(began).as_secs_f32() / SWEEP
        });
        let span = self.span.value(now).max(1.);
        let peak = span * (2. * swept.fract() - 0.5);
        let scale = window.scale_factor();
        let cut = (seen.gone / 14.).clamp(0., 1.);
        let size = px(self.size);
        // Where a line stands is on a whole pixel, for a word to come to rest
        // there without a last step.
        let on_a_pixel = |y: f32| (y * scale).round() / scale;
        window.paint_layer(|window| {
            for word in &mut self.words {
                let shown = word.shown.value(now) * opacity;
                let Some(line) = &word.line else { continue };
                if shown <= 0.005 {
                    continue;
                }
                let sure = word.sure.value(now);
                let color = if word.names { ink.name } else { ink.unsure.blend(ink.color.opacity(sure)) };
                let from = word.x + word.off.value(now) - seen.gone;
                let soft = word.soft.value(now);
                let base = f32::from(at.y)
                    + (self.line - f32::from(line.ascent) - f32::from(line.descent)) / 2.
                    + f32::from(line.ascent);
                let base = on_a_pixel(base) + word.rise.value(now);
                for run in &line.runs {
                    for glyph in &run.glyphs {
                        let x = from + f32::from(glyph.position.x);
                        let middle = x + self.size * 0.27;
                        let mut alpha = shown;
                        if cut > 0. {
                            let far = ((middle + BEFORE) / LEFT).clamp(0., 1.);
                            alpha *= 1. - cut * (1. - far);
                        }
                        if let Some(room) = seen.room {
                            alpha *= ((room - middle) / RIGHT).clamp(0., 1.);
                        }
                        if light > 0. {
                            let near = (1. - (middle - peak).abs() / (span * 0.3)).clamp(0., 1.);
                            alpha *= 1. - light * (1. - DIM) * (1. - near);
                        }
                        let origin = point(at.x + px(x), px(base));
                        if glyph.is_emoji {
                            if alpha > 0.5 {
                                let _ = window.paint_emoji(origin, run.font_id, glyph.id, size);
                            }
                            continue;
                        }
                        drawn(origin, alpha, soft, scale, |origin, alpha| {
                            let color = color.opacity(alpha);
                            let _ = window.paint_glyph(origin, run.font_id, glyph.id, size, color);
                        });
                    }
                }
            }
        });
    }
}

/// Under this many points soft, a letter is more and more the one in the middle:
/// it gets sharp without a step.
const SHARP: f32 = 1.4;

/// Draws a letter `soft` points soft, and between two pixels of the height,
/// as several of them. Where they lie over each other they make `alpha`.
pub fn drawn(
    at: Point<Pixels>,
    alpha: f32,
    soft: f32,
    scale: f32,
    mut one: impl FnMut(Point<Pixels>, f32),
) {
    if alpha <= 0.004 {
        return;
    }
    let share = |of: f32| 1. - (1. - alpha.min(0.985)).powf(of);
    let around = (soft / SHARP).clamp(0., 1.);
    let mut middle = 1.;
    if around > 0.02 {
        for (x, y, of) in &AROUND[1..] {
            middle -= of * around;
            one(at + point(px(x * soft), px(y * soft)), share(of * around));
        }
    }
    let y = f32::from(at.y) * scale;
    let (above, between) = (y.floor(), y - y.floor());
    // At rest it is on a pixel, as any text.
    if !(0.03..=0.97).contains(&between) {
        let alpha = if middle < 1. { share(middle) } else { alpha };
        one(point(at.x, px(y.round() / scale)), alpha);
        return;
    }
    one(point(at.x, px(above / scale)), share(middle * (1. - between)));
    one(point(at.x, px((above + 1.) / scale)), share(middle * between));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn later(since: Instant, millis: u64) -> Instant {
        since + Duration::from_millis(millis)
    }

    fn line() -> Saying {
        Saying::new(13., 20., FontWeight::MEDIUM)
    }

    /// Every letter is as wide.
    fn tell(line: &mut Saying, text: &str, now: Instant) {
        line.tells(None, text, 0, now, |word| {
            (word.chars().count() as f32 * 7., None)
        });
    }

    #[test]
    fn who_said_it_comes_before_the_words_and_moves_them() {
        let start = Instant::now();
        let mut line = line();
        let wide = |word: &str| (word.chars().count() as f32 * 7., None);
        line.tells(None, "What is on", 1, start, wide);
        let settled = later(start, 2000);
        places(&mut line, settled);
        line.tells(Some("Lina"), "What is on tonight", 1, settled, wide);
        // They go from where they were.
        let now = places(&mut line, settled);
        assert_eq!((now[0].0.as_str(), now[1].1), ("Lina", 0.));
        let then = places(&mut line, later(settled, 2000));
        let at: Vec<f32> = then.iter().map(|(_, x, _)| *x).collect();
        assert_eq!(at, [0., 41., 76., 97., 118.]);
        assert_eq!(line.words.iter().map(|word| word.names).collect::<Vec<_>>(), [true, false, false, false, false]);
        // Nobody says nothing.
        line.tells(Some("Lina"), "", 0, later(settled, 2000), wide);
        assert!(line.words.iter().all(|word| word.gone));
    }

    /// Where each word is now.
    fn places(line: &mut Saying, now: Instant) -> Vec<(String, f32, f32)> {
        line.words
            .iter_mut()
            .map(|word| {
                let _ = (
                    word.rise.value(now),
                    word.soft.value(now),
                    word.sure.value(now),
                );
                (
                    word.text.clone(),
                    word.x + word.off.value(now),
                    word.shown.value(now),
                )
            })
            .collect()
    }

    #[test]
    fn the_words_both_have_stay() {
        let compared = |from: &str, to: &str| {
            let from: Vec<&str> = from.split(' ').collect();
            let to: Vec<&str> = to.split(' ').collect();
            kept(&from, &to)
        };
        assert_eq!(
            compared("Opening the backlog", "Opening the settings"),
            [Some(0), Some(1), None]
        );
        assert_eq!(
            compared("Selecting both issues", "Selecting all nine issues"),
            [Some(0), None, None, Some(2)]
        );
        // A comma heard since, or a capital, is the same word.
        assert_eq!(compared("delete them", "Delete them,"), [Some(0), Some(1)]);
        assert_eq!(compared("a b", "c d"), [None, None]);
        // In order: a word that went before another isn't the same.
        assert_eq!(compared("a b", "b a").iter().flatten().count(), 1);
    }

    #[test]
    fn a_word_that_stays_goes_there_without_a_jump() {
        let start = Instant::now();
        let mut line = line();
        tell(&mut line, "Selecting both issues", start);
        let now = later(start, 900);
        let before = places(&mut line, now);
        tell(&mut line, "Selecting all nine issues", now);
        let after = places(&mut line, now);
        let of = |places: &[(String, f32, f32)], text: &str| {
            places
                .iter()
                .find(|(word, ..)| word == text)
                .expect("a word")
                .1
        };
        assert!((of(&before, "issues") - of(&after, "issues")).abs() < 0.01);
        // Turned again on its way, it still doesn't jump.
        let mut was = of(&after, "issues");
        for frame in 1..200 {
            let now = later(now, frame * 6);
            if frame == 12 {
                tell(&mut line, "Selecting issues", now);
            }
            let at = of(&places(&mut line, now), "issues");
            assert!((at - was).abs() < 4., "frame {frame}: {was} to {at}");
            was = at;
        }
        assert!((was - 70.).abs() < 0.01);
        assert_eq!(line.width(), 112.);
    }

    #[test]
    fn what_goes_is_forgotten_and_what_comes_comes_in_turn() {
        let start = Instant::now();
        let mut line = line();
        tell(&mut line, "One two three", start);
        let shown = |line: &mut Saying, now| -> Vec<f32> {
            places(line, now)
                .into_iter()
                .map(|(.., shown)| shown)
                .collect()
        };
        let first = shown(&mut line, later(start, 140));
        assert!(first[0] > first[1] && first[1] > first[2]);
        assert!(line.moves());
        assert_eq!(shown(&mut line, later(start, 1500)), [1., 1., 1.]);
        assert!(!line.moves());
        tell(&mut line, "", later(start, 1500));
        assert_eq!(line.width(), 0.);
        assert_eq!(shown(&mut line, later(start, 1700)), [0., 0., 0.]);
        assert_eq!(line.reach(later(start, 1700)), 0.);
    }

    /// Where the eye has a letter that is drawn so, in pixels, and how much
    /// of it is away from its middle.
    fn seen(y: f32, alpha: f32, soft: f32, scale: f32) -> (f32, f32) {
        let (mut sum, mut at, mut away) = (0., 0., 0.);
        drawn(point(px(0.), px(y)), alpha, soft, scale, |place, alpha| {
            // GPUI puts it on a whole one.
            let row = (f32::from(place.y) * scale).round();
            sum += alpha;
            at += alpha * row;
            away += if (row - y * scale).abs() > 1. || f32::from(place.x) != 0. { alpha } else { 0. };
        });
        (at / sum, away / sum)
    }

    #[test]
    fn a_word_comes_to_rest_without_a_step() {
        let start = Instant::now();
        for (scale, every) in [(2., 8.33), (2., 16.67), (1.25, 6.06)] {
            let mut line = line();
            tell(&mut line, "Hello", start);
            let mut was = None;
            for frame in 1..120u16 {
                let now = start + Duration::from_secs_f32(f32::from(frame) * every / 1000.);
                let word = &mut line.words[0];
                let (rise, shown, soft) = (word.rise.value(now), word.shown.value(now), word.soft.value(now));
                if shown < 0.05 {
                    continue;
                }
                let base = 20. / scale + rise;
                let (at, away) = seen(base, shown, soft, scale);
                // Once it is sharp enough to be read, it is where it should be:
                // half a pixel from it, it would go by steps.
                if soft < 0.45 {
                    let off = (at - base * scale).abs();
                    assert!(off < 0.2, "at {scale}, frame {frame}: {off} px from its place");
                }
                if let Some(was) = was.replace(away) {
                    let step: f32 = was - away;
                    assert!(step < 0.05 * every, "at {scale}, frame {frame}: {was} soft, then {away}");
                }
            }
        }
    }

    #[test]
    fn a_letter_between_two_pixels_is_on_both() {
        let of = |y: f32, alpha: f32, soft: f32| {
            let mut all = Vec::new();
            drawn(point(px(0.), px(y)), alpha, soft, 1., |at, alpha| {
                all.push((f32::from(at.y), alpha));
            });
            all
        };
        // At rest, it is any text.
        assert_eq!(of(12., 1., 0.), [(12., 1.)]);
        let two = of(12.25, 0.5, 0.);
        assert_eq!((two[0].0, two[1].0), (12., 13.));
        assert!(two[0].1 > two[1].1);
        // Over each other, they are as dark as one.
        let all = |of: &[(f32, f32)]| 1. - of.iter().map(|(_, alpha)| 1. - alpha).product::<f32>();
        assert!((all(&two) - 0.5).abs() < 1e-3);
        assert!((all(&of(12., 0.5, 3.)) - 0.5).abs() < 1e-3);
        assert_eq!(of(12., 0., 3.), []);
    }
}
