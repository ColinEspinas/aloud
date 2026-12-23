//! What opens over the settings: what it remembers of the user, and the
//! agent with what it offers.

use crate::{
    home::Home,
    window::field::{self, boxed},
};
use agents::AgentKind;
use conversation::{Command, Settings, remembers::is_secret};
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, Dialog, EmptyState, EmptyStateSize,
    IconName, Select, TextField, tokens,
};
use gpui::{
    AnyElement, AppContext as _, Context, Entity, Focusable as _, InteractiveElement as _,
    IntoElement, KeyDownEvent, ParentElement as _, Render, Role, ScrollHandle, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div, prelude::FluentBuilder as _, px,
};
use speech::Language;

/// The most room the lines take before they scroll.
const TALL: f32 = 320.;
/// The width of what is chosen.
const PICK: f32 = 220.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    Agent,
    Remembers,
}

/// A line of what it remembers, while it is looked at.
struct Line {
    was: String,
    field: Entity<TextField>,
}

pub struct Dialogs {
    home: Entity<Home>,
    lines: Vec<Line>,
    /// The fields are made as they are drawn: one needs the window.
    reads: bool,
    open: Option<Which>,
    scroll: ScrollHandle,
}

impl Dialogs {
    pub fn new(home: Entity<Home>, cx: &mut Context<Self>) -> Self {
        cx.observe(&home, |_, _, cx| cx.notify()).detach();
        Self {
            home,
            lines: Vec::new(),
            reads: false,
            open: None,
            scroll: ScrollHandle::new(),
        }
    }

    pub fn opens(&mut self, which: Which, cx: &mut Context<Self>) {
        self.reads = which == Which::Remembers;
        self.open = Some(which);
        cx.notify();
    }

    #[cfg(feature = "pictures")]
    pub fn still(&mut self, which: Option<Which>, cx: &mut Context<Self>) {
        match which {
            Some(which) => self.opens(which, cx),
            None => self.closes(cx),
        }
    }

    fn closes(&mut self, cx: &mut Context<Self>) {
        self.keeps(cx);
        self.open = None;
        cx.notify();
    }

    /// Writes over a line, as the user would.
    #[cfg(feature = "pictures")]
    pub fn writes(&mut self, at: usize, words: &str, cx: &mut Context<Self>) {
        if let Some(line) = self.lines.get(at) {
            line.field
                .update(cx, |field, cx| field.set_text(words.to_string(), cx));
        }
    }

    /// Keeps the lines as they are written: one that is empty is forgotten.
    fn keeps(&mut self, cx: &mut Context<Self>) {
        let written = |line: &Line| line.field.read(cx).text().trim().to_string();
        let changes: Vec<(String, String)> = self
            .lines
            .iter()
            .map(|line| (line.was.clone(), written(line)))
            .filter(|(was, is)| was != is)
            .collect();
        for line in &mut self.lines {
            let is = written(line);
            if !is_secret(&is) {
                line.was = is;
            }
        }
        self.lines.retain(|line| !line.was.is_empty());
        self.puts(&changes, cx);
    }

    /// Has each line that was the first be the second.
    fn puts(&self, changes: &[(String, String)], cx: &Context<Self>) {
        let home = self.home.read(cx);
        let lines = corrected(&home.shown.remembers, changes);
        if home.shown.remembers[..] != *lines {
            home.tell(Command::Remembers(lines));
        }
    }

    fn forgets(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        if at >= self.lines.len() {
            return;
        }
        let line = self.lines.remove(at);
        self.puts(&[(line.was, String::new())], cx);
        // The keys stay in the list.
        if let Some(next) = self.lines.get(at.min(self.lines.len().saturating_sub(1))) {
            window.focus(&next.field.focus_handle(cx), cx);
        }
        cx.notify();
    }

    fn has_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.reads) {
            return;
        }
        let lines = self.home.read(cx).shown.remembers.clone();
        self.lines = lines
            .iter()
            .map(|line| Line {
                was: line.clone(),
                field: cx.new(|cx| {
                    let mut field = TextField::new(window, cx);
                    field.set_text(line.clone(), cx);
                    field.show_start(cx);
                    field
                }),
            })
            .collect();
        // One that can't be kept says so as it is written.
        for line in &self.lines {
            cx.observe(&line.field, |_, _, cx| cx.notify()).detach();
        }
    }

    fn remembered(
        &mut self,
        l: Language,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.has_fields(window, cx);
        if self.lines.is_empty() {
            return div()
                .pb(px(tokens::SPACE_4))
                .child(
                    EmptyState::new(l.pick("Nothing yet", "Rien encore"))
                        .hint(l.pick(
                            "Say “remember that I use Firefox”, and it is written here.",
                            "Dites « retenez que j'utilise Firefox », et c'est écrit ici.",
                        ))
                        .size(EmptyStateSize::Block),
                )
                .into_any_element();
        }
        let name = l.pick("What it remembers", "Ce dont Aloud se souvient");
        let fields: Vec<_> = self.lines.iter().map(|line| line.field.clone()).collect();
        let rows = fields.iter().enumerate().map(|(at, line)| {
            line.update(cx, |line, cx| line.set_placeholder(name, cx));
            let secret = is_secret(line.read(cx).text()).then(|| {
                let why = l.pick(
                    "A password or a code isn't kept.",
                    "Un mot de passe ou un code n'est pas gardé.",
                );
                div()
                    .id(("secret", at))
                    .role(Role::Alert)
                    .aria_label(why)
                    .px(px(tokens::SPACE_2))
                    .text_size(px(tokens::TEXT_XS))
                    .line_height(px(17.))
                    .text_color(cx.theme().colors().red)
                    .child(why)
            });
            let forget = Button::new(("forget", at))
                .icon(IconName::X)
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Sm)
                .muted()
                .tooltip(l.pick("Forget", "Oublier"), None::<SharedString>)
                .on_click(cx.listener(move |this, _, window, cx| this.forgets(at, window, cx)));
            let row = div()
                .flex()
                .items_center()
                .gap(px(tokens::SPACE_1))
                .child(div().flex_1().min_w_0().child(boxed(
                    ("remembers", at),
                    line,
                    name,
                    field::Kind::Small,
                    [None, None],
                    window,
                    cx,
                )))
                .child(forget);
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(row)
                .children(secret)
        });
        let rows: Vec<_> = rows.collect();
        let list = div()
            .id("remembers-lines")
            .max_h(px(TALL))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .flex()
            .flex_col()
            .gap(px(6.))
            // The ring of a field reaches past it.
            .p(px(4.))
            .children(rows);
        div()
            .mx(px(-4.))
            .pb(px(tokens::SPACE_3))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "enter" {
                    this.keeps(cx);
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .child(fndn::ScrollArea::element("remembers-area", list).tracking(&self.scroll))
            .into_any_element()
    }

    /// The agent, and what it offers to choose.
    fn agent(&self, l: Language, cx: &mut Context<Self>) -> AnyElement {
        let home = self.home.read(cx);
        let (settings, shown) = (home.settings.clone(), home.shown.clone());
        let kind = settings.agent();
        let agent = self.select(
            "agent",
            "Agent",
            AgentKind::ALL.map(|kind| kind.name().into()),
            AgentKind::ALL.iter().position(|other| *other == kind),
            |settings, at| settings.agent = AgentKind::ALL[at].id().into(),
        );
        // When the user is asked is chosen in the settings, for any agent.
        let asks = |option: &&agents::ConfigOption| {
            !(option.category.as_deref() == Some("mode")
                && option.choices.iter().any(|(id, _)| id == "default"))
        };
        let mut rows = vec![line("Agent".into(), None, agent, cx)];
        for option in shown.options.iter().filter(asks) {
            let (name, hint) = match option.category.as_deref() {
                Some("model") => (l.pick("Model", "Modèle").to_string(), None),
                Some("thought_level") => (
                    l.pick("Effort", "Effort").to_string(),
                    Some(l.pick(
                        "More takes longer to answer.",
                        "Plus il est haut, plus la réponse est longue à venir.",
                    )),
                ),
                Some("mode") => (l.pick("Permissions", "Autorisations").to_string(), None),
                _ => (option.name.clone(), None),
            };
            let (id, agent) = (option.id.clone(), settings.agent.clone());
            let values: Vec<String> = option
                .choices
                .iter()
                .map(|(value, _)| value.clone())
                .collect();
            let select = self.select(
                SharedString::from(format!("option-{id}")),
                name.clone(),
                option.choices.iter().map(|(_, name)| name.clone().into()),
                values.iter().position(|value| *value == option.current),
                move |settings, at| {
                    settings
                        .options
                        .entry(agent.clone())
                        .or_default()
                        .insert(id.clone(), values[at].clone());
                },
            );
            rows.push(line(name, hint, select, cx));
        }
        div()
            .flex()
            .flex_col()
            .gap(px(tokens::SPACE_3))
            .pb(px(tokens::SPACE_4))
            .children(rows)
            .into_any_element()
    }

    fn select(
        &self,
        id: impl Into<gpui::ElementId>,
        name: impl Into<SharedString>,
        options: impl IntoIterator<Item = SharedString>,
        selected: Option<usize>,
        chosen: impl Fn(&mut Settings, usize) + 'static,
    ) -> Select {
        let home = self.home.downgrade();
        options
            .into_iter()
            .fold(
                Select::new(id, selected.unwrap_or(usize::MAX), px(PICK))
                    .small()
                    .subtle()
                    .named(name),
                Select::option,
            )
            .on_change(move |at, _, cx| {
                let _ = home.update(cx, |home, cx| {
                    home.change(|settings| chosen(settings, at), cx)
                });
            })
    }
}

/// `kept`, with each line that was the first of a change as its second: one
/// that is empty is forgotten, and what came since stays. A secret is never
/// kept: the line stays as it was.
fn corrected(kept: &[String], changes: &[(String, String)]) -> Vec<String> {
    let mut kept = kept.to_vec();
    for (was, is) in changes.iter().filter(|(_, is)| !is_secret(is)) {
        let Some(at) = kept.iter().position(|line| line == was) else {
            continue;
        };
        if is.is_empty() {
            kept.remove(at);
        } else {
            kept[at].clone_from(is);
        }
    }
    kept
}

/// A choice of the agent's, after what it is for.
fn line(
    name: String,
    hint: Option<&'static str>,
    select: Select,
    cx: &Context<Dialogs>,
) -> AnyElement {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(tokens::SPACE_4))
        .child(
            div()
                .flex()
                .flex_col()
                .min_w_0()
                .child(name)
                .when_some(hint, |line, hint| {
                    line.child(
                        div()
                            .text_size(px(tokens::TEXT_XS))
                            .line_height(px(17.))
                            .text_color(cx.theme().colors().ink_2)
                            .child(hint),
                    )
                }),
        )
        .child(select)
        .into_any_element()
}

impl Render for Dialogs {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = self.home.read(cx).language();
        let is = |which| self.open == Some(which);
        let (agent, remembers) = (is(Which::Agent), is(Which::Remembers));
        // Closed, what is in them is of no use, but as they go.
        let of_agent = self.agent(l, cx);
        let of_lines = self.remembered(l, window, cx);
        let dialog = |id: &'static str, open, title: &'static str, cx: &mut Context<Self>| {
            let this = cx.entity().downgrade();
            Dialog::new(id, open)
                .title(title)
                .close_label(l.pick("Close", "Fermer"))
                .on_dismiss(move |_, cx| {
                    let _ = this.update(cx, |this, cx| this.closes(cx));
                })
        };
        div()
            .child(dialog("choose-agent", agent, "Agent", cx).child(of_agent))
            .child(
                dialog(
                    "what-it-remembers",
                    remembers,
                    l.pick("What it remembers", "Ce dont Aloud se souvient"),
                    cx,
                )
                .description(l.pick(
                    "In your words, on this computer. Change a line, or have it forgotten.",
                    "Avec vos mots, sur cet ordinateur. Corrigez une ligne, ou faites-la oublier.",
                ))
                .child(of_lines),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_corrected_or_forgotten_and_what_came_since_stays() {
        let lines = |all: &[&str]| {
            all.iter()
                .map(|line| (*line).to_string())
                .collect::<Vec<_>>()
        };
        let change = |was: &str, is: &str| (was.to_string(), is.to_string());
        let changes = [
            change("I use Firefox.", "I use Chrome."),
            change("No meat.", ""),
        ];
        let kept = lines(&[
            "I use Firefox.",
            "Lina is my sister.",
            "No meat.",
            "I live in Nîmes.",
        ]);
        assert_eq!(
            corrected(&kept, &changes),
            lines(&["I use Chrome.", "Lina is my sister.", "I live in Nîmes."])
        );
        assert_eq!(corrected(&kept, &[]), kept);
        // What is never remembered doesn't take the place of what was.
        assert_eq!(
            corrected(&kept, &[change("No meat.", "My password is hunter2")]),
            kept
        );
        // One it was told to forget meanwhile doesn't come back.
        assert_eq!(
            corrected(&kept[1..2], &changes),
            lines(&["Lina is my sister."])
        );
    }
}
