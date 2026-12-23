//! What the user selected in a window, and where they write in it: as the
//! window tells it, so that their clipboard is never touched.

use super::{
    elements::seen_with_text,
    frames::window,
};
use crate::machine::{BEFORE, SELECTED, Selected, same_words};
use windows::{
    Win32::{
        System::Variant::VARIANT,
        UI::{
            Accessibility::{
                IUIAutomation, IUIAutomationElement, IUIAutomationTextPattern, IUIAutomationTextRange,
                IUIAutomationValuePattern, TextPatternRangeEndpoint_End, TextPatternRangeEndpoint_Start,
                TextUnit_Character, TreeScope_Subtree, UIA_IsReadOnlyAttributeId, UIA_TextPatternId,
                UIA_ValuePatternId,
            },
            WindowsAndMessaging::GetForegroundWindow,
        },
    },
    core::{BSTR, Result},
};

use std::time::Duration;

/// How far up from what has the keyboard its text is looked for: that of a
/// page is the page's.
const PARENTS: usize = 12;
/// The most texts of a window looked at.
const TEXTS: i32 = 12;

fn text_of(element: &IUIAutomationElement) -> Result<IUIAutomationTextPattern> {
    // SAFETY: the object is used on the thread it is of, and counted.
    unsafe { element.GetCurrentPatternAs(UIA_TextPatternId) }
}

/// What is selected in `element`: nothing, at the cursor, when only that is
/// there.
fn chosen(element: &IUIAutomationElement) -> Option<IUIAutomationTextRange> {
    // SAFETY: every object is used on the thread it is of, and counted.
    unsafe {
        let all = text_of(element).ok()?.GetSelection().ok()?;
        if all.Length().ok()? < 1 { None } else { all.GetElement(0).ok() }
    }
}

fn read(range: &IUIAutomationTextRange, most: usize) -> String {
    // SAFETY: the object is used on the thread it is of, and counted.
    let text = unsafe { range.GetText(i32::try_from(most).unwrap_or(-1)) }.unwrap_or_default();
    text.to_string().replace("\r\n", "\n").replace('\r', "\n").replace('\u{fffc}', "")
}

fn hides(element: &IUIAutomationElement) -> bool {
    // SAFETY: the object is used on the thread it is of, and counted.
    unsafe { element.CurrentIsPassword() }.is_ok_and(|hidden| hidden.as_bool())
}

/// Whether the user can write in `element`, where `range` is.
fn writes(element: &IUIAutomationElement, range: Option<&IUIAutomationTextRange>) -> bool {
    // SAFETY: every object is used on the thread it is of, and counted.
    unsafe {
        let field = element
            .GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
            .and_then(|value| value.CurrentIsReadOnly())
            .is_ok_and(|only_read| !only_read.as_bool());
        let place = range.and_then(|range| range.GetAttributeValue(UIA_IsReadOnlyAttributeId).ok());
        field || place.and_then(|only_read: VARIANT| bool::try_from(&only_read).ok()) == Some(false)
    }
}

/// What has the keyboard, and what it is in, from the nearest.
fn around_the_keyboard(automation: &IUIAutomation) -> Vec<IUIAutomationElement> {
    let mut all = Vec::new();
    // SAFETY: every object is used on the thread it is of, and counted.
    unsafe {
        let Ok(walker) = automation.ControlViewWalker() else { return all };
        let mut next = automation.GetFocusedElement();
        while let Ok(element) = next
            && all.len() < PARENTS
        {
            next = walker.GetParentElement(&element);
            all.push(element);
        }
    }
    all
}

/// All the texts that are seen in the window `id`.
fn texts(automation: &IUIAutomation, id: isize) -> Result<Vec<IUIAutomationElement>> {
    // SAFETY: every object is used on the thread it is of, and counted.
    unsafe {
        let root = automation.ElementFromHandle(window(id))?;
        let all = root.FindAll(TreeScope_Subtree, &seen_with_text(automation)?)?;
        (0..all.Length()?.min(TEXTS)).map(|at| all.GetElement(at)).collect()
    }
}

fn has_the_keyboard(id: isize) -> bool {
    // SAFETY: it only tells which window it is.
    unsafe { GetForegroundWindow() == window(id) }
}

pub fn selected(automation: &IUIAutomation, id: isize) -> Option<Selected> {
    if has_the_keyboard(id) {
        let around = around_the_keyboard(automation);
        let first = around.first()?;
        if hides(first) {
            return None;
        }
        let mut cursor = None;
        for element in &around {
            let Some(range) = chosen(element) else { continue };
            let writes = writes(element, Some(&range));
            let text = read(&range, SELECTED);
            if !text.trim().is_empty() {
                return Some(Selected { text, before: String::new(), writes });
            }
            if writes && cursor.is_none() {
                cursor = Some(Selected { before: before(&range).unwrap_or_default(), writes, ..Selected::default() });
            }
        }
        return cursor.or_else(|| Some(Selected { writes: writes(first, None), ..Selected::default() }));
    }
    // The keyboard is in a window of the application's own: they write to it.
    texts(automation, id).ok()?.iter().filter(|element| !hides(element)).find_map(|element| {
        let range = chosen(element)?;
        let text = read(&range, SELECTED);
        let writes = writes(element, Some(&range));
        (!text.trim().is_empty()).then(|| Selected { text, before: String::new(), writes })
    })
}

/// What is written just before the cursor.
fn before(cursor: &IUIAutomationTextRange) -> Result<String> {
    // SAFETY: every object is used on the thread it is of, and counted.
    let before = unsafe {
        let before = cursor.Clone()?;
        before.MoveEndpointByUnit(TextPatternRangeEndpoint_Start, TextUnit_Character, -(BEFORE as i32))?;
        before
    };
    // A hidden mark counts for one.
    Ok(read(&before, BEFORE + 1))
}

/// Selects `text` again where it was just written in the window `id`, for it
/// to be written over. Whether that is what is selected then.
pub fn select(automation: &IUIAutomation, id: isize, text: &str) -> bool {
    let near = if has_the_keyboard(id) { around_the_keyboard(automation) } else { Vec::new() };
    let near = near.into_iter().map(|element| (chosen(&element), element));
    let far = texts(automation, id).unwrap_or_default().into_iter().map(|element| (None, element));
    // The place the cursor is at tells which it is, when there are several.
    near.chain(far).any(|(cursor, element)| {
        let found = find(&element, cursor.as_ref(), text).or_else(|| find(&element, None, text));
        let Some(found) = found.filter(|found| writes(&element, Some(found))) else { return false };
        // SAFETY: every object is used on the thread it is of, and counted.
        unsafe {
            if found.Select().is_err() {
                return false;
            }
            // Only the window in front gives the keyboard to one of its own.
            if has_the_keyboard(id) && !element.CurrentHasKeyboardFocus().is_ok_and(|has| has.as_bool()) {
                let _ = element.SetFocus();
            }
        }
        // It may take it in a little later.
        (0..5).any(|time| {
            std::thread::sleep(Duration::from_millis(20 * time));
            chosen(&element).is_some_and(|now| same_words(&read(&now, usize::MAX), text))
        })
    })
}

/// The last place in `element`, up to `cursor`, where `text` is.
fn find(
    element: &IUIAutomationElement,
    cursor: Option<&IUIAutomationTextRange>,
    text: &str,
) -> Option<IUIAutomationTextRange> {
    // A line is looked for at a time: each has its own way to end one.
    let mut lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
    let first = lines.next()?;
    let last = lines.next_back().unwrap_or(first);
    // SAFETY: every object is used on the thread it is of, and counted.
    unsafe {
        let within = text_of(element).ok()?.DocumentRange().ok()?;
        if let Some(cursor) = cursor {
            within.MoveEndpointByRange(TextPatternRangeEndpoint_End, cursor, TextPatternRangeEndpoint_End).ok()?;
        }
        let end = last_line(&within, last)?;
        within.MoveEndpointByRange(TextPatternRangeEndpoint_End, &end, TextPatternRangeEndpoint_End).ok()?;
        let found = last_line(&within, first)?;
        found.MoveEndpointByRange(TextPatternRangeEndpoint_End, &end, TextPatternRangeEndpoint_End).ok()?;
        same_words(&read(&found, usize::MAX), text).then_some(found)
    }
}

/// The last place in `within` where `line` is.
fn last_line(within: &IUIAutomationTextRange, line: &str) -> Option<IUIAutomationTextRange> {
    // SAFETY: every object is used on the thread it is of, and counted.
    unsafe {
        let found = within.FindText(&BSTR::from(line), true, false).ok()?;
        if same_words(&read(&found, usize::MAX), line) {
            return Some(found);
        }
        // Chrome is a letter too far for each paragraph before it.
        let all = read(within, usize::MAX);
        let ends = all[..all.rfind(line)?].matches('\n').count();
        let long = i32::try_from(line.chars().count()).ok()?;
        found.MoveEndpointByUnit(TextPatternRangeEndpoint_Start, TextUnit_Character, -i32::try_from(ends).ok()?).ok()?;
        found.MoveEndpointByRange(TextPatternRangeEndpoint_End, &found, TextPatternRangeEndpoint_Start).ok()?;
        found.MoveEndpointByUnit(TextPatternRangeEndpoint_End, TextUnit_Character, long).ok()?;
        same_words(&read(&found, usize::MAX), line).then_some(found)
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        machine::Machine as _,
        windows::Computer,
    };
    use std::time::Instant;

    /// Tells what is selected in each window of the desktop it runs on, and
    /// selects there what `ALOUD_SELECTS` has, between bars. To be run on a
    /// hidden desktop with pages and fields on it.
    #[test]
    #[ignore = "looks at the windows of the desktop it runs on"]
    fn what_is_selected_in_the_windows() {
        let machine = Computer::new();
        let wanted = std::env::var("ALOUD_SELECTS").unwrap_or_default();
        for frame in machine.frames() {
            let elements = machine.elements(frame.id, frame.area).len();
            let start = Instant::now();
            let selected = machine.selected(frame.id);
            println!("{:?}: {elements} elements, {selected:?} in {:?}", frame.title, start.elapsed());
            for text in wanted.split('|').filter(|text| !text.is_empty()) {
                let text = text.replace("\\n", "\n");
                let start = Instant::now();
                let found = machine.select(frame.id, &text);
                println!("   {text:?}: {found} in {:?}, then {:?}", start.elapsed(), machine.selected(frame.id));
            }
        }
    }
}
