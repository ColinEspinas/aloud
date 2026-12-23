//! What the words over the screens are drawn with: a surface that can be
//! small and askew for a moment, and words between two pixels.
//!
//! GPUI neither scales nor turns an element, and puts quads, pictures and the
//! lines of a text on whole pixels: what moves slowly trembles. Its paths are
//! exact, so the surfaces are paths.

use fndn::tokens::ShadowLayer;
use gpui::{
    App, Bounds, Corners, DecorationRun, Hsla, LineCap, LineJoin, LineLayout, Path, PathBuilder,
    PathStyle, Pixels, Point, ShapedLine, StrokeOptions, TextAlign, Window, point, px,
};

use super::lines::Line;

/// Something small and askew around a point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Turn {
    pub around: Point<Pixels>,
    pub size: f32,
    /// In degrees.
    pub tilt: f32,
}

impl Turn {
    pub fn at(&self, at: Point<Pixels>) -> Point<Pixels> {
        let (sin, cos) = self.tilt.to_radians().sin_cos();
        let (x, y) = (at.x - self.around.x, at.y - self.around.y);
        point(
            self.around.x + (x * cos - y * sin) * self.size,
            self.around.y + (x * sin + y * cos) * self.size,
        )
    }
}

fn round_area(area: Bounds<Pixels>, radius: f32, turn: &Turn) -> Option<Path> {
    let radius = px(radius).min(area.size.width / 2.).min(area.size.height / 2.);
    // How far the handles of a curve go for it to be a quarter of a circle.
    let handle = radius * (1. - 0.552_28);
    let (left, top, right, bottom) = (area.left(), area.top(), area.right(), area.bottom());
    let mut path = PathBuilder::fill();
    let at = |x: Pixels, y: Pixels| turn.at(point(x, y));
    path.move_to(at(left + radius, top));
    path.line_to(at(right - radius, top));
    path.cubic_bezier_to(
        at(right, top + radius),
        at(right - handle, top),
        at(right, top + handle),
    );
    path.line_to(at(right, bottom - radius));
    path.cubic_bezier_to(
        at(right - radius, bottom),
        at(right, bottom - handle),
        at(right - handle, bottom),
    );
    path.line_to(at(left + radius, bottom));
    path.cubic_bezier_to(
        at(left, bottom - radius),
        at(left + handle, bottom),
        at(left, bottom - handle),
    );
    path.line_to(at(left, top + radius));
    path.cubic_bezier_to(
        at(left + radius, top),
        at(left, top + handle),
        at(left + handle, top),
    );
    path.close();
    path.build().ok()
}

/// Fills `area`, its corners round, wherever it falls between two pixels.
pub fn fill(area: Bounds<Pixels>, radius: f32, color: Hsla, turn: &Turn, window: &mut Window) {
    if let Some(path) = round_area(area, radius, turn) {
        window.paint_path(path, color);
    }
}

/// One of fndn's surfaces, with its elevation.
pub struct Surface<'a> {
    pub area: Bounds<Pixels>,
    pub radius: f32,
    pub turn: Turn,
    pub color: Hsla,
    pub shadows: &'a [ShadowLayer],
    pub opacity: f32,
}

impl Surface<'_> {
    pub fn paint(&self, window: &mut Window) {
        // GPUI's shadows are neither turned nor small: they are soft enough
        // for it not to be seen, but for the hairline.
        let corner = self.turn.at(self.area.origin);
        let opposite = self.turn.at(self.area.bottom_right());
        let middle = point((corner.x + opposite.x) / 2., (corner.y + opposite.y) / 2.);
        let around = Bounds::centered_at(middle, self.area.size.map(|side| side * self.turn.size));
        for layer in self.shadows.iter().rev() {
            let color = Hsla::from(layer.color).opacity(self.opacity);
            if layer.blur > 0. {
                let shadow = fndn::css_shadow(color, layer.x, layer.y, layer.blur, layer.spread);
                let radius = Corners::all(px(self.radius * self.turn.size));
                window.paint_drop_shadows(around, radius, &[shadow]);
            }
        }
        for layer in self.shadows.iter().rev().filter(|layer| layer.blur <= 0.) {
            let color = Hsla::from(layer.color).opacity(self.opacity);
            let edge = self.area.dilate(px(layer.spread));
            fill(edge, self.radius + layer.spread, color, &self.turn, window);
        }
        fill(self.area, self.radius, self.color.opacity(self.opacity), &self.turn, window);
    }
}

/// Where a word is.
pub struct Spot {
    /// Its place, and how far from it it is.
    pub place: Point<Pixels>,
    pub away: Point<Pixels>,
    /// How much it is on whole pixels in its place, to be sharp.
    pub settled: f32,
    /// How high its line is.
    pub high: Pixels,
}

/// A light that goes over words, as fndn's Shimmer: the others are dimmer.
#[derive(Clone, Copy, Debug)]
pub struct Light {
    /// Where it is, and how far it reaches.
    pub at: Pixels,
    pub reach: Pixels,
    /// What the words have of their color away from it.
    pub low: f32,
}

impl Light {
    /// What a letter there has of its color.
    pub fn on(&self, x: Pixels) -> f32 {
        let near = 1. - f32::from((x - self.at).abs()) / f32::from(self.reach).max(1.);
        self.low + (1. - self.low) * near.max(0.)
    }
}

/// Draws a word at the very place it is. GPUI puts letters on whole pixels
/// from top to bottom: one that rises is drawn on the two it is between, as
/// much on each as it is near it.
pub fn word(
    line: &ShapedLine,
    spot: &Spot,
    color: Hsla,
    light: Option<Light>,
    window: &mut Window,
    cx: &mut App,
) {
    let Spot { place, away, settled, high } = *spot;
    if color.a < 0.004 {
        return;
    }
    let scale = window.scale_factor();
    let layout: &LineLayout = line;
    let ascent = (high - layout.ascent - layout.descent) / 2. + layout.ascent;
    // Where its feet are, in pixels: the one above, and what is left.
    let rests = f32::from(place.y + ascent) * scale;
    let feet = rests + (rests.round() - rests) * settled + f32::from(away.y) * scale;
    let (above, between) = (feet.floor(), feet - feet.floor());
    let mut draw = |feet: f32, share: f32| {
        if share < 0.02 {
            return;
        }
        let run = |len: usize, share: f32| DecorationRun {
            len: u32::try_from(len).unwrap_or(u32::MAX),
            color: color.opacity(share),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let runs: Vec<_> = match light {
            None => vec![run(line.text.len(), share)],
            Some(light) => {
                let letters = line.text.char_indices();
                letters
                    .map(|(order, letter)| {
                        let len = letter.len_utf8();
                        let middle = (layout.x_for_index(order) + layout.x_for_index(order + len)) / 2.;
                        run(len, share * light.on(place.x + away.x + middle))
                    })
                    .collect()
            }
        };
        let at = point(place.x + away.x, px(feet / scale) - ascent);
        if let Err(error) = layout.paint(at, high, TextAlign::Left, None, &runs, window, cx) {
            log::debug!("a word couldn't be drawn: {error}");
        }
    };
    draw(above, 1. - between);
    draw(above + 1., between);
}

/// A line of the pen, with round ends.
pub fn pen(line: &[Point<Pixels>], thick: f32) -> Option<Path> {
    let (first, rest) = line.split_first()?;
    let mut path = PathBuilder::default().with_style(PathStyle::Stroke(StrokeOptions {
        line_width: thick,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..StrokeOptions::default()
    }));
    path.move_to(*first);
    for at in rest {
        path.line_to(*at);
    }
    path.build().ok()
}

/// The inside of a line that closes.
pub fn inside(line: &Line) -> Option<Path> {
    let mut path = PathBuilder::fill();
    path.add_polygon(line, true);
    path.build().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_askew_turns_around_its_point() {
        let around = point(px(10.), px(10.));
        let turn = Turn { around, size: 0.5, tilt: 90. };
        assert_eq!(turn.at(around), around);
        let at = turn.at(point(px(30.), px(10.)));
        assert!((f32::from(at.x) - 10.).abs() < 1e-3 && (f32::from(at.y) - 20.).abs() < 1e-3);
        let straight = Turn { around, size: 1., tilt: 0. };
        assert_eq!(straight.at(point(px(33.25), px(7.5))), point(px(33.25), px(7.5)));
    }
}
