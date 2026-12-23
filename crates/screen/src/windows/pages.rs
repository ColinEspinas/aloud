//! What the windows of the browsers tell of themselves, besides their title.
//!
//! The name of a Chrome window is the same in private browsing. The one it
//! gives to those who can't see it has more: "My page - Google Chrome
//! (Incognito)", in the language of the browser.

use super::{
    elements::Reader,
    frames::{class_of, process_of, title_of, window},
};
use crate::machine::{Frame, Page};
use std::{
    collections::HashMap,
    sync::{Mutex, PoisonError},
    time::{Duration, Instant},
};
use windows::{
    Win32::UI::Accessibility::{
        IUIAutomation, IUIAutomationElement, IUIAutomationValuePattern, TreeScope_Children,
        TreeScope_Descendants, UIA_AutomationIdPropertyId, UIA_ClassNamePropertyId,
        UIA_PROPERTY_ID, UIA_ValuePatternId,
    },
    core::{BSTR, Result},
};
use windows::Win32::System::Variant::VARIANT;

/// How long one that doesn't answer isn't asked again, and how long a page
/// that keeps its title is taken to be where it was: finding the address takes
/// a while.
const LATER: Duration = Duration::from_secs(2);

/// What was told of them, by window and process.
#[derive(Default)]
pub struct Pages(Mutex<HashMap<(isize, u32), Known>>);

#[derive(Clone, Default)]
struct Known {
    /// A window is of private browsing from its first day to its last.
    apart: Option<bool>,
    /// The last address, the title it had then, and when that was.
    at: Option<(String, String, Instant)>,
    silent: Option<Instant>,
}

impl Pages {
    pub fn page(&self, reader: &Reader, frame: &Frame, address: bool) -> Option<Page> {
        let class = class_of(window(frame.id));
        let chrome = class.starts_with("Chrome_WidgetWin");
        if !chrome && !class.starts_with("MozillaWindow") {
            return None;
        }
        let key = (frame.id, process_of(window(frame.id)));
        let lock = || self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let mut known = lock().get(&key).cloned().unwrap_or_default();
        // Those of Firefox say it in their title.
        if !chrome {
            known.apart = Some(false);
        }
        let same = known.at.as_ref().is_some_and(|(title, ..)| *title == frame.title);
        let fresh = same && known.at.as_ref().is_some_and(|(.., when)| when.elapsed() < LATER);
        let silent = known.silent.is_some_and(|since| since.elapsed() < LATER);
        if !silent && (known.apart.is_none() || address && !fresh) {
            let told = reader.page(frame.id, address);
            known.apart = known.apart.or(told.apart);
            known.silent = (told == Page::default()).then(Instant::now);
            // While the user writes another, or it is out of sight, the same
            // page is where it was.
            match told.address {
                Some(at) if !same || !at.is_empty() => {
                    known.at = Some((frame.title.clone(), at, Instant::now()));
                }
                _ if same => {}
                _ => known.at = None,
            }
            let mut all = lock();
            // Windows come and go all day.
            if all.len() > 64 {
                all.clear();
            }
            all.insert(key, known.clone());
        }
        let at = known.at.filter(|(title, ..)| *title == frame.title).map(|(_, at, _)| at);
        Some(Page { apart: known.apart, address: at })
    }
}

/// Asks the window `id` itself.
pub fn page(automation: &IUIAutomation, id: isize, address: bool) -> Page {
    let mut page = Page::default();
    // SAFETY: every object is used on this thread, and counted.
    let Ok(root) = (unsafe { automation.ElementFromHandle(window(id)) }) else {
        return page;
    };
    let named = |scope, property: UIA_PROPERTY_ID, value: &str| -> Result<IUIAutomationElement> {
        // SAFETY: as above.
        unsafe {
            let wanted = automation.CreatePropertyCondition(property, &VARIANT::from(BSTR::from(value)))?;
            root.FindFirst(scope, &wanted)
        }
    };
    let name = named(TreeScope_Children, UIA_ClassNamePropertyId, "BrowserRootView")
        // SAFETY: as above.
        .and_then(|view| unsafe { view.CurrentName() })
        .map(|name| name.to_string());
    let title = title_of(window(id));
    page.apart = name.ok().filter(|name| !name.trim().is_empty()).map(|name| is_apart(&name, &title));
    if address {
        let field = named(TreeScope_Descendants, UIA_ClassNamePropertyId, "OmniboxViewViews")
            .or_else(|_| named(TreeScope_Descendants, UIA_AutomationIdPropertyId, "urlbar-input"));
        page.address = field.ok().and_then(|field| {
            // SAFETY: as above.
            unsafe {
                let value: IUIAutomationValuePattern = field.GetCurrentPatternAs(UIA_ValuePatternId).ok()?;
                let value = value.CurrentValue().ok()?.to_string();
                // The user is writing in it, unless it is a page that has none
                // yet.
                let writes = field.CurrentHasKeyboardFocus().is_ok_and(|has| has.as_bool());
                (!writes || value.is_empty()).then_some(value)
            }
        });
    }
    page
}

/// Whether the name a window gives has more at its end than its `title`:
/// "My page - Google Chrome (Incognito)". A profile's name is after a dash,
/// and how many messages there are is in both.
fn is_apart(name: &str, title: &str) -> bool {
    let end = |text: &str| Some(text.trim_end().strip_suffix(')')?.rsplit_once(" (")?.1.to_string());
    end(name).is_some_and(|more| more.contains(char::is_alphabetic) && end(title).as_ref() != Some(&more))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_of_private_browsing_says_so_in_any_language() {
        for (name, title) in [
            ("My bank - Google Chrome (Incognito)", "My bank - Google Chrome"),
            ("My bank - Google Chrome (Navigation privée)", "My bank - Google Chrome"),
            ("Compte (2) - Google Chrome (Inkognito)", "Compte (2) - Google Chrome"),
            ("My bank - Microsoft Edge (InPrivate)", "My bank - [InPrivate] - Microsoft\u{200b} Edge"),
        ] {
            assert!(is_apart(name, title), "{name}");
        }
        for name in [
            "My bank - Google Chrome",
            "Inbox (3) - Google Chrome",
            "My bank - Google Chrome \u{2013} Mina",
            // One installed as an application.
            "Mail - Inbox (new)",
        ] {
            assert!(!is_apart(name, name), "{name}");
        }
        // One more came while it was asked.
        assert!(!is_apart("Mail - Inbox (4)", "Mail - Inbox (3)"));
    }
}
