//! Where the window was left, how large, and on which page: kept in a small
//! file of its own, as nothing else needs it.

use super::Page;
use gpui::{Bounds, Pixels, Size, WindowBounds, point, px, size};
use serde_json::{Value, json};
use std::{fs, path::Path};

const FILE: &str = "window.json";
/// The size it has the first time.
const FIRST: Size<Pixels> = size(px(1060.), px(798.));
/// The least it can be made.
pub const LEAST: Size<Pixels> = size(px(480.), px(420.));

#[derive(Clone, Debug, PartialEq)]
pub struct Left {
    /// In the points of its screen.
    pub bounds: Bounds<Pixels>,
    /// The screen, by the name the system gives it from one start to another.
    pub screen: Option<String>,
    pub largest: bool,
    pub page: Page,
}

/// A screen there is: its name, all of it, and what of it is free.
pub struct Screen {
    pub name: Option<String>,
    pub all: Bounds<Pixels>,
    pub free: Bounds<Pixels>,
}

pub fn read(folder: &Path) -> Option<Left> {
    let kept: Value = serde_json::from_slice(&fs::read(folder.join(FILE)).ok()?).ok()?;
    let number = |name: &str| kept[name].as_f64().map(|value| px(value as f32));
    let page = match kept["page"].as_str() {
        Some("settings") => Page::Settings,
        Some(id) if !id.is_empty() => Page::Entry(id.into()),
        _ => Page::Left,
    };
    Some(Left {
        bounds: Bounds::new(
            point(number("x")?, number("y")?),
            size(number("wide")?, number("high")?),
        ),
        screen: kept["screen"].as_str().map(Into::into),
        largest: kept["largest"].as_bool().unwrap_or(false),
        page,
    })
}

pub fn write(folder: &Path, left: &Left) {
    // The pictures have no folder.
    if folder.as_os_str().is_empty() {
        return;
    }
    let Bounds { origin, size } = left.bounds;
    let kept = json!({
        "x": origin.x.as_f32(),
        "y": origin.y.as_f32(),
        "wide": size.width.as_f32(),
        "high": size.height.as_f32(),
        "screen": left.screen,
        "largest": left.largest,
        "page": match &left.page {
            Page::Settings => "settings",
            Page::Entry(id) => id,
            // Its number means nothing at the next start.
            Page::Left | Page::All | Page::UnderWay(_) => "",
        },
    });
    if let Err(error) = fs::write(folder.join(FILE), kept.to_string()) {
        log::warn!("window: where it is couldn't be kept: {error}");
    }
}

/// Which of `screens` it opens on, the first being the main one, and where.
/// A screen that is gone, or that became smaller, doesn't lose it.
pub fn opens(left: Option<&Left>, screens: &[Screen]) -> (Option<usize>, WindowBounds) {
    let named = left.and_then(|left| {
        let name = left.screen.as_ref()?;
        screens
            .iter()
            .position(|screen| screen.name.as_ref() == Some(name))
    });
    let at = named.or((!screens.is_empty()).then_some(0));
    let Some(screen) = at.map(|at| &screens[at]) else {
        return (
            None,
            WindowBounds::Windowed(Bounds::new(point(px(0.), px(0.)), FIRST)),
        );
    };
    let wanted = left.map_or(FIRST, |left| left.bounds.size);
    let size = wanted.min(&screen.free.size).max(&LEAST);
    let place = left
        .map(|left| Bounds::new(left.bounds.origin, size))
        // By its middle and its title, which is what it is taken by.
        .filter(|place| {
            named.is_some()
                && screen.all.contains(&place.center())
                && place.top() >= screen.all.top()
        })
        .unwrap_or_else(|| Bounds::centered_at(screen.free.center(), size));
    let bounds = if left.is_some_and(|left| left.largest) {
        WindowBounds::Maximized(place)
    } else {
        WindowBounds::Windowed(place)
    };
    (at, bounds)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(name: &str, x: f32, wide: f32, high: f32) -> Screen {
        let all = Bounds::new(point(px(x), px(0.)), size(px(wide), px(high)));
        Screen {
            name: Some(name.into()),
            all,
            free: Bounds::new(all.origin, size(px(wide), px(high - 48.))),
        }
    }

    fn left(x: f32, y: f32, screen: &str) -> Left {
        Left {
            bounds: Bounds::new(point(px(x), px(y)), size(px(900.), px(700.))),
            screen: Some(screen.into()),
            largest: false,
            page: Page::Settings,
        }
    }

    #[test]
    fn it_opens_where_it_was_left() {
        let screens = [
            screen("a", 0., 1920., 1080.),
            screen("b", 1920., 1280., 800.),
        ];
        let there = left(2100., 40., "b");
        assert_eq!(
            opens(Some(&there), &screens),
            (Some(1), WindowBounds::Windowed(there.bounds)),
        );
        let largest = Left {
            largest: true,
            ..there.clone()
        };
        assert_eq!(
            opens(Some(&largest), &screens).1,
            WindowBounds::Maximized(there.bounds)
        );
    }

    #[test]
    fn a_screen_that_is_gone_doesnt_take_it_away() {
        let screens = [screen("a", 0., 1920., 1080.)];
        let (at, bounds) = opens(Some(&left(2100., 40., "b")), &screens);
        let bounds = bounds.get_bounds();
        assert_eq!(at, Some(0));
        assert_eq!(bounds.size, size(px(900.), px(700.)), "it keeps its size");
        assert_eq!(bounds.center(), screens[0].free.center());
        // Smaller than it was, or its title above it: it is put back whole.
        let small = [screen("a", 0., 800., 600.)];
        let bounds = opens(Some(&left(100., 100., "a")), &small).1.get_bounds();
        assert!(bounds.size.width <= px(800.) && bounds.size.height <= px(552.));
        assert!(bounds.top() >= px(0.) && bounds.left() >= px(0.));
        let above = opens(Some(&left(100., -60., "a")), &screens).1.get_bounds();
        assert_eq!(above.center(), screens[0].free.center());
    }

    #[test]
    fn where_it_was_left_is_kept_and_a_broken_file_isnt_followed() {
        let folder = std::env::temp_dir().join(format!("aloud-window-{}", std::process::id()));
        fs::create_dir_all(&folder).expect("it is there");
        assert_eq!(read(&folder), None);
        for page in [
            Page::Settings,
            Page::Entry("20261223-114600".into()),
            Page::Left,
        ] {
            let there = Left {
                page,
                ..left(12., 34., "a")
            };
            write(&folder, &there);
            assert_eq!(read(&folder), Some(there));
        }
        // What was under way isn't at the next start.
        write(
            &folder,
            &Left {
                page: Page::UnderWay(3),
                ..left(0., 0., "a")
            },
        );
        assert_eq!(read(&folder).expect("it is there").page, Page::Left);
        fs::write(folder.join(FILE), r#"{"x": "here""#).expect("it is there");
        assert_eq!(read(&folder), None);
        fs::remove_dir_all(folder).expect("it is there");
    }
}
