//! Lines for PowerShell.

use super::{Judge, Kind, OPAQUE, Odd, Read, Word};

impl Judge {
    pub(super) fn powershell(&mut self, text: &str) -> Read<()> {
        self.within(|judge| Reader { text: text.chars().collect(), at: 0, judge, pairs: false }.list(None))
    }
}

struct Reader<'a> {
    text: Vec<char>,
    at: usize,
    judge: &'a mut Judge,
    /// It is among the names and values of a table.
    pairs: bool,
}

/// What a block of the language's own begins with: what it holds is read by
/// itself.
const BLOCKS: [&str; 18] = [
    "if", "elseif", "else", "foreach", "for", "while", "do", "until", "try", "catch", "finally",
    "switch", "process", "begin", "end", "param", "in", "trap",
];
const LEAVES: [&str; 6] = ["return", "throw", "exit", "break", "continue", "using"];
/// A block, among the words around it.
const BLOCK: &str = "{}";

/// What can be asked of a value, and only looks or works on what is in
/// memory.
const LOOKS: [&str; 98] = [
    "tostring", "substring", "split", "trim", "trimstart", "trimend", "replace", "contains",
    "startswith", "endswith", "indexof", "lastindexof", "tolower", "toupper", "tolowerinvariant",
    "toupperinvariant", "padleft", "padright", "gettype", "format", "join", "matches", "match",
    "ismatch", "add", "addrange", "adddays", "addhours", "addminutes", "addseconds", "addmonths",
    "getenumerator", "round", "floor", "ceiling", "max", "min", "abs", "parse", "tryparse",
    "equals", "compareto", "toarray", "tolist", "getfiles", "getdirectories", "enumeratefiles",
    "enumeratedirectories", "exists", "readalltext", "readalllines", "readlines", "readallbytes",
    "getfolderpath", "getenvironmentvariable", "combine", "getfilename",
    "getfilenamewithoutextension", "getextension", "getdirectoryname", "getfullpath",
    "gettemppath", "isnullorempty", "isnullorwhitespace", "containskey", "containsvalue",
    "trygetvalue", "touniversaltime", "tolocaltime", "getstring", "getbytes", "getencoding",
    "frombase64string", "tobase64string", "newguid", "subtract", "where", "first", "last", "count",
    "refresh", "waitforexit", "foreach", "fromfile", "clone", "dispose", "getpixel", "computehash", "create", "frommilliseconds",
    "fromseconds", "insert", "remove", "reverse", "sort", "append", "appendline", "push",
];
/// Those that make a picture in memory.
const DRAWS: [&str; 8] = [
    "drawimage", "drawstring", "drawrectangle", "drawline", "fillrectangle", "clear", "fromimage",
    "measurestring",
];
/// The classes of which `create`, `remove` and the like do more than work on
/// what is in memory.
const ACTS: [&str; 8] = [
    "[scriptblock]", "[system.io.", "[io.", "[microsoft.win32.", "[diagnostics.",
    "[system.diagnostics.", "[system.management.automation.", "[activator]",
];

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

    fn list(&mut self, close: Option<char>) -> Read<()> {
        let mut words: Vec<Word> = Vec::new();
        let mut called = false;
        macro_rules! part {
            () => {{
                let words = std::mem::take(&mut words);
                self.part(&words, std::mem::take(&mut called))?
            }};
        }
        loop {
            while matches!(self.peek(), Some(' ' | '\t' | '\r'))
                || self.peek() == Some('`') && matches!(self.follows(1), Some('\n' | '\r'))
            {
                self.at += if self.peek() == Some('`') { 2 } else { 1 };
            }
            let Some(letter) = self.peek() else {
                part!();
                return if close.is_none() { Ok(()) } else { Err(Odd) };
            };
            if Some(letter) == close {
                self.at += 1;
                part!();
                return Ok(());
            }
            match letter {
                '\n' | ';' => {
                    self.at += 1;
                    part!();
                }
                '|' => {
                    self.at += 1;
                    self.takes('|');
                    part!();
                }
                '&' => {
                    self.at += 1;
                    if self.takes('&') || !words.is_empty() {
                        part!();
                    } else {
                        called = true;
                    }
                }
                '#' => while self.peek().is_some_and(|letter| letter != '\n') {
                    self.at += 1;
                },
                '<' if self.follows(1) == Some('#') => {
                    while !(self.peek() == Some('#') && self.follows(1) == Some('>')) {
                        if self.peek().is_none() {
                            return Err(Odd);
                        }
                        self.at += 1;
                    }
                    self.at += 2;
                }
                '<' | ')' | '}' | ']' => return Err(Odd),
                ',' => self.at += 1,
                '=' => {
                    self.at += 1;
                    self.takes('=');
                    words.push(Word::of("="));
                }
                '{' => {
                    self.at += 1;
                    self.inside('}')?;
                    words.push(Word::of(BLOCK));
                }
                '>' => {
                    self.at += 1;
                    self.takes('>');
                    if self.takes('&') {
                        self.at += 1;
                        continue;
                    }
                    while self.takes(' ') {}
                    if self.peek() == Some('$') && self.said(self.at, "$null") {
                        self.at += 5;
                        continue;
                    }
                    let file = self.word()?;
                    self.judge.writes(&file.text);
                }
                _ => {
                    let word = self.word()?;
                    let numbered = !word.quoted
                        && self.peek() == Some('>')
                        && word.text.chars().all(|letter| letter.is_ascii_digit() || letter == '*');
                    if !numbered {
                        words.push(word);
                    }
                }
            }
        }
    }

    fn said(&self, at: usize, what: &str) -> bool {
        what.chars().enumerate().all(|(by, letter)| {
            self.text.get(at + by).is_some_and(|there| there.eq_ignore_ascii_case(&letter))
        })
    }

    fn inside(&mut self, close: char) -> Read<()> {
        self.within(close, false)
    }

    fn within(&mut self, close: char, pairs: bool) -> Read<()> {
        if self.judge.deep >= Judge::DEEPEST {
            return Err(Odd);
        }
        self.judge.deep += 1;
        let before = std::mem::replace(&mut self.pairs, pairs);
        let read = self.list(Some(close));
        self.pairs = before;
        self.judge.deep -= 1;
        read
    }

    /// Whether what is between the braces here is only words and commas.
    fn is_of_ends(&self) -> bool {
        let inside = self.text[self.at + 1..].iter().take_while(|letter| **letter != '}');
        let inside: String = inside.collect();
        inside.contains(',')
            && inside.chars().all(|letter| letter.is_alphanumeric() || ",._-*".contains(letter))
    }

    fn word(&mut self) -> Read<Word> {
        let mut word = Word {
            quoted: matches!(self.peek(), Some('\'' | '"' | '$')),
            ..Word::default()
        };
        let from = self.at;
        while let Some(letter) = self.peek() {
            match letter {
                // The several ends of a name, as other shells write them.
                '{' if self.at > from && !word.quoted && self.is_of_ends() => {
                    while let Some(letter) = self.peek() {
                        self.at += 1;
                        word.text.push(letter);
                        if letter == '}' {
                            break;
                        }
                    }
                }
                ' ' | '\t' | '\r' | '\n' | ';' | '&' | '|' | ')' | '<' | '>' | ',' | '{' | '}'
                | ']' => break,
                // Of a value being given, and not of an option.
                '=' if self.pairs || word.quoted || word.text.starts_with('[') => break,
                '`' => {
                    self.at += 1;
                    let Some(letter) = self.peek() else { return Err(Odd) };
                    self.at += 1;
                    word.text.push(letter);
                }
                '\'' => {
                    self.at += 1;
                    self.plain(&mut word.text)?;
                }
                '"' => {
                    self.at += 1;
                    self.quoted(&mut word.text)?;
                }
                '@' if self.at == from => {
                    self.at += 1;
                    match self.peek() {
                        Some('(') => {
                            self.at += 1;
                            self.inside(')')?;
                            word.text.push(OPAQUE);
                        }
                        Some('{') => {
                            self.at += 1;
                            self.within('}', true)?;
                            word.text.push(OPAQUE);
                        }
                        Some(mark @ ('\'' | '"')) => {
                            word.quoted = true;
                            self.under(mark, &mut word.text)?;
                        }
                        // The options of a command, held by a name.
                        _ => return Err(Odd),
                    }
                }
                '$' => {
                    self.at += 1;
                    let given = self.at == from + 1;
                    self.filled(&mut word.text, given)?;
                }
                '(' => {
                    self.at += 1;
                    // Of a value, and not after the name of a class.
                    if word.quoted || word.text.starts_with(['[', OPAQUE]) {
                        self.asked(&word.text)?;
                    }
                    self.inside(')')?;
                    word.text.push(OPAQUE);
                }
                '[' => {
                    // A class, or one of several things.
                    while let Some(letter) = self.peek() {
                        self.at += 1;
                        if letter == '(' {
                            return Err(Odd);
                        }
                        word.text.push(letter);
                        if letter == ']' {
                            break;
                        }
                    }
                    if !word.text.ends_with(']') {
                        return Err(Odd);
                    }
                    // `[string[]]`
                    while self.takes(']') {
                        word.text.push(']');
                    }
                }
                letter => {
                    self.at += 1;
                    word.text.push(letter);
                }
            }
        }
        if self.at == from { Err(Odd) } else { Ok(word) }
    }

    /// Takes in what is asked of a value, `text` being all that is before
    /// the parenthesis.
    fn asked(&mut self, text: &str) -> Read<()> {
        let of = text.rfind("::").map(|at| (at, 2)).max(text.rfind('.').map(|at| (at, 1)));
        let Some((at, long)) = of else { return Ok(()) };
        let what = text[at + long..].to_lowercase();
        if what.is_empty() || !what.chars().all(char::is_alphanumeric) {
            return if what.is_empty() || what.contains(OPAQUE) { Err(Odd) } else { Ok(()) };
        }
        let class = text.to_lowercase();
        let acts = long == 2 && ACTS.iter().any(|of| class.starts_with(of))
            && matches!(&*what, "create" | "remove" | "clear" | "append" | "replace" | "insert");
        match &*what {
            _ if acts => self.judge.finds(Kind::Grave, text),
            what if LOOKS.contains(&what) || DRAWS.contains(&what) => {}
            "closemainwindow" | "kill" => self.judge.finds(Kind::Stops, ""),
            "save" | "writealltext" | "writealllines" | "writeallbytes" | "appendalltext"
            | "createdirectory" | "write" | "writeline" | "flush" | "close" => {
                self.judge.finds(Kind::Changes, "");
            }
            _ => self.judge.finds(Kind::Grave, text),
        }
        Ok(())
    }

    fn plain(&mut self, into: &mut String) -> Read<()> {
        loop {
            let Some(letter) = self.peek() else { return Err(Odd) };
            self.at += 1;
            if letter == '\'' && !self.takes('\'') {
                return Ok(());
            }
            into.push(letter);
        }
    }

    fn quoted(&mut self, into: &mut String) -> Read<()> {
        loop {
            let Some(letter) = self.peek() else { return Err(Odd) };
            self.at += 1;
            match letter {
                '"' if !self.takes('"') => return Ok(()),
                '`' => {
                    into.extend(self.peek());
                    self.at += 1;
                }
                '$' => self.filled(into, false)?,
                letter => into.push(letter),
            }
        }
    }

    /// Text over several lines.
    fn under(&mut self, mark: char, into: &mut String) -> Read<()> {
        self.at += 1;
        let mut body = String::new();
        loop {
            let Some(letter) = self.peek() else { return Err(Odd) };
            self.at += 1;
            if letter == '\n' && self.peek() == Some(mark) && self.follows(1) == Some('@') {
                self.at += 2;
                break;
            }
            body.push(letter);
        }
        if mark == '"' && body.contains("$(") {
            return Err(Odd);
        }
        into.push_str(&body);
        Ok(())
    }

    /// What follows a `$`. With `given`, it may be given a value.
    fn filled(&mut self, into: &mut String, given: bool) -> Read<()> {
        match self.peek() {
            Some('(') => {
                self.at += 1;
                self.inside(')')?;
                into.push(OPAQUE);
            }
            Some('{') => {
                while let Some(letter) = self.peek() {
                    self.at += 1;
                    if letter == '}' {
                        break;
                    }
                }
                into.push(OPAQUE);
            }
            Some(letter) if letter.is_alphabetic() || "_?$^".contains(letter) => {
                let mut name = String::new();
                while let Some(letter) = self.peek()
                    && (letter.is_alphanumeric() || letter == '_' || name.is_empty()
                        || letter == ':' && self.follows(1).is_some_and(char::is_alphabetic))
                {
                    self.at += 1;
                    name.push(letter);
                }
                let mut then = self.at;
                while self.text.get(then) == Some(&' ') {
                    then += 1;
                }
                let next = (self.text.get(then), self.text.get(then + 1));
                if given && matches!(next, (Some('='), _) | (Some('+' | '-' | '*' | '/'), Some('='))) {
                    into.push('$');
                    into.push_str(&name.to_lowercase());
                    return Ok(());
                }
                if given && self.said(then, "in ") {
                    self.judge.values.remove(&name.to_lowercase());
                }
                match self.judge.value(&name.to_lowercase()) {
                    Some(value) if value.starts_with('-') => return Err(Odd),
                    Some(value) => into.push_str(value),
                    None => into.push(OPAQUE),
                }
            }
            _ => into.push('$'),
        }
        Ok(())
    }

    fn part(&mut self, words: &[Word], called: bool) -> Read<()> {
        let [first, rest @ ..] = words else { return if called { Err(Odd) } else { Ok(()) } };
        if called {
            // A block, or a program by its name.
            return if first.is(BLOCK) { Ok(()) } else { self.judge.program(words) };
        }
        if let Some(at) = words.iter().position(|word| word.is("=")).filter(|at| (1..=3).contains(at)) {
            return self.given(&words[..at], &words[at + 1..]);
        }
        let lower = first.text.to_lowercase();
        let bare = lower.trim_end_matches(OPAQUE);
        if first.quoted || lower.is_empty() {
            return Ok(());
        }
        self.judge.again |= matches!(bare, "foreach" | "for" | "while" | "do" | "function" | "filter" | "foreach-object" | "%");
        if first.is(BLOCK) || BLOCKS.contains(&bare) {
            // What follows a block is another command.
            let after = rest.iter().position(|word| {
                let word = word.text.to_lowercase();
                word != BLOCK && !BLOCKS.contains(&word.trim_end_matches(OPAQUE))
                    && !word.starts_with([OPAQUE, '[', '-'])
            });
            return match after {
                Some(at) if at > 0 || first.is(BLOCK) || bare == "else" => self.part(&rest[at..], false),
                Some(_) if bare == "in" || bare == "switch" => Ok(()),
                Some(_) => Err(Odd),
                None => Ok(()),
            };
        }
        if LEAVES.contains(&bare) {
            return self.part(rest, false);
        }
        if bare == "function" || bare == "filter" {
            if let Some(name) = rest.first() {
                self.judge.made.insert(name.text.trim_end_matches(OPAQUE).to_lowercase());
            }
            return Ok(());
        }
        // A value: what is asked of it was judged as it was read.
        let value = lower.starts_with([OPAQUE, '[', '+', '=', '!'])
            || lower.starts_with('-')
            || lower.contains("..") && lower.chars().all(|letter| letter.is_ascii_digit() || matches!(letter, '.' | OPAQUE))
            || lower.trim_end_matches(OPAQUE).trim_end_matches(['.', '/', '*', '+', '-', '%']).parse::<f64>().is_ok();
        if value {
            return Ok(());
        }
        if first.is(".") {
            self.judge.finds(Kind::Runs, rest.first().map_or("", |word| &word.text));
            return Ok(());
        }
        self.judge.program(words)
    }

    /// `to` is given the value of `from`.
    fn given(&mut self, to: &[Word], from: &[Word]) -> Read<()> {
        let to = to
            .iter()
            .rfind(|word| !matches!(&*word.text, "+" | "-" | "*" | "/" | "??"))
            .ok_or(Odd)?;
        let name = to.text.trim_end_matches(['+', '-', '*', '/']);
        let name = name.rsplit_once(']').map_or(name, |(_, name)| name);
        match name.strip_prefix('$') {
            Some(name) if !name.contains(['.', '[']) => {
                let value = match from {
                    [one] if one.quoted => Some(&*one.text),
                    _ => None,
                };
                self.judge.gives(name, value);
            }
            // One of its parts: of a file, it would change it.
            _ if to.text.contains(OPAQUE) && to.text.contains('.') => {
                self.judge.finds(Kind::Changes, "");
            }
            _ => {}
        }
        self.part(from, false)
    }
}
