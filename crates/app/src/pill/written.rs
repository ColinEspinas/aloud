//! What is only to be read, under the pill: an answer that isn't said, code,
//! and what the application itself has to tell.

use conversation::{Line, talk::By};
use fndn::{ActiveTheme as _, tokens};
use gpui::{AnyElement, App, IntoElement as _, ParentElement as _, Styled as _, div, px};

/// The parts of what an agent wrote: words, and code between fences.
fn parts(text: &str) -> Vec<(bool, &str)> {
    text.split("```")
        .enumerate()
        .map(|(at, part)| {
            let code = at % 2 == 1;
            // A fence names its language on its own line.
            let part = match part.split_once('\n') {
                Some((_, rest)) if code => rest,
                _ => part,
            };
            (code, part.trim())
        })
        .filter(|(_, part)| !part.is_empty())
        .collect()
}

/// What the agent wrote since the user last asked. Without `all`, only when
/// there is code in it: the rest is said.
pub fn answer(lines: &[Line], all: bool) -> Option<String> {
    let from = lines
        .iter()
        .rposition(|line| line.by == By::User)
        .map_or(0, |at| at + 1);
    let written: Vec<&str> = lines[from..]
        .iter()
        .filter(|line| line.by == By::Agent && !line.text.trim().is_empty())
        .map(|line| line.text.trim())
        .collect();
    let written = written.join("\n");
    (!written.is_empty() && (all || written.contains("```"))).then_some(written)
}

pub fn shown(text: &str, cx: &App) -> AnyElement {
    let theme = cx.theme();
    let colors = theme.colors();
    div()
        .flex()
        .flex_col()
        .gap(px(tokens::SPACE_2))
        .children(parts(text).into_iter().map(|(code, part)| {
            let text = div().child(part.to_string());
            if code {
                text.px(px(10.))
                    .py(px(tokens::SPACE_2))
                    .rounded(px(tokens::RADIUS_CONTROL))
                    .bg(colors.inset)
                    .font_family(theme.mono_family())
                    .text_size(px(tokens::TEXT_XS))
            } else {
                text
            }
        }))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_is_told_from_words() {
        assert_eq!(
            parts("Run this:\n```sh\ncargo test\n```\nThen look."),
            [
                (false, "Run this:"),
                (true, "cargo test"),
                (false, "Then look.")
            ]
        );
        // One still being written.
        assert_eq!(parts("```rust\nfn main"), [(true, "fn main")]);
    }

    #[test]
    fn what_is_said_isn_t_written_too() {
        let lines = [
            Line::new(By::Agent, "Before."),
            Line::new(By::User, "And now?"),
            Line::new(By::Agent, "Now."),
        ];
        assert_eq!(answer(&lines, false), None);
        assert_eq!(answer(&lines, true).as_deref(), Some("Now."));
        let code = [Line::new(By::Agent, "Here:\n```\nls\n```")];
        assert!(answer(&code, false).is_some());
    }
}
