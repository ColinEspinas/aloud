//! Each way to act in a window without being in it, tried one by one: through
//! what Windows offers to those who can't see (UI Automation), and through
//! messages posted to the window.

use std::{
    cell::Cell,
    path::PathBuf,
    sync::Mutex,
    thread::sleep,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, POINT, RECT, WPARAM},
        Graphics::Gdi::ScreenToClient,
        System::{
            Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx},
            Threading::{AttachThreadInput, GetCurrentThreadId},
            Variant::VARIANT,
        },
        UI::{
            Accessibility::*,
            Controls::{EM_REPLACESEL, EM_SETSEL},
            Input::KeyboardAndMouse::{
                GetKeyboardState, MAPVK_VK_TO_VSC, MapVirtualKeyW, SetActiveWindow, SetFocus,
                SetKeyboardState, VIRTUAL_KEY, VK_CONTROL, VK_F5, VK_RETURN,
            },
            WindowsAndMessaging::*,
        },
    },
    core::{BOOL, BSTR, HSTRING, Interface, w},
};

/// What this program itself did that would disturb the user.
pub static OURS: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub fn ours(what: &str) {
    if let Ok(mut said) = OURS.lock() {
        said.push(format!("this program {}", what.trim_start_matches('!')));
    }
}

/// When the first thing was asked of the window, in the try under way.
pub static BEGAN: Mutex<Option<Instant>> = Mutex::new(None);

fn begins() {
    if let Ok(mut began) = BEGAN.lock() {
        began.get_or_insert_with(Instant::now);
    }
}

/// A window that is acted in, and what it writes down.
pub struct App {
    pub name: String,
    pub top: HWND,
    pub process: u32,
    pub thread: u32,
    pub book: PathBuf,
    pub web: bool,
    pub read: Cell<usize>,
}

pub fn title_of(window: HWND) -> String {
    let mut title = [0; 512];
    // SAFETY: the title is written within the buffer given.
    let length = unsafe { GetWindowTextW(window, &mut title) };
    String::from_utf16_lossy(&title[..length.max(0) as usize])
}

/// The windows of this desktop that can be seen, the front one first.
pub fn windows() -> Vec<HWND> {
    unsafe extern "system" fn each(window: HWND, found: LPARAM) -> BOOL {
        // SAFETY: `found` is the list given below, for the time of the call.
        unsafe {
            if IsWindowVisible(window).as_bool() {
                (*(found.0 as *mut Vec<HWND>)).push(window);
            }
        }
        true.into()
    }
    let mut found: Vec<HWND> = Vec::new();
    // SAFETY: the list outlives the call, which alone uses it.
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&raw mut found as isize)) };
    found
}

pub fn process_of(window: HWND) -> u32 {
    let mut process = 0;
    // SAFETY: the number is written to during the call only.
    unsafe { GetWindowThreadProcessId(window, Some(&mut process)) };
    process
}

impl App {
    /// What was written down since this was last asked.
    pub fn news(&self) -> Vec<String> {
        let all = std::fs::read_to_string(&self.book).unwrap_or_default();
        let new = all.get(self.read.get()..).unwrap_or_default();
        // A line still being written waits for the next time.
        let whole = new.rfind('\n').map_or(0, |at| at + 1);
        self.read.set(self.read.get() + whole);
        new[..whole].lines().map(str::to_string).collect()
    }

    /// Its windows, the last opened first.
    fn all(&self) -> Vec<HWND> {
        windows().into_iter().filter(|window| process_of(*window) == self.process).collect()
    }

    /// Whether it has the keyboard, among its own windows.
    pub fn awake(&self) -> bool {
        let mut info = GUITHREADINFO {
            cbSize: size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: what is told is written to during the call only.
        let told = unsafe { GetGUIThreadInfo(self.thread, &mut info) };
        told.is_ok() && (!info.hwndActive.is_invalid() || !info.hwndFocus.is_invalid())
    }

    /// Takes the keyboard from it, as when the user goes to another window.
    pub fn send_to_sleep(&self) {
        // SAFETY: the window made is this thread's, and what is joined is
        // parted.
        unsafe {
            let me = GetCurrentThreadId();
            let elsewhere = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                w!("STATIC"),
                w!("elsewhere"),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                None,
                None,
            )
            .expect("a window");
            if AttachThreadInput(me, self.thread, true).as_bool() {
                let _ = SetActiveWindow(elsewhere);
                let _ = SetFocus(Some(elsewhere));
                let _ = AttachThreadInput(me, self.thread, false);
            }
            let _ = DestroyWindow(elsewhere);
            settle(self.top);
        }
    }
}

/// Waits until `window` has taken in what it was sent.
pub fn settle(window: HWND) {
    // SAFETY: nothing is sent but a message that does nothing.
    unsafe {
        SendMessageTimeoutW(window, WM_NULL, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 1000, None);
    }
}

/// How it is known that something worked.
pub enum Sign {
    /// The window writes this down. When it doesn't, whether the part holds
    /// this text, or is chosen: it is then shown, and the application doesn't
    /// know.
    Says(String, Option<(IUIAutomationElement, String)>),
    /// It was looked at already.
    Seen(bool, String),
}

pub type Tried = Result<Sign, String>;

fn told<T>(done: windows::core::Result<T>) -> Result<T, String> {
    done.map_err(|error| {
        let code = error.code().0 as u32;
        match code {
            0x8004_0200 => "it is disabled".into(),
            0x8004_0201 => "it isn't there any more".into(),
            0x8004_0204 => "it can't do that".into(),
            0x8013_1505 => "no answer in time".into(),
            _ => format!("{code:08x} {}", error.message()),
        }
    })
}

pub struct Ui {
    pub automation: IUIAutomation,
}

impl Ui {
    /// `quiet`: without giving the keyboard to what is acted on first, as it
    /// does when it isn't told.
    pub fn new(quiet: bool) -> Self {
        // SAFETY: every object is counted, and used by threads that all share
        // them.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let automation: IUIAutomation =
                CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER).expect("automation");
            let more: IUIAutomation2 = automation.cast().expect("the newer one");
            more.SetAutoSetFocus(!quiet).expect("quiet");
            let _ = more.SetConnectionTimeout(1000);
            let _ = more.SetTransactionTimeout(3000);
            Self { automation }
        }
    }

    fn look(&self, app: &App, name: &str, kinds: &[UIA_CONTROLTYPE_ID]) -> Option<IUIAutomationElement> {
        // SAFETY: every object is counted.
        unsafe {
            let named = self
                .automation
                .CreatePropertyCondition(UIA_NamePropertyId, &VARIANT::from(BSTR::from(name)))
                .ok()?;
            for window in app.all() {
                let Ok(root) = self.automation.ElementFromHandle(window) else { continue };
                let Ok(all) = root.FindAll(TreeScope_Descendants, &named) else { continue };
                for at in 0..all.Length().unwrap_or(0) {
                    let Ok(one) = all.GetElement(at) else { continue };
                    if one.CurrentControlType().is_ok_and(|kind| kinds.contains(&kind)) {
                        return Some(one);
                    }
                }
            }
            None
        }
    }

    pub fn find(
        &self,
        app: &App,
        name: &str,
        kinds: &[UIA_CONTROLTYPE_ID],
    ) -> Result<IUIAutomationElement, String> {
        let until = Instant::now() + Duration::from_millis(1200);
        loop {
            if let Some(found) = self.look(app, name, kinds) {
                return Ok(found);
            }
            if Instant::now() > until {
                return Err(format!("“{name}” isn't found"));
            }
            sleep(Duration::from_millis(20));
        }
    }
}

const BUTTON: &[UIA_CONTROLTYPE_ID] = &[UIA_ButtonControlTypeId];
const CHECK: &[UIA_CONTROLTYPE_ID] = &[UIA_CheckBoxControlTypeId];
const RADIO: &[UIA_CONTROLTYPE_ID] = &[UIA_RadioButtonControlTypeId];
const COMBO: &[UIA_CONTROLTYPE_ID] = &[UIA_ComboBoxControlTypeId];
const FIELD: &[UIA_CONTROLTYPE_ID] =
    &[UIA_EditControlTypeId, UIA_DocumentControlTypeId, UIA_GroupControlTypeId];
const ITEM: &[UIA_CONTROLTYPE_ID] =
    &[UIA_ListItemControlTypeId, UIA_TextControlTypeId, UIA_CustomControlTypeId];
const LIST: &[UIA_CONTROLTYPE_ID] = &[UIA_ListControlTypeId];
const MENU: &[UIA_CONTROLTYPE_ID] =
    &[UIA_MenuItemControlTypeId, UIA_ButtonControlTypeId, UIA_SplitButtonControlTypeId];

fn pattern<T: Interface>(element: &IUIAutomationElement, id: UIA_PATTERN_ID) -> Result<T, String> {
    // SAFETY: the pattern is of the kind asked, or refused.
    unsafe { element.GetCurrentPatternAs::<T>(id) }.map_err(|_| "it doesn't offer it".into())
}

fn invoke(element: &IUIAutomationElement) -> Result<(), String> {
    let offers: IUIAutomationInvokePattern = pattern(element, UIA_InvokePatternId)?;
    begins();
    // SAFETY: it only asks the application.
    told(unsafe { offers.Invoke() })
}

fn usual(element: &IUIAutomationElement) -> Result<(), String> {
    let offers: IUIAutomationLegacyIAccessiblePattern =
        pattern(element, UIA_LegacyIAccessiblePatternId)?;
    begins();
    // SAFETY: it only asks the application.
    told(unsafe { offers.DoDefaultAction() })
}

fn select(element: &IUIAutomationElement) -> Result<(), String> {
    let offers: IUIAutomationSelectionItemPattern = pattern(element, UIA_SelectionItemPatternId)?;
    begins();
    // SAFETY: it only asks the application.
    told(unsafe { offers.Select() })
}

fn set(element: &IUIAutomationElement, text: &str) -> Result<(), String> {
    let offers: IUIAutomationValuePattern = pattern(element, UIA_ValuePatternId)?;
    begins();
    // SAFETY: it only asks the application.
    told(unsafe { offers.SetValue(&BSTR::from(text)) })
}

fn expand(element: &IUIAutomationElement, open: bool) -> Result<(), String> {
    let offers: IUIAutomationExpandCollapsePattern = pattern(element, UIA_ExpandCollapsePatternId)?;
    begins();
    // SAFETY: it only asks the application.
    told(unsafe { if open { offers.Expand() } else { offers.Collapse() } })
}

/// The part of `window` that is at `at`, whatever is over the window.
fn deepest(window: HWND, at: POINT) -> (HWND, POINT) {
    let mut part = window;
    loop {
        let mut inside = at;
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

fn middle(element: &IUIAutomationElement) -> Result<POINT, String> {
    // SAFETY: it only asks the application.
    let rect: RECT = told(unsafe { element.CurrentBoundingRectangle() })?;
    if rect.right <= rect.left || rect.bottom <= rect.top || rect.left < -20_000 {
        return Err("it has no place now".into());
    }
    Ok(POINT {
        x: (rect.left + rect.right) / 2,
        y: (rect.top + rect.bottom) / 2,
    })
}

/// The window of `app` that has `at` in it, the last opened first.
fn window_at(app: &App, at: POINT) -> HWND {
    app.all()
        .into_iter()
        .find(|window| {
            let mut rect = RECT::default();
            // SAFETY: the rectangle is written to during the call only.
            unsafe { GetWindowRect(*window, &mut rect) }.is_ok()
                && (rect.left..rect.right).contains(&at.x)
                && (rect.top..rect.bottom).contains(&at.y)
        })
        .unwrap_or(app.top)
}

fn post(window: HWND, message: u32, wide: usize, long: isize) -> Result<(), String> {
    begins();
    // SAFETY: what is posted holds no address.
    told(unsafe { PostMessageW(Some(window), message, WPARAM(wide), LPARAM(long)) })
}

fn place(at: POINT) -> isize {
    ((at.y as u16 as usize) << 16 | at.x as u16 as usize) as isize
}

fn click(app: &App, at: POINT, right: bool) -> Result<(), String> {
    let (part, inside) = deepest(window_at(app, at), at);
    let (down, up, held) = if right {
        (WM_RBUTTONDOWN, WM_RBUTTONUP, 2)
    } else {
        (WM_LBUTTONDOWN, WM_LBUTTONUP, 1)
    };
    post(part, WM_MOUSEMOVE, 0, place(inside))?;
    post(part, down, held, place(inside))?;
    sleep(Duration::from_millis(15));
    post(part, up, 0, place(inside))
}

fn click_on(app: &App, element: &IUIAutomationElement) -> Result<(), String> {
    click(app, middle(element)?, false)
}

fn wheel(app: &App, at: POINT) -> Result<(), String> {
    let (part, _) = deepest(window_at(app, at), at);
    // Down, by three notches; the place is of the screen.
    for _ in 0..3 {
        post(part, WM_MOUSEWHEEL, ((-120_i16) as u16 as usize) << 16, place(at))?;
    }
    Ok(())
}

/// The window a key is posted to: the control when it is a window of its
/// own, or the part of the window that draws it.
fn writes_to(app: &App, element: &IUIAutomationElement) -> HWND {
    // SAFETY: it only asks the application.
    let own = unsafe { element.CurrentNativeWindowHandle() }.unwrap_or_default();
    if !own.is_invalid() && own != app.top {
        return own;
    }
    // What has the keyboard, when something has.
    let mut info = GUITHREADINFO {
        cbSize: size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: what is told is written to during the call only.
    let _ = unsafe { GetGUIThreadInfo(app.thread, &mut info) };
    if info.hwndFocus.is_invalid() { app.top } else { info.hwndFocus }
}

fn key(window: HWND, key: VIRTUAL_KEY) -> Result<(), String> {
    // SAFETY: it only gives a number.
    let scan = unsafe { MapVirtualKeyW(u32::from(key.0), MAPVK_VK_TO_VSC) } as isize;
    post(window, WM_KEYDOWN, key.0 as usize, 1 | scan << 16)?;
    sleep(Duration::from_millis(15));
    post(window, WM_KEYUP, key.0 as usize, 1 | scan << 16 | 0xc000_0000)
}

fn letters(window: HWND, text: &str) -> Result<(), String> {
    for unit in text.encode_utf16() {
        post(window, WM_CHAR, unit as usize, 1)?;
    }
    Ok(())
}

/// Holds Control for `app` alone, while `does` is done.
fn with_control(app: &App, does: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    begins();
    // SAFETY: what is joined is parted, and the keys are put back as they
    // were.
    unsafe {
        let me = GetCurrentThreadId();
        let mut any = MSG::default();
        let _ = PeekMessageW(&mut any, None, 0, 0, PM_NOREMOVE);
        if !AttachThreadInput(me, app.thread, true).as_bool() {
            return Err("its keyboard can't be shared".into());
        }
        let mut keys = [0; 256];
        let _ = GetKeyboardState(&mut keys);
        let before = keys;
        keys[VK_CONTROL.0 as usize] = 0x80;
        let _ = SetKeyboardState(&keys);
        let done = does();
        settle(app.top);
        sleep(Duration::from_millis(30));
        let _ = SetKeyboardState(&before);
        let _ = AttachThreadInput(me, app.thread, false);
        done
    }
}

fn shares(element: &IUIAutomationElement) -> f64 {
    pattern::<IUIAutomationScrollPattern>(element, UIA_ScrollPatternId)
        // SAFETY: it only asks the application.
        .and_then(|offers| told(unsafe { offers.CurrentVerticalScrollPercent() }))
        .unwrap_or(-1.)
}

/// Whether the list went down, once it had the time to.
fn went_down(list: &IUIAutomationElement, before: f64) -> Tried {
    let until = Instant::now() + Duration::from_millis(900);
    loop {
        let now = shares(list);
        if now > before + 0.01 || Instant::now() > until {
            return Ok(Sign::Seen(now > before + 0.01, format!("{before:.0} % to {now:.0} %")));
        }
        sleep(Duration::from_millis(10));
    }
}

fn back_up(ui: &Ui, app: &App) -> Result<(IUIAutomationElement, f64), String> {
    let list = ui.find(app, "Lines", LIST)?;
    if let Ok(offers) = pattern::<IUIAutomationScrollPattern>(&list, UIA_ScrollPatternId) {
        // SAFETY: it only asks the application.
        let _ = unsafe { offers.SetScrollPercent(UIA_ScrollPatternNoScroll, 0.) };
        sleep(Duration::from_millis(150));
    }
    let now = shares(&list);
    Ok((list, now))
}


/// Gives `element` the keyboard within its own application, by the older of
/// the two ways: the newer one sends keys to get to the front first.
fn takes_keyboard(element: &IUIAutomationElement) -> Result<(), String> {
    let offers: IUIAutomationLegacyIAccessiblePattern =
        pattern(element, UIA_LegacyIAccessiblePatternId)?;
    begins();
    // SAFETY: it only asks the application.
    told(unsafe { offers.Select(1) })
}

/// Gives the window the keyboard among its own, as Windows does when the
/// user comes to it, and nothing to the user's.
fn wakes(app: &App) -> Result<(), String> {
    begins();
    // SAFETY: what is joined is parted.
    unsafe {
        let me = GetCurrentThreadId();
        let mut any = MSG::default();
        let _ = PeekMessageW(&mut any, None, 0, 0, PM_NOREMOVE);
        if !AttachThreadInput(me, app.thread, true).as_bool() {
            return Err("its keyboard can't be shared".into());
        }
        let done = SetFocus(Some(app.top));
        let _ = AttachThreadInput(me, app.thread, false);
        settle(app.top);
        told(done.map(|_| ()))
    }
}
pub struct Way {
    pub what: &'static str,
    pub way: &'static str,
    pub does: fn(&Ui, &App, usize) -> Tried,
}

fn says(what: impl Into<String>) -> Tried {
    Ok(Sign::Says(what.into(), None))
}

fn says_or_holds(what: impl Into<String>, part: IUIAutomationElement, text: &str) -> Tried {
    Ok(Sign::Says(what.into(), Some((part, text.into()))))
}

/// Whether `part` holds `text`, or is chosen.
pub fn holds(part: &IUIAutomationElement, text: &str) -> bool {
    let value = pattern::<IUIAutomationValuePattern>(part, UIA_ValuePatternId)
        // SAFETY: it only asks the application.
        .and_then(|offers| told(unsafe { offers.CurrentValue() }))
        .is_ok_and(|value| value.to_string().replace("\r\n", "\n") == text.replace("\r\n", "\n"));
    value || pattern::<IUIAutomationSelectionItemPattern>(part, UIA_SelectionItemPatternId)
        // SAFETY: the same.
        .and_then(|offers| told(unsafe { offers.CurrentIsSelected() }))
        .is_ok_and(|chosen| chosen.as_bool())
}

const SIZES: [&str; 3] = ["Small", "Medium", "Large"];

/// The colour that isn't chosen: choosing it again would say nothing.
fn other_colour(ui: &Ui, app: &App) -> Result<&'static str, String> {
    let red = pattern::<IUIAutomationSelectionItemPattern>(
        &ui.find(app, "Red", RADIO)?,
        UIA_SelectionItemPatternId,
    )
    // SAFETY: it only asks the application.
    .and_then(|offers| told(unsafe { offers.CurrentIsSelected() }));
    Ok(if red.is_ok_and(|red| red.as_bool()) { "Blue" } else { "Red" })
}

/// The size after the one that is chosen.
fn other_size(list: &IUIAutomationElement, turn: usize) -> &'static str {
    // SAFETY: each only asks the application.
    let now = pattern::<IUIAutomationValuePattern>(list, UIA_ValuePatternId)
        .and_then(|offers| told(unsafe { offers.CurrentValue() }))
        .or_else(|_| {
            pattern::<IUIAutomationSelectionPattern>(list, UIA_SelectionPatternId).and_then(|offers| {
                told(unsafe {
                    offers
                        .GetCurrentSelection()
                        .and_then(|all| all.GetElement(0))
                        .and_then(|one| one.CurrentName())
                })
            })
        })
        .map(|now| now.to_string())
        .unwrap_or_default();
    let at = SIZES.iter().position(|one| *one == now).unwrap_or(turn);
    SIZES[(at + 1) % 3]
}

/// The way to go on with what a menu or a list opened.
fn picks(ui: &Ui, app: &App, name: &str, kinds: &[UIA_CONTROLTYPE_ID]) -> Result<(), String> {
    let item = ui.find(app, name, kinds)?;
    select(&item).or_else(|_| invoke(&item)).or_else(|_| usual(&item))
}

pub const WAYS: &[Way] = &[
    Way { what: "press", way: "Invoke", does: |ui, app, _| {
        invoke(&ui.find(app, "Save", BUTTON)?)?;
        says("save")
    } },
    Way { what: "press", way: "default action", does: |ui, app, _| {
        usual(&ui.find(app, "Save", BUTTON)?)?;
        says("save")
    } },
    Way { what: "press", way: "click posted", does: |ui, app, _| {
        click_on(app, &ui.find(app, "Save", BUTTON)?)?;
        says("save")
    } },
    Way { what: "press", way: "BM_CLICK posted", does: |_, app, _| {
        pushes(app, "Save")?;
        says("save")
    } },
    Way { what: "tick", way: "BM_CLICK posted", does: |_, app, _| {
        pushes(app, "Round corners")?;
        says("corners")
    } },
    Way { what: "choose", way: "BM_CLICK posted", does: |ui, app, _| {
        let which = other_colour(ui, app)?;
        pushes(app, which)?;
        says(format!("colour {}", which.to_lowercase()))
    } },
    Way { what: "press a disabled one", way: "Invoke", does: |ui, app, _| {
        let done = invoke(&ui.find(app, "Off", BUTTON)?);
        Ok(Sign::Seen(done.is_err(), format!("{done:?}")))
    } },
    Way { what: "tick", way: "Toggle", does: |ui, app, _| {
        let offers: IUIAutomationTogglePattern =
            pattern(&ui.find(app, "Round corners", CHECK)?, UIA_TogglePatternId)?;
        begins();
        // SAFETY: it only asks the application.
        told(unsafe { offers.Toggle() })?;
        says("corners")
    } },
    Way { what: "tick", way: "click posted", does: |ui, app, _| {
        click_on(app, &ui.find(app, "Round corners", CHECK)?)?;
        says("corners")
    } },
    Way { what: "choose", way: "Select", does: |ui, app, _| {
        let which = other_colour(ui, app)?;
        select(&ui.find(app, which, RADIO)?)?;
        says(format!("colour {}", which.to_lowercase()))
    } },
    Way { what: "choose", way: "click posted", does: |ui, app, _| {
        let which = other_colour(ui, app)?;
        click_on(app, &ui.find(app, which, RADIO)?)?;
        says(format!("colour {}", which.to_lowercase()))
    } },
    Way { what: "pick in a list box", way: "Expand, Select", does: |ui, app, turn| {
        let list = ui.find(app, "Size", COMBO)?;
        let which = other_size(&list, turn);
        expand(&list, true)?;
        let picked = picks(ui, app, which, ITEM);
        let _ = expand(&list, false);
        picked?;
        says_or_holds(format!("size={which}"), list, which)
    } },
    Way { what: "pick in a list box", way: "Select, unopened", does: |ui, app, turn| {
        let which = other_size(&ui.find(app, "Size", COMBO)?, turn);
        picks(ui, app, which, ITEM)?;
        says(format!("size={which}"))
    } },
    Way { what: "pick in a list box", way: "Value", does: |ui, app, turn| {
        let list = ui.find(app, "Size", COMBO)?;
        let which = other_size(&list, turn);
        set(&list, which)?;
        says_or_holds(format!("size={which}"), list, which)
    } },
    Way { what: "pick in a list box", way: "letter posted", does: |ui, app, turn| {
        let list = ui.find(app, "Size", COMBO)?;
        let which = other_size(&list, turn);
        letters(writes_to(app, &list), &which[..1].to_lowercase())?;
        says_or_holds(format!("size={which}"), list, which)
    } },
    Way { what: "pick in a list box", way: "take focus, letter posted", does: |ui, app, turn| {
        let list = ui.find(app, "Size", COMBO)?;
        let which = other_size(&list, turn);
        takes_keyboard(&list)?;
        sleep(Duration::from_millis(60));
        letters(writes_to(app, &list), &which[..1].to_lowercase())?;
        says_or_holds(format!("size={which}"), list, which)
    } },
    Way { what: "pick in a list box", way: "SetFocus, letter posted", does: |ui, app, turn| {
        let list = ui.find(app, "Size", COMBO)?;
        let which = other_size(&list, turn);
        begins();
        // SAFETY: it only asks the application.
        told(unsafe { list.SetFocus() })?;
        sleep(Duration::from_millis(120));
        letters(writes_to(app, &list), &which[..1].to_lowercase())?;
        says_or_holds(format!("size={which}"), list, which)
    } },
    Way { what: "write", way: "Value", does: |ui, app, turn| {
        let text = format!("Élodie 👋 {turn}");
        set(&ui.find(app, "Name", FIELD)?, &text)?;
        says(format!("name={text}"))
    } },
    Way { what: "write several lines", way: "Value", does: |ui, app, turn| {
        let field = ui.find(app, "Notes", FIELD)?;
        let text = format!("One\r\nTwo {turn}");
        set(&field, &text)?;
        says_or_holds(format!("notes=One⏎Two {turn}"), field, &text)
    } },
    Way { what: "write several lines", way: "letters posted", does: |ui, app, turn| {
        let field = ui.find(app, "Notes", FIELD)?;
        letters(writes_to(app, &field), &format!("a\rb{turn}"))?;
        says("notes=")
    } },
    Way { what: "write several lines", way: "EM_REPLACESEL", does: |ui, app, turn| {
        let field = ui.find(app, "Notes", FIELD)?;
        let part = writes_to(app, &field);
        if part == app.top {
            return Err("it isn't a window of its own".into());
        }
        let text = HSTRING::from(format!("Three\r\nFour {turn}"));
        // Everything it holds, then this in its place.
        begins();
        // SAFETY: Windows carries the text of this message over itself.
        unsafe {
            SendMessageW(part, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
            SendMessageW(part, EM_REPLACESEL, Some(WPARAM(1)), Some(LPARAM(text.as_ptr() as isize)))
        };
        says(format!("notes=Three⏎Four {turn}"))
    } },
    Way { what: "write", way: "letters posted", does: |ui, app, turn| {
        let field = ui.find(app, "Name", FIELD)?;
        let _ = set(&field, "");
        sleep(Duration::from_millis(60));
        letters(writes_to(app, &field), &format!("Zoé{turn}"))?;
        says(format!("name=Zoé{turn}"))
    } },
    Way { what: "write", way: "SetFocus, letters posted", does: |ui, app, turn| {
        let field = ui.find(app, "Name", FIELD)?;
        let _ = set(&field, "");
        begins();
        // SAFETY: it only asks the application.
        told(unsafe { field.SetFocus() })?;
        sleep(Duration::from_millis(120));
        letters(writes_to(app, &field), &format!("Noé{turn}"))?;
        says(format!("name=Noé{turn}"))
    } },
    Way { what: "write", way: "click and letters posted", does: |ui, app, turn| {
        let field = ui.find(app, "Name", FIELD)?;
        let _ = set(&field, "");
        click_on(app, &field)?;
        sleep(Duration::from_millis(120));
        letters(writes_to(app, &field), &format!("Léa{turn}"))?;
        says(format!("name=Léa{turn}"))
    } },
    Way { what: "write at the caret", way: "EM_REPLACESEL", does: |ui, app, turn| {
        let field = ui.find(app, "Name", FIELD)?;
        let part = writes_to(app, &field);
        if part == app.top {
            return Err("it isn't a window of its own".into());
        }
        let text = HSTRING::from(format!("+{turn}"));
        begins();
        // SAFETY: Windows carries the text of this message over itself.
        unsafe {
            SendMessageW(part, EM_REPLACESEL, Some(WPARAM(1)), Some(LPARAM(text.as_ptr() as isize)))
        };
        says("name=")
    } },
    Way { what: "scroll", way: "Scroll", does: |ui, app, _| {
        let (list, before) = back_up(ui, app)?;
        let offers: IUIAutomationScrollPattern = pattern(&list, UIA_ScrollPatternId)?;
        begins();
        // SAFETY: it only asks the application.
        told(unsafe { offers.Scroll(ScrollAmount_NoAmount, ScrollAmount_LargeIncrement) })?;
        went_down(&list, before)
    } },
    Way { what: "scroll", way: "wheel posted", does: |ui, app, _| {
        let (list, before) = back_up(ui, app)?;
        wheel(app, middle(&list)?)?;
        went_down(&list, before)
    } },
    Way { what: "bring into sight", way: "ScrollIntoView", does: |ui, app, _| {
        let (list, before) = back_up(ui, app)?;
        let line = ui.find(app, "Line 60", ITEM)?;
        let offers: IUIAutomationScrollItemPattern = pattern(&line, UIA_ScrollItemPatternId)?;
        begins();
        // SAFETY: it only asks the application.
        told(unsafe { offers.ScrollIntoView() })?;
        went_down(&list, before)
    } },
    Way { what: "choose a line", way: "Select or Invoke", does: |ui, app, turn| {
        let which = turn % 5 + 2;
        let line = ui.find(app, &format!("Line {which}"), ITEM)?;
        select(&line).or_else(|_| invoke(&line)).or_else(|_| usual(&line))?;
        says_or_holds(format!("line={which}"), line, "")
    } },
    Way { what: "choose a line", way: "click posted", does: |ui, app, turn| {
        let _ = back_up(ui, app)?;
        let which = turn % 5 + 2;
        click_on(app, &ui.find(app, &format!("Line {which}"), ITEM)?)?;
        says(format!("line={which}"))
    } },
    Way { what: "a menu", way: "Expand, Invoke", does: |ui, app, _| {
        let file = ui.find(app, "File", MENU)?;
        expand(&file, true)?;
        let done = ui.find(app, "Export", MENU).and_then(|item| invoke(&item));
        let _ = expand(&file, false);
        done?;
        says("export")
    } },
    Way { what: "a menu", way: "Invoke, Invoke", does: |ui, app, _| {
        invoke(&ui.find(app, "File", MENU)?)?;
        invoke(&ui.find(app, "Export", MENU)?)?;
        says("export")
    } },
    Way { what: "a menu", way: "WM_COMMAND posted", does: |_, app, _| {
        // SAFETY: each only gives a menu or a number.
        let id = unsafe { GetMenuItemID(GetSubMenu(GetMenu(app.top), 0), 0) };
        if id == u32::MAX || id == 0 {
            return Err("it has no menu of Windows' own".into());
        }
        post(app.top, WM_COMMAND, id as usize, 0)?;
        says("export")
    } },
    Way { what: "Enter in a field", way: "key posted", does: |ui, app, _| {
        let field = ui.find(app, "Name", FIELD)?;
        key(writes_to(app, &field), VK_RETURN)?;
        says("save")
    } },
    Way { what: "Enter in a field", way: "SetFocus, key posted", does: |ui, app, _| {
        let field = ui.find(app, "Name", FIELD)?;
        begins();
        // SAFETY: it only asks the application.
        told(unsafe { field.SetFocus() })?;
        sleep(Duration::from_millis(120));
        key(writes_to(app, &field), VK_RETURN)?;
        says("save")
    } },
    Way { what: "F5", way: "key posted", does: |ui, app, _| {
        let field = ui.find(app, "Name", FIELD)?;
        key(writes_to(app, &field), VK_F5)?;
        says("grid")
    } },
    Way { what: "Ctrl+S", way: "key posted", does: |ui, app, _| {
        let field = ui.find(app, "Name", FIELD)?;
        key(writes_to(app, &field), VIRTUAL_KEY(u16::from(b'S')))?;
        says("shortcut save")
    } },
    Way { what: "Ctrl+S", way: "Control lent, key posted", does: |ui, app, _| {
        let field = ui.find(app, "Name", FIELD)?;
        let part = writes_to(app, &field);
        with_control(app, || key(part, VIRTUAL_KEY(u16::from(b'S'))))?;
        says("shortcut save")
    } },
    Way { what: "Ctrl+S", way: "SetFocus, Control lent, posted", does: |ui, app, _| {
        let field = ui.find(app, "Name", FIELD)?;
        begins();
        // SAFETY: it only asks the application.
        told(unsafe { field.SetFocus() })?;
        sleep(Duration::from_millis(120));
        let part = writes_to(app, &field);
        with_control(app, || key(part, VIRTUAL_KEY(u16::from(b'S'))))?;
        says("shortcut save")
    } },
    Way { what: "write", way: "take focus, letters posted", does: |ui, app, turn| {
        let field = ui.find(app, "Name", FIELD)?;
        let _ = set(&field, "");
        takes_keyboard(&field)?;
        sleep(Duration::from_millis(60));
        letters(writes_to(app, &field), &format!("Ève{turn}"))?;
        says(format!("name=Ève{turn}"))
    } },
    Way { what: "write", way: "woken, take focus, letters posted", does: |ui, app, turn| {
        let field = ui.find(app, "Name", FIELD)?;
        let _ = set(&field, "");
        wakes(app)?;
        takes_keyboard(&field)?;
        sleep(Duration::from_millis(60));
        letters(writes_to(app, &field), &format!("Ian{turn}"))?;
        says(format!("name=Ian{turn}"))
    } },
    Way { what: "Enter in a field", way: "woken, take focus, key posted", does: |ui, app, _| {
        let field = ui.find(app, "Name", FIELD)?;
        wakes(app)?;
        takes_keyboard(&field)?;
        sleep(Duration::from_millis(60));
        key(writes_to(app, &field), VK_RETURN)?;
        says("save")
    } },
    Way { what: "Ctrl+S", way: "woken, take focus, Control lent, posted", does: |ui, app, _| {
        let field = ui.find(app, "Name", FIELD)?;
        wakes(app)?;
        takes_keyboard(&field)?;
        sleep(Duration::from_millis(60));
        let part = writes_to(app, &field);
        with_control(app, || key(part, VIRTUAL_KEY(u16::from(b'S'))))?;
        says("shortcut save")
    } },
    Way { what: "F5", way: "woken, take focus, key posted", does: |ui, app, _| {
        let field = ui.find(app, "Name", FIELD)?;
        wakes(app)?;
        takes_keyboard(&field)?;
        sleep(Duration::from_millis(60));
        key(writes_to(app, &field), VK_F5)?;
        says("grid")
    } },
    Way { what: "a menu", way: "woken, Expand, Invoke", does: |ui, app, _| {
        let file = ui.find(app, "File", MENU)?;
        wakes(app)?;
        expand(&file, true)?;
        let done = ui.find(app, "Export", MENU).and_then(|item| invoke(&item));
        let _ = expand(&file, false);
        done?;
        says("export")
    } },
    Way { what: "press what is only drawn", way: "click posted", does: |ui, app, _| {
        let off = middle(&ui.find(app, "Off", BUTTON)?)?;
        // The surface is on the right of the window, under the buttons.
        let at = paper(ui, app).unwrap_or(POINT { x: off.x + 220, y: off.y + 160 });
        click(app, at, false)?;
        says("paper up")
    } },
    Way { what: "right click what is only drawn", way: "click posted", does: |ui, app, _| {
        let off = middle(&ui.find(app, "Off", BUTTON)?)?;
        let at = paper(ui, app).unwrap_or(POINT { x: off.x + 220, y: off.y + 160 });
        click(app, at, true)?;
        says("paper right")
    } },
    Way { what: "turn the wheel on what is only drawn", way: "wheel posted", does: |ui, app, _| {
        let off = middle(&ui.find(app, "Off", BUTTON)?)?;
        let at = paper(ui, app).unwrap_or(POINT { x: off.x + 220, y: off.y + 160 });
        wheel(app, at)?;
        says("paper wheel")
    } },
];

/// Where the drawn surface is, when the application says it has one.
fn paper(ui: &Ui, app: &App) -> Option<POINT> {
    if !app.web {
        return None;
    }
    // On the page, it is on the right of the list.
    let list = ui.look(app, "Lines", LIST)?;
    // SAFETY: it only asks the application.
    let rect = unsafe { list.CurrentBoundingRectangle() }.ok()?;
    Some(POINT {
        x: rect.right + 120,
        y: (rect.top + rect.bottom) / 2,
    })
}

pub const WEB: &[Way] = &[
    Way { what: "write, in a field React holds", way: "Value", does: |ui, app, turn| {
        set(&ui.find(app, "City", FIELD)?, &format!("Lyon {turn}"))?;
        says(format!("city=Lyon {turn}"))
    } },
    Way { what: "write a password", way: "Value", does: |ui, app, turn| {
        set(&ui.find(app, "Secret", FIELD)?, &format!("x{turn}"))?;
        says(format!("secret=x{turn}"))
    } },
    Way { what: "write a letter (rich text)", way: "Value", does: |ui, app, turn| {
        set(&ui.find(app, "Letter", FIELD)?, &format!("Dear {turn}"))?;
        says(format!("letter=Dear {turn}"))
    } },
    Way { what: "write a letter (rich text)", way: "SetFocus, letters posted", does: |ui, app, turn| {
        let field = ui.find(app, "Letter", FIELD)?;
        begins();
        // SAFETY: it only asks the application.
        told(unsafe { field.SetFocus() })?;
        sleep(Duration::from_millis(120));
        letters(writes_to(app, &field), &format!("été{turn}"))?;
        says("letter=")
    } },
    Way { what: "write a letter (rich text)", way: "take focus, letters posted", does: |ui, app, turn| {
        let field = ui.find(app, "Letter", FIELD)?;
        takes_keyboard(&field)?;
        sleep(Duration::from_millis(60));
        letters(writes_to(app, &field), &format!("mai{turn}"))?;
        says("letter=")
    } },
    Way { what: "write", way: "default action, letters posted", does: |ui, app, turn| {
        let field = ui.find(app, "Name", FIELD)?;
        let _ = set(&field, "");
        usual(&field)?;
        sleep(Duration::from_millis(60));
        letters(writes_to(app, &field), &format!("Uma{turn}"))?;
        says(format!("name=Uma{turn}"))
    } },
    Way { what: "Enter in a field", way: "default action, key posted", does: |ui, app, _| {
        usual(&ui.find(app, "Name", FIELD)?)?;
        sleep(Duration::from_millis(60));
        key(writes_to(app, &ui.find(app, "Name", FIELD)?), VK_RETURN)?;
        says("save")
    } },
    Way { what: "write a letter (rich text)", way: "default action, letters posted", does: |ui, app, turn| {
        let field = ui.find(app, "Letter", FIELD)?;
        usual(&field)?;
        sleep(Duration::from_millis(60));
        letters(writes_to(app, &field), &format!("juin{turn}"))?;
        says("letter=")
    } },
    Way { what: "pick in a list box", way: "default action, letter posted", does: |ui, app, turn| {
        let list = ui.find(app, "Size", COMBO)?;
        let which = other_size(&list, turn);
        usual(&list)?;
        sleep(Duration::from_millis(60));
        letters(writes_to(app, &list), &which[..1].to_lowercase())?;
        says_or_holds(format!("size={which}"), list, which)
    } },
    Way { what: "a page's button that opens a window", way: "Invoke", does: |ui, app, _| {
        invoke(&ui.find(app, "New window", BUTTON)?)?;
        says("window opened")
    } },
];

/// Presses a button that is a window of its own, without waiting for what it
/// does: one that opens a question comes back only once it is answered.
fn pushes(app: &App, name: &str) -> Result<(), String> {
    unsafe extern "system" fn each(window: HWND, found: LPARAM) -> BOOL {
        // SAFETY: `found` is the list given below, for the time of the call.
        unsafe { (*(found.0 as *mut Vec<HWND>)).push(window) };
        true.into()
    }
    // Windows is asked, not the application: it may be stuck.
    let mut parts: Vec<HWND> = Vec::new();
    for window in app.all() {
        // SAFETY: the list outlives the call, which alone uses it.
        let _ = unsafe { EnumChildWindows(Some(window), Some(each), LPARAM(&raw mut parts as isize)) };
    }
    let part = parts.into_iter().find(|part| title_of(*part) == name);
    post(part.ok_or("it isn't a window of its own")?, BM_CLICK, 0, 0)
}

/// The two halves of a question of the application's, each way.
pub const ASKS: &[(Way, Way)] = &[
    (
        Way { what: "a question it asks", way: "BM_CLICK posted", does: |_, app, _| {
            pushes(app, "Ask")?;
            says("dialog open")
        } },
        Way { what: "the answer", way: "BM_CLICK posted", does: |_, app, _| {
            pushes(app, "Keep")?;
            says("keep")
        } },
    ),
    (
        Way { what: "a question it asks", way: "Invoke", does: |ui, app, _| {
            invoke(&ui.find(app, "Ask", BUTTON)?)?;
            says("dialog open")
        } },
        Way { what: "the answer", way: "Invoke", does: |ui, app, _| {
            invoke(&ui.find(app, "Keep", BUTTON)?)?;
            says("keep")
        } },
    ),
];

/// Each editor, each way that may reach it.
macro_rules! editor {
    ($name:literal) => {
        [
            Way { what: concat!("write in ", $name), way: "Value", does: |ui, app, turn| {
                let field = ui.find(app, $name, FIELD)?;
                let text = format!("Dear {turn}");
                set(&field, &text)?;
                says_or_holds(format!(concat!($name, "=Dear {}"), turn), field, &text)
            } },
            Way { what: concat!("write in ", $name), way: "SetFocus, letters posted", does: |ui, app, turn| {
                let field = ui.find(app, $name, FIELD)?;
                begins();
                // SAFETY: it only asks the application.
                told(unsafe { field.SetFocus() })?;
                sleep(Duration::from_millis(120));
                letters(writes_to(app, &field), &format!("été {turn}"))?;
                // Whatever it held before.
                says(concat!($name, "="))
            } },
            Way { what: concat!("write in ", $name), way: "woken, take focus, letters posted", does: |ui, app, turn| {
                let field = ui.find(app, $name, FIELD)?;
                wakes(app)?;
                takes_keyboard(&field)?;
                sleep(Duration::from_millis(60));
                letters(writes_to(app, &field), &format!("Ian {turn}"))?;
                says(concat!($name, "="))
            } },
            Way { what: concat!("write in ", $name), way: "click and letters posted", does: |ui, app, turn| {
                let field = ui.find(app, $name, FIELD)?;
                click_on(app, &field)?;
                sleep(Duration::from_millis(120));
                letters(writes_to(app, &field), &format!("Zoé {turn}"))?;
                says(concat!($name, "="))
            } },
            Way { what: concat!("a new line in ", $name), way: "Enter posted", does: |ui, app, _| {
                let field = ui.find(app, $name, FIELD)?;
                key(writes_to(app, &field), VK_RETURN)?;
                sleep(Duration::from_millis(60));
                letters(writes_to(app, &field), "z")?;
                says(concat!($name, "="))
            } },
        ]
    };
}

pub const EDITORS: &[[Way; 5]] =
    &[editor!("React"), editor!("Quill"), editor!("ProseMirror"), editor!("Lexical")];
