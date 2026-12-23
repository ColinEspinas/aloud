//! Where the bar will be once it is let go of: its shape, faint, at that
//! place, under the one that is held.

use crate::{
    motion::{How, Value},
    native::{Native, Screen},
    pill::place::Stand,
    words,
};
use conversation::settings::Place;
use fndn::ActiveTheme as _;
use gpui::{
    AppContext as _, AsyncApp, Bounds, Context, Hsla, IntoElement, ParentElement as _, Render,
    Styled as _, Window, WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowKind,
    WindowOptions, div, point, px, size,
};
use screen::machine::Area;
use std::time::Instant;

/// Around it in its window.
const AROUND: f32 = 2.;
/// How much of fndn's accent it has, inside and at its edge.
const INSIDE: f32 = 0.14;
const AT_EDGE: f32 = 0.45;

/// The place it goes to, and how large it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Goal {
    pub screen: Screen,
    pub place: Place,
    pub long: (f32, f32),
    pub radius: f32,
}

impl Goal {
    fn is_there(&self, other: &Self) -> bool {
        (self.screen, self.place) == (other.screen, other.place)
    }

    /// Where the window is.
    fn window(&self) -> Area {
        let scale = self.screen.scale;
        let rests = Stand::rests(self.place, &self.screen, (super::place::WIDTH, super::place::TALL));
        let (x, y) = (
            rests.at.0 - rests.part.0 * self.long.0 - AROUND,
            rests.at.1 - rests.part.1 * self.long.1 - AROUND,
        );
        let pixels = |points: f32| (points * scale).round() as i32;
        Area {
            x: rests.window.x + pixels(x),
            y: rests.window.y + pixels(y),
            width: pixels(self.long.0 + 2. * AROUND),
            height: pixels(self.long.1 + 2. * AROUND),
        }
    }
}

/// What is drawn of it.
pub struct Print {
    goal: Option<Goal>,
    shown: Value,
}

impl Print {
    pub fn new() -> Self {
        Self { goal: None, shown: Value::new(0.) }
    }

    /// As it is once there, for a picture.
    #[cfg(feature = "pictures")]
    pub fn of(goal: Goal) -> Self {
        Self { goal: Some(goal), shown: Value::new(1.) }
    }
}

impl Render for Print {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shown = self.shown.value(Instant::now());
        if self.shown.moves() {
            window.request_animation_frame();
        }
        let colors = cx.theme().colors();
        let edge = Hsla::from(colors.accent).opacity(AT_EDGE);
        div().size_full().p(px(AROUND)).child(
            div()
                .size_full()
                .rounded(px(self.goal.map_or(0., |goal| goal.radius)))
                .bg(Hsla::from(colors.accent).opacity(INSIDE))
                .border_1()
                .border_color(edge)
                .opacity(shown),
        )
    }
}

/// Its window: no larger than it, and there only while the bar is held.
pub struct Landing {
    window: WindowHandle<Print>,
    native: Native,
    is_there: bool,
}

impl Landing {
    /// Made ahead: there is no time for it once the bar is held.
    pub async fn new(cx: &mut AsyncApp) -> anyhow::Result<Self> {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                point(px(0.), px(0.)),
                size(px(120.), px(40.)),
            ))),
            titlebar: None,
            kind: WindowKind::PopUp,
            focus: false,
            show: false,
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            window_background: WindowBackgroundAppearance::Transparent,
            inactive_frame_interval: None,
            ..Default::default()
        };
        let window = cx
            .update(|cx| {
                cx.open_window(options, |window, cx| {
                    window.set_window_title(words::NAME);
                    cx.new(|_| Print::new())
                })
            })
            .await?;
        let native = window
            .update(cx, |_, window, _| Native::of(window))?
            .ok_or_else(|| anyhow::anyhow!("the system has no window for it"))?;
        native.float();
        native.passes(true);
        Ok(Self { window, native, is_there: false })
    }

    /// Shows it at `goal`, right under the window of the bar, or no longer.
    /// It fades from one place to the other: only the bar moves.
    pub fn shows(&mut self, goal: Option<Goal>, over: Native, cx: &mut AsyncApp) {
        if goal.is_none() && !self.is_there {
            return;
        }
        let now = Instant::now();
        let placed = self.window.update(cx, |print, _, cx| {
            let same = match (&print.goal, &goal) {
                (Some(is), Some(goal)) => is.is_there(goal),
                _ => false,
            };
            if same {
                print.shown.go(1., How::SHOW, now);
                cx.notify();
                return None;
            }
            print.shown.go(0., How::HIDE, now);
            cx.notify();
            if print.shown.value(now) > 0.01 {
                return None;
            }
            print.goal = goal;
            if goal.is_some() {
                print.shown.go(1., How::SHOW, now);
            }
            Some(goal)
        });
        match placed {
            Ok(Some(Some(goal))) => {
                let area = goal.window();
                self.native.place(area);
                // It took the scale of that screen, and a size with it.
                if self.native.area() != Some(area) {
                    self.native.place(area);
                }
                self.native.shows_under(over);
                self.is_there = true;
            }
            Ok(Some(None)) => {
                self.native.show(false);
                self.is_there = false;
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_where_the_bar_will_be() {
        let free = Area { x: 3440, y: -206, width: 1920, height: 1032 };
        let whole = Area { height: 1080, ..free };
        for scale in [1., 1.25] {
            let screen = Screen { whole, free, scale, known: 1 };
            let goal = |place, long| Goal { screen, place, long, radius: 18. }.window();
            let out = ((12. - AROUND) * scale) as i32;
            let first = goal(Place::TopLeft, (36., 36.));
            assert!((first.x - 3440 - out).abs() <= 1 && (first.y + 206 - out).abs() <= 1);
            assert_eq!((first.width, first.height), ((40. * scale) as i32, (40. * scale) as i32));
            let last = goal(Place::BottomRight, (240., 36.));
            assert!((5360 - out - last.x - last.width).abs() <= 1, "{last:?}");
            assert!((826 - out - last.y - last.height).abs() <= 1, "{last:?}");
            let middle = goal(Place::Left, (356., 200.)).middle();
            assert!((middle.y - (-206 + 516)).abs() <= 1, "{middle:?}");
        }
    }
}
