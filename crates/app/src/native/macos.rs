//! On macOS.
//!
//! Places are in the points of the desktop, from the top left of the main
//! screen: a screen twice as sharp has as many, so that the scale of each is
//! one.

use super::{Key, Screen};
use gpui::Window;
use objc2::{MainThreadMarker, rc::Retained};
use objc2_app_kit::{
    NSColor, NSEvent, NSPopUpMenuWindowLevel, NSScreen, NSView, NSWindow, NSWindowAnimationBehavior,
    NSWindowCollectionBehavior, NSWindowStyleMask,
};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use screen::machine::{Area, Point};
use std::cell::RefCell;

/// A window of the application's own, by where it is in memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Native(usize);

thread_local! {
    /// The windows known by their place: they are kept, for it to stay
    /// theirs.
    static KNOWN: RefCell<Vec<Retained<NSWindow>>> = const { RefCell::new(Vec::new()) };
}

impl Native {
    pub fn of(window: &Window) -> Option<Self> {
        // GPUI has a method of that name for its own number of the window.
        let RawWindowHandle::AppKit(handle) =
            HasWindowHandle::window_handle(window).ok()?.as_raw()
        else {
            return None;
        };
        // SAFETY: the view lives as long as the window it was asked of, which
        // is only touched by the thread this is called on.
        let window = unsafe { handle.ns_view.cast::<NSView>().as_ref() }.window()?;
        let at = Retained::as_ptr(&window) as usize;
        KNOWN.with_borrow_mut(|known| {
            if !known.contains(&window) {
                known.push(window);
            }
        });
        Some(Self(at))
    }

    fn with<T>(self, act: impl FnOnce(&NSWindow) -> T) -> Option<T> {
        // Not borrowed while macOS tells GPUI of what is done.
        let window = KNOWN.with_borrow(|known| {
            known.iter().find(|window| Retained::as_ptr(window) as usize == self.0).cloned()
        });
        window.map(|window| act(&window))
    }

    /// Nothing but what it draws, over all the others and wherever the user
    /// goes: no frame, corners nor shadow of the system's, which would show
    /// the edges of a window that is mostly clear.
    pub fn float(self) {
        self.with(|window| {
            let first = window.firstResponder();
            window.setStyleMask(
                NSWindowStyleMask::Borderless
                    | NSWindowStyleMask::NonactivatingPanel
                    | NSWindowStyleMask::FullSizeContentView,
            );
            // It forgets who has the keyboard as its frame goes.
            window.makeFirstResponder(first.as_deref());
            window.setOpaque(false);
            window.setBackgroundColor(Some(&NSColor::clearColor()));
            window.setHasShadow(false);
            window.setMovable(false);
            window.setHidesOnDeactivate(false);
            window.setAnimationBehavior(NSWindowAnimationBehavior::None);
            // Above the menus, for one of them to be shown to the user.
            window.setLevel(NSPopUpMenuWindowLevel + 1);
            window.setCollectionBehavior(
                NSWindowCollectionBehavior::CanJoinAllSpaces
                    | NSWindowCollectionBehavior::FullScreenAuxiliary
                    | NSWindowCollectionBehavior::Stationary
                    | NSWindowCollectionBehavior::IgnoresCycle,
            );
        });
    }

    /// Whether the pointer goes through it, to what is under.
    pub fn passes(self, passes: bool) {
        self.with(|window| window.setIgnoresMouseEvents(passes));
    }

    /// Takes the keyboard, or gives it back to the window that had it: that
    /// one's application stays the active one all along.
    pub fn takes_keyboard(self, takes: bool) {
        self.with(|window| {
            if takes {
                window.makeKeyAndOrderFront(None);
            } else if window.isKeyWindow() {
                // Only a window that goes gives it back.
                window.orderOut(None);
                window.orderFrontRegardless();
            }
        });
    }

    pub fn show(self, shown: bool) {
        self.with(|window| {
            if shown {
                window.orderFrontRegardless();
            } else {
                window.orderOut(None);
            }
        });
    }

    /// Puts it there, over the others.
    pub fn place(self, area: Area) {
        let Some(tall) = tall() else { return };
        self.with(|window| {
            window.setFrame_display(turned(rect(area), tall), true);
        });
    }

    pub fn area(self) -> Option<Area> {
        let tall = tall()?;
        self.with(|window| area(turned(window.frame(), tall)))
    }
}

/// The height of the main screen.
fn tall() -> Option<f64> {
    let screens = NSScreen::screens(MainThreadMarker::new()?);
    Some(screens.iter().next()?.frame().size.height)
}

/// `rect` counted from the other end of the main screen, of that height:
/// windows are counted from its bottom, and all else from its top.
fn turned(mut rect: NSRect, tall: f64) -> NSRect {
    rect.origin.y = tall - rect.origin.y - rect.size.height;
    rect
}

fn rect(area: Area) -> NSRect {
    NSRect::new(
        NSPoint::new(f64::from(area.x), f64::from(area.y)),
        NSSize::new(f64::from(area.width), f64::from(area.height)),
    )
}

fn area(rect: NSRect) -> Area {
    let (left, top) = (rect.origin.x.round(), rect.origin.y.round());
    Area {
        x: left as i32,
        y: top as i32,
        width: ((rect.origin.x + rect.size.width).round() - left) as i32,
        height: ((rect.origin.y + rect.size.height).round() - top) as i32,
    }
}

pub fn pointer() -> Option<Point> {
    let at = NSEvent::mouseLocation();
    Some(Point {
        x: at.x.round() as i32,
        y: (tall()? - at.y).round() as i32,
    })
}

/// Whether the main button of the mouse is down.
pub fn pressing() -> bool {
    NSEvent::pressedMouseButtons() & 1 != 0
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGEventSourceKeyState(state: i32, key: u16) -> bool;
}

/// Whether `key` is down now.
pub fn is_down(key: Key) -> bool {
    /// What the keyboard itself says.
    const HARDWARE: i32 = 1;
    let key = match key {
        Key::Escape => 53,
        Key::Down => 125,
    };
    // SAFETY: it takes nothing of this program's.
    unsafe { CGEventSourceKeyState(HARDWARE, key) }
}

/// The screens, the main one first.
pub fn screens() -> Vec<Screen> {
    let Some((main, tall)) = MainThreadMarker::new().zip(tall()) else {
        return Vec::new();
    };
    NSScreen::screens(main)
        .iter()
        .map(|screen| Screen {
            whole: area(turned(screen.frame(), tall)),
            free: area(turned(screen.visibleFrame(), tall)),
            scale: 1.,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_is_the_same_once_turned_twice() {
        let place = Area { x: -200, y: 25, width: 420, height: 90 };
        let there = turned(rect(place), 982.);
        assert_eq!(there.origin.y, 982. - 25. - 90.);
        assert_eq!(area(turned(there, 982.)), place);
    }
}
