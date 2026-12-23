//! One window of another application, worked in while the user is in theirs.
//!
//! Each kind of window hears another way, found by trying them one by one
//! (`examples/behind`):
//!
//! - One made of Windows' own controls takes the messages posted to them. What
//!   is there for those who can't see often only changes what they show, and
//!   the application doesn't know.
//! - A page takes what is there for those who can't see. For keys it has to
//!   be given the keyboard among the windows of its own application first.
//! - One that draws itself whole (WPF, WinUI) takes that too, and no key.
//!
//! What Windows does when it isn't told otherwise sends keys to the whole
//! computer to get to the front first: it is told.

use super::{
    capture, elements,
    frames::{self, area_of, class_of, is_ours, process_of, reachable, title_of, window},
    lit, reading,
};
use crate::{
    behind::{Lamp, Pressed, WAKES_PAGES, Window, brought_up},
    machine::{Area, Chord, Done, Element, Frame, Key, Modifier, Pixels, Point, Trouble},
    reading::Word,
};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    thread::sleep,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
        Graphics::Gdi::{HMONITOR, MONITOR_DEFAULTTONEAREST, MonitorFromWindow, ScreenToClient},
        System::{
            Com::{COINIT_MULTITHREADED, CoInitializeEx},
            Threading::{AttachThreadInput, GetCurrentThreadId},
            Variant::VARIANT,
        },
        UI::{
            Accessibility::*,
            HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
            Input::KeyboardAndMouse::{
                GetAsyncKeyState, GetKeyboardState, IsWindowEnabled, MAPVK_VK_TO_VSC,
                MapVirtualKeyW, SetFocus, SetKeyboardState, VIRTUAL_KEY, VK_CONTROL, VK_LBUTTON, VK_LWIN,
                VK_MBUTTON, VK_MENU, VK_RBUTTON, VK_RETURN, VK_RWIN, VK_SHIFT, VK_TAB,
            },
            WindowsAndMessaging::*,
        },
    },
    core::{BSTR, HRESULT, Interface},
};

/// How long the application is given to do what it is asked. A button that
/// opens a question may not answer before the user does.
const PATIENCE: Duration = Duration::from_millis(1500);
/// How long a field is given to hold what was put in it.
const TAKES: Duration = Duration::from_millis(250);
/// How long a page is given to say what is in it, the first time.
const TELLS: Duration = Duration::from_millis(2500);
/// What was found at a place is still there for this long.
const FRESH: Duration = Duration::from_millis(400);
/// How long after a step the application may still come to the front by itself.
const WATCHED: Duration = Duration::from_millis(3000);

// Messages of the controls: the crate keeps them with all the rest of them.
const EM_SETSEL: u32 = 0x00b1;
const EM_REPLACESEL: u32 = 0x00c2;
const CB_GETCOUNT: u32 = 0x0146;
const CB_GETLBTEXT: u32 = 0x0148;
const CB_GETLBTEXTLEN: u32 = 0x0149;
const CB_FINDSTRING: u32 = 0x014c;
const CB_SETCURSEL: u32 = 0x014e;
const CB_FINDSTRINGEXACT: u32 = 0x0158;
/// What a list tells the window it is in: a choice is made, and it is over.
const CBN_SELCHANGE: usize = 1;
const CBN_SELENDOK: usize = 9;
const ES_MULTILINE: isize = 4;

/// What a window hears.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Controls,
    Page,
    Drawn,
}

/// Those that say nothing when a message posted to them does nothing.
fn kind_of(window: HWND) -> Kind {
    let class = class_of(window);
    let is = |known: &str| class.starts_with(known);
    if is("Chrome_") || is("Mozilla") {
        Kind::Page
    } else if ["HwndWrapper[", "Microsoft.UI.", "WinUI", "Windows.UI.", "ApplicationFrame", "InputSite", "Qt"]
        .into_iter()
        .any(is)
    {
        Kind::Drawn
    } else {
        Kind::Controls
    }
}

/// What made `element`. A part of a control may not say it: what it is in does.
fn kind(automation: &IUIAutomation, element: &IUIAutomationElement) -> Kind {
    let mut part = Some(element.clone());
    // SAFETY: it only asks the application, on the thread it is asked from.
    let walker = unsafe { automation.ControlViewWalker() }.ok();
    for _ in 0..4 {
        let Some(one) = part else { break };
        // SAFETY: as above.
        let made_with = unsafe { one.CurrentFrameworkId() }.unwrap_or_default().to_string();
        match made_with.as_str() {
            "Win32" | "WinForm" => return Kind::Controls,
            "Chrome" | "Gecko" => return Kind::Page,
            // SAFETY: as above.
            "" => part = walker.as_ref().and_then(|walker| unsafe { walker.GetParentElement(&one) }.ok()),
            _ => return Kind::Drawn,
        }
    }
    Kind::Drawn
}

fn thread_of(window: HWND) -> u32 {
    // SAFETY: it only gives a number.
    unsafe { GetWindowThreadProcessId(window, None) }
}

/// The user's window.
fn front() -> HWND {
    // SAFETY: it only gives the window in front.
    unsafe { GetForegroundWindow() }
}

/// Whether `other` was opened by the window `id`, or is it.
fn is_of(other: HWND, id: isize) -> bool {
    // Windows' own way up stops at a window that has a frame of its own.
    // SAFETY: each only looks for a window.
    unsafe {
        let mut one = GetAncestor(other, GA_ROOT);
        for _ in 0..8 {
            if one.is_invalid() || one == window(id) {
                break;
            }
            one = GetWindow(one, GW_OWNER).unwrap_or_default();
        }
        one == window(id)
    }
}

fn failed(error: &windows::core::Error) -> Trouble {
    const DISABLED: HRESULT = HRESULT(0x8004_0200_u32 as i32);
    const GONE: HRESULT = HRESULT(0x8004_0201_u32 as i32);
    /// It says it does that, and doesn't.
    const REFUSED: [HRESULT; 2] = [HRESULT(0x8013_1509_u32 as i32), HRESULT(0x8004_0204_u32 as i32)];
    match error.code() {
        DISABLED => Trouble("it is disabled: do first what enables it".into()),
        GONE => Trouble("it isn't there any more: see what is there now".into()),
        code if REFUSED.contains(&code) => Trouble::needs_front(),
        _ => Trouble(format!("the application refused it: {}", error.message())),
    }
}

fn offers<T: Interface>(element: &IUIAutomationElement, pattern: UIA_PATTERN_ID) -> Option<T> {
    // SAFETY: the pattern is of the kind asked, or refused.
    unsafe { element.GetCurrentPatternAs::<T>(pattern) }.ok()
}

fn post(to: HWND, message: u32, wide: usize, long: isize) -> Done {
    // SAFETY: what is posted holds no address.
    unsafe { PostMessageW(Some(to), message, WPARAM(wide), LPARAM(long)) }.map_err(|error| failed(&error))
}

/// Sends what has to be answered, without waiting for one that is stuck.
fn send(to: HWND, message: u32, wide: usize, long: isize) -> Done<isize> {
    let mut answer = 0;
    // SAFETY: Windows carries the text of these messages to the other
    // application, for the time of the call.
    let sent: LRESULT = unsafe {
        SendMessageTimeoutW(
            to,
            message,
            WPARAM(wide),
            LPARAM(long),
            SMTO_ABORTIFHUNG,
            1000,
            Some(&mut answer),
        )
    };
    if sent.0 == 0 {
        return Err(Trouble("the application doesn't answer".into()));
    }
    Ok(answer as isize)
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// Waits until `to` has taken in what it was posted.
fn settle(to: HWND) {
    let _ = send(to, WM_NULL, 0, 0);
}

fn place(at: POINT) -> isize {
    ((at.y as u16 as usize) << 16 | at.x as u16 as usize) as isize
}

/// The part of `window` that is at `at`, whatever is over the window.
fn deepest(window: HWND, at: Point) -> (HWND, POINT) {
    let mut part = window;
    loop {
        let mut inside = POINT { x: at.x, y: at.y };
        // SAFETY: each only looks at a window.
        let found = unsafe {
            let _ = ScreenToClient(part, &mut inside);
            ChildWindowFromPointEx(part, inside, CWP_SKIPINVISIBLE | CWP_SKIPTRANSPARENT)
        };
        if found.is_invalid() || found == part {
            return (part, inside);
        }
        part = found;
    }
}

/// The windows `id` opened over itself, the one over the others first: those
/// it waits for an answer to, and the rest: menus, lists, what a browser says
/// in a corner. These are seen and pressed as a part of it.
fn opened(id: isize) -> (Vec<HWND>, Vec<HWND>) {
    // Nothing can be done in it meanwhile.
    // SAFETY: it only looks at the window.
    let waits = !unsafe { IsWindowEnabled(window(id)) }.as_bool();
    let mut first = true;
    frames::every()
        .into_iter()
        .filter(|&other| other != window(id) && is_of(other, id))
        .filter(|&other| {
            let area = area_of(other);
            area.width > 1 && area.height > 1
        })
        .partition(|&other| {
            // SAFETY: it only looks at the window.
            let answers = unsafe { IsWindowEnabled(other) }.as_bool();
            waits && answers && (std::mem::take(&mut first) || !title_of(other).is_empty())
        })
}

type Job = Box<dyn FnOnce(&mut Hand) + Send>;

/// The window, and the thread that does what is asked in it: another
/// application may be slow, or stuck.
pub struct Only {
    id: isize,
    process: u32,
    thread: u32,
    reader: elements::Reader,
    hand: Mutex<Option<Sender<Job>>>,
    guard: Arc<Guard>,
    /// It was minimised when the work began.
    minimised: AtomicBool,
    /// Its page was given the time to say what is in it.
    asked: AtomicBool,
    /// And said nothing.
    mute: AtomicBool,
    lamp: Lamp,
}

impl Only {
    pub fn new(id: isize) -> Option<Self> {
        let target = window(id);
        // SAFETY: it only looks at the window.
        if !unsafe { IsWindow(Some(target)) }.as_bool() || is_ours(target) {
            return None;
        }
        Some(Self {
            id,
            process: process_of(target),
            thread: thread_of(target),
            reader: elements::Reader::default(),
            hand: Mutex::new(None),
            guard: Arc::new(Guard::default()),
            minimised: AtomicBool::new(false),
            asked: AtomicBool::new(false),
            mute: AtomicBool::new(false),
            lamp: Lamp::default(),
        })
    }

    /// Asks for something, on the thread it has for it. `None` when it wasn't
    /// answered in time.
    fn ask<T: Send + 'static>(
        &self,
        job: impl FnOnce(&mut Hand) -> T + Send + 'static,
    ) -> Option<T> {
        let (answer, answered) = channel();
        let mut hand = self.hand.lock().unwrap_or_else(|error| error.into_inner());
        let working = hand.get_or_insert_with(|| start(self.id, self.thread));
        let job: Job = Box::new(move |hand| {
            let _ = answer.send(job(hand));
        });
        if working.send(job).is_err() {
            *hand = None;
            return None;
        }
        match answered.recv_timeout(PATIENCE) {
            Ok(answer) => Some(answer),
            Err(why) => {
                if why == RecvTimeoutError::Timeout {
                    log::debug!("screen: a window behind didn't answer in time");
                }
                *hand = None;
                None
            }
        }
    }

    /// The same, for what changes something: the window is kept from coming to
    /// the front, or over the others.
    fn act<T: Send + 'static>(
        &self,
        job: impl FnOnce(&mut Hand) -> Done<T> + Send + 'static,
    ) -> Done<T> {
        self.can_be_reached()?;
        self.guard.clone().watch(self.id, self.process);
        self.ask(job).unwrap_or_else(|| Err(Trouble("the application doesn't answer".into())))
    }

    fn can_be_reached(&self) -> Done {
        // SAFETY: it only looks at the window.
        if !unsafe { IsWindow(Some(window(self.id))) }.as_bool() {
            return Err(Trouble("the window is closed".into()));
        }
        reachable(window(self.id))
    }

    /// Its windows, the one over the others first, by their numbers.
    fn all(&self) -> Vec<isize> {
        let (asks, over) = opened(self.id);
        over.into_iter().chain(asks).map(|other| other.0 as isize).chain([self.id]).collect()
    }
}

impl Drop for Only {
    fn drop(&mut self) {
        // As it was found, unless the user went to it since.
        // SAFETY: a window that is gone is refused.
        if self.minimised.load(Ordering::SeqCst) && !self.is_in_front() {
            let _ = unsafe { ShowWindowAsync(window(self.id), SW_SHOWMINNOACTIVE) };
        }
    }
}

impl Window for Only {
    fn frames(&self) -> Vec<Frame> {
        super::aware();
        // SAFETY: it only looks at the window.
        if !unsafe { IsWindow(Some(window(self.id))) }.as_bool() {
            return Vec::new();
        }
        opened(self.id).0.into_iter().chain([window(self.id)]).map(frames::frame).collect()
    }

    fn over(&self) -> Vec<Frame> {
        super::aware();
        opened(self.id).1.into_iter().map(frames::frame).collect()
    }

    fn scale(&self) -> f32 {
        super::aware();
        let (mut across, mut down) = (96, 96);
        // SAFETY: both are written to during the call only.
        let _ = unsafe {
            let screen: HMONITOR = MonitorFromWindow(window(self.id), MONITOR_DEFAULTTONEAREST);
            GetDpiForMonitor(screen, MDT_EFFECTIVE_DPI, &mut across, &mut down)
        };
        across as f32 / 96.
    }

    fn picture(&self, frame: &Frame) -> Done<Pixels> {
        super::aware();
        capture::of_window(window(frame.id), frame.area)
    }

    fn read(&self, pixels: &Pixels, area: Area, scale: f32) -> Vec<Vec<Word>> {
        reading::read(pixels, area, scale)
    }

    fn elements(&self, id: isize, area: Area) -> Vec<Element> {
        super::aware();
        let mut windows: Vec<isize> = match id == self.id {
            true => opened(self.id).1.into_iter().map(|other| other.0 as isize).collect(),
            false => Vec::new(),
        };
        windows.push(id);
        let mut found = self.reader.elements(windows.clone(), area);
        // A page says what is in it only once it was asked, and a moment later.
        if id == self.id && kind_of(window(id)) == Kind::Page {
            self.lamp.stays(lit::keep);
            let until = Instant::now() + TELLS;
            let waits = lit::is_lit() && !self.asked.swap(true, Ordering::SeqCst);
            while waits && !has_page(&found) && Instant::now() < until {
                sleep(Duration::from_millis(80));
                found = self.reader.elements(windows.clone(), area);
            }
            self.mute.store(!has_page(&found), Ordering::SeqCst);
        }
        found
    }

    fn text(&self, id: isize) -> String {
        self.reader.text(id)
    }

    fn at(&self, at: Point) -> Option<Element> {
        super::aware();
        let all = self.all();
        self.ask(move |hand| Some(hand.at(&all, at)?.1)).flatten()
    }

    fn focused(&self) -> Option<Element> {
        super::aware();
        let all = self.all();
        self.ask(move |hand| hand.focused(&all)).flatten()
    }

    fn press(&self, at: Point, times: u8) -> Done<Pressed> {
        super::aware();
        self.can_be_reached()?;
        self.guard.clone().watch(self.id, self.process);
        let (all, asked) = (self.all(), Arc::new(AtomicBool::new(false)));
        let asks = asked.clone();
        match self.ask(move |hand| hand.press(&all, at, times, &asks)) {
            Some(pressed) => pressed,
            // It was pressed, and opened what waits for an answer.
            None if asked.load(Ordering::SeqCst) => Ok(Pressed::Other),
            None => Err(Trouble("the application doesn't answer".into())),
        }
    }

    fn set(&self, text: &str) -> Done {
        let text = text.replace("\r\n", "\n");
        self.act(move |hand| hand.set(&text))
    }

    fn choose(&self, text: &str) -> Done {
        let text = text.trim().to_string();
        self.act(move |hand| hand.choose(&text))
    }

    fn write(&self, text: &str) -> Done {
        let text = text.replace("\r\n", "\n");
        self.act(move |hand| hand.write(&text))
    }

    fn key(&self, chord: &Chord) -> Done {
        let chord = chord.clone();
        self.act(move |hand| hand.key(&chord))
    }

    fn scroll(&self, at: Point, right: i32, down: i32) -> Done {
        super::aware();
        let all = self.all();
        self.act(move |hand| hand.scroll(&all, at, right, down))
    }

    fn close(&self, id: isize) -> Done {
        self.can_be_reached()?;
        if !self.all().contains(&id) {
            return Err(Trouble("only this window can be worked in from here".into()));
        }
        self.guard.clone().watch(self.id, self.process);
        post(window(id), WM_CLOSE, 0, 0)
    }

    fn put_back(&self) -> Done {
        let target = window(self.id);
        // SAFETY: a window that is gone is refused by each.
        unsafe {
            if !IsIconic(target).as_bool() {
                return Ok(());
            }
            self.minimised.store(true, Ordering::SeqCst);
            let _ = ShowWindowAsync(target, SW_SHOWNOACTIVATE);
            let stays = SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_ASYNCWINDOWPOS;
            let _ = SetWindowPos(target, Some(HWND_BOTTOM), 0, 0, 0, 0, stays);
        }
        let until = Instant::now() + Duration::from_millis(600);
        // SAFETY: it only looks at the window.
        while unsafe { IsIconic(target) }.as_bool() {
            if Instant::now() > until {
                return Err(Trouble("the window stays minimised".into()));
            }
            sleep(Duration::from_millis(10));
        }
        // A page draws itself again once it is seen.
        sleep(Duration::from_millis(200));
        Ok(())
    }

    fn is_in_front(&self) -> bool {
        let front = front();
        !front.is_invalid() && is_of(front, self.id) && !self.guard.came_by_itself()
    }

    fn sleeps(&self) -> bool {
        kind_of(window(self.id)) == Kind::Page && !lit::is_lit()
    }

    fn is_mute(&self) -> bool {
        self.mute.load(Ordering::SeqCst)
    }
}

/// Keeps a window from coming to the front by itself, or over the others,
/// for a while after something was done in it.
#[derive(Default)]
struct Guard {
    /// Counts the steps: each is watched for as long.
    steps: AtomicU64,
    watching: AtomicBool,
    /// It is in front, and the user didn't go to it.
    came: AtomicBool,
}

/// Whether one of the keys and buttons that take the user to another window is
/// pressed, or was since this was last asked.
fn goes_elsewhere() -> bool {
    [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON, VK_MENU, VK_LWIN, VK_RWIN, VK_TAB]
        .into_iter()
        // SAFETY: it only gives a number.
        .map(|key| unsafe { GetAsyncKeyState(i32::from(key.0)) })
        .fold(false, |went, state| went | (state != 0))
}

impl Guard {
    fn came_by_itself(&self) -> bool {
        self.came.load(Ordering::SeqCst)
    }

    fn watch(self: Arc<Self>, id: isize, process: u32) {
        self.steps.fetch_add(1, Ordering::SeqCst);
        if self.watching.swap(true, Ordering::SeqCst) {
            return;
        }
        let users = front();
        let above = over(id);
        let watched = self.clone();
        let (users, above) = (users.0 as isize, above.map(|above| above.0 as isize));
        let started = std::thread::Builder::new().name("behind".into()).spawn(move || {
            watched.keeps(id, process, window(users), above.map(window));
            watched.came.store(false, Ordering::SeqCst);
            watched.watching.store(false, Ordering::SeqCst);
        });
        if let Err(error) = started {
            log::warn!("screen: a window behind isn't watched: {error}");
            self.watching.store(false, Ordering::SeqCst);
        }
    }

    fn keeps(&self, id: isize, process: u32, mut users: HWND, mut above: Option<HWND>) {
        let (mut step, mut since) = (self.steps.load(Ordering::SeqCst), Instant::now());
        let mut went = None;
        let mut brought = brought_up();
        goes_elsewhere();
        while since.elapsed() < WATCHED {
            sleep(Duration::from_millis(10));
            let now = self.steps.load(Ordering::SeqCst);
            if now != step {
                (step, since) = (now, Instant::now());
            }
            if goes_elsewhere() || std::mem::replace(&mut brought, brought_up()) != brought {
                went = Some(Instant::now());
            }
            let front = front();
            if front != users && !front.is_invalid() {
                let by_hand = went.is_some_and(|when: Instant| when.elapsed() < Duration::from_millis(700));
                if by_hand || process_of(front) != process || users.is_invalid() {
                    // The user went there. In the window itself, it is theirs.
                    users = front;
                    above = over(id);
                } else {
                    log::info!("screen: a window behind came to the front, and is sent back");
                    self.came.store(true, Ordering::SeqCst);
                    frames::bring(users);
                    self.came.store(false, Ordering::SeqCst);
                }
            }
            if !is_of(users, id) {
                stays_under(id, above);
            }
        }
    }
}

/// The nearest window over `id` that is seen, but those that stay over all.
fn over(id: isize) -> Option<HWND> {
    let mut next = window(id);
    // SAFETY: each only looks at windows.
    unsafe {
        while let Ok(above) = GetWindow(next, GW_HWNDPREV) {
            let stays = GetWindowLongPtrW(above, GWL_EXSTYLE) & WS_EX_TOPMOST.0 as isize != 0;
            let area = area_of(above);
            if !stays
                && IsWindowVisible(above).as_bool()
                && !IsIconic(above).as_bool()
                && !is_of(above, id)
                && area.width > 1
                && area.height > 1
            {
                return Some(above);
            }
            next = above;
        }
    }
    None
}

/// Puts the window back under the one that was over it.
fn stays_under(id: isize, above: Option<HWND>) {
    let Some(above) = above else { return };
    // SAFETY: each only looks at windows, or moves one under another.
    unsafe {
        if !IsWindowVisible(above).as_bool() || IsIconic(above).as_bool() || is_of(above, id) {
            return;
        }
        // From the one that was over it to the bottom: it is there when it
        // stayed under.
        let mut next = GetWindow(above, GW_HWNDNEXT).ok();
        while let Some(under) = next {
            if under == window(id) {
                return;
            }
            next = GetWindow(under, GW_HWNDNEXT).ok();
        }
        let stays = SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_ASYNCWINDOWPOS;
        let _ = SetWindowPos(window(id), Some(above), 0, 0, 0, 0, stays);
    }
}

fn start(id: isize, thread: u32) -> Sender<Job> {
    let (sender, jobs): (_, Receiver<Job>) = channel();
    let started = std::thread::Builder::new().name("behind".into()).spawn(move || {
        super::aware();
        // SAFETY: the thread is this one's own, for as long as it runs.
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        match elements::Asking::new() {
            Ok(asking) => {
                // Without this it sends keys to the computer to give the
                // keyboard to what it presses.
                // SAFETY: the object is used on this thread, and counted.
                let quiet = asking
                    .automation
                    .cast::<IUIAutomation2>()
                    .and_then(|more| unsafe { more.SetAutoSetFocus(false) });
                if let Err(error) = quiet {
                    log::warn!("screen: a window behind can't be worked in: {error}");
                    return;
                }
                let mut hand = Hand { asking, id, thread, last: None, held: None };
                for job in jobs {
                    job(&mut hand);
                }
            }
            Err(error) => log::warn!("screen: a window behind can't be worked in: {error}"),
        }
    });
    if let Err(error) = started {
        log::warn!("screen: a window behind can't be worked in: {error}");
    }
    sender
}

/// Does each thing in the window, on a thread of its own.
struct Hand {
    asking: elements::Asking,
    id: isize,
    thread: u32,
    /// What was last found, and where.
    last: Option<(Point, Instant, IUIAutomationElement, Element)>,
    /// The field or the list that was pressed.
    held: Option<IUIAutomationElement>,
}

impl Hand {
    fn at(&mut self, windows: &[isize], at: Point) -> Option<(IUIAutomationElement, Element)> {
        let found = self.asking.within(windows, at).ok().flatten()?;
        self.last = Some((at, Instant::now(), found.0.clone(), found.1.clone()));
        Some(found)
    }

    /// What has the keyboard among its windows, a control of its own.
    fn part_with_keyboard(&self) -> Option<HWND> {
        let mut info = GUITHREADINFO {
            cbSize: size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: what is told is written to during the call only.
        unsafe { GetGUIThreadInfo(self.thread, &mut info) }.ok()?;
        // Another window of the application may have it: the user's.
        // SAFETY: it only looks for a window.
        let of = unsafe { GetAncestor(info.hwndFocus, GA_ROOT) };
        (!info.hwndFocus.is_invalid() && is_of(of, self.id)).then_some(info.hwndFocus)
    }

    fn focused(&self, windows: &[isize]) -> Option<Element> {
        // SAFETY: every object is used on this thread, and counted.
        unsafe {
            let told = &self.asking.told;
            if let Some(held) = &self.held {
                return elements::read(&held.BuildUpdatedCache(told).ok()?);
            }
            let automation = &self.asking.automation;
            if let Some(part) = self.part_with_keyboard()
                && kind_of(part) == Kind::Controls
            {
                return elements::read(&automation.ElementFromHandleBuildCache(part, told).ok()?);
            }
            let has = automation
                .CreatePropertyCondition(UIA_HasKeyboardFocusPropertyId, &VARIANT::from(true))
                .ok()?;
            windows.iter().find_map(|id| {
                let root = automation.ElementFromHandle(window(*id)).ok()?;
                elements::read(&root.FindFirstBuildCache(TreeScope_Descendants, &has, told).ok()?)
            })
        }
    }

    /// Whether it is one of those a menu bar shows: each opens a menu.
    fn is_of_a_bar(&self, item: &IUIAutomationElement) -> bool {
        // SAFETY: every object is used on this thread, and counted.
        unsafe {
            let walker = self.asking.automation.ControlViewWalker();
            let holds = walker.and_then(|walker| walker.GetParentElement(item));
            holds.and_then(|holds| holds.CurrentControlType()).is_ok_and(|kind| kind == UIA_MenuBarControlTypeId)
        }
    }

    /// Whether giving the window the keyboard would take the user's: they are
    /// in another window of the same application.
    fn is_beside_the_user(&self) -> bool {
        let front = front();
        !front.is_invalid() && thread_of(front) == self.thread && !is_of(front, self.id)
    }

    fn press(
        &mut self,
        windows: &[isize],
        at: Point,
        times: u8,
        asked: &AtomicBool,
    ) -> Done<Pressed> {
        let fresh = self.last.take().filter(|(there, when, ..)| *there == at && when.elapsed() < FRESH);
        let found = match fresh {
            Some((_, _, element, told)) => Some((element, told)),
            None => self.at(windows, at),
        };
        self.held = None;
        let top = windows.iter().find(|id| area_of(window(**id)).has(at)).copied().unwrap_or(self.id);
        // SAFETY: it only looks at the window.
        if !unsafe { IsWindowEnabled(window(top)) }.as_bool() {
            return Err(Trouble("the window waits for an answer to what it asks: see that first".into()));
        }
        let Some((element, told)) = found else {
            return self.click(top, at, times).map(|()| Pressed::Other);
        };
        if !told.enabled {
            return Err(Trouble("it is disabled: do first what enables it".into()));
        }
        let kind = kind(&self.asking.automation, &element);
        let on = match told.role {
            "field" | "number field" => Pressed::Field,
            // The whole of a page is one too.
            "document" if kind != Kind::Page => Pressed::Field,
            "list box" => Pressed::List,
            _ => Pressed::Other,
        };
        if times > 1 {
            return self.click(top, at, times).map(|()| Pressed::Other);
        }
        if on != Pressed::Other {
            self.held = Some(element);
            return Ok(on);
        }
        // What is opened by a menu is over the user's windows.
        let opens = offers::<IUIAutomationExpandCollapsePattern>(&element, UIA_ExpandCollapsePatternId);
        if told.role == "menu item" && kind != Kind::Page && (opens.is_some() || self.is_of_a_bar(&element)) {
            return Err(Trouble::needs_front());
        }
        if kind == Kind::Controls && told.role != "menu item" {
            // SAFETY: it only asks the application.
            let own = unsafe { element.CurrentNativeWindowHandle() }.unwrap_or_default();
            if !own.is_invalid() && class_of(own).to_uppercase().contains("BUTTON") {
                if self.is_beside_the_user() {
                    return Err(Trouble::needs_front());
                }
                return post(own, BM_CLICK, 0, 0).map(|()| Pressed::Other);
            }
            return self.click(top, at, 1).map(|()| Pressed::Other);
        }
        let done = |done: windows::core::Result<()>| {
            done.map(|()| Pressed::Other).map_err(|error| failed(&error))
        };
        asked.store(true, Ordering::SeqCst);
        // SAFETY: each only asks the application.
        unsafe {
            if let Some(ticks) = offers::<IUIAutomationTogglePattern>(&element, UIA_TogglePatternId) {
                return done(ticks.Toggle());
            }
            if let Some(one) =
                offers::<IUIAutomationSelectionItemPattern>(&element, UIA_SelectionItemPatternId)
            {
                return done(one.Select());
            }
            if let Some(button) = offers::<IUIAutomationInvokePattern>(&element, UIA_InvokePatternId) {
                return done(button.Invoke());
            }
            if let Some(opens) = opens {
                let open = opens.CurrentExpandCollapseState() == Ok(ExpandCollapseState_Expanded);
                return done(if open { opens.Collapse() } else { opens.Expand() });
            }
            if kind == Kind::Page
                && let Some(usual) = offers::<IUIAutomationLegacyIAccessiblePattern>(
                    &element,
                    UIA_LegacyIAccessiblePatternId,
                )
                && usual.CurrentDefaultAction().is_ok_and(|named| !named.is_empty())
                && usual.DoDefaultAction().is_ok()
            {
                return Ok(Pressed::Other);
            }
        }
        asked.store(false, Ordering::SeqCst);
        self.click(top, at, 1).map(|()| Pressed::Other)
    }

    /// Posts a click where nothing else presses.
    fn click(&self, top: isize, at: Point, times: u8) -> Done {
        let (part, inside) = deepest(window(top), at);
        let kind = kind_of(part);
        if kind == Kind::Drawn || self.is_beside_the_user() || kind == Kind::Page && !wakes_pages() {
            return Err(Trouble::needs_front());
        }
        let to = place(inside);
        post(part, WM_MOUSEMOVE, 0, to)?;
        for time in 0..times.clamp(1, 3) {
            let down = if time % 2 == 1 { WM_LBUTTONDBLCLK } else { WM_LBUTTONDOWN };
            post(part, down, 1, to)?;
            sleep(Duration::from_millis(15));
            post(part, WM_LBUTTONUP, 0, to)?;
        }
        Ok(())
    }

    /// Gives the page the keyboard, within its own application, and `field`,
    /// when there is one, in the page: where the keys are to go then.
    fn wake(&self, field: Option<&IUIAutomationElement>) -> Done<HWND> {
        if !wakes_pages() || self.is_beside_the_user() {
            return Err(Trouble::needs_front());
        }
        let has = |one: &IUIAutomationElement| {
            // SAFETY: it only asks the application.
            unsafe { one.CurrentHasKeyboardFocus() }.is_ok_and(|has| has.as_bool())
        };
        let mut stirred = false;
        if self.part_with_keyboard().is_none() {
            // As Windows does when the user comes to it. One that isn't awake
            // presses some keys twice.
            self.joined(|| {
                // SAFETY: a window that is gone is refused.
                let _ = unsafe { SetFocus(Some(window(self.id))) };
                Ok(())
            })?;
            settle(window(self.id));
            stirred = true;
        }
        let page = match (field, self.part_with_keyboard()) {
            (None, None) => self.page(),
            _ => None,
        };
        if let Some(field) = field.or(page.as_ref()).filter(|field| !has(field)) {
            // The newer way sends keys to get to the front first.
            // SAFETY: it only asks the application.
            unsafe {
                offers::<IUIAutomationLegacyIAccessiblePattern>(field, UIA_LegacyIAccessiblePatternId)
                    .ok_or_else(Trouble::needs_front)?
                    .Select(SELFLAG_TAKEFOCUS as i32)
            }
            .map_err(|error| failed(&error))?;
            let until = Instant::now() + TAKES;
            while !(has(field) && self.part_with_keyboard().is_some()) && Instant::now() < until {
                sleep(Duration::from_millis(5));
            }
            stirred = true;
        }
        if stirred {
            sleep(Duration::from_millis(40));
        }
        self.part_with_keyboard().ok_or_else(Trouble::needs_front)
    }

    /// The page of a browser, in its window.
    fn page(&self) -> Option<IUIAutomationElement> {
        // SAFETY: every object is used on this thread, and counted.
        unsafe {
            let automation = &self.asking.automation;
            let kind = VARIANT::from(UIA_DocumentControlTypeId.0);
            let page = automation.CreatePropertyCondition(UIA_ControlTypePropertyId, &kind).ok()?;
            let root = automation.ElementFromHandle(window(self.id)).ok()?;
            root.FindFirst(TreeScope_Descendants, &page).ok()
        }
    }

    /// Where the keys are to go: what was pressed, or what has the keyboard
    /// among its windows.
    fn keyboard(&self) -> Done<HWND> {
        if let Some(own) = self.control() {
            return Ok(own);
        }
        if let Some(held) = &self.held {
            return match kind(&self.asking.automation, held) {
                Kind::Page => self.wake(Some(held)),
                _ => Err(Trouble::needs_front()),
            };
        }
        let top = opened(self.id).0.first().copied().unwrap_or(window(self.id));
        match kind_of(top) {
            Kind::Page => self.wake(None),
            Kind::Drawn => Err(Trouble::needs_front()),
            Kind::Controls => {
                let part = self.part_with_keyboard().unwrap_or(top);
                match kind_of(part) {
                    Kind::Controls => Ok(part),
                    _ => Err(Trouble::needs_front()),
                }
            }
        }
    }

    /// The field that was pressed, when it is a control of Windows' own.
    fn control(&self) -> Option<HWND> {
        let held = self.held.as_ref().filter(|held| kind(&self.asking.automation, held) == Kind::Controls)?;
        // SAFETY: it only asks the application.
        let own = unsafe { held.CurrentNativeWindowHandle() }.ok().filter(|own| !own.is_invalid())?;
        // A list that is written in holds a field.
        // SAFETY: it only looks for a window.
        let inside = unsafe { FindWindowExW(Some(own), None, windows::core::w!("Edit"), None) };
        Some(inside.ok().filter(|inside| !inside.is_invalid()).unwrap_or(own))
    }

    fn set(&mut self, text: &str) -> Done {
        let Some(held) = self.held.clone() else {
            return Err(Trouble("click in the field first".into()));
        };
        if let Some(own) = self.control()
            && is_field(own)
        {
            // Some don't tell their application of it when it is put there.
            send(own, EM_SETSEL, 0, -1)?;
            let (first, rest) = match text.split_once('\n') {
                Some((first, _)) if !has_lines(own) => (first, &text[first.len()..]),
                _ => (text, ""),
            };
            put_in(own, first)?;
            return if rest.is_empty() { Ok(()) } else { type_in(own, rest) };
        }
        if put(&self.asking.automation, &held, text)? {
            return Ok(());
        }
        if kind(&self.asking.automation, &held) != Kind::Page {
            return Err(Trouble::needs_front());
        }
        let part = self.wake(Some(&held))?;
        self.lent(part, &[VK_CONTROL], VIRTUAL_KEY(u16::from(b'A')))?;
        if text.is_empty() {
            return press_key(part, windows::Win32::UI::Input::KeyboardAndMouse::VK_BACK);
        }
        type_in(part, text)
    }

    fn write(&mut self, text: &str) -> Done {
        if let Some(own) = self.control() {
            return type_in(own, text);
        }
        let Some(held) = self.held.clone() else {
            return type_in(self.keyboard()?, text);
        };
        // The Enter at the end is a key: a field of one line would drop it.
        let words = text.trim_end_matches('\n');
        let enters = text.len() - words.len();
        let page = kind(&self.asking.automation, &held) == Kind::Page;
        // Nothing of it is written when a part can't be.
        if enters > 0 && !(page && wakes_pages() && !self.is_beside_the_user()) {
            return Err(Trouble::needs_front());
        }
        let whole = format!("{}{words}", holds(&held).unwrap_or_default());
        if !words.is_empty() && !put(&self.asking.automation, &held, &whole)? {
            if !page {
                return Err(Trouble::needs_front());
            }
            type_in(self.wake(Some(&held))?, words)?;
        }
        for _ in 0..enters {
            press_key(self.wake(Some(&held))?, VK_RETURN)?;
        }
        Ok(())
    }

    fn choose(&mut self, text: &str) -> Done {
        let Some(held) = self.held.clone() else {
            return Err(Trouble("click on the list first".into()));
        };
        match kind(&self.asking.automation, &held) {
            Kind::Controls => {
                // SAFETY: it only asks the application.
                let own = unsafe { held.CurrentNativeWindowHandle() }.unwrap_or_default();
                if own.is_invalid() || !class_of(own).to_uppercase().contains("COMBOBOX") {
                    return Err(Trouble::needs_front());
                }
                choose_in(own, text)
            }
            Kind::Drawn => {
                // Those that make their choices once they are open have none yet.
                let one = named(&self.asking.automation, &held, text).ok_or_else(Trouble::needs_front)?;
                // SAFETY: it only asks the application.
                unsafe {
                    offers::<IUIAutomationSelectionItemPattern>(&one, UIA_SelectionItemPatternId)
                        .ok_or_else(Trouble::needs_front)?
                        .Select()
                }
                .map_err(|error| failed(&error))
            }
            Kind::Page => {
                // The first letters of a choice take it, without opening.
                letters(self.wake(Some(&held))?, text)?;
                let wanted = text.to_lowercase();
                let until = Instant::now() + TAKES;
                while Instant::now() < until {
                    if holds(&held).is_some_and(|now| now.trim().to_lowercase().starts_with(&wanted)) {
                        return Ok(());
                    }
                    sleep(Duration::from_millis(10));
                }
                Err(Trouble(format!("the list didn't take “{text}”: see what it holds now")))
            }
        }
    }

    fn key(&mut self, chord: &Chord) -> Done {
        let alone = chord.held.iter().all(|held| *held == Modifier::Shift);
        if let Key::Writes(letter) = chord.key
            && alone
        {
            let letter = if chord.held.is_empty() {
                letter.to_string()
            } else {
                letter.to_uppercase().to_string()
            };
            return self.write(&letter);
        }
        if chord.key == Key::Space && chord.held.is_empty() && self.held.is_some() {
            return self.write(" ");
        }
        // Those open menus, or are the computer's own.
        if chord.key == Key::System
            || chord.held.iter().any(|held| matches!(held, Modifier::Alt | Modifier::System))
        {
            return Err(Trouble::needs_front());
        }
        let key = super::input::key_of(&chord.key).ok_or_else(Trouble::needs_front)?;
        let part = self.keyboard()?;
        if chord.held.is_empty() {
            press_key(part, key)?;
        } else {
            let held: Vec<VIRTUAL_KEY> = chord
                .held
                .iter()
                .map(|held| if *held == Modifier::Shift { VK_SHIFT } else { VK_CONTROL })
                .collect();
            self.lent(part, &held, key)?;
        }
        // The keyboard is elsewhere after these.
        if matches!(chord.key, Key::Tab | Key::Enter | Key::Escape) {
            self.held = None;
        }
        Ok(())
    }

    /// Presses `key` with `held` down for that application alone.
    fn lent(&self, part: HWND, held: &[VIRTUAL_KEY], key: VIRTUAL_KEY) -> Done {
        // It would be held for the user's window too.
        if self.is_beside_the_user() {
            return Err(Trouble::needs_front());
        }
        self.joined(|| {
            let mut before = [0; 256];
            // SAFETY: the keys are read and written during the calls only,
            // and put back as they were.
            let _ = unsafe { GetKeyboardState(&mut before) };
            let mut keys = before;
            for held in held {
                keys[held.0 as usize] = 0x80;
            }
            // SAFETY: as above.
            let _ = unsafe { SetKeyboardState(&keys) };
            let pressed = press_key(part, key);
            settle(part);
            sleep(Duration::from_millis(30));
            // SAFETY: as above.
            let _ = unsafe { SetKeyboardState(&before) };
            pressed
        })
    }

    /// Does `act` while this thread shares the keyboard of the window's own:
    /// not the user's, which is that of another.
    fn joined(&self, act: impl FnOnce() -> Done) -> Done {
        // SAFETY: what is joined is parted.
        unsafe {
            let me = GetCurrentThreadId();
            let mut any = MSG::default();
            // The thread has its queue from its first look at it.
            let _ = PeekMessageW(&mut any, None, 0, 0, PM_NOREMOVE);
            if !AttachThreadInput(me, self.thread, true).as_bool() {
                return Err(Trouble::needs_front());
            }
            let done = act();
            let _ = AttachThreadInput(me, self.thread, false);
            done
        }
    }

    fn scroll(&mut self, windows: &[isize], at: Point, right: i32, down: i32) -> Done {
        let found = self.at(windows, at).map(|(element, _)| element);
        let top = windows.iter().find(|id| area_of(window(**id)).has(at)).copied().unwrap_or(self.id);
        // SAFETY: every object is used on this thread, and counted.
        unsafe {
            let automation = &self.asking.automation;
            let walker = automation.ControlViewWalker().map_err(|error| failed(&error))?;
            let mut part = found.or_else(|| automation.ElementFromHandle(window(top)).ok());
            for _ in 0..24 {
                let Some(element) = part else { break };
                if let Some(rolls) = offers::<IUIAutomationScrollPattern>(&element, UIA_ScrollPatternId)
                    && let Some(rolled) = roll(&element, &rolls, right, down)
                {
                    return rolled;
                }
                part = walker.GetParentElement(&element).ok();
            }
        }
        let (part, _) = deepest(window(top), at);
        if kind_of(part) == Kind::Drawn {
            return Err(Trouble::needs_front());
        }
        // The place of these is that of the screen.
        let to = place(POINT { x: at.x, y: at.y });
        for (notches, message, way) in [(down, WM_MOUSEWHEEL, -1), (right, WM_MOUSEHWHEEL, 1)] {
            for _ in 0..notches.abs().min(60) {
                let turn = (way * notches.signum() * 120) as i16 as u16 as usize;
                post(part, message, turn << 16, to)?;
            }
        }
        Ok(())
    }
}

/// Whether a page may be given the keyboard of its own application.
fn wakes_pages() -> bool {
    WAKES_PAGES.load(Ordering::SeqCst)
}

fn is_field(own: HWND) -> bool {
    let class = class_of(own).to_uppercase();
    class.contains("EDIT") || class.contains("RICHTEXT")
}

fn has_lines(own: HWND) -> bool {
    // SAFETY: it only gives a number.
    let style = unsafe { GetWindowLongPtrW(own, GWL_STYLE) };
    style & ES_MULTILINE != 0
}

/// Puts `text` where the caret of a field is, and in place of what is chosen
/// there.
fn put_in(own: HWND, text: &str) -> Done {
    let text = wide(&text.replace('\n', "\r\n"));
    send(own, EM_REPLACESEL, 1, text.as_ptr() as isize).map(|_| ())
}

fn letters(part: HWND, text: &str) -> Done {
    for unit in text.encode_utf16() {
        post(part, WM_CHAR, unit as usize, 1)?;
    }
    settle(part);
    Ok(())
}

fn press_key(part: HWND, key: VIRTUAL_KEY) -> Done {
    // SAFETY: it only gives a number.
    let scan = unsafe { MapVirtualKeyW(u32::from(key.0), MAPVK_VK_TO_VSC) } as isize;
    post(part, WM_KEYDOWN, key.0 as usize, 1 | scan << 16)?;
    sleep(Duration::from_millis(12));
    post(part, WM_KEYUP, key.0 as usize, 1 | scan << 16 | 0xc000_0000)
}

/// Writes `text` where the caret is, its ends of lines as the key does.
fn type_in(part: HWND, text: &str) -> Done {
    let field = is_field(part);
    if field && has_lines(part) {
        return put_in(part, text);
    }
    for (at, line) in text.split('\n').enumerate() {
        if at > 0 {
            press_key(part, VK_RETURN)?;
            settle(part);
        }
        match line {
            "" => {}
            line if field => put_in(part, line)?,
            line => letters(part, line)?,
        }
    }
    Ok(())
}

/// What a field holds.
fn holds(field: &IUIAutomationElement) -> Option<String> {
    let value = offers::<IUIAutomationValuePattern>(field, UIA_ValuePatternId)?;
    // SAFETY: it only asks the application.
    unsafe { value.CurrentValue() }.ok().map(|text| text.to_string())
}

/// Whether something of a page is in `found`: the browser's own buttons are
/// there before it.
fn has_page(found: &[Element]) -> bool {
    let page = found.iter().find(|one| one.role == "document").map(|page| page.area);
    page.is_some_and(|page| {
        found.iter().any(|one| one.role != "document" && page.has(one.area.middle()))
    })
}

/// Whether `field`, of a page in Chrome, holds more than letters. It would show
/// what is put in it, and the page wouldn't know: a message would go empty.
fn is_rich(automation: &IUIAutomation, field: &IUIAutomationElement) -> bool {
    // SAFETY: every object is used on this thread, and counted.
    unsafe {
        field.CurrentFrameworkId().is_ok_and(|made_with| made_with == "Chrome")
            && automation
                .RawViewWalker()
                .is_ok_and(|walker| walker.GetFirstChildElement(field).is_ok())
    }
}

/// Puts `text` in a field, in place of what it holds: whether it took it.
fn put(automation: &IUIAutomation, field: &IUIAutomationElement, text: &str) -> Done<bool> {
    if is_rich(automation, field) {
        return Ok(false);
    }
    let Some(value) = offers::<IUIAutomationValuePattern>(field, UIA_ValuePatternId) else {
        return Ok(false);
    };
    // SAFETY: each only asks the application.
    unsafe {
        if value.CurrentIsReadOnly().is_ok_and(|only| only.as_bool()) {
            return Ok(false);
        }
        // What is hidden can't be compared.
        let hidden = field.CurrentIsPassword().is_ok_and(|hidden| hidden.as_bool());
        let before = holds(field).unwrap_or_default();
        if let Err(error) = value.SetValue(&BSTR::from(text)) {
            let why = failed(&error);
            return if why.is_of_the_front() { Ok(false) } else { Err(why) };
        }
        let plain = |text: &str| text.replace(['\r', '\n'], "");
        let until = Instant::now() + TAKES;
        loop {
            let now = holds(field).unwrap_or_default();
            // Some write it their own way: a date, a number.
            if hidden || before == text || plain(&now) == plain(text) || now != before {
                break;
            }
            if Instant::now() > until {
                return Ok(false);
            }
            sleep(Duration::from_millis(10));
        }
    }
    // An empty one looked like any other before.
    Ok(!is_rich(automation, field))
}

/// The choice of this name in a list.
fn named(
    automation: &IUIAutomation,
    list: &IUIAutomationElement,
    text: &str,
) -> Option<IUIAutomationElement> {
    // SAFETY: every object is used on this thread, and counted.
    unsafe {
        let items = automation
            .CreatePropertyCondition(
                UIA_ControlTypePropertyId,
                &VARIANT::from(UIA_ListItemControlTypeId.0),
            )
            .ok()?;
        let all = list.FindAll(TreeScope_Descendants, &items).ok()?;
        let wanted = text.to_lowercase();
        let mut near = None;
        for at in 0..all.Length().ok()? {
            let one = all.GetElement(at).ok()?;
            let name = one.CurrentName().unwrap_or_default().to_string().trim().to_lowercase();
            if name == wanted {
                return Some(one);
            }
            if near.is_none() && name.starts_with(&wanted) {
                near = Some(one);
            }
        }
        near
    }
}

/// Takes a choice in a list of Windows' own, and tells its window, as it does
/// when the user takes one.
fn choose_in(own: HWND, text: &str) -> Done {
    let wanted = wide(text);
    let find = |how: u32| send(own, how, usize::MAX, wanted.as_ptr() as isize);
    let mut at = find(CB_FINDSTRINGEXACT)?;
    if at < 0 {
        at = find(CB_FINDSTRING)?;
    }
    if at < 0 {
        let mut all = Vec::new();
        for at in 0..send(own, CB_GETCOUNT, 0, 0)?.clamp(0, 30) as usize {
            let length = send(own, CB_GETLBTEXTLEN, at, 0)?.clamp(0, 400) as usize;
            let mut name = vec![0_u16; length + 1];
            send(own, CB_GETLBTEXT, at, name.as_mut_ptr() as isize)?;
            all.push(String::from_utf16_lossy(&name[..length]));
        }
        return Err(Trouble(format!("the list has no “{text}”, but {}", all.join(", "))));
    }
    send(own, CB_SETCURSEL, at as usize, 0)?;
    // SAFETY: each only looks at a window.
    let (parent, number) = unsafe {
        (GetParent(own).map_err(|error| failed(&error))?, GetDlgCtrlID(own) as u16 as usize)
    };
    for said in [CBN_SELENDOK, CBN_SELCHANGE] {
        send(parent, WM_COMMAND, said << 16 | number, own.0 as isize)?;
    }
    Ok(())
}

/// Scrolls what `element` shows by as much as notches of a wheel do. `None`
/// when it doesn't scroll that way.
fn roll(
    element: &IUIAutomationElement,
    rolls: &IUIAutomationScrollPattern,
    right: i32,
    down: i32,
) -> Option<Done> {
    /// How far a notch goes, in pixels.
    const NOTCH: f64 = 100.;
    // SAFETY: each only asks the application.
    unsafe {
        let area = capture::area(element.CurrentBoundingRectangle().ok()?);
        // Where it is, in hundredths of all it can go, once moved.
        let next = |by: i32, may: bool, now: f64, share: f64, size: i32| {
            if by == 0 || !may {
                return UIA_ScrollPatternNoScroll;
            }
            let whole = f64::from(size.max(1)) * 100. / share.clamp(0.1, 100.);
            let left = (whole - f64::from(size)).max(1.);
            (now + f64::from(by) * NOTCH * 100. / left).clamp(0., 100.)
        };
        let across = rolls.CurrentHorizontallyScrollable().is_ok_and(|may| may.as_bool());
        let along = rolls.CurrentVerticallyScrollable().is_ok_and(|may| may.as_bool());
        if !(right != 0 && across || down != 0 && along) {
            return None;
        }
        let to = (
            next(
                right,
                across,
                rolls.CurrentHorizontalScrollPercent().ok()?,
                rolls.CurrentHorizontalViewSize().ok()?,
                area.width,
            ),
            next(
                down,
                along,
                rolls.CurrentVerticalScrollPercent().ok()?,
                rolls.CurrentVerticalViewSize().ok()?,
                area.height,
            ),
        );
        Some(rolls.SetScrollPercent(to.0, to.1).map_err(|error| failed(&error)))
    }
}
