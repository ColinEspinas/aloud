//! The application's icon by the clock of Windows, among the hidden ones
//! until the user takes it out, and in the menu bar of a Mac. It is where the
//! application is while none of its windows is opened: neither the taskbar
//! nor the Dock has it then.

#[cfg(windows)]
#[path = "icon/windows.rs"]
mod system;
#[cfg(target_os = "macos")]
#[path = "icon/macos.rs"]
mod system;

use crate::{
    home::Home,
    native,
    updating::Status,
    window::{self, Page},
};
use futures::{StreamExt as _, channel::mpsc::unbounded};
use gpui::{App, Entity};
use speech::Language;

/// What the user asks of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asked {
    Opens,
    /// The pill, which was put away.
    Pill,
    Settings,
    /// To start again, with the new version.
    Updates,
    Quits,
}

/// What its menu is made for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Says {
    language: Language,
    /// The pill is put away.
    hidden: bool,
    /// A new version is ready.
    ready: bool,
}

impl Says {
    fn of(home: &Home) -> Self {
        Self { language: home.language(), hidden: home.hidden, ready: matches!(home.update, Status::Ready(_)) }
    }

    /// Its menu, from the top: `None` is a line between two parts.
    fn menu(self) -> Vec<Option<(Asked, &'static str)>> {
        let l = self.language;
        let mut menu = vec![Some((Asked::Opens, l.pick("Open", "Ouvrir")))];
        if self.hidden {
            menu.push(Some((Asked::Pill, l.pick("Show the pill", "Montrer la pastille"))));
        }
        menu.push(Some((Asked::Settings, l.pick("Settings…", "Réglages…"))));
        menu.push(None);
        if self.ready {
            menu.push(Some((Asked::Updates, l.pick("Restart to update", "Redémarrer pour mettre à jour"))));
        }
        menu.push(Some((Asked::Quits, l.pick("Quit", "Quitter"))));
        menu
    }
}

/// Shows it for as long as the application runs.
pub fn show(home: &Entity<Home>, cx: &mut App) {
    let (asks, mut asked) = unbounded();
    let mut says = Says::of(home.read(cx));
    let Some(icon) = system::Icon::new(says, asks) else { return };
    let icon = std::rc::Rc::new(icon);
    let kept = icon.clone();
    cx.observe(home, move |home, cx| {
        let now = Says::of(home.read(cx));
        if now != says {
            says = now;
            kept.says(now);
        }
    })
    .detach();
    cx.on_app_quit(move |_| {
        // One that is left there stays until the pointer comes over it.
        icon.goes();
        async {}
    })
    .detach();
    let home = home.downgrade();
    cx.spawn(async move |cx| {
        while let Some(asked) = asked.next().await {
            let Some(home) = home.upgrade() else { break };
            log::info!("icon: {asked:?}");
            cx.update(|cx| match asked {
                Asked::Opens => window::open(&home, Page::Left, cx),
                Asked::Pill => home.update(cx, Home::come_back),
                Asked::Settings => window::open(&home, Page::Settings, cx),
                Asked::Updates => home.update(cx, Home::updates_now),
                Asked::Quits => native::ends("its icon", cx),
            });
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pill_and_a_new_version_are_only_offered_once_there_is_one() {
        let menu = |hidden, ready| Says { language: Language::French, hidden, ready }.menu();
        let asked = |hidden, ready| -> Vec<_> {
            menu(hidden, ready).into_iter().map(|line| line.map(|(asked, _)| asked)).collect()
        };
        let (first, last) = (Some(Asked::Opens), Some(Asked::Quits));
        assert_eq!(asked(false, false), [first, Some(Asked::Settings), None, last]);
        assert_eq!(asked(true, false), [first, Some(Asked::Pill), Some(Asked::Settings), None, last]);
        assert_eq!(asked(false, true), [first, Some(Asked::Settings), None, Some(Asked::Updates), last]);
    }
}
