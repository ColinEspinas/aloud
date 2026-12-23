//! What the agent writes, read as it comes: its lines, their words, the
//! marks taken off them.
//!
//! What was read never changes as more comes: what may still become something
//! else (half a word, a link without its end) isn't given yet. Unless the
//! agent pauses there: its last word is then most likely whole.

/// A word, or what is kept together as one.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Word {
    pub text: String,
    /// The address it opens: an empty one until all of it is there.
    pub link: Option<String>,
    pub strong: bool,
    /// Of code, among other words.
    pub code: bool,
    /// It stays on the line of the one before: "?" in French.
    pub glued: bool,
    /// With no space between them either.
    pub close: bool,
    /// The last of its link: it has the sign of what opens elsewhere.
    pub leads: bool,
}

impl Word {
    /// It as it is written.
    pub fn written(&self) -> String {
        if self.leads {
            format!("{}\u{202f}↗", self.text)
        } else {
            self.text.clone()
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Text,
    /// One of a list, with what is in front of it.
    Item(Mark),
    /// A line of code, as it is: a single word.
    Code,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Dot,
    Number(u32),
}

/// A line as it is written, however many it takes on the screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub kind: Kind,
    pub words: Vec<Word>,
    /// Nothing is added to it any more.
    pub whole: bool,
}

/// What there is after the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    /// More is coming.
    Going,
    /// Nothing has come for a moment.
    Paused,
    /// Nothing more comes.
    Over,
}

/// The lines of `text`.
pub fn read(text: &str, end: End) -> Vec<Line> {
    let mut lines = Vec::new();
    let mut in_code = false;
    let mut rest = text;
    while !rest.is_empty() {
        let (line, whole) = match rest.split_once('\n') {
            Some((line, after)) => {
                rest = after;
                (line.trim_end_matches('\r'), true)
            }
            None => (std::mem::take(&mut rest), end == End::Over),
        };
        let start = line.trim_start();
        if start.starts_with("```") {
            in_code = !in_code;
            continue;
        }
        // What is quoted is like the rest.
        let start = start.trim_start_matches("> ");
        if !whole && start == ">" {
            break;
        }
        if !whole && !start.is_empty() && "```".starts_with(start) {
            break;
        }
        if in_code {
            // A line of code is shown once it is whole.
            if whole {
                lines.push(Line {
                    kind: Kind::Code,
                    words: vec![Word {
                        text: line.replace('\t', "    "),
                        code: true,
                        ..Word::default()
                    }],
                    whole,
                });
            }
            continue;
        }
        let in_list = matches!(
            lines.last(),
            Some(Line {
                kind: Kind::Item(_),
                ..
            })
        );
        let Some((kind, content, strong)) = kind(start, whole, end, in_list) else {
            break;
        };
        let words = words(content, whole, end, strong);
        if !words.is_empty() {
            lines.push(Line { kind, words, whole });
        }
    }
    lines
}

/// What a line is, what is in it, and whether it is a title. `None` when it
/// can't be told yet.
fn kind(line: &str, whole: bool, end_of_text: End, in_list: bool) -> Option<(Kind, &str, bool)> {
    let end = line.find(char::is_whitespace);
    let first = &line[..end.unwrap_or(line.len())];
    let after = end.map(|end| line[end..].trim_start());
    let mark = match first {
        "-" | "*" | "+" | "•" => Some(Mark::Dot),
        _ => first
            .strip_suffix(['.', ')'])
            .filter(|number| number.len() <= 2)
            .and_then(|number| number.parse().ok())
            .map(Mark::Number),
    };
    let titles = !first.is_empty() && first.len() <= 6 && first.chars().all(|c| c == '#');
    match after {
        Some(after) if mark.is_some() => mark.map(|mark| (Kind::Item(mark), after, false)),
        Some(after) if titles => Some((Kind::Text, after, true)),
        // It may be the beginning of one of these.
        None if !whole && (mark == Some(Mark::Dot) || titles) => None,
        None if !whole
            && (mark.is_some() || is_short_number(first))
            // An agent often pauses on the number that begins a list.
            && (end_of_text == End::Going || in_list || first.trim_end_matches(['.', ')']) == "1") =>
        {
            None
        }
        // Three dashes are a line across.
        _ if first.len() >= 3 && line.chars().all(|c| matches!(c, '-' | '*' | '_' | ' ')) => {
            Some((Kind::Text, "", false))
        }
        _ => Some((Kind::Text, line, false)),
    }
}

fn is_short_number(word: &str) -> bool {
    !word.is_empty() && word.len() <= 2 && word.chars().all(|c| c.is_ascii_digit())
}

/// The words of a line, without those that may still change.
fn words(line: &str, whole: bool, end: End, strong: bool) -> Vec<Word> {
    let mut words: Vec<Word> = Vec::new();
    let (mut strong, title) = (strong, strong);
    let mut code = false;
    let mut word = Word::default();
    // What opens quotes in French stays with the word after it.
    let mut opens = String::new();
    let mut rest = line;
    let mut push = |mut word: Word, opens: &mut String| {
        if word.text.is_empty() {
            return;
        }
        if word.text == "«" {
            opens.push_str("«\u{a0}");
            return;
        }
        if !opens.is_empty() {
            word.text.insert_str(0, opens);
            opens.clear();
        }
        let marks = |c| matches!(c, ':' | ';' | '?' | '!' | '»' | '.' | ',');
        word.close &= !words.is_empty();
        word.glued = word.close || !words.is_empty() && word.text.chars().all(marks);
        words.push(word);
    };
    while let Some(letter) = rest.chars().next() {
        let after = &rest[letter.len_utf8()..];
        if letter.is_whitespace() && letter != '\u{a0}' && letter != '\u{202f}' {
            push(std::mem::take(&mut word), &mut opens);
            // After a link, it is no longer close to it.
            word.close = false;
            rest = after;
            continue;
        }
        if letter == '`' {
            // What touches code isn't of it.
            if !word.text.is_empty() {
                push(std::mem::take(&mut word), &mut opens);
                word.close = true;
            }
            code = !code;
            rest = after;
            continue;
        }
        if !code {
            // An address may be long: a link is waited for to its end.
            if letter == '['
                && let Some(link) = link(rest, whole)
            {
                let (name, address, end) = match link {
                    Link::Whole { name, address, end } => (name, address, Some(end)),
                    Link::Named { name, address } => (name, address, None),
                    Link::Begun if !whole => return words,
                    Link::Begun => ("", None, Some(0)),
                };
                if !name.is_empty() {
                    push(std::mem::take(&mut word), &mut opens);
                }
                let mut names = name.split_whitespace().peekable();
                while let Some(name) = names.next() {
                    push(
                        Word {
                            text: plain(name),
                            link: address.map(Into::into),
                            leads: address.is_some() && names.peek().is_none(),
                            strong,
                            ..Word::default()
                        },
                        &mut opens,
                    );
                }
                let Some(end) = end else { return words };
                if end > 0 {
                    rest = &rest[end..];
                    // What follows it without a space stays on its line.
                    word.close = true;
                    continue;
                }
            }
            if rest.starts_with("**") || rest.starts_with("__") && !within(&word, &rest[2..]) {
                strong = title || !strong;
                rest = &rest[2..];
                continue;
            }
            // One that isn't alone stands around words, and isn't one.
            let around = letter == '*' || letter == '_' && !within(&word, after);
            if around {
                let alone = word.text.is_empty() && after.starts_with(char::is_whitespace);
                if !whole && after.is_empty() {
                    return words;
                }
                if !alone {
                    rest = after;
                    continue;
                }
            }
        }
        if word.text.is_empty() {
            (word.strong, word.code) = (strong, code);
        }
        word.text.push(letter);
        rest = after;
    }
    // The last one may be half written.
    let paused = end == End::Paused && !word.text.contains("//");
    if whole || paused {
        if let Some((name, address)) = address(&word.text) {
            word.text = name;
            word.link = Some(address);
            word.leads = true;
        }
        push(word, &mut opens);
        if !opens.is_empty() {
            push(
                Word {
                    text: opens.trim_end().to_string() + "\u{a0}",
                    ..Word::default()
                },
                &mut String::new(),
            );
        }
    }
    words
}

/// Whether a mark is in the middle of a word, as in `read_file`.
fn within(word: &Word, after: &str) -> bool {
    word.text.ends_with(char::is_alphanumeric) && after.starts_with(char::is_alphanumeric)
}

fn plain(name: &str) -> String {
    name.replace(['*', '`'], "")
}

enum Link<'a> {
    Whole {
        name: &'a str,
        /// `None` for one that isn't opened.
        address: Option<&'a str>,
        end: usize,
    },
    /// Its address isn't whole: an empty one is given for it.
    Named {
        name: &'a str,
        address: Option<&'a str>,
    },
    /// It may be one.
    Begun,
}

/// What an address opened for the user begins with.
const OPENED: [&str; 3] = ["https://", "http://", "mailto:"];

/// The link `text` begins with, if it may be one.
fn link(text: &str, whole: bool) -> Option<Link<'_>> {
    let Some(middle) = text.find(']') else {
        return Some(Link::Begun);
    };
    let name = &text[1..middle];
    let after = &text[middle + 1..];
    if after.is_empty() {
        return Some(Link::Begun);
    }
    let inside = after.strip_prefix('(')?;
    let mut depth = 0;
    let end = inside.find(|c| {
        depth += match c {
            '(' => 1,
            ')' => -1,
            _ => 0,
        };
        depth < 0
    });
    // A title may be after it.
    let address = inside[..end.unwrap_or(inside.len())]
        .split(' ')
        .next()
        .unwrap_or_default();
    if end.is_none() && !whole {
        let begun = address.to_ascii_lowercase();
        return Some(if opens(address) {
            Link::Named {
                name,
                address: Some(""),
            }
        } else if OPENED.iter().any(|start| start.starts_with(&begun)) {
            Link::Begun
        } else {
            Link::Named {
                name,
                address: None,
            }
        });
    }
    Some(Link::Whole {
        name,
        address: opens(address).then_some(address),
        end: end.map_or(text.len(), |end| middle + 1 + 1 + end + 1),
    })
}

/// Whether `address` is one to open for the user: a page, or a mail to write.
/// What an agent read somewhere may be behind any other.
pub fn opens(address: &str) -> bool {
    OPENED.iter().any(|start| {
        address
            .get(..start.len())
            .is_some_and(|begins| begins.eq_ignore_ascii_case(start))
    }) && !address.contains(|c: char| c.is_whitespace() || c.is_control())
}

/// The name and the address of a word that is one.
fn address(word: &str) -> Option<(String, String)> {
    let address = word.trim_end_matches(['.', ',', ';', ':', '!', '?', ')']);
    let (_, named) = address.split_once("://").filter(|_| opens(address))?;
    let named = named.trim_start_matches("www.").trim_end_matches('/');
    let host = named.split(['/', '?', '#']).next().unwrap_or(named);
    let more = if host.len() < named.len() { "/…" } else { "" };
    Some((
        format!("{host}{more}{}", &word[address.len()..]),
        address.into(),
    ))
}

/// Whether `word` ends a sentence.
pub fn ends_a_sentence(word: &Word) -> bool {
    let end = word
        .text
        .trim_end_matches(['"', '»', ')', '”', '\'', '’', '\u{a0}']);
    if !end.ends_with(['.', '!', '?', '…']) {
        return false;
    }
    let said = end.trim_end_matches('.').to_lowercase();
    !(end.ends_with('.')
        && matches!(
            said.as_str(),
            "e.g" | "i.e" | "vs" | "mr" | "mrs" | "dr" | "st" | "ex" | "p.ex" | "cf" | "m" | "mme"
        ))
}

#[cfg(test)]
mod tests {
    use super::{End::*, *};

    #[test]
    fn a_pause_on_the_number_of_a_list_shows_nothing_yet() {
        let shown =
            |text| -> usize { read(text, Paused).iter().map(|line| line.words.len()).sum() };
        for begins in ["1", "1.", "1)", "-", "Three steps:\n\n1"] {
            assert_eq!(
                shown(begins),
                read(begins, Going)
                    .iter()
                    .map(|line| line.words.len())
                    .sum::<usize>()
            );
        }
        assert_eq!(shown("1"), 0);
        assert_eq!(shown("1. Boil.\n2"), 1);
        assert_eq!(shown("1. Boil.\n2."), 1);
        // Those are answers.
        assert_eq!(shown("42"), 1);
        assert_eq!(shown("144."), 1);
        assert_eq!(read("1", Over).len(), 1);
    }

    fn told(text: &str) -> Vec<String> {
        read(text, Over)
            .iter()
            .map(|line| {
                let words: Vec<&str> = line.words.iter().map(|word| word.text.as_str()).collect();
                words.join(" ")
            })
            .collect()
    }

    const LONG: &str = "> **Sure.** Three things « à faire » today :\n\n1. Review the [retry guide](https://docs.example/a_b?c=1), due *Friday*.\n2. Run `cargo test`, in read_file.rs\n- See https://www.example.com/a/long/one.\n\n```rust\nlet a = 1;\n\tb();\n```\n# Then\n2 * 3 is 6! Not [this] one, 12 of them\n10 is more";

    #[test]
    fn marks_are_taken_off() {
        assert_eq!(
            told(LONG),
            [
                "Sure. Three things «\u{a0}à faire » today :",
                "Review the retry guide , due Friday.",
                "Run cargo test , in read_file.rs",
                "See example.com/….",
                "let a = 1;",
                "    b();",
                "Then",
                "2 * 3 is 6! Not [this] one, 12 of them",
                "10 is more",
            ]
        );
        let lines = read(LONG, Over);
        assert!(lines[0].words[0].strong && !lines[0].words[1].strong);
        assert_eq!(lines[1].kind, Kind::Item(Mark::Number(1)));
        let link = lines[1].words[2].link.as_deref();
        assert_eq!(link, Some("https://docs.example/a_b?c=1"));
        assert!(lines[1].words[4].close && !lines[1].words[5].glued);
        assert!(lines[2].words[1].code && !lines[2].words[3].code);
        assert!(lines[2].words[3].close);
        assert_eq!(lines[3].kind, Kind::Item(Mark::Dot));
        assert_eq!(
            lines[3].words[1].link.as_deref(),
            Some("https://www.example.com/a/long/one")
        );
        assert_eq!(lines[4].kind, Kind::Code);
        assert!(lines[6].words[0].strong);
        // It stays with the word before it.
        assert!(lines[0].words.last().is_some_and(|last| last.glued));
    }

    #[test]
    fn what_was_read_never_changes_as_more_comes() {
        let flat = |lines: &[Line]| -> Vec<(usize, Word)> {
            lines
                .iter()
                .enumerate()
                .flat_map(|(at, line)| line.words.iter().map(move |word| (at, word.clone())))
                // The address of a link comes after its name.
                .map(|(at, word)| {
                    (
                        at,
                        Word {
                            link: word.link.map(|_| String::new()),
                            ..word
                        },
                    )
                })
                .collect()
        };
        let all = flat(&read(LONG, Over));
        let mut most = 0;
        for (at, _) in LONG.char_indices() {
            let so_far = read(&LONG[..at], Going);
            let words = flat(&so_far);
            assert!(words.len() >= most, "at {at}: {:?}", &LONG[..at]);
            assert_eq!(words, all[..words.len()], "at {at}: {:?}", &LONG[..at]);
            most = words.len();
            for (before, after) in so_far.iter().zip(read(LONG, Over)) {
                assert_eq!(before.kind, after.kind);
            }
        }
    }

    #[test]
    fn a_word_is_given_as_soon_as_it_is_whole() {
        let count = |text: &str| {
            read(text, Going)
                .iter()
                .map(|line| line.words.len())
                .sum::<usize>()
        };
        assert_eq!(count("Four"), 0);
        assert_eq!(count("Four "), 1);
        assert_eq!(count("Four issues are"), 2);
        assert_eq!(count("Four issues are\n"), 3);
        assert_eq!(read("Four", Over).len(), 1);
        // The agent stops there: it is whole.
        let paused = |text: &str| {
            read(text, Paused)
                .iter()
                .map(|line| line.words.len())
                .sum::<usize>()
        };
        assert_eq!(
            (paused("Lima."), paused("12."), paused("It is Lima")),
            (1, 1, 3)
        );
        // These can't be shown as they are.
        assert_eq!(
            (
                paused("- "),
                paused("**"),
                paused("See [the"),
                paused("https://a.ex")
            ),
            (0, 0, 1, 0)
        );
        // A link, as soon as it is known to be one.
        assert_eq!(count("- [The guide](https:"), 0);
        let link = &read("- [The guide](https://a", Going)[0].words;
        assert!(link.len() == 2 && link[1].leads && link[1].link.as_deref() == Some(""));
        let link = &read("- [The guide](https://a.example/b_(c)) now", Over)[0].words;
        assert_eq!(link[1].link.as_deref(), Some("https://a.example/b_(c)"));
        assert_eq!(link[2].text, "now");
    }

    #[test]
    fn only_pages_and_mails_are_opened() {
        assert!(opens("https://example.com") && opens("HTTP://a.b") && opens("mailto:a@b.example"));
        for address in [
            "file:///C:/a.exe",
            "javascript:alert(1)",
            "C:\\a.exe",
            "",
            "https://a b",
        ] {
            assert!(!opens(address), "{address}");
        }
        let line = &read("[Here](file:///a.exe) now", Over)[0];
        assert_eq!(
            (line.words[0].text.as_str(), &line.words[0].link),
            ("Here", &None)
        );
    }

    #[test]
    fn a_sentence_ends_at_its_mark() {
        let ends = |text: &str| {
            ends_a_sentence(&Word {
                text: text.into(),
                ..Word::default()
            })
        };
        assert!(ends("done.") && ends("yes!") && ends("(there.)") && ends("»") == ends("a"));
        assert!(!ends("e.g.") && !ends("so,") && !ends("Mr."));
    }
}
