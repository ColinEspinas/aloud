//! What the agent asks to do, waiting for a yes: fndn's approval card, which
//! the bar becomes. A small thing is asked on its line.

use super::{Pill, card::Pops, one::tall};
use crate::{legible, words};
use agents::Answer;
use conversation::{Command, Settings, engine::Shown, talk::QUESTION, under_way::Peek};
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

/// What is given with a question whose answers have other words: a window is to
/// be brought to the front, or notes to be taken for the first time.
const FRONT: &str = "front";
const NOTES: &str = "notes";

/// The picture of the window it is about, at the most.
pub const PICTURE: (f32, f32) = (304., 132.);

/// The words of the question before notes are taken for the first time, when
/// that is what is asked: it has a card of its own.
pub fn asked_for_notes(shown: &Shown) -> Option<String> {
    let (ask, _) = shown.view.asked.as_ref()?;
    ask.input.get(NOTES)?;
    Some(ask.input.get(QUESTION)?.as_str()?.to_string())
}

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
    /// It is to bring a window to the front.
    pub front: bool,
    /// Which of what is under way asks it, and what it sees of its window.
    by: Option<u64>,
    peek: Option<Peek>,
}

impl Approval {
    /// Whether it is the same one, seen a moment later.
    pub fn is_as(&self, other: &Self) -> bool {
        let bare = |one: &Self| Self { peek: None, ..one.clone() };
        bare(self) == bare(other)
    }

    /// All of its words, for who doesn't see it.
    pub fn read(&self) -> String {
        [self.title.as_str(), &self.who, self.detail.as_deref().unwrap_or_default()].join("\n")
    }

    pub fn of(shown: &Shown, settings: &Settings) -> Option<Self> {
        let (ask, lasting) = shown.view.asked.as_ref()?;
        let language = settings.manner.language;
        let text = |name: &str| ask.input.get(name).and_then(Value::as_str);
        let filled = |text: &&str| !text.trim().is_empty();
        // The name of a command is the command: it is under what it is for.
        let front = text(FRONT).is_some();
        let title = match (text(QUESTION), text("command"), text("description")) {
            _ if front => language
                .pick("It needs the window in front", "Il me faut la fenêtre devant")
                .to_string(),
            (Some(question), ..) => question.to_string(),
            (_, Some(_), what) => what
                .filter(filled)
                .unwrap_or(language.pick("Run a command", "Lancer une commande"))
                .to_string(),
            _ => words::tool(&ask.tool),
        };
        let agent = settings.agent().name();
        // What asks is at something else than the conversation: what about.
        let by = shown.asks_for.and_then(|id| shown.under_way.iter().find(|one| one.id == id));
        let about = by.map(|one| {
            text("description").filter(filled).filter(|what| **what != title).unwrap_or(&one.name).to_string()
        });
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
            who: about.unwrap_or(who),
            detail: detail(&ask.input),
            asks: text(QUESTION).is_some(),
            lasting: *lasting,
            front,
            by: shown.asks_for,
            peek: shown.peek.clone().filter(|peek| Some(peek.id) == shown.asks_for),
        })
    }

    /// Whether a line is enough to ask it.
    pub fn is_small(&self) -> bool {
        let title = self.title.to_lowercase();
        self.front
            || !self.lasting
            // It has the window it is about to show.
            && self.by.is_none()
            && self.detail.is_none()
            && self.title.chars().count() <= LINE
            && !GRAVE.iter().any(|word| title.contains(word))
    }
}

impl Pill {
    /// Answers what is asked.
    pub(super) fn answers(&mut self, answer: Answer, cx: &gpui::App) {
        let answer = if answer == Answer::Allow && self.always {
            Answer::AlwaysAllow
        } else {
            answer
        };
        self.home.read(cx).tell(Command::Answer(answer));
        // The keyboard is for the program the user was in again.
        self.gives_keys_back();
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
                    .pt(px(8.))
                    .when(asked.by.is_some(), |all| all.gap(px(tokens::SPACE_1)))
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
                    .when_some(asked.peek.as_ref(), |all, peek| {
                        let high = tall(peek, PICTURE);
                        let picture = self.picture(Some(peek), PICTURE.0, high, cx);
                        all.child(pops.part(2, div().pt(px(6.)).child(picture)))
                    })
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
                    .p(px(8.))
                    .when_some(asked.by, |footer, by| {
                        let shows = Button::new("show-me")
                            .label(words::show_me(language))
                            .variant(ButtonVariant::Ghost)
                            .size(ButtonSize::Sm)
                            .on_click(cx.listener(move |pill, _, _, cx| {
                                if live {
                                    pill.shows_me(by, cx);
                                }
                            }));
                        footer.child(pops.pressed(3, div().ml(px(-28.)).child(shows)))
                    })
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
                                    legible::yes(Button::new("allow"), cx.theme())
                                        .label(yes)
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
    fn what_work_behind_asks_says_what_it_is_about() {
        use agents::Ask;
        use conversation::under_way::{Stands, UnderWay, What};
        let mut shown = Shown::default();
        let mut asks = |input| {
            let ask = Ask { tool: String::new(), input, kind: String::new(), name: String::new() };
            shown.view.asked = Some((ask, false));
            shown.asks_for = Some(3);
            shown.under_way = vec![UnderWay {
                id: 3,
                what: What::Behind { window: "Registration".into() },
                name: "Filling in the form".into(),
                now: String::new(),
                far: None,
                stands: Stands::Asks,
            }];
            Approval::of(&shown, &Settings::default()).expect("a question")
        };
        let bare = asks(json!({ QUESTION: "Send the registration?" }));
        assert_eq!((bare.who.as_str(), bare.is_small()), ("Filling in the form", false));
        let full = asks(json!({ QUESTION: "Send it?", "description": "Milo, 120 a year." }));
        assert_eq!(full.who, "Milo, 120 a year.");
        // The window it needs is asked for on the line, in the same words.
        let front = asks(json!({ QUESTION: "The form: can I bring it up?", FRONT: "Registration" }));
        assert_eq!((front.title.as_str(), front.is_small()), ("It needs the window in front", true));
    }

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
