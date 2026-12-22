//! Cuts an answer into the pieces it is said in, as it is written.
//!
//! A voice says a whole piece better than words one by one, and starts
//! sooner on a short one: the first piece ends at the first pause ("Sure,"),
//! the second at the first that leaves enough to say, the others at the end
//! of their sentence. What is
//! written for the eye (code, marks of emphasis, addresses) is left out.

/// The fewest characters of the first piece, then of the second, when they
/// end at a comma.
const SHORTEST_OPENINGS: [usize; 2] = [4, 18];
/// The fewest characters of a piece that ends at the end of a sentence: a
/// shorter one ("Yes.") goes with the next, but for the first.
const SHORTEST_SENTENCE: usize = 12;
/// The length from which a sentence that doesn't end is cut at a pause.
const LONGEST: usize = 220;

/// An answer being cut.
#[derive(Debug, Default)]
pub struct Pieces {
    written: String,
    /// The pieces of the answer so far.
    said: usize,
    in_code: bool,
}

impl Pieces {
    /// Takes in what was written next: the pieces that are now whole.
    pub fn push(&mut self, text: &str) -> Vec<String> {
        self.written.push_str(text);
        let mut whole = Vec::new();
        loop {
            if let Some(fence) = self.written.find("```") {
                // What comes before the fence is whole, whatever it ends with.
                let before: String = self.written.drain(..fence + 3).collect();
                if !self.in_code {
                    self.cut_all(&before[..fence], &mut whole);
                }
                self.in_code = !self.in_code;
                continue;
            }
            if self.in_code {
                // Kept: a fence may be half written.
                let keep = self.written.len().saturating_sub(2);
                let keep = floor_boundary(&self.written, keep);
                self.written.drain(..keep);
                return whole;
            }
            let Some(end) = self.end_of_piece(&self.written) else {
                return whole;
            };
            let piece: String = self.written.drain(..end).collect();
            self.keep(&piece, &mut whole);
        }
    }

    /// The end of the answer: what is left to say.
    pub fn finish(&mut self) -> Option<String> {
        let left = std::mem::take(&mut self.written);
        let in_code = std::mem::take(&mut self.in_code);
        let mut whole = Vec::new();
        if !in_code {
            self.keep(&left, &mut whole);
        }
        self.said = 0;
        whole.pop()
    }

    fn cut_all(&mut self, text: &str, whole: &mut Vec<String>) {
        let mut left = text;
        while let Some(end) = self.end_of_piece(left) {
            self.keep(&left[..end], whole);
            left = &left[end..];
        }
        self.keep(left, whole);
    }

    fn keep(&mut self, piece: &str, whole: &mut Vec<String>) {
        let said = spoken(piece);
        if said.chars().any(char::is_alphanumeric) {
            self.said += 1;
            whole.push(said);
        }
    }

    /// Where the first piece of `text` ends, once it does.
    fn end_of_piece(&self, text: &str) -> Option<usize> {
        let mut characters = text.char_indices().peekable();
        let mut last_pause = None;
        let mut count = 0;
        while let Some((at, character)) = characters.next() {
            count += 1;
            let Some(&(next_at, next)) = characters.peek() else {
                // What follows says whether a mark ends anything: "3.5".
                // It is waited for, but for an opening that can only be one.
                let after_a_word = text[..at].trim_end().ends_with(char::is_alphabetic);
                let opens = self.said == 0
                    && count >= SHORTEST_OPENINGS[0]
                    && matches!(character, ',' | '!' | '?')
                    && after_a_word;
                return opens.then_some(text.len());
            };
            if character == '\n' {
                if count > 1 {
                    return Some(next_at);
                }
                continue;
            }
            if !next.is_whitespace() {
                continue;
            }
            match character {
                '.' | '!' | '?' | '…' => {
                    if character == '.' && abbreviated(&text[..next_at]) {
                        continue;
                    }
                    if self.said == 0 || count >= SHORTEST_SENTENCE {
                        return Some(next_at);
                    }
                }
                ',' | ';' | ':' | '—' | '–' => {
                    if SHORTEST_OPENINGS.get(self.said).is_some_and(|shortest| count >= *shortest) {
                        return Some(next_at);
                    }
                    last_pause = Some(next_at);
                    if count >= LONGEST {
                        return last_pause;
                    }
                }
                _ if count >= LONGEST => return Some(last_pause.unwrap_or(next_at)),
                _ => {}
            }
        }
        None
    }
}

fn floor_boundary(text: &str, mut at: usize) -> usize {
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

/// Whether the full stop `text` ends with is an abbreviation's, or a list's
/// number's.
fn abbreviated(text: &str) -> bool {
    let word = text
        .trim_end_matches('.')
        .rsplit(|c: char| c.is_whitespace() || c == '(')
        .next()
        .unwrap_or_default();
    let line = text.rsplit('\n').next().unwrap_or_default().trim();
    let numbers_a_line =
        line.trim_end_matches('.') == word && !word.is_empty() && word.chars().all(|c| c.is_ascii_digit());
    numbers_a_line
        || matches!(
            word.to_lowercase().as_str(),
            "e.g" | "i.e" | "vs" | "mr" | "mrs" | "dr" | "st" | "ex" | "cf" | "m" | "mme" | "mlle"
        )
}

/// `text` as it is said: without the marks written for the eye.
pub fn spoken(text: &str) -> String {
    let mut said = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(character) = rest.chars().next() {
        // A link is said by its name.
        if character == '['
            && let Some(middle) = rest.find("](")
            && let Some(end) = rest[middle..].find(')')
            && !rest[..middle].contains('\n')
        {
            said.push_str(&spoken(&rest[1..middle]));
            rest = &rest[middle + end + 1..];
            continue;
        }
        if rest.starts_with("https://") || rest.starts_with("http://") {
            let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
            let address = rest[..end].trim_end_matches(['.', ',', ')', ';']);
            let host = address
                .split("//")
                .nth(1)
                .and_then(|address| address.split('/').next())
                .unwrap_or_default();
            said.push_str(host.trim_start_matches("www."));
            rest = &rest[address.len()..];
            continue;
        }
        let at_start = said.is_empty() || said.ends_with('\n');
        match character {
            '*' | '`' | '|' => {}
            // Pictures have no sound.
            '\u{1F000}'..='\u{1FAFF}'
            | '\u{2600}'..='\u{27BF}'
            | '\u{FE0F}'
            | '\u{200D}' => {}
            '#' | '>' if at_start => {}
            '-' | '•' if at_start && rest[character.len_utf8()..].starts_with(' ') => {}
            // Of a name, as in `read_file`: said as two words.
            '_' => said.push(' '),
            _ => said.push(character),
        }
        rest = &rest[character.len_utf8()..];
    }
    said.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The pieces of `text`, written a few characters at a time.
    fn cut(text: &str) -> Vec<String> {
        let mut pieces = Pieces::default();
        let mut said = Vec::new();
        let characters: Vec<char> = text.chars().collect();
        for chunk in characters.chunks(3) {
            said.extend(pieces.push(&chunk.iter().collect::<String>()));
        }
        said.extend(pieces.finish());
        said
    }

    #[test]
    fn the_first_piece_ends_at_a_pause_and_the_others_at_their_sentence() {
        assert_eq!(
            cut("I looked at the parser, and two tests fail there. The first one, about quotes, is easy. Shall I fix it?"),
            [
                "I looked at the parser,",
                "and two tests fail there.",
                "The first one, about quotes, is easy.",
                "Shall I fix it?"
            ]
        );
    }

    #[test]
    fn a_short_first_sentence_is_said_at_once() {
        assert_eq!(cut("Yes. It works now."), ["Yes.", "It works now."]);
        assert_eq!(cut("Oui ! C'est corrigé."), ["Oui !", "C'est corrigé."]);
    }

    #[test]
    fn an_opening_word_is_said_while_the_rest_is_written() {
        assert_eq!(
            cut("Sure, but I need to know which app, and which page. Then I look."),
            ["Sure,", "but I need to know which app,", "and which page.", "Then I look."]
        );
        // Without waiting for what follows, when it can only be a pause.
        let mut pieces = Pieces::default();
        assert_eq!(pieces.push("D'accord,"), ["D'accord,"]);
        assert_eq!(Pieces::default().push("About 1000,"), [""; 0]);
        assert_eq!(Pieces::default().push("In main."), [""; 0]);
        // The second may end at a comma too, and the others are said whole.
        let rest = " je regarde les tests de l'analyseur, puis ceux des réglages, avec";
        assert_eq!(pieces.push(rest), ["je regarde les tests de l'analyseur,"]);
    }

    #[test]
    fn numbers_and_file_names_are_not_cut() {
        assert_eq!(
            cut("Version 3.5 is in main.rs now. e.g. this one stays whole."),
            ["Version 3.5 is in main.rs now.", "e.g. this one stays whole."]
        );
    }

    #[test]
    fn code_is_not_said() {
        assert_eq!(
            cut("Here is the fix:\n```rust\nfn main() { panic!(\"no. never.\"); }\n```\nIt compiles."),
            ["Here is the fix:", "It compiles."]
        );
        assert_eq!(
            cut("J'ai écrit à M. Dupont hier. C'est fait."),
            ["J'ai écrit à M. Dupont hier.", "C'est fait."]
        );
        // Not closed when the answer ends.
        assert_eq!(cut("Look:\n```\nlet a = 1;"), ["Look:"]);
    }

    #[test]
    fn marks_for_the_eye_are_left_out() {
        assert_eq!(
            spoken("## **Done**: see [the docs](https://a.b/c) and `read_file`"),
            "Done: see the docs and read file"
        );
        assert_eq!(
            spoken("- open https://www.example.com/a/b?c=1."),
            "open example.com."
        );
        assert_eq!(spoken("Done ✅ 🎉"), "Done");
    }

    #[test]
    fn a_sentence_that_never_ends_is_cut() {
        let long = "word ".repeat(200);
        assert!(cut(&long).iter().all(|piece| piece.len() < 300));
    }

    #[test]
    fn an_answer_of_marks_alone_says_nothing() {
        assert!(cut("---\n***\n").is_empty());
    }
}
