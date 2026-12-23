//! The voices it knows, behind the row that says when it listens: the user's
//! own, and what it does of the others.

use super::{Preferences, SettingRow, rows_of, small};
use conversation::{
    Command, Settings,
    engine::Knows,
    settings::Others,
    voice::How,
};
use fndn::{ActiveTheme as _, Button, ButtonSize, ButtonVariant, Card, IconName, tokens};
use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement as _, IntoElement as _, KeyDownEvent, ParentElement as _,
    Role, StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use speech::Language;

/// Whether only the user is listened to.
pub fn is_alone(knows: &Knows, settings: &Settings) -> bool {
    knows.how.is_some() && settings.others == Others::Alone
}

/// How it knows the user's voice.
fn yours(knows: &Knows, l: Language) -> &'static str {
    match knows.how {
        Some(How::Reading) => l.pick("Learnt from what you read aloud.", "Apprise de ce que vous avez lu à voix haute."),
        Some(How::Talking) => l.pick("Learnt from what you say to it.", "Apprise de ce que vous lui dites."),
        None if knows.learns => l.pick(
            "It is learning it from what you say to it. Until then, it listens to everyone.",
            "Aloud l'apprend de ce que vous lui dites. D'ici là, il écoute tout le monde.",
        ),
        None => l.pick("Not learnt. It listens to everyone.", "Pas encore apprise. Aloud écoute tout le monde."),
    }
}

/// What it does of what the others say.
fn others(knows: &Knows, settings: &Settings, l: Language) -> &'static str {
    if is_alone(knows, settings) {
        l.pick("Left alone. The key works for anyone who holds it.", "Laissés de côté. La touche marche pour qui la tient.")
    } else if settings.others == Others::Alone {
        l.pick("Listened to until it knows your voice.", "Écoutés tant qu'Aloud ne connaît pas votre voix.")
    } else {
        l.pick("Listened to, as you are.", "Écoutés, comme vous.")
    }
}

impl Preferences {
    /// Goes to the voices, or back to the rest.
    pub(super) fn goes_to_voices(&mut self, goes: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.at_voices = goes;
        window.focus(&self.page, cx);
        cx.notify();
    }

    /// The button that opens them, and what the row says meanwhile.
    pub(super) fn voices_button(l: Language, cx: &mut Context<Self>) -> Button {
        small("voices", l.pick("Voices", "Voix"))
            .on_click(cx.listener(|this, _, window, cx| this.goes_to_voices(true, window, cx)))
    }

    pub(super) fn voices(&self, cx: &mut Context<Self>) -> AnyElement {
        let home = self.home.read(cx);
        let l = home.language();
        let (settings, knows, by_hand) = (home.settings.clone(), home.shown.knows.clone(), home.shown.by_hand);
        let colors = cx.theme().colors();
        let tells = |command: fn() -> Command| {
            let home = self.home.clone();
            move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut gpui::App| {
                home.update(cx, |home, cx| {
                    // What is read is in the pill.
                    home.show(cx);
                    home.tell(command());
                });
            }
        };
        let known = knows.how.is_some();
        let some = known || knows.learns;
        let learn = if known { l.pick("Learn again", "Réapprendre") } else { l.pick("Learn", "Apprendre") };
        let learn = small("learn", learn)
            .variant(if some { ButtonVariant::Ghost } else { ButtonVariant::Secondary })
            // It takes a microphone.
            .disabled(by_hand || knows.reads.is_some())
            .on_click(tells(|| Command::LearnVoice));
        let forget = some.then(|| small("forget", l.pick("Forget", "Oublier")).on_click(tells(|| Command::ForgetVoice)));
        let choice = self.select(
            "others",
            [l.pick("Leave alone", "Laisser de côté").into(), l.pick("Listen", "Écouter").into()],
            Some(usize::from(settings.others == Others::Heard)),
            cx,
            |settings, at| settings.others = [Others::Alone, Others::Heard][at],
        );
        let rows = vec![
            SettingRow::new(
                l.pick("You", "Vous"),
                yours(&knows, l),
                div().flex().items_center().gap(px(6.)).child(learn).children(forget),
            ),
            SettingRow::new(l.pick("Everyone else", "Les autres"), others(&knows, &settings, l), choice),
        ];
        let back = Button::new("back")
            .icon(IconName::ArrowLeft)
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::Sm)
            .tooltip(l.pick("Settings", "Réglages"), None::<gpui::SharedString>)
            .on_click(cx.listener(|this, _, window, cx| this.goes_to_voices(false, window, cx)));
        let title = l.pick("Voices it knows", "Les voix qu'Aloud connaît");
        let about = l.pick(
            "A print of a voice is a few hundred numbers, kept on this computer and sent nowhere. The sound isn't kept. It isn't a lock: a recording or a similar voice can pass.",
            "Une empreinte de voix, ce sont quelques centaines de nombres, gardés sur cet ordinateur et envoyés nulle part. Le son n'est pas gardé. Ce n'est pas un verrou\u{a0}: un enregistrement ou une voix proche peut passer.",
        );
        div()
            .id("voices-page")
            .role(Role::Group)
            .aria_label(title)
            .flex()
            .flex_col()
            .gap(px(tokens::SPACE_3))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    this.goes_to_voices(false, window, cx);
                    cx.stop_propagation();
                }
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(tokens::SPACE_2))
                    .child(back)
                    .child(div().line_height(px(20.)).font_weight(FontWeight::SEMIBOLD).child(title)),
            )
            .child(rows_of(Card::new(), rows))
            .child(
                div()
                    .px(px(tokens::SPACE_2))
                    .text_size(px(tokens::TEXT_XS))
                    .line_height(px(17.))
                    .text_color(colors.ink_2)
                    .child(about),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_is_listened_to_is_said_as_it_is() {
        let mut settings = Settings::default();
        let mut knows = Knows::default();
        let said = |knows: &Knows, settings: &Settings| {
            (yours(knows, Language::English), others(knows, settings, Language::English), is_alone(knows, settings))
        };
        let (you, rest, alone) = said(&knows, &settings);
        assert!(you.starts_with("Not learnt") && rest.starts_with("Listened to until") && !alone);
        knows.learns = true;
        assert!(said(&knows, &settings).0.starts_with("It is learning"));
        knows = Knows { how: Some(How::Reading), ..Knows::default() };
        let (you, rest, alone) = said(&knows, &settings);
        assert!(you.contains("read aloud") && rest.starts_with("Left alone") && alone);
        settings.others = Others::Heard;
        assert_eq!(said(&knows, &settings).1, "Listened to, as you are.");
    }
}
