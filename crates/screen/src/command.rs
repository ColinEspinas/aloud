//! What a command does, besides looking.
//!
//! A line is read as its shell reads it: each of its parts, what runs inside
//! of them, and the files they write into. What only looks does nothing that
//! is told here. What isn't understood is never taken for that: it is
//! [`Kind::Grave`].

mod posix;
mod powershell;
mod programs;
mod scripts;

use std::collections::{HashMap, HashSet};

/// The shell a line is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shell {
    Posix,
    PowerShell,
    /// Either: it does all that it would do in each.
    Unknown,
}

/// The kinds of things a command does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// Files of the user's are made or changed.
    Changes,
    /// A project's own tools run: it is built, or tested.
    Builds,
    /// A program that isn't known runs.
    Runs,
    /// Programs are ended.
    Stops,
    /// Something is installed, or removed: for a project, or the computer.
    Installs,
    /// Files are deleted.
    Deletes,
    /// A folder is, with all that is in it.
    DeletesFolder,
    /// Something goes out.
    Sends,
    /// What can't be undone, costs, or isn't understood.
    Grave,
}

/// One thing a command does, and to what.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Does {
    pub kind: Kind,
    pub what: String,
}

/// What is installed for the whole computer.
const COMPUTER: &str = "computer";
/// The folders that are made again by who made them.
const MADE_AGAIN: [&str; 14] = [
    "target", "node_modules", "dist", "build", "out", ".next", ".nuxt", ".turbo", "__pycache__",
    ".pytest_cache", "coverage", ".parcel-cache", ".gradle", "obj",
];

impl Does {
    pub fn new(kind: Kind, what: impl Into<String>) -> Self {
        Self { kind, what: what.into() }
    }

    /// Whether a yes to this is one to `other`: it is the same kind of thing,
    /// to the same end, or something milder.
    pub fn covers(&self, other: &Does) -> bool {
        let within = |file: &str, folder: &str| {
            !folder.is_empty()
                && file.strip_prefix(folder).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        };
        let beside = |file: &str| file.rsplit_once('/').map_or(String::new(), |(at, _)| at.into());
        match other.kind {
            Kind::Changes => true,
            Kind::Builds => matches!(self.kind, Kind::Builds | Kind::Runs | Kind::Installs),
            Kind::Installs => {
                self.kind == Kind::Installs && (self.what == other.what || self.what == COMPUTER)
            }
            Kind::Deletes => match self.kind {
                Kind::Deletes => beside(&self.what) == beside(&other.what),
                Kind::DeletesFolder => within(&other.what, &self.what),
                _ => false,
            },
            Kind::DeletesFolder => {
                let name = |path: &str| path.rsplit('/').next().unwrap_or_default().to_string();
                self.kind == Kind::DeletesFolder
                    && (within(&other.what, &self.what)
                        || name(&self.what) == name(&other.what)
                            && MADE_AGAIN.contains(&name(&other.what).as_str()))
            }
            Kind::Runs => {
                self == other
                    || self.kind == Kind::Runs
                        && !beside(&self.what).is_empty()
                        && beside(&self.what) == beside(&other.what)
            }
            Kind::Stops | Kind::Sends | Kind::Grave => self == other,
        }
    }
}

/// What `command` does, for `shell`: nothing when it only looks.
pub fn does(command: &str, shell: Shell) -> Vec<Does> {
    if command.trim().is_empty() {
        return vec![Does::new(Kind::Grave, "")];
    }
    let mut all = Vec::new();
    let told = if shell == Shell::Unknown { is_plainly_for(command) } else { None };
    for (of, read) in [
        (Shell::Posix, Judge::posix as fn(&mut Judge, &str) -> Read<()>),
        (Shell::PowerShell, Judge::powershell),
    ] {
        if shell != Shell::Unknown && shell != of || told.is_some_and(|told| told != of) {
            continue;
        }
        let mut judge = Judge::default();
        if read(&mut judge, command).is_err() {
            judge.found.push(Does::new(Kind::Grave, command.trim()));
        }
        for does in judge.found {
            if !all.contains(&does) {
                all.push(does);
            }
        }
    }
    all
}

/// The only shell that would run `command`, when the other would refuse it as
/// it is written: it is read for that one alone.
fn is_plainly_for(command: &str) -> Option<Shell> {
    let line = command.trim();
    let loops = ["for ", "while ", "until ", "if "].iter().any(|word| {
        line.strip_prefix(word).is_some_and(|rest| !rest.trim_start().starts_with('('))
    });
    let ends = |word: &str| line.ends_with(word) && line[..line.len() - word.len()].ends_with([' ', ';', '\n']);
    if loops && (ends("done") || ends("fi")) {
        return Some(Shell::Posix);
    }
    // A value, or what is asked of one: nothing in the other. What stands
    // between two of these marks would run there.
    let verb = |rest: &str| {
        let name = rest.split([' ', ')']).next().unwrap_or_default();
        name.starts_with(char::is_uppercase) && name.contains('-')
    };
    let value = line.starts_with("$PS")
        || line.starts_with("$env:")
        || line.strip_prefix('[').is_some_and(|rest| rest.starts_with(char::is_alphabetic) && rest.contains("]::"))
        || line.strip_prefix('(').is_some_and(verb);
    (value && !line.contains(['`', '\n', ';', '&', '|'])).then_some(Shell::PowerShell)
}

/// Whether a folder called `name` is made again by who made it.
pub fn is_made_again(name: &str) -> bool {
    MADE_AGAIN.contains(&name)
}

/// Whether `file` is one of the user's work: not of the system's, nor one
/// that says how programs run. The paths of every system are read on each:
/// what isn't understood would pass for harmless.
pub fn is_ordinary(file: &str) -> bool {
    /// What a double click runs. The source of a program is the user's work.
    const RUNS: [&str; 21] = [
        "exe", "bat", "cmd", "ps1", "msi", "msix", "appx", "vbs", "vbe", "jse", "wsf", "wsh",
        "hta", "scr", "com", "pif", "reg", "lnk", "url", "cpl", "command",
    ];
    let whole = file.replace('\\', "/").to_lowercase();
    let parts: Vec<&str> = whole.split('/').filter(|part| !part.is_empty()).collect();
    let end = parts.last().and_then(|name| name.rsplit_once('.')).map(|(_, end)| end);
    !end.is_some_and(|end| RUNS.contains(&end))
        && !parts.iter().any(|part| is_kept(part))
        && !parts.get(top(&whole, &parts)).is_some_and(|first| PLACES.contains(first))
}

/// The folders of the system's, or of programs, by where they are.
const PLACES: [&str; 13] = [
    "windows", "library", "etc", "bin", "sbin", "usr", "boot", "dev", "lib", "opt", "system",
    "applications", "var",
];

/// Which of `parts`, of the path `whole`, is the first under its disk, or
/// under someone's folder.
fn top(whole: &str, parts: &[&str]) -> usize {
    let disk = match parts {
        ["mnt", disk, ..] if whole.starts_with('/') && disk.len() == 1 => 2,
        [disk, ..] if disk.ends_with(':') || whole.starts_with('/') && disk.len() == 1 => 1,
        _ => 0,
    };
    match parts.get(disk) {
        Some(&"~") => disk + 1,
        Some(&("users" | "home")) if disk > 0 || whole.starts_with('/') => disk + 2,
        _ => disk,
    }
}

/// Whether `part`, of a path and in lower case, is of the system's, or of
/// the settings of programs.
fn is_kept(part: &str) -> bool {
    /// Those that only say how a project is kept.
    const PLAIN: [&str; 9] = [
        ".", ".github", ".gitignore", ".gitattributes", ".editorconfig", ".dockerignore",
        ".nvmrc", ".node-version", ".gitkeep",
    ];
    part.starts_with('.') && !PLAIN.contains(&part) && !part.starts_with(".prettier")
        || ["program files", "program files (x86)", "programdata", "appdata", "system32", "startup"]
            .contains(&part)
}

/// A part of a line that its shell fills in, whose value isn't known.
const OPAQUE: char = '\u{1}';
/// Between the words that one name stands for.
const APART: char = '\u{2}';

/// The line does more than is understood.
#[derive(Debug)]
struct Odd;

type Read<T> = Result<T, Odd>;

#[derive(Clone, Debug, Default)]
struct Word {
    text: String,
    /// It begins with a quote: it is no word of the shell's own.
    quoted: bool,
}

impl Word {
    fn of(text: impl Into<String>) -> Self {
        Self { text: text.into(), quoted: false }
    }

    fn is(&self, text: &str) -> bool {
        !self.quoted && self.text == text
    }
}

/// What is known of a line, as it is read.
#[derive(Default)]
struct Judge {
    found: Vec<Does>,
    /// The values given to names on the line itself.
    values: HashMap<String, String>,
    /// The functions made on the line, whose own parts are judged.
    made: HashSet<String>,
    /// What is written under the line for its command to read.
    given: Option<String>,
    /// The file the command being read writes into.
    into: Option<String>,
    /// What the line itself has written into files.
    wrote: HashMap<String, String>,
    /// Where it went, when it did.
    at: Option<String>,
    /// The names whose value was used, and whether parts of the line may run
    /// again, with another.
    used: HashSet<String>,
    again: bool,
    deep: usize,
}

impl Judge {
    /// How deep a line can be inside another.
    const DEEPEST: usize = 12;

    fn finds(&mut self, kind: Kind, what: impl Into<String>) {
        let does = Does::new(kind, what);
        if !self.found.contains(&does) {
            self.found.push(does);
        }
    }

    fn within(&mut self, read: impl FnOnce(&mut Self) -> Read<()>) -> Read<()> {
        if self.deep >= Self::DEEPEST {
            return Err(Odd);
        }
        self.deep += 1;
        let done = read(self);
        self.deep -= 1;
        done
    }

    /// The value of the name `name`, as far as it is known.
    fn value(&mut self, name: &str) -> Option<&str> {
        if self.values.contains_key(name) {
            self.used.insert(name.into());
        }
        self.values.get(name).map(String::as_str).or(match name.to_lowercase().as_str() {
            "home" | "env:userprofile" | "env:home" => Some("~"),
            "tmpdir" | "env:temp" | "env:tmp" | "temp" | "tmp" => Some("/tmp"),
            "localappdata" | "env:localappdata" => Some("~/appdata/local"),
            "appdata" | "env:appdata" => Some("~/appdata/roaming"),
            "env:programfiles" | "programfiles" => Some("c:/program files"),
            "pwd" => Some("."),
            _ => None,
        })
    }

    /// Takes in that `name` is given a value, that is known or not.
    fn gives(&mut self, name: &str, value: Option<&str>) {
        if tampers(name, value) {
            self.finds(Kind::Grave, format!("{name}={}", value.unwrap_or_default()));
        }
        let counts = |value: &str| value.chars().all(|letter| letter.is_ascii_digit());
        if self.again
            && self.used.contains(name)
            && self.values.get(name).map(String::as_str) != value
            && !value.is_some_and(counts)
        {
            // What was read with the value before runs with this one.
            self.finds(Kind::Grave, format!("{name}={}", value.unwrap_or_default()));
        }
        match value.filter(|value| !value.contains(OPAQUE)) {
            Some(value) => self.values.insert(name.into(), value.into()),
            None => self.values.remove(name),
        };
    }

    /// The path of `file`, from where the line went.
    fn placed(&self, file: &str) -> String {
        let path = path_of(file);
        let rooted = path.starts_with(['/', '~', '$', OPAQUE])
            || path.chars().nth(1) == Some(':')
            || is_nowhere(&path);
        match &self.at {
            Some(at) if !rooted => format!("{}/{path}", at.trim_end_matches('/')),
            _ => path,
        }
    }

    /// Takes in that the line goes to `folder`.
    fn goes(&mut self, folder: &str) {
        self.at = Some(self.placed(folder));
    }

    /// Takes in that something is written into `file`.
    fn writes(&mut self, file: &str) {
        let path = self.placed(file);
        if is_nowhere(&path) || is_passing(&path) {
            return;
        }
        if path.rsplit('/').next().is_some_and(|name| name.contains(OPAQUE)) {
            self.finds(Kind::Grave, format!("write {}", path.replace(OPAQUE, "$")));
            return;
        }
        // What starts with the computer, or says how it does.
        if path.starts_with("hk") && ["/run", "/runonce", "/winlogon", "/policies", "/services", "/shell/"].iter().any(|at| path.contains(at)) {
            self.finds(Kind::Grave, path);
            return;
        }
        let rooted = path.starts_with(['/', '~', '$', OPAQUE]) || path.contains(':') || path.contains("..");
        let made = path.split('/').any(|part| MADE_AGAIN.contains(&part));
        // A project may have a `bin` of its own, and what it makes is programs.
        let own = !rooted && path.strip_prefix("bin/").or((path == "bin").then_some("")).is_some_and(is_ordinary);
        if is_ordinary(&path) || own || made && !path.split('/').any(is_kept) {
            self.finds(Kind::Changes, "");
        } else {
            self.finds(Kind::Grave, path);
        }
    }

    /// Takes in that `path` is deleted, `whole` with all that is in it.
    fn deletes(&mut self, path: &str, whole: bool) {
        let named = self.placed(path);
        if is_passing(&named) && !named.contains(OPAQUE) {
            return;
        }
        if named.contains(OPAQUE) || is_wide(&named) {
            self.finds(Kind::Grave, format!("delete {}", named.replace(OPAQUE, "$")));
        } else if whole || named.contains(['*', '?', '{']) {
            self.finds(Kind::DeletesFolder, named);
        } else {
            self.finds(Kind::Deletes, named);
        }
    }
}

/// `path` with one kind of bar, and nothing at its end.
fn path_of(path: &str) -> String {
    let path = path.trim().replace('\\', "/").to_lowercase();
    let path = path.strip_prefix("//?/").unwrap_or(&path);
    let path = path.trim_start_matches("./");
    let whole = path.trim_end_matches('/');
    if whole.is_empty() { path.into() } else { whole.into() }
}

fn is_nowhere(path: &str) -> bool {
    matches!(
        path,
        "/dev/null" | "/dev/stdout" | "/dev/stderr" | "/dev/tty" | "nul" | "$null" | "-"
    ) || path.starts_with("/dev/fd/")
}

/// Whether `path` is where what doesn't last is kept.
fn is_passing(path: &str) -> bool {
    !path.contains("..")
        && (["/tmp/", "/var/tmp/", "/private/tmp/", "/dev/shm/"].iter().any(|at| path.starts_with(at))
            || path.contains("/appdata/local/temp/") && !path.contains(OPAQUE))
}

/// Whether deleting `path` takes far more than one thing of a project's.
fn is_wide(path: &str) -> bool {
    let mut parts: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    if path.starts_with("/mnt/") && parts.len() > 1 {
        // A disk of Windows, seen from Linux.
        parts.remove(0);
    }
    let rooted = path.starts_with('/') || parts.first().is_some_and(|part| part.ends_with(':'));
    let Some(last) = parts.last() else { return true };
    if matches!(*last, "*" | "*.*" | "." | ".." | "~" | "{}")
        || last.ends_with(':')
        || parts.contains(&"..")
        || matches!(*last, ".git" | ".ssh" | ".claude" | ".config" | ".gnupg" | ".aws")
    {
        return true;
    }
    let home = match parts.as_slice() {
        ["~", rest @ ..] => Some(rest.len()),
        ["home" | "users", _, rest @ ..] if rooted => Some(rest.len()),
        [_, "home" | "users", _, rest @ ..] if rooted => Some(rest.len()),
        _ => None,
    };
    match home {
        // Their documents, or all their projects.
        Some(under) => under < 2,
        None => rooted && (parts.len() < 3 || !is_ordinary(path)),
    }
}

/// Whether giving `name` that value changes what programs do that only look.
fn tampers(name: &str, value: Option<&str>) -> bool {
    // PowerShell's own names are no one else's.
    let name = name.strip_prefix("env:").map_or(name.to_string(), str::to_uppercase);
    let name = &*name;
    if matches!(value, Some("" | "cat" | "true" | "0" | "1")) {
        return false;
    }
    [
        "PATH", "PATHEXT", "IFS", "ENV", "HOME", "SHELL", "COMSPEC", "EDITOR", "VISUAL", "BROWSER",
        "NODE_OPTIONS", "NODE_PATH", "RUBYOPT", "RUBYLIB", "LESSOPEN", "LESSCLOSE", "ZDOTDIR",
        "PSMODULEPATH", "PROMPT_COMMAND", "JAVA_TOOL_OPTIONS", "RIPGREP_CONFIG_PATH", "PS4",
        "USERPROFILE", "CDPATH", "KUBECONFIG", "DOCKER_HOST",
    ]
    .contains(&name)
        || ["LD_", "DYLD_", "GIT_", "PYTHON", "PERL", "BASH_", "SSH_", "GREP_"].iter().any(|begins| name.starts_with(begins))
            && !matches!(name, "PYTHONIOENCODING" | "PYTHONUTF8" | "PYTHONUNBUFFERED" | "GIT_TERMINAL_PROMPT")
            && !name.starts_with("GIT_AUTHOR_")
            && !name.starts_with("GIT_COMMITTER_")
        || ["PAGER", "_PROXY", "_proxy", "_ASKPASS", "_WRAPPER"].iter().any(|ends| name.ends_with(ends))
}

#[cfg(test)]
mod tests;
