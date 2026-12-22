//! What the agent asks to do, waiting for a yes: fndn's approval card, in
//! the pill.

use super::Pill;
use crate::words;
use agents::Answer;
use conversation::Command;
use fndn::{ActiveTheme as _, Button, ButtonSize, ButtonVariant, Checkbox, ScrollArea, tokens};
use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, div,
    prelude::FluentBuilder as _, px,
};
use serde_json::Value;

/// The room a command takes: it scrolls, for all of it to be read before it
/// is allowed.
const TALLEST: f32 = 160.;
/// The most characters of it that can be laid out at once.
const MOST: usize = 20_000;

/// What the tool is given that the user is to read: the command as it will
/// be run, or what it is about.
pub fn detail(input: &Value) -> Option<String> {
    let said = ["command", "file_path", "path", "url", "query", "pattern"]
        .into_iter()
        .find_map(|name| input.get(name)?.as_str())?;
    let mut detail: String = said.chars().take(MOST).collect();
    if detail.len() < said.len() {
        detail.push('…');
    }
    Some(detail)
}

impl Pill {
    pub(super) fn approval(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let colors = cx.theme().colors();
        let mono = cx.theme().mono_family();
        let home = self.home.read(cx);
        let language = home.language();
        let (ask, lasting) = home.shown.view.asked.clone()?;
        let aloud = home.settings.approves_aloud && !home.shown.muted;
        let detail = detail(&ask.input);
        // The name of a command is the command: it is under what it is for.
        let text = |name: &str| ask.input.get(name).and_then(Value::as_str);
        let tool = match (text("command"), text("description")) {
            (Some(_), Some(what)) if !what.trim().is_empty() => what.to_string(),
            (Some(_), _) => language.pick("Run a command", "Lancer une commande").to_string(),
            _ => words::tool(&ask.tool),
        };
        let reading = self.reading.clone();
        let agent = home.settings.agent().name();
        let answer = |answer: Answer| {
            cx.listener(move |pill: &mut Self, _: &gpui::ClickEvent, _, cx| {
                let answer = if answer == Answer::Allow && pill.always {
                    Answer::AlwaysAllow
                } else {
                    answer
                };
                pill.home.read(cx).tell(Command::Answer(answer));
            })
        };
        let (deny, allow) = (answer(Answer::Deny), answer(Answer::Allow));
        Some(
            div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(tokens::SPACE_2))
                        .p(px(tokens::SPACE_3))
                        .pb(px(tokens::SPACE_1))
                        .child(
                            div()
                                .text_size(px(tokens::TEXT_MD))
                                .font_weight(FontWeight::MEDIUM)
                                .child(tool),
                        )
                        .child(
                            div()
                                .text_size(px(tokens::TEXT_SM))
                                .text_color(colors.ink_2)
                                .child(match (aloud, language) {
                                    (true, speech::Language::English) => {
                                        format!("{agent} is asking. You can say yes or no.")
                                    }
                                    (true, speech::Language::French) => {
                                        format!("{agent} le demande. Vous pouvez dire oui ou non.")
                                    }
                                    (false, speech::Language::English) => {
                                        format!("{agent} is asking.")
                                    }
                                    (false, speech::Language::French) => {
                                        format!("{agent} le demande.")
                                    }
                                }),
                        )
                        .when_some(detail, |action, detail| {
                            action.child(
                                div()
                                    .rounded(px(tokens::RADIUS_CONTROL))
                                    .bg(colors.inset)
                                    .font_family(mono)
                                    .text_size(px(tokens::TEXT_XS))
                                    .line_height(px(20.))
                                    .child(
                                        ScrollArea::element(
                                            "command-area",
                                            div()
                                                .id("command")
                                                .max_h(px(TALLEST))
                                                .overflow_y_scroll()
                                                .track_scroll(&reading)
                                                .child(
                                                    div()
                                                        .px(px(10.))
                                                        .py(px(tokens::SPACE_2))
                                                        .child(detail),
                                                ),
                                        )
                                        .tracking(&reading),
                                    ),
                            )
                        }),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(tokens::SPACE_3))
                        .p(px(10.))
                        .when(lasting, |footer| {
                            footer.child(
                                Checkbox::new("always", self.always)
                                    .label(language.pick("Always", "Toujours"))
                                    .on_change({
                                        let pill = cx.entity().downgrade();
                                        move |always, _, cx| {
                                            let _ = pill.update(cx, |pill, cx| {
                                                pill.always = always;
                                                cx.notify();
                                            });
                                        }
                                    }),
                            )
                        })
                        .child(div().flex_1())
                        .child(
                            div()
                                .flex()
                                .flex_none()
                                .gap(px(6.))
                                .child(
                                    Button::new("deny")
                                        .label(language.pick("Deny", "Refuser"))
                                        .variant(ButtonVariant::Ghost)
                                        .size(ButtonSize::Sm)
                                        .on_click(deny),
                                )
                                .child(
                                    Button::new("allow")
                                        .label(language.pick("Allow", "Autoriser"))
                                        .variant(ButtonVariant::Accent)
                                        .size(ButtonSize::Sm)
                                        .on_click(allow),
                                ),
                        ),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_command_is_shown_as_it_will_be_run() {
        assert_eq!(
            detail(&json!({ "description": "Lists", "command": "ls -a" })).as_deref(),
            Some("ls -a")
        );
        assert_eq!(detail(&json!({ "other": 1 })), None);
        let long = detail(&json!({ "command": "é".repeat(MOST + 7) })).expect("some");
        assert_eq!(long.chars().count(), MOST + 1);
    }
}
