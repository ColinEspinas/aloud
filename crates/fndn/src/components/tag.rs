//! tag — the small bordered label of tables and fields: a category, an
//! environment, a state.
//!
//! The recipe's tag: one line that never wraps or shrinks, in neutral, the
//! accent or one of the eight tag hues. Tinted, the box takes the hue: its
//! fill is 14% of it on the surface (26% in dark), its 1px border 30% (34%),
//! and its text the hue mixed with the ink. Outlined, the box is neutral, a
//! strong hairline around the second ink, and the hue is only in the dot
//! before the label, so many tags of many hues sit quietly in a row. An
//! icon takes the dot's place. Sizes md (24px) and sm (22px). A tag has no
//! motion of its own.
//!
//! A tag that can be taken away ends with a small cross, tinted with the
//! tag's own colour under the pointer, and is 26px high to hold it.

use crate::{
    ActiveTheme as _, Icon, IconName, Mode, focus,
    motion::{self, faded, mix},
    tokens,
};
use gpui::{
    App, ClickEvent, ElementId, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, RenderOnce, Rgba, Role, SharedString, StatefulInteractiveElement as _,
    Styled as _, Window, div, prelude::FluentBuilder as _, px,
};
use std::sync::Arc;

/// The button that takes it away, and its cross.
const REMOVE: f32 = 24.;
const CROSS: f32 = 12.;

type RemoveHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

struct Remove {
    id: ElementId,
    name: SharedString,
    handler: RemoveHandler,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TagTone {
    /// The third ink.
    #[default]
    Neutral,
    Accent,
    Blue,
    Green,
    Orange,
    Red,
    Purple,
    Cyan,
    Yellow,
    Pink,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TagVariant {
    /// The box takes the hue.
    #[default]
    Tint,
    /// A neutral box, with the hue in its dot.
    Outline,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TagSize {
    /// 24px, 13px text.
    #[default]
    Md,
    /// 22px, 11.5px text: for dense rows.
    Sm,
}

#[derive(IntoElement)]
pub struct Tag {
    label: SharedString,
    tone: TagTone,
    variant: TagVariant,
    size: TagSize,
    dot: bool,
    icon: Option<IconName>,
    remove: Option<Remove>,
}

impl Tag {
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
            tone: TagTone::default(),
            variant: TagVariant::default(),
            size: TagSize::default(),
            dot: false,
            icon: None,
            remove: None,
        }
    }

    pub fn tone(mut self, tone: TagTone) -> Self {
        self.tone = tone;
        self
    }

    pub fn variant(mut self, variant: TagVariant) -> Self {
        self.variant = variant;
        self
    }

    pub fn size(mut self, size: TagSize) -> Self {
        self.size = size;
        self
    }

    /// A dot in the tag's hue before its label. An outlined tag has one
    /// whether asked or not.
    pub fn dot(mut self, dot: bool) -> Self {
        self.dot = dot;
        self
    }

    /// A glyph before the label, in the tag's colour, in the dot's place.
    pub fn icon(mut self, icon: Option<IconName>) -> Self {
        self.icon = icon;
        self
    }

    /// Ends it with a cross that takes it away. `name` is what a screen
    /// reader calls it.
    pub fn removable(
        mut self,
        id: impl Into<ElementId>,
        name: impl Into<SharedString>,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.remove = Some(Remove {
            id: id.into(),
            name: name.into(),
            handler: Box::new(handler),
        });
        self
    }
}

impl RenderOnce for Tag {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        let dark = cx.theme().mode() == Mode::Dark;
        let hue: Rgba = match self.tone {
            TagTone::Neutral => colors.ink_3,
            TagTone::Accent => colors.accent,
            TagTone::Blue => colors.tag_blue,
            TagTone::Green => colors.tag_green,
            TagTone::Orange => colors.tag_orange,
            TagTone::Red => colors.tag_red,
            TagTone::Purple => colors.tag_purple,
            TagTone::Cyan => colors.tag_cyan,
            TagTone::Yellow => colors.tag_yellow,
            TagTone::Pink => colors.tag_pink,
        };
        let (fill, border, ink) = match self.variant {
            TagVariant::Tint if dark => (
                Some(mix(colors.surface, hue, 0.26)),
                mix(colors.surface, hue, 0.34),
                mix(colors.ink, hue, 0.70),
            ),
            TagVariant::Tint => (
                Some(mix(colors.surface, hue, 0.14)),
                mix(colors.surface, hue, 0.30),
                mix(colors.ink, hue, 0.62),
            ),
            TagVariant::Outline => (None, colors.line_strong, colors.ink_2),
        };
        let (height, inset, text, radius, glyph) = match self.size {
            TagSize::Md => (24., 7., tokens::TEXT_SM, tokens::RADIUS_CONTROL, 12.),
            TagSize::Sm => (22., 6., 11.5, tokens::RADIUS_CHIP, 11.),
        };
        // The border is part of the button's height.
        let height = if self.remove.is_some() {
            height + 2.
        } else {
            height
        };
        let remove = self.remove.map(|Remove { id, name, handler }| {
            let keys = focus::handle(&id, true, window, cx);
            let ringed = focus::shows(&keys, window);
            let (hovered, on_hover) = motion::hover(
                ElementId::NamedChild(Arc::new(id.clone()), "hover".into()),
                window,
                cx,
            );
            div()
                .id(id)
                .role(Role::Button)
                .aria_label(name)
                .track_focus(&keys)
                .relative()
                .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .ml(px(-2.))
                .size(px(REMOVE))
                .rounded(px(tokens::RADIUS_CHIP))
                .bg(faded(ink, 0.12 * hovered))
                .active(|style| style.bg(faded(ink, 0.22)))
                .cursor_pointer()
                .on_hover(on_hover)
                .on_click(handler)
                .child(Icon::new(IconName::X).size(px(CROSS)).color(ink))
                .when(ringed, |button| {
                    button.child(focus::inset_ring(tokens::RADIUS_CHIP, colors.accent))
                })
        });
        let dot = (self.dot || self.variant == TagVariant::Outline) && self.icon.is_none();
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(5.))
            .max_w_full()
            .h(px(height))
            .pl(px(inset))
            .when(remove.is_none(), |tag| tag.pr(px(inset)))
            .rounded(px(radius))
            .border_1()
            .border_color(border)
            .when_some(fill, |tag, fill| tag.bg(fill))
            .text_size(px(text))
            // Room for the letters that go under the line: the label is cut
            // to its box.
            .line_height(gpui::relative(1.4))
            .whitespace_nowrap()
            .text_color(ink)
            .when(dot, |tag| {
                tag.child(div().flex_none().size(px(6.)).rounded_full().bg(hue))
            })
            .when_some(self.icon, |tag, icon| {
                tag.child(Icon::new(icon).size(px(glyph)).color(match self.variant {
                    TagVariant::Tint => ink,
                    TagVariant::Outline => hue,
                }))
            })
            .child(div().min_w_0().truncate().child(self.label))
            .children(remove)
    }
}
