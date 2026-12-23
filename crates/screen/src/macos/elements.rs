//! What is in a window, as macOS tells it to those who can't see it.
//!
//! It asks the other application, a part at a time, and each takes a while:
//! what is out of sight isn't asked for, and what was told when the time is
//! up is given.

use super::{area, frames, is_ours};
use crate::{
    access::{self, Need},
    machine::{Area, BEFORE, Done, Element, Point, SELECTED, Selected, Trouble, same_words},
};
use objc2_app_kit::NSRunningApplication;
use objc2_application_services::{
    AXCopyMultipleAttributeOptions, AXError, AXUIElement, AXValue, AXValueType,
};
use objc2_core_foundation::{
    CFArray, CFBoolean, CFNumber, CFRange, CFRetained, CFString, CFType, CGPoint, CGRect, CGSize,
};
use std::{
    ffi::c_void,
    ptr::NonNull,
    sync::{Mutex, PoisonError},
    time::{Duration, Instant},
};

/// The most a window is asked, for what can be acted on.
const PATIENCE: Duration = Duration::from_millis(800);
/// The same for all that is written in it.
const READING: Duration = Duration::from_millis(1500);
/// The most characters read of a window.
const READ: usize = 24_000;
/// The most characters given of a field.
const VALUE: usize = 160;
/// The most parts of a window looked at.
const PARTS: usize = 6000;
/// The most characters of a name made of what is in the thing it names.
const NAME: usize = 120;

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    /// The number of the window an element is. macOS has no public way.
    fn _AXUIElementGetWindow(element: &AXUIElement, window: *mut u32) -> AXError;
}

/// No application is waited for longer than this, whatever is asked of it.
pub fn prepare() {
    // SAFETY: it only sets how long this program waits.
    unsafe {
        let _ = AXUIElement::new_system_wide().set_messaging_timeout(0.6);
    }
}

/// Says no when the user hasn't let the application act on the computer.
pub fn allowed() -> Done {
    if access::has(Need::Acting) {
        return Ok(());
    }
    Err(Trouble(
        "macOS doesn't let the application press or type. The user has to allow it in System Settings, under Privacy & Security, Accessibility.".into(),
    ))
}

/// A part of an application: a window, a button, or the application itself.
#[derive(Clone)]
pub struct Node(CFRetained<AXUIElement>);

/// A `CFRange`, that starts as none.
#[repr(transparent)]
#[derive(Clone, Copy)]
struct Chosen(CFRange);

impl Default for Chosen {
    fn default() -> Self {
        Self(CFRange { location: 0, length: 0 })
    }
}

/// What is asked of each part at once.
const ASKED: [&str; 13] = [
    "AXRole",
    "AXSubrole",
    "AXTitle",
    "AXDescription",
    "AXValue",
    "AXEnabled",
    "AXFocused",
    "AXSelected",
    "AXPosition",
    "AXSize",
    "AXPlaceholderValue",
    "AXHelp",
    "AXHidden",
];

/// What a part told of itself, in the order it was asked.
struct Told(Vec<Option<CFRetained<CFType>>>);

fn said(value: &CFType) -> Option<String> {
    Some(value.downcast_ref::<CFString>()?.to_string())
}

fn yes(value: &CFType) -> Option<bool> {
    value
        .downcast_ref::<CFBoolean>()
        .map(CFBoolean::as_bool)
        .or_else(|| Some(value.downcast_ref::<CFNumber>()?.as_i64()? != 0))
}

fn shape<T: Default>(value: &CFType, kind: AXValueType) -> Option<T> {
    let value = value.downcast_ref::<AXValue>()?;
    let mut shape = T::default();
    // SAFETY: what is written is of the kind asked, which `T` is.
    unsafe { value.value(kind, NonNull::from(&mut shape).cast::<c_void>()) }.then_some(shape)
}

impl Told {
    fn at(&self, name: &str) -> Option<&CFType> {
        let at = ASKED.iter().position(|asked| *asked == name)?;
        self.0.get(at)?.as_deref()
    }

    fn words(&self, name: &str) -> String {
        self.at(name).and_then(said).unwrap_or_default()
    }

    fn is(&self, name: &str) -> bool {
        self.at(name).and_then(yes).unwrap_or_default()
    }

    fn area(&self) -> Option<Area> {
        let at: CGPoint = shape(self.at("AXPosition")?, AXValueType::CGPoint)?;
        let size: CGSize = shape(self.at("AXSize")?, AXValueType::CGSize)?;
        Some(area(CGRect::new(at, size)))
    }
}

impl Node {
    pub fn app(process: i32) -> Self {
        // SAFETY: a process that is gone answers nothing.
        Self(unsafe { AXUIElement::new_application(process) })
    }

    /// Waits no longer than `seconds` for each answer.
    pub fn patience(&self, seconds: f32) {
        // SAFETY: it only sets how long this program waits.
        unsafe {
            let _ = self.0.set_messaging_timeout(seconds);
        }
    }

    fn ask(&self, name: &str) -> Option<CFRetained<CFType>> {
        let mut value: *const CFType = std::ptr::null();
        // SAFETY: what is written is this program's to give back.
        unsafe {
            let told = self
                .0
                .copy_attribute_value(&CFString::from_str(name), NonNull::from(&mut value));
            let value = NonNull::new(value.cast_mut())?;
            let value = CFRetained::from_raw(value);
            (told == AXError::Success).then_some(value)
        }
    }

    pub fn words(&self, name: &str) -> String {
        self.ask(name).and_then(|value| said(&value)).unwrap_or_default()
    }

    pub fn is(&self, name: &str) -> bool {
        self.ask(name).and_then(|value| yes(&value)).unwrap_or_default()
    }

    /// The parts told under `name`: several, or one.
    pub fn nodes(&self, name: &str) -> Vec<Node> {
        let Some(value) = self.ask(name) else {
            return Vec::new();
        };
        let value = match value.downcast::<AXUIElement>() {
            Ok(one) => return vec![Node(one)],
            Err(value) => value,
        };
        let Ok(all) = value.downcast::<CFArray>() else {
            return Vec::new();
        };
        // SAFETY: each is looked at for what it is before it is used.
        let all = unsafe { CFRetained::cast_unchecked::<CFArray<CFType>>(all) };
        all.iter()
            .filter_map(|one| one.downcast::<AXUIElement>().ok().map(Node))
            .collect()
    }

    pub fn area(&self) -> Option<Area> {
        let at: CGPoint = shape(&*self.ask("AXPosition")?, AXValueType::CGPoint)?;
        let size: CGSize = shape(&*self.ask("AXSize")?, AXValueType::CGSize)?;
        Some(area(CGRect::new(at, size)))
    }

    /// The number of the window it is.
    pub fn window(&self) -> Option<u32> {
        let mut id = 0;
        // SAFETY: the number is written to during the call only.
        let told = unsafe { _AXUIElementGetWindow(&self.0, &mut id) };
        (told == AXError::Success && id != 0).then_some(id)
    }

    fn process(&self) -> Option<i32> {
        let mut process = 0;
        // SAFETY: the number is written to during the call only.
        let told = unsafe { self.0.pid(NonNull::from(&mut process)) };
        (told == AXError::Success).then_some(process)
    }

    /// The part of it at `at`.
    fn there(&self, at: Point) -> Option<Node> {
        let mut found: *const AXUIElement = std::ptr::null();
        // SAFETY: what is written is this program's to give back.
        unsafe {
            let told =
                self.0.copy_element_at_position(at.x as f32, at.y as f32, NonNull::from(&mut found));
            let found = NonNull::new(found.cast_mut()).map(|found| CFRetained::from_raw(found));
            if told != AXError::Success {
                log::debug!("screen: what is at {at:?} isn't told: {told:?}");
            }
            found.map(Node)
        }
    }

    fn put(&self, name: &str, value: &CFType) -> bool {
        // SAFETY: a value of the wrong kind is refused by the application.
        let told = unsafe { self.0.set_attribute_value(&CFString::from_str(name), value) };
        told == AXError::Success
    }

    pub fn set(&self, name: &str, is: bool) -> bool {
        self.put(name, CFBoolean::new(is))
    }

    pub fn says(&self, name: &str, text: &str) -> bool {
        self.put(name, &CFString::from_str(text))
    }

    pub fn measures(&self, name: &str, value: f64) -> bool {
        self.put(name, &CFNumber::new_f64(value))
    }

    pub fn number(&self, name: &str) -> Option<f64> {
        self.ask(name)?.downcast_ref::<CFNumber>()?.as_f64()
    }

    /// Whether it says anything of `name`.
    pub fn knows(&self, name: &str) -> bool {
        self.ask(name).is_some()
    }

    /// Chooses all the text it holds.
    pub fn chooses_all(&self) -> bool {
        let long = self.words("AXValue").encode_utf16().count() as isize;
        let all = CFRange { location: 0, length: long };
        // SAFETY: the value is read during the call, and is of that kind.
        let value = unsafe { AXValue::new(AXValueType::CFRange, NonNull::from(&all).cast()) };
        value.is_some_and(|value| self.put("AXSelectedTextRange", &value))
    }

    /// Presses it: whether it was. One that opens a question may not answer
    /// before the user does.
    pub fn presses(&self) -> bool {
        // SAFETY: what it can't do is refused by the application.
        let told = unsafe { self.0.perform_action(&CFString::from_str("AXPress")) };
        matches!(told, AXError::Success | AXError::CannotComplete)
    }

    pub fn act(&self, name: &str) -> bool {
        // SAFETY: what it can't do is refused by the application.
        let told = unsafe { self.0.perform_action(&CFString::from_str(name)) };
        told == AXError::Success
    }

    pub fn moves(&self, to: CGPoint) -> bool {
        // SAFETY: the value is read during the call, and is of that kind.
        let value = unsafe { AXValue::new(AXValueType::CGPoint, NonNull::from(&to).cast()) };
        value.is_some_and(|value| self.put("AXPosition", &value))
    }

    /// What it answers under `name` to `about`.
    fn ask_about(&self, name: &str, about: &CFType) -> Option<CFRetained<CFType>> {
        let mut value: *const CFType = std::ptr::null();
        // SAFETY: what is written is this program's to give back.
        unsafe {
            let told = self.0.copy_parameterized_attribute_value(
                &CFString::from_str(name),
                about,
                NonNull::from(&mut value),
            );
            let value = NonNull::new(value.cast_mut())?;
            let value = CFRetained::from_raw(value);
            (told == AXError::Success).then_some(value)
        }
    }

    /// Whether the user can change what is told under `name`.
    fn lets_change(&self, name: &str) -> bool {
        let mut can = 0;
        // SAFETY: the answer is written to during the call only.
        let told = unsafe { self.0.is_attribute_settable(&CFString::from_str(name), NonNull::from(&mut can)) };
        told == AXError::Success && can != 0
    }

    /// Which of its letters are selected, as it counts them.
    fn chosen(&self) -> Option<Chosen> {
        shape(&*self.ask("AXSelectedTextRange")?, AXValueType::CFRange)
    }

    fn choose(&self, chosen: Chosen) -> bool {
        // SAFETY: the value is read during the call, and is of that kind.
        let value = unsafe { AXValue::new(AXValueType::CFRange, NonNull::from(&chosen).cast()) };
        value.is_some_and(|value| self.put("AXSelectedTextRange", &value))
    }

    pub fn sizes(&self, width: f64, height: f64) -> bool {
        let size = CGSize::new(width, height);
        // SAFETY: the value is read during the call, and is of that kind.
        let value = unsafe { AXValue::new(AXValueType::CGSize, NonNull::from(&size).cast()) };
        value.is_some_and(|value| self.put("AXSize", &value))
    }

    fn told(&self) -> Told {
        let names: Vec<CFRetained<CFString>> =
            ASKED.iter().map(|name| CFString::from_static_str(name)).collect();
        let names = CFArray::from_retained_objects(&names);
        let mut values: *const CFArray = std::ptr::null();
        // SAFETY: what is written is this program's to give back, and each
        // value is looked at for what it is before it is used.
        unsafe {
            let _ = self.0.copy_multiple_attribute_values(
                names.as_opaque(),
                AXCopyMultipleAttributeOptions(0),
                NonNull::from(&mut values),
            );
            let Some(values) = NonNull::new(values.cast_mut()) else {
                return Told(Vec::new());
            };
            let values =
                CFRetained::cast_unchecked::<CFArray<CFType>>(CFRetained::from_raw(values));
            Told(values.iter().map(Some).collect())
        }
    }

    /// What is in it, but for what a long list keeps out of sight.
    fn inside(&self, role: &str) -> Vec<Node> {
        let shorter = match role {
            "AXTable" | "AXOutline" => "AXVisibleRows",
            "AXList" | "AXBrowser" => "AXVisibleChildren",
            _ => return self.nodes("AXChildren"),
        };
        let seen = self.nodes(shorter);
        if seen.is_empty() { self.nodes("AXChildren") } else { seen }
    }
}

/// What a part is, in the words the agent is given. What it can't act on has
/// none.
fn role(role: &str, subrole: &str) -> Option<&'static str> {
    Some(match (role, subrole) {
        (_, "AXTabButton") => "tab",
        (_, "AXSwitch" | "AXToggle") => "checkbox",
        ("AXButton" | "AXMenuButton" | "AXDisclosureTriangle", _) => "button",
        ("AXLink", _) => "link",
        ("AXTextField" | "AXTextArea" | "AXSearchField" | "AXComboBox", _) => "field",
        ("AXPopUpButton", _) => "list box",
        ("AXCheckBox", _) => "checkbox",
        ("AXRadioButton", _) => "option",
        ("AXMenuItem" | "AXMenuBarItem", _) => "menu item",
        ("AXRow", "AXOutlineRow") => "tree item",
        ("AXRow", _) => "row",
        ("AXSlider", _) => "slider",
        ("AXIncrementor", _) => "number field",
        ("AXWebArea", _) => "document",
        ("AXColorWell" | "AXDateField" | "AXTimeField", _) => "control",
        _ => return None,
    })
}

fn tidy(text: &str) -> String {
    seen(text).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `text` without the marks that only say which way it is written.
fn seen(text: &str) -> String {
    text.replace(['\u{200e}', '\u{200f}', '\u{2068}', '\u{2069}', '\u{fffc}'], "")
}

/// What the buttons of a window's own frame are called: macOS only draws
/// them.
fn of_the_frame(subrole: &str) -> &'static str {
    match subrole {
        "AXCloseButton" => "Close",
        "AXMinimizeButton" => "Minimize",
        "AXZoomButton" | "AXFullScreenButton" => "Full screen",
        _ => "",
    }
}

/// The first of `names` that says something.
fn first(names: impl IntoIterator<Item = String>) -> String {
    names.into_iter().map(|name| tidy(&name)).find(|name| !name.is_empty()).unwrap_or_default()
}

fn element(role: &'static str, told: &Told, area: Area) -> Element {
    let secret = told.words("AXSubrole") == "AXSecureTextField";
    let mut value = Vec::new();
    if secret {
        value.push("a password".to_string());
    } else if matches!(role, "field" | "list box" | "number field" | "slider") {
        let text = told.at("AXValue").and_then(|value| {
            said(value).or_else(|| Some(value.downcast_ref::<CFNumber>()?.as_f64()?.to_string()))
        });
        if let Some(text) = text.filter(|text| !text.trim().is_empty()) {
            let short: String = text.chars().take(VALUE).collect();
            value.push(format!("“{}”", short.replace(['\r', '\n'], " ")));
        }
    }
    match (role, told.at("AXValue").and_then(yes)) {
        ("checkbox", Some(true)) => value.push("on".into()),
        ("checkbox", Some(false)) => value.push("off".into()),
        ("option" | "tab", Some(true)) => value.push("selected".into()),
        _ if told.is("AXSelected") && role != "field" => value.push("selected".into()),
        _ => {}
    }
    if told.is("AXFocused") && role != "document" {
        value.push("has the keyboard".into());
    }
    Element {
        role,
        name: first([
            of_the_frame(&told.words("AXSubrole")).to_string(),
            told.words("AXTitle"),
            told.words("AXDescription"),
            told.words("AXPlaceholderValue"),
            told.words("AXHelp"),
        ]),
        value: value.join(", "),
        area,
        // One that doesn't say can be pressed.
        enabled: told.at("AXEnabled").and_then(yes).unwrap_or(true),
    }
}

/// A walk through a window.
struct Walk {
    /// What is wanted of it is there.
    area: Area,
    until: Instant,
    parts: usize,
    found: Vec<Element>,
}

impl Walk {
    fn over(&self) -> bool {
        self.parts >= PARTS || Instant::now() > self.until
    }

    /// Looks at `node` and what is in it, and gives what is written there:
    /// it names what has no name of its own.
    fn through(&mut self, node: &Node, depth: usize) -> String {
        if self.over() || depth > 60 {
            return String::new();
        }
        self.parts += 1;
        let told = node.told();
        let kind = told.words("AXRole");
        if told.is("AXHidden") {
            return String::new();
        }
        let place = told.area();
        if let Some(place) = place
            && place.width > 0
            && place.height > 0
            && place.within(self.area).is_none()
        {
            return String::new();
        }
        if kind == "AXStaticText" {
            return first([told.words("AXValue"), told.words("AXTitle"), told.words("AXDescription")]);
        }
        let wanted = role(&kind, &told.words("AXSubrole"));
        let mut mine = None;
        if let (Some(role), Some(place)) = (wanted, place)
            && place.within(self.area).is_some_and(|seen| seen.has(place.middle()))
        {
            mine = Some(self.found.len());
            self.found.push(element(role, &told, place));
        }
        // What a button or a field is made of is of no use, but to name it.
        let named = mine.is_some_and(|mine| !self.found[mine].name.is_empty());
        let whole = matches!(wanted, Some("button" | "link" | "checkbox" | "option" | "tab"));
        if matches!(wanted, Some("field" | "slider" | "list box" | "number field"))
            || whole && named
        {
            return mine.map(|mine| self.found[mine].name.clone()).unwrap_or_default();
        }
        // The menu of an item is there even when it is closed.
        if kind == "AXMenuBarItem" && !told.is("AXSelected") {
            return String::new();
        }
        let before = self.found.len();
        let mut text = String::new();
        for inner in node.inside(&kind) {
            let more = self.through(&inner, depth + 1);
            if text.chars().count() < NAME && !more.is_empty() {
                if !text.is_empty() {
                    text.push(' ');
                }
                text.push_str(&more);
            }
        }
        if let Some(mine) = mine
            && !named
        {
            self.found[mine].name = text.chars().take(NAME).collect();
            if whole {
                self.found.truncate(before);
            }
        }
        if text.is_empty() {
            first([told.words("AXTitle"), told.words("AXDescription")])
        } else {
            text
        }
    }
}

/// Some only say what is in them once they are asked, by a name each has:
/// the browsers and what is made with one.
fn wake(process: i32) {
    static WOKEN: Mutex<Vec<i32>> = Mutex::new(Vec::new());
    let mut woken = WOKEN.lock().unwrap_or_else(PoisonError::into_inner);
    if woken.contains(&process) {
        return;
    }
    woken.push(process);
    drop(woken);
    let app = Node::app(process);
    let mut asked = app.set("AXManualAccessibility", true);
    let name = NSRunningApplication::runningApplicationWithProcessIdentifier(process)
        .and_then(|app| app.bundleIdentifier())
        .map(|name| name.to_string().to_lowercase())
        .unwrap_or_default();
    let browser = [
        "com.google.chrome", "org.chromium", "com.microsoft.edgemac", "com.brave.browser",
        "com.vivaldi", "com.operasoftware", "company.thebrowser",
    ];
    if browser.iter().any(|begins| name.starts_with(begins)) {
        asked |= app.set("AXEnhancedUserInterface", true);
    }
    if asked {
        std::thread::sleep(Duration::from_millis(300));
    }
}

/// What can be acted on in `window`, of the application `process`.
pub fn of(process: i32, window: &Node, area: Area) -> Vec<Element> {
    if !access::has(Need::Acting) {
        return Vec::new();
    }
    wake(process);
    let mut walk = Walk {
        area,
        until: Instant::now() + PATIENCE,
        parts: 0,
        found: Vec::new(),
    };
    walk.through(window, 0);
    walk.found
}

/// What is at `at` in the application `process`, whatever other is over it.
pub fn part(process: i32, at: Point) -> Option<(Node, Element)> {
    whole(Node::app(process).there(at)?, 5)
}

/// What `node` is now.
pub fn is(node: &Node) -> Option<Element> {
    whole(node.clone(), 1).map(|(_, element)| element)
}

/// What has the keyboard among what is of the application `process`.
pub fn holding(process: i32) -> Option<(Node, Element)> {
    whole(Node::app(process).nodes("AXFocusedUIElement").into_iter().next()?, 1)
}

pub fn elements(id: isize, area: Area) -> Vec<Element> {
    if !access::has(Need::Acting) {
        return Vec::new();
    }
    let Some(process) = frames::process_of(id) else {
        return Vec::new();
    };
    wake(process);
    let start = Instant::now();
    let mut walk = Walk {
        area,
        until: start + PATIENCE,
        parts: 0,
        found: Vec::new(),
    };
    let (app, window) = match frames::node(id) {
        Some((app, window)) => (app, Some(window)),
        None => (Node::app(process), None),
    };
    if let Some(window) = &window {
        walk.through(window, 0);
    }
    // The menus at the top of the screen are the application's too.
    for bar in app.nodes("AXMenuBar") {
        walk.until = walk.until.max(Instant::now() + Duration::from_millis(80));
        walk.through(&bar, 0);
    }
    log::debug!(
        "screen: {} elements among {} parts read in {:?}",
        walk.found.len(),
        walk.parts,
        start.elapsed()
    );
    walk.found
}

/// Gathers what is written in `node`, a line for each part.
fn gather(node: &Node, lines: &mut Vec<String>, long: &mut usize, until: Instant, depth: usize) {
    if *long >= READ || depth > 60 || Instant::now() > until {
        return;
    }
    let role = node.words("AXRole");
    match role.as_str() {
        "AXStaticText" | "AXTextArea" | "AXTextField" | "AXHeading"
            if node.words("AXSubrole") != "AXSecureTextField" =>
        {
            let text = node.words("AXValue");
            let text = if text.trim().is_empty() && role == "AXStaticText" {
                node.words("AXTitle")
            } else {
                text
            };
            let text = seen(&text);
            if !text.trim().is_empty() {
                *long += text.len();
                lines.push(text);
                return;
            }
        }
        "AXMenuBar" | "AXScrollBar" | "AXToolbar" => return,
        _ => {}
    }
    for inner in node.nodes("AXChildren") {
        gather(&inner, lines, long, until, depth + 1);
    }
}

pub fn text(id: isize) -> String {
    if !access::has(Need::Acting) {
        return String::new();
    }
    frames::node(id).map(|(_, window)| written(id, &window)).unwrap_or_default()
}

/// What is written in `window`, whose number is `id`.
pub fn written(id: isize, window: &Node) -> String {
    let (mut lines, mut long) = (Vec::new(), 0);
    gather(window, &mut lines, &mut long, Instant::now() + READING, 0);
    // What is run in a terminal last is at its end.
    let last = frames::known(id).is_some_and(|seen| crate::risk::is_terminal(&seen.program));
    cut(lines.join("\n"), last)
}

/// `text`, no longer than what is read of a window: its beginning, or its
/// end.
fn cut(mut text: String, last: bool) -> String {
    if text.len() > READ {
        if last {
            text = text.split_off(text.ceil_char_boundary(text.len() - READ));
        } else {
            text.truncate(text.floor_char_boundary(READ));
        }
    }
    text
}

/// What `node` is, or what it is a part of, with that part.
fn whole(mut node: Node, most: usize) -> Option<(Node, Element)> {
    for _ in 0..most {
        let told = node.told();
        let kind = role(&told.words("AXRole"), &told.words("AXSubrole"));
        if let (Some(role), Some(area)) = (kind, told.area()) {
            let mut element = element(role, &told, area);
            if element.name.is_empty() {
                let mut walk = Walk {
                    area,
                    until: Instant::now() + Duration::from_millis(120),
                    parts: 0,
                    found: Vec::new(),
                };
                element.name = walk.through(&node, 0).chars().take(NAME).collect();
            }
            return Some((node, element));
        }
        node = node.nodes("AXParent").into_iter().next()?;
    }
    None
}

pub fn at(at: Point) -> Option<Element> {
    if !access::has(Need::Acting) {
        return None;
    }
    // The screen itself may tell of the application's own drawings, which are
    // over all: the application under them is asked then.
    // SAFETY: it only gives what stands for the screen.
    let screen = Node(unsafe { AXUIElement::new_system_wide() });
    let node = screen.there(at).filter(|node| !node.process().is_some_and(is_ours)).or_else(|| {
        let process = frames::under(at).map(|seen| seen.process).or_else(frames::front_process)?;
        Node::app(process).there(at)
    })?;
    whole(node, 5).map(|(_, element)| element)
}

pub fn focused() -> Option<Element> {
    if !access::has(Need::Acting) {
        return None;
    }
    let app = Node::app(frames::front_process()?);
    let node = app.nodes("AXFocusedUIElement").into_iter().next()?;
    if node.process().is_some_and(is_ours) {
        return None;
    }
    whole(node, 1).map(|(_, element)| element)
}

/// Where the user writes in the application of the window `id`, whichever
/// has the keyboard now.
fn written_in(id: isize) -> Option<Node> {
    if !access::has(Need::Acting) {
        return None;
    }
    let node = Node::app(frames::process_of(id)?).nodes("AXFocusedUIElement").into_iter().next()?;
    (node.words("AXSubrole") != "AXSecureTextField").then_some(node)
}

pub fn selected(id: isize) -> Option<Selected> {
    let node = written_in(id)?;
    let writes = node.lets_change("AXValue");
    let mut text = node.words("AXSelectedText");
    if text.trim().is_empty() {
        // A page tells it another way.
        text = node
            .ask("AXSelectedTextMarkerRange")
            .and_then(|marks| node.ask_about("AXStringForTextMarkerRange", &marks))
            .and_then(|text| said(&text))
            .unwrap_or_default();
    }
    let text: String = seen(&text).replace('\r', "\n").chars().take(SELECTED).collect();
    let before = node.chosen().filter(|_| writes && text.trim().is_empty()).map(|cursor| {
        let all: Vec<u16> = node.words("AXValue").encode_utf16().collect();
        let end = usize::try_from(cursor.0.location).unwrap_or_default().min(all.len());
        String::from_utf16_lossy(&all[end.saturating_sub(BEFORE)..end])
    });
    Some(Selected { text, before: before.unwrap_or_default(), writes })
}

/// Selects `text` again where it was just written. Whether that is what is
/// selected then.
pub fn select(id: isize, text: &str) -> bool {
    let Some(node) = written_in(id) else { return false };
    let all = node.words("AXValue");
    let cursor = node.chosen().map(|cursor| cursor.0.location + cursor.0.length);
    let found = last_place(&all, text, cursor.and_then(|cursor| usize::try_from(cursor).ok()));
    let Some((location, length)) = found else { return false };
    node.choose(Chosen(CFRange { location: location as isize, length: length as isize }))
        && same_words(&node.words("AXSelectedText"), text)
}

/// Where `text` is in `all`, the last time before `cursor` when there is one:
/// both count the letters as macOS does.
fn last_place(all: &str, text: &str, cursor: Option<usize>) -> Option<(usize, usize)> {
    let long = |text: &str| text.encode_utf16().count();
    let places = || all.rmatch_indices(text).map(|(at, _)| (long(&all[..at]), long(text)));
    let before = |(at, length): &(usize, usize)| cursor.is_none_or(|cursor| at + length <= cursor);
    places().find(before).or_else(|| places().next()).filter(|_| !text.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_written_is_found_where_the_cursor_is() {
        assert_eq!(last_place("é😀 one one one", "one", Some(8)), Some((4, 3)));
        assert_eq!(last_place("one one", "one", None), Some((4, 3)));
        assert_eq!(last_place("one", "two", None), None);
    }

    #[test]
    fn what_can_be_acted_on_has_a_role() {
        assert_eq!(role("AXButton", ""), Some("button"));
        assert_eq!(role("AXRadioButton", "AXTabButton"), Some("tab"));
        assert_eq!(role("AXTextField", "AXSecureTextField"), Some("field"));
        assert_eq!(role("AXRow", "AXOutlineRow"), Some("tree item"));
        assert_eq!(role("AXGroup", ""), None);
        assert_eq!(role("AXStaticText", ""), None);
    }

    #[test]
    fn a_long_text_is_cut_at_the_end_that_matters_less() {
        let long = format!("{}é{}", "a".repeat(READ), "z".repeat(READ - 1));
        assert!(cut(long.clone(), false).ends_with('a'));
        assert!(cut(long.clone(), true).starts_with('z'));
        assert!(cut(long, true).len() <= READ);
        assert_eq!(cut("short".into(), true), "short");
    }
}
