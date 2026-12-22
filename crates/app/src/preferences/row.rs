//! The row of a setting: its name and what it does, and its control at the
//! end. The cards of settings are made of these.

use fndn::{ActiveTheme as _, CardBody, tokens};
use gpui::{
    AnyElement, App, IntoElement, ParentElement as _, RenderOnce, SharedString, Styled as _,
    Window, div, prelude::FluentBuilder as _, px,
};

#[derive(IntoElement)]
pub struct SettingRow {
    title: SharedString,
    /// What the setting does, in a sentence. A setting that its name says
    /// whole has none.
    hint: Option<SharedString>,
    /// What is wrong with what the row is about, said under what it does.
    problem: Option<SharedString>,
    control: AnyElement,
    /// A line parts the row from the next.
    divided: bool,
    /// The control is taller than the name and what it does: they start at
    /// its top, and are not centred beside it.
    tall: bool,
}

impl SettingRow {
    pub fn new(
        title: impl Into<SharedString>,
        hint: impl Into<SharedString>,
        control: impl IntoElement,
    ) -> Self {
        Self {
            hint: Some(hint.into()),
            ..Self::named(title, control)
        }
    }

    /// A row whose name says all there is to say.
    pub fn named(title: impl Into<SharedString>, control: impl IntoElement) -> Self {
        Self {
            title: title.into(),
            hint: None,
            problem: None,
            control: control.into_any_element(),
            divided: false,
            tall: false,
        }
    }

    /// Says what is wrong with what the row is about, in red, under what it
    /// does.
    pub fn problem(mut self, problem: Option<impl Into<SharedString>>) -> Self {
        self.problem = problem.map(Into::into);
        self
    }

    pub fn tall(mut self) -> Self {
        self.tall = true;
        self
    }

    pub fn divided(mut self, divided: bool) -> Self {
        self.divided = divided;
        self
    }
}

impl RenderOnce for SettingRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        // As fndn's settings recipe has them: the name in the body's weight,
        // what it does a size smaller.
        let small = |text: SharedString, color| {
            div()
                .text_size(px(tokens::TEXT_SM))
                .text_color(color)
                .child(text)
        };
        CardBody::new().divided(self.divided).child(
            div()
                .flex()
                .flex_wrap()
                .map(|row| {
                    if self.tall {
                        row.items_start()
                    } else {
                        row.items_center()
                    }
                })
                .justify_between()
                .gap_x(px(tokens::SPACE_6))
                .gap_y(px(tokens::SPACE_2))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w(px(200.))
                        .gap(px(2.))
                        .child(div().text_color(colors.ink).child(self.title))
                        .children(self.hint.map(|hint| small(hint, colors.ink_2)))
                        .children(self.problem.map(|problem| small(problem, colors.red))),
                )
                // A tall control takes a line of its own, as wide as the row.
                .child(
                    div()
                        .flex_none()
                        .when(self.tall, |control| control.w_full())
                        .child(self.control),
                ),
        )
    }
}
