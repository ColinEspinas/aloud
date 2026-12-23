//! The words of a mark, on a surface beside what they are about.
//!
//! It pops up a little askew and straightens as its words come; the ones
//! before the last two fold into a small number, and open again under the
//! user's pointer, which also has it stay, to be copied or closed.

use super::{
    lines::{self, Side},
    surface::{self, Spot, Surface, Turn},
};
use crate::motion::{How, Value};
use fndn::{ActiveTheme as _, motion::mix, tokens};
use gpui::{
    App, Bounds, ContentMask, Font, FontWeight, Hsla, Pixels, Point, ShapedLine, SharedString,
    Size, TextRun, Window, point, px, size,
};
use screen::marks::{Mark, Shape};
use std::time::{Duration, Instant};

/// The most width of a note, and of one with a lot to say. It is narrower
/// where that has it beside what it is about.
const WIDE: [f32; 3] = [330., 250., 190.];
const WIDEST: [f32; 3] = [440., 330., 250.];
/// How high a line is, and one of a label.
const LINE: f32 = 20.;
const LABEL_LINE: f32 = 18.;
/// Around the words.
const PAD: (f32, f32) = (tokens::SPACE_3, 6.);
const LABEL_PAD: (f32, f32) = (tokens::SPACE_2, 4.);
/// A folded note.
const NUMBER: f32 = 20.;
/// Its first word comes that long after it, and the others that long apart.
const FIRST: Duration = Duration::from_millis(100);
const APART: Duration = Duration::from_millis(26);
/// It makes room for a word that long before it comes.
const AHEAD: Duration = Duration::from_millis(170);
/// The user's pointer can leave it that long, on its way to its buttons.
const LEFT: Duration = Duration::from_millis(180);
/// What the buttons take, until they are drawn.
const BUTTONS: (f32, f32) = (128., 36.);
const COPIED: Duration = Duration::from_millis(1600);

/// Some words written the same way.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Piece {
    text: String,
    strong: bool,
    link: Option<SharedString>,
    /// It goes with the one before, without a space.
    joined: bool,
}

/// Whether the application opens it: a page or an address, never a file nor
/// a program.
fn opens(link: &str) -> bool {
    ["https://", "http://", "mailto:"]
        .iter()
        .any(|kind| link.get(..kind.len()).is_some_and(|start| start.eq_ignore_ascii_case(kind)))
        && !link.contains(char::is_control)
}

/// `[this](https://…)` at the beginning of a text, and how long it is.
fn named_link(text: &str) -> Option<(&str, &str, usize)> {
    let (name, rest) = text.strip_prefix('[')?.split_once("](")?;
    let (link, _) = rest.split_once(')')?;
    let sound = !name.is_empty() && !name.contains(['[', ']', '\n']) && opens(link);
    sound.then_some((name, link, name.len() + link.len() + 4))
}

/// The words of a line, as an agent writes them: `**this**` stands out and
/// `[this](https://…)` opens.
fn pieces(line: &str) -> Vec<Piece> {
    let mut parts: Vec<(String, bool, Option<SharedString>)> = Vec::new();
    let (mut rest, mut strong) = (line, false);
    while let Some(letter) = rest.chars().next() {
        if let Some(after) = rest.strip_prefix("**") {
            (rest, strong) = (after, !strong);
        } else if letter == '`' {
            rest = &rest[1..];
        } else if let Some((name, link, long)) = named_link(rest) {
            parts.push((name.replace("**", ""), strong, Some(link.to_string().into())));
            rest = &rest[long..];
        } else if rest.starts_with("https://") || rest.starts_with("http://") {
            let end = rest.find(|at: char| at.is_whitespace() || "<>\"".contains(at));
            let link = rest[..end.unwrap_or(rest.len())].trim_end_matches(['.', ',', ')', ';', ':']);
            let shown = link.split_once("://").map_or(link, |(_, shown)| shown);
            let shown = shown.trim_end_matches('/');
            let short: String = shown.chars().take(36).collect();
            let more = if short.len() < shown.len() { "…" } else { "" };
            parts.push((format!("{short}{more}"), strong, Some(link.to_string().into())));
            rest = &rest[link.len()..];
        } else {
            match parts.last_mut() {
                Some((text, same, None)) if *same == strong => text.push(letter),
                _ => parts.push((letter.to_string(), strong, None)),
            }
            rest = &rest[letter.len_utf8()..];
        }
    }
    let mut pieces: Vec<Piece> = Vec::new();
    let mut joined = true;
    for (text, strong, link) in parts {
        for (at, word) in text.split(char::is_whitespace).enumerate() {
            joined &= at == 0;
            if !word.is_empty() {
                pieces.push(Piece {
                    text: word.to_string(),
                    strong,
                    link: link.clone(),
                    joined: joined && !pieces.is_empty(),
                });
                joined = true;
            }
        }
        if link.is_some() {
            // It leaves the screen it is on.
            pieces.push(Piece { text: "\u{2009}↗".into(), strong, link, joined: true });
        }
    }
    pieces
}

/// A word, and how it comes.
struct Word {
    piece: Piece,
    line: ShapedLine,
    /// Its place in the note.
    x: Value,
    y: Value,
    comes: Instant,
    shown: Value,
    lift: Value,
}

/// A word laid out: what it is, how it is drawn, and its place.
type Laid = (Piece, ShapedLine, Point<Pixels>);

pub struct Note {
    pub id: u64,
    text: String,
    /// The most width it has.
    most: f32,
    /// A label is a few words on a dark chip, for something surrounded.
    label: bool,
    words: Vec<Word>,
    /// What all of its words take.
    size: Size<Pixels>,
    about: Bounds<Pixels>,
    /// Where it is once open, on whole pixels, and where it is folded.
    place: Bounds<Pixels>,
    number: usize,
    folded_at: Bounds<Pixels>,
    comes: Instant,
    /// How far it is from its place, when it has to make room.
    x: Value,
    y: Value,
    wide: Value,
    high: Value,
    here: Value,
    grows: Value,
    tilt: Value,
    open: Value,
    /// Its buttons.
    buttons: Value,
    pub buttons_at: Bounds<Pixels>,
    /// The user's pointer is on it, or was until then.
    held: bool,
    left: Option<Instant>,
    copied: Option<Instant>,
    leaves: bool,
    still: bool,
}

/// What is around a note, for it to find its place.
pub struct Around<'a> {
    pub room: Bounds<Pixels>,
    pub taken: &'a [Bounds<Pixels>],
    /// Where the answer is written, or will be. A place is chosen out of it,
    /// and then kept: it isn't left as answers come and go.
    pub written: Option<Bounds<Pixels>>,
    /// How many pixels a point is, for it to rest on whole ones.
    pub scale: f32,
}

fn snapped(at: Pixels, scale: f32) -> Pixels {
    px((f32::from(at) * scale).round() / scale)
}

impl Note {
    /// With no words yet: they come at `comes`.
    fn blank(id: u64, label: bool, about: Bounds<Pixels>, comes: Instant, still: bool) -> Self {
        Self {
            id,
            text: String::new(),
            most: WIDE[0],
            label,
            words: Vec::new(),
            size: Size::default(),
            about,
            place: Bounds::default(),
            number: 0,
            folded_at: Bounds::default(),
            comes,
            x: Value::new(0.),
            y: Value::new(0.),
            wide: Value::new(0.),
            high: Value::new(0.),
            here: Value::new(0.),
            grows: Value::new(if still { 1. } else { 0.72 }),
            tilt: Value::new(0.),
            open: Value::new(1.),
            buttons: Value::new(0.),
            buttons_at: Bounds::default(),
            held: false,
            left: None,
            copied: None,
            leaves: false,
            still,
        }
    }

    /// The words of a mark, that come at `comes` beside `about`.
    pub fn new(
        mark: &Mark,
        about: Bounds<Pixels>,
        around: &Around,
        comes: Instant,
        window: &Window,
        cx: &App,
    ) -> Self {
        let (shape, text) = (&mark.shape, mark.text.trim());
        let surrounded = matches!(shape, Shape::Circle(_) | Shape::Box(_) | Shape::Highlight(_));
        let label = surrounded && text.chars().count() <= 40 && !text.contains(['\n', '[']);
        let still = cx.theme().reduced_motion();
        let mut note = Self::blank(mark.id, label, about, comes, still);
        // An arrow comes from its words: they are at its tail.
        let first = if matches!(shape, Shape::Arrow(_)) { Side::Below } else { Side::Right };
        let mosts = if text.chars().count() > 420 { WIDEST } else { WIDE };
        for most in mosts {
            note.most = most;
            note.size = note.laid(text, window, cx).1;
            note.finds_its_place(around, first);
            let level = note.place.left() >= about.right() || note.place.right() <= about.left();
            if first == Side::Below || level && note.covers(around) < 1. {
                break;
            }
            // Beside it nowhere: as wide as can be.
            note.most = mosts[0];
        }
        note.says(text, comes, window, cx);
        note.finds_its_place(around, first);
        if !still {
            // As much askew for a long one as for a short one, at its end.
            note.tilt.set(-(1100. / f32::from(note.size.width)).min(5.));
            if label {
                note.tilt.set(0.);
            }
        }
        note.here.go(1., How::SHOW, comes);
        note.grows.go(1., How::POP, comes);
        note.tilt.go(0., How::POP, comes);
        let (wide, high) = note.room_for(comes);
        note.wide.set(wide);
        note.high.set(high);
        note
    }

    fn pads(&self) -> (f32, f32) {
        if self.label { LABEL_PAD } else { PAD }
    }

    fn line_high(&self) -> f32 {
        if self.label { LABEL_LINE } else { LINE }
    }

    /// The words of `text` in their places, and what all of them take.
    fn laid(&self, text: &str, window: &Window, cx: &App) -> (Vec<Laid>, Size<Pixels>) {
        let family = cx.theme().font_family();
        let letters = px(if self.label { tokens::TEXT_XS } else { tokens::TEXT_SM });
        let shaped = |text: &str, strong: bool| {
            let weight = if strong || self.label { FontWeight::MEDIUM } else { FontWeight::NORMAL };
            let run = TextRun {
                len: text.len(),
                font: Font { family: family.clone(), weight, ..window.text_style().font() },
                color: gpui::black(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let text = text.to_string().into();
            window.text_system().shape_line(text, letters, &[run], None)
        };
        let space = shaped("a a", false).width - shaped("aa", false).width;
        let high = px(self.line_high());
        let (pad, over) = self.pads();
        let most = px(self.most - 2. * pad);
        let mut laid = Vec::new();
        let (mut widest, mut y) = (px(0.), px(over));
        for line in text.trim().lines() {
            if line.trim().is_empty() {
                y += high / 2.;
                continue;
            }
            let line = line.trim();
            let line = line.strip_prefix("- ").map_or(line.to_string(), |line| format!("• {line}"));
            let mut x = px(0.);
            for piece in pieces(&line) {
                let mut left = piece.text.as_str();
                let mut joined = piece.joined;
                while !left.is_empty() {
                    let mut word = left;
                    let mut drawn = shaped(word, piece.strong);
                    // Longer than a line, as a path is: cut where it fits.
                    while drawn.width > most {
                        let fits = f32::from(most) / f32::from(drawn.width);
                        let count = word.chars().count();
                        let kept = ((count as f32 * fits) as usize).clamp(1, count - 1);
                        let end = word.char_indices().nth(kept).map_or(word.len(), |(end, _)| end);
                        word = &word[..end];
                        drawn = shaped(word, piece.strong);
                    }
                    let gap = if joined || x == px(0.) { px(0.) } else { space };
                    if x > px(0.) && x + gap + drawn.width > most {
                        (x, y) = (px(0.), y + high);
                    } else {
                        x += gap;
                    }
                    let place = point(px(pad) + x, y);
                    x += drawn.width;
                    widest = widest.max(x);
                    let part = Piece { text: word.to_string(), joined, ..piece.clone() };
                    laid.push((part, drawn, place));
                    left = &left[word.len()..];
                    joined = true;
                }
            }
            y += high;
        }
        let size = size(px(f32::from(widest).ceil() + 2. * pad), y + px(over));
        (laid, size)
    }

    /// Says `text`: the words it had already stay, the others come.
    pub fn says(&mut self, text: &str, now: Instant, window: &Window, cx: &App) -> bool {
        if self.text == text && !self.words.is_empty() {
            return false;
        }
        let (laid, size) = self.laid(text, window, cx);
        let same = self
            .words
            .iter()
            .zip(&laid)
            .take_while(|(word, (piece, ..))| word.piece == *piece)
            .count();
        self.words.truncate(same);
        let mut comes = self.words.last().map_or(self.comes + FIRST, |word| word.comes + APART);
        comes = comes.max(now);
        if self.label || self.still {
            comes = now;
        }
        // A label is all there at once, but for the time it takes to open.
        let opens = self.label && !self.still && self.words.is_empty();
        for (at, (piece, line, place)) in laid.into_iter().enumerate() {
            let (x, y) = (f32::from(place.x), f32::from(place.y));
            if let Some(word) = self.words.get_mut(at) {
                word.x.go(x, How::WORD_MOVE, now);
                word.y.go(y, How::WORD_MOVE, now);
                word.line = line;
                continue;
            }
            // Its end comes with a word that is cut or has an arrow.
            let alone = !piece.joined && !self.label && !self.still;
            if at > same && alone {
                comes += APART;
            }
            let all = self.label || self.still;
            let mut word = Word {
                piece,
                line,
                x: Value::new(x),
                y: Value::new(y),
                comes,
                shown: Value::new(if all { 1. } else { 0. }),
                lift: Value::new(if all { 0. } else { 7. }),
            };
            if opens {
                word.shown.set(0.);
                word.shown.go_after(Duration::from_millis(80), 1., How::SHOW, comes);
            }
            word.shown.go(1., How::WORD_SHOW, comes);
            word.lift.go(0., How::WORD_IN, comes);
            self.words.push(word);
        }
        self.text = text.to_string();
        self.size = size;
        true
    }

    /// The room its words take, up to those that come soon.
    fn room_for(&self, now: Instant) -> (f32, f32) {
        let (pad, over) = self.pads();
        let all = self.words.iter().all(|word| word.comes <= now + AHEAD);
        if all {
            return (f32::from(self.size.width), f32::from(self.size.height));
        }
        self.words
            .iter()
            .filter(|word| word.comes <= now + AHEAD)
            .map(|word| {
                (
                    word.x.target() + f32::from(word.line.width) + pad,
                    word.y.target() + self.line_high() + over,
                )
            })
            .fold((36f32, self.line_high() + 2. * over), |most, room| {
                (most.0.max(room.0), most.1.max(room.1))
            })
    }

    /// Goes beside what it is about, over nothing else.
    fn finds_its_place(&mut self, around: &Around, first: Side) {
        let mut taken = around.taken.to_vec();
        taken.extend(around.written);
        let place = lines::beside(self.about, self.size, around.room, &taken, first);
        let origin = place.origin.map(|at| snapped(at, around.scale));
        self.place = Bounds::new(origin, self.size);
        taken.push(self.about);
        let number = size(px(NUMBER), px(NUMBER));
        let folded = lines::beside(self.about, number, around.room, &taken, Side::Right);
        self.folded_at = Bounds::new(folded.origin.map(|at| snapped(at, around.scale)), number);
    }

    /// How much of other things it is over.
    fn covers(&self, around: &Around) -> f32 {
        around.taken.iter().chain(&around.written).map(|it| lines::over(&self.place, it)).sum()
    }

    /// Steps out of the way when something else to show is under it now, or
    /// its words take more room.
    pub fn makes_room(&mut self, about: Bounds<Pixels>, around: &Around, now: Instant) -> bool {
        let covers = |place: &Bounds<Pixels>| {
            lines::over(place, &about) + around.taken.iter().map(|it| lines::over(place, it)).sum::<f32>()
        };
        let moved = about != self.about;
        let is = Bounds::new(self.place.origin, self.size);
        let out = lines::kept_in(is, around.room) != is;
        if !moved && !out && (is == self.place || covers(&is) < 1.) && covers(&is) < 1. {
            self.place = is;
            return false;
        }
        let was = self.place;
        self.about = about;
        self.finds_its_place(around, Side::Right);
        // As good as where it is: it stays.
        if !moved && !out && covers(&self.place) + 1. >= covers(&is) {
            self.place = is;
            return false;
        }
        let away = was.origin - self.place.origin;
        if away == Point::default() {
            return false;
        }
        for (value, away) in [(&mut self.x, away.x), (&mut self.y, away.y)] {
            let from = value.value(now) + f32::from(away);
            value.set(from);
            value.go(0., How::FOLD, now);
            if self.still {
                value.set(0.);
            }
        }
        true
    }

    /// What it takes of the screen: its place, or that of its number.
    pub fn takes(&self) -> Bounds<Pixels> {
        if self.open.target() > 0.5 { self.place } else { self.folded_at }
    }

    /// It is the `number`th of that many: all but the last two fold into
    /// their number, and open while they are held.
    pub fn is_one_of(&mut self, number: usize, said: usize, now: Instant) -> bool {
        self.number = number;
        let open = if number + 2 <= said && !self.held { 0. } else { 1. };
        if (self.open.target() - open).abs() < f32::EPSILON {
            return false;
        }
        let how = if open > 0.5 { How::CARD } else { How::FOLD };
        self.open.go(open, how, now);
        if self.still {
            self.open.set(open);
        }
        true
    }

    /// Whether the user's pointer is on it, or on its way to its buttons.
    pub fn is_under(&self, at: Point<Pixels>) -> bool {
        if self.leaves || self.here.target() < 0.5 {
            return false;
        }
        if self.open.target() < 0.5 {
            return self.folded_at.dilate(px(5.)).contains(&at);
        }
        if !self.held {
            return self.place.contains(&at);
        }
        self.place.union(&self.buttons_at).dilate(px(3.)).contains(&at)
            || self.folded_at.dilate(px(5.)).contains(&at)
    }

    /// Has it stay under the user's pointer, with its buttons. Whether it is
    /// held.
    pub fn holds(&mut self, under: bool, around: &Around, now: Instant) -> bool {
        if under {
            self.left = None;
            if !self.held {
                self.held = true;
                self.buttons_at = self.room_for_buttons(around);
                // Once it is open.
                let opens = self.open.target() < 0.5;
                let wait = Duration::from_millis(if opens { 220 } else { 70 });
                self.buttons.go_after(wait, 1., How::SHOW, now);
            }
        } else if self.held && now >= *self.left.get_or_insert(now) + LEFT {
            self.lets_go(now);
        }
        self.held
    }

    fn lets_go(&mut self, now: Instant) {
        (self.held, self.left) = (false, None);
        self.buttons.go(0., How::HIDE, now);
    }

    /// Just under it, or over it, where that hides the least of the others.
    fn room_for_buttons(&self, around: &Around) -> Bounds<Pixels> {
        let area = size(px(BUTTONS.0), px(BUTTONS.1));
        let (under, above) = (self.place.bottom() + px(6.), self.place.top() - px(6.) - area.height);
        let (left, right) = (self.place.left(), self.place.right() - area.width);
        let mut best = (f32::INFINITY, Bounds::new(point(left, under), area));
        for (x, y) in [(left, under), (right, under), (left, above), (right, above)] {
            let place = Bounds::new(point(x, y), area);
            let others = around.taken.iter().chain(&around.written).filter(|it| **it != self.place);
            let hides = others.map(|it| lines::over(&place, it)).sum::<f32>()
                + if lines::kept_in(place, around.room) == place { 0. } else { 1e5 };
            if hides + 1. < best.0 {
                best = (hides, place);
            }
        }
        best.1
    }

    pub fn is_held(&self) -> bool {
        self.held
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn is_copied(&mut self, now: Instant) {
        self.copied = Some(now);
    }

    /// Whether its button says that it was copied.
    pub fn was_copied(&self, now: Instant) -> bool {
        self.copied.is_some_and(|at| now < at + COPIED)
    }

    /// It goes: it only fades.
    pub fn goes(&mut self, at: Instant) {
        if !self.leaves {
            self.leaves = true;
            self.lets_go(at);
            self.here.go(0., How::WORD_OUT, at);
        }
    }

    pub fn moves(&self, now: Instant) -> bool {
        let words = self.words.last().is_some_and(|word| now < word.comes + Duration::from_secs(1));
        words
            || self.copied.is_some_and(|at| now < at + COPIED + Duration::from_millis(50))
            || self.buttons.moves()
            || [&self.x, &self.y, &self.wide, &self.high, &self.here, &self.grows, &self.tilt, &self.open]
                .iter()
                .any(|value| value.moves())
            || self.words.iter().any(|word| word.x.moves() || word.y.moves())
    }

    /// How much its buttons are there.
    pub fn buttons(&mut self, now: Instant) -> f32 {
        self.buttons.value(now) * self.here.value(now)
    }

    /// Where its links are, while it can be pressed.
    pub fn links(&self) -> Vec<(Bounds<Pixels>, SharedString)> {
        if !self.held {
            return Vec::new();
        }
        self.words
            .iter()
            .filter_map(|word| {
                let link = word.piece.link.clone()?;
                let at = point(px(word.x.target()), px(word.y.target()));
                let area = size(word.line.width, px(self.line_high()));
                Some((Bounds::new(self.place.origin + at, area), link))
            })
            .collect()
    }

    /// Draws it as it is at `now`.
    pub fn paint(&mut self, now: Instant, window: &mut Window, cx: &mut App) {
        let opacity = self.here.value(now);
        if opacity < 0.004 {
            return;
        }
        // As its words come, it makes room for them.
        if now >= self.comes {
            let (wide, high) = self.room_for(now);
            self.wide.go(wide, How::LEAD, now);
            self.high.go(high, How::LEAD, now);
        }
        let shift = point(px(self.x.value(now)), px(self.y.value(now)));
        let origin = self.place.origin + shift;
        let full = Bounds::new(
            origin,
            size(px(self.wide.value(now)), px(self.high.value(now))),
        );
        let open = self.open.value(now).max(0.);
        let between = |from: Pixels, to: Pixels| from + (to - from) * open;
        let folded = self.folded_at;
        let area = Bounds::new(
            point(
                between(folded.origin.x, full.origin.x),
                between(folded.origin.y, full.origin.y),
            ),
            size(
                between(folded.size.width, full.size.width).max(px(1.)),
                between(folded.size.height, full.size.height).max(px(1.)),
            ),
        );
        // It comes from what it is about.
        let toward = self.about.center();
        let turn = Turn {
            around: point(
                toward.x.clamp(self.place.left(), self.place.right()),
                toward.y.clamp(self.place.top(), self.place.bottom()),
            ),
            size: self.grows.value(now),
            tilt: self.tilt.value(now),
        };
        let theme = cx.theme();
        let (colors, shadows) = (theme.colors(), theme.shadows());
        let (ground, ink) = if self.label {
            (colors.tooltip_bg, colors.tooltip_fg)
        } else {
            (colors.surface, colors.ink)
        };
        let (soft, blue) = (colors.ink_2, colors.accent_ink);
        let (accent, on_accent) = (colors.accent, colors.on_accent);
        let edge = [tokens::ShadowLayer {
            x: 0.,
            y: 0.,
            blur: 0.,
            spread: 1.,
            color: colors.tooltip_border,
            token: None,
        }];
        let radius = if self.label { tokens::RADIUS_CHIP } else { tokens::RADIUS_CARD };
        Surface {
            area,
            radius: radius + (NUMBER / 2. - radius) * (1. - open.min(1.)),
            turn,
            color: mix(accent, ground, open).into(),
            shadows: if self.label { &edge } else { shadows.raised },
            opacity,
        }
        .paint(window);

        let titled = self.words.first().is_some_and(|word| word.piece.strong)
            && self.words.iter().any(|word| !word.piece.strong);
        let high = px(self.line_high());
        // They go before it is folded, and come once it is open.
        let shown = ((open - 0.55) / 0.4).clamp(0., 1.) * opacity;
        let mask = Some(ContentMask { bounds: area.dilate(px(1.)) });
        window.with_content_mask(mask.filter(|_| open < 0.999), |window| {
            for word in &mut self.words {
                let shown = word.shown.value(now) * shown;
                if shown < 0.004 {
                    continue;
                }
                let place = point(px(word.x.target()), px(word.y.target()));
                let moved = point(
                    px(word.x.value(now)) - place.x,
                    px(word.y.value(now) + word.lift.value(now)) - place.y,
                );
                let place = self.place.origin + place;
                let away = turn.at(place + shift + moved) - place;
                let color = Hsla::from(match &word.piece {
                    Piece { link: Some(_), .. } => blue,
                    Piece { strong: false, .. } if titled => soft,
                    _ => ink,
                })
                .opacity(shown);
                let spot = Spot { place, away, settled: 1., high };
                surface::word(&word.line, &spot, color, None, window, cx);
                if word.piece.link.is_some() && !word.piece.text.ends_with('↗') {
                    let under = Bounds::new(
                        place + away + point(px(0.), high - px(3.5)),
                        size(word.line.width, px(1.)),
                    );
                    let straight = Turn { around: under.origin, size: 1., tilt: 0. };
                    surface::fill(under, 0., color.opacity(0.45), &straight, window);
                }
            }
        });
        let folded_shown = ((0.5 - open) / 0.4).clamp(0., 1.) * opacity;
        if folded_shown > 0.004 && self.number > 0 {
            let text = self.number.to_string();
            let run = TextRun {
                len: text.len(),
                font: Font {
                    family: cx.theme().font_family(),
                    weight: FontWeight::SEMIBOLD,
                    ..window.text_style().font()
                },
                color: gpui::black(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let letters = px(tokens::TEXT_2XS);
            let line = window.text_system().shape_line(text.into(), letters, &[run], None);
            let place = point(area.center().x - line.width / 2., area.center().y - px(8.));
            let color = Hsla::from(on_accent).opacity(folded_shown);
            let spot = Spot { place, away: Point::default(), settled: 1., high: px(16.) };
            surface::word(&line, &spot, color, None, window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOM: Size<Pixels> = size(px(1200.), px(800.));

    /// A note of that size about something, beside those there are.
    fn placed(about: Bounds<Pixels>, wide: f32, notes: &[Note], now: Instant) -> Note {
        let mut note = Note::blank(notes.len() as u64, false, about, now, false);
        note.size = size(px(wide), px(32.));
        note.here.set(1.);
        let taken: Vec<_> = notes.iter().map(Note::takes).chain([about]).collect();
        let room = Bounds::new(Point::default(), ROOM);
        note.finds_its_place(&Around { room, taken: &taken, written: None, scale: 1.25 }, Side::Right);
        note
    }

    #[test]
    fn earlier_notes_fold_and_open_under_the_pointer() {
        let start = Instant::now();
        let at = |after: u64| start + Duration::from_millis(after);
        let row = |order: usize| Bounds::new(point(px(80.), px(100. + 40. * order as f32)), size(px(300.), px(20.)));
        let mut notes: Vec<Note> = Vec::new();
        for order in 0..4 {
            let note = placed(row(order), 260., &notes, start);
            notes.push(note);
            let said = notes.len();
            for (order, note) in notes.iter_mut().enumerate() {
                note.is_one_of(order + 1, said, start);
            }
        }
        let folded = |notes: &[Note]| notes.iter().map(|note| note.open.target() < 0.5).collect::<Vec<_>>();
        assert_eq!(folded(&notes), [true, true, false, false]);
        for (order, note) in notes.iter().enumerate() {
            assert!((0..4).all(|other| !note.takes().intersects(&row(other))), "{order}");
            assert!(notes[..order].iter().all(|other| !note.takes().intersects(&other.takes())));
        }

        // Its number is under the pointer: it opens, and stays while the
        // pointer goes to its buttons.
        let room = Bounds::new(Point::default(), ROOM);
        let around = Around { room, taken: &[], written: None, scale: 1.25 };
        let note = &mut notes[0];
        assert!(note.is_under(note.folded_at.center()) && !note.is_under(note.place.center()));
        let mut goes = |under: Option<Point<Pixels>>, now: Instant| {
            let under = under.is_some_and(|at| note.is_under(at));
            note.holds(under, &around, now);
            note.is_one_of(1, 4, now);
            (note.open.target() > 0.5, note.place.center(), note.buttons_at.center())
        };
        let (open, words, _) = goes(Some(point(px(390.), px(110.))), at(0));
        assert!(open);
        assert!(goes(Some(words), at(300)).0);
        let buttons = goes(None, at(400)).2;
        assert!(goes(Some(buttons), at(500)).0);
        assert!(goes(None, at(900)).0);
        assert!(!goes(None, at(1100)).0);
    }

    #[test]
    fn it_keeps_its_place_as_answers_come_and_go() {
        let now = Instant::now();
        let about = Bounds::new(point(px(80.), px(300.)), size(px(300.), px(20.)));
        let right = Bounds::new(point(px(382.), px(280.)), size(px(500.), px(200.)));
        let room = Bounds::new(Point::default(), ROOM);
        let around = |written| Around { room, taken: &[], written, scale: 1. };
        // One is written, or about to be: it comes elsewhere.
        let mut note = placed(about, 260., &[], now);
        assert!(note.place.intersects(&right));
        note.finds_its_place(&around(Some(right)), Side::Right);
        assert!(!note.place.intersects(&right));
        let kept = note.place;
        for written in [None, Some(right), Some(kept), None] {
            assert!(!note.makes_room(about, &around(written), now));
            assert_eq!(note.place, kept);
        }
    }

    #[test]
    fn it_folds_and_opens_without_a_jump() {
        let start = Instant::now();
        let about = Bounds::new(point(px(80.), px(100.)), size(px(300.), px(20.)));
        let mut note = placed(about, 260., &[], start);
        let (mut now, mut was) = (start, note.open.value(start));
        for frame in 0u32..400 {
            // Turned around before it is there, again and again.
            note.is_one_of(1, if frame / 11 % 2 == 0 { 4 } else { 1 }, now);
            now += Duration::from_micros([6060, 6060, 16_600, 2000][frame as usize % 4]);
            let is = note.open.value(now);
            assert!((is - was).abs() < 0.2, "{was} to {is}");
            was = is;
        }
    }

    fn shown(line: &str) -> Vec<(String, bool, Option<String>)> {
        pieces(line)
            .into_iter()
            .map(|piece| {
                let text = if piece.joined { format!("+{}", piece.text) } else { piece.text };
                (text, piece.strong, piece.link.map(|link| link.to_string()))
            })
            .collect()
    }

    #[test]
    fn words_are_read_as_an_agent_writes_them() {
        let plain = |text: &str| (text.to_string(), false, None);
        assert_eq!(shown("Due  Friday."), [plain("Due"), plain("Friday.")]);
        assert_eq!(
            shown("**Due yesterday**, see `web.rs`"),
            [
                ("Due".into(), true, None),
                ("yesterday".into(), true, None),
                plain("+,"),
                plain("see"),
                plain("web.rs"),
            ]
        );
        let link = Some("https://example.com/retry".to_string());
        assert_eq!(
            shown("[The guide](https://example.com/retry) helps."),
            [
                ("The".into(), false, link.clone()),
                ("guide".into(), false, link.clone()),
                ("+\u{2009}↗".into(), false, link.clone()),
                plain("helps."),
            ]
        );
        assert_eq!(
            shown("See https://example.com/retry."),
            [
                plain("See"),
                ("example.com/retry".into(), false, link.clone()),
                ("+\u{2009}↗".into(), false, link),
                plain("+."),
            ]
        );
    }

    #[test]
    fn only_pages_and_addresses_open() {
        assert!(opens("https://example.com") && opens("mailto:someone@example.com"));
        for link in ["file:///C:/Windows", "javascript:alert(1)", "C:\\a.exe", "example", "ms-settings:"] {
            assert!(!opens(link), "{link}");
            assert!(shown(&format!("[this]({link})")).iter().all(|(.., link)| link.is_none()));
        }
    }
}
