//! The colours of the buttons that are over the screen, where those fndn gives
//! them can't be read well enough: others of fndn's own.

use fndn::{Button, ButtonVariant, Mode, Theme, motion::mix, tokens::Palette};
use gpui::Rgba;

/// A button that is quiet until the pointer is on it.
pub fn quiet(button: Button, theme: &Theme) -> Button {
    button.muted().resting(theme.colors().ink_2)
}

/// The button of a yes, in the accent of the theme.
pub fn yes(button: Button, theme: &Theme) -> Button {
    let (fill, hovered, words) = accent(theme.mode(), theme.colors());
    button.variant(ButtonVariant::Accent).filled(fill, hovered).resting(words)
}

/// Its fill, at rest and under the pointer, and its words.
fn accent(mode: Mode, colors: &Palette) -> (Rgba, Rgba, Rgba) {
    match mode {
        Mode::Light => {
            let fill = colors.accent_ink;
            (fill, mix(fill, colors.ink, 0.15), colors.on_accent)
        }
        Mode::Dark => (colors.accent, colors.accent_ink, colors.on_ink),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fndn::tokens::{DARK, LIGHT};

    /// How much lighter one is than the other, as WCAG counts it.
    fn contrast(one: Rgba, other: Rgba) -> f32 {
        let light = |color: Rgba| {
            let [r, g, b] = [color.r, color.g, color.b].map(|part| {
                if part <= 0.040_45 {
                    part / 12.92
                } else {
                    ((part + 0.055) / 1.055).powf(2.4)
                }
            });
            0.2126 * r + 0.7152 * g + 0.0722 * b + 0.05
        };
        let (one, other) = (light(one), light(other));
        one.max(other) / one.min(other)
    }

    #[test]
    fn what_is_on_the_buttons_can_be_read() {
        for (mode, colors) in [(Mode::Light, &LIGHT), (Mode::Dark, &DARK)] {
            let (fill, hovered, words) = accent(mode, colors);
            for fill in [fill, hovered] {
                assert!(contrast(fill, words) >= 4.5, "{mode:?}: {}", contrast(fill, words));
            }
            for under in [colors.surface, colors.hover] {
                assert!(contrast(colors.ink_2, under) >= 4.5, "{mode:?}");
            }
        }
    }
}
