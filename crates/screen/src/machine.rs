//! What a computer can do for the agent.
//!
//! Every place is in the pixels of the whole desktop, as the system counts
//! them: a screen on the left of the first one has negative ones.

use crate::reading::Word;
use std::fmt;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Area {
    pub fn middle(self) -> Point {
        Point {
            x: self.x + self.width / 2,
            y: self.y + self.height / 2,
        }
    }

    pub fn has(self, point: Point) -> bool {
        point.x >= self.x
            && point.y >= self.y
            && point.x < self.x + self.width
            && point.y < self.y + self.height
    }

    /// What the two have in common.
    pub fn within(self, other: Self) -> Option<Self> {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let width = (self.x + self.width).min(other.x + other.width) - x;
        let height = (self.y + self.height).min(other.y + other.height) - y;
        (width > 0 && height > 0).then_some(Self {
            x,
            y,
            width,
            height,
        })
    }

    pub fn nearest(self, point: Point) -> Point {
        Point {
            x: point.x.clamp(self.x, self.x + (self.width - 1).max(0)),
            y: point.y.clamp(self.y, self.y + (self.height - 1).max(0)),
        }
    }
}

/// A screen of the computer. The first is the main one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Display {
    pub area: Area,
    /// The pixels in one of the user's points.
    pub scale: f32,
}

/// The pixels of a part of the desktop, four bytes each: blue, green, red
/// and nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub bytes: Vec<u8>,
}

/// A window, by the system's number for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    pub id: isize,
    pub title: String,
    /// The program it is of.
    pub program: String,
    pub area: Area,
    pub minimised: bool,
}

/// Something in a window that can be read or acted on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Element {
    /// What it is: `button`, `link`, `field`.
    pub role: &'static str,
    pub name: String,
    /// What it holds or how it stands: a field's text, `checked`.
    pub value: String,
    pub area: Area,
    pub enabled: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Button {
    #[default]
    Left,
    Right,
    Middle,
}

/// What a key held down with others is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Modifier {
    Control,
    Shift,
    Alt,
    /// The Windows key, or Command.
    System,
}

/// A key pressed with others held.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chord {
    pub held: Vec<Modifier>,
    pub key: Key,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Key {
    /// One that writes this.
    Writes(char),
    /// F1 to F24.
    Function(u8),
    Enter,
    Tab,
    Escape,
    Backspace,
    Delete,
    Insert,
    Space,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    /// The Windows key, or Command, by itself.
    System,
}

impl Chord {
    /// `ctrl+shift+s`, `enter`, `cmd+space`: the names agents use.
    pub fn read(said: &str) -> Option<Self> {
        let said = said.trim().to_lowercase();
        if said.is_empty() {
            return None;
        }
        // The plus itself is a key: `ctrl++`.
        let (before, key) = if let Some(before) = said.strip_suffix(['+', '-']) {
            (before, &said[before.len()..])
        } else {
            said.rsplit_once(['+', '-'])
                .filter(|(before, key)| !before.is_empty() && !key.is_empty())
                .unwrap_or(("", &said))
        };
        let mut held = Vec::new();
        for name in before.split(['+', '-']).filter(|name| !name.is_empty()) {
            let modifier = match name.trim() {
                "ctrl" | "control" => Modifier::Control,
                "shift" => Modifier::Shift,
                "alt" | "option" | "opt" => Modifier::Alt,
                "cmd" | "command" | "win" | "windows" | "super" | "meta" => Modifier::System,
                _ => return None,
            };
            if !held.contains(&modifier) {
                held.push(modifier);
            }
        }
        let key = key.trim();
        let mut letters = key.chars();
        let key = match (letters.next(), letters.next()) {
            (Some(letter), None) => Key::Writes(letter),
            _ => match key {
                "enter" | "return" => Key::Enter,
                "tab" => Key::Tab,
                "esc" | "escape" => Key::Escape,
                "backspace" => Key::Backspace,
                "delete" | "del" => Key::Delete,
                "insert" | "ins" => Key::Insert,
                "space" | "spacebar" => Key::Space,
                "up" | "arrowup" => Key::Up,
                "down" | "arrowdown" => Key::Down,
                "left" | "arrowleft" => Key::Left,
                "right" | "arrowright" => Key::Right,
                "home" => Key::Home,
                "end" => Key::End,
                "pageup" | "page_up" | "pgup" => Key::PageUp,
                "pagedown" | "page_down" | "pgdn" => Key::PageDown,
                "cmd" | "command" | "win" | "windows" | "super" | "meta" => Key::System,
                "plus" => Key::Writes('+'),
                "minus" => Key::Writes('-'),
                _ => {
                    let number = key.strip_prefix('f')?.parse().ok()?;
                    if !(1..=24).contains(&number) {
                        return None;
                    }
                    Key::Function(number)
                }
            },
        };
        Some(Self { held, key })
    }
}

/// What can be done to a window as a whole.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handling {
    Front,
    Minimise,
    Maximise,
    Restore,
    /// As its own cross does: it may ask to keep what was written.
    Close,
}

/// Why something couldn't be done, in words for the agent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trouble(pub String);

impl fmt::Display for Trouble {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for Trouble {}

pub type Done<T = ()> = Result<T, Trouble>;

/// What the user did with their own hands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Hands {
    /// How long ago they last moved the pointer or pressed a key, in
    /// milliseconds: `None` when they didn't since they are watched.
    pub since: Option<u64>,
    /// How many times they pressed a button or a key, to tell whether they
    /// did meanwhile.
    pub presses: u64,
}

/// A computer, as the agent uses it.
pub trait Machine: Send + Sync {
    /// The screens, the main one first.
    fn displays(&self) -> Vec<Display>;
    /// What is on the screen in `area`, without the application's own
    /// windows.
    fn pixels(&self, area: Area) -> Done<Pixels>;
    fn pointer(&self) -> Point;
    /// Where the application's own windows are, which `pixels` leaves out.
    fn ours(&self) -> Vec<Area> {
        Vec::new()
    }
    /// The words written in `pixels`, line by line. They are the picture of
    /// `area`, on a screen of this scale.
    fn read(&self, _pixels: &Pixels, _area: Area, _scale: f32) -> Vec<Vec<Word>> {
        Vec::new()
    }
    /// The windows that can be seen or brought back, the front one first,
    /// without the application's own.
    fn frames(&self) -> Vec<Frame>;
    /// What can be acted on in the window `id` and seen in `area`, waiting
    /// no longer than the system is given.
    fn elements(&self, id: isize, area: Area) -> Vec<Element>;
    /// What is written in the window `id`, even out of sight.
    fn text(&self, id: isize) -> String;
    fn element_at(&self, at: Point) -> Option<Element>;
    /// What has the keyboard.
    fn focused(&self) -> Option<Element>;

    /// Presses `button` `times` at `at`, with `held` down, and puts the
    /// user's pointer back where it was.
    fn press(&self, at: Point, button: Button, times: u8, held: &[Modifier]) -> Done;
    /// Leaves the pointer at `at`.
    fn hover(&self, at: Point) -> Done;
    fn drag(&self, from: Point, to: Point) -> Done;
    /// Scrolls at `at`, by notches of a wheel: down and right are positive.
    fn scroll(&self, at: Point, right: i32, down: i32) -> Done;
    fn write(&self, text: &str) -> Done;
    fn key(&self, chord: &Chord) -> Done;
    fn handle(&self, id: isize, handling: Handling) -> Done;
    /// Opens an application by its name, an address, a folder or a file:
    /// what was opened.
    fn open(&self, what: &str) -> Done<String>;
    /// Gives the keyboard back to the window the user was in, when it is
    /// the application's own that has it.
    fn give_way(&self);

    /// Watches the user's own hands, or stops: only while the agent works.
    fn watch(&self, watching: bool);
    fn hands(&self) -> Hands;
    /// Whether the user pressed Escape twice since this was last asked.
    fn stopped(&self) -> bool;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_read_as_agents_name_them() {
        let read = |said| Chord::read(said).expect(said);
        assert_eq!(
            read("Ctrl+Shift+S"),
            Chord {
                held: vec![Modifier::Control, Modifier::Shift],
                key: Key::Writes('s')
            }
        );
        assert_eq!(read("Return").key, Key::Enter);
        assert_eq!(read("cmd+space").held, [Modifier::System]);
        assert_eq!(read("win").key, Key::System);
        assert_eq!(read("alt+F4").key, Key::Function(4));
        assert_eq!(read("ctrl++").key, Key::Writes('+'));
        assert_eq!(read("ctrl+-").key, Key::Writes('-'));
        assert_eq!(read("+").key, Key::Writes('+'));
        assert_eq!(read("-").key, Key::Writes('-'));
        assert_eq!(read("Page_Down").key, Key::PageDown);
        for said in ["", "ctrl+nothing", "hyper+a", "f25"] {
            assert_eq!(Chord::read(said), None, "{said}");
        }
    }

    #[test]
    fn areas_meet_or_don_t() {
        let area = |x, y, width, height| Area { x, y, width, height };
        assert_eq!(
            area(0, 0, 100, 100).within(area(50, 60, 100, 100)),
            Some(area(50, 60, 50, 40))
        );
        assert_eq!(area(0, 0, 10, 10).within(area(10, 0, 10, 10)), None);
        assert!(!area(0, 0, 10, 10).has(Point { x: 10, y: 5 }));
        assert_eq!(
            area(-10, 0, 10, 10).nearest(Point { x: 5, y: 50 }),
            Point { x: -1, y: 9 }
        );
    }
}
