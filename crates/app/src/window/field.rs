//! A field to write a line in, as the window has them: a quiet box that takes
//! fndn's ring once it has the keys.

use fndn::{
    ActiveTheme as _, Elevated as _, TextField, elevation, focus,
    motion::{self, mix},
    tokens,
};
use gpui::{
    AnyElement, App, ElementId, Entity, Focusable as _, InteractiveElement as _, IntoElement,
    ParentElement as _, Role, SharedString, StatefulInteractiveElement as _, Styled as _, Window,
    div, prelude::FluentBuilder as _, px,
};
use std::sync::Arc;

/// Where the field is, which gives its box.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// At the top of the side.
    Side,
    /// At the foot of a page, to ask something.
    Foot,
    /// At the end of the line of a setting, or in a list: fndn's small input.
    Small,
}

/// `field`, in its box, between what stands `before` and `after` it. `name` is
/// what a screen reader calls it.
pub fn boxed(
    id: impl Into<ElementId>,
    field: &Entity<TextField>,
    name: impl Into<SharedString>,
    is: Kind,
    [before, after]: [Option<AnyElement>; 2],
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let id = id.into();
    let colors = cx.theme().colors();
    let keys = field.focus_handle(cx);
    let focused = keys.is_focused(window);
    let (hovered, on_hover) = motion::hover(
        ElementId::NamedChild(Arc::new(id.clone()), "hover".into()),
        window,
        cx,
    );
    let (high, inset, radius) = match is {
        Kind::Side => (32., [10., 10.], tokens::RADIUS_CONTROL),
        Kind::Foot => (40., [6., 6.], 20.),
        Kind::Small => (28., [8., 8.], tokens::RADIUS_CHIP),
    };
    let (fill, shadow) = if focused {
        (
            colors.surface,
            focus::field_ring(colors.accent, colors.accent_tint),
        )
    } else {
        let edge = if is == Kind::Small {
            elevation(cx.theme().shadows().hairline)
        } else {
            Vec::new()
        };
        (mix(colors.field, colors.hover, hovered), edge)
    };
    div()
        .id(id)
        .role(Role::Group)
        .aria_label(name)
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(tokens::SPACE_2))
        .h(px(high))
        .w_full()
        .min_w_0()
        .pl(px(inset[0]))
        .pr(px(inset[1]))
        .rounded(px(radius))
        .bg(fill)
        .elevated(px(radius), shadow)
        .text_size(px(tokens::TEXT_SM))
        .text_color(colors.ink)
        .cursor_text()
        .on_hover(on_hover)
        .on_click(move |_, window, cx| window.focus(&keys, cx))
        .children(before)
        .child(div().flex_1().min_w_0().child(field.clone()))
        .children(after)
        .when(focused, |field| field.child(focus::noted()))
        .into_any_element()
}
