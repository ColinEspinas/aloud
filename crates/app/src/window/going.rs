//! The page of one of what is under way: what it is at, what it sees of its
//! window, and what ends it.

use super::side::{again, end_button, icon_of, meta_of};
use crate::home::Home;
use conversation::{
    Command,
    under_way::{Peek, Stands, UnderWay, What},
};
use fndn::{ActiveTheme as _, Button, ButtonSize, EmptyState, EmptyStateSize, IconName, tokens};
use gpui::{
    AnyElement, Context, Entity, InteractiveElement as _, IntoElement, ObjectFit,
    ParentElement as _, Render, RenderImage, Role, StatefulInteractiveElement as _, Styled as _,
    StyledImage as _, Task, Window, div, img, prelude::FluentBuilder as _, px, relative,
};
use std::sync::Arc;

pub struct Going {
    home: Entity<Home>,
    id: u64,
    /// What it sees, and the picture made of it.
    seen: Option<(Peek, Arc<RenderImage>)>,
    counts: Option<Task<()>>,
}

impl Going {
    pub fn new(home: Entity<Home>, id: u64, cx: &mut Context<Self>) -> Self {
        // What it sees is made for as long as someone looks.
        home.read(cx).tell(Command::Peek(Some(id)));
        cx.on_release(|this, cx| {
            this.home.read(cx).tell(Command::Peek(None));
            if let Some((_, picture)) = this.seen.take() {
                cx.drop_image(picture, None);
            }
        })
        .detach();
        cx.observe(&home, |_, _, cx| cx.notify()).detach();
        Self {
            home,
            id,
            seen: None,
            counts: None,
        }
    }

    /// The picture of what it sees now.
    fn sees(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Arc<RenderImage>> {
        let peek = self
            .home
            .read(cx)
            .shown
            .peek
            .as_ref()
            .filter(|peek| peek.id == self.id);
        // The last one stays while the next is made.
        if let Some(peek) = peek
            && self
                .seen
                .as_ref()
                .is_none_or(|(before, _)| !Arc::ptr_eq(&before.pixels, &peek.pixels))
            && let Some(picture) = picture(peek)
        {
            let before = self.seen.replace((peek.clone(), Arc::new(picture)));
            if let Some((_, before)) = before {
                let _ = window.drop_image(before);
            }
        }
        self.seen.as_ref().map(|(_, picture)| picture.clone())
    }
}

/// `peek`, as GPUI draws one.
fn picture(peek: &Peek) -> Option<RenderImage> {
    let picture = image::RgbaImage::from_raw(peek.wide, peek.high, peek.pixels.to_vec())?;
    Some(RenderImage::new([image::Frame::new(picture)]))
}

impl Render for Going {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = self.home.read(cx).language();
        let one = self
            .home
            .read(cx)
            .shown
            .under_way
            .iter()
            .find(|one| one.id == self.id)
            .cloned();
        let Some(one) = one else {
            return div().flex().flex_1().items_center().justify_center().child(
                EmptyState::new(l.pick("It's over", "C'est fini"))
                    .icon(IconName::Check)
                    .size(EmptyStateSize::Block),
            );
        };
        self.counts = matches!(one.what, What::Notes { .. }).then(|| again(cx));
        let picture = self.sees(window, cx);
        let colors = cx.theme().colors();
        let id = self.id;
        let shows = Button::new("show-me")
            .label(l.pick("Show me", "Voir"))
            .size(ButtonSize::Sm)
            .on_click(
                cx.listener(move |this, _, _, cx| this.home.read(cx).tell(Command::ShowMe(id))),
            );
        // Notes and a reminder have no window to bring forward.
        let shown = matches!(one.what, What::Behind { .. } | What::Watch | What::Lesson);
        let end = end_button("end-it", &one, l).map(|end| {
            end.size(ButtonSize::Sm).on_click(
                cx.listener(move |this, _, _, cx| this.home.read(cx).tell(Command::End(id))),
            )
        });
        let notes = matches!(one.what, What::Notes { .. })
            .then(|| self.home.read(cx).shown.notes.clone())
            .flatten()
            .map(|notes| super::entry::written(&notes, l, window, cx));
        let head = div()
            .flex()
            .items_center()
            .gap(px(tokens::SPACE_3))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(super::entry::heading(one.name.clone(), "going-title"))
                    .child(super::entry::under(about(&one, l), cx)),
            )
            .when(shown, |head| head.child(shows))
            .children(end);
        let page = div()
            .id("going-page")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .px(px(28.))
            .pt(px(tokens::SPACE_5))
            .pb(px(tokens::SPACE_5))
            .gap(px(tokens::SPACE_4))
            .child(head)
            .when(!one.now.is_empty(), |page| {
                page.child(
                    div()
                        .id("going-now")
                        .role(Role::Status)
                        .aria_label(one.now.clone())
                        .flex()
                        .items_center()
                        .gap(px(tokens::SPACE_2))
                        .text_color(if one.stands == Stands::Failed {
                            colors.red
                        } else {
                            colors.ink
                        })
                        .child(icon_of(&one, cx))
                        .child(one.now.clone()),
                )
            })
            .children(notes)
            .children(picture.map(|picture| seen(picture, &one, cx)));
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(page)
    }
}

/// What it sees, whole, no larger than it was made.
fn seen(picture: Arc<RenderImage>, one: &UnderWay, cx: &Context<Going>) -> AnyElement {
    let size = picture.size(0);
    let (wide, high) = (size.width.0 as f32, size.height.0 as f32);
    let window = match &one.what {
        What::Behind { window } => window.clone(),
        _ => one.name.clone(),
    };
    div()
        .id("seen")
        .role(Role::Image)
        .aria_label(window)
        .flex_shrink(1.)
        .min_h_0()
        .w_full()
        .max_w(px(wide))
        .aspect_ratio(wide / high.max(1.))
        .rounded(px(tokens::RADIUS_CONTROL))
        .border_1()
        .border_color(cx.theme().colors().line)
        .overflow_hidden()
        .child(
            img(picture)
                .size_full()
                .max_w(relative(1.))
                .object_fit(ObjectFit::Contain)
                .rounded(px(tokens::RADIUS_CONTROL)),
        )
        .into_any_element()
}

/// What is under its name: the window it works in, how far it is.
fn about(one: &UnderWay, l: speech::Language) -> String {
    let window = match &one.what {
        What::Behind { window } => window.as_str(),
        _ => "",
    };
    let meta = match (&one.what, one.stands) {
        (What::Watch, Stands::Goes) => l.pick("It tells you when", "Il vous le dira").into(),
        (What::Reminder { .. }, Stands::Goes) => {
            let at = meta_of(one, l);
            l.pick(
                format!("It tells you at {at}"),
                format!("Il vous le dira à {at}"),
            )
        }
        _ => meta_of(one, l),
    };
    [window, meta.as_str()]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use speech::Language;

    #[test]
    fn what_is_under_the_name_is_where_it_works_and_how_far_it_is() {
        let one = |what, far| UnderWay {
            id: 1,
            what,
            name: "Filling in the form".into(),
            now: String::new(),
            far,
            stands: Stands::Goes,
        };
        let behind = one(
            What::Behind {
                window: "A form".into(),
            },
            Some((4, 6)),
        );
        assert_eq!(about(&behind, Language::English), "A form, 4 of 6");
        assert_eq!(
            about(&one(What::Watch, None), Language::French),
            "Il vous le dira"
        );
    }

    #[test]
    fn a_picture_that_isnt_whole_isnt_shown() {
        let peek = |pixels: usize| Peek {
            id: 1,
            wide: 2,
            high: 2,
            pixels: vec![0; pixels].into(),
        };
        assert!(picture(&peek(16)).is_some());
        assert!(picture(&peek(12)).is_none());
    }
}
