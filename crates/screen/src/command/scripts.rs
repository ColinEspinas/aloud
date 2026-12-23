//! Small programs written on a line, for sed, awk, Python and Node: whether
//! they only read.

use super::OPAQUE;

/// Whether `script`, for sed, neither writes a file nor runs anything.
pub fn sed_reads(script: &str) -> bool {
    let text: Vec<char> = script.chars().map(|letter| if letter == OPAQUE { '1' } else { letter }).collect();
    let mut at = 0;
    let until = |mut at: usize, mark: char, looked_for: bool| -> Option<usize> {
        let mut class = false;
        while let Some(&letter) = text.get(at) {
            match letter {
                '\\' => at += 1,
                '[' if looked_for => class = true,
                ']' => class = false,
                letter if letter == mark && !class => return Some(at + 1),
                _ => {}
            }
            at += 1;
        }
        // A bracket may be one of the text's own.
        None
    };
    while let Some(&letter) = text.get(at) {
        at += 1;
        match letter {
            ' ' | '\t' | '\n' | '\r' | ';' | '{' | '}' | '!' | ',' | '~' | '+' | '$' | 'I' | '0'..='9' => {}
            '/' => match until(at, '/', true) {
                Some(next) => at = next,
                None => return false,
            },
            '\\' => {
                let Some(&mark) = text.get(at) else { return false };
                match until(at + 1, mark, true) {
                    Some(next) => at = next,
                    None => return false,
                }
            }
            'p' | 'P' | 'd' | 'D' | 'q' | 'Q' | '=' | 'n' | 'N' | 'g' | 'G' | 'h' | 'H' | 'x' | 'l'
            | 'z' | 'F' => {}
            's' | 'y' => {
                let Some(&mark) = text.get(at) else { return false };
                let Some(next) = until(at + 1, mark, letter == 's').and_then(|next| until(next, mark, false)) else {
                    return false;
                };
                at = next;
                while let Some(&flag) = text.get(at)
                    && !matches!(flag, ';' | '\n' | '}' | ' ')
                {
                    if !matches!(flag, 'g' | 'p' | 'i' | 'I' | 'm' | 'M' | '0'..='9') {
                        return false;
                    }
                    at += 1;
                }
            }
            // Text put in, a mark, or a place to go to, up to the end of the
            // line.
            'a' | 'i' | 'c' | '#' | ':' | 'b' | 't' | 'T' | 'r' => {
                while text.get(at).is_some_and(|&letter| {
                    letter != '\n' && !(matches!(text[at - 1], '#') || letter == ';' && "bt:T".contains(text[at - 1]))
                }) {
                    at += 1;
                }
            }
            _ => return false,
        }
    }
    true
}

/// `code` without what is between quotes, which only is said.
fn unquoted(code: &str) -> String {
    let mut told = String::new();
    let mut quote = None;
    let mut letters = code.chars();
    while let Some(letter) = letters.next() {
        match quote {
            Some(_) if letter == '\\' => drop(letters.next()),
            Some(mark) if letter == mark => {
                quote = None;
                told.push(letter);
            }
            Some(_) => {}
            None => {
                if letter == '"' {
                    quote = Some(letter);
                }
                told.push(letter);
            }
        }
    }
    told
}

/// Whether `script`, for awk, neither writes a file nor runs anything.
pub fn awk_reads(script: &str) -> bool {
    // One between bars would be taken for that of a text.
    let barred = script.split('/').skip(1).step_by(2).any(|between| between.contains('"'));
    let told = if barred { script.to_string() } else { unquoted(script) };
    if ["system", "getline", "close", "fflush", "@load", "@include", "inplace"]
        .iter()
        .any(|word| script.contains(word))
    {
        return false;
    }
    told.split([';', '\n', '{', '}']).all(|part| {
        // `|` is a pipe, and `>` a file, only where something is printed.
        let Some(at) = part.find("print") else { return true };
        let printed = &part[at..];
        let mut deep = 0;
        let mut before = ' ';
        for letter in printed.chars() {
            match letter {
                '(' => deep += 1,
                ')' => deep -= 1,
                '>' if deep <= 0 => return false,
                '|' if deep <= 0 && before != '|' && !printed.contains("||") => return false,
                _ => {}
            }
            before = letter;
        }
        true
    })
}

/// What a script does with files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Script {
    Reads,
    /// It writes some, of a project's.
    Writes,
    Unknown,
}

/// What no script that is understood says: a place where the system, or the
/// settings of programs, are.
const KEPT: [&str; 22] = [
    ".ssh", ".bash", ".zsh", ".profile", ".gnupg", ".aws", ".npmrc", ".netrc", ".gitconfig",
    ".config", ".claude", ".git/", "hooks", "system32", "startup", "windows/", "windows\\", "/etc",
    "/usr", "library/", "program files", "authorized_keys",
];

fn written(code: &str, writes: bool) -> Script {
    let low = code.to_lowercase();
    match writes {
        false => Script::Reads,
        true if KEPT.iter().any(|kept| low.contains(kept)) => Script::Unknown,
        true => Script::Writes,
    }
}

/// What `code`, for Python, does: it uses nothing but what is known.
pub fn python_does(code: &str) -> Script {
    const KNOWN: [&str; 27] = [
        "json", "sys", "re", "math", "collections", "datetime", "csv", "itertools", "functools",
        "statistics", "textwrap", "glob", "base64", "hashlib", "struct", "string", "time",
        "os.path", "tomllib", "decimal", "difflib", "unicodedata", "operator", "random", "pprint",
        "html", "pathlib",
    ];
    if code.contains(OPAQUE) {
        return Script::Unknown;
    }
    let imports = code.split(['\n', ';']).map(str::trim).all(|line| {
        if let Some(names) = line.strip_prefix("import ") {
            names.split(',').all(|name| {
                // By its own name only: what is asked of it is looked at.
                name.trim() == "os"
                    || KNOWN.contains(&name.split(" as ").next().unwrap_or_default().trim())
            })
        } else if let Some(rest) = line.strip_prefix("from ") {
            KNOWN.contains(&rest.split(" import").next().unwrap_or_default().trim())
        } else {
            true
        }
    });
    // The way it is opened is its second word: with none it is read.
    let mut writes = code.contains("write_text") || code.contains("write_bytes");
    let mut opens = true;
    for (at, _) in code.match_indices("open") {
        let Some(inside) = code[at + 4..].strip_prefix('(') else {
            opens = false;
            break;
        };
        let inside = inside.split(')').next().unwrap_or_default();
        // One that a path is asked for has it first.
        let first = usize::from(!code[..at].ends_with('.'));
        for word in inside.split(',').skip(first).filter(|word| !word.trim().is_empty()) {
            let word = word.trim();
            let word = word.strip_prefix("mode=").unwrap_or(word);
            match word.trim_matches(['"', '\'']) {
                "r" | "rb" | "rt" => {}
                "w" | "a" | "wb" | "wt" | "r+" | "x" => writes = true,
                _ if ["encoding", "errors", "newline"].iter().any(|known| word.starts_with(known)) => {}
                _ => opens = false,
            }
        }
    }
    let bare = [
        "sys.stdout.write", ".write(", "write_text", "write_bytes", "os.path", "os.getcwd(",
        "os.listdir(", "os.scandir(", "os.walk(", "os.stat(", "os.getenv(", "os.environ.get(",
        "os.cpu_count(", "os.getpid(", "os.name", "os.sep", "import os",
    ]
    .iter()
    .fold(code.to_string(), |code, known| code.replace(known, ""));
    let passed = bare.split(|letter: char| !letter.is_alphanumeric() && letter != '_').any(|word| word == "os");
    let odd = [
        "exec", "eval", "compile(", "__", "getattr", "setattr", "globals", "locals", "vars(", "write",
        "unlink", "rmdir", "rename", "replace_with", "touch(", "mkdir", "chmod", "symlink", "input",
        "breakpoint", "sys.modules", "os.", "import_module",
    ]
    .iter()
    .any(|word| bare.replace("re.compile(", "").contains(word));
    if imports && opens && !odd && !passed { written(code, writes) } else { Script::Unknown }
}

/// What `code`, for Node, does: it uses nothing but what is known.
pub fn node_does(code: &str) -> Script {
    const READS: [&str; 9] = [
        "readFileSync", "readdirSync", "statSync", "lstatSync", "existsSync", "createReadStream",
        "readFile", "readdir", "realpathSync",
    ];
    const WRITES: [&str; 4] = ["writeFileSync", "appendFileSync", "mkdirSync", "copyFileSync"];
    if code.contains(OPAQUE) {
        return Script::Unknown;
    }
    let known = |what: &str| {
        let what = what.trim_start_matches("node:");
        what.ends_with(".json")
            || ["fs", "path", "os", "util", "readline", "url", "crypto", "assert"].contains(&what)
    };
    // What it brings in, by name.
    let mut names = vec!["fs".to_string()];
    for (at, _) in code.match_indices("require(") {
        let rest = &code[at + 8..];
        let Some(quote) = rest.chars().next().filter(|mark| matches!(mark, '"' | '\'')) else {
            return Script::Unknown;
        };
        let what = rest[1..].split(quote).next().unwrap_or_default();
        if !known(what) {
            return Script::Unknown;
        }
        if what.trim_start_matches("node:") == "fs" {
            let after = rest[1 + what.len()..].trim_start_matches([quote, ')']);
            if let Some(used) = after.strip_prefix('.') {
                if !READS.iter().chain(&WRITES).any(|file| used.starts_with(file)) {
                    return Script::Unknown;
                }
                continue;
            }
            let before = code[..at].trim_end().trim_end_matches('=').trim_end();
            let name = before
                .rsplit(|letter: char| !letter.is_alphanumeric() && letter != '_' && letter != '$')
                .next();
            // Taken apart, or passed on.
            if let Some(parts) = before.strip_suffix('}').and_then(|before| before.rsplit('{').next()) {
                if !parts.split(',').map(str::trim).all(|part| READS.contains(&part) || WRITES.contains(&part)) {
                    return Script::Unknown;
                }
                continue;
            }
            let Some(name) = name.filter(|name| !name.is_empty()) else { return Script::Unknown };
            names.push(name.into());
        }
    }
    let mut left = code.to_string();
    for line in code.split(['\n', ';']).map(str::trim).filter(|line| line.starts_with("import ")) {
        let Some((name, what)) = line[7..].split_once(" from ") else { return Script::Unknown };
        if !known(what.trim().trim_matches(['"', '\''])) || name.contains(" as ") || name.contains('*') {
            return Script::Unknown;
        }
        left = left.replace(line, "");
        if what.contains("fs") {
            match name.trim().strip_prefix('{') {
                Some(parts) => {
                    if !parts.trim_end_matches('}').split(',').map(str::trim).all(|part| {
                        READS.contains(&part) || WRITES.contains(&part)
                    }) {
                        return Script::Unknown;
                    }
                }
                None => names.push(name.trim().into()),
            }
        }
    }
    let used = |name: &String| {
        left.match_indices(name.as_str()).all(|(at, _)| {
            let rest = &left[at + name.len()..];
            let mine = !left[..at]
                .ends_with(|letter: char| letter.is_alphanumeric() || "_$.:/-".contains(letter));
            if !mine || rest.starts_with(|letter: char| letter.is_alphanumeric() || letter == '_') {
                return true;
            }
            match rest.trim_start().chars().next() {
                Some('.') => READS
                    .iter()
                    .chain(&WRITES)
                    .any(|file| rest.trim_start()[1..].starts_with(file)),
                // Between quotes, or a name of something else's.
                Some('=' | '"' | '\'' | ':' | '/') => true,
                _ => false,
            }
        })
    };
    let odd = [
        "import(", "import ", "eval", "Function", "child_process", "globalThis", "process.binding",
        "process.kill", "process.chdir", "process[", "fetch", "WebSocket", "XMLHttp", "constructor",
        "Reflect", "global.", "module.", ".call(", ".apply(", ".bind(", "Deno", "Bun", "unlink",
        "rmSync", "rmdir", "rename", "truncate", "symlink", "chmod", "openSync", "WriteStream",
        "cpSync", "utimes", ".rm(", ".cp(", "promises", "writeFile(", "appendFile(", "mkdir(",
        "process.env", "dlopen", "global[",
    ]
    .iter()
    .any(|word| left.contains(word));
    if odd || !names.iter().all(used) {
        return Script::Unknown;
    }
    written(code, WRITES.iter().any(|file| code.contains(file)))
}
