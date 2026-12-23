//! segmented control — a choice between a few options, all in view.
//!
//! A track on the control height scale, with one thumb that glides to the
//! chosen segment: 28px segments in a 32px track, or small, 24px ones in the
//! track of a small button. The segments are equal in
//! width, so the thumb needs no measuring and does not slide in on first
//! paint: each as wide as it is told, or, filling (fndn's `fill`), a share
//! of the width the control is given. Hugging, each is as wide as its label
//! and the thumb takes the width of the one it goes to. It glides to a choice made from the keyboard as to one
//! made with the pointer.

use crate::{
    ActiveTheme as _, Elevated as _, Glyph, Icon, Shape, elevation, focus,
    motion::{self, Timing, mix},
    tokens,
};
use gpui::{
    App, ElementId, FontWeight, InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton,
    ParentElement as _, Pixels, RenderOnce, Role, SharedString, StatefulInteractiveElement as _,
    Styled as _, TextRun, Toggled, Window, div, prelude::FluentBuilder as _, px, relative,
};
use std::{rc::Rc, sync::Arc};

const SEGMENT_HEIGHT: f32 = 28.;
/// Of the small one, and its icons.
const SMALL_SEGMENT: f32 = 24.;
const SMALL_ICON: f32 = 13.;
/// The room on each side of a label the segment hugs.
const INSET: f32 = 12.;
const SMALL_INSET: f32 = 10.;
/// The track's padding around the segments.
const PADDING: f32 = 2.;

/// What an option shows.
enum Face {
    Label(SharedString),
    /// With what a screen reader calls it.
    Icon(Glyph, SharedString),
}

type ChangeHandler = Rc<dyn Fn(usize, &mut Window, &mut App) + 'static>;

#[derive(IntoElement)]
pub struct SegmentedControl {
    id: ElementId,
    name: Option<SharedString>,
    options: Vec<Face>,
    selected: usize,
    segment_width: Pixels,
    small: bool,
    fill: bool,
    hug: bool,
    shape: Shape,
    on_change: Option<ChangeHandler>,
}

impl SegmentedControl {
    /// `selected` is the position of the chosen option.
    pub fn new(id: impl Into<ElementId>, selected: usize) -> Self {
        Self {
            id: id.into(),
            name: None,
            options: Vec::new(),
            selected,
            segment_width: px(76.),
            small: false,
            fill: false,
            hug: false,
            shape: Shape::default(),
            on_change: None,
        }
    }

    /// What a screen reader calls the choice: what is beside it isn't part of
    /// it.
    pub fn named(mut self, name: impl Into<SharedString>) -> Self {
        self.name = Some(name.into());
        self
    }

    pub fn option(mut self, label: impl Into<SharedString>) -> Self {
        self.options.push(Face::Label(label.into()));
        self
    }

    /// An option that is an icon alone, in a square segment: give the control
    /// segments as wide as they are high. `name` is what a screen reader
    /// calls it.
    pub fn icon(mut self, icon: impl Into<Glyph>, name: impl Into<SharedString>) -> Self {
        self.options.push(Face::Icon(icon.into(), name.into()));
        self
    }

    /// fndn's `sm`: as high as a small button.
    pub fn small(mut self) -> Self {
        self.small = true;
        self
    }

    /// The width of every segment. Labels are not cut: give room for the
    /// longest.
    pub fn segment_width(mut self, width: Pixels) -> Self {
        self.segment_width = width;
        self
    }

    /// Fills the width it is given, its segments sharing it equally: for a
    /// control on a row of its own, as in a form.
    pub fn fill(mut self) -> Self {
        self.fill = true;
        self
    }

    /// Each segment is as wide as its label asks for, as fndn's are.
    pub fn hug(mut self) -> Self {
        self.hug = true;
        self
    }

    pub fn shape(mut self, shape: Shape) -> Self {
        self.shape = shape;
        self
    }

    /// Called with the position of the option the user chose. The control
    /// shows what it is given: the caller keeps the choice.
    pub fn on_change(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

/// Where each of segments `wide` starts, and where the thumb is on its way
/// at `place`, from 0 for the first to one less than their number.
fn thumb(wide: &[f32], place: f32) -> (f32, f32) {
    let last = wide.len().saturating_sub(1);
    let from = (place.max(0.) as usize).min(last);
    let to = (from + 1).min(last);
    let starts = |at: usize| wide[..at].iter().sum::<f32>();
    let share = (place - from as f32).clamp(0., 1.);
    let between = |a: f32, b: f32| a + (b - a) * share;
    match wide.is_empty() {
        true => (0., 0.),
        false => (
            between(starts(from), starts(to)),
            between(wide[from], wide[to]),
        ),
    }
}

impl RenderOnce for SegmentedControl {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        let shadows = cx.theme().shadows();
        let part =
            |name: &'static str| ElementId::NamedChild(Arc::new(self.id.clone()), name.into());
        let small = self.small;
        let height = if small { SMALL_SEGMENT } else { SEGMENT_HEIGHT };
        let radius = match self.shape {
            Shape::Pill => tokens::RADIUS_PILL,
            Shape::Rounded if small => tokens::RADIUS_CHIP,
            Shape::Rounded => tokens::RADIUS_CONTROL,
        };
        // Concentric: the thumb's corners are the track's less the padding.
        let thumb_radius = (radius - PADDING).max(0.);
        let size = if small {
            tokens::TEXT_XS
        } else {
            tokens::TEXT_SM
        };
        let wide: Vec<f32> = self
            .options
            .iter()
            .map(|face| match face {
                Face::Label(label) if self.hug => {
                    let style = window.text_style();
                    let run = TextRun {
                        len: label.len(),
                        font: gpui::Font {
                            weight: FontWeight::MEDIUM,
                            ..style.font()
                        },
                        color: style.color,
                        background_color: None,
                        underline: None,
                        strikethrough: None,
                    };
                    let line =
                        window
                            .text_system()
                            .shape_line(label.clone(), px(size), &[run], None);
                    let inset = if small { SMALL_INSET } else { INSET };
                    f32::from(line.width()).ceil() + 2. * inset
                }
                _ => f32::from(self.segment_width),
            })
            .collect();
        let (fill, count) = (self.fill, self.options.len().max(1) as f32);
        let place = motion::follow(
            part("thumb"),
            self.selected as f32,
            Timing::GLIDE,
            window,
            cx,
        );

        let thumb_at = thumb(&wide, place);

        // One place in the order of the keys, the chosen option's, as a
        // group of radio buttons has: the arrows choose another.
        let keys = focus::handle(&self.id, self.on_change.is_some(), window, cx);
        let ring = focus::shows(&keys, window);
        let total = self.options.len();
        let selected = self.selected;
        let on_arrow = self.on_change.clone().map(|on_change| {
            move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
                if event.keystroke.modifiers.modified() {
                    return;
                }
                let Some(to) = focus::arrowed(event.keystroke.key.as_str(), selected, total) else {
                    return;
                };
                cx.stop_propagation();
                if to != selected {
                    on_change(to, window, cx);
                }
            }
        });

        let options: Vec<_> = self
            .options
            .into_iter()
            .enumerate()
            .map(|(index, face)| {
                let key = ElementId::NamedInteger("segment".into(), index as u64);
                let (hovered, on_hover) = motion::hover(
                    ElementId::NamedChild(Arc::new(part("hover")), index.to_string().into()),
                    window,
                    cx,
                );
                let chosen = index == self.selected;
                let on_change = self.on_change.clone();
                div()
                    .id(key)
                    .role(Role::RadioButton)
                    .aria_toggled(if chosen {
                        Toggled::True
                    } else {
                        Toggled::False
                    })
                    .aria_label(match &face {
                        Face::Label(name) | Face::Icon(_, name) => name.clone(),
                    })
                    .flex()
                    .map(|option| match fill {
                        true => option.flex_1(),
                        false => option.flex_none().w(px(wide[index])),
                    })
                    .items_center()
                    .justify_center()
                    .h(px(height))
                    .whitespace_nowrap()
                    .text_color(if chosen {
                        colors.ink
                    } else {
                        mix(colors.ink_2, colors.ink, hovered)
                    })
                    .cursor_pointer()
                    .on_hover(on_hover)
                    .when_some(on_change.filter(|_| !chosen), |option, on_change| {
                        let read = on_change.clone();
                        focus::read(option, move |window, cx| read(index, window, cx))
                            .on_click(move |_, window, cx| on_change(index, window, cx))
                    })
                    .when(chosen, |option| {
                        option
                            .relative()
                            .track_focus(&keys)
                            .on_mouse_down(MouseButton::Left, |_, window, _| {
                                window.prevent_default()
                            })
                            .when(ring, |option| {
                                option.child(focus::ring(thumb_radius, colors.accent))
                            })
                    })
                    .map(|option| match face {
                        Face::Label(label) => option.child(label),
                        Face::Icon(icon, _) => option.child(Icon::new(icon).size(px(if small {
                            SMALL_ICON
                        } else {
                            14.
                        }))),
                    })
            })
            .collect();

        div()
            .id(self.id)
            .role(Role::RadioGroup)
            .when_some(self.name, |track, name| track.aria_label(name))
            .when_some(on_arrow, |track, on_arrow| track.on_key_down(on_arrow))
            .flex()
            .flex_none()
            .when(fill, |track| track.w_full())
            .p(px(PADDING))
            .rounded(px(radius))
            .bg(colors.field)
            .text_size(px(size))
            .font_weight(FontWeight::MEDIUM)
            .child(
                div()
                    .relative()
                    .flex()
                    .when(fill, |segments| segments.w_full())
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .map(|thumb| match fill {
                                true => thumb.left(relative(place / count)).w(relative(1. / count)),
                                false => thumb.left(px(thumb_at.0)).w(px(thumb_at.1)),
                            })
                            .h(px(height))
                            .rounded(px(thumb_radius))
                            .bg(colors.surface)
                            .elevated(px(thumb_radius), elevation(shadows.btn)),
                    )
                    .children(options),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::thumb;

    #[test]
    fn the_thumb_takes_the_width_of_the_segment_it_goes_to() {
        let wide = [40., 90., 60.];
        assert_eq!(thumb(&wide, 0.), (0., 40.));
        assert_eq!(thumb(&wide, 1.), (40., 90.));
        assert_eq!(thumb(&wide, 2.), (130., 60.));
        assert_eq!(thumb(&wide, 0.5), (20., 65.));
        // A spring that goes past the last stays on it.
        assert_eq!(thumb(&wide, 2.2), (130., 60.));
        assert_eq!(thumb(&[], 0.), (0., 0.));
    }
}
