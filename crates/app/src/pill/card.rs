//! What the bar becomes, and what lies under it: how it comes, its parts one
//! after the other, and how it goes.

use super::{Pill, folds::Folds, show::Card};
use crate::{
    legible,
    motion::{How, Value},
};
use conversation::Command;
use fndn::{ActiveTheme as _, IconName, ScrollArea, tokens};
use gpui::{
    AnyElement, Context, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, Pixels,
    StatefulInteractiveElement as _, Styled as _, div, prelude::FluentBuilder as _, px,
};
use std::time::{Duration, Instant};

/// The room a written answer takes: it scrolls.
const TALLEST: f32 = 280.;
/// How long before the first part comes, between two of them, and from how
/// far under their place.
const FIRST: Duration = Duration::from_millis(90);
const APART: Duration = Duration::from_millis(42);
const FROM: f32 = 8.;
/// All of them have come by then.
const THERE: Duration = Duration::from_secs(2);

/// When what is there already at `now` came.
fn long_before(now: Instant) -> Instant {
    now.checked_sub(THERE).unwrap_or(now)
}

/// How the parts of a card come.
pub struct Pops {
    pub since: Instant,
    pub now: Instant,
    pub still: bool,
    /// It can be pressed: it isn't on its way out.
    pub live: bool,
}

impl Pops {
    /// Those of what is there already.
    pub fn there(&self, live: bool) -> Self {
        Self { since: long_before(self.now), live, ..*self }
    }

    /// How much of a part is there, and how far under its place it is.
    fn at(&self, part: u32) -> (f32, f32) {
        let wait = FIRST + APART * part;
        let (mut shown, mut under) = (Value::new(0.), Value::new(FROM));
        shown.go_after(wait, 1., How::SHOW, self.since);
        under.go_after(wait, 0., How::WORD_IN, self.since);
        (
            shown.value(self.now),
            if self.still {
                0.
            } else {
                under.value(self.now)
            },
        )
    }

    pub fn part(&self, part: u32, inside: impl IntoElement) -> AnyElement {
        let (shown, under) = self.at(part);
        div()
            .relative()
            .top(px(under))
            .when(shown < 1., |part| part.opacity(shown))
            .child(inside)
            .into_any_element()
    }

    /// The same, for what is pressed.
    pub fn pressed(&self, part: u32, inside: impl IntoElement) -> AnyElement {
        self.part(part, div().occlude().child(inside))
    }

    fn moves(&self) -> bool {
        self.now < self.since + FIRST + APART * 6 + Duration::from_millis(600)
    }
}

/// A card that is there, or on its way out.
pub struct Piece {
    pub card: Card,
    since: Instant,
    shown: Value,
    pub gone: bool,
}

impl Piece {
    fn pops(&self, still: bool, now: Instant) -> Pops {
        Pops {
            since: self.since,
            now,
            still,
            live: !self.gone,
        }
    }
}

/// The one there is, with those that go.
#[derive(Default)]
pub struct Pieces(pub Vec<Piece>);

impl Pieces {
    pub fn holds(&mut self, card: Option<&Card>, now: Instant) {
        // A question that was over the field, and has it no more, stays there.
        let stays = card.is_some_and(|card| {
            let was = self.0.iter().find(|piece| !piece.gone).and_then(|piece| piece.card.asked());
            matches!((was, card.asked()), (Some(was), Some(asked)) if was.is_as(asked))
        });
        self.0
            .retain_mut(|piece| !(piece.gone && piece.shown.value(now) <= 0.01));
        if let Some(here) = self.0.iter_mut().find(|piece| !piece.gone) {
            match card {
                Some(card) if here.card.is_as(card) => {
                    here.card = card.clone();
                    return;
                }
                _ => {
                    here.gone = true;
                    here.shown.go(0., How::HIDE, now);
                }
            }
        }
        if let Some(Card::One(_)) = card
            && let Some(back) = self.0.iter_mut().find(|piece| matches!(piece.card, Card::One(_)))
        {
            // Called back on its way out, it is the same one.
            back.gone = false;
            back.shown.go(1., How::SHOW, now);
        } else if let Some(card) = card {
            self.0.push(Piece {
                card: card.clone(),
                since: match card {
                    Card::Approval(_) if stays => long_before(now),
                    _ => now,
                },
                shown: Value::new(1.),
                gone: false,
            });
        }
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn moves(&self, still: bool, now: Instant) -> bool {
        self.0
            .iter()
            .any(|piece| piece.gone || piece.pops(still, now).moves())
    }
}

impl Pill {
    /// Each of the parts of the one card, as it is now.
    pub(super) fn parts(
        &mut self,
        still: bool,
        now: Instant,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let (parts, pops, shown): (Vec<_>, _, _) = {
            let mut face = self.face.borrow_mut();
            let face = &mut *face;
            let mut pieces = face.pieces.0.iter_mut();
            let Some(piece) = pieces.find(|piece| matches!(piece.card, Card::One(_))) else {
                face.folds = Folds::default();
                return Vec::new();
            };
            // As it goes, it keeps what it held.
            if let (Card::One(parts), false) = (&piece.card, piece.gone) {
                let anew = face.folds.0.is_empty();
                face.folds.holds(parts.clone(), anew, now);
            }
            let folds = face.folds.0.iter_mut();
            let parts = folds.map(|fold| (fold.part.clone(), fold.now(now), !fold.gone)).collect();
            (parts, piece.pops(still, now), piece.shown.value(now))
        };
        parts
            .into_iter()
            .map(|(part, (high, there), live)| {
                let inside = self.part(&part, high, live && pops.live, &pops, window, cx);
                div().w(px(super::bar::ONE)).opacity(shown * there).child(inside).into_any_element()
            })
            .collect()
    }

    /// Each of the other cards, as it is now.
    pub(super) fn cards(&mut self, still: bool, now: Instant, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let pieces: Vec<(Card, Pops, f32)> = {
            let mut face = self.face.borrow_mut();
            let all = face.pieces.0.iter_mut();
            all.map(|piece| {
                (
                    piece.card.clone(),
                    piece.pops(still, now),
                    piece.shown.value(now),
                )
            })
            .collect()
        };
        pieces
            .into_iter()
            .enumerate()
            .map(|(at, (card, pops, shown))| {
                let inside = match &card {
                    Card::Approval(asked) => self.question(asked, &pops, cx),
                    Card::Step(step) => self.step(step, &pops, cx),
                    Card::Reads(sentence) => self.sentence(sentence, &pops, cx),
                    Card::Told(told) => self.told(told, &pops, cx),
                    Card::Answer(answer) => self.answered(answer, &pops, cx),
                    // It is drawn part by part.
                    Card::One(_) => return div().into_any_element(),
                };
                let corner = self.corner(&card, &pops, cx);
                div()
                    .id(if pops.live { "card".into() } else { ElementId::from(("card-gone", at)) })
                    .relative()
                    .w(px(card.wide()))
                    // The ball is at its corner.
                    .when(!matches!(card, Card::Approval(_) | Card::Reads(_)), |card| card.pl(px(28.)))
                    .opacity(shown)
                    .child(inside)
                    .children(corner.map(|corner| {
                        div()
                            .absolute()
                            .top(px(4.))
                            .right(px(6.))
                            .flex()
                            .child(corner)
                    }))
                    .into_any_element()
            })
            .collect()
    }

    /// What is at the corner of a card: a way to stop what goes on, or to
    /// put it away.
    fn corner(&self, card: &Card, pops: &Pops, cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = cx.theme();
        let language = self.home.read(cx).language();
        let live = pops.live;
        let puts_away = match card {
            Card::Step(step) => {
                self.home.read(cx).shown.agent == conversation::engine::Agent::Ready
                    && (step.action.is_some() || step.wrong)
                    && super::setup::hears(&self.home.read(cx).shown)
            }
            Card::Approval(_) | Card::Reads(_) | Card::One(_) => return None,
            _ => true,
        };
        let stops = self.busy(cx);
        if !stops && !puts_away {
            return None;
        }
        let card = card.clone();
        let button = |id, icon, name: &str| {
            legible::quiet(Self::button(id, icon), theme)
                .tooltip(name.to_string(), None::<String>)
        };
        Some(
            pops.pressed(
                1,
                div()
                    .flex()
                    .gap(px(2.))
                    .when(stops, |corner| {
                        corner.child(
                            Self::stop("stop-card", None, theme)
                                .tooltip(language.pick("Stop", "Arrêter"), None::<String>)
                                .on_click(cx.listener(move |pill, _, _, cx| {
                                    if live {
                                        pill.home.read(cx).tell(Command::Stop);
                                    }
                                })),
                        )
                    })
                    .when(puts_away, |corner| {
                        let name = language.pick("Close", "Fermer");
                        corner.child(button("away", IconName::X, name).on_click(cx.listener(
                            move |pill, _, _, cx| {
                                if !live {
                                    return;
                                }
                                pill.past.puts_away(&card);
                                cx.notify();
                            },
                        )))
                    }),
            ),
        )
    }

    /// The room of the buttons at the corner.
    fn clear(&self, cx: &mut Context<Self>) -> Pixels {
        px(if self.busy(cx) { 74. } else { 44. })
    }

    /// Words to read.
    fn told(&self, told: &str, pops: &Pops, cx: &mut Context<Self>) -> AnyElement {
        div()
            .p(px(tokens::SPACE_3))
            .pt(px(8.))
            .pr(self.clear(cx))
            .text_size(px(tokens::TEXT_SM))
            .line_height(px(19.5))
            .child(pops.part(0, super::written::shown(told, cx)))
            .into_any_element()
    }

    fn answered(&self, answer: &str, pops: &Pops, cx: &mut Context<Self>) -> AnyElement {
        let text = div()
            .id("answer")
            .max_h(px(TALLEST))
            .overflow_y_scroll()
            .track_scroll(&self.answered)
            .child(super::written::shown(answer, cx));
        let text = ScrollArea::element("answer-area", text).tracking(&self.answered);
        div()
            .p(px(tokens::SPACE_3))
            .pt(px(8.))
            .pr(self.clear(cx))
            .text_size(px(tokens::TEXT_SM))
            .line_height(px(19.5))
            .child(pops.part(0, Self::keeps(text, Some(super::SCROLLS), cx)))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_that_changes_stays_and_another_takes_its_place() {
        let start = Instant::now();
        let later = |millis| start + Duration::from_millis(millis);
        let mut pieces = Pieces::default();
        pieces.holds(Some(&Card::Answer("One".into())), start);
        pieces.holds(Some(&Card::Answer("One two".into())), later(100));
        assert_eq!(pieces.0.len(), 1);
        assert_eq!(pieces.0[0].card, Card::Answer("One two".into()));
        pieces.holds(Some(&Card::Told("No network.".into())), later(200));
        assert!(pieces.0[0].gone && !pieces.0[1].gone);
        pieces.holds(None, later(400));
        assert_eq!(pieces.0.len(), 1);
        pieces.holds(None, later(600));
        assert!(pieces.0.is_empty());
    }

    #[test]
    fn a_question_stays_as_the_field_under_it_closes() {
        use crate::pill::{approval::Approval, one};
        use conversation::{Settings, engine::Shown};
        let start = Instant::now();
        let later = |millis| start + Duration::from_millis(millis);
        let mut shown = Shown::default();
        let mut asks = |question: &str| {
            let input = serde_json::json!({ "question": question });
            let ask = agents::Ask { tool: String::new(), input, kind: String::new(), name: String::new() };
            shown.view.asked = Some((ask, false));
            Approval::of(&shown, &Settings::default()).expect("a question")
        };
        let (send, delete) = (asks("Send it?"), asks("Delete it?"));
        let mut pieces = Pieces::default();
        let comes = |pieces: &Pieces, now| pieces.0.last().expect("a card").pops(false, now).at(0).0;
        pieces.holds(Some(&Card::Approval(send.clone())), start);
        assert!(comes(&pieces, later(1)) < 0.1);
        pieces.holds(Some(&Card::One(one::asked_over(Vec::new(), Some(send.clone())))), later(900));
        pieces.holds(Some(&Card::Approval(send)), later(1900));
        assert_eq!(comes(&pieces, later(1901)), 1.);
        // Another comes as it does alone.
        pieces.holds(Some(&Card::Approval(delete)), later(2900));
        assert!(comes(&pieces, later(2901)) < 0.1);
    }

    #[test]
    fn the_parts_come_one_after_the_other() {
        let since = Instant::now();
        let pops = |millis| Pops {
            since,
            now: since + Duration::from_millis(millis),
            still: false,
            live: true,
        };
        assert_eq!(pops(50).at(0), (0., FROM));
        assert!(pops(200).at(0).0 > pops(200).at(1).0);
        let (shown, under) = pops(1200).at(4);
        assert!(shown >= 1. && under.abs() < 0.01 && !pops(1200).moves());
    }
}
