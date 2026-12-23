//! The choice of the companion: the four there are, alive, each over its
//! name.

use crate::{
    home::Home,
    orb::{Cast, Mood, Orb},
};
use conversation::settings::Orb as Kind;
use fndn::{ActiveTheme as _, SegmentedControl, motion, tokens};
use gpui::{
    Context, Entity, InteractiveElement as _, IntoElement, MouseMoveEvent, ParentElement as _,
    Pixels, Point, Render, StatefulInteractiveElement as _, Styled as _, Task, Window, canvas, div,
    px,
};
use speech::Language;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

const KINDS: [Kind; 4] = [Kind::Drop, Kind::Veil, Kind::Mochi, Kind::Nebula];
/// How wide one is, and the chosen one.
const ACROSS: f32 = 36.;
const CHOSEN: f32 = 44.;
/// Room for them to hop.
const HEIGHT: f32 = 84.;
/// How long one is glad to be chosen.
const GLAD: Duration = Duration::from_millis(1500);

struct Companion {
    orb: RefCell<Orb>,
    middle: Cell<Point<Pixels>>,
}

pub struct Companions {
    home: Entity<Home>,
    them: Rc<[Companion; 4]>,
    /// Scrolled away, they aren't drawn: they wait for the next time they
    /// are.
    seen: Rc<Cell<bool>>,
    /// They look at the pointer when it is near.
    pointer: Option<Point<Pixels>>,
    glad: Option<Task<()>>,
    next: Option<Task<()>>,
}

impl Companions {
    pub fn new(home: Entity<Home>, cx: &mut Context<Self>) -> Self {
        cx.observe(&home, |_, _, cx| cx.notify()).detach();
        let them = KINDS.map(|kind| {
            let mut orb = Orb::new(kind);
            orb.feels(Mood::Waits);
            Companion {
                orb: RefCell::new(orb),
                middle: Cell::default(),
            }
        });
        Self {
            home,
            them: Rc::new(them),
            seen: Rc::new(Cell::new(true)),
            pointer: None,
            glad: None,
            next: None,
        }
    }

    fn choose(&mut self, at: usize, cx: &mut Context<Self>) {
        if KINDS[at] == self.home.read(cx).settings.orb {
            // Not another, but it was still pressed.
            self.them[at].orb.borrow_mut().is_pushed();
            cx.notify();
            return;
        }
        for (other, companion) in self.them.iter().enumerate() {
            let mood = if other == at {
                Mood::Pleased
            } else {
                Mood::Waits
            };
            companion.orb.borrow_mut().feels(mood);
        }
        self.glad = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(GLAD).await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                this.them[at].orb.borrow_mut().feels(Mood::Waits);
                cx.notify();
            });
        }));
        self.home.update(cx, |home, cx| {
            home.change(|settings| settings.orb = KINDS[at], cx);
        });
        cx.notify();
    }

    /// They live on, and are drawn again when one of them needs it.
    fn live(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (now, still) = (Instant::now(), cx.theme().reduced_motion());
        let mut next: Option<Duration> = None;
        for companion in self.them.iter() {
            let mut orb = companion.orb.borrow_mut();
            let middle = companion.middle.get();
            orb.keeps_still(still);
            orb.looks_at(self.pointer.map(|at| {
                (
                    f32::from(at.x - middle.x) / ACROSS,
                    f32::from(at.y - middle.y) / ACROSS,
                )
            }));
            orb.lives(now);
            let rests = orb.rests();
            next = next.into_iter().chain(rests).min();
        }
        self.next = None;
        match next {
            Some(Duration::ZERO) if self.seen.get() => window.request_animation_frame(),
            Some(rest) if self.seen.get() => {
                self.next = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(rest).await;
                    let _ = this.update(cx, |_, cx| cx.notify());
                }));
            }
            _ => {}
        }
    }
}

fn name(kind: Kind, l: Language) -> &'static str {
    match kind {
        Kind::Drop => l.pick("Drop", "Goutte"),
        Kind::Veil => l.pick("Veil", "Voile"),
        Kind::Mochi => l.pick("Mochi", "Mochi"),
        Kind::Nebula => l.pick("Nebula", "Nébuleuse"),
    }
}

impl Render for Companions {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.live(window, cx);
        let home = self.home.read(cx);
        let (l, chosen) = (home.language(), home.settings.orb);
        let chosen = KINDS
            .iter()
            .position(|kind| *kind == chosen)
            .unwrap_or_default();
        let this = cx.entity();
        let cells: Vec<_> = (0..KINDS.len())
            .map(|at| {
                let grown = motion::follow(
                    ("companion", at),
                    if at == chosen { 1. } else { 0. },
                    motion::Timing::GLIDE,
                    window,
                    cx,
                );
                let across = ACROSS + (CHOSEN - ACROSS) * grown;
                let (them, seen, this) = (self.them.clone(), self.seen.clone(), this.clone());
                div()
                    .id(at)
                    .flex_1()
                    .h_full()
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| this.choose(at, cx)))
                    .child(
                        canvas(
                            |_, _, _| {},
                            move |place, (), window, cx| {
                                let shows = window.content_mask().bounds.intersects(&place);
                                if at == 0 && shows != seen.replace(shows) && shows {
                                    this.update(cx, |_, cx| cx.notify());
                                }
                                let middle = place.center();
                                them[at].middle.set(middle);
                                if shows {
                                    let cast = Cast {
                                        middle,
                                        across,
                                        pull: (0., 0.),
                                        opacity: 1.,
                                    };
                                    them[at].orb.borrow_mut().paint(cast, window, cx);
                                }
                            },
                        )
                        .size_full(),
                    )
            })
            .collect();
        div()
            .flex()
            .flex_col()
            .w_full()
            .gap(px(tokens::SPACE_1))
            .child(
                div()
                    .id("companions")
                    .flex()
                    .h(px(HEIGHT))
                    .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                        this.pointer = Some(event.position);
                        cx.notify();
                    }))
                    .on_hover(cx.listener(|this, over, _, cx| {
                        if !over {
                            this.pointer = None;
                            cx.notify();
                        }
                    }))
                    .children(cells),
            )
            .child(
                KINDS
                    .iter()
                    .fold(SegmentedControl::new("orb", chosen), |control, kind| {
                        control.option(name(*kind, l))
                    })
                    .fill()
                    .on_change(move |at, _, cx| this.update(cx, |this, cx| this.choose(at, cx))),
            )
    }
}
