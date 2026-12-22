//! What a Mac shows at the top of the screen while one of the application's
//! windows is the active one, and what its picture in the Dock does.

use crate::{home::Home, preferences, words};
use fndn::text_actions::{Copy, Cut, Paste, SelectAll};
use gpui::{App, Application, Entity, Global, KeyBinding, Menu, MenuItem, OsAction, actions};
use speech::Language;

actions!(aloud, [Settings, Quit]);

struct Here(Entity<Home>);

impl Global for Here {}

/// Has the application's picture in the Dock bring the pill back, once it was
/// put away.
pub fn bring_back(application: &Application) {
    application.on_reopen(|cx| {
        if let Some(home) = cx.try_global::<Here>().map(|here| here.0.clone()) {
            home.update(cx, |home, cx| {
                if home.hidden {
                    home.come_back(cx);
                }
            });
        }
    });
}

/// The menus, before the application is allowed to start: it can be left.
pub fn first(language: Language, cx: &mut App) {
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.bind_keys([
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-,", Settings, None),
    ]);
    show(language, false, cx);
}

/// Those of the application once it runs.
pub fn whole(home: &Entity<Home>, cx: &mut App) {
    cx.set_global(Here(home.clone()));
    let asked = home.clone();
    cx.on_action(move |_: &Settings, cx| preferences::open(&asked, cx));
    let mut language = home.read(cx).language();
    show(language, true, cx);
    cx.observe(home, move |home, cx| {
        let is = home.read(cx).language();
        if is != language {
            language = is;
            show(language, true, cx);
        }
    })
    .detach();
}

fn show(l: Language, runs: bool, cx: &mut App) {
    let mut own = Vec::new();
    if runs {
        own.push(MenuItem::action(l.pick("Settings…", "Réglages…"), Settings));
        own.push(MenuItem::separator());
    }
    own.push(MenuItem::action(
        format!("{} {}", l.pick("Quit", "Quitter"), words::NAME),
        Quit,
    ));
    cx.set_menus([
        Menu::new(words::NAME).items(own),
        Menu::new(l.pick("Edit", "Édition")).items([
            MenuItem::os_action(l.pick("Cut", "Couper"), Cut, OsAction::Cut),
            MenuItem::os_action(l.pick("Copy", "Copier"), Copy, OsAction::Copy),
            MenuItem::os_action(l.pick("Paste", "Coller"), Paste, OsAction::Paste),
            MenuItem::os_action(
                l.pick("Select All", "Tout sélectionner"),
                SelectAll,
                OsAction::SelectAll,
            ),
        ]),
    ]);
}
