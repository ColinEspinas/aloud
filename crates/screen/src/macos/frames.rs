//! The windows of the other applications.

use super::{
    area,
    elements::{self, Node},
    is_ours, on_main, place,
};
use crate::{
    access::{self, Need},
    machine::{Area, Done, Frame, Handling, Point, Stacked, Trouble},
};
use objc2_app_kit::{
    NSApplicationActivationOptions, NSApplicationActivationPolicy, NSRunningApplication, NSScreen,
    NSWorkspace,
};
use objc2_core_foundation::{
    CFArray, CFDictionary, CFNumber, CFRetained, CFString, CFType, CGRect,
};
use objc2_core_graphics::{
    CGRectMakeWithDictionaryRepresentation, CGWindowListCopyWindowInfo, CGWindowListOption,
    kCGWindowAlpha, kCGWindowBounds, kCGWindowLayer, kCGWindowName, kCGWindowNumber,
    kCGWindowOwnerName, kCGWindowOwnerPID,
};
use std::{
    sync::{Mutex, PoisonError},
    thread::sleep,
    time::{Duration, Instant},
};

/// How long an application is given to come to the front.
const COMES: Duration = Duration::from_millis(700);
/// How long the windows put away are known for: each application is asked
/// for its own.
const FRESH: Duration = Duration::from_secs(3);
/// The same of the titles that their applications tell.
const TITLED: Duration = Duration::from_millis(500);
/// How long they are all asked for, the front first.
const ASKS: Duration = Duration::from_millis(250);

/// A window, as the system that draws them knows it.
pub struct Seen {
    pub id: u32,
    pub process: i32,
    /// 0 for the windows of applications. Menus and bars are above.
    pub layer: i64,
    pub program: String,
    title: String,
    pub area: Area,
    clear: bool,
    solid: bool,
}

fn told(of: &CFDictionary<CFString, CFType>, key: &CFString) -> Option<CFRetained<CFType>> {
    of.get(key)
}

fn number(of: &CFDictionary<CFString, CFType>, key: &CFString) -> Option<f64> {
    told(of, key)?.downcast_ref::<CFNumber>()?.as_f64()
}

fn words(of: &CFDictionary<CFString, CFType>, key: &CFString) -> String {
    told(of, key)
        .and_then(|told| Some(told.downcast_ref::<CFString>()?.to_string()))
        .unwrap_or_default()
}

fn list(which: CGWindowListOption, about: u32) -> Vec<Seen> {
    let Some(all) = CGWindowListCopyWindowInfo(which, about) else {
        return Vec::new();
    };
    // SAFETY: macOS gives a list of dictionaries, whose keys are texts.
    let all = unsafe {
        CFRetained::cast_unchecked::<CFArray<CFDictionary<CFString, CFType>>>(all)
    };
    all.iter()
        .filter_map(|one| {
            // SAFETY: the names of the keys are macOS's own, and the place is
            // written to during the call only.
            unsafe {
                let mut rect = CGRect::default();
                let bounds = told(&one, kCGWindowBounds)?;
                let bounds = bounds.downcast_ref::<CFDictionary>()?;
                CGRectMakeWithDictionaryRepresentation(Some(bounds), &mut rect).then_some(())?;
                Some(Seen {
                    id: number(&one, kCGWindowNumber)? as u32,
                    process: number(&one, kCGWindowOwnerPID)? as i32,
                    layer: number(&one, kCGWindowLayer)? as i64,
                    program: words(&one, kCGWindowOwnerName),
                    title: words(&one, kCGWindowName).trim().to_string(),
                    area: area(rect),
                    clear: number(&one, kCGWindowAlpha).is_some_and(|alpha| alpha < 0.05),
                    solid: number(&one, kCGWindowAlpha).is_some_and(|alpha| alpha > 0.99),
                })
            }
        })
        .collect()
}

/// What is on the screen, from the front to the back.
fn shown() -> Vec<Seen> {
    list(
        CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements,
        0,
    )
}

/// The windows of the others on the screen, from the front to the back.
fn every() -> Vec<Seen> {
    let mut all = shown();
    all.retain(|seen| !is_ours(seen.process) && !seen.clear);
    all
}

/// The same, with their titles: macOS only gives them to who may see the
/// screen. Else their applications are asked, when they may be.
fn titled() -> Vec<Seen> {
    static KNOWN: Mutex<Vec<(u32, Instant, String)>> = Mutex::new(Vec::new());
    let mut all = every();
    if access::has(Need::Screen) || !access::has(Need::Acting) {
        return all;
    }
    let mut known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    known.retain(|one| all.iter().any(|seen| seen.id == one.0));
    let until = Instant::now() + ASKS;
    let mut asked: Vec<i32> = Vec::new();
    for seen in all.iter().filter(|seen| seen.layer == 0) {
        let is_fresh = known.iter().any(|one| one.0 == seen.id && one.1.elapsed() < TITLED);
        if is_fresh || asked.contains(&seen.process) {
            continue;
        }
        if Instant::now() > until {
            break;
        }
        asked.push(seen.process);
        let app = Node::app(seen.process);
        app.patience(0.08);
        for window in app.nodes("AXWindows") {
            if let Some(id) = window.window() {
                known.retain(|one| one.0 != id);
                known.push((id, Instant::now(), window.words("AXTitle").trim().to_string()));
            }
        }
    }
    for seen in all.iter_mut().filter(|seen| seen.layer == 0) {
        // One whose application says nothing goes by its name: what the user
        // keeps private is known by it too.
        let title = known.iter().find(|one| one.0 == seen.id).map(|one| one.2.clone());
        seen.title = title.unwrap_or_else(|| seen.program.clone());
    }
    all
}

/// All that is on the desktop, from the front to the back.
pub fn stack() -> Vec<Stacked> {
    let screens = super::capture::displays();
    let whole = |area: Area| {
        screens.iter().any(|screen| area.width >= screen.area.width && area.height >= screen.area.height)
    };
    titled()
        .into_iter()
        .map(|seen| Stacked {
            of: seen.id as isize,
            process: seen.process.cast_unsigned(),
            // Menus and bars are clear at places.
            solid: seen.layer == 0 && seen.solid,
            // All the windows at once are shown by the Dock.
            previews: seen.program == "Dock" && seen.layer > 0 && whole(seen.area),
            frame: Frame {
                id: seen.id as isize,
                title: seen.title,
                program: seen.program,
                area: seen.area,
                minimised: false,
            },
        })
        .collect()
}

/// Where the application's own windows are.
pub fn ours() -> Vec<Area> {
    let mut all = shown();
    all.retain(|seen| is_ours(seen.process));
    all.into_iter().map(|seen| seen.area).collect()
}

/// The window of this number, wherever it is: one in the Dock is only told
/// of among them all.
pub fn known(id: isize) -> Option<Seen> {
    let id = u32::try_from(id).ok()?;
    let there = list(CGWindowListOption::OptionIncludingWindow, id);
    there
        .into_iter()
        .find(|seen| seen.id == id)
        .or_else(|| list(CGWindowListOption::OptionAll, 0).into_iter().find(|seen| seen.id == id))
}

/// The window of this number, as the agent is told of it.
pub fn one(id: isize) -> Option<Frame> {
    let seen = known(id)?;
    Some(Frame {
        id,
        title: if seen.title.is_empty() { seen.program.clone() } else { seen.title },
        program: seen.program,
        area: seen.area,
        minimised: false,
    })
}

/// The window of the application `process` that is over its others.
pub fn first_of(process: i32) -> Option<isize> {
    every()
        .into_iter()
        .find(|seen| seen.layer == 0 && seen.process == process)
        .map(|seen| seen.id as isize)
}

/// The one a press at `at` would reach. The Dock and the like have windows
/// over the whole screen that let the presses through.
pub fn under(at: Point) -> Option<Seen> {
    let screens = super::capture::displays();
    every().into_iter().find(|seen| {
        seen.area.has(at)
            && (seen.layer == 0
                || !screens.iter().any(|screen| {
                    seen.area.width >= screen.area.width && seen.area.height >= screen.area.height
                }))
    })
}

/// The application whose menus are at the top of the screen.
fn front_app() -> Option<(i32, String)> {
    let app = NSWorkspace::sharedWorkspace().frontmostApplication()?;
    let name = app.localizedName().map(|name| name.to_string()).unwrap_or_default();
    Some((app.processIdentifier(), name))
}

pub fn front_process() -> Option<i32> {
    front_app().map(|(process, _)| process).filter(|process| !is_ours(*process))
}

/// An application in front with no window is acted in too, with its menus and
/// its keys: it is given as a window as large as the screen, by a number no
/// window has.
fn bare(process: i32) -> isize {
    -(process as isize)
}

/// The process the window `id` is of.
pub fn process_of(id: isize) -> Option<i32> {
    if id < 0 {
        return i32::try_from(-id).ok();
    }
    known(id).map(|seen| seen.process)
}

pub fn all() -> Vec<Frame> {
    let front = front_app().filter(|(process, _)| !is_ours(*process));
    let front_id = front.as_ref().map(|(process, _)| *process);
    let mut found: Vec<Seen> = titled()
        .into_iter()
        .filter(|seen| {
            seen.layer == 0
                && seen.area.width >= 60
                && seen.area.height >= 40
                // Without the leave to see the screen, no title is told.
                && (!seen.title.is_empty()
                    || Some(seen.process) == front_id
                    || !access::has(Need::Screen))
        })
        .collect();
    found.sort_by_key(|seen| Some(seen.process) != front_id);
    let mut frames: Vec<Frame> = Vec::new();
    if let Some((process, name)) = &front
        && found.first().is_none_or(|first| first.process != *process)
    {
        frames.push(Frame {
            id: bare(*process),
            title: if name == "Finder" { "Desktop".into() } else { name.clone() },
            program: name.clone(),
            area: super::capture::displays().first().map(|main| main.area).unwrap_or_default(),
            minimised: false,
        });
    }
    frames.extend(found.into_iter().map(|seen| Frame {
        id: seen.id as isize,
        title: if seen.title.is_empty() { seen.program.clone() } else { seen.title },
        program: seen.program,
        area: seen.area,
        minimised: false,
    }));
    frames.extend(put_away());
    frames
}

/// The windows in the Dock.
fn put_away() -> Vec<Frame> {
    static KNOWN: Mutex<Option<(Instant, Vec<Frame>)>> = Mutex::new(None);
    if !access::has(Need::Acting) {
        return Vec::new();
    }
    let mut known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((when, frames)) = &*known
        && when.elapsed() < FRESH
    {
        return frames.clone();
    }
    let until = Instant::now() + Duration::from_millis(250);
    let mut frames = Vec::new();
    for app in NSWorkspace::sharedWorkspace().runningApplications().iter() {
        if Instant::now() > until {
            break;
        }
        let process = app.processIdentifier();
        if app.activationPolicy() != NSApplicationActivationPolicy::Regular || is_ours(process) {
            continue;
        }
        let program = app.localizedName().map(|name| name.to_string()).unwrap_or_default();
        let app = Node::app(process);
        app.patience(0.08);
        for window in app.nodes("AXWindows") {
            if window.is("AXMinimized")
                && let Some(id) = window.window()
            {
                frames.push(Frame {
                    id: id as isize,
                    title: window.words("AXTitle"),
                    program: program.clone(),
                    area: window.area().unwrap_or_default(),
                    minimised: true,
                });
            }
        }
    }
    *known = Some((Instant::now(), frames.clone()));
    frames
}

/// The window `id`, as its application tells of it.
pub fn node(id: isize) -> Option<(Node, Node)> {
    let seen = known(id)?;
    let app = Node::app(seen.process);
    let windows = app.nodes("AXWindows");
    let at = windows
        .iter()
        .position(|window| window.window() == Some(seen.id))
        // One that doesn't say its number is known by its place.
        .or_else(|| windows.iter().position(|window| window.area() == Some(seen.area)));
    let window = match at {
        Some(at) => windows.into_iter().nth(at)?,
        // Those of another space aren't told of, but for the one in use.
        None => app
            .nodes("AXFocusedWindow")
            .into_iter()
            .find(|window| window.window() == Some(seen.id))?,
    };
    Some((app, window))
}

/// Brings the application `process` in front, and its window `id` when it is
/// one: whether they came.
pub fn bring(process: i32, id: Option<isize>) -> bool {
    let there = || {
        front_process() == Some(process)
            && id.is_none_or(|id| {
                every()
                    .iter()
                    .find(|seen| seen.layer == 0 && seen.process == process)
                    .is_some_and(|seen| seen.id as isize == id)
            })
    };
    if there() {
        return true;
    }
    let window = id.and_then(node).map(|(_, window)| window);
    let app = Node::app(process);
    for _ in 0..2 {
        if let Some(window) = &window {
            if window.is("AXMinimized") {
                window.set("AXMinimized", false);
            }
            window.set("AXMain", true);
            window.act("AXRaise");
        }
        // macOS may refuse it to an application the user isn't in: it is
        // asked both ways.
        app.set("AXFrontmost", true);
        if let Some(app) = NSRunningApplication::runningApplicationWithProcessIdentifier(process) {
            if app.isHidden() {
                app.unhide();
            }
            app.activateWithOptions(NSApplicationActivationOptions::empty());
        }
        let until = Instant::now() + COMES / 2;
        while Instant::now() < until {
            if there() {
                return true;
            }
            sleep(Duration::from_millis(15));
        }
    }
    false
}

pub fn handle(id: isize, handling: Handling) -> Done {
    elements::allowed()?;
    crate::behind::brings_up();
    if id < 0 {
        return if handling == Handling::Front && process_of(id).is_some_and(|app| bring(app, None)) {
            Ok(())
        } else {
            Err(Trouble("That application has no window open.".into()))
        };
    }
    let process = process_of(id).ok_or_else(|| Trouble("That window is closed already.".into()))?;
    if handling == Handling::Front {
        return if bring(process, Some(id)) {
            Ok(())
        } else {
            Err(Trouble("macOS kept that window behind the others.".into()))
        };
    }
    let (_, window) =
        node(id).ok_or_else(|| Trouble("That window's application doesn't answer.".into()))?;
    let done = match handling {
        Handling::Front => true,
        Handling::Minimise => window.set("AXMinimized", true),
        Handling::Maximise => {
            bring(process, Some(id));
            fill(&window)
        }
        Handling::Restore => {
            window.is("AXMinimized") && window.set("AXMinimized", false)
                || window.is("AXFullScreen") && window.set("AXFullScreen", false)
                || bring(process, Some(id))
        }
        Handling::Close => window
            .nodes("AXCloseButton")
            .first()
            .is_some_and(|cross| cross.act("AXPress")),
    };
    if done {
        Ok(())
    } else {
        Err(Trouble("That window doesn't let it be done.".into()))
    }
}

/// Has `window` take what the menus and the Dock leave of its screen.
fn fill(window: &Node) -> bool {
    let Some(is) = window.area() else { return false };
    let free = on_main(move |main| {
        let screens = NSScreen::screens(main);
        // They are counted from the bottom of the main one.
        let tall = screens.iter().next().map(|main| main.frame().size.height)?;
        let all: Vec<Area> = screens
            .iter()
            .map(|screen| {
                let mut free = screen.visibleFrame();
                free.origin.y = tall - free.origin.y - free.size.height;
                area(free)
            })
            .collect();
        all.iter().copied().find(|free| free.has(is.middle())).or(all.first().copied())
    });
    let Some(Some(free)) = free else { return false };
    let at = place(Point { x: free.x, y: free.y });
    window.moves(at)
        && window.sizes(f64::from(free.width), f64::from(free.height))
        // From another screen, the size may only fit once it is there.
        && window.moves(at)
}

pub fn give_way() {
    let ours = front_app().is_none_or(|(process, _)| is_ours(process));
    if !ours {
        return;
    }
    if let Some(next) = every().into_iter().find(|seen| seen.layer == 0) {
        bring(next.process, Some(next.id as isize));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_application_without_a_window_has_a_number_of_its_own() {
        assert_eq!(process_of(bare(321)), Some(321));
        assert!(bare(321) < 0);
    }
}
