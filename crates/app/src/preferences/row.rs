//! The row of a setting: its name and what it does, and its control at the
//! end. The cards of settings are made of these.

use fndn::{ActiveTheme as _, Button, CardBody, SegmentedControl, Select, Switch, tokens};
use gpui::{
    AnyElement, App, Div, Entity, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
    prelude::FluentBuilder as _, px,
};

/// The least height of a row, less its padding.
const LEAST: f32 = 34.;

/// What is at the end of a row. The name of the row is beside it on the
/// screen: a screen reader is told that it is the control's.
pub trait Control: IntoElement {
    fn named_as(self, _: SharedString) -> impl IntoElement
    where
        Self: Sized,
    {
        self
    }
}

impl Control for Switch {
    fn named_as(self, name: SharedString) -> impl IntoElement {
        self.named(name)
    }
}

impl Control for Select {
    fn named_as(self, name: SharedString) -> impl IntoElement {
        self.named(name)
    }
}

impl Control for SegmentedControl {
    fn named_as(self, name: SharedString) -> impl IntoElement {
        self.named(name)
    }
}

// These say what they do.
impl Control for Button {}
impl Control for Div {}
impl Control for AnyElement {}
impl<T: Render> Control for Entity<T> {}

#[derive(IntoElement)]
pub struct SettingRow {
    title: SharedString,
    /// What the setting does, in a sentence. A setting that its name says
    /// whole has none.
    hint: Option<SharedString>,
    /// What is wrong with what the row is about, said under what it does.
    problem: Option<SharedString>,
    /// What is shown instead of what it does, for a moment.
    instead: Option<AnyElement>,
    control: AnyElement,
    /// A line parts the row from the next.
    divided: bool,
}

impl SettingRow {
    pub fn new(
        title: impl Into<SharedString>,
        hint: impl Into<SharedString>,
        control: impl Control,
    ) -> Self {
        Self {
            hint: Some(hint.into()),
            ..Self::named(title, control)
        }
    }

    /// A row whose name says all there is to say.
    pub fn named(title: impl Into<SharedString>, control: impl Control) -> Self {
        let title = title.into();
        Self {
            control: control.named_as(title.clone()).into_any_element(),
            title,
            hint: None,
            problem: None,
            instead: None,
            divided: false,
        }
    }

    /// Says what is wrong with what the row is about, in red, under what it
    /// does.
    pub fn problem(mut self, problem: Option<impl Into<SharedString>>) -> Self {
        self.problem = problem.map(Into::into);
        self
    }

    /// Shows this for a moment instead of what it does: the voice, as it is
    /// heard.
    pub fn instead(mut self, shown: Option<impl IntoElement>) -> Self {
        self.instead = shown.map(IntoElement::into_any_element);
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
        let about: Vec<&str> = self
            .hint
            .iter()
            .chain(&self.problem)
            .map(|words| words.as_ref())
            .collect();
        let about = about.join(" ");
        // The name in the body's weight, what it does two sizes smaller.
        let small = |text: AnyElement, color| {
            div()
                .text_size(px(tokens::TEXT_XS))
                .line_height(px(17.))
                .text_color(color)
                .child(text)
        };
        let hint = match (self.instead, self.hint) {
            (Some(shown), _) => Some(
                div()
                    .h(px(17.))
                    .flex()
                    .items_center()
                    .child(shown)
                    .into_any_element(),
            ),
            (None, hint) => hint.map(IntoElement::into_any_element),
        };
        CardBody::new().low().divided(self.divided).child(
            div()
                .id(self.title.clone())
                .role(Role::Group)
                .aria_label(self.title.clone())
                .when(!about.is_empty(), |row| row.aria_description(about))
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .min_h(px(LEAST))
                .gap_x(px(tokens::SPACE_5))
                .gap_y(px(tokens::SPACE_2))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w(px(200.))
                        .line_height(px(18.))
                        .child(div().text_color(colors.ink).child(self.title))
                        .children(hint.map(|hint| small(hint, colors.ink_2)))
                        .children(
                            self.problem
                                .map(|problem| small(problem.into_any_element(), colors.red)),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_initial()
                        .justify_end()
                        .max_w_full()
                        .child(self.control),
                ),
        )
    }
}
