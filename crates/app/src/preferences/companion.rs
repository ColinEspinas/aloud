//! The companion, small and alive: beside its name in the settings, and
//! where the user asks it something.

use crate::{
    home::Home,
    orb::{Cast, Mood, Orb},
};
use conversation::settings::Orb as Kind;
use fndn::ActiveTheme as _;
use gpui::{Context, Entity, IntoElement, Render, Styled as _, Task, Window, canvas, px};
use speech::Language;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

pub const KINDS: [Kind; 4] = [Kind::Drop, Kind::Veil, Kind::Mochi, Kind::Nebula];
/// How long it is glad to be chosen.
const GLAD: Duration = Duration::from_millis(1500);
/// How much of its room its body takes: its light goes further.
const BODY: f32 = 0.86;

pub fn name(kind: Kind, l: Language) -> &'static str {
    match kind {
        Kind::Drop => l.pick("Drop", "Goutte"),
        Kind::Veil => l.pick("Veil", "Voile"),
        Kind::Mochi => l.pick("Mochi", "Mochi"),
        Kind::Nebula => l.pick("Nebula", "Nébuleuse"),
    }
}

pub struct Companion {
    home: Entity<Home>,
    /// How wide its room is.
    across: f32,
    is: Kind,
    orb: Rc<RefCell<Orb>>,
    /// Scrolled away, it isn't drawn: it waits for the next time it is.
    seen: Rc<Cell<bool>>,
    glad: Option<Task<()>>,
    next: Option<Task<()>>,
}

impl Companion {
    pub fn new(home: Entity<Home>, across: f32, cx: &mut Context<Self>) -> Self {
        cx.observe(&home, |this, _, cx| this.follows(cx)).detach();
        let is = home.read(cx).settings.orb;
        let mut orb = Orb::new(is);
        orb.feels(Mood::Waits);
        Self {
            home,
            across,
            is,
            orb: Rc::new(RefCell::new(orb)),
            seen: Rc::new(Cell::new(true)),
            glad: None,
            next: None,
        }
    }

    /// Becomes the one that was chosen.
    fn follows(&mut self, cx: &mut Context<Self>) {
        let chosen = self.home.read(cx).settings.orb;
        if chosen == self.is {
            return;
        }
        self.is = chosen;
        {
            let mut orb = self.orb.borrow_mut();
            orb.is_made_of(chosen);
            orb.feels(Mood::Pleased);
        }
        self.glad = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(GLAD).await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                this.orb.borrow_mut().feels(Mood::Waits);
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// It lives on, and is drawn again when it needs it.
    fn lives(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rests = {
            let mut orb = self.orb.borrow_mut();
            orb.keeps_still(cx.theme().reduced_motion());
            orb.lives(Instant::now());
            orb.rests()
        };
        self.next = None;
        match rests {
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

impl Render for Companion {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.lives(window, cx);
        let (orb, seen, this, across) = (
            self.orb.clone(),
            self.seen.clone(),
            cx.entity(),
            self.across,
        );
        canvas(
            |_, _, _| {},
            move |place, (), window, cx| {
                let shows = window.content_mask().bounds.intersects(&place);
                if shows != seen.replace(shows) && shows {
                    this.update(cx, |_, cx| cx.notify());
                }
                if shows {
                    let cast = Cast {
                        middle: place.center(),
                        across: across * BODY,
                        pull: (0., 0.),
                        opacity: 1.,
                    };
                    orb.borrow_mut().paint(cast, window, cx);
                }
            },
        )
        .flex_none()
        .size(px(across))
    }
}
