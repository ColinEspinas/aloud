//! What the agent answers in writing, on the screen itself: large words that
//! come out of the ball, where there is room.
//!
//! [`reading`] tells the words from what the agent writes, [`page`] where each
//! goes and how many are shown, [`halo`] the light around them. Here they
//! come, stay for as long as they take to be read, and go.

mod halo;
mod page;
mod reading;

pub use reading::opens;

use self::{
    halo::{Halo, Letters, Shape},
    page::{AROUND_CODE, Cut, Hand, LARGE, MOST, Page, Placed},
    reading::{End, Line, Mark, Word},
};
use crate::{
    ball::Spot,
    home::Home,
    motion::{How, Value},
    native::{self, Key, Screen},
    pill,
    saying::drawn as letter,
};
use ::screen::machine::Point as Pixel;
use conversation::{Command, Status};
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, IconName, Kbd, Mode, elevation,
    motion::mix,
    tokens::{self, Palette, Shadows},
    toned,
};
use gpui::{
    AnyElement, App, Bounds, ClipboardItem, Context, Entity, Font, FontWeight, GlyphId, Hsla,
    InteractiveElement as _, IntoElement, LineLayout, ParentElement as _, Pixels, Point,
    RenderImage, Rgba, StatefulInteractiveElement as _, Styled as _, TextRun, Window, canvas, div,
    fill, point, px, rgb, size,
};
use speech::Language;
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

/// What the answer asks of the sheet it is on.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Wants {
    /// There is something to show on this screen.
    pub shows: bool,
    /// The user's pointer is on it: it can be pressed.
    pub held: bool,
    /// It changed: the sheet is to be drawn again.
    pub changed: bool,
    /// Where it wants the ball, and how wide, in the pixels of the desktop.
    pub ball: Option<(Spot, f32)>,
}

/// The ball beside the first line, and from its left to the words.
const BALL: f32 = 34.;
const TO_WORDS: f32 = 48.;
/// The widest a line is: past it, the next is harder to find.
const WIDEST: f32 = 620.;
/// From the edges of its room to what is written.
const INSIDE: f32 = 16.;
/// What is left at the top and the bottom of the screen.
const TOP: f32 = 64.;
const BOTTOM: f32 = 84.;
/// Where it is when the screen isn't looked at: this far from its top, as a
/// share of its height.
const FIXED: f32 = 0.2;
/// The weight of the letters, and what is taken between them, for their size.
const WEIGHT: f32 = 500.;
const STRONG: f32 = 660.;
const TIGHT: f32 = -0.011;

/// Between two words that come, at most and at least, and the longest one
/// waits when many came at once.
const PAUSE: Duration = Duration::from_millis(46);
const LETTER: Duration = Duration::from_millis(4);
const BREATH: Duration = Duration::from_millis(110);
const LATEST: Duration = Duration::from_millis(900);
/// Between two words that go.
const GOING: Duration = Duration::from_millis(5);
/// How far below its place a word comes from, and above it goes to, for its
/// letters.
const RISE: f32 = 0.42;
const LIFT: f32 = 0.3;

/// How long an answer stays once all of it is there: this, and as much for
/// each word, and for what takes longer than reading.
const STAYS: Duration = Duration::from_millis(2600);
const A_WORD: Duration = Duration::from_millis(280);
const TO_USE: Duration = Duration::from_millis(4000);
const TO_ASK: Duration = Duration::from_millis(7000);
/// Once the user's pointer has left it, at least.
const LET_GO: Duration = Duration::from_millis(1600);
/// The pointer is on it from then on: it may only go across.
const RESTS: Duration = Duration::from_millis(90);
/// The agent paused: its last word is whole, sooner after a sentence. The end
/// of its turn may be told seconds after its last word.
const PAUSED: Duration = Duration::from_millis(240);
const ENDED: Duration = Duration::from_millis(80);
const COPIED: Duration = Duration::from_millis(1500);

/// The lights of the ball, that a word has as it comes.
const TINTS: [u32; 5] = [0xf0_6f_ae, 0xd0_77_e6, 0x9d_7f_f2, 0x6f_93_f7, 0x4a_9d_f8];

/// What was pressed, told by the elements to the answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pressed {
    More,
    Copied,
    Close,
}

/// A place to write in, in the points of the sheet.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Seat {
    /// The left of the words, and the top of the first line.
    x: f32,
    y: f32,
    width: f32,
    /// The words are on the screen itself, without a surface. The color
    /// under them.
    under: Option<[u8; 3]>,
}

/// Letters in their place, with the light around them.
struct Drawn {
    placed: Placed,
    layout: Arc<LineLayout>,
    halo: Option<Halo>,
    /// It has none, and is to.
    unlit: bool,
}

/// A word that is shown.
struct Shown {
    drawn: Drawn,
    /// What its line of a list begins with, when it is the first of it.
    mark: Option<Drawn>,
    /// How much it is there, how far it is from its place (1 below, -1 above),
    /// how much of the ball's light it still has.
    there: Value,
    away: Value,
    light: Value,
}

/// What the letters of a word depend on: what is written, whether it is
/// strong, whether it is code, and how large it is.
type Known = (String, bool, bool, u32);

/// An answer, or what came of it since it was last put away.
struct Written {
    answer: u64,
    /// Where it begins in what the agent wrote.
    from: usize,
    text: String,
    end: End,
    /// How much there was of all the agent wrote when that last changed, and
    /// when that was.
    grew: (usize, Instant),
    /// How many times the rest was asked for out loud.
    more: u32,
    seat: Seat,
    lines: Vec<Line>,
    page: Page,
    cut: Cut,
    shown: Vec<Shown>,
    /// The layouts known, by word.
    known: HashMap<Known, Arc<LineLayout>>,
    /// The rest is to be shown, once it is drawn.
    opens: bool,
    opened: bool,
    /// The first word shown: those before it were read.
    first: usize,
    /// When the last word comes, and when all is read.
    last: Instant,
    read: Instant,
    leaves: Option<Instant>,
    /// How far up it went to have room.
    lift: Value,
    surface: Value,
    room: Value,
    wide: Value,
    high: Value,
    offer: Value,
    tools: Value,
    /// Since when the pointer is on it.
    over: Option<Instant>,
    held: bool,
    copied: Option<Instant>,
    /// What the pointer holds, in the points of the sheet.
    region: Bounds<Pixels>,
}

/// The written answer, on one screen.
pub struct Answer {
    screen: Screen,
    letters: Option<Letters>,
    /// The last is the one being written, or read.
    written: Vec<Written>,
    /// How much of which answer was put away.
    put_away: (u64, usize),
    pressed: Rc<RefCell<Vec<Pressed>>>,
    /// The keys that were down, and when Escape last was.
    escape: bool,
    down: bool,
    escaped: Option<Instant>,
    /// The engine was told that there is a rest to ask for.
    offers: bool,
    /// Pictures that aren't painted any more.
    old: Vec<Arc<RenderImage>>,
}

impl Answer {
    pub fn new(screen: Screen) -> Self {
        Self {
            screen,
            letters: None,
            written: Vec::new(),
            put_away: (0, 0),
            pressed: Rc::default(),
            escape: false,
            down: false,
            escaped: None,
            offers: false,
            old: Vec::new(),
        }
    }

    /// Takes in what is written, and where the user's pointer is, in the
    /// pixels of the desktop.
    pub fn look(&mut self, home: &Home, pointer: Option<Spot>, now: Instant) -> Wants {
        let mut changed = false;
        let told = home.shown.view.written.as_ref();
        for written in self
            .written
            .iter_mut()
            .filter(|written| written.leaves.is_none())
        {
            if told.is_none_or(|told| told.answer != written.answer) {
                written.leave(now);
                changed = true;
            }
        }
        if let Some(told) = told {
            let from = if self.put_away.0 == told.answer {
                self.put_away.1
            } else {
                0
            };
            let more = told
                .text
                .get(from..)
                .is_some_and(|text| !text.trim().is_empty());
            match self
                .written
                .last_mut()
                .filter(|written| written.leaves.is_none())
            {
                Some(written) => {
                    changed |= written.ends(told, now) != written.end
                        || written.from + written.text.len() != told.text.len();
                    if written.more != told.more {
                        written.more = told.more;
                        written.opens = true;
                        changed = true;
                    }
                }
                None if more => {
                    if let Some(seat) = self.seat(home) {
                        self.written
                            .push(Written::new(told.answer, from, told.more, seat, now));
                        changed = true;
                    }
                }
                None => {}
            }
        }
        changed |= self.takes_presses(home, now);
        let at = pointer.map(|(x, y)| {
            point(
                px((x - self.screen.whole.x as f32) / self.screen.scale),
                px((y - self.screen.whole.y as f32) / self.screen.scale),
            )
        });
        let still = |written: &Written| written.leaves.is_none();
        if let Some(written) = self.written.last_mut().filter(|written| still(written)) {
            changed |= written.is_held(at, now);
            if written.is_read(now) {
                self.put_away = (written.answer, written.from + written.text.len());
                written.leave(now);
                changed = true;
            }
        }
        let old = &mut self.old;
        self.written.retain_mut(|written| {
            let gone = written.is_gone(now);
            if gone {
                changed = true;
                old.extend(written.shown.drain(..).flat_map(Shown::pictures));
            }
            !gone
        });
        let current = self.written.last().filter(|written| still(written));
        let offers = current.is_some_and(|written| written.cut.left > 0);
        if offers != self.offers {
            self.offers = offers;
            home.tell(Command::Offers(offers));
        }
        // It is there, and clear, before the first word.
        let expected = home.is_written()
            && matches!(
                home.shown.view.status,
                Status::Thinking | Status::Working | Status::Speaking
            )
            && self.seat(home).is_some();
        Wants {
            shows: !self.written.is_empty() || expected,
            held: current.is_some_and(|written| written.held),
            changed,
            ball: current.map(|written| {
                let middle = written.ball();
                let across = |at: Pixels| f32::from(at) * self.screen.scale;
                (
                    (
                        self.screen.whole.x as f32 + across(middle.x),
                        self.screen.whole.y as f32 + across(middle.y),
                    ),
                    BALL * self.screen.scale,
                )
            }),
        }
    }

    /// What it takes of the sheet, or will, before anything is written too: it
    /// doesn't change while an answer is written. What is drawn beside things
    /// is better out of it.
    pub fn takes(&self, home: &Home) -> Option<Bounds<Pixels>> {
        let mut current = self.written.iter().filter(|written| written.leaves.is_none());
        let seat = match current.next_back() {
            Some(written) => written.seat,
            None => self.seat(home).filter(|_| home.is_written())?,
        };
        let Seat { x, y, width, .. } = seat;
        Some(Bounds::from_corners(
            point(px(x - TO_WORDS - INSIDE), px(y - INSIDE)),
            point(
                px(x + width + INSIDE),
                px(y + LARGE.line * MOST as f32 + UNDER),
            ),
        ))
    }

    /// Does what was asked of it, by the pointer or the keys.
    fn takes_presses(&mut self, home: &Home, now: Instant) -> bool {
        let pressed = std::mem::take(&mut *self.pressed.borrow_mut());
        let Some(written) = self
            .written
            .last_mut()
            .filter(|written| written.leaves.is_none())
        else {
            // The keys are the user's: none is looked at.
            return false;
        };
        let mut changed = !pressed.is_empty();
        let mut close = false;
        for pressed in pressed {
            match pressed {
                Pressed::More => written.opens = true,
                Pressed::Copied => written.copied = Some(now),
                Pressed::Close => close = true,
            }
        }
        // What the agent presses isn't for it.
        if !screen::borrows_pointer() {
            let escape = native::is_down(Key::Escape) && !home.held;
            if escape && !std::mem::replace(&mut self.escape, escape) {
                let twice = self.escaped.is_some_and(|before| now - before <= pill::TWICE);
                self.escaped = Some(now);
                if twice {
                    home.tell(Command::Stop);
                }
                // While more is written, one may be for something else.
                close |= twice || written.end != End::Going;
            }
            self.escape = escape;
            let down = native::is_down(Key::Down);
            if down && !std::mem::replace(&mut self.down, down) && written.cut.left > 0 {
                written.opens = true;
                changed = true;
            }
            self.down = down;
        }
        if close {
            // None of it comes back, whatever is added to it.
            self.put_away = (written.answer, usize::MAX);
            written.leave(now);
            changed = true;
        }
        changed
    }

    /// Where to write, when it is on this screen.
    fn seat(&self, home: &Home) -> Option<Seat> {
        let Screen { whole, scale, .. } = self.screen;
        let (wide, high) = (whole.width as f32 / scale, whole.height as f32 / scale);
        if let Some(room) = home.shown.room.filter(|_| home.settings.acts)
            && whole.has(room.area.middle())
        {
            let area = room.area;
            let x = (area.x - whole.x) as f32 / scale + INSIDE + TO_WORDS;
            let width = area.width as f32 / scale - 2. * INSIDE - TO_WORDS;
            return Some(Seat {
                x: self.on_pixels(x),
                y: self.on_pixels((area.y - whole.y) as f32 / scale + INSIDE),
                width: width.min(WIDEST),
                under: room.calm.then_some(room.under),
            });
        }
        // Not known, it is on the screen the pill is on.
        let somewhere = home
            .shown
            .room
            .filter(|_| home.settings.acts)
            .is_some_and(|room| {
                native::screens()
                    .iter()
                    .any(|screen| screen.whole.has(room.area.middle()))
            });
        let ours = match home.ball.borrow().covered() {
            Some([left, top, right, bottom]) => whole.has(Pixel {
                x: ((left + right) / 2.) as i32,
                y: ((top + bottom) / 2.) as i32,
            }),
            // The main one begins at 0, 0.
            None => (whole.x, whole.y) == (0, 0),
        };
        (ours && !somewhere).then(|| {
            let width = (wide - 2. * INSIDE - TO_WORDS).min(WIDEST);
            Seat {
                x: self.on_pixels((wide - width + TO_WORDS) / 2.),
                y: self.on_pixels((high * FIXED).max(TOP + INSIDE)),
                width,
                under: None,
            }
        })
    }

    /// The nearest place that is on whole pixels.
    fn on_pixels(&self, at: f32) -> f32 {
        (at * self.screen.scale).round() / self.screen.scale
    }

    /// Whether words are on their way.
    pub fn words_come(&self) -> bool {
        let comes = |shown: &Shown| shown.there.moves() || shown.away.moves();
        self.written.iter().any(|written| written.shown.iter().any(comes))
    }

    /// `V` is the sheet: what is pressed is told to it.
    pub fn render<V: 'static>(
        &mut self,
        home: &Entity<Home>,
        now: Instant,
        window: &mut Window,
        cx: &mut Context<V>,
    ) -> Option<AnyElement> {
        for picture in self.old.drain(..) {
            cx.drop_image(picture, Some(window));
        }
        let (told, language) = {
            let home = home.read(cx);
            (home.shown.view.written.clone(), home.language())
        };
        let letters = self.letters.get_or_insert_with(|| Letters::new(WEIGHT));
        let height = self.screen.whole.height as f32 / self.screen.scale;
        let mut moves = false;
        let mut drawn = Vec::new();
        for written in &mut self.written {
            if let Some(told) = &told
                && told.answer == written.answer
                && written.leaves.is_none()
            {
                written.follow(told, height, now, window, cx);
            }
            written.light(letters, now, window, cx);
            drawn.push(written.draw(language, &self.pressed, now, window, cx));
            moves |= written.moves(now);
        }
        if moves {
            window.request_animation_frame();
        }
        (!drawn.is_empty()).then(|| {
            div()
                .absolute()
                .size_full()
                .children(drawn)
                .into_any_element()
        })
    }
}

/// The colors of what is written with `seat`: those that read on what is
/// under, or the application's own on its surface.
fn colors(seat: &Seat, cx: &App) -> (&'static Palette, &'static Shadows, bool) {
    let dark = match seat.under {
        Some([red, green, blue]) => {
            u32::from(red) * 77 + u32::from(green) * 150 + u32::from(blue) * 29 < 128 * 256
        }
        None => cx.theme().mode() == Mode::Dark,
    };
    if dark {
        (&tokens::DARK, &tokens::DARK_SHADOWS, true)
    } else {
        (&tokens::LIGHT, &tokens::LIGHT_SHADOWS, false)
    }
}

/// The tone of the light around words written over `under`: its own color,
/// pushed away from theirs. On something plain, it isn't seen.
fn tone(under: [u8; 3], dark: bool) -> [u8; 3] {
    let to = if dark { 0. } else { 255. };
    let luma =
        (f32::from(under[0]) * 77. + f32::from(under[1]) * 150. + f32::from(under[2]) * 29.) / 256.;
    // How far it is from being as light, or as dark, as can be.
    let far = (to - luma).abs() / 128.;
    let push = (far * 1.5 - 0.15).clamp(0., 0.8);
    under.map(|of| (f32::from(of) + (to - f32::from(of)) * push).round() as u8)
}

fn font_of(word: &Word, code: bool, cx: &App) -> Font {
    let theme = cx.theme();
    let family = if word.code || code {
        theme.mono_family()
    } else {
        theme.font_family()
    };
    let weight = match (word.strong, code) {
        (true, _) => STRONG,
        (_, true) => 400.,
        _ => WEIGHT,
    };
    Font {
        weight: FontWeight(weight),
        ..gpui::font(family)
    }
}

/// What is taken between two letters.
fn tight(word: &Word, hand: Hand) -> f32 {
    if word.code { 0. } else { hand.letters * TIGHT }
}

/// The room of a word whose letters are `layout`.
fn wide(word: &Word, layout: &LineLayout, hand: Hand) -> f32 {
    let letters: usize = layout.runs.iter().map(|run| run.glyphs.len()).sum();
    f32::from(layout.width) + letters as f32 * tight(word, hand)
}

/// The letters of `word`.
fn written(word: &Word, hand: Hand, window: &Window, cx: &App) -> Arc<LineLayout> {
    let code = hand == page::CODE;
    let text = word.written();
    // The letters of code are larger than those they are among.
    let letters = if word.code && !code {
        hand.letters * 0.92
    } else {
        hand.letters
    };
    let run = TextRun {
        len: text.len(),
        font: font_of(word, code, cx),
        color: Hsla::default(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    window
        .text_system()
        .layout_line(text, px(letters), &[run], None)
}

/// From the top of a line to where its letters stand.
fn baseline(layout: &LineLayout, line: f32) -> f32 {
    let (up, down) = (f32::from(layout.ascent), f32::from(layout.descent));
    (line - up - down) / 2. + up
}

impl Written {
    fn new(answer: u64, from: usize, more: u32, seat: Seat, now: Instant) -> Self {
        Self {
            answer,
            from,
            text: String::new(),
            end: End::Going,
            grew: (0, now),
            more,
            seat,
            lines: Vec::new(),
            page: Page::default(),
            cut: Cut::default(),
            shown: Vec::new(),
            known: HashMap::new(),
            opens: false,
            opened: false,
            first: 0,
            last: now,
            read: now + STAYS,
            leaves: None,
            lift: Value::new(0.),
            surface: Value::new(0.),
            room: Value::new(0.),
            wide: Value::new(0.),
            high: Value::new(0.),
            offer: Value::new(0.),
            tools: Value::new(0.),
            over: None,
            held: false,
            copied: None,
            region: Bounds::default(),
        }
    }

    /// The middle of the ball, in the points of the sheet: before the first
    /// line there is.
    fn ball(&self) -> Point<Pixels> {
        let first = self
            .page
            .words
            .get(self.first)
            .and_then(|word| self.page.rows.get(word.row));
        let (top, line) = first.map_or((0., LARGE.line), |row| (row.top, row.height));
        point(
            px(self.seat.x - TO_WORDS + BALL / 2.),
            px(self.seat.y - self.lift.target() + top + line / 2.),
        )
    }

    /// Takes in what was written since, and gives each new word its place and
    /// its time.
    fn follow<V>(
        &mut self,
        told: &conversation::writing::Written,
        height: f32,
        now: Instant,
        window: &mut Window,
        cx: &mut Context<V>,
    ) {
        let text = told.text.get(self.from..).unwrap_or_default();
        let end = self.ends(told, now);
        if text == self.text && end == self.end && !self.opens {
            return;
        }
        let first_words = self.shown.is_empty();
        self.text = text.into();
        self.end = end;
        self.lines = reading::read(&self.text, end);
        // A word shown because the agent had paused goes on being shown.
        let count: usize = self.lines.iter().map(|line| line.words.len()).sum();
        if count < self.shown.len() {
            self.lines = reading::read(&self.text, End::Paused);
        }
        let mut known = std::mem::take(&mut self.known);
        let mut layout = |word: &Word, hand: Hand| {
            let key = (
                word.written(),
                word.strong,
                word.code,
                hand.letters.to_bits(),
            );
            known
                .entry(key)
                .or_insert_with(|| written(word, hand, window, cx))
                .clone()
        };
        let blank = |letter: &str| Word {
            text: letter.into(),
            ..Word::default()
        };
        // A space alone may be given no width: it is what it adds.
        let mut spaces: HashMap<u32, f32> = HashMap::new();
        for hand in [LARGE, page::ITEM, page::CODE] {
            let with = f32::from(layout(&blank("n n"), hand).width);
            let without = f32::from(layout(&blank("nn"), hand).width);
            spaces.insert(
                hand.letters.to_bits(),
                with - without + hand.letters * TIGHT,
            );
        }
        self.page = page::lay(
            &self.lines,
            self.seat.width,
            &mut |word, hand| wide(word, &layout(word, hand), hand),
            &mut |hand| spaces.get(&hand.letters.to_bits()).copied().unwrap_or(5.),
        );

        // The address of a link is known after its name.
        for (shown, placed) in self.shown.iter_mut().zip(&self.page.words) {
            if shown.drawn.placed.word.link != placed.word.link {
                shown.drawn.placed.word.link.clone_from(&placed.word.link);
            }
        }
        // One that wasn't whole after all is now as it is, in its place.
        let same = self.shown.iter().zip(&self.page.words);
        let same = same
            .take_while(|(shown, placed)| shown.drawn.placed == **placed)
            .count();
        let gone = self.shown.split_off(same);
        let replaced = gone.len();

        if std::mem::take(&mut self.opens) && self.cut.left > 0 {
            self.opened = true;
            // What doesn't fit under what was read takes its place.
            let rows = self.page.rows.len();
            if self.tall(self.first, rows) > height - TOP - BOTTOM {
                self.first = self.cut.words;
            }
        }
        let most = if self.opened { self.fits(height) } else { MOST };
        self.cut = self.page.cut(self.first, most, end != End::Going);
        // What is shown stays.
        if let Some(last) = (same + replaced).min(self.page.words.len()).checked_sub(1)
            && last >= self.cut.words
        {
            let left = self.page.rows.len() - 1 - self.page.words[last].row;
            self.cut = Cut {
                words: last + 1,
                left: left.min(self.cut.left),
            };
        }
        let mut layouts = Vec::new();
        for placed in &self.page.words[self.shown.len().min(self.cut.words)..self.cut.words] {
            layouts.push(layout(&placed.word, placed.hand));
        }
        self.known = known;
        for picture in gone.into_iter().flat_map(Shown::pictures) {
            cx.drop_image(picture, Some(window));
        }
        let new = layouts.len();
        for (at, layout) in layouts.into_iter().enumerate() {
            if at < replaced {
                let mut shown = self.shows(layout, window, cx);
                shown.there.set(1.);
                shown.away.set(0.);
                shown.light.set(0.);
                self.shown.push(shown);
            } else {
                self.comes(layout, new - at, first_words && at == 0, now, window, cx);
            }
        }
        for shown in &mut self.shown[..self.first] {
            shown.goes(Duration::ZERO, now);
        }
        self.has_room(height, now);
        let words = self.cut.words - self.first;
        let to_use = self.page.words[self.first..self.cut.words]
            .iter()
            .filter(|placed| placed.word.leads || placed.hand == page::CODE)
            .count() as u32;
        self.read = self.last
            + STAYS
            + A_WORD * words as u32
            + TO_USE * to_use.min(2)
            + if self.cut.left > 0 {
                TO_ASK
            } else {
                Duration::ZERO
            };
        self.offer.go_after(
            self.last.saturating_duration_since(now) + 4 * PAUSE,
            f32::from(u8::from(self.cut.left > 0)),
            How::GROW,
            now,
        );
        if first_words
            && self.from == 0
            && !self.shown.is_empty()
            && let Some(since) = told.since
        {
            log::info!(
                "answer: its first word is drawn {:?} after the agent gave it",
                since.elapsed()
            );
        }
    }

    /// The next word comes, with `left` to come after the last one.
    fn comes(
        &mut self,
        layout: Arc<LineLayout>,
        left: usize,
        at_once: bool,
        now: Instant,
        window: &Window,
        cx: &App,
    ) {
        let at = self.shown.len();
        // At the pace of someone who speaks, faster when much is waiting.
        let pause = match at.checked_sub(1).map(|before| &self.page.words[before]) {
            None => Duration::ZERO,
            Some(before) => {
                let long = before.word.text.chars().count().min(12) as u32;
                let breath = if reading::ends_a_sentence(&before.word) {
                    BREATH
                } else {
                    Duration::ZERO
                };
                let ahead = self
                    .last
                    .saturating_duration_since(now)
                    .div_duration_f32(LATEST);
                (PAUSE + LETTER * long + breath)
                    .mul_f32((1. - ahead).max(0.1))
                    .min(LATEST / left as u32)
            }
        };
        let comes = if at_once {
            now
        } else {
            now.max(self.last + pause)
        };
        self.last = comes;
        let wait = comes - now;
        let mut shown = self.shows(layout, window, cx);
        if cx.theme().reduced_motion() {
            shown.away.set(0.);
            shown.light.set(0.);
        }
        shown.there.go_after(wait, 1., How::WORD_SHOW, now);
        shown.away.go_after(wait, 0., How::WORD_IN, now);
        shown.light.go_after(
            wait + Duration::from_millis(120),
            0.,
            How::Over(Duration::from_millis(420), tokens::EASING_OUT_STRONG),
            now,
        );
        self.shown.push(shown);
    }

    /// The next word, about to come.
    fn shows(&self, layout: Arc<LineLayout>, window: &Window, cx: &App) -> Shown {
        let at = self.shown.len();
        let placed = &self.page.words[at];
        let bare = self.seat.under.is_some();
        let drawn = |placed: Placed, layout: Arc<LineLayout>| Drawn {
            unlit: bare && placed.hand != page::CODE,
            placed,
            layout,
            halo: None,
        };
        let row = self.page.rows[placed.row];
        let first = at == 0 || self.page.words[at - 1].row != placed.row;
        let mark = row.mark.filter(|_| first).map(|mark| {
            let word = Word {
                text: match mark {
                    Mark::Dot => "•".into(),
                    Mark::Number(number) => number.to_string(),
                },
                ..Word::default()
            };
            let layout = written(&word, page::ITEM, window, cx);
            let width = wide(&word, &layout, page::ITEM);
            let x = page::INDENT - 12. - width;
            drawn(
                Placed {
                    word,
                    hand: page::ITEM,
                    x,
                    width,
                    ..placed.clone()
                },
                layout,
            )
        });
        Shown {
            drawn: drawn(placed.clone(), layout),
            mark,
            there: Value::new(0.),
            away: Value::new(1.),
            light: Value::new(1.),
        }
    }

    /// Makes the light of the words about to come: a few for each frame, as
    /// each takes a part of a millisecond.
    fn light(&mut self, letters: &Letters, now: Instant, window: &Window, cx: &App) {
        const A_FRAME: usize = 3;
        let Some(under) = self.seat.under else { return };
        let tone = tone(under, colors(&self.seat, cx).2);
        self.shown
            .iter_mut()
            .filter(|shown| shown.drawn.unlit && shown.is_near(now))
            .take(A_FRAME)
            .flat_map(|shown| [Some(&mut shown.drawn), shown.mark.as_mut()])
            .flatten()
            .for_each(|drawn| {
                drawn.unlit = false;
                drawn.halo = light(letters, &drawn.placed, &drawn.layout, tone, window, cx);
            });
    }

    /// How high the rows are from the one of the word `first` to `rows`, with
    /// what is under them.
    fn tall(&self, first: usize, rows: usize) -> f32 {
        let top = self.page.top(first);
        self.page.bottom(rows.saturating_sub(1)) - top
    }

    /// How many rows there is room for on the screen.
    fn fits(&self, height: f32) -> usize {
        let room = height - TOP - BOTTOM;
        let first = self.page.words.get(self.first).map_or(0, |word| word.row);
        (first..self.page.rows.len())
            .take_while(|row| self.tall(self.first, row + 1) <= room)
            .count()
            .max(MOST)
    }

    /// Goes up when there isn't enough room under it.
    fn has_room(&mut self, height: f32, now: Instant) {
        let Some(last) = self
            .cut
            .words
            .checked_sub(1)
            .map(|last| self.page.words[last].row)
        else {
            return;
        };
        let top = self.page.top(self.first);
        let under = if self.cut.left > 0 { UNDER } else { 0. };
        let bottom = self.seat.y + self.page.bottom(last) - top + under;
        let lift = top + (bottom - (height - BOTTOM)).max(0.);
        if (lift - self.lift.target()).abs() > 0.5 {
            self.lift.go(lift, How::CARD, now);
        }
    }

    /// Whether the pointer, at `at`, holds it: it says when that changes.
    fn is_held(&mut self, at: Option<Point<Pixels>>, now: Instant) -> bool {
        // A button that is down is for what is under.
        let over =
            at.is_some_and(|at| self.region.contains(&at)) && (self.held || !native::pressing());
        self.over = over.then(|| self.over.unwrap_or(now));
        let held = self.over.is_some_and(|since| now - since >= RESTS);
        if held {
            self.read = self.read.max(now + LET_GO);
        }
        let done = self.copied.is_some_and(|copied| now - copied >= COPIED);
        if done {
            self.copied = None;
        }
        if held == self.held {
            return done;
        }
        self.held = held;
        let to = f32::from(u8::from(held));
        // Where nothing is calm, it has its surface all along.
        if self.seat.under.is_some() {
            self.surface
                .go(to, if held { How::SHOW } else { How::LEAVE }, now);
        }
        self.room
            .go(to, if held { How::CARD } else { How::FOLD }, now);
        self.tools
            .go(to, if held { How::POP } else { How::HIDE }, now);
        true
    }

    /// Where the text is, with what was `told`.
    fn ends(&mut self, told: &conversation::writing::Written, now: Instant) -> End {
        if self.grew.0 != told.text.len() {
            self.grew = (told.text.len(), now);
        }
        let still = now - self.grew.1;
        let sentence = told.text.trim_end().ends_with(['.', '!', '?', '…']);
        if !told.going {
            End::Over
        } else if still >= if sentence { ENDED } else { PAUSED } {
            End::Paused
        } else {
            End::Going
        }
    }

    fn is_read(&self, now: Instant) -> bool {
        self.end != End::Going && !self.held && !self.shown.is_empty() && now >= self.read
    }

    /// Its words go, one after the other.
    fn leave(&mut self, now: Instant) {
        self.leaves = Some(now);
        self.held = false;
        let last = self.shown.len().saturating_sub(1) as u32;
        for (at, shown) in self.shown.iter_mut().enumerate() {
            let wait =
                (GOING * at as u32).min(Duration::from_millis(130) * at as u32 / last.max(1));
            shown.goes(wait, now);
        }
        for value in [&mut self.surface, &mut self.offer, &mut self.tools] {
            value.go(0., How::LEAVE, now);
        }
    }

    fn is_gone(&self, now: Instant) -> bool {
        self.leaves
            .is_some_and(|leaves| now - leaves >= Duration::from_millis(340))
    }

    fn moves(&self, now: Instant) -> bool {
        let words = self
            .shown
            .iter()
            .any(|shown| shown.there.moves() || shown.away.moves() || shown.light.moves());
        words
            || self.leaves.is_some() && !self.is_gone(now)
            || [
                &self.lift,
                &self.surface,
                &self.room,
                &self.wide,
                &self.high,
                &self.offer,
                &self.tools,
            ]
            .into_iter()
            .any(Value::moves)
    }

    /// The right and the bottom of what is shown at `now`, or is about to be.
    fn extent(&self, now: Instant) -> (f32, f32) {
        let (mut right, mut bottom) = (0f32, 0f32);
        for (placed, shown) in self.page.words.iter().zip(&self.shown).skip(self.first) {
            // Those that wait make no room yet.
            if shown.there.target() == 0. || !shown.is_near(now) {
                continue;
            }
            let code = placed.hand == page::CODE;
            right = right.max(if code {
                self.seat.width
            } else {
                placed.x + placed.width
            });
            bottom = bottom.max(self.page.bottom(placed.row));
        }
        (right, bottom)
    }
}

/// The room of the offer to show the rest, with what is above it.
const UNDER: f32 = 42.;
/// The bar with what can be done with it, and how far it is from it.
const TOOLS: f32 = 36.;
const TO_TOOLS: f32 = 8.;

impl Shown {
    fn pictures(self) -> impl Iterator<Item = Arc<RenderImage>> {
        [Some(self.drawn), self.mark]
            .into_iter()
            .filter_map(|drawn| Some(drawn?.halo?.picture))
    }

    fn goes(&mut self, wait: Duration, now: Instant) {
        if self.there.target() == 0. {
            return;
        }
        self.there.go_after(wait, 0., How::WORD_OUT, now);
        self.away.go_after(wait, -LIFT / RISE, How::WORD_OUT, now);
    }

    /// Whether it comes within a moment.
    fn is_near(&self, now: Instant) -> bool {
        let mut there = self.there;
        there.value(now + Duration::from_millis(150)) > 0.
    }
}

/// The light around a word.
fn light(
    letters: &Letters,
    placed: &Placed,
    layout: &LineLayout,
    tone: [u8; 3],
    window: &Window,
    cx: &App,
) -> Option<Halo> {
    let inter = window
        .text_system()
        .resolve_font(&font_of(&placed.word, false, cx));
    let tight = tight(&placed.word, placed.hand);
    let stands = baseline(layout, placed.hand.line);
    let mut shapes = Vec::new();
    let mut count = 0;
    for run in &layout.runs {
        for glyph in run.glyphs.iter() {
            let x = f32::from(glyph.position.x) + count as f32 * tight;
            count += 1;
            shapes.push(match u16::try_from(glyph.id.0) {
                Ok(id) if run.font_id == inter && !placed.word.code => Shape::Letter {
                    glyph: id,
                    x,
                    baseline: stands + f32::from(glyph.position.y),
                    size: f32::from(layout.font_size),
                },
                _ => Shape::Block {
                    x,
                    y: stands - placed.hand.letters * 0.5,
                    width: placed.hand.letters * 0.36,
                    height: placed.hand.letters * 0.46,
                },
            });
        }
    }
    letters.light(
        &shapes,
        placed.width,
        placed.hand.line,
        window.scale_factor(),
        tone,
    )
}

/// Where something is that rests at `place`, and is `away` from it for now, on
/// a screen of that scale: it comes to rest on a whole pixel, without a last
/// step.
fn stands(place: f32, away: f32, scale: f32) -> f32 {
    (place * scale).round() / scale + away
}

/// A word to paint: its letters, from there, in that color.
struct Ink {
    layout: Arc<LineLayout>,
    at: Point<Pixels>,
    tight: f32,
    color: Hsla,
    /// A line under it, that long.
    under: Option<Pixels>,
}

impl Ink {
    fn paint(&self, window: &mut Window) {
        let mut count = 0;
        let scale = window.scale_factor();
        let told = |painted: anyhow::Result<()>| {
            if let Err(error) = painted {
                log::debug!("answer: a letter isn't drawn: {error}");
            }
        };
        for run in &self.layout.runs {
            for glyph in run.glyphs.iter() {
                let at = self.at + glyph.position + point(px(count as f32 * self.tight), px(0.));
                count += 1;
                let (font, id): (_, GlyphId) = (run.font_id, glyph.id);
                let large = self.layout.font_size;
                if glyph.is_emoji {
                    told(window.paint_emoji(at, font, id, large));
                    continue;
                }
                letter(at, self.color.a, 0., scale, |at, alpha| {
                    let color = Hsla { a: alpha, ..self.color };
                    told(window.paint_glyph(at, font, id, large, color));
                });
            }
        }
        if let Some(long) = self.under {
            let line = Bounds::new(self.at + point(px(0.), px(3.)), size(long, px(1.)));
            window.paint_quad(fill(line, self.color.opacity(0.45)));
        }
    }
}

fn painted(paint: impl FnOnce(Point<Pixels>, &mut Window) + 'static) -> AnyElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| paint(bounds.origin, window),
    )
    .absolute()
    .size_full()
    .into_any_element()
}

/// A light to paint, there.
struct Lit {
    place: Bounds<Pixels>,
    picture: Arc<RenderImage>,
}

impl Lit {
    /// For the word whose line begins at `at`.
    fn of(halo: &Halo, at: Point<Pixels>) -> Self {
        Self {
            place: Bounds::new(at - point(halo.around, halo.around), halo.size),
            picture: halo.picture.clone(),
        }
    }

    fn paint(self, origin: Point<Pixels>, window: &mut Window) {
        let place = Bounds::new(self.place.origin + origin, self.place.size);
        let radii = gpui::Corners::default();
        if let Err(error) = window.paint_image(place, place, radii, self.picture, 0, false) {
            log::debug!("answer: a light isn't drawn: {error}");
        }
    }
}

impl Written {
    fn draw<V: 'static>(
        &mut self,
        language: Language,
        pressed: &Rc<RefCell<Vec<Pressed>>>,
        now: Instant,
        window: &mut Window,
        cx: &mut Context<V>,
    ) -> AnyElement {
        let (palette, shadows, _) = colors(&self.seat, cx);
        let bare = self.seat.under.is_some();
        // Where it is, and where it goes: what moves isn't on whole pixels.
        let rests = self.seat.y - self.lift.target();
        let top = self.seat.y - self.lift.value(now);
        let rising = top - rests;
        let left = self.seat.x;
        let (right, bottom) = self.extent(now);
        let scale = window.scale_factor();
        let snapped = |at: f32| (at * scale).round() / scale;

        // The surface under the words, from the first one, or once held.
        if !bare && self.leaves.is_none() && right > 0. {
            let first = self.surface.target() == 0.;
            if first {
                self.wide.set(right);
                self.high.set(bottom);
            }
            self.surface.go(1., How::SHOW, now);
            self.wide.go(right, How::LEAD, now);
            self.high.go(bottom, How::GROW, now);
        } else if bare {
            self.wide.set(right);
            self.high.set(bottom);
        }
        let (offer, tools) = (self.offer.value(now), self.tools.value(now));
        let room = self.room.value(now);
        let room = if bare { room } else { 1. };
        let grown = |from: f32, to: f32| from + (to - from) * room;
        let first_top = self.page.top(self.first);
        let under = UNDER * offer.clamp(0., 1.);
        let surface = Bounds::from_corners(
            point(
                px(left - TO_WORDS - grown(4., 14.)),
                px(top + first_top - grown(6., 16.)),
            ),
            point(
                px(left + self.wide.value(now) + grown(10., 22.)),
                px(top + self.high.value(now) + under + grown(6., 16.)),
            ),
        );
        let shows = self.surface.value(now).clamp(0., 1.);
        self.region = surface;
        if self.held {
            let tools = point(px(170.), px(TO_TOOLS + TOOLS));
            self.region = Bounds::from_corners(
                surface.origin,
                point(
                    surface.right().max(surface.left() + tools.x),
                    surface.bottom() + tools.y,
                ),
            );
        }

        let mut parts: Vec<AnyElement> = Vec::new();
        if shows > 0. {
            // Its shadow is under all of it, and would be seen through it.
            let mut shadow = elevation(shadows.overlay);
            for layer in &mut shadow {
                layer.color = layer.color.opacity(shows * shows * shows);
            }
            parts.push(
                div()
                    .absolute()
                    .left(surface.left())
                    .top(surface.top())
                    .w(surface.size.width)
                    .h(surface.size.height)
                    .rounded(px(tokens::RADIUS_WINDOW))
                    .bg(Hsla::from(palette.surface).opacity(shows))
                    .shadow(shadow)
                    .into_any_element(),
            );
        }

        // The words are painted over all the lights: none is over a letter.
        let mut lights = Vec::new();
        let mut inks = Vec::new();
        let mut settled: Vec<Lit> = Vec::new();
        let mut links = Vec::new();
        for (at, shown) in self.shown.iter_mut().enumerate() {
            let there = shown.there.value(now).clamp(0., 1.);
            if there <= 0. {
                continue;
            }
            let hand = shown.drawn.placed.hand;
            let away = shown.away.value(now) * RISE * hand.letters;
            let tint: Rgba = rgb(TINTS[[0, 1, 2, 3, 4, 3, 2, 1][at % 8]]);
            let tint_left = shown.light.value(now).clamp(0., 1.);
            for (drawn, marks) in [(Some(&shown.drawn), false), (shown.mark.as_ref(), true)] {
                let Some(Drawn {
                    placed,
                    layout,
                    halo,
                    ..
                }) = drawn
                else {
                    continue;
                };
                let x = left + placed.x;
                let y = stands(rests + placed.y, rising + away, scale);
                if let Some(halo) = halo {
                    let lit = Lit::of(halo, point(px(snapped(x)), px(y)));
                    if there >= 1. {
                        settled.push(lit);
                    } else {
                        lights.push(
                            div()
                                .absolute()
                                .size_full()
                                .opacity(there)
                                .child(painted(move |origin, window| lit.paint(origin, window))),
                        );
                    }
                }
                let ink = match (marks, bare, &placed.word.link) {
                    (true, true, _) => mix(palette.ink_2, palette.ink, 0.4),
                    (true, false, _) => palette.ink_3,
                    (_, _, Some(_)) => palette.accent_ink,
                    _ => palette.ink,
                };
                // One line under the whole link.
                let next = self.page.words.get(at + 1).filter(|next| {
                    next.row == placed.row
                        && next.word.link == placed.word.link
                        && !placed.word.leads
                });
                let long = next.map_or(placed.width, |next| next.x - placed.x);
                inks.push(Ink {
                    layout: layout.clone(),
                    at: point(
                        px(x),
                        px(stands(rests + placed.y + baseline(layout, hand.line), rising + away, scale)),
                    ),
                    tight: tight(&placed.word, hand),
                    color: Hsla::from(mix(ink, tint, tint_left)).opacity(there),
                    under: placed.word.link.is_some().then_some(px(long)),
                });
                if self.held
                    && let Some(link) = placed.word.link.clone()
                {
                    links.push(
                        div()
                            .id(("link", at))
                            .absolute()
                            .left(px(x))
                            .top(px(y))
                            .w(px(long))
                            .h(px(hand.line))
                            .cursor_pointer()
                            .on_click(move |_, _, cx| {
                                if reading::opens(&link) {
                                    cx.open_url(&link);
                                }
                            }),
                    );
                }
            }
        }
        if !settled.is_empty() {
            lights.push(
                div()
                    .absolute()
                    .size_full()
                    .child(painted(move |origin, window| {
                        for light in settled {
                            light.paint(origin, window);
                        }
                    })),
            );
        }
        if !lights.is_empty() && shows < 1. {
            parts.push(
                div()
                    .absolute()
                    .size_full()
                    .opacity(1. - shows)
                    .children(lights)
                    .into_any_element(),
            );
        }
        parts.extend(self.codes(left, top, palette, shadows, now));
        parts.push(painted(move |origin, window| {
            for mut ink in inks {
                ink.at += origin;
                ink.paint(window);
            }
        }));
        parts.extend(links.into_iter().map(IntoElement::into_any_element));

        if offer > 0.01 {
            let more = self.cut.left;
            let label = match (language, more) {
                (Language::English, 1) => "1 more line".to_string(),
                (Language::French, 1) => "1 ligne de plus".to_string(),
                _ => format!("{more} {}", language.pick("more lines", "lignes de plus")),
            };
            let pressed = pressed.clone();
            parts.push(
                div()
                    .absolute()
                    .left(px(left))
                    .top(px(top + self.high.value(now) + 12. + 6. * (1. - offer)))
                    .flex()
                    .items_center()
                    .gap(px(tokens::SPACE_2))
                    .opacity(offer.clamp(0., 1.))
                    .child(
                        Button::new("more")
                            .icon(IconName::ArrowDown)
                            .label(label)
                            .size(ButtonSize::Sm)
                            .on_click(move |_, _, _| pressed.borrow_mut().push(Pressed::More)),
                    )
                    .child(Kbd::new("↓"))
                    .into_any_element(),
            );
        }
        if tools > 0.01 {
            parts.push(self.tools(surface, tools, language, pressed, palette, shadows));
        }
        toned(
            bare.then_some(palette),
            div().absolute().size_full().children(parts),
        )
        .into_any_element()
    }

    /// The surfaces the code is on.
    fn codes(
        &mut self,
        left: f32,
        top: f32,
        palette: &Palette,
        shadows: &Shadows,
        now: Instant,
    ) -> Vec<AnyElement> {
        let shown = self.shown.len().min(self.cut.words);
        let rows = shown
            .checked_sub(1)
            .map_or(0, |last| self.page.words[last].row + 1);
        let codes = self.page.codes(rows);
        codes
            .into_iter()
            .filter_map(|(first, last)| {
                let of = |row: usize| {
                    self.page
                        .words
                        .iter()
                        .position(|word| word.row == row)
                        .map(|at| {
                            let mut there =
                                self.shown.get(at).map_or(Value::new(0.), |word| word.there);
                            there.value(now)
                        })
                };
                let there = of(first)?;
                // It grows with its lines.
                let lines: f32 = (first..=last)
                    .filter_map(|row| Some(of(row)? * self.page.rows[row].height))
                    .sum();
                let bare = self.seat.under.is_some();
                let surface = div()
                    .absolute()
                    .left(px(left))
                    .top(px(top + self.page.rows[first].top - AROUND_CODE))
                    .w(px(self.seat.width))
                    .h(px(lines + 2. * AROUND_CODE))
                    .rounded(px(tokens::RADIUS_CARD))
                    .opacity(there.clamp(0., 1.));
                Some(if bare {
                    surface
                        .bg(palette.surface)
                        .shadow(elevation(shadows.raised))
                        .into_any_element()
                } else {
                    surface.bg(palette.inset).into_any_element()
                })
            })
            .collect()
    }

    /// What can be done with it, while the pointer is on it.
    fn tools(
        &self,
        surface: Bounds<Pixels>,
        shown: f32,
        language: Language,
        pressed: &Rc<RefCell<Vec<Pressed>>>,
        palette: &Palette,
        shadows: &Shadows,
    ) -> AnyElement {
        let copies = Rc::new(Cell::new(false));
        let text = page::copied(&self.lines);
        let (copy, close) = (pressed.clone(), pressed.clone());
        let (icon, label) = if self.copied.is_some() {
            (IconName::Check, language.pick("Copied", "Copié"))
        } else {
            (IconName::Copy, language.pick("Copy", "Copier"))
        };
        div()
            .absolute()
            .left(surface.left())
            .top(surface.bottom() + px(TO_TOOLS - 8. * (1. - shown)))
            .h(px(TOOLS))
            .px(px(4.))
            .flex()
            .items_center()
            .gap(px(2.))
            .rounded(px(TOOLS / 2.))
            .bg(palette.surface)
            .shadow(elevation(shadows.overlay))
            .opacity(shown.clamp(0., 1.))
            .child(
                Button::new("copy")
                    .icon(icon)
                    .label(label)
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Sm)
                    .on_click(move |_, _, cx| {
                        if !copies.replace(true) {
                            cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                            copy.borrow_mut().push(Pressed::Copied);
                        }
                    }),
            )
            .child(
                Button::new("close")
                    .icon(IconName::X)
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Sm)
                    .muted()
                    .resting(palette.ink_2)
                    .on_click(move |_, _, _| close.borrow_mut().push(Pressed::Close)),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_goes_to_its_place_without_steps() {
        let start = Instant::now();
        for (scale, every) in [(2., 8.33), (2., 16.67), (1.25, 6.06)] {
            // Its line is between two pixels.
            let line = 100. + 0.4 / scale;
            let mut away = Value::new(1.);
            away.go(0., How::WORD_IN, start);
            for frame in 1..90u16 {
                let now = start + Duration::from_secs_f32(f32::from(frame) * every / 1000.);
                let from = away.value(now) * RISE * LARGE.letters;
                let (mut sum, mut row) = (0., 0.);
                letter(point(px(0.), px(stands(line, from, scale))), 1., 0., scale, |at, alpha| {
                    // GPUI puts it on a whole one.
                    row += alpha * (f32::from(at.y) * scale).round();
                    sum += alpha;
                });
                let should = (line * scale).round() + from * scale;
                let off = (row / sum - should).abs();
                // Half a pixel from it, it would go by steps.
                assert!(off < 0.2, "at {scale}, frame {frame}: {off} px from its place");
            }
        }
    }
}
