//! The windows the user keeps to themselves.
//!
//! Password managers, private browsing, and what they said not to look at.
//! Nothing of them reaches an agent: they are a grey square in the picture,
//! have no name nor words, and nothing is pressed or written there. When it
//! can't be told whether a window is one of them, it is.
//!
//! It is all done around the computer, by [`Discreet`]: whoever looks at the
//! screen or acts on it goes through it, and can't forget to ask.

use crate::{
    access::{Lets, Need},
    machine::{
        Area, Button, Chord, Display, Done, Element, Frame, Handling, Hands, Machine, Modifier, Page,
        Pixels, Point, Selected, Stacked, Trouble,
    },
    reading::Word,
    risk,
};
use std::{
    collections::HashSet,
    sync::{Arc, LazyLock, PoisonError, RwLock},
};

/// What such a window in front is called, for the agent to know that there is
/// one: the others are left out.
pub const NAMELESS: &str = "a window the user keeps private";
/// Why nothing is done in one.
const REFUSED: &str = "the user keeps this window private: it isn't looked at, and nothing is done in it";

/// Words of a window's title, of its program, or the address of a site.
type Words = Arc<RwLock<Vec<String>>>;

static KEPT: LazyLock<Words> = LazyLock::new(Words::default);

/// These aren't looked at from now on, besides those that never are.
pub fn keep(words: &[String]) {
    *KEPT.write().unwrap_or_else(PoisonError::into_inner) = words.to_vec();
}

/// How the names of the programs that keep passwords begin, and those of
/// their pages.
const MANAGERS: [&str; 26] = [
    "1password", "bitwarden", "keepass", "lastpass", "dashlane", "nordpass", "enpass", "roboform",
    "proton pass", "protonpass", "keeper password", "keeperpassword", "keeper security",
    "strongbox", "sticky password", "stickypassword", "password safe", "pwsafe", "buttercup",
    "padloc", "psono", "passbolt", "true key", "truekey", "icloud passwords", "icloudpasswords",
];
/// These are ordinary words in anything longer.
const MANAGERS_ALONE: [&str; 8] = [
    "passwords", "mots de passe", "keychain access", "trousseaux d accès", "trousseau d accès",
    "apple passwords", "secrets", "seahorse",
];
/// What the page of one is about.
const VAULTS: [&str; 7] = [
    "vault", "coffre", "password manager", "passwords manager", "gestionnaire de mots de passe",
    "gestionnaire des mots de passe", "gestionnaire de mot de passe",
];
/// How private browsing is told of in a title.
const APART: [&str; 12] = [
    "inprivate", "incognito", "private browsing", "navigation privée", "private window",
    "fenêtre privée", "inkognito", "incógnito", "navegación privada", "navigazione anonima",
    "privater modus", "navegação privada",
];

/// The browsers, by how the names of their programs begin, and what theirs
/// are called at the end of a title when nothing is kept from it.
const BROWSERS: [(&str, &[&str]); 22] = [
    ("chrome", &[]),
    ("google chrome", &[]),
    ("chromium", &[]),
    ("msedge", &[]),
    ("microsoft edge", &[]),
    ("brave", &[]),
    ("vivaldi", &[]),
    ("opera", &[]),
    ("arc", &[]),
    ("comet", &[]),
    ("dia", &[]),
    ("thorium", &[]),
    ("safari", &[]),
    ("firefox", &["Mozilla Firefox", "Firefox", "Firefox Developer Edition", "Firefox Nightly", "Nightly"]),
    ("librewolf", &["LibreWolf"]),
    ("waterfox", &["Waterfox"]),
    ("floorp", &["Floorp", "Ablaze Floorp"]),
    ("zen", &["Zen Browser", "Zen"]),
    ("palemoon", &["Pale Moon"]),
    ("duckduckgo", &[]),
    ("iexplore", &[]),
    ("orion", &[]),
];

/// `text` in the words a rule is compared with.
fn plain(text: &str) -> String {
    risk::words(text).join(" ")
}

fn begins(text: &str, with: &str) -> bool {
    text.strip_prefix(with).is_some_and(|rest| rest.is_empty() || !rest.starts_with(char::is_alphabetic))
}

fn has(text: &str, words: &str) -> bool {
    format!(" {text} ").contains(&format!(" {words} "))
}

fn browser(program: &str) -> Option<&'static [&'static str]> {
    BROWSERS.iter().find(|(name, _)| begins(program, name)).map(|(_, brands)| *brands)
}

/// The parts of a title: the page, its site, its program.
fn parts(title: &str) -> Vec<String> {
    // Edge has a letter that takes no room in its name.
    let title = title.replace('\u{200b}', "").replace('\u{a0}', " ");
    let title = [" — ", " – ", " | ", " · "].iter().fold(title, |title, apart| title.replace(apart, " - "));
    title.split(" - ").map(|part| part.trim().to_string()).filter(|part| !part.is_empty()).collect()
}

/// Whether `rule` is the address of a site: `mybank.com`.
fn is_site(rule: &str) -> bool {
    rule.contains('.') && !rule.contains(char::is_whitespace) && !rule.starts_with('.') && !rule.ends_with('.')
}

/// The site of an address, as a browser shows it.
fn site(address: &str) -> Option<String> {
    let address = address.trim().to_lowercase();
    let after = address.split_once("://").map_or(address.as_str(), |(_, after)| after);
    let host = after.split(['/', '?', '#']).next()?.rsplit('@').next()?.split(':').next()?;
    let host = host.strip_prefix("www.").unwrap_or(host);
    is_site(host).then(|| host.to_string())
}

/// Whether what is called `title`, of `program`, is one that `rule` is about.
fn covers(rule: &str, title: &str, program: &str) -> bool {
    let rule = plain(rule);
    match rule.chars().count() {
        0 => false,
        // A short one is in too many words.
        1..=3 => has(title, &rule) || has(program, &rule),
        _ => title.contains(&rule) || program.contains(&rule),
    }
}

/// The computer, without what the user keeps to themselves.
pub struct Discreet {
    machine: Arc<dyn Machine>,
    /// Who tells what a browser's window is, when `machine` is only one
    /// window.
    knows: Arc<dyn Machine>,
    words: Words,
}

/// What there is on the screen, and which of it is private, the front first.
struct Judged(Vec<(Stacked, bool)>);

impl Discreet {
    pub fn new(machine: Arc<dyn Machine>, knows: Arc<dyn Machine>) -> Self {
        Self { machine, knows, words: KEPT.clone() }
    }

    /// Whether `frame` is one of them. A window of another's, like the
    /// question of a browser, isn't asked what page it is.
    fn is_private(&self, frame: &Frame, alone: bool) -> bool {
        let words = self.words.read().unwrap_or_else(PoisonError::into_inner);
        let (title, program) = (plain(&frame.title), plain(&frame.program));
        let manages = |name: &str| {
            MANAGERS.iter().any(|manager| name.starts_with(manager)) || MANAGERS_ALONE.contains(&name)
        };
        if manages(&program) || words.iter().any(|rule| covers(rule, &title, &program)) {
            return true;
        }
        let Some(brands) = browser(&program) else {
            // The applications of the store all have the same program.
            return program == "applicationframehost" && manages(&title);
        };
        let parts = parts(&frame.title);
        let of_a_manager = parts.iter().any(|part| manages(&plain(part)));
        if VAULTS.iter().any(|vault| has(&title, vault)) && (of_a_manager || title.contains("pass"))
            || parts.iter().any(|part| MANAGERS.contains(&plain(part).as_str()))
            || APART.iter().any(|apart| has(&title, apart))
        {
            return true;
        }
        // Its name comes last: with anything more, it isn't as usual.
        if let Some(last) = parts.last()
            && brands.iter().any(|brand| last.contains(brand))
            && !brands.contains(&last.as_str())
        {
            return true;
        }
        if !alone {
            return false;
        }
        let sites: Vec<String> = words.iter().map(|rule| rule.trim().to_lowercase()).filter(|rule| is_site(rule)).collect();
        drop(words);
        let Some(page) = self.knows.page(frame, !sites.is_empty()) else {
            return false;
        };
        if page.apart != Some(false) {
            return true;
        }
        !sites.is_empty()
            && page.address.is_none_or(|address| {
                site(&address).is_some_and(|host| {
                    sites.iter().any(|kept| host == *kept || host.ends_with(&format!(".{kept}")))
                })
            })
    }

    fn judged(&self) -> Judged {
        let stack = self.machine.stack();
        let mut judged: Vec<(Stacked, bool)> = stack
            .into_iter()
            .map(|one| {
                let private = !one.frame.title.is_empty() && self.is_private(&one.frame, one.of == one.frame.id);
                (one, private)
            })
            .collect();
        let ids: HashSet<isize> = judged.iter().filter(|one| one.1).map(|one| one.0.frame.id).collect();
        let programs: HashSet<u32> =
            judged.iter().filter(|one| one.1 && one.0.process != 0).map(|one| one.0.process).collect();
        // What shows all the windows in small shows those put away too.
        let any = judged.iter().any(|one| one.0.previews)
            && (!ids.is_empty()
                || self.machine.frames().iter().any(|frame| frame.minimised && self.is_private(frame, true)));
        for (one, private) in &mut judged {
            // Its menus are its own, and those of nobody may be.
            *private |= ids.contains(&one.of)
                || one.frame.title.is_empty() && one.of == one.frame.id && programs.contains(&one.process)
                || one.previews && any;
        }
        Judged(judged)
    }

    /// Says no to what is done at `at` when it is in one of them.
    fn lets_at(&self, at: Point) -> Done {
        if self.judged().seen().iter().any(|area| area.has(at)) { refused() } else { Ok(()) }
    }

    /// The same of what is done with the keyboard.
    fn lets_write(&self) -> Done {
        if self.front_is_private() { refused() } else { Ok(()) }
    }

    fn front_is_private(&self) -> bool {
        self.frames().iter().find(|frame| !frame.minimised).is_some_and(|front| front.title == NAMELESS)
    }

    /// Whether the window `id` is one of them.
    fn hides(&self, id: isize) -> bool {
        let judged = self.judged();
        judged.of(id).unwrap_or_else(|| {
            self.machine.frames().iter().find(|frame| frame.id == id).is_some_and(|frame| self.is_private(frame, true))
        })
    }
}

fn refused<T>() -> Done<T> {
    Err(Trouble(REFUSED.into()))
}

/// The corners of a window are round, and what is behind is seen there.
const CORNER: i32 = 10;

impl Judged {
    fn of(&self, id: isize) -> Option<bool> {
        self.0.iter().find(|(one, _)| one.frame.id == id).map(|(_, private)| *private)
    }

    /// What can be seen of them.
    fn seen(&self) -> Vec<Area> {
        let mut seen = Vec::new();
        for (at, (one, private)) in self.0.iter().enumerate() {
            if !private {
                continue;
            }
            let mut left = vec![one.frame.area];
            for (above, private) in &self.0[..at] {
                if above.solid && !private {
                    let Area { x, y, width, height } = above.frame.area;
                    let covers = [
                        Area { x: x + CORNER, y, width: width - 2 * CORNER, height },
                        Area { x, y: y + CORNER, width, height: height - 2 * CORNER },
                    ];
                    for cover in covers {
                        left = left.into_iter().flat_map(|part| without(part, cover)).collect();
                    }
                }
            }
            seen.extend(left);
        }
        seen
    }
}

/// What is left of `area` once `cover` is over it.
fn without(area: Area, cover: Area) -> Vec<Area> {
    let Some(over) = area.within(cover) else {
        return vec![area];
    };
    let (right, bottom) = (area.x + area.width, area.y + area.height);
    let (over_right, over_bottom) = (over.x + over.width, over.y + over.height);
    [
        Area { height: over.y - area.y, ..area },
        Area { y: over_bottom, height: bottom - over_bottom, ..area },
        Area { x: area.x, y: over.y, width: over.x - area.x, height: over.height },
        Area { x: over_right, y: over.y, width: right - over_right, height: over.height },
    ]
    .into_iter()
    .filter(|left| left.width > 0 && left.height > 0)
    .collect()
}

/// Paints `hidden` over in `pixels`, the picture of `area`.
fn paint(pixels: &mut Pixels, area: Area, hidden: &[Area]) {
    let line = pixels.width as usize * 4;
    for hidden in hidden.iter().filter_map(|hidden| hidden.within(area)) {
        let from = (hidden.x - area.x) as usize * 4;
        let to = from + hidden.width as usize * 4;
        for y in (hidden.y - area.y) as usize..(hidden.y - area.y + hidden.height) as usize {
            if let Some(line) = pixels.bytes.get_mut(y * line + from..y * line + to) {
                for pixel in line.as_chunks_mut::<4>().0 {
                    *pixel = [128, 128, 128, 255];
                }
            }
        }
    }
}

impl Machine for Discreet {
    fn lets(&self, need: Need) -> Lets {
        self.machine.lets(need)
    }

    fn will_let(&self, need: Need) -> bool {
        self.machine.will_let(need)
    }

    fn has_asked(&self, need: Need) {
        self.machine.has_asked(need);
    }

    fn displays(&self) -> Vec<Display> {
        self.machine.displays()
    }

    fn pixels(&self, area: Area) -> Done<Pixels> {
        // One may come, or go, while the picture is taken.
        let mut hidden = self.judged().seen();
        let mut pixels = self.machine.pixels(area)?;
        hidden.extend(self.judged().seen());
        paint(&mut pixels, area, &hidden);
        Ok(pixels)
    }

    fn pointer(&self) -> Point {
        self.machine.pointer()
    }

    fn ours(&self) -> Vec<Area> {
        self.machine.ours()
    }

    fn read(&self, pixels: &Pixels, area: Area, scale: f32) -> Vec<Vec<Word>> {
        self.machine.read(pixels, area, scale)
    }

    fn frames(&self) -> Vec<Frame> {
        let judged = self.judged();
        let mut frames = Vec::new();
        for mut frame in self.machine.frames() {
            if judged.of(frame.id).unwrap_or_else(|| self.is_private(&frame, true)) {
                // The one in front is there all the same.
                if frame.minimised || frames.iter().any(|other: &Frame| !other.minimised) {
                    continue;
                }
                (frame.title, frame.program) = (NAMELESS.into(), String::new());
            }
            frames.push(frame);
        }
        frames
    }

    fn stack(&self) -> Vec<Stacked> {
        self.machine.stack()
    }

    fn page(&self, frame: &Frame, address: bool) -> Option<Page> {
        self.knows.page(frame, address)
    }

    fn elements(&self, id: isize, area: Area) -> Vec<Element> {
        if self.hides(id) {
            return Vec::new();
        }
        let mut elements = self.machine.elements(id, area);
        // The other pages of the same window have names too.
        let words = self.words.read().unwrap_or_else(PoisonError::into_inner);
        elements.retain(|one| one.role != "tab" || !words.iter().any(|rule| covers(rule, &plain(&one.name), "")));
        elements
    }

    fn text(&self, id: isize) -> String {
        if self.hides(id) { String::new() } else { self.machine.text(id) }
    }

    fn element_at(&self, at: Point) -> Option<Element> {
        self.lets_at(at).ok()?;
        self.machine.element_at(at)
    }

    fn focused(&self) -> Option<Element> {
        self.lets_write().ok()?;
        self.machine.focused()
    }

    fn selected(&self, id: isize) -> Option<Selected> {
        if self.hides(id) { None } else { self.machine.selected(id) }
    }

    fn select(&self, id: isize, text: &str) -> bool {
        !self.hides(id) && self.machine.select(id, text)
    }

    fn press(&self, at: Point, button: Button, times: u8, held: &[Modifier]) -> Done {
        self.lets_at(at)?;
        self.machine.press(at, button, times, held)
    }

    fn hover(&self, at: Point) -> Done {
        self.lets_at(at)?;
        self.machine.hover(at)
    }

    fn drag(&self, from: Point, to: Point, goes: &dyn Fn() -> bool) -> Done {
        self.lets_at(from)?;
        self.lets_at(to)?;
        self.machine.drag(from, to, goes)
    }

    fn scroll(&self, at: Point, right: i32, down: i32, goes: &dyn Fn() -> bool) -> Done {
        self.lets_at(at)?;
        self.machine.scroll(at, right, down, goes)
    }

    fn write(&self, text: &str) -> Done {
        self.lets_write()?;
        self.machine.write(text)
    }

    fn key(&self, chord: &Chord) -> Done {
        self.lets_write()?;
        self.machine.key(chord)
    }

    fn handle(&self, id: isize, handling: Handling) -> Done {
        // The user is brought to one they ask for, and it stays grey.
        if handling != Handling::Front && self.hides(id) {
            return refused();
        }
        self.machine.handle(id, handling)
    }

    fn open(&self, what: &str) -> Done<String> {
        self.machine.open(what)
    }

    fn give_way(&self) {
        self.machine.give_way();
    }

    fn small(&self, wide: u32, high: u32) -> Done<Pixels> {
        self.machine.small(wide, high)
    }

    fn about(&self, wide: u32, high: u32) -> Done<Pixels> {
        self.machine.about(wide, high)
    }

    fn silent(&self) -> Option<Trouble> {
        self.machine.silent()
    }
    fn gives_way(&self) -> bool {
        self.machine.gives_way()
    }
    fn comes_up(&self) -> Done {
        self.machine.comes_up()
    }

    fn runs(&self, program: &str) -> Option<bool> {
        self.machine.runs(program)
    }

    fn watch(&self, watching: bool) {
        self.machine.watch(watching);
    }

    fn hands(&self) -> Hands {
        self.machine.hands()
    }

    fn clicked(&self) -> (u64, Point) {
        self.machine.clicked()
    }

    fn stopped(&self) -> bool {
        self.machine.stopped()
    }
}

/// What is kept for `frame` not to be looked at any more, in words the user
/// knows it by: the site of a page, the name of an application.
pub fn rule(machine: &dyn Machine, frame: &Frame) -> Option<String> {
    if frame.title == NAMELESS {
        return None;
    }
    let program = plain(&frame.program);
    let parts = parts(&frame.title);
    if browser(&program).is_some() {
        let address = machine.page(frame, true).and_then(|page| page.address);
        if let Some(site) = address.as_deref().and_then(site) {
            return Some(site);
        }
        // The name of the site comes after the page's, then the browser's,
        // which Edge puts the user's profile before.
        let its_own = |part: &String| {
            let part = plain(part);
            BROWSERS.iter().any(|(name, brands)| begins(&part, name) || brands.iter().any(|brand| plain(brand) == part))
        };
        let end = parts.iter().rposition(its_own).unwrap_or(parts.len());
        let end = if program == "msedge" && end > 1 { end - 1 } else { end };
        return parts[..end].last().cloned();
    }
    let last = parts.last().map(String::as_str).unwrap_or_default();
    let shared = |one: &str| {
        let name: String = plain(one).split(' ').collect();
        !name.is_empty() && (name.contains(&program) || program.contains(&name) || plain(one).split(' ').any(|word| word == program))
    };
    // These run what isn't theirs.
    const HOSTS: [&str; 7] = ["applicationframehost", "explorer", "java", "javaw", "python", "pythonw", "electron"];
    if program.is_empty() || HOSTS.contains(&program.as_str()) || shared(last) {
        return Some(last.to_string()).filter(|last| !last.is_empty());
    }
    Some(frame.program.clone())
}

#[cfg(test)]
mod tests;
