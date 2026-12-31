//! Who said it, in notes that are over: a press on a name changes it wherever
//! it is in them. It is a word: it can be changed long after the voice itself
//! is forgotten.

use super::{Before, Line, Read, field::{self, boxed}};
use conversation::{Command, notes::By};
use fndn::{ActiveTheme as _, Button, ButtonSize, Popover, TextField, focus, tokens};
use gpui::{
    AnyElement, AppContext as _, Context, ElementId, Entity, FocusHandle, Focusable as _,
    InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _, Role, Styled as _,
    StatefulInteractiveElement as _, Window, div, point, prelude::FluentBuilder as _, px,
};
use speech::Language;

/// The panel, and where it is under the name.
const WIDE: f32 = 236.;
const UNDER: (f32, f32) = (-10., 25.);
/// How many names are offered: past them, it is quicker to write it.
const OFFERED: usize = 3;

/// A name that is being changed, or was last.
pub(super) struct Naming {
    /// The line it was pressed on, and who it says.
    at: usize,
    from: By,
    field: Entity<TextField>,
    /// What the keys go around in.
    keys: FocusHandle,
    open: bool,
}

/// Who was meant by what was written.
fn typed(text: &str, l: Language) -> Option<By> {
    let text = text.trim();
    let is_you = text.to_lowercase() == By::You.shown(l).to_lowercase();
    (!text.is_empty()).then(|| if is_you { By::You } else { By::Named(text.into()) })
}

/// Who else `from` may be: those who were there, then those who are `known`.
fn others(there: &[Line], known: impl Iterator<Item = String>, from: &By) -> Vec<String> {
    let there = there.iter().filter_map(|line| match line.by.as_ref()? {
        By::Named(name) | By::Maybe(name) => Some(name.clone()),
        _ => None,
    });
    let mut names: Vec<String> = Vec::new();
    for name in there.chain(known) {
        if names.len() < OFFERED && !from.is_called(&name) && !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

impl Before {
    /// Who said the line `at` is asked, in a panel under their name.
    pub(super) fn asks_who(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Read::Here(here) = &self.read else { return };
        let Some(from) = here.said.get(at).and_then(|line| line.by.clone()) else { return };
        let l = self.home.read(cx).language();
        let field = cx.new(|cx| {
            let mut field = TextField::new(window, cx).placeholder(l.pick("Name", "Nom"));
            if let By::Named(name) | By::Maybe(name) = &from {
                field.set_text(name.clone(), cx);
                field.select_all(cx);
            }
            field
        });
        window.focus(&field.focus_handle(cx), cx);
        self.naming = Some(Naming { at, from, field, keys: cx.focus_handle(), open: true });
        cx.notify();
    }

    /// The panel has the keys.
    pub fn is_naming(&self) -> bool {
        self.naming.as_ref().is_some_and(|naming| naming.open)
    }

    #[cfg(feature = "pictures")]
    pub fn takes_keys(&self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.keys, cx);
    }

    #[cfg(feature = "pictures")]
    pub fn types_name(&self, name: &str, cx: &mut gpui::App) {
        if let Some(naming) = &self.naming {
            naming.field.update(cx, |field, cx| field.set_text(name.to_string(), cx));
        }
    }

    /// Whoever it was is `to`, or someone else with none: everywhere in these
    /// notes.
    fn was(&mut self, to: Option<By>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(naming) = &self.naming {
            let names = Command::Names(self.id.clone(), naming.from.clone(), to);
            self.home.read(cx).tell(names);
        }
        self.asks_no_more(window, cx);
    }

    /// What was written is the name. With `only_new`, not when it is as it was:
    /// they went elsewhere, and said nothing of it.
    fn is_written(&mut self, only_new: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(naming) = self.naming.as_ref().filter(|naming| naming.open) else { return };
        let to = typed(naming.field.read(cx).text(), self.home.read(cx).language());
        let same = |to: &By| matches!(to, By::Named(name) if naming.from.is_called(name));
        match to.filter(|to| !only_new || !same(to)) {
            Some(to) => self.was(Some(to), window, cx),
            None => self.asks_no_more(window, cx),
        }
    }

    fn asks_no_more(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(naming) = &mut self.naming else { return };
        naming.open = false;
        if naming.keys.contains_focused(window, cx) {
            window.focus(&self.keys, cx);
        }
        cx.notify();
    }

    /// `name`, that a press changes, with the panel when it was pressed.
    pub(super) fn pressed_name(
        &self,
        at: usize,
        line: &Line,
        name: AnyElement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors();
        let (l, this) = (self.home.read(cx).language(), cx.entity().downgrade());
        let naming = self.naming.as_ref().filter(|naming| naming.at == at);
        let open = naming.is_some_and(|naming| naming.open);
        let id = ElementId::NamedInteger("who".into(), at as u64);
        let button = div()
            .id(id.clone())
            .role(Role::Button)
            .aria_label(line.who.clone())
            .aria_description(l.pick("Press to say who it was", "Appuyez pour dire qui c'était"));
        // With the keys, one of their lines is enough: each would be a stop on
        // the way to what is under them.
        let button = if line.first {
            focus::pressable(button, &id, tokens::RADIUS_CHIP, window, cx)
        } else {
            button
        };
        let button = focus::read(button, move |window, cx| {
            let _ = this.update(cx, |this, cx| this.asks_who(at, window, cx));
        })
        // Its room to be pressed isn't seen before it is.
        .mx(px(-6.))
        .px(px(6.))
        .rounded(px(tokens::RADIUS_CHIP))
        .cursor_pointer()
        .when(open, |name| name.bg(colors.hover))
        .hover(|name| name.bg(colors.hover))
        .on_click(cx.listener(move |this, _, window, cx| this.asks_who(at, window, cx)))
        .child(name);
        div()
            .relative()
            .flex()
            .max_w_full()
            .child(button)
            .children(naming.map(|naming| self.panel(naming, l, window, cx)))
            .into_any_element()
    }

    fn panel(&self, naming: &Naming, l: Language, window: &mut Window, cx: &mut Context<Self>) -> Popover {
        let ink = cx.theme().colors().ink_3;
        let left = cx.entity().downgrade();
        let known = &self.home.read(cx).shown.knows.people;
        let known: Vec<String> = known.iter().filter_map(|one| one.name.clone()).collect();
        let there = if let Read::Here(here) = &self.read { &here.said[..] } else { &[] };
        let mut offered: Vec<Button> = others(there, known.into_iter(), &naming.from)
            .into_iter()
            .enumerate()
            .map(|(number, name)| {
                let to = By::Named(name.clone());
                Button::new(("offered", number)).label(name).size(ButtonSize::Xs).on_click(
                    cx.listener(move |this, _, window, cx| this.was(Some(to.clone()), window, cx)),
                )
            })
            .collect();
        if matches!(naming.from, By::Named(_) | By::Maybe(_)) {
            let nobody = Button::new("someone-else")
                .label(l.pick("Someone else", "Quelqu'un d'autre"))
                .size(ButtonSize::Xs)
                .on_click(cx.listener(|this, _, window, cx| this.was(None, window, cx)));
            offered.push(nobody);
        }
        let name = l.pick("Who it was", "Qui c'était");
        let field = boxed("name", &naming.field, name, field::Kind::Small, [None, None], window, cx);
        let keys = naming.keys.clone();
        Popover::new("naming", naming.open)
            .offset(point(px(UNDER.0), px(UNDER.1)))
            .width(px(WIDE))
            .on_dismiss(move |window, cx| {
                let _ = left.update(cx, |this, cx| this.is_written(true, window, cx));
            })
            .child(
                div()
                    .id("naming-panel")
                    .role(Role::Group)
                    .aria_label(name)
                    .track_focus(&naming.keys)
                    .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                        let writes = this.naming.as_ref().is_some_and(|naming| {
                            naming.field.focus_handle(cx).is_focused(window)
                        });
                        if let Some(forward) = focus::tabbed(event) {
                            focus::cycle(&keys, forward, window, cx);
                        } else if event.keystroke.key == "escape" {
                            this.asks_no_more(window, cx);
                        } else if event.keystroke.key == "enter" && writes {
                            this.is_written(false, window, cx);
                        } else {
                            return;
                        }
                        cx.stop_propagation();
                    }))
                    .flex()
                    .flex_col()
                    .gap(px(tokens::SPACE_2))
                    .child(field)
                    .when(!offered.is_empty(), |panel| {
                        panel.child(
                            div()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap(px(6.))
                                .child(div().text_color(ink).child(l.pick("Or", "Ou")))
                                .children(offered),
                        )
                    }),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use conversation::library::{Said, Who};
    use std::time::SystemTime;

    #[test]
    fn what_is_written_is_a_name_or_the_user_and_nothing_is_nobody() {
        let named = |name: &str| Some(By::Named(name.into()));
        assert_eq!(typed(" Nora ", Language::English), named("Nora"));
        assert_eq!((typed("you", Language::English), typed("Vous", Language::French)), (Some(By::You), Some(By::You)));
        assert_eq!(typed("  ", Language::French), None);
    }

    #[test]
    fn those_who_were_there_are_offered_first_and_never_who_it_is_already() {
        let line = |who: &str| {
            let said = Said { at: SystemTime::now(), who: Who::Other(who.into()), text: "Yes.".into() };
            Line::new(&said, Language::English)
        };
        let there = ["Lina", "Tom?", "Voice 3", "Others", "Tom?", "Lina"].map(line);
        let known = || ["Nora", "Lina", "Milo", "Ada"].map(String::from).into_iter();
        assert_eq!(others(&there, known(), &By::Voice(3)), ["Lina", "Tom", "Nora"]);
        assert_eq!(others(&there, known(), &By::Maybe("Tom".into())), ["Lina", "Nora", "Milo"]);
        assert!(others(&there[2..4], [].into_iter(), &By::Voice(3)).is_empty());
    }
}
