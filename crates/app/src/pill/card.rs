//! What the bar becomes, and what lies under it: how it comes, its parts one
//! after the other, and how it goes.

use super::{Pill, show::Card};
use crate::motion::{How, Value};
use conversation::Command;
use fndn::{IconName, ScrollArea, tokens};
use gpui::{
    AnyElement, Context, InteractiveElement as _, IntoElement, ParentElement as _, Pixels,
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

/// How the parts of a card come.
pub struct Pops {
    pub since: Instant,
    pub now: Instant,
    pub still: bool,
    /// It can be pressed: it isn't on its way out.
    pub live: bool,
}

impl Pops {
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

    /// The same, for what is pressed or scrolled: held there, the bar stays
    /// where it is.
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
        if let Some(card) = card {
            self.0.push(Piece {
                card: card.clone(),
                since: now,
                shown: Value::new(1.),
                gone: false,
            });
        }
    }

    pub fn moves(&self, still: bool, now: Instant) -> bool {
        self.0
            .iter()
            .any(|piece| piece.gone || piece.pops(still, now).moves())
    }
}

impl Pill {
    /// Each of the cards, as it is now.
    pub(super) fn cards(
        &mut self,
        still: bool,
        now: Instant,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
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
            .map(|(card, pops, shown)| {
                let inside = match &card {
                    Card::Approval(asked) => self.approval(asked, &pops, cx),
                    Card::Step(step) => self.step(step, &pops, cx),
                    Card::Told(told) => self.told(told, &pops, cx),
                    Card::Answer(answer) => self.answered(answer, &pops, cx),
                    Card::Writes => return self.field(&pops, shown, window, cx),
                };
                let corner = self.corner(&card, &pops, cx);
                div()
                    .id(if pops.live { "card" } else { "card-gone" })
                    .relative()
                    .w(px(super::bar::CARD))
                    // The ball is at its corner.
                    .pl(px(36.))
                    .opacity(shown)
                    .child(inside)
                    .children(corner.map(|corner| {
                        div()
                            .absolute()
                            .top(px(8.))
                            .right(px(8.))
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
        let language = self.home.read(cx).language();
        let live = pops.live;
        let puts_away = match card {
            Card::Step(step) => {
                self.home.read(cx).shown.agent == conversation::engine::Agent::Ready
                    && (step.action.is_some() || step.wrong)
                    && super::setup::hears(&self.home.read(cx).shown)
            }
            Card::Writes => return None,
            _ => true,
        };
        let stops = !matches!(card, Card::Approval(_)) && self.busy(cx);
        if !stops && !puts_away {
            return None;
        }
        let card = card.clone();
        let button = |id, icon, name: &str| {
            Self::button(id, icon)
                .muted()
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
                            button(
                                "stop-card",
                                IconName::Stop,
                                language.pick("Stop", "Arrêter"),
                            )
                            .on_click(cx.listener(
                                move |pill, _, _, cx| {
                                    if live {
                                        pill.home.read(cx).tell(Command::Stop);
                                    }
                                },
                            )),
                        )
                    })
                    .when(puts_away, |corner| {
                        let name = match card {
                            Card::Approval(_) => language.pick("Deny", "Refuser"),
                            _ => language.pick("Close", "Fermer"),
                        };
                        corner.child(button("away", IconName::X, name).on_click(cx.listener(
                            move |pill, _, _, cx| {
                                if !live {
                                    return;
                                }
                                if let Card::Approval(_) = card {
                                    pill.answers(agents::Answer::Deny, cx);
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
            .pr(self.clear(cx))
            .text_size(px(tokens::TEXT_SM))
            .line_height(px(19.5))
            .child(pops.pressed(0, text))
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
