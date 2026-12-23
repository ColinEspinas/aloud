//! A recording as it plays: what was heard is dark, what is to come is
//! light.

use fndn::{
    ActiveTheme as _,
    motion::{CubicBezier, faded},
};
use gpui::{
    App, Bounds, IntoElement, RenderOnce, Styled as _, Window, canvas, fill, point, px, size,
};
use speech::samples::BARS;

/// As tall as a line of text, whatever is said.
pub const HEIGHT: f32 = 16.;
const BAR: f32 = 1.5;
const GAP: f32 = 2.;
/// A bar is never less than this share of the height: silence is a line.
const LEAST: f32 = 0.14;
/// How dark what is to come is.
const TO_COME: f32 = 0.28;
/// The bars rise one after the other, in seconds.
const RISE: f32 = 0.32;
const AFTER: f32 = 0.005;
const CURVE: CubicBezier = CubicBezier { x1: 0.2, y1: 0.9, x2: 0.25, y2: 1.12 };

#[derive(IntoElement)]
pub struct Wave {
    bars: [f32; BARS],
    /// How much of it was heard, from 0 to 1.
    heard: f32,
    /// For how long it has been there, in seconds.
    age: f32,
}

impl Wave {
    pub fn new(bars: [f32; BARS], heard: f32, age: f32) -> Self {
        Self { bars, heard, age }
    }
}

/// How dark the bar at `at` is, once `heard` of the recording was.
fn ink(at: usize, heard: f32) -> f32 {
    TO_COME + (1. - TO_COME) * (heard * BARS as f32 - at as f32).clamp(0., 1.)
}

impl RenderOnce for Wave {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        window.request_animation_frame();
        let color = cx.theme().colors().ink;
        let still = cx.theme().reduced_motion();
        canvas(
            |_, _, _| (),
            move |bounds, (), window, _| {
                for (at, bar) in self.bars.into_iter().enumerate() {
                    let since = (self.age - at as f32 * AFTER) / RISE;
                    let risen = if still { 1. } else { CURVE.ease(since) };
                    let tall = HEIGHT * bar.clamp(LEAST, 1.) * (0.12 + 0.88 * risen);
                    let corner = bounds.origin
                        + point(px(at as f32 * (BAR + GAP)), px((HEIGHT - tall) / 2.));
                    let bar = Bounds::new(corner, size(px(BAR), px(tall)));
                    let shown = ink(at, self.heard) * risen.clamp(0., 1.);
                    window.paint_quad(fill(bar, faded(color, shown)).corner_radii(px(BAR / 2.)));
                }
            },
        )
        .flex_none()
        .w(px(BARS as f32 * (BAR + GAP) - GAP))
        .h(px(HEIGHT))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_heard_is_dark_and_what_is_to_come_light() {
        assert_eq!(ink(0, 0.), TO_COME);
        assert_eq!(ink(10, 0.5), 1.);
        assert_eq!(ink(BARS - 1, 0.5), TO_COME);
        assert_eq!(ink(BARS - 1, 1.), 1.);
        // The one being heard is on its way.
        let halfway = 10.5 / BARS as f32;
        assert!((ink(10, halfway) - (TO_COME + (1. - TO_COME) / 2.)).abs() < 1e-3);
    }
}
