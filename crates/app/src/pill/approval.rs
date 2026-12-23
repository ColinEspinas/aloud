//! What the agent asks to do, waiting for a yes: fndn's approval card, which
//! the bar becomes. A small thing is asked on its line.

use super::{Pill, card::Pops};
use crate::words;
use agents::Answer;
use conversation::{Command, Settings, engine::Shown, talk::QUESTION};
use fndn::{ActiveTheme as _, Button, ButtonSize, ButtonVariant, Checkbox, ScrollArea, tokens};
use gpui::{
    AnyElement, Context, InteractiveElement as _, IntoElement as _, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, div, prelude::FluentBuilder as _, px,
};
use serde_json::Value;
use speech::Language;

/// The room a command takes: it scrolls, for all of it to be read before it
/// is allowed.
const TALLEST: f32 = 160.;
/// The most characters of it that can be laid out at once.
const MOST: usize = 20_000;
/// The most letters of a question asked on the line.
const LINE: usize = 44;
/// What can't be undone, or is secret, is never asked in passing.
const GRAVE: [&str; 6] = [
    "delet",
    "remov",
    "supprim",
    "effac",
    "password",
    "mot de passe",
];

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

/// What is asked.
#[derive(Clone, Debug, PartialEq)]
pub struct Approval {
    pub title: String,
    who: String,
    detail: Option<String>,
    /// It is a question, and not something to allow.
    asks: bool,
    /// It can be allowed for good.
    lasting: bool,
}

impl Approval {
    pub fn of(shown: &Shown, settings: &Settings) -> Option<Self> {
        let (ask, lasting) = shown.view.asked.as_ref()?;
        let language = settings.manner.language;
        let text = |name: &str| ask.input.get(name).and_then(Value::as_str);
        let filled = |text: &&str| !text.trim().is_empty();
        // The name of a command is the command: it is under what it is for.
        let title = match (text(QUESTION), text("command"), text("description")) {
            (Some(question), ..) => question.to_string(),
            (_, Some(_), what) => what
                .filter(filled)
                .unwrap_or(language.pick("Run a command", "Lancer une commande"))
                .to_string(),
            _ => words::tool(&ask.tool),
        };
        let agent = settings.agent().name();
        let who = match (settings.approves_aloud && !shown.muted, language) {
            (true, Language::English) => format!("{agent} is asking. You can say yes or no."),
            (true, Language::French) => {
                format!("{agent} le demande. Vous pouvez dire oui ou non.")
            }
            (false, Language::English) => format!("{agent} is asking."),
            (false, Language::French) => format!("{agent} le demande."),
        };
        Some(Self {
            title,
            who,
            detail: detail(&ask.input),
            asks: text(QUESTION).is_some(),
            lasting: *lasting,
        })
    }

    /// Whether a line is enough to ask it.
    pub fn is_small(&self) -> bool {
        let title = self.title.to_lowercase();
        !self.lasting
            && self.detail.is_none()
            && self.title.chars().count() <= LINE
            && !GRAVE.iter().any(|word| title.contains(word))
    }
}

impl Pill {
    /// Answers what is asked.
    pub(super) fn answers(&self, answer: Answer, cx: &gpui::App) {
        let answer = if answer == Answer::Allow && self.always {
            Answer::AlwaysAllow
        } else {
            answer
        };
        self.home.read(cx).tell(Command::Answer(answer));
    }

    pub(super) fn approval(
        &self,
        asked: &Approval,
        pops: &Pops,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors();
        let mono = cx.theme().mono_family();
        let language = self.home.read(cx).language();
        let reading = self.reading.clone();
        let live = pops.live;
        let answer = |answer: Answer| {
            cx.listener(move |pill: &mut Self, _: &gpui::ClickEvent, _, cx| {
                if live {
                    pill.answers(answer, cx);
                }
            })
        };
        let (deny, allow) = (answer(Answer::Deny), answer(Answer::Allow));
        let (no, yes) = if asked.asks {
            (language.pick("No", "Non"), language.pick("Yes", "Oui"))
        } else {
            (
                language.pick("Deny", "Refuser"),
                language.pick("Allow", "Autoriser"),
            )
        };
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(tokens::SPACE_2))
                    .p(px(tokens::SPACE_3))
                    .child(pops.part(0, self.title(asked.title.clone(), cx)))
                    .child(
                        pops.part(
                            1,
                            div()
                                .text_size(px(tokens::TEXT_SM))
                                .line_height(px(19.5))
                                .text_color(colors.ink_2)
                                .child(asked.who.clone()),
                        ),
                    )
                    .when_some(asked.detail.clone(), |action, detail| {
                        action.child(
                            pops.pressed(
                                2,
                                div()
                                    .w_full()
                                    .rounded(px(tokens::RADIUS_CONTROL))
                                    .bg(colors.inset)
                                    .font_family(mono)
                                    .text_size(px(tokens::TEXT_XS))
                                    .line_height(px(20.))
                                    .child(Self::keeps(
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
                                        Some(super::SCROLLS),
                                        cx,
                                    )),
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
                    .when(asked.lasting, |footer| {
                        footer.child(
                            pops.pressed(
                                3,
                                div().pl(px(2.)).child(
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
                                ),
                            ),
                        )
                    })
                    .child(div().flex_1())
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .gap(px(6.))
                            .child(
                                pops.pressed(
                                    4,
                                    Button::new("deny")
                                        .label(no)
                                        .variant(ButtonVariant::Ghost)
                                        .size(ButtonSize::Sm)
                                        .on_click(deny),
                                ),
                            )
                            .child(
                                pops.pressed(
                                    5,
                                    Button::new("allow")
                                        .label(yes)
                                        .variant(ButtonVariant::Accent)
                                        .size(ButtonSize::Sm)
                                        .on_click(allow),
                                ),
                            ),
                    ),
            )
            .into_any_element()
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
