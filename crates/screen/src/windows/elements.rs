//! What is in a window, as Windows tells it to those who can't see it.
//!
//! It asks the other application, which may be slow, or stuck: it is asked
//! from a thread of its own, and waited for only so long.

use super::frames::{area_of, is_ours, program_of, window};
use crate::machine::{Area, Element, Page, Point, Selected};
use std::{
    sync::{
        Mutex,
        mpsc::{Receiver, Sender, channel},
    },
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::POINT,
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
        },
        UI::{
            Accessibility::{
                AutomationElementMode_Full, AutomationElementMode_None, CUIAutomation8,
                IUIAutomation, IUIAutomation2, IUIAutomationCacheRequest, IUIAutomationCondition,
                IUIAutomationElement, IUIAutomationTextPattern, IUIAutomationTextRange,
                TextPatternRangeEndpoint_End, TextPatternRangeEndpoint_Start, TextUnit_Line,
                TreeScope_Descendants, TreeScope_Element, TreeScope_Subtree, UIA_AcceleratorKeyPropertyId,
                UIA_BoundingRectanglePropertyId, UIA_ButtonControlTypeId, UIA_CONTROLTYPE_ID,
                UIA_CheckBoxControlTypeId, UIA_ComboBoxControlTypeId, UIA_ControlTypePropertyId,
                UIA_CustomControlTypeId, UIA_DataItemControlTypeId, UIA_DocumentControlTypeId,
                UIA_EditControlTypeId, UIA_HasKeyboardFocusPropertyId, UIA_HeaderItemControlTypeId,
                UIA_HyperlinkControlTypeId, UIA_ImageControlTypeId, UIA_IsEnabledPropertyId,
                UIA_IsKeyboardFocusablePropertyId, UIA_IsOffscreenPropertyId,
                UIA_IsPasswordPropertyId, UIA_IsTextPatternAvailablePropertyId,
                UIA_ListItemControlTypeId, UIA_MenuItemControlTypeId, UIA_NamePropertyId,
                UIA_PROPERTY_ID, UIA_RadioButtonControlTypeId, UIA_SelectionItemIsSelectedPropertyId,
                UIA_SliderControlTypeId, UIA_SpinnerControlTypeId, UIA_SplitButtonControlTypeId,
                UIA_TabItemControlTypeId, UIA_TextControlTypeId, UIA_TextPatternId,
                UIA_ToggleToggleStatePropertyId, UIA_TreeItemControlTypeId,
                UIA_ValueValuePropertyId,
            },
            WindowsAndMessaging::{GA_ROOT, GetAncestor, WindowFromPoint},
        },
    },
    core::{BSTR, Interface, Result},
};
use windows::Win32::System::Variant::VARIANT;

/// The most the application asked is waited for.
const PATIENCE: Duration = Duration::from_millis(900);
/// The most characters read of a window.
const READ: i32 = 24_000;
/// The most lines read of a terminal, from its end.
const LINES: i32 = 200;
/// The most characters given of a field.
const VALUE: usize = 160;

enum Job {
    Elements(Vec<isize>, Area, Sender<Vec<Element>>),
    Text(isize, Sender<String>),
    At(Point, Sender<Option<Element>>),
    Focused(Sender<Option<Element>>),
    Selected(isize, Sender<Option<Selected>>),
    Select(isize, String, Sender<bool>),
    Page(isize, bool, Sender<Page>),
}

#[derive(Default)]
pub struct Reader {
    jobs: Mutex<Option<Sender<Job>>>,
}

impl Reader {
    /// Asks, and waits so long. One that is stuck is left behind: the next
    /// thing asked is of another.
    fn ask<T: Default + Send + 'static>(&self, job: impl FnOnce(Sender<T>) -> Job) -> T {
        let (answer, answered) = channel();
        let mut jobs = self.jobs.lock().unwrap_or_else(|error| error.into_inner());
        let working = jobs.get_or_insert_with(start);
        if working.send(job(answer)).is_err() {
            *jobs = None;
            return T::default();
        }
        answered.recv_timeout(PATIENCE).unwrap_or_else(|_| {
            log::debug!("screen: a window didn't say what is in it in time");
            *jobs = None;
            T::default()
        })
    }

    pub fn elements(&self, windows: Vec<isize>, area: Area) -> Vec<Element> {
        self.ask(|answer| Job::Elements(windows, area, answer))
    }

    pub fn text(&self, window: isize) -> String {
        self.ask(|answer| Job::Text(window, answer))
    }

    pub fn at(&self, point: Point) -> Option<Element> {
        self.ask(|answer| Job::At(point, answer))
    }

    pub fn focused(&self) -> Option<Element> {
        self.ask(Job::Focused)
    }

    pub fn selected(&self, window: isize) -> Option<Selected> {
        self.ask(|answer| Job::Selected(window, answer))
    }

    pub fn select(&self, window: isize, text: &str) -> bool {
        self.ask(|answer| Job::Select(window, text.into(), answer))
    }

    pub fn page(&self, window: isize, address: bool) -> Page {
        self.ask(|answer| Job::Page(window, address, answer))
    }
}

fn start() -> Sender<Job> {
    let (sender, jobs) = channel();
    let started = std::thread::Builder::new()
        .name("elements".into())
        .spawn(move || {
            super::aware();
            // SAFETY: the thread is this one's own, for as long as it runs.
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            match Asking::new() {
                Ok(asking) => asking.run(&jobs),
                Err(error) => log::warn!("screen: windows can't be read: {error}"),
            }
        });
    if let Err(error) = started {
        log::warn!("screen: windows can't be read: {error}");
    }
    sender
}

const ROLES: [(UIA_CONTROLTYPE_ID, &str); 19] = [
    (UIA_ButtonControlTypeId, "button"),
    (UIA_SplitButtonControlTypeId, "button"),
    (UIA_HyperlinkControlTypeId, "link"),
    (UIA_EditControlTypeId, "field"),
    (UIA_ComboBoxControlTypeId, "list box"),
    (UIA_CheckBoxControlTypeId, "checkbox"),
    (UIA_RadioButtonControlTypeId, "option"),
    (UIA_MenuItemControlTypeId, "menu item"),
    (UIA_TabItemControlTypeId, "tab"),
    (UIA_ListItemControlTypeId, "item"),
    (UIA_TreeItemControlTypeId, "tree item"),
    (UIA_DataItemControlTypeId, "row"),
    (UIA_HeaderItemControlTypeId, "column"),
    (UIA_SliderControlTypeId, "slider"),
    (UIA_SpinnerControlTypeId, "number field"),
    (UIA_DocumentControlTypeId, "document"),
    (UIA_ImageControlTypeId, "image"),
    (UIA_CustomControlTypeId, "control"),
    (UIA_TextControlTypeId, "text"),
];

/// What is given only when it can take the keyboard: a page is full of
/// them.
fn only_when_used(role: &str) -> bool {
    matches!(role, "image" | "control" | "text")
}

pub(super) struct Asking {
    pub(super) automation: IUIAutomation,
    /// What can be acted on, and can be seen.
    wanted: IUIAutomationCondition,
    pub(super) told: IUIAutomationCacheRequest,
}

impl Asking {
    pub(super) fn new() -> Result<Self> {
        // SAFETY: every object is used on this thread, and counted.
        unsafe {
            let automation: IUIAutomation =
                CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
            if let Ok(automation) = automation.cast::<IUIAutomation2>() {
                let _ = automation.SetConnectionTimeout(1000);
                let _ = automation.SetTransactionTimeout(3000);
            }
            let mut wanted: Option<IUIAutomationCondition> = None;
            let focusable = automation.CreatePropertyCondition(
                UIA_IsKeyboardFocusablePropertyId,
                &VARIANT::from(true),
            )?;
            for (kind, role) in ROLES {
                let mut one = automation
                    .CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(kind.0))?;
                if only_when_used(role) {
                    one = automation.CreateAndCondition(&one, &focusable)?;
                }
                wanted = Some(match wanted {
                    Some(others) => automation.CreateOrCondition(&others, &one)?,
                    None => one,
                });
            }
            let seen = automation
                .CreatePropertyCondition(UIA_IsOffscreenPropertyId, &VARIANT::from(false))?;
            let wanted = match wanted {
                Some(wanted) => automation.CreateAndCondition(&seen, &wanted)?,
                None => seen,
            };
            let told = automation.CreateCacheRequest()?;
            for property in [
                UIA_NamePropertyId,
                UIA_ControlTypePropertyId,
                UIA_BoundingRectanglePropertyId,
                UIA_IsEnabledPropertyId,
                UIA_IsPasswordPropertyId,
                UIA_HasKeyboardFocusPropertyId,
                UIA_ValueValuePropertyId,
                UIA_ToggleToggleStatePropertyId,
                UIA_SelectionItemIsSelectedPropertyId,
                UIA_AcceleratorKeyPropertyId,
                UIA_IsTextPatternAvailablePropertyId,
            ] {
                told.AddProperty(property)?;
            }
            told.SetTreeScope(TreeScope_Element)?;
            // What is told is enough: nothing is asked again, one by one.
            told.SetAutomationElementMode(AutomationElementMode_None)?;
            Ok(Self {
                automation,
                wanted,
                told,
            })
        }
    }

    fn run(&self, jobs: &Receiver<Job>) {
        for job in jobs {
            let start = Instant::now();
            match job {
                Job::Elements(windows, area, answer) => {
                    let mut found = Vec::new();
                    for id in windows {
                        match self.elements(id, area) {
                            Ok(elements) => found.extend(elements),
                            Err(error) => {
                                log::debug!("screen: a window doesn't say what is in it: {error}");
                            }
                        }
                    }
                    log::debug!(
                        "screen: {} elements read in {:?}",
                        found.len(),
                        start.elapsed()
                    );
                    let _ = answer.send(found);
                }
                Job::Text(id, answer) => {
                    let _ = answer.send(self.text(id).unwrap_or_default());
                }
                Job::At(at, answer) => {
                    let _ = answer.send(self.at(at).ok().flatten());
                }
                Job::Focused(answer) => {
                    // SAFETY: every object is used on this thread, and counted.
                    let focused = unsafe {
                        self.automation.GetFocusedElementBuildCache(&self.told)
                    };
                    let _ = answer.send(focused.ok().and_then(|element| read(&element)));
                }
                Job::Selected(id, answer) => {
                    let _ = answer.send(super::selected::selected(&self.automation, id));
                    log::debug!("screen: what is selected told in {:?}", start.elapsed());
                }
                Job::Select(id, text, answer) => {
                    let _ = answer.send(super::selected::select(&self.automation, id, &text));
                }
                Job::Page(id, address, answer) => {
                    let _ = answer.send(super::pages::page(&self.automation, id, address));
                }
            }
        }
    }

    fn elements(&self, id: isize, area: Area) -> Result<Vec<Element>> {
        let mut found = Vec::new();
        // SAFETY: every object is used on this thread, and counted.
        unsafe {
            let root = self.automation.ElementFromHandle(window(id))?;
            let all = root.FindAllBuildCache(TreeScope_Descendants, &self.wanted, &self.told)?;
            for at in 0..all.Length()? {
                if let Some(element) = read(&all.GetElement(at)?)
                    && element.area.within(area).is_some_and(|seen| seen.has(element.area.middle()))
                {
                    found.push(element);
                }
            }
        }
        Ok(found)
    }

    fn at(&self, at: Point) -> Result<Option<Element>> {
        let point = POINT { x: at.x, y: at.y };
        // SAFETY: every object is used on this thread, and counted.
        unsafe {
            if is_ours(GetAncestor(WindowFromPoint(point), GA_ROOT)) {
                return Ok(None);
            }
            let mut element = self
                .automation
                .ElementFromPointBuildCache(point, &self.told_whole()?)?;
            // The words of a button are often an element of their own.
            let walker = self.automation.ControlViewWalker()?;
            for _ in 0..3 {
                match read(&element) {
                    Some(read) if !matches!(read.role, "text" | "image" | "control" | "part") => {
                        return Ok(Some(read));
                    }
                    _ => {
                        element =
                            walker.GetParentElementBuildCache(&element, &self.told_whole()?)?;
                    }
                }
            }
            Ok(None)
        }
    }

    /// What is at `at` in `windows`, the one over the others first, whatever
    /// other window is over them.
    pub(super) fn within(
        &self,
        windows: &[isize],
        at: Point,
    ) -> Result<Option<(IUIAutomationElement, Element)>> {
        let Some(id) = windows.iter().find(|id| area_of(window(**id)).has(at)) else {
            return Ok(None);
        };
        // SAFETY: every object is used on this thread, and counted.
        unsafe {
            let root = self.automation.ElementFromHandle(window(*id))?;
            let all =
                root.FindAllBuildCache(TreeScope_Descendants, &self.wanted, &self.told_whole()?)?;
            let mut found: Option<(IUIAutomationElement, Element)> = None;
            for place in 0..all.Length()? {
                let element = all.GetElement(place)?;
                let Some(told) = read(&element).filter(|told| told.area.has(at)) else { continue };
                let size = |area: Area| i64::from(area.width) * i64::from(area.height);
                // The smallest there: a list is behind its rows. Of two that
                // are as large, the last one is over the other.
                if found.as_ref().is_none_or(|(_, best)| size(told.area) <= size(best.area)) {
                    found = Some((element, told));
                }
            }
            Ok(found)
        }
    }

    /// As what is told of each, with the element itself to go on from.
    pub(super) fn told_whole(&self) -> Result<IUIAutomationCacheRequest> {
        // SAFETY: every object is used on this thread, and counted.
        unsafe {
            let told = self.told.Clone()?;
            told.SetAutomationElementMode(AutomationElementMode_Full)?;
            Ok(told)
        }
    }

    fn text(&self, id: isize) -> Result<String> {
        // SAFETY: every object is used on this thread, and counted.
        unsafe {
            let root = self.automation.ElementFromHandle(window(id))?;
            let both = seen_with_text(&self.automation)?;
            // What is run in a terminal last is at its end.
            let last = crate::risk::is_terminal(&program_of(window(id)).0);
            // The longest: an address bar has a text too.
            let mut longest = String::new();
            let all = root.FindAll(TreeScope_Subtree, &both)?;
            for at in 0..all.Length()?.min(12) {
                let element = all.GetElement(at)?;
                if element.CurrentIsPassword().is_ok_and(|hidden| hidden.as_bool()) {
                    continue;
                }
                let text = element
                    .GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)
                    .and_then(|pattern| pattern.DocumentRange())
                    .and_then(|range| if last { end(&range) } else { range.GetText(READ) })
                    .map(|text| text.to_string())
                    .unwrap_or_default();
                if text.len() > longest.len() {
                    longest = text;
                }
            }
            if !longest.trim().is_empty() {
                return Ok(longest);
            }
            // One that has no text of its own: the names of what is in it.
            let texts = self.automation.CreatePropertyCondition(
                UIA_ControlTypePropertyId,
                &VARIANT::from(UIA_TextControlTypeId.0),
            )?;
            let all = root.FindAllBuildCache(TreeScope_Descendants, &texts, &self.told)?;
            let mut lines = Vec::new();
            for at in 0..all.Length()? {
                lines.push(all.GetElement(at)?.CachedName()?.to_string());
            }
            let mut text = lines.join("\n");
            text.truncate(text.floor_char_boundary(READ as usize));
            Ok(text)
        }
    }
}

/// What holds a text of its own, and can be seen.
pub fn seen_with_text(automation: &IUIAutomation) -> Result<IUIAutomationCondition> {
    // SAFETY: every object is used on the thread it is of, and counted.
    unsafe {
        let holds = automation
            .CreatePropertyCondition(UIA_IsTextPatternAvailablePropertyId, &VARIANT::from(true))?;
        let seen =
            automation.CreatePropertyCondition(UIA_IsOffscreenPropertyId, &VARIANT::from(false))?;
        automation.CreateAndCondition(&holds, &seen)
    }
}

/// The last lines of what is in `range`.
fn end(range: &IUIAutomationTextRange) -> Result<BSTR> {
    // SAFETY: the object is used on the thread it is of, and counted.
    unsafe {
        let lines = range.Clone()?;
        lines.MoveEndpointByRange(TextPatternRangeEndpoint_Start, range, TextPatternRangeEndpoint_End)?;
        lines.MoveEndpointByUnit(TextPatternRangeEndpoint_Start, TextUnit_Line, -LINES)?;
        let text = lines.GetText(-1)?;
        // An old console's text goes on below what is written.
        if text.to_string().trim().is_empty() { range.GetText(READ) } else { Ok(text) }
    }
}

fn said(element: &IUIAutomationElement, property: UIA_PROPERTY_ID) -> String {
    // SAFETY: the element was told of with this property.
    unsafe { element.GetCachedPropertyValue(property) }
        .ok()
        .and_then(|value| windows::core::BSTR::try_from(&value).ok())
        .map(|value| value.to_string())
        .unwrap_or_default()
}

fn number(element: &IUIAutomationElement, property: UIA_PROPERTY_ID) -> Option<i32> {
    // SAFETY: the element was told of with this property.
    let value = unsafe { element.GetCachedPropertyValue(property) }.ok()?;
    i32::try_from(&value).ok()
}

fn is(element: &IUIAutomationElement, property: UIA_PROPERTY_ID) -> bool {
    // SAFETY: the element was told of with this property.
    unsafe { element.GetCachedPropertyValue(property) }
        .ok()
        .and_then(|value| bool::try_from(&value).ok())
        .unwrap_or_default()
}

/// What is told of an element, without asking its application again.
pub(super) fn read(element: &IUIAutomationElement) -> Option<Element> {
    // SAFETY: the element was told of with these properties.
    let (kind, name, rect, enabled) = unsafe {
        (
            element.CachedControlType().ok()?,
            element.CachedName().map(|name| name.to_string()).unwrap_or_default(),
            element.CachedBoundingRectangle().unwrap_or_default(),
            element.CachedIsEnabled().is_ok_and(|enabled| enabled.as_bool()),
        )
    };
    let area = super::capture::area(rect);
    if area.width <= 0 || area.height <= 0 {
        return None;
    }
    let role = ROLES
        .iter()
        .find(|(id, _)| *id == kind)
        .map_or("part", |(_, role)| role);
    // One that is written in, like the box of a search.
    let role = if role == "list box" && is(element, UIA_IsTextPatternAvailablePropertyId) {
        "field"
    } else {
        role
    };
    let mut value = Vec::new();
    if is(element, UIA_IsPasswordPropertyId) {
        value.push("a password".to_string());
    } else if matches!(role, "field" | "list box" | "number field" | "slider") {
        let text = said(element, UIA_ValueValuePropertyId);
        if !text.trim().is_empty() {
            let short: String = text.chars().take(VALUE).collect();
            value.push(format!("“{}”", short.replace(['\r', '\n'], " ")));
        }
    }
    match (role, number(element, UIA_ToggleToggleStatePropertyId)) {
        (_, Some(1)) => value.push("on".into()),
        ("checkbox", Some(0)) => value.push("off".into()),
        _ => {}
    }
    if matches!(role, "tab" | "item" | "option" | "row" | "tree item")
        && is(element, UIA_SelectionItemIsSelectedPropertyId)
    {
        value.push("selected".into());
    }
    if is(element, UIA_HasKeyboardFocusPropertyId) && role != "document" {
        value.push("has the keyboard".into());
    }
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    Some(Element {
        role,
        name,
        value: value.join(", "),
        area,
        enabled,
    })
}
