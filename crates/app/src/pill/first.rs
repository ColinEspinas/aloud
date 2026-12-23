//! What taking notes asks of the user, said once, before the first ones.

use super::{Pill, card::Pops};
use agents::Answer;
use fndn::{ActiveTheme as _, Button, ButtonSize, ButtonVariant, tokens};
use gpui::{AnyElement, Context, IntoElement as _, ParentElement as _, Styled as _, div, px};
use speech::Language;

pub fn title(language: Language) -> &'static str {
    language.pick("Tell the others first", "Prévenez d'abord les autres")
}

/// What it says: what was `asked` out loud, then why, and where it goes.
pub fn why(asked: &str, agent: &str, language: Language) -> String {
    let why = match language {
        Language::English => format!(
            "In many countries, France among them, they must know and agree. The sound isn't kept. The text goes to \
             {agent}, for the notes and your questions."
        ),
        Language::French => format!(
            "Dans beaucoup de pays, dont la France, ils doivent le savoir et être d'accord. Le son n'est pas gardé. \
             Le texte est envoyé à {agent}, pour les notes et vos questions."
        ),
    };
    format!("{asked} {why}")
}

impl Pill {
    pub(super) fn first(&self, why: &str, pops: &Pops, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        let language = self.home.read(cx).language();
        let live = pops.live;
        let answer = |answer: Answer| {
            cx.listener(move |pill: &mut Self, _: &gpui::ClickEvent, _, cx| {
                if live {
                    pill.answers(answer, cx);
                }
            })
        };
        let (not_now, start) = (answer(Answer::Deny), answer(Answer::Allow));
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(tokens::SPACE_1))
                    .p(px(tokens::SPACE_3))
                    .pt(px(8.))
                    .child(pops.part(0, self.title(title(language).into(), cx)))
                    .child(
                        pops.part(
                            1,
                            div()
                                .text_size(px(tokens::TEXT_SM))
                                .line_height(px(19.5))
                                .text_color(colors.ink_2)
                                .child(why.to_string()),
                        ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(6.))
                    .px(px(8.))
                    .pb(px(8.))
                    .child(
                        pops.pressed(
                            2,
                            Button::new("not-now")
                                .label(language.pick("Not now", "Pas maintenant"))
                                .variant(ButtonVariant::Ghost)
                                .size(ButtonSize::Sm)
                                .on_click(not_now),
                        ),
                    )
                    .child(
                        pops.pressed(
                            3,
                            Button::new("start")
                                .label(language.pick("Start", "Commencer"))
                                .variant(ButtonVariant::Primary)
                                .size(ButtonSize::Sm)
                                .on_click(start),
                        ),
                    ),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_is_written_down_and_where_it_goes_is_said_in_both_languages() {
        for (language, sound) in
            [(Language::English, "The sound isn't kept"), (Language::French, "Le son n'est pas gardé")]
        {
            let all = why("Do the others know?", "Claude", language);
            assert!(all.starts_with("Do the others know? "), "as it is asked out loud: {all}");
            assert!(all.contains("France") && all.contains(sound) && all.contains("Claude"), "{all}");
        }
    }
}
