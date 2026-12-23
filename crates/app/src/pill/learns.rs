//! The user's voice while it is learnt: what they read aloud, and how much of
//! the download is there under it.

use super::{Pill, bar, card::Pops};
use conversation::{
    Command,
    engine::{Reads, Shown},
};
use fndn::{ActiveTheme as _, Button, ButtonSize, ButtonVariant, Progress, ProgressSize, tabular_figures, tokens};
use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement as _, IntoElement as _, ParentElement as _, Role,
    StatefulInteractiveElement as _, Styled as _, div, prelude::FluentBuilder as _, px,
};
use speech::Language;

/// What is left at the right of what is read.
const AFTER: f32 = 10.;

/// A sentence to read aloud.
#[derive(Clone, Debug, PartialEq)]
pub struct Sentence {
    pub reads: Reads,
    comes: Option<Option<f32>>,
}

impl Sentence {
    pub fn of(shown: &Shown) -> Option<Self> {
        let reads = shown.knows.reads.clone()?;
        Some(Self { reads, comes: comes(shown) })
    }

    fn title(&self, language: Language) -> &'static str {
        if self.reads.again {
            language.pick("I heard someone else too. Once more?", "Quelqu'un d'autre a parlé. Encore ?")
        } else {
            language.pick("Read this aloud", "Lisez ceci à voix haute")
        }
    }

    /// All of its words, for who doesn't see it.
    pub fn read(&self, language: Language) -> String {
        [self.title(language), &self.reads.text].join("\n")
    }
}

/// How much is there of what is downloaded, when something is.
pub fn comes(shown: &Shown) -> Option<Option<f32>> {
    let alone = shown.knows.comes.map(Some);
    alone.or_else(|| (!shown.coming.is_empty()).then_some(shown.downloading))
}

impl Pill {
    pub(super) fn sentence(&self, sentence: &Sentence, pops: &Pops, cx: &mut Context<Self>) -> AnyElement {
        let language = self.home.read(cx).language();
        let colors = cx.theme().colors();
        let live = pops.live;
        let Reads { text, at, of, again } = &sentence.reads;
        let title = sentence.title(language).replace(" ?", "\u{a0}?");
        let count = (!again).then(|| language.pick(format!("{at} of {of}"), format!("{at} sur {of}")));
        let title = div()
            .flex()
            .gap(px(tokens::SPACE_2))
            .py(px(4.))
            .text_size(px(tokens::TEXT_SM))
            .line_height(px(20.))
            .child(div().min_w_0().font_weight(FontWeight::MEDIUM).child(title))
            .children(count.map(|count| div().flex_none().text_color(colors.ink_2).child(count)));
        let skip = Button::new("skip")
            .label(language.pick("Skip", "Passer"))
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::Sm)
            .on_click(cx.listener(move |pill, _, _, cx| {
                if live {
                    pill.home.read(cx).tell(Command::SkipSentence);
                }
            }));
        // The one that comes takes the place of the one before, and nothing
        // else moves.
        let pops_in = Pops { since: self.sentence.max(pops.since), ..*pops };
        let text = div().text_size(px(tokens::TEXT_MD)).line_height(px(22.)).child(text.clone());
        div()
            .id("sentence")
            .role(Role::Group)
            .aria_label(sentence.read(language))
            .w(px(bar::ONE))
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(tokens::SPACE_2))
                    .p(px(4.))
                    .pl(px(bar::TO_WORDS))
                    .child(div().flex_1().min_w_0().child(pops.part(0, title)))
                    .child(div().flex_none().child(pops.pressed(1, skip))),
            )
            .child(div().pl(px(bar::TO_WORDS)).pr(px(AFTER)).pt(px(2.)).pb(px(12.)).child(pops_in.part(2, text)))
            .when_some(sentence.comes, |all, comes| all.child(self.comes(comes, 3, pops, cx)))
            .into_any_element()
    }

    /// How much of the download is there, under a card that is about something
    /// else.
    pub(super) fn comes(&self, far: Option<f32>, part: u32, pops: &Pops, cx: &Context<Self>) -> AnyElement {
        let language = self.home.read(cx).language();
        let colors = cx.theme().colors();
        let name = language.pick("Downloading", "Téléchargement");
        let much = far.map(|far| {
            let much = (far.clamp(0., 1.) * 100.) as u32;
            language.pick(format!("{much}%"), format!("{much}\u{a0}%"))
        });
        let line = div()
            .flex()
            .items_center()
            .gap(px(tokens::SPACE_3))
            .pl(px(bar::TO_WORDS))
            .pr(px(AFTER + 4.))
            .py(px(10.))
            .text_size(px(tokens::TEXT_XS))
            .line_height(px(17.))
            .text_color(colors.ink_2)
            .child(name)
            .child(div().flex_1().child(Progress::new("comes", far).named(name).size(ProgressSize::Sm)))
            // Its place is that of the longest, for the bar not to move.
            .children(much.map(|much| {
                div().w(px(34.)).flex().justify_end().font_features(tabular_figures()).child(much)
            }));
        div().mx(px(4.)).border_t_1().border_color(colors.line).child(div().mx(px(-4.)).child(pops.part(part, line))).into_any_element()
    }
}
