//! What a Mac shows at the top of the screen while one of the application's
//! windows is the active one, and when its picture is in the Dock: only while
//! one of them is opened.

use crate::{home::Home, native, window::{self, Page}, words};
use fndn::text_actions::{Copy, Cut, Paste, SelectAll};
use gpui::{
    ActivationPolicy, App, Application, Entity, Global, KeyBinding, Menu, MenuItem, OsAction,
    WindowId, actions,
};
use speech::Language;

actions!(aloud, [Settings, Quit]);

struct Here(Entity<Home>);

impl Global for Here {}

/// The windows that have the application in the Dock.
#[derive(Default)]
struct Opened(Vec<WindowId>);

impl Global for Opened {}

/// A window is about to be opened: the application is in the Dock, and its
/// menus at the top of the screen.
pub fn opens(cx: &mut App) {
    cx.set_activation_policy(ActivationPolicy::Regular);
}

/// It is opened, or it couldn't be. The application leaves the Dock with the
/// last one.
pub fn opened(window: Option<WindowId>, cx: &mut App) {
    if !cx.has_global::<Opened>() {
        cx.on_window_closed(|cx, window| {
            cx.default_global::<Opened>().0.retain(|one| *one != window);
            leaves(cx);
        })
        .detach();
    }
    cx.default_global::<Opened>().0.extend(window);
    leaves(cx);
}

fn leaves(cx: &mut App) {
    if cx.default_global::<Opened>().0.is_empty() {
        cx.set_activation_policy(ActivationPolicy::Accessory);
    }
}

/// Has the application, started again from the Finder, bring the pill back
/// once it was put away, or give it the keyboard.
pub fn bring_back(application: &Application) {
    application.on_reopen(|cx| {
        if let Some(home) = cx.try_global::<Here>().map(|here| here.0.clone()) {
            home.update(cx, Home::is_called);
        }
    });
}

/// The menus, before the application is allowed to start: it can be left.
pub fn first(language: Language, cx: &mut App) {
    cx.on_action(|_: &Quit, cx| native::ends("the menu or its keys", cx));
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
    cx.on_action(move |_: &Settings, cx| window::open(&asked, Page::Settings, cx));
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
