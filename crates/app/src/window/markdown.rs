//! What an agent wrote in Markdown, read whole and drawn with fndn's type:
//! nothing of its marks is seen.

use crate::overlay::answer::opens;
use fndn::{ActiveTheme as _, Checkbox, focus, motion::faded, tokens};
use gpui::{
    AnyElement, App, ElementId, FontStyle, FontWeight, HighlightStyle, InteractiveElement as _,
    InteractiveText, IntoElement, ParentElement as _, Role, SharedString,
    StatefulInteractiveElement as _, StrikethroughStyle, Styled as _, StyledText, UnderlineStyle,
    Window, div, prelude::FluentBuilder as _, px,
};
use std::{ops::Range, rc::Rc};

/// How a part of a text looks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Style {
    pub strong: bool,
    pub italic: bool,
    pub code: bool,
    pub struck: bool,
    /// Said beside the rest: who a task is for.
    pub quiet: bool,
}

/// A text without its marks, and what they said of it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rich {
    pub text: String,
    pub styles: Vec<(Range<usize>, Style)>,
    /// What opens something, and its address.
    pub links: Vec<(Range<usize>, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mark {
    Dot,
    Number(String),
    /// A task, on this line of the text.
    Task {
        done: bool,
        line: usize,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    Title(Rich),
    Text(Rich),
    /// One of a list, inside `deep` others.
    Item {
        deep: usize,
        mark: Mark,
        words: Rich,
    },
    Quote(Rich),
    Code(String),
    /// Its first row names the columns.
    Table(Vec<Vec<Rich>>),
    Rule,
}

/// What stands before the words of a line of a list: how far it is set in, its
/// mark, and its words.
fn item(line: &str, at: usize) -> Option<(usize, Mark, &str)> {
    let inside = line.trim_start();
    let deep = line.len() - inside.len();
    let (mark, words) = if let Some(words) = inside.strip_prefix(['-', '*', '+', '•']) {
        (Mark::Dot, words)
    } else {
        let digits = inside.bytes().take_while(u8::is_ascii_digit).count();
        let words = inside[digits..].strip_prefix(['.', ')'])?;
        // A year at the start of a line is no number of a list.
        if !(1..=3).contains(&digits) {
            return None;
        }
        (Mark::Number(format!("{}.", &inside[..digits])), words)
    };
    if !words.is_empty() && !words.starts_with(char::is_whitespace) {
        return None;
    }
    let words = words.trim();
    let task = |begins: &str| {
        words
            .strip_prefix(begins)
            .filter(|rest| rest.is_empty() || rest.starts_with(' '))
    };
    if let Some(words) = task("[ ]") {
        return Some((
            deep,
            Mark::Task {
                done: false,
                line: at,
            },
            words.trim(),
        ));
    }
    if let Some(words) = task("[x]").or_else(|| task("[X]")) {
        return Some((
            deep,
            Mark::Task {
                done: true,
                line: at,
            },
            words.trim(),
        ));
    }
    Some((deep, mark, words))
}

fn title(line: &str) -> Option<&str> {
    let line = line.trim_start();
    let level = line.bytes().take_while(|letter| *letter == b'#').count();
    let words = line[level..].strip_prefix([' ', '\t'])?;
    (1..=6)
        .contains(&level)
        .then(|| words.trim().trim_end_matches('#').trim_end())
}

/// A line alone that parts what is before from what is after.
fn rule(line: &str) -> bool {
    let line: String = line.split_whitespace().collect();
    line.len() >= 3
        && ["-", "*", "_"]
            .iter()
            .any(|mark| line.replace(mark, "").is_empty())
}

fn cells(line: &str) -> Option<Vec<&str>> {
    let line = line.trim();
    let inside = line.strip_prefix('|')?;
    Some(
        inside
            .strip_suffix('|')
            .unwrap_or(inside)
            .split('|')
            .map(str::trim)
            .collect(),
    )
}

/// The line under the names of the columns.
fn parts_columns(line: &str) -> bool {
    cells(line).is_some_and(|cells| {
        cells.iter().all(|cell| {
            cell.contains('-') && cell.trim_matches(':').bytes().all(|letter| letter == b'-')
        })
    })
}

/// `text`, read.
pub fn read(text: &str) -> Vec<Block> {
    let mut blocks: Vec<Block> = Vec::new();
    // What the next line may go on with.
    let mut open: Option<String> = None;
    // How far the lists it is in are set in.
    let mut lists: Vec<usize> = Vec::new();
    let mut lines = text.lines().enumerate().peekable();
    fn close(open: &mut Option<String>, blocks: &mut Vec<Block>) {
        if let Some(words) = open.take() {
            blocks.push(Block::Text(rich(&words)));
        }
    }
    while let Some((at, line)) = lines.next() {
        let bare = line.trim();
        if let Some(fence) = ["```", "~~~"]
            .into_iter()
            .find(|fence| bare.starts_with(fence))
        {
            close(&mut open, &mut blocks);
            let mut code = String::new();
            for (_, line) in lines.by_ref() {
                if line.trim().starts_with(fence) {
                    break;
                }
                code.push_str(&line.replace('\t', "    "));
                code.push('\n');
            }
            code.truncate(code.trim_end().len());
            blocks.push(Block::Code(code));
        } else if bare.is_empty() {
            close(&mut open, &mut blocks);
        } else if let Some(words) = title(line) {
            close(&mut open, &mut blocks);
            lists.clear();
            blocks.push(Block::Title(rich(words)));
        } else if rule(line) {
            close(&mut open, &mut blocks);
            lists.clear();
            blocks.push(Block::Rule);
        } else if let Some((set_in, mark, words)) = item(line, at) {
            close(&mut open, &mut blocks);
            lists.retain(|before| *before < set_in);
            let deep = lists.len().min(3);
            lists.push(set_in);
            let words = if matches!(mark, Mark::Task { .. }) {
                task(words)
            } else {
                rich(words)
            };
            blocks.push(Block::Item { deep, mark, words });
        } else if let Some(names) =
            cells(line).filter(|_| lines.peek().is_some_and(|(_, next)| parts_columns(next)))
        {
            close(&mut open, &mut blocks);
            let wide = names.len();
            let mut rows = vec![names.into_iter().map(rich).collect::<Vec<_>>()];
            lines.next();
            while let Some(row) = lines.peek().and_then(|(_, line)| cells(line)) {
                let mut row: Vec<Rich> = row.into_iter().take(wide).map(rich).collect();
                row.resize(wide, Rich::default());
                rows.push(row);
                lines.next();
            }
            blocks.push(Block::Table(rows));
        } else if let Some(words) = bare.strip_prefix('>') {
            close(&mut open, &mut blocks);
            let words = rich(words.trim());
            if let Some(Block::Quote(before)) = blocks.last_mut() {
                before.adds("\n", words);
            } else {
                blocks.push(Block::Quote(words));
            }
        } else if let Some(words) = &mut open {
            words.push('\n');
            words.push_str(bare);
        } else if let Some(Block::Item { words, .. }) =
            blocks.last_mut().filter(|_| line.starts_with([' ', '\t']))
        {
            // The item goes on under itself.
            words.adds("\n", rich(bare));
        } else {
            lists.clear();
            open = Some(bare.into());
        }
    }
    close(&mut open, &mut blocks);
    blocks
}

/// A task: who it is for, and when, is quieter than what it is.
fn task(words: &str) -> Rich {
    let mut task = rich(words);
    if let Some(at) = task.text.rfind(" · ") {
        let end = task.text.len();
        task.styles.retain(|(range, _)| range.end <= at);
        task.styles.push((
            at..end,
            Style {
                quiet: true,
                ..Style::default()
            },
        ));
    }
    task
}

impl Rich {
    fn adds(&mut self, between: &str, other: Rich) {
        self.text.push_str(between);
        let from = self.text.len();
        let moved = |range: Range<usize>| range.start + from..range.end + from;
        self.text.push_str(&other.text);
        self.styles.extend(
            other
                .styles
                .into_iter()
                .map(|(range, style)| (moved(range), style)),
        );
        self.links.extend(
            other
                .links
                .into_iter()
                .map(|(range, to)| (moved(range), to)),
        );
    }

    fn says(&mut self, text: &str, style: Style) {
        let from = self.text.len();
        self.text.push_str(text);
        if style == Style::default() || text.is_empty() {
            return;
        }
        if let Some((range, before)) = self.styles.last_mut()
            && *before == style
            && range.end == from
        {
            range.end = self.text.len();
        } else {
            self.styles.push((from..self.text.len(), style));
        }
    }
}

/// `text` without its marks.
pub fn rich(text: &str) -> Rich {
    let mut read = Rich::default();
    inside(text, Style::default(), 0, &mut read);
    read
}

/// The most that marks are looked for inside others.
const DEEPEST: usize = 6;

fn inside(text: &str, style: Style, deep: usize, read: &mut Rich) {
    let mut rest = text;
    // What was read before `rest`, for what depends on it.
    let mut before: Option<char> = None;
    while let Some(first) = rest.chars().next() {
        let taken = if deep < DEEPEST {
            mark(rest, before, style, deep, read)
        } else {
            None
        };
        let taken = taken.unwrap_or_else(|| {
            read.says(&rest[..first.len_utf8()], style);
            first.len_utf8()
        });
        before = rest[..taken].chars().next_back();
        rest = &rest[taken..];
    }
}

/// Reads what begins with a mark: how much of `rest` it took.
fn mark(
    rest: &str,
    before: Option<char>,
    style: Style,
    deep: usize,
    read: &mut Rich,
) -> Option<usize> {
    let first = rest.chars().next()?;
    match first {
        '\\' => {
            let next = rest[1..]
                .chars()
                .next()
                .filter(char::is_ascii_punctuation)?;
            read.says(&rest[1..1 + next.len_utf8()], style);
            Some(1 + next.len_utf8())
        }
        '`' => {
            let long = rest.bytes().take_while(|letter| *letter == b'`').count();
            let (fence, after) = rest.split_at(long);
            let end = after.find(fence)?;
            let code = after[..end].trim();
            read.says(
                code,
                Style {
                    code: true,
                    ..style
                },
            );
            Some(long + end + long)
        }
        '*' | '_' | '~' => {
            let word = |letter: Option<char>| letter.is_some_and(char::is_alphanumeric);
            // Of a name with several words, not a mark.
            if first == '_' && word(before) {
                return None;
            }
            let double = rest[1..].starts_with(first);
            let triple = if first == '_' { "___" } else { "***" };
            let both = rest
                .strip_prefix(triple)
                .is_some_and(|words| words.contains(triple));
            let (open, next) = match first {
                '*' | '_' if both => (
                    triple,
                    Style {
                        strong: true,
                        italic: true,
                        ..style
                    },
                ),
                '~' if !double => return None,
                '~' => (
                    "~~",
                    Style {
                        struck: true,
                        ..style
                    },
                ),
                '*' if double => (
                    "**",
                    Style {
                        strong: true,
                        ..style
                    },
                ),
                '_' if double => (
                    "__",
                    Style {
                        strong: true,
                        ..style
                    },
                ),
                '*' => (
                    "*",
                    Style {
                        italic: true,
                        ..style
                    },
                ),
                _ => (
                    "_",
                    Style {
                        italic: true,
                        ..style
                    },
                ),
            };
            let words = &rest[open.len()..];
            if words.starts_with(char::is_whitespace) {
                return None;
            }
            let end = words.match_indices(open).map(|(at, _)| at).find(|at| {
                let (said, after) = (&words[..*at], &words[at + open.len()..]);
                let closes = !said.is_empty() && !said.ends_with([' ', '\n', '\\']);
                // One star isn't half of two.
                let whole = double || !after.starts_with(first) && !said.ends_with(first);
                closes && whole && !(first == '_' && word(after.chars().next()))
            })?;
            inside(&words[..end], next, deep + 1, read);
            Some(open.len() * 2 + end)
        }
        '!' if rest[1..].starts_with('[') => {
            let (name, _, long) = named_link(&rest[1..])?;
            read.says(name, style);
            Some(1 + long)
        }
        '[' => {
            let (name, address, long) = named_link(rest)?;
            let from = read.text.len();
            inside(name, style, deep + 1, read);
            if opens(address) && read.text.len() > from {
                read.links.push((from..read.text.len(), address.into()));
            }
            Some(long)
        }
        '<' => {
            let end = rest.find('>')?;
            let address = &rest[1..end];
            opens(address).then(|| {
                link(address, style, read);
                end + 1
            })
        }
        'h' | 'H' if !before.is_some_and(char::is_alphanumeric) => {
            let end = rest
                .find(|letter: char| {
                    letter.is_whitespace() || matches!(letter, '<' | '>' | '"' | '`')
                })
                .unwrap_or(rest.len());
            let address = rest[..end]
                .trim_end_matches(['.', ',', ';', ':', '!', '?', '*', '_', '\'', '’', '»']);
            // The one that closes what the address stands in.
            let address = if address.contains('(') {
                address
            } else {
                address.trim_end_matches(')')
            };
            let host = address
                .split_once("://")
                .map(|(_, host)| host)
                .unwrap_or_default();
            (opens(address) && !host.is_empty()).then(|| {
                link(address, style, read);
                address.len()
            })
        }
        _ => None,
    }
}

/// `[name](address)`: both, and how long that is.
fn named_link(text: &str) -> Option<(&str, &str, usize)> {
    let mut open = 0_usize;
    let close = text.char_indices().find_map(|(at, letter)| {
        match letter {
            '[' => open += 1,
            ']' => open -= 1,
            _ => {}
        }
        (open == 0).then_some(at)
    })?;
    let after = text[close + 1..].strip_prefix('(')?;
    let mut open = 1_usize;
    let end = after.char_indices().find_map(|(at, letter)| {
        match letter {
            '(' => open += 1,
            ')' => open -= 1,
            _ => {}
        }
        (open == 0).then_some(at)
    })?;
    // A title may come after the address.
    let address = after[..end]
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .trim_matches(['<', '>']);
    Some((&text[1..close], address, close + 2 + end + 1))
}

/// An address alone, as short as it can be told from another.
fn link(address: &str, style: Style, read: &mut Rich) {
    let named = address
        .split_once("://")
        .map_or_else(|| address.trim_start_matches("mailto:"), |(_, named)| named);
    let from = read.text.len();
    read.says(
        named.trim_start_matches("www.").trim_end_matches('/'),
        style,
    );
    read.links.push((from..read.text.len(), address.into()));
}

/// `notes`, the task of `line` done or not.
pub fn ticked(notes: &str, line: usize, done: bool) -> String {
    let (from, to) = if done {
        (["[ ]"; 2], "[x]")
    } else {
        (["[x]", "[X]"], "[ ]")
    };
    notes
        .split_inclusive('\n')
        .enumerate()
        .map(
            |(at, text)| match from.iter().find_map(|mark| text.find(mark)) {
                Some(found) if at == line => {
                    format!("{}{to}{}", &text[..found], &text[found + 3..])
                }
                _ => text.into(),
            },
        )
        .collect()
}

/// `text` as it is read by someone, for what takes no marks.
pub fn plain(text: &str) -> String {
    let mut plain = String::new();
    for block in read(text) {
        let line = match block {
            Block::Title(words) | Block::Text(words) | Block::Quote(words) => words.text,
            Block::Item { deep, mark, words } => {
                let mark = match mark {
                    Mark::Dot => "-".into(),
                    Mark::Number(number) => number,
                    Mark::Task { done: true, .. } => "[x]".into(),
                    Mark::Task { .. } => "[ ]".into(),
                };
                format!("{}{mark} {}", "  ".repeat(deep), words.text)
            }
            Block::Code(code) => code,
            Block::Table(rows) => rows
                .iter()
                .map(|row| {
                    row.iter()
                        .map(|cell| cell.text.as_str())
                        .collect::<Vec<_>>()
                        .join("\t")
                })
                .collect::<Vec<_>>()
                .join("\n"),
            Block::Rule => continue,
        };
        plain.push_str(&line);
        plain.push('\n');
    }
    plain.trim_end().into()
}

/// Done with a task that is ticked, or not: its line, and what it becomes.
pub type Ticks = Rc<dyn Fn(usize, bool, &mut Window, &mut App)>;

/// How the text around is set: the letters, and how far apart its lines are.
#[derive(Clone, Copy)]
pub struct Set {
    pub size: f32,
    pub line: f32,
}

/// Its room before `block`, after `before`.
fn above(before: Option<&Block>, block: &Block) -> f32 {
    let listed = |block: &Block| matches!(block, Block::Item { .. });
    let task = |block: &Block| {
        matches!(
            block,
            Block::Item {
                mark: Mark::Task { .. },
                ..
            }
        )
    };
    match before {
        None => 0.,
        Some(Block::Title(_)) => 6.,
        Some(before) if task(before) && task(block) => 6.,
        Some(before) if listed(before) && listed(block) => 0.,
        Some(_) if matches!(block, Block::Title(_)) => tokens::SPACE_4,
        Some(before) if listed(before) || listed(block) => 6.,
        Some(_) => 10.,
    }
}

/// `blocks`, drawn as `id`. Tasks can be ticked when there is who to tell.
pub fn draw(
    id: &str,
    blocks: &[Block],
    set: Set,
    ticks: Option<Ticks>,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let mut page = div()
        .flex()
        .flex_col()
        .min_w_0()
        .text_size(px(set.size))
        .line_height(px(set.line));
    let mut before = None;
    for (at, block) in blocks.iter().enumerate() {
        let key = SharedString::from(format!("{id}-{at}"));
        let drawn = one(&key, block, set, ticks.clone(), window, cx);
        page = page.child(div().min_w_0().pt(px(above(before, block))).child(drawn));
        before = Some(block);
    }
    page
}

fn one(
    key: &SharedString,
    block: &Block,
    set: Set,
    ticks: Option<Ticks>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let colors = cx.theme().colors();
    match block {
        Block::Title(words) => div()
            .id(key.clone())
            .role(Role::Heading)
            .aria_label(words.text.clone())
            .text_size(px(tokens::TEXT_SM))
            .font_weight(FontWeight::SEMIBOLD)
            .child(words_of(key, words, window, cx))
            .into_any_element(),
        Block::Text(words) => words_of(key, words, window, cx),
        Block::Quote(words) => div()
            .pl(px(tokens::SPACE_3))
            .border_l_2()
            .border_color(colors.line)
            .text_color(colors.ink_2)
            .child(words_of(key, words, window, cx))
            .into_any_element(),
        Block::Item {
            mark: Mark::Task { done, line },
            words,
            deep,
        } => {
            let line = *line;
            let styles = styles(words, None, cx)
                .into_iter()
                .map(|(range, style, _)| (range, style))
                .collect();
            let label = words.text.replace('\n', " ");
            let task = Checkbox::new(key.clone(), *done)
                .label(label)
                .styled(styles);
            let task = match ticks {
                Some(ticks) => {
                    task.on_change(move |done, window, cx| ticks(line, done, window, cx))
                }
                None => task,
            };
            div()
                .pl(px(20. * *deep as f32))
                .child(task)
                .into_any_element()
        }
        Block::Item { deep, mark, words } => {
            let mark = match mark {
                Mark::Number(number) => number.clone(),
                _ => "•".into(),
            };
            div()
                .flex()
                .min_w_0()
                .pl(px(20. * *deep as f32))
                .child(
                    // As a browser puts it: beside the words, at their left.
                    div()
                        .flex_none()
                        .min_w(px(20.))
                        .pr(px(7.))
                        .flex()
                        .justify_end()
                        .text_color(colors.ink_3)
                        .child(mark),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(words_of(key, words, window, cx)),
                )
                .into_any_element()
        }
        Block::Code(code) => {
            let mono = cx.theme().mono_family();
            div()
                .id(key.clone())
                .overflow_x_scroll()
                .w_full()
                .px(px(tokens::SPACE_3))
                .py(px(tokens::SPACE_2))
                .rounded(px(tokens::RADIUS_CONTROL))
                .bg(colors.inset)
                .border_1()
                .border_color(colors.line)
                .font_family(mono)
                .text_size(px(12.5))
                .line_height(px(20.))
                .whitespace_nowrap()
                .child(SharedString::from(code.clone()))
                .into_any_element()
        }
        Block::Table(rows) => {
            let mut table = div()
                .flex()
                .flex_col()
                .w_full()
                .rounded(px(tokens::RADIUS_CONTROL))
                .border_1()
                .border_color(colors.line)
                .overflow_hidden()
                .text_size(px(tokens::TEXT_SM));
            let last = rows.len().saturating_sub(1);
            for (at, row) in rows.iter().enumerate() {
                let mut line = div()
                    .flex()
                    .w_full()
                    .when(at == 0, |line| {
                        line.bg(colors.inset).text_color(colors.ink_2)
                    })
                    .when(at < last, |line| {
                        line.border_b_1().border_color(colors.line_soft)
                    });
                for (column, cell) in row.iter().enumerate() {
                    let key = SharedString::from(format!("{key}-{at}-{column}"));
                    line = line.child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .px(px(10.))
                            .py(px(6.))
                            .child(words_of(&key, cell, window, cx)),
                    );
                }
                table = table.child(line);
            }
            table.into_any_element()
        }
        Block::Rule => div()
            .h(px(1.))
            .w_full()
            .my(px(set.line / 4.))
            .bg(colors.line)
            .into_any_element(),
    }
}

/// How each part of `words` is drawn, in their order: what is code has the
/// other family. `keyed` is the link the keys are on.
fn styles(
    words: &Rich,
    keyed: Option<usize>,
    cx: &App,
) -> Vec<(Range<usize>, HighlightStyle, bool)> {
    let colors = cx.theme().colors();
    // Where anything begins or ends: the parts are what is between.
    let mut cuts: Vec<usize> = words
        .styles
        .iter()
        .map(|(range, _)| range)
        .chain(words.links.iter().map(|(range, _)| range))
        .flat_map(|range| [range.start, range.end])
        .collect();
    cuts.sort_unstable();
    cuts.dedup();
    let of = |from: usize, to: usize| {
        let style = words
            .styles
            .iter()
            .find(|(range, _)| range.start <= from && to <= range.end)
            .map(|(_, style)| *style)
            .unwrap_or_default();
        let link = words
            .links
            .iter()
            .position(|(range, _)| range.start <= from && to <= range.end);
        if style == Style::default() && link.is_none() {
            return None;
        }
        let look = HighlightStyle {
            color: match (link, style.quiet) {
                (Some(_), _) => Some(colors.accent_ink.into()),
                (None, true) => Some(colors.ink_2.into()),
                _ => None,
            },
            font_weight: style.strong.then_some(FontWeight::SEMIBOLD),
            font_style: style.italic.then_some(FontStyle::Italic),
            background_color: match link {
                Some(link) if keyed == Some(link) => Some(colors.accent_tint.into()),
                _ => style.code.then(|| colors.field.into()),
            },
            underline: link.map(|_| UnderlineStyle {
                thickness: px(1.),
                color: Some(faded(colors.accent_ink, 0.4).into()),
                wavy: false,
            }),
            strikethrough: style.struck.then(|| StrikethroughStyle {
                thickness: px(1.),
                color: None,
            }),
            fade_out: None,
        };
        Some((from..to, look, style.code))
    };
    cuts.windows(2)
        .filter_map(|cut| of(cut[0], cut[1]))
        .collect()
}

/// `words`, their links opened with the pointer, the keys and a screen reader.
fn words_of(key: &SharedString, words: &Rich, window: &mut Window, cx: &mut App) -> AnyElement {
    let name = |at: usize| ElementId::from(SharedString::from(format!("{key}-link-{at}")));
    let keys: Vec<_> = (0..words.links.len())
        .map(|at| focus::handle(&name(at), true, window, cx))
        .collect();
    let keyed = keys.iter().position(|keys| focus::shows(keys, window));
    let styles = styles(words, keyed, cx);
    let mono = cx.theme().mono_family();
    let code: Vec<_> = styles
        .iter()
        .filter(|(.., code)| *code)
        .map(|(range, ..)| (range.clone(), mono.clone()))
        .collect();
    let text = StyledText::new(words.text.clone())
        .with_highlights(styles.into_iter().map(|(range, style, _)| (range, style)))
        .with_font_family_overrides(code);
    if words.links.is_empty() {
        return text.into_any_element();
    }
    let (ranges, addresses): (Vec<_>, Vec<_>) = words.links.iter().cloned().unzip();
    let shown = addresses.clone();
    let hinted = ranges.clone();
    let mut line = div().relative().min_w_0().child(
        InteractiveText::new(SharedString::from(format!("{key}-text")), text)
            .on_click(ranges.clone(), move |at, _, cx| cx.open_url(&addresses[at]))
            // Where it goes, which its words may not say.
            .tooltip(move |letter, _, cx| {
                let at = hinted.iter().position(|range| range.contains(&letter))?;
                Some(fndn::Tooltip::build(
                    shown[at].clone(),
                    None::<SharedString>,
                    cx,
                ))
            }),
    );
    for (at, ((range, address), keys)) in words.links.iter().zip(keys).enumerate() {
        let (clicked, read) = (address.clone(), address.clone());
        let ringed = keyed == Some(at);
        line = line.child(focus::read(
            div()
                .id(name(at))
                .absolute()
                .size_full()
                .top_0()
                .left_0()
                .role(Role::Link)
                .aria_label(words.text[range.clone()].to_string())
                .track_focus(&keys)
                .on_key_down(move |event, _, cx| {
                    if focus::presses(event) {
                        cx.stop_propagation();
                        cx.open_url(&clicked);
                    }
                })
                .when(ringed, |link| link.child(focus::noted())),
            move |_, cx| cx.open_url(&read),
        ));
    }
    line.into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(blocks: &[Block], at: usize) -> &str {
        match &blocks[at] {
            Block::Title(words)
            | Block::Text(words)
            | Block::Quote(words)
            | Block::Item { words, .. } => &words.text,
            Block::Code(code) => code,
            _ => "",
        }
    }

    #[test]
    fn notes_are_read_without_their_marks() {
        let notes = "\
The opening stays on the **14th** if the budget is approved.

## Decided

- Opening on 14 June, from 6 pm.
- The chairs are *rented*,
  not bought.

## To do

- [ ] Ask the town hall about the budget · you, Friday
- [x] Order `sixty` chairs · Lina
1. First
2. Second
";
        let blocks = read(notes);
        assert_eq!(blocks.len(), 9);
        assert_eq!(
            text(&blocks, 0),
            "The opening stays on the 14th if the budget is approved."
        );
        assert_eq!(blocks[1], Block::Title(rich("Decided")));
        assert_eq!(text(&blocks, 3), "The chairs are rented,\nnot bought.");
        let Block::Item { mark, words, .. } = &blocks[5] else {
            panic!("{:?}", blocks[5])
        };
        assert_eq!(
            *mark,
            Mark::Task {
                done: false,
                line: 10
            }
        );
        let quiet = &words.styles.last().expect("it is there");
        assert_eq!(
            (&words.text[quiet.0.clone()], quiet.1.quiet),
            (" · you, Friday", true)
        );
        assert!(matches!(
            &blocks[6],
            Block::Item {
                mark: Mark::Task {
                    done: true,
                    line: 11
                },
                ..
            }
        ));
        assert!(
            matches!(&blocks[8], Block::Item { mark: Mark::Number(number), .. } if number == "2.")
        );
    }

    #[test]
    fn a_task_is_ticked_where_it_is_written() {
        let notes = "# To do\r\n- [ ] One\r\n- [ ] Two [ ]\n";
        let done = ticked(notes, 2, true);
        assert_eq!(done, "# To do\r\n- [ ] One\r\n- [x] Two [ ]\n");
        assert_eq!(ticked(&done, 2, false), notes);
        assert_eq!(ticked(notes, 0, true), notes, "a line without one");
        assert_eq!(ticked(notes, 9, true), notes);
    }

    #[test]
    fn what_opens_is_a_page_or_a_mail_and_nothing_else() {
        let read = |text: &str| {
            let words = rich(text);
            let links: Vec<(String, String)> = words
                .links
                .iter()
                .map(|(range, to)| (words.text[range.clone()].into(), to.clone()))
                .collect();
            (words.text, links)
        };
        let one = |name: &str, to: &str| vec![(name.to_string(), to.to_string())];
        assert_eq!(
            read("See [the **list**](https://a.org/b_(c)) now"),
            (
                "See the list now".into(),
                one("the list", "https://a.org/b_(c)")
            ),
        );
        assert_eq!(
            read("At https://www.a.org/x_y_z/."),
            (
                "At a.org/x_y_z.".into(),
                one("a.org/x_y_z", "https://www.a.org/x_y_z/")
            )
        );
        assert_eq!(
            read("(<https://a.org>)"),
            ("(a.org)".into(), one("a.org", "https://a.org"))
        );
        assert_eq!(
            read("[run](file:///C:/x.exe) [j](javascript:x)"),
            ("run j".into(), vec![])
        );
        assert_eq!(
            read("![A house](https://a.org/a.png)"),
            ("A house".into(), vec![])
        );
        assert_eq!(
            read("[not one] (a) [open"),
            ("[not one] (a) [open".into(), vec![])
        );
    }

    #[test]
    fn what_only_looks_like_a_mark_stays() {
        for text in [
            "2 * 3 * 4",
            "snake_case_name and __init",
            "a ~ b",
            "it costs 5$ * 2",
            "C:\\Users\\me",
            "`open",
            "**open",
            "#tag",
            "-5 degrees",
            "2026. was",
            "https://",
        ] {
            let blocks = read(text);
            assert_eq!(blocks.len(), 1, "{text}: {blocks:?}");
            assert_eq!(super::tests::text(&blocks, 0), text);
        }
        assert_eq!(rich("\\*as is\\*").text, "*as is*");
        assert_eq!(rich("***both***").text, "both");
        assert_eq!(rich("**a *b* c**").text, "a b c");
        assert_eq!(rich("`` a`b ``").text, "a`b");
        assert_eq!(rich("**é — « x »** ok").text, "é — « x » ok");
    }

    #[test]
    fn code_tables_quotes_and_lists_in_lists_are_read() {
        let blocks = read(
            "```rust\nfn a() {\n\tb();\n}\n```\n> one\n> two\n\n| a | b |\n|---|:-:|\n| 1 | **2** | 3 |\n| 4 |\n\n---\n- a\n  - b\n    - c\n- d\n",
        );
        assert_eq!(text(&blocks, 0), "fn a() {\n    b();\n}");
        assert_eq!(text(&blocks, 1), "one\ntwo");
        let Block::Table(rows) = &blocks[2] else {
            panic!("{:?}", blocks[2])
        };
        assert_eq!(rows.iter().map(Vec::len).collect::<Vec<_>>(), [2, 2, 2]);
        assert_eq!(rows[1][1].text, "2");
        assert_eq!(blocks[3], Block::Rule);
        let deep: Vec<usize> = blocks[4..]
            .iter()
            .map(|block| match block {
                Block::Item { deep, .. } => *deep,
                _ => 9,
            })
            .collect();
        assert_eq!(deep, [0, 1, 2, 0]);
        // One that isn't closed is all there is.
        assert_eq!(read("```\nleft open").len(), 1);
        assert!(read("").is_empty());
        assert_eq!(plain("## A\n- [x] **b** · c\n1. d"), "A\n[x] b · c\n1. d");
    }

    #[test]
    fn the_parts_of_a_text_are_in_order_and_whole() {
        let words = rich("a **b [c](https://a.org) d** `e` é [f `g`](https://b.org)");
        let mut cuts: Vec<usize> = words
            .styles
            .iter()
            .map(|(range, _)| range)
            .chain(words.links.iter().map(|(range, _)| range))
            .flat_map(|range| [range.start, range.end])
            .collect();
        cuts.sort_unstable();
        assert!(cuts.iter().all(|at| words.text.is_char_boundary(*at)));
        assert_eq!(words.text, "a b c d e é f g");
        assert_eq!(words.links.len(), 2);
    }
}
