//! Lines for bash, zsh and sh.

use super::{APART, Judge, Kind, OPAQUE, Odd, Read, Word};

impl Judge {
    pub(super) fn posix(&mut self, text: &str) -> Read<()> {
        self.within(|judge| {
            Reader { text: text.chars().collect(), at: 0, judge, waiting: Vec::new() }.list(None)
        })
    }
}

struct Reader<'a> {
    text: Vec<char>,
    at: usize,
    judge: &'a mut Judge,
    /// The ends of what is written under the line, and whether the shell
    /// leaves it as it is.
    waiting: Vec<(String, bool)>,
}

/// What stands before a command and changes nothing of it.
const BEFORE: [&str; 10] =
    ["if", "then", "elif", "else", "do", "while", "until", "!", "{", "time"];
const AFTER: [&str; 3] = ["fi", "done", "}"];

impl Reader<'_> {
    fn peek(&self) -> Option<char> {
        self.text.get(self.at).copied()
    }

    fn follows(&self, by: usize) -> Option<char> {
        self.text.get(self.at + by).copied()
    }

    fn takes(&mut self, letter: char) -> bool {
        let there = self.peek() == Some(letter);
        self.at += usize::from(there);
        there
    }

    fn blank(&mut self) {
        loop {
            match self.peek() {
                Some(' ' | '\t' | '\r') => self.at += 1,
                Some('\\') if self.follows(1) == Some('\n') => self.at += 2,
                _ => return,
            }
        }
    }

    /// Reads parts up to `close`, or the end.
    fn list(&mut self, close: Option<char>) -> Read<()> {
        let mut words: Vec<Word> = Vec::new();
        loop {
            self.blank();
            let Some(letter) = self.peek() else {
                self.part(&words)?;
                return if close.is_none() { Ok(()) } else { Err(Odd) };
            };
            if Some(letter) == close {
                self.at += 1;
                return self.part(&words);
            }
            match letter {
                '\n' => {
                    self.at += 1;
                    self.under()?;
                    self.part(&std::mem::take(&mut words))?;
                    self.judge.given = None;
                }
                '#' => while self.peek().is_some_and(|letter| letter != '\n') {
                    self.at += 1;
                },
                ';' => {
                    self.at += 1;
                    self.part(&std::mem::take(&mut words))?;
                }
                '&' => {
                    self.at += 1;
                    if self.takes('>') {
                        self.takes('>');
                        self.reads_target()?;
                    } else {
                        self.takes('&');
                        self.part(&std::mem::take(&mut words))?;
                    }
                }
                '|' => {
                    self.at += 1;
                    let _ = self.takes('|') || self.takes('&');
                    self.part(&std::mem::take(&mut words))?;
                }
                '(' => {
                    self.at += 1;
                    if words.iter().all(|word| BEFORE.iter().any(|before| word.is(before))) {
                        if self.peek() == Some('(') {
                            return Err(Odd);
                        }
                        self.inside(')')?;
                        words.push(Word::of("("));
                    } else if let [name] = words.as_slice()
                        && self.takes(')')
                    {
                        self.judge.made.insert(name.text.clone());
                        self.judge.again = true;
                        words.clear();
                    } else if let Some(name) = words
                        .last()
                        .filter(|word| !word.quoted)
                        .and_then(|word| word.text.strip_suffix('='))
                    {
                        // Several values.
                        self.judge.gives(name, None);
                        words.pop();
                        while !self.takes(')') {
                            self.blank();
                            match self.peek() {
                                Some(')') => {}
                                Some('\n') => self.at += 1,
                                Some(_) => drop(self.word()?),
                                None => return Err(Odd),
                            }
                        }
                    } else {
                        return Err(Odd);
                    }
                }
                ')' => return Err(Odd),
                '<' => {
                    self.at += 1;
                    if self.takes('(') {
                        self.inside(')')?;
                        words.push(Word::of(OPAQUE));
                    } else if self.takes('<') {
                        if self.takes('<') {
                            self.blank();
                            self.word()?;
                        } else {
                            self.takes('-');
                            self.blank();
                            let plain = matches!(self.peek(), Some('\'' | '"' | '\\'));
                            let end = self.word()?;
                            self.waiting.push((end.text, plain));
                        }
                    } else {
                        if self.takes('>') {
                            return Err(Odd);
                        }
                        self.takes('&');
                        self.blank();
                        self.word()?;
                    }
                }
                '>' => {
                    self.at += 1;
                    if self.takes('(') {
                        self.inside(')')?;
                        words.push(Word::of(OPAQUE));
                    } else {
                        let _ = self.takes('>') || self.takes('|');
                        self.reads_target()?;
                    }
                }
                _ => {
                    let word = self.word()?;
                    let numbered = !word.quoted
                        && !word.text.is_empty()
                        && word.text.chars().all(|letter| letter.is_ascii_digit())
                        && matches!(self.peek(), Some('<' | '>'));
                    if word.is("[[") {
                        self.test()?;
                        words.push(Word::of("["));
                    } else if word.text.contains(APART) {
                        let apart = word.text.split(APART).filter(|part| !part.is_empty());
                        words.extend(apart.map(|part| Word { text: part.into(), quoted: true }));
                    } else if !numbered {
                        words.push(word);
                    }
                }
            }
        }
    }

    fn inside(&mut self, close: char) -> Read<()> {
        if self.judge.deep >= Judge::DEEPEST {
            return Err(Odd);
        }
        self.judge.deep += 1;
        // Where it goes in there, it comes back from.
        let at = self.judge.at.clone();
        let read = self.list(Some(close));
        self.judge.at = at;
        self.judge.deep -= 1;
        read
    }

    /// What follows a `>`.
    fn reads_target(&mut self) -> Read<()> {
        let another = self.takes('&');
        self.blank();
        let file = self.word()?;
        let numbered = file.text == "-" || file.text.chars().all(|letter| letter.is_ascii_digit());
        if !(another && numbered) {
            self.judge.writes(&file.text);
            self.judge.into = Some(self.judge.placed(&file.text));
        }
        Ok(())
    }

    /// What is between `[[` and `]]`.
    fn test(&mut self) -> Read<()> {
        while let Some(letter) = self.peek() {
            self.at += 1;
            match letter {
                '`' => return Err(Odd),
                '$' if self.peek() == Some('(') => return Err(Odd),
                ']' if self.takes(']') => return Ok(()),
                _ => {}
            }
        }
        Err(Odd)
    }

    /// What is written under the line.
    fn under(&mut self) -> Read<()> {
        for (end, plain) in std::mem::take(&mut self.waiting) {
            let mut body = String::new();
            loop {
                if self.at >= self.text.len() {
                    return Err(Odd);
                }
                let mut line = String::new();
                while let Some(letter) = self.peek() {
                    self.at += 1;
                    if letter == '\n' {
                        break;
                    }
                    line.push(letter);
                }
                if line.trim_start_matches('\t').trim_end_matches('\r') == end {
                    break;
                }
                body.push_str(&line);
                body.push('\n');
            }
            if !plain && (body.contains("$(") || body.contains('`')) {
                return Err(Odd);
            }
            self.judge.given = Some(body);
        }
        Ok(())
    }

    fn word(&mut self) -> Read<Word> {
        let mut word = Word {
            quoted: matches!(self.peek(), Some('\'' | '"')),
            ..Word::default()
        };
        let from = self.at;
        while let Some(letter) = self.peek() {
            match letter {
                ' ' | '\t' | '\r' | '\n' | ';' | '&' | '|' | '(' | ')' | '<' | '>' => break,
                '\\' => {
                    self.at += 1;
                    let Some(letter) = self.peek() else { return Err(Odd) };
                    self.at += 1;
                    if letter != '\n' {
                        word.text.push(letter);
                    }
                }
                '\'' => {
                    self.at += 1;
                    loop {
                        let Some(letter) = self.peek() else { return Err(Odd) };
                        self.at += 1;
                        if letter == '\'' {
                            break;
                        }
                        word.text.push(letter);
                    }
                }
                '"' => {
                    self.at += 1;
                    self.quoted(&mut word.text)?;
                }
                '$' => {
                    self.at += 1;
                    self.filled(&mut word.text, false)?;
                }
                '`' => {
                    self.at += 1;
                    self.ticks(&mut word.text)?;
                }
                letter => {
                    self.at += 1;
                    word.text.push(letter);
                }
            }
        }
        if self.at == from { Err(Odd) } else { Ok(word) }
    }

    fn quoted(&mut self, into: &mut String) -> Read<()> {
        loop {
            let Some(letter) = self.peek() else { return Err(Odd) };
            self.at += 1;
            match letter {
                '"' => return Ok(()),
                '\\' => match self.peek() {
                    Some(letter @ ('$' | '`' | '"' | '\\')) => {
                        self.at += 1;
                        into.push(letter);
                    }
                    Some('\n') => self.at += 1,
                    _ => into.push('\\'),
                },
                '$' => self.filled(into, true)?,
                '`' => self.ticks(into)?,
                letter => into.push(letter),
            }
        }
    }

    fn ticks(&mut self, into: &mut String) -> Read<()> {
        let mut inner = String::new();
        loop {
            let Some(letter) = self.peek() else { return Err(Odd) };
            self.at += 1;
            match letter {
                '`' => break,
                '\\' if matches!(self.peek(), Some('`' | '\\' | '$')) => {
                    inner.extend(self.peek());
                    self.at += 1;
                }
                letter => inner.push(letter),
            }
        }
        into.push(OPAQUE);
        self.judge.posix(&inner)
    }

    /// What follows a `$`.
    fn filled(&mut self, into: &mut String, quoted: bool) -> Read<()> {
        match self.peek() {
            Some('(') if self.follows(1) == Some('(') => {
                let from = self.at;
                let mut deep = 0;
                while let Some(letter) = self.peek() {
                    self.at += 1;
                    match letter {
                        '(' => deep += 1,
                        ')' => deep -= 1,
                        '`' => return Err(Odd),
                        '$' if self.peek() == Some('(') && self.follows(1) != Some('(') => {
                            self.at += 1;
                            self.inside(')')?;
                        }
                        _ => {}
                    }
                    if deep == 0 {
                        break;
                    }
                }
                if deep != 0 || self.at < from + 4 || self.text[self.at - 2] != ')' {
                    return Err(Odd);
                }
                into.push('1');
            }
            Some('(') => {
                self.at += 1;
                self.inside(')')?;
                into.push(OPAQUE);
            }
            Some('{') => {
                self.at += 1;
                let mut name = String::new();
                loop {
                    let Some(letter) = self.peek() else { return Err(Odd) };
                    self.at += 1;
                    match letter {
                        '}' => break,
                        '`' => return Err(Odd),
                        '$' if self.peek() == Some('(') => return Err(Odd),
                        letter => name.push(letter),
                    }
                }
                if name.starts_with('!') || name.contains("@P") {
                    return Err(Odd);
                }
                if name.chars().all(|letter| letter.is_alphanumeric() || letter == '_') {
                    self.known(&name, into, quoted)?;
                } else if let Some((name, _)) = name.split_once(['%', '#']).filter(|(name, _)| !name.is_empty()) {
                    // A part of it, that is where it is.
                    self.known(name, into, quoted)?;
                } else {
                    into.push(OPAQUE);
                }
            }
            Some('\'') if !quoted => {
                self.at += 1;
                let mut before = ' ';
                loop {
                    let Some(letter) = self.peek() else { return Err(Odd) };
                    self.at += 1;
                    if letter == '\'' && before != '\\' {
                        break;
                    }
                    before = if before == '\\' { ' ' } else { letter };
                }
                into.push(OPAQUE);
            }
            Some(letter) if letter.is_alphabetic() || letter == '_' => {
                let mut name = String::new();
                while let Some(letter) = self.peek()
                    && (letter.is_alphanumeric() || letter == '_')
                {
                    self.at += 1;
                    name.push(letter);
                }
                self.known(&name, into, quoted)?;
            }
            Some(letter) if letter.is_ascii_digit() || "?$#@*!-".contains(letter) => {
                self.at += 1;
                into.push(OPAQUE);
            }
            _ => into.push('$'),
        }
        Ok(())
    }

    fn known(&mut self, name: &str, into: &mut String, quoted: bool) -> Read<()> {
        match self.judge.value(name) {
            Some(value) if !quoted => {
                let mut first = true;
                for part in value.split(char::is_whitespace).filter(|part| !part.is_empty()) {
                    if !std::mem::take(&mut first) {
                        into.push(APART);
                    }
                    into.push_str(part);
                }
            }
            Some(value) => into.push_str(value),
            None => into.push(OPAQUE),
        }
        Ok(())
    }

    /// One command, with what stands around it.
    fn part(&mut self, words: &[Word]) -> Read<()> {
        if let Some(file) = self.judge.into.take()
            && let [only] = words
            && only.is("cat")
            && let Some(body) = self.judge.given.take()
        {
            self.judge.wrote.insert(file, body);
            return Ok(());
        }
        let mut words = words;
        self.judge.again |= words.first().is_some_and(|word| word.is("while") || word.is("until") || word.is("for"));
        while let [first, rest @ ..] = words {
            if BEFORE.iter().any(|before| first.is(before)) {
                words = rest;
            } else if AFTER.iter().any(|after| first.is(after)) || first.is("(") {
                return if rest.is_empty() { Ok(()) } else { Err(Odd) };
            } else {
                break;
            }
        }
        match words {
            [] => return Ok(()),
            [first, name, rest @ ..] if first.is("for") || first.is("select") => {
                let values = match rest {
                    [] => &[][..],
                    [word, values @ ..] if word.is("in") => values,
                    _ => return Err(Odd),
                };
                if values.iter().any(|value| value.text.starts_with('-')) {
                    return Err(Odd);
                }
                // What is done to each is told of them all.
                let told = values.iter().all(|value| {
                    !value.text.contains([OPAQUE, ',', '{']) && super::is_ordinary(&value.text)
                });
                let each: Vec<&str> = values.iter().map(|value| &*value.text).collect();
                let each = match each.as_slice() {
                    [one] => Some((*one).to_string()),
                    [] => None,
                    all => told.then(|| format!("{{{}}}", all.join(","))),
                };
                self.judge.gives(&name.text, each.as_deref());
                return Ok(());
            }
            [first, name, rest @ ..] if first.is("function") => {
                self.judge.made.insert(name.text.clone());
                self.judge.again = true;
                return self.part(rest);
            }
            [first, ..] if first.is("case") || first.is("coproc") || first.is("esac") => {
                return Err(Odd);
            }
            _ => {}
        }
        let mut given = Vec::new();
        while let [first, rest @ ..] = words
            && let Some((name, value)) = assigned(first)
        {
            given.push((name, value));
            words = rest;
        }
        if words.is_empty() {
            for (name, value) in given {
                self.judge.gives(name, Some(value));
            }
            return Ok(());
        }
        // Those are for the command alone.
        if given.iter().any(|(name, value)| super::tampers(name, Some(value))) {
            self.judge.finds(Kind::Grave, words.iter().map(|word| &*word.text).collect::<Vec<_>>().join(" "));
        }
        self.judge.program(words)
    }
}

/// The name and the value of `NAME=value`.
fn assigned(word: &Word) -> Option<(&str, &str)> {
    let (name, value) = word.text.split_once('=').filter(|_| !word.quoted)?;
    let name = name.strip_suffix('+').unwrap_or(name);
    let named = !name.is_empty()
        && !name.starts_with(|letter: char| letter.is_ascii_digit())
        && name.chars().all(|letter| letter.is_ascii_alphanumeric() || letter == '_');
    named.then_some((name, value))
}
