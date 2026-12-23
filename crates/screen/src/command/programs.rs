//! The programs known, and what each does with what it is given.

use super::{COMPUTER, Judge, Kind, OPAQUE, Odd, Read, Word, path_of, scripts};
use crate::risk;

/// Those that only look, whatever follows them.
const LOOKS: &[&str] = &[
    // Files, and what is in them.
    "ls", "dir", "gci", "cat", "type", "gc", "head", "tail", "grep", "egrep", "fgrep", "zgrep",
    "zcat", "select-string", "sls", "findstr", "ag", "ack", "wc", "cut", "tr", "nl", "tac",
    "rev", "comm", "join", "paste", "column", "fold", "fmt", "expand", "unexpand", "od", "hexdump",
    "strings", "diff", "cmp", "fc", "md5sum", "sha1sum", "sha256sum", "sha512sum", "shasum",
    "b3sum", "cksum", "readlink", "realpath", "eza", "exa", "lsd", "less", "more",
    "stat", "file", "du", "df", "basename", "dirname", "jq", "tokei", "cloc", "scc", "mdls",
    "mdfind", "locate", "top", "htop", "btop",
    // What is said, and where one is.
    "echo", "printf", "pwd", "gl", "dirs", "true", "false", "test",
    "[", ":", "sleep", "seq", "expr", "bc", "cal", "exit", "return", "break", "continue", "shift",
    "wait", "set", "shopt", "setlocal", "endlocal", "hash", "mktemp",
    "cls", "clear", "chcp", "tty", "cygpath", "wslpath", "iconv", "getconf", "ldd", "nm",
    "objdump", "readelf", "dumpbin", "otool", "ffprobe", "identify", "pdftotext", "pdfinfo",
    // The computer, and what runs on it.
    "whoami", "id", "groups", "uname", "ver", "sw_vers", "uptime", "free", "nproc", "arch",
    "lscpu", "lsblk", "lsusb", "lspci", "lsof", "vmstat", "iostat", "ss", "netstat", "ps",
    "pgrep", "tasklist", "systeminfo", "driverquery", "getmac", "gps", "locale", "which",
    "where", "whereis", "tldr", "printenv", "vol", "nslookup", "dig", "host", "whois",
    "ping", "traceroute", "tracert", "pathping", "system_profiler", "gcm", "gi", "gp", "gm",
    "gsv", "gv", "gdr", "gal",
    // How PowerShell shows what was found.
    "select", "sort-object", "where-object", "?", "foreach-object", "measure", "group", "ft",
    "fl", "fw", "out-string", "out-null", "out-host", "out-default", "oss", "tee-object:none",
    "write-output", "write-host", "write-verbose", "write-warning", "write-error",
    "write-information", "write-progress", "write-debug", "write", "start-sleep", 
    "set-strictmode", "set-psdebug", "import-csv", "ipcsv",
    "import-clixml", "import-powershelldatafile", "new-timespan", "remove-variable",
    "remove-typedata", "wait-process", "clear-host", "enter-pshostprocess:none",
];
/// How the names of PowerShell's commands begin that only look.
const VERBS: [&str; 15] = [
    "get-", "select-", "where-", "sort-", "measure-", "group-", "format-", "convertto-",
    "convertfrom-", "test-", "resolve-", "split-", "join-", "compare-", "find-",
];
/// What stands before another command, and has it run.
const CARRIES: [&str; 13] = [
    "command", "builtin", "time", "nohup", "caffeinate", "winpty", "stdbuf", "nice", "ionice",
    "setsid", "rtk", "unbuffer", "chronic",
];
/// What makes a project, or checks it.
const BUILDS: &[&str] = &[
    "make", "gmake", "cmake", "ninja", "meson", "just", "task", "tsc", "eslint", "prettier",
    "biome", "vite", "webpack", "rollup", "esbuild", "jest", "vitest", "mocha", "playwright",
    "cypress", "pytest", "tox", "nox", "ruff", "black", "mypy", "pyright", "flake8", "pylint",
    "isort", "rustc", "rustfmt", "clippy-driver", "gcc", "g++", "clang", "clang++", "clang-format",
    "cl", "msbuild", "gradle", "gradlew", "mvn", "mvnw", "ant", "sbt", "javac", "swiftc",
    "xcodebuild", "swift", "stylelint", "astro", "next", "nuxt", "svelte-check", "turbo", "nx",
    "phpunit", "rspec", "rubocop", "rake", "zig", "gofmt", "golangci-lint", "shellcheck",
    "hyperfine", "wasm-pack", "trunk",
];
/// What only a yes to each lets run.
const GRAVE: &[&str] = &[
    "sudo", "doas", "su", "runas", "pkexec", "shutdown", "reboot", "poweroff", "halt", "format",
    "mkfs", "fdisk", "diskpart", "diskutil", "dd", "bcdedit", "passwd", "chpasswd", "useradd",
    "userdel", "usermod", "visudo", "icacls", "takeown", "cipher", "vssadmin", "iptables", "ufw",
    "eval", "exec", "iex", "invoke-expression", "invoke-command", "icm", "at", "launchctl",
    "restart-computer", "stop-computer", "format-volume", "initialize-disk", "new-partition",
    "resize-partition", "clear-recyclebin", "set-executionpolicy", "netsh",
    "terraform", "tofu", "pulumi", "security", "gpg", "crontab", "history", "source", "trap",
    "alias", "chroot", "mount", "umount", "nc", "ncat", "netcat", "telnet", "osascript", "mshta",
    "rundll32", "regsvr32", "wmic", "schtasks", "sc", "reg", "net", "setx",
];

/// What `git` does that changes nothing of the project's.
const GIT: [&str; 36] = [
    "status", "log", "diff", "show", "rev-parse", "ls-files", "blame", "annotate", "grep",
    "describe", "shortlog", "cat-file", "ls-tree", "rev-list", "name-rev", "merge-base",
    "for-each-ref", "ls-remote", "count-objects", "var", "check-ignore", "check-attr",
    "whatchanged", "range-diff", "cherry", "diff-tree", "diff-index", "diff-files", "show-ref",
    "show-branch", "verify-commit", "version", "help", "fetch", "merge-tree", "fsck",
];

/// Those that open a file to be written in by the user.
const EDITORS: &[&str] = &[
    "code", "code-insiders", "codium", "cursor", "windsurf", "zed", "subl", "notepad", "notepad++",
    "gedit", "kate", "xed", "idea", "pycharm", "webstorm", "rustrover",
];

/// The name of a program, without where it is when that is a place of the
/// system's: `None` when it is one of someone's own.
fn named(program: &str) -> Option<String> {
    let path = program.replace('\\', "/").to_lowercase();
    let path = path.trim_start_matches("microsoft.powershell.management/")
        .trim_start_matches("microsoft.powershell.utility/");
    let name = match path.rsplit_once('/') {
        None => path,
        Some((at, name)) => {
            let known = [
                "/bin", "/usr/bin", "/usr/local/bin", "/opt/homebrew/bin", "/sbin", "/usr/sbin",
                "/mingw64/bin", "c:/windows/system32", "c:/windows", "c:/program files/git/usr/bin",
                "c:/program files/git/bin", "c:/program files/git/cmd", "/mnt/c/windows/system32",
                "/c/windows/system32", "c:/windows/system32/windowspowershell/v1.0",
            ];
            if !known.contains(&at) {
                return None;
            }
            name
        }
    };
    let name = name.strip_suffix(".exe").or_else(|| name.strip_suffix(".cmd")).unwrap_or(name);
    Some(name.to_string())
}

/// Whether `word`, the name of something a project does, is for others to
/// see.
fn goes_out(word: &str) -> bool {
    risk::words(word).iter().any(|word| {
        ["deploy", "publish", "release", "prod", "production", "push", "upload", "ship"].contains(&word.as_str())
    })
}

/// What is given to a program, told apart.
struct Given {
    all: Vec<String>,
    /// The same, in lower case.
    low: Vec<String>,
}

impl Given {
    fn has(&self, options: &[&str]) -> bool {
        self.all.iter().any(|word| {
            options.iter().any(|option| {
                word == option
                    || option.starts_with("--") && word.strip_prefix(option).is_some_and(|rest| rest.starts_with('='))
            })
        })
    }

    /// Whether one of the short options, alone or among others, is `letter`.
    fn short(&self, letter: char) -> bool {
        self.all.iter().any(|word| {
            word.starts_with('-') && !word.starts_with("--") && word[1..].contains(letter)
        })
    }

    /// Those that are no options.
    fn plain(&self) -> impl Iterator<Item = &str> {
        self.all.iter().map(String::as_str).filter(|word| !word.starts_with('-'))
    }

    fn first(&self) -> &str {
        self.plain().next().unwrap_or_default()
    }

    /// The options of PowerShell that begin so.
    fn named(&self, begins: &str) -> bool {
        self.low.iter().any(|word| word.starts_with(begins))
    }

    /// The value of an option of PowerShell's, of which the first letters are
    /// enough, `least` of them.
    fn param(&self, name: &str, least: usize) -> Option<String> {
        let at = self.low.iter().position(|word| {
            word.strip_prefix('-').is_some_and(|word| {
                let word = word.split(':').next().unwrap_or_default();
                word.len() >= least && name.starts_with(word)
            })
        })?;
        match self.all[at].split_once(':') {
            Some((_, value)) if !value.is_empty() => Some(value.into()),
            _ => Some(self.all.get(at + 1).cloned().unwrap_or_default()),
        }
    }

    /// What follows one of `options`.
    fn after(&self, options: &[&str]) -> Option<&str> {
        let at = self.low.iter().position(|word| options.contains(&&**word))?;
        self.all.get(at + 1).map(String::as_str)
    }
}

/// The options of `words`, each with its value when it has one, and what is no
/// option. The short ones may be joined, and those of `apart` take what is
/// left of their word, or the next one, as those of `long` do.
fn told_apart<'a>(
    words: &'a [String],
    apart: &str,
    long: &[&str],
) -> (Vec<(&'a str, &'a str)>, Vec<&'a str>) {
    let (mut options, mut plain) = (Vec::new(), Vec::new());
    let mut words = words.iter().map(String::as_str);
    while let Some(word) = words.next() {
        if word.starts_with("--") {
            options.push(match word.split_once('=') {
                Some(told) => told,
                None if long.contains(&word) => (word, words.next().unwrap_or_default()),
                None => (word, ""),
            });
        } else if let Some(letters) = word.strip_prefix('-').filter(|letters| !letters.is_empty()) {
            for (at, letter) in letters.char_indices() {
                let after = at + letter.len_utf8();
                let name = &letters[at..after];
                if apart.contains(letter) {
                    let value = &letters[after..];
                    let value = if value.is_empty() { words.next().unwrap_or_default() } else { value };
                    options.push((name, value));
                    break;
                }
                options.push((name, ""));
            }
        } else {
            plain.push(word);
        }
    }
    (options, plain)
}

impl Judge {
    /// Takes in a program and what it is given.
    pub(super) fn program(&mut self, words: &[Word]) -> Read<()> {
        let Some((first, rest)) = words.split_first() else { return Ok(()) };
        let known = first.text.rsplit(['/', '\\']).next().unwrap_or_default();
        if known.is_empty() || known.contains(OPAQUE) {
            let words: Vec<&str> = words.iter().map(|word| &*word.text).collect();
            self.finds(Kind::Grave, words.join(" ").replace(OPAQUE, "$"));
            return Ok(());
        }
        if self.made.contains(&first.text) || self.made.contains(&first.text.to_lowercase()) {
            return Ok(());
        }
        let all: Vec<String> = rest.iter().map(|word| word.text.clone()).collect();
        let given = Given { low: all.iter().map(|word| word.to_lowercase()).collect(), all };
        let Some(name) = named(&first.text) else {
            let path = path_of(&first.text);
            // What the project made, or its own tools.
            let made = path.split('/').any(|part| super::MADE_AGAIN.contains(&part));
            if made && !path.contains("..") {
                self.finds(Kind::Builds, "");
            } else {
                let path = self.placed(&first.text);
                self.finds(Kind::Runs, path);
            }
            return Ok(());
        };
        let whole = || format!("{name} {}", given.all.join(" ")).replace(OPAQUE, "$").trim().to_string();
        let name = &*name;
        if GRAVE.contains(&name) || name.starts_with("mkfs") {
            return self.grave(name, &given, &whole());
        }
        // How it is used, or which one it is.
        if let [only] = given.all.as_slice()
            && matches!(&**only, "--version" | "-V" | "--help" | "/?")
        {
            return Ok(());
        }
        match name {
            _ if CARRIES.contains(&name) => {
                // `rtk proxy ls`, `nice -n 5 ls`, `stdbuf -oL ls`, `command -v ls`
                if name == "command" && given.has(&["-v", "-V"]) {
                    return Ok(());
                }
                let mut rest = rest;
                while let [word, after @ ..] = rest
                    && (word.text.starts_with('-') || word.text == "proxy" || word.text.parse::<i32>().is_ok())
                {
                    rest = after;
                }
                self.program(rest)
            }
            "timeout" => {
                let mut rest = rest;
                while let [word, after @ ..] = rest {
                    rest = after;
                    if word.text.starts_with(|letter: char| letter.is_ascii_digit()) {
                        break;
                    }
                }
                self.program(rest)
            }
            "env" => {
                let after = rest
                    .iter()
                    .position(|word| !word.text.starts_with('-') && !word.text.contains('='))
                    .unwrap_or(rest.len());
                if rest[..after].iter().any(|word| {
                    word.text.split_once('=').is_some_and(|(name, value)| super::tampers(name, Some(value)))
                        || word.text.starts_with("-S")
                }) {
                    return Err(Odd);
                }
                self.program(&rest[after..])
            }
            "export" | "declare" | "typeset" | "readonly" | "local" | "let" => {
                for word in rest {
                    if let Some((name, value)) = word.text.split_once('=') {
                        self.gives(name, Some(value));
                    }
                }
                Ok(())
            }
            "read" | "unset" => {
                for name in given.plain() {
                    self.gives(name, None);
                }
                Ok(())
            }
            "printf" if given.has(&["-v"]) => {
                self.gives(given.after(&["-v"]).unwrap_or_default(), None);
                Ok(())
            }
            "cd" | "chdir" | "pushd" | "set-location" | "sl" | "push-location" => {
                let to = given.after(&["-path", "-literalpath"]).unwrap_or(given.first());
                match to {
                    "" if given.has(&["-"]) => self.goes(&OPAQUE.to_string()),
                    "" => self.goes("~"),
                    to => self.goes(to),
                }
                Ok(())
            }
            "popd" | "pop-location" => {
                self.goes(&OPAQUE.to_string());
                Ok(())
            }
            "uniq" => {
                let files = given.plain().filter(|word| word.parse::<u32>().is_err());
                if let Some(file) = files.skip(1).last() {
                    self.writes(file);
                }
                Ok(())
            }
            "man" | "bat" | "batcat" => {
                if given.has(&["-P", "--pager", "-H", "--html"]) { Err(Odd) } else { Ok(()) }
            }
            "xargs" => {
                let mut rest = rest;
                while let [word, after @ ..] = rest
                    && word.text.starts_with('-')
                {
                    // Those whose value is apart.
                    let apart = matches!(&*word.text, "-I" | "-n" | "-P" | "-L" | "-d" | "-a" | "-s" | "-E");
                    rest = if apart { after.get(1..).unwrap_or_default() } else { after };
                }
                let mut words = rest.to_vec();
                words.push(Word::of(OPAQUE));
                if rest.is_empty() { Ok(()) } else { self.program(&words) }
            }
            "sh" | "bash" | "zsh" | "dash" | "ash" => {
                let code = given.all.iter().position(|word| {
                    word.starts_with('-') && !word.starts_with("--") && word.ends_with('c')
                });
                match code {
                    Some(at) => {
                        let Some(code) = given.all.get(at + 1) else { return Err(Odd) };
                        self.posix_in(code)
                    }
                    None if given.first().is_empty() || given.first() == "-" => match self.given.take() {
                        Some(code) => self.posix_in(&code),
                        None => Err(Odd),
                    },
                    None => {
                        let file = self.placed(given.first());
                        match self.wrote.get(&file).cloned() {
                            Some(code) => self.posix_in(&code)?,
                            None => self.finds(Kind::Runs, file),
                        }
                        Ok(())
                    }
                }
            }
            // What a project's runner has run, or measures, is judged as if it
            // stood alone.
            "cmake" if given.has(&["-E"]) => {
                let at = given.all.iter().position(|word| word == "-E").map_or(0, |at| at + 1);
                match rest.get(at).map(|word| &*word.text) {
                    Some("remove" | "remove_directory" | "rm") => {
                        self.removes("rd", &given_of(&rest[at + 1..]));
                        Ok(())
                    }
                    _ => self.carried(rest.get(at..).unwrap_or_default()),
                }
            }
            "hyperfine" => {
                let commands = given.plain().filter(|word| word.parse::<f64>().is_err());
                for command in commands.map(str::to_string).collect::<Vec<_>>() {
                    self.posix_in(&command)?;
                }
                self.finds(Kind::Builds, "");
                Ok(())
            }
            _ if EDITORS.contains(&name) => {
                let shows = [
                    "-n", "-r", "-g", "-d", "-w", "-a", "-R", "--new-window", "--reuse-window",
                    "--goto", "--diff", "--wait", "--add", "--list-extensions", "--status",
                ];
                let known = given.all.iter().all(|word| {
                    !word.contains(OPAQUE)
                        && (!word.starts_with('-') || shows.contains(&&**word))
                        && !matches!(&**word, "tunnel" | "serve-web" | "agent")
                });
                if given.has(&["--install-extension", "--uninstall-extension"]) {
                    self.finds(Kind::Installs, "");
                } else if !known {
                    self.finds(Kind::Runs, whole());
                }
                Ok(())
            }
            "powershell" | "pwsh" => {
                let code = given.low.iter().position(|word| {
                    word.len() > 1 && "-command".starts_with(&**word) || word == "-c"
                });
                match code {
                    Some(at) => {
                        let code = given.all[at + 1..].join(" ");
                        if code.contains(OPAQUE) { Err(Odd) } else { self.powershell(&code) }
                    }
                    None if given.named("-e") && !given.named("-ex") => Err(Odd),
                    None => match given.after(&["-file", "-f"]) {
                        Some(file) => {
                            self.finds(Kind::Runs, path_of(file));
                            Ok(())
                        }
                        None => Err(Odd),
                    },
                }
            }
            "cmd" => {
                let at = given.low.iter().position(|word| matches!(&**word, "/c" | "//c" | "/k"));
                let Some(at) = at else { return Err(Odd) };
                match &rest[at + 1..] {
                    [one] => self.posix_in(&one.text),
                    words => self.program(words),
                }
            }
            "wsl" => {
                if ["-l", "--list", "--status", "--version", "-v", "--help"].iter().any(|word| given.first().is_empty() && given.has(&[word])) {
                    return Ok(());
                }
                let mut rest = rest;
                while let [word, after @ ..] = rest
                    && word.text.starts_with('-')
                {
                    rest = match &*word.text {
                        "-d" | "--distribution" | "-u" | "--user" | "--cd" => after.get(1..).unwrap_or_default(),
                        "-e" | "--exec" | "--" | "--shell-type" => after,
                        _ => {
                            self.finds(Kind::Grave, whole());
                            return Ok(());
                        }
                    };
                }
                if rest.is_empty() { Err(Odd) } else { self.program(rest) }
            }
            "ssh" => {
                let mut rest = rest;
                while let [word, after @ ..] = rest
                    && word.text.starts_with('-')
                {
                    let apart = matches!(&*word.text, "-p" | "-i" | "-o" | "-l" | "-F" | "-J" | "-L" | "-R" | "-D" | "-b" | "-c" | "-E" | "-m");
                    let value = after.first().map(|word| word.text.to_lowercase()).unwrap_or_default();
                    if word.text.to_lowercase().contains("command") || apart && value.contains("command")
                        || matches!(&*word.text, "-L" | "-R" | "-D")
                    {
                        return Err(Odd);
                    }
                    rest = if apart { after.get(1..).unwrap_or_default() } else { after };
                }
                match rest {
                    [_, code @ ..] if !code.is_empty() => {
                        let code: Vec<&str> = code.iter().map(|word| &*word.text).collect();
                        self.posix_in(&code.join(" "))
                    }
                    _ => Err(Odd),
                }
            }
            "git" => self.git(&given, &whole()),
            "gh" | "glab" => self.gh(&given, &whole()),
            "docker" | "podman" => self.docker(rest, &given, &whole()),
            "curl" | "wget" | "iwr" | "irm" | "invoke-webrequest" | "invoke-restmethod" | "http"
            | "https" => {
                self.web(name, &given);
                Ok(())
            }
            "node" | "nodejs" | "deno" | "bun" | "python" | "python3" | "py" | "ruby" | "perl" | "php"
            | "lua" | "deno-run" => self.interpreter(name, &given),
            "sed" | "gsed" => {
                let (mut told, mut files) = (Vec::new(), Vec::new());
                let mut inside = false;
                let mut words = given.all.iter();
                while let Some(word) = words.next() {
                    if let Some(option) = word.strip_prefix("--") {
                        match option.split_once('=').unwrap_or((option, "")) {
                            ("expression", "") => told.extend(words.next().map(String::as_str)),
                            ("expression", script) => told.push(script),
                            ("in-place", _) => inside = true,
                            ("quiet" | "silent" | "regexp-extended" | "null-data" | "separate"
                                | "unbuffered" | "posix" | "debug" | "sandbox", "") => {}
                            _ => return Err(Odd),
                        }
                    } else if let Some(option) = word.strip_prefix('-').filter(|word| !word.is_empty()) {
                        for (at, letter) in option.char_indices() {
                            match letter {
                                'n' | 'E' | 'r' | 's' | 'u' | 'z' => {}
                                'e' if at + 1 == option.len() => told.extend(words.next().map(String::as_str)),
                                'e' => {
                                    told.push(&option[at + 1..]);
                                    break;
                                }
                                // What follows is how the former is called.
                                'i' => {
                                    inside = true;
                                    break;
                                }
                                _ => return Err(Odd),
                            }
                        }
                    } else {
                        files.push(word.as_str());
                    }
                }
                if told.is_empty() && !files.is_empty() {
                    told.push(files.remove(0));
                }
                if !told.iter().all(|script| scripts::sed_reads(script)) {
                    // It may write anywhere, or run something.
                    self.finds(Kind::Grave, whole());
                }
                if inside {
                    self.changes(files.into_iter());
                }
                Ok(())
            }
            "awk" | "gawk" | "mawk" | "nawk" => {
                if given.has(&["-f", "--file", "-i", "-l", "-E", "--exec", "--include", "--load", "-e", "--source"]) {
                    return Err(Odd);
                }
                let mut words = given.all.iter();
                let mut script = "";
                while let Some(word) = words.next() {
                    if matches!(&**word, "-F" | "-v") {
                        words.next();
                    } else if !word.starts_with('-') {
                        script = word;
                        break;
                    }
                }
                if !scripts::awk_reads(script) {
                    self.finds(Kind::Grave, whole());
                }
                Ok(())
            }
            "find" => self.find(rest, &given),
            "fd" | "fdfind" => {
                if given.has(&["--exec", "--exec-batch"]) || given.short('x') || given.short('X') { Err(Odd) } else { Ok(()) }
            }
            "rg" => if given.has(&["--pre", "--hostname-bin"]) { Err(Odd) } else { Ok(()) },
            "sort" => {
                if given.has(&["--compress-program"]) {
                    return Err(Odd);
                }
                if let Some(file) = given.after(&["-o", "--output"]) {
                    self.writes(file);
                } else if given.has(&["--output"]) || given.short('o') {
                    return Err(Odd);
                }
                Ok(())
            }
            "tree" => {
                if given.has(&["-o"]) { self.finds(Kind::Changes, ""); }
                Ok(())
            }
            "date" | "get-date" => {
                if given.has(&["-s", "--set"]) || given.plain().any(|word| !word.starts_with('+') && word.chars().all(|letter| letter.is_ascii_digit() || letter == '.') && word.len() > 7) {
                    self.finds(Kind::Grave, whole());
                }
                Ok(())
            }
            "hostname" | "ifconfig" => if given.plain().count() < 2 && name != "hostname" || given.all.is_empty() { Ok(()) } else { Err(Odd) },
            "xxd" => {
                if given.has(&["-r"]) || given.plain().count() > 1 { self.finds(Kind::Changes, ""); }
                Ok(())
            }
            // What is asked of the web, with something of the computer's in it.
            "ping" | "nslookup" | "dig" | "host" | "whois" | "traceroute" | "tracert" | "pathping" => {
                if given.all.iter().any(|word| word.contains(OPAQUE)) {
                    self.finds(Kind::Sends, "");
                }
                Ok(())
            }
            "less" | "iconv" => {
                let apart = if name == "less" { "oO" } else { "oft" };
                let (options, _) = told_apart(&given.all, apart, &["--output", "--log-file", "--LOG-FILE"]);
                let files: Vec<String> = options
                    .into_iter()
                    .filter(|(option, _)| matches!(*option, "o" | "O" | "--output" | "--log-file" | "--LOG-FILE"))
                    .map(|(_, file)| file.to_string())
                    .collect();
                files.iter().for_each(|file| self.writes(file));
                Ok(())
            }
            "pdftotext" => {
                let (_, plain) = told_apart(&given.all, "flrxyWH", &[]);
                if let Some(file) = plain.get(1) {
                    self.writes(file);
                }
                Ok(())
            }
            "tar" | "unzip" | "7z" | "gzip" | "gunzip" | "zip" | "bzip2" | "xz" | "zstd" => {
                let looks = match name {
                    "tar" => given.all.first().is_some_and(|word| word.trim_start_matches('-').contains('t') && !word.starts_with("--")) || given.has(&["--list"]),
                    "unzip" => given.short('l') || given.short('p') || given.short('t') || given.short('Z') || given.short('v'),
                    "7z" => matches!(given.first(), "l" | "t"),
                    _ => given.short('l') || given.short('t') || given.short('c'),
                };
                if !looks {
                    // Where what is in it goes.
                    let to = match name {
                        "tar" => given.after(&["-c", "--directory"]).filter(|_| {
                            // What is put in comes from there instead.
                            given.has(&["-C", "--directory"])
                                && given.all.first().is_some_and(|word| word.contains('x'))
                        }),
                        "unzip" => given.after(&["-d"]),
                        "7z" => given.all.iter().find_map(|word| word.strip_prefix("-o")),
                        _ => None,
                    };
                    match to {
                        Some(to) => self.writes(&format!("{to}/a")),
                        None => self.finds(Kind::Changes, ""),
                    }
                }
                Ok(())
            }
            "ip" => if given.plain().any(|word| matches!(word, "add" | "del" | "set" | "flush" | "change" | "replace" | "exec" | "delete")) { Err(Odd) } else { Ok(()) },
            "ipconfig" => if given.all.is_empty() || given.low.iter().all(|word| matches!(&**word, "/all" | "/displaydns")) { Ok(()) } else { Err(Odd) },
            "nvidia-smi" => {
                let looks = given.all.iter().all(|word| !word.starts_with('-') || word.starts_with("--query") || word.starts_with("--format") || matches!(&**word, "-q" | "-L" | "-l" | "-i" | "-d" | "--id" | "--loop"));
                if looks { Ok(()) } else { Err(Odd) }
            }
            "powercfg" => {
                let first = given.low.first().map(|word| word.trim_start_matches(['/', '-'])).unwrap_or_default();
                if matches!(first, "query" | "q" | "list" | "l" | "availablesleepstates" | "a" | "requests" | "getactivescheme" | "devicequery" | "waketimers" | "lastwake") { Ok(()) } else { Err(Odd) }
            }
            "systemctl" | "journalctl" | "wevtutil" | "defaults" | "plutil" | "launchctl-list" => {
                let looks = match name {
                    "systemctl" => given.first().is_empty() || matches!(given.first(), "status" | "show" | "cat" | "is-active" | "is-enabled" | "is-failed" | "get-default") || given.first().starts_with("list-"),
                    "journalctl" => !given.all.iter().any(|word| ["--vacuum", "--rotate", "--flush", "--sync"].iter().any(|option| word.starts_with(option))),
                    "wevtutil" => matches!(given.first(), "qe" | "el" | "gl" | "gli" | "query-events"),
                    "defaults" => matches!(given.first(), "read" | "read-type" | "domains" | "find"),
                    _ => given.has(&["-p", "-lint"]),
                };
                if looks { Ok(()) } else { Err(Odd) }
            }
            "npm" | "pnpm" | "yarn" | "bun-pm" | "npx" | "pnpx" | "bunx" | "corepack" | "cargo" | "rustup" | "pip"
            | "pip3" | "uv" | "uvx" | "pipx" | "poetry" | "conda" | "brew" | "winget" | "choco" | "scoop" | "apt" | "apt-get"
            | "apt-cache" | "dpkg" | "dnf" | "yum" | "pacman" | "snap" | "flatpak" | "gem" | "bundle" | "composer" | "go"
            | "dotnet" | "mise" | "asdf" | "nvm" | "volta" | "fnm" | "nuget" | "msiexec" | "install-module"
            | "install-package" => self.package(name, &given, &whole()),
            "kubectl" | "aws" | "gcloud" | "az" | "helm" | "fly" | "flyctl" | "vercel" | "netlify" | "heroku" | "railway" | "wrangler" | "firebase" | "supabase" => {
                let looks = |word: &str| {
                    ["get", "list", "describe"].iter().any(|verb| {
                        word.strip_prefix(verb).is_some_and(|rest| rest.is_empty() || rest.starts_with('-'))
                    }) || matches!(word, "ls" | "logs" | "log" | "status" | "top" | "explain" | "whoami" | "inspect" | "tail" | "show" | "history" | "version" | "search" | "template" | "lint" | "diff" | "releases")
                };
                let acts = |word: &str| {
                    matches!(word.split('-').next().unwrap_or_default(), "delete" | "rm" | "create" | "apply" | "put" | "update" | "set" | "deploy" | "run" | "start" | "stop" | "exec" | "add" | "remove" | "secret" | "token" | "scale" | "cp" | "mv" | "sync" | "uninstall" | "install" | "upgrade" | "rollback" | "restart" | "destroy" | "promote" | "edit" | "patch" | "attach" | "terminate" | "reboot" | "modify" | "invoke" | "send" | "publish")
                };
                // What it does is its first word, or comes after what it is
                // about: what follows is only the name of something.
                let mut words = given.plain();
                let looks = match name {
                    "kubectl" | "helm" => words.next().is_some_and(looks),
                    "aws" => words.nth(1).is_some_and(looks),
                    _ => words.take(4).find(|word| looks(word) || acts(word)).is_some_and(looks),
                };
                // Those cost, or are for others to see.
                if !looks { self.finds(Kind::Grave, whole()); }
                Ok(())
            }
            // It is shown where it is.
            "open" if given.has(&["-R"]) && given.all.len() == 2 => Ok(()),
            "start" | "open" | "xdg-open" | "start-process" | "saps" | "explorer" | "ii" | "invoke-item" => {
                let shows = |one: &str| {
                    // A page, a document or a folder. A bare word may be a
                    // program.
                    let file = !one.contains(':') || one.chars().nth(1) == Some(':');
                    let named = !name.starts_with('s') || one.trim_start_matches(['.', '/']).contains('.');
                    risk::is_address(one) && !one.starts_with("mailto:")
                        || file && named && !risk::is_program_file(one) && !one.contains(OPAQUE)
                };
                if !matches!(given.all.as_slice(), [one] if shows(one)) {
                    let what = given.after(&["-filepath"]).unwrap_or(given.first());
                    self.finds(Kind::Runs, path_of(what));
                }
                Ok(())
            }
            // It only lists.
            "robocopy" if given.low.iter().any(|word| word == "/l") => Ok(()),
            "mkdir" | "md" | "touch" | "cp" | "copy" | "copy-item" | "cpi" | "mv" | "move" | "move-item" | "mi" | "ln"
            | "mklink" | "tee" | "tee-object" | "install" | "chmod" | "chown" | "chgrp" | "truncate" | "patch" | "split"
            | "csplit" | "robocopy" | "xcopy" | "ren" | "rename" | "rename-item" | "rni" | "new-item" | "ni" | "set-content"
            | "add-content" | "ac" | "out-file" | "export-csv" | "epcsv" | "export-clixml" | "set-item" | "si"
            | "set-itemproperty" | "sp" | "new-itemproperty" | "clear-content" | "clc" | "attrib" | "dos2unix" | "unix2dos"
            | "compress-archive" | "expand-archive" | "convert" | "magick" | "ffmpeg" | "cwebp" | "sips" | "iconutil"
            | "set-date" | "rsync" | "scp" => {
                if matches!(name, "rsync" | "scp") && given.plain().any(|word| {
                    word.split_once(':').is_some_and(|(host, _)| host.len() > 1 && !host.contains('/'))
                }) {
                    let host = given.plain().filter_map(|word| word.split_once(':')).map(|(host, _)| host.to_string()).next();
                    self.finds(Kind::Sends, host.unwrap_or_default());
                }
                // It tells what a film is, and makes none.
                if name == "ffmpeg" && matches!(given.all.as_slice(), [.., option, _] if option == "-i") {
                    return Ok(());
                }
                if name == "truncate" {
                    let (_, files) = told_apart(&given.all, "sr", &["--size", "--reference"]);
                    let files: Vec<String> = files.into_iter().map(Into::into).collect();
                    files.iter().for_each(|file| self.deletes(file, false));
                    return Ok(());
                }
                let gone = given.low.iter().any(|word| {
                    word.starts_with("--delete") || word == "--remove-source-files"
                        || name == "robocopy" && matches!(&**word, "/mir" | "/purge" | "/mov" | "/move")
                });
                if gone || name == "set-date" {
                    self.finds(Kind::Grave, whole());
                }
                // What is copied stays as it is.
                let copies = matches!(name, "cp" | "copy" | "copy-item" | "cpi" | "ln" | "install" | "robocopy" | "xcopy" | "rsync" | "scp" | "ffmpeg" | "convert" | "magick" | "cwebp");
                let to = given.after(&["-destination", "-t", "--target-directory"]).or(given.plain().last());
                match to.filter(|_| copies) {
                    Some(to) => self.changes([to].into_iter()),
                    None => self.changes(given.plain()),
                }
                Ok(())
            }
            "set-clipboard" | "scb" | "clip" | "pbcopy" | "xclip" | "wl-copy" => {
                self.finds(Kind::Changes, "");
                Ok(())
            }
            "rm" | "del" | "erase" | "rd" | "rmdir" | "ri" | "remove-item" | "unlink" | "trash" | "shred" | "srm" | "rimraf" => {
                self.removes(name, &given);
                Ok(())
            }
            "kill" | "pkill" | "killall" | "taskkill" | "stop-process" | "spps" | "stop-service" | "restart-service" | "xkill" => {
                if !(name == "kill" && given.has(&["-0", "-l"])) {
                    self.finds(Kind::Stops, "");
                }
                Ok(())
            }
            "%" => {
                // What it takes of each: one of its parts, or what is asked
                // of it.
                self.each(&given)
            }
            "foreach-object" | "foreach" | "where-object" | "where" | "?" => {
                if name.starts_with("foreach") { self.each(&given) } else { Ok(()) }
            }
            "new-object" => {
                let what = given.after(&["-typename"]).unwrap_or(given.first()).to_lowercase();
                let what = what.trim_start_matches("system.");
                let memory = ["collections.", "text.", "drawing.", "timespan", "datetime", "psobject", "io.stringreader", "io.memorystream", "security.cryptography"];
                if memory.iter().any(|class| what.starts_with(class)) && !given.named("-com") { Ok(()) } else { Err(Odd) }
            }
            "add-type" => if given.named("-assemblyname") || given.named("-assembly") || given.low.first().is_some_and(|word| word.starts_with("system.")) { Ok(()) } else { Err(Odd) },
            "import-module" | "ipmo" => {
                self.finds(Kind::Runs, whole());
                Ok(())
            }
            _ if BUILDS.contains(&name) => {
                let out = given.plain().any(goes_out);
                self.finds(if out { Kind::Grave } else { Kind::Builds }, if out { whole() } else { String::new() });
                Ok(())
            }
            _ if LOOKS.contains(&name) => Ok(()),
            // Not a disk.
            _ if VERBS.iter().any(|verb| name.starts_with(verb)) && !name.starts_with("format-v") => Ok(()),
            _ if name.starts_with("remove-") || name.starts_with("disable-") || name.starts_with("uninstall-")
                || name.starts_with("clear-") || name.starts_with("set-") || name.starts_with("enable-") => {
                self.finds(Kind::Grave, whole());
                Ok(())
            }
            _ => {
                // The same program, for the same thing.
                let first = given.first();
                let word = first.chars().all(|letter| letter.is_alphanumeric() || letter == '-');
                self.finds(Kind::Runs, if word { format!("{name} {first}").trim().to_string() } else { name.into() });
                Ok(())
            }
        }
    }

    /// Takes in what a project's own runner has run. A tool that isn't known is
    /// one of the project's.
    fn carried(&mut self, words: &[Word]) -> Read<()> {
        let before = std::mem::take(&mut self.found);
        let read = self.program(words);
        let found = std::mem::replace(&mut self.found, before);
        for does in found {
            if does.kind == Kind::Runs && !does.what.contains(['/', '.']) {
                self.finds(Kind::Builds, "");
            } else {
                self.finds(does.kind, does.what);
            }
        }
        read
    }

    /// Reads `code`, which its shell gets once this one has filled it in.
    fn posix_in(&mut self, code: &str) -> Read<()> {
        // What isn't known in it is a value, as long as it is no program.
        self.posix(code)
    }

    fn changes<'a>(&mut self, files: impl Iterator<Item = &'a str>) {
        let before = self.found.len();
        let mut any = false;
        for file in files.filter(|file| !file.is_empty()) {
            any = true;
            self.writes(file);
        }
        if !any && self.found.len() == before {
            self.finds(Kind::Changes, "");
        }
    }

    fn removes(&mut self, name: &str, given: &Given) {
        let whole = given.named("-r") || given.short('r') || given.short('R')
            || given.low.iter().any(|word| word == "/s") || matches!(name, "rd" | "shred" | "srm" | "trash" | "rimraf");
        let options = ["-path", "-literalpath", "-erroraction", "-ea", "-include", "-exclude", "-filter"];
        let mut any = false;
        let mut words = given.all.iter().zip(&given.low);
        while let Some((word, low)) = words.next() {
            if matches!(&**low, "-erroraction" | "-ea" | "-include" | "-exclude" | "-filter") {
                words.next();
                continue;
            }
            let option = word.starts_with('-') || options.contains(&&**low)
                || low.starts_with('/') && low.len() <= 3 && matches!(name, "del" | "erase" | "rd" | "rmdir");
            if !option {
                any = true;
                self.deletes(word, whole);
            }
        }
        if !any {
            // What another command found.
            self.finds(Kind::Grave, format!("{name} {}", given.all.join(" ")));
        }
    }

    fn each(&mut self, given: &Given) -> Read<()> {
        let what = given.low.iter().find(|word| !word.starts_with('-') && *word != "{}");
        match what.map(String::as_str) {
            None => Ok(()),
            Some("name" | "fullname" | "length" | "count" | "value" | "matches" | "line" | "path" | "id" | "key"
                | "basename" | "extension" | "directory" | "lastwritetime" | "groups" | "processname" | "tostring"
                | "trim" | "toupper" | "tolower") => Ok(()),
            Some(_) => Err(Odd),
        }
    }

    fn grave(&mut self, name: &str, given: &Given, whole: &str) -> Read<()> {
        let first = given.low.first().map(String::as_str).unwrap_or_default();
        let looks = match name {
            "reg" => first == "query",
            "schtasks" => first == "/query",
            "sc" => first.starts_with("query") || first == "qc" || first == "getdisplayname",
            "net" => matches!(first, "view" | "statistics" | "time") && given.all.len() < 3 || given.all.len() == 1,
            "netsh" | "diskutil" => given.low.iter().any(|word| matches!(&**word, "show" | "list" | "info")),
            "launchctl" => matches!(first, "list" | "print" | "blame"),
            "crontab" => given.has(&["-l"]),
            "history" | "alias" | "mount" => given.all.is_empty(),
            "gpg" => given.named("--list") || given.has(&["-k", "-K", "--version"]),
            "terraform" | "tofu" => matches!(first, "show" | "output" | "validate" | "version" | "providers"),
            "wmic" => given.low.iter().any(|word| word == "get" || word == "list") && !given.low.iter().any(|word| matches!(&**word, "call" | "delete" | "set" | "create")),
            "icacls" => given.all.len() == 1,
            "trap" => given.first() == "-",
            _ => false,
        };
        if !looks {
            self.finds(Kind::Grave, whole);
        }
        Ok(())
    }

    fn git(&mut self, given: &Given, whole: &str) -> Read<()> {
        let mut at = 0;
        while let Some(word) = given.all.get(at).filter(|word| word.starts_with('-')) {
            at += match &**word {
                "-C" | "--git-dir" | "--work-tree" | "--namespace" => 2,
                "-c" => {
                    // One could name a program to run.
                    let value = given.low.get(at + 1).map(String::as_str).unwrap_or_default();
                    let known = ["core.editor=true", "color.", "core.quotepath", "core.autocrlf", "core.longpaths", "user.name", "user.email", "log.", "diff.renames", "core.pager=cat", "safe.directory", "advice.", "commit.gpgsign=false"];
                    if !known.iter().any(|name| value.starts_with(name)) {
                        return Err(Odd);
                    }
                    2
                }
                "--no-pager" | "-P" | "--no-optional-locks" | "--literal-pathspecs" | "--version" | "--help" => 1,
                word if word.starts_with("--git-dir=") || word.starts_with("--work-tree=") => 1,
                _ => return Err(Odd),
            };
        }
        let Some((what, rest)) = given.all.get(at..).and_then(|words| words.split_first()) else { return Ok(()) };
        let rest = Given { low: rest.iter().map(|word| word.to_lowercase()).collect(), all: rest.to_vec() };
        let plain = rest.first();
        let none = plain.is_empty();
        match &**what {
            what if GIT.contains(&what) => {
                if rest.has(&["--output", "--ext-diff", "--open-files-in-pager", "--upload-pack", "--exec", "--textconv"])
                    || rest.all.iter().any(|word| word.contains("ext::"))
                    || what == "grep" && rest.all.iter().any(|word| word.starts_with("-O"))
                {
                    return Err(Odd);
                }
            }
            "branch" | "tag" => {
                let deletes = rest.short('d') || rest.has(&["--delete"]);
                let forced = rest.short('f') || rest.short('r') || rest.has(&["--force"]);
                if rest.short('D') || deletes && (&**what == "tag" || forced) {
                    self.finds(Kind::Grave, whole);
                } else if rest.has(&["-m", "-M", "-f", "--force", "-u"]) || !(none || rest.has(&["-l", "--list", "--contains", "--merged", "--no-merged", "--points-at", "--show-current", "--sort", "--format"])) {
                    self.finds(Kind::Changes, "");
                }
            }
            "remote" if none || matches!(plain, "show" | "get-url") => {}
            "stash" if matches!(plain, "list" | "show") => {}
            "worktree" | "submodule" | "notes" | "bisect" | "lfs" | "reflog" | "sparse-checkout" | "bundle"
                if none && what != "bundle" || matches!(plain, "list" | "status" | "summary" | "show" | "log" | "ls-files" | "env" | "verify" | "view") => {}
            "config" if rest.has(&["--get", "--get-all", "--get-regexp", "--list", "-l", "--show-origin"]) || matches!(plain, "get" | "list")
                || rest.all.len() == 1 && !rest.named("-") => {}
            "config" | "filter-branch" | "filter-repo" | "gc" | "prune" | "update-ref" | "reflog" => self.finds(Kind::Grave, whole),
            "push" => {
                let forced = rest.all.iter().any(|word| word.starts_with("--force") || word.starts_with("--delete") || word.starts_with("--mirror") || word.starts_with('+') || word.starts_with(':'))
                    || rest.short('f') || rest.short('d');
                self.finds(if forced { Kind::Grave } else { Kind::Sends }, if forced { whole } else { "git" });
            }
            // What wasn't kept is lost.
            "reset" if rest.has(&["--hard", "--merge", "--keep"]) => self.finds(Kind::Grave, whole),
            "clean" if !(rest.short('n') || rest.has(&["--dry-run"])) => self.finds(Kind::Grave, whole),
            "clean" => {}
            "restore" if !rest.has(&["--staged", "-S"]) || rest.has(&["--worktree", "-W"]) => self.finds(Kind::Grave, whole),
            "checkout" | "switch" if rest.has(&["--", ".", "-f", "--force", "--discard-changes"]) => self.finds(Kind::Grave, whole),
            // A file is put back as it was, and what was changed in it is lost.
            "checkout" if !rest.has(&["-b", "-B", "-t", "--track", "--orphan"])
                && (rest.plain().count() > 1 || is_a_file(plain)) => self.finds(Kind::Grave, whole),
            "worktree" if plain == "remove" && (rest.short('f') || rest.has(&["--force"])) => {
                self.finds(Kind::Grave, whole);
            }
            "stash" if matches!(plain, "drop" | "clear") => self.finds(Kind::Grave, whole),
            "rm" => self.finds(Kind::Deletes, "git"),
            "init" | "clone" | "add" | "commit" | "merge" | "pull" | "rebase" | "cherry-pick" | "revert" | "am" | "apply" | "mv"
            | "reset" | "restore" | "checkout" | "switch" | "stash" | "worktree" | "submodule" | "remote" | "notes" | "bisect"
            | "lfs" | "format-patch" | "archive" | "bundle" | "sparse-checkout" | "symbolic-ref" | "update-index" => {
                self.finds(Kind::Changes, "");
            }
            _ => self.finds(Kind::Grave, whole),
        }
        Ok(())
    }

    fn gh(&mut self, given: &Given, whole: &str) -> Read<()> {
        let words: Vec<&str> = given.plain().take(2).collect();
        let (of, what) = (words.first().copied().unwrap_or_default(), words.get(1).copied().unwrap_or_default());
        if of == "api" {
            let asks = given.all.iter().any(|word| word == "graphql")
                && !given.all.iter().any(|word| word.contains("mutation") || word.contains(['@', OPAQUE]));
            if asks {
                return Ok(());
            }
            let (options, _) = told_apart(&given.all, "XfFHqtp", &["--method", "--field", "--raw-field", "--input", "--header", "--jq", "--template"]);
            let method = options.iter().find(|(option, _)| matches!(*option, "X" | "--method"));
            let method = method.map_or("GET", |(_, method)| method).to_uppercase();
            let sends = options.iter().any(|(option, _)| matches!(*option, "f" | "F" | "--field" | "--raw-field" | "--input"));
            match &*method {
                "GET" if !sends || options.iter().any(|(option, _)| matches!(*option, "X" | "--method")) => {}
                "DELETE" => self.finds(Kind::Grave, whole),
                _ => self.finds(Kind::Sends, "gh"),
            }
            return Ok(());
        }
        match what {
            _ if matches!(of, "search" | "status" | "browse" | "version" | "help" | "") => {}
            // Who can see it.
            _ if given.has(&["--visibility"]) => self.finds(Kind::Grave, whole),
            "list" | "view" | "status" | "diff" | "checks" | "watch" | "ls" | "get" => {}
            "clone" | "checkout" | "download" => self.finds(Kind::Changes, ""),
            "create" | "comment" | "edit" | "review" | "close" | "reopen" | "upload" | "rerun" | "ready" | "run" | "sync" | "fork" => {
                self.finds(Kind::Sends, "gh");
            }
            _ => self.finds(Kind::Grave, whole),
        }
        Ok(())
    }

    fn docker(&mut self, words: &[Word], given: &Given, whole: &str) -> Read<()> {
        let at = words.iter().position(|word| !word.text.starts_with('-')).unwrap_or(words.len());
        let mut rest = &words[at..];
        let mut what = rest.first().map(|word| word.text.clone()).unwrap_or_default();
        if matches!(&*what, "compose" | "container" | "image" | "volume" | "network" | "system" | "context" | "buildx") {
            rest = &rest[1..];
            let next = rest.iter().position(|word| !word.text.starts_with('-') && !word.text.contains(['/', '.'])).unwrap_or(rest.len());
            rest = &rest[next..];
            what = rest.first().map(|word| word.text.clone()).unwrap_or_default();
        }
        match &*what {
            "ps" | "images" | "logs" | "inspect" | "stats" | "top" | "port" | "version" | "info" | "history" | "diff"
            | "search" | "ls" | "list" | "config" | "events" | "df" | "show" | "" => {}
            "exec" => {
                // The container's name, then what runs in it.
                let mut rest = &rest[1..];
                while let [word, after @ ..] = rest
                    && word.text.starts_with('-')
                {
                    let apart = matches!(&*word.text, "-e" | "-u" | "-w" | "--env" | "--user" | "--workdir");
                    rest = if apart { after.get(1..).unwrap_or_default() } else { after };
                }
                return match rest {
                    [_, words @ ..] if !words.is_empty() => self.program(words),
                    _ => Err(Odd),
                };
            }
            "stop" | "restart" | "kill" | "pause" | "unpause" => self.finds(Kind::Stops, "docker"),
            "cp" => {
                match rest.last().map(|word| &*word.text).filter(|to| !to.split_once(':').is_some_and(|(name, _)| name.len() > 1)) {
                    Some(to) => self.writes(to),
                    None => self.finds(Kind::Builds, ""),
                }
            }
            "run" | "create" if rest.windows(2).any(|two| {
                // All of the user's folder, given to what runs in there.
                let from = match &*two[0].text {
                    "-v" | "--volume" => two[1].text.split(':').next().unwrap_or_default().to_string(),
                    "--mount" => two[1].text.split(',').find_map(|part| part.split_once('=').filter(|(name, _)| matches!(*name, "source" | "src")).map(|(_, from)| from.to_string())).unwrap_or_default(),
                    _ => return false,
                };
                !from.is_empty() && super::is_wide(&path_of(&from))
            }) => self.finds(Kind::Grave, whole),
            "build" | "start" | "create" | "tag" | "commit" | "save" => self.finds(Kind::Builds, ""),
            "pull" | "load" => self.finds(Kind::Installs, ""),
            "push" => self.finds(Kind::Sends, "docker"),
            "run" | "up" if !given.named("--privileged") => self.finds(Kind::Runs, format!("docker {what}")),
            _ => self.finds(Kind::Grave, whole),
        }
        Ok(())
    }

    /// What is asked of the web.
    fn web(&mut self, name: &str, given: &Given) {
        // `curl` and `wget` are also other names of PowerShell's own.
        let powershell = name.starts_with('i') || given.param("method", 2).is_some() || given.param("uri", 1).is_some();
        let asked = match name {
            _ if powershell => Asked::of_powershell(given),
            "http" | "https" => Asked::of_httpie(given),
            _ => Asked::of_curl(name, given),
        };
        let address = asked.address.clone().or_else(|| {
            given.all.iter().find(|word| word.contains("://")).cloned()
        });
        let host = address
            .as_deref()
            .and_then(|address| address.split("://").nth(1))
            .map(|rest| rest.split(['/', '?', ':']).next().unwrap_or_default().to_lowercase())
            .or_else(|| given.plain().last().map(|word| word.split('/').next().unwrap_or_default().to_lowercase()))
            .unwrap_or_default();
        let local = matches!(&*host, "localhost" | "127.0.0.1" | "0.0.0.0" | "[");
        let method = asked.method.as_deref().map(str::to_uppercase);
        // Something of the computer's, put in the address.
        let filled = given.all.iter().any(|word| word.contains(OPAQUE));
        let asks = method.as_deref().is_none_or(|method| matches!(method, "GET" | "HEAD" | "OPTIONS"));
        if asked.from_file || method.as_deref() == Some("DELETE") {
            self.finds(Kind::Grave, format!("{name} {}", given.all.join(" ")));
        } else if asked.gives && asked.in_address && !filled {
            // Put in the address.
        } else if (asked.gives || !asks || filled) && !(local && asks && !asked.gives) {
            self.finds(Kind::Sends, host);
        }
        // Where what comes is kept.
        match asked.file {
            Some(file) if file == "-" => {}
            Some(file) => self.writes(&file),
            None if asked.keeps => self.finds(Kind::Changes, ""),
            None => {}
        }
    }

    fn interpreter(&mut self, name: &str, given: &Given) -> Read<()> {
        /// What Node reads first, which runs too.
        const BEFORE: &[&str] = &["-r", "--require", "--import", "--loader", "--experimental-loader"];
        let python = name.starts_with("py");
        let node = name.starts_with("node");
        if given.has(&["-v", "-V", "--version"]) && given.all.len() == 1 {
            return Ok(());
        }
        let does = |code: &str| {
            if python { scripts::python_does(code) } else if node { scripts::node_does(code) } else { scripts::Script::Unknown }
        };
        let code = given.all.iter().position(|word| {
            if python { word == "-c" } else { matches!(&**word, "-e" | "-p" | "--eval" | "--print" | "-pe") }
        });
        if let Some(at) = code {
            if node && given.has(BEFORE) {
                let first = self.placed(given.after(BEFORE).unwrap_or_default());
                self.finds(Kind::Runs, first);
            }
            let code = given.all.get(at + 1).ok_or(Odd)?;
            match does(code) {
                scripts::Script::Reads => {}
                scripts::Script::Writes => self.finds(Kind::Changes, ""),
                scripts::Script::Unknown => self.finds(Kind::Grave, format!("{name} {code}")),
            }
            return Ok(());
        }
        if node && given.has(BEFORE) {
            let first = self.placed(given.after(BEFORE).unwrap_or_default());
            self.finds(Kind::Runs, first);
        }
        // One of its own tools.
        if python && given.has(&["-m"]) {
            let tool = given.after(&["-m"]).unwrap_or_default();
            match tool {
                "json.tool" => if given.plain().count() > 2 { self.finds(Kind::Changes, ""); },
                "pytest" | "unittest" | "mypy" | "ruff" | "black" | "compileall" | "py_compile" | "build" => self.finds(Kind::Builds, ""),
                "pip" => {
                    let at = given.all.iter().position(|word| word == "pip").map_or(0, |at| at + 1);
                    let rest = Given { all: given.all[at..].to_vec(), low: given.low[at..].to_vec() };
                    return self.package("pip", &rest, &format!("pip {}", rest.all.join(" ")));
                }
                tool => self.finds(Kind::Runs, format!("{name} -m {tool}")),
            }
            return Ok(());
        }
        let first = given.first();
        if first.is_empty() || first == "-" {
            let code = self.given.take().ok_or(Odd)?;
            match does(&code) {
                scripts::Script::Reads => {}
                scripts::Script::Writes => self.finds(Kind::Changes, ""),
                scripts::Script::Unknown => self.finds(Kind::Grave, format!("{name} {code}")),
            }
            return Ok(());
        }
        if name == "bun" || name == "deno" {
            return self.package(name, given, &format!("{name} {}", given.all.join(" ")));
        }
        // `python -X utf8 it.py`
        let mut words = given.all.iter();
        let mut first = first;
        while let Some(word) = words.next() {
            if python && matches!(&**word, "-X" | "-W") {
                words.next();
            } else if !word.starts_with('-') {
                first = word;
                break;
            }
        }
        if first.contains(OPAQUE) {
            return Err(Odd);
        }
        let file = self.placed(first);
        match self.wrote.get(&file).map(|code| does(code)) {
            Some(scripts::Script::Reads) => {}
            Some(scripts::Script::Writes) => self.finds(Kind::Changes, ""),
            _ => self.finds(Kind::Runs, file),
        }
        Ok(())
    }

    fn find(&mut self, words: &[Word], given: &Given) -> Read<()> {
        if given.has(&["-ok", "-okdir", "-fprint", "-fprintf", "-fprint0", "-fls"]) {
            return Err(Odd);
        }
        if given.has(&["-delete"]) {
            self.finds(Kind::Grave, format!("find {}", given.all.join(" ")));
        }
        let mut at = 0;
        while let Some(word) = words.get(at) {
            at += 1;
            if matches!(&*word.text, "-exec" | "-execdir") {
                let end = words[at..].iter().position(|word| matches!(&*word.text, ";" | "+")).unwrap_or(words.len() - at);
                self.program(&words[at..at + end])?;
                at += end;
            }
        }
        Ok(())
    }

    /// What brings programs and what they are made of.
    fn package(&mut self, name: &str, given: &Given, whole: &str) -> Read<()> {
        let mut what = given.first();
        if let Some(chosen) = what.strip_prefix('+') {
            // `cargo +nightly build`
            let _ = chosen;
            what = given.plain().nth(1).unwrap_or_default();
        }
        let second = given.plain().nth(1).unwrap_or_default();
        let everywhere = matches!(name, "brew" | "winget" | "choco" | "scoop" | "apt" | "apt-get" | "dpkg" | "dnf" | "yum" | "pacman" | "snap" | "flatpak" | "msiexec" | "rustup" | "pipx" | "volta" | "nvm" | "fnm" | "asdf" | "mise" | "install-module" | "install-package" | "conda" | "gem")
            || given.has(&["-g", "--global"])
            || name == "cargo" && what == "install" || name == "go" && what == "install";
        let looks = match what {
            "ls" | "list" | "ll" | "la" | "info" | "show" | "view" | "search" | "outdated" | "why" | "tree" | "metadata"
            | "root" | "prefix" | "bin" | "freeze" | "check-update" | "env" | "version" | "doc" | "deps" | "uses" | "leaves"
            | "policy" | "which" | "where" | "current" | "ls-remote" | "home" | "desc" | "whoami" | "ping" | "licenses" | "pkgid" | "locate-project" | "help" | "status" => {
                !matches!((name, what, second), ("go", "env", second) if !second.is_empty() && given.has(&["-w", "-u"]))
                    && !(name == "cargo" && matches!(what, "doc" | "check-update"))
                    && !(name == "mise" && what == "env" && second == "set")
            }
            "config" => matches!(second, "get" | "list" | "ls" | "") ,
            "audit" => second != "fix",
            "toolchain" | "target" | "component" | "cache" | "python" | "tool" | "plugins" | "features" | "pip" | "source" => matches!(second, "list" | "dir" | "ls" | "find" | "search" | "show"),
            "" => match name {
                "yarn" => false,
                "dpkg" => given.has(&["-l", "-L", "-s", "-S", "--list"]),
                "pacman" => given.all.first().is_some_and(|word| word.starts_with("-Q") || word.starts_with("-Ss") || word.starts_with("-Si")),
                "brew" => given.has(&["--prefix", "--cellar", "--cache"]),
                "dotnet" => given.has(&["--info", "--list-sdks", "--list-runtimes"]),
                "cargo" => given.all.is_empty() || given.has(&["--list"]),
                _ => given.all.is_empty() && !matches!(name, "bundle" | "pip" | "composer"),
            },
            _ => name == "apt-cache",
        };
        // What a runner runs is judged as if it stood alone, and what it takes
        // from the web is anyone's.
        let runs = matches!(
            (name, what),
            ("uv" | "poetry" | "pipenv" | "hatch", "run") | ("bundle" | "npm" | "pnpm" | "yarn" | "mise", "exec" | "x" | "dlx")
        );
        if runs {
            let at = given.all.iter().position(|word| word == what).map_or(0, |at| at + 1);
            let mut rest = &given.all[at..];
            while let [word, after @ ..] = rest
                && word.starts_with('-')
            {
                let apart = matches!(&**word, "--with" | "--python" | "-p" | "--package" | "--extra" | "--group" | "--env-file" | "--directory" | "-m");
                rest = if apart { after.get(1..).unwrap_or_default() } else { after };
            }
            // `mise x node@20 -- node a.js`
            if name == "mise" && let Some(at) = rest.iter().position(|word| word == "--") {
                rest = &rest[at + 1..];
            }
            let words: Vec<Word> = rest.iter().map(|word| Word::of(&**word)).collect();
            if words.first().is_some_and(|word| word.text.contains("://")) || words.is_empty() {
                self.finds(Kind::Grave, whole);
                return Ok(());
            }
            return self.carried(&words);
        }
        let taken = matches!((name, what), ("go" | "deno" | "bun", "run"))
            && (second.contains("://") || second.contains('@') || second.split('/').next().is_some_and(|host| host.contains('.') && host.len() > 2));
        if taken {
            self.finds(Kind::Grave, whole);
            return Ok(());
        }
        if looks || given.has(&["--dry-run", "--version", "-V"]) && !matches!(name, "npx" | "bunx" | "uvx") {
            return Ok(());
        }
        let builds = match name {
            "cargo" => matches!(what, "build" | "b" | "check" | "c" | "test" | "t" | "clippy" | "fmt" | "run" | "r" | "bench" | "doc" | "clean" | "nextest" | "rustc" | "expand" | "fix" | "generate-lockfile" | "fetch" | "vendor" | "package" | "new" | "init"),
            "npm" | "pnpm" | "yarn" | "bun" | "deno" => matches!(what, "run" | "test" | "t" | "start" | "build" | "exec" | "lint" | "dev" | "typecheck" | "check" | "fmt" | "format" | "init" | "task" | "rebuild" | "stop" | "restart")
                || what.contains(['.', '/']) && matches!(name, "bun" | "deno"),
            "go" => matches!(what, "build" | "test" | "vet" | "run" | "fmt" | "generate" | "mod" | "clean" | "work"),
            "dotnet" => matches!(what, "build" | "test" | "run" | "restore" | "clean" | "format" | "publish" | "new"),
            "uv" | "poetry" | "bundle" | "mise" => matches!(what, "run" | "exec" | "build" | "lock" | "r" | "x"),
            "npx" | "bunx" | "pnpx" | "uvx" => super::programs::BUILDS.contains(&what),
            "composer" => matches!(what, "run" | "run-script" | "test" | "dump-autoload"),
            _ => false,
        };
        if builds {
            // `npm run deploy`
            let out = given.plain().skip(1).any(goes_out);
            self.finds(if out { Kind::Grave } else { Kind::Builds }, if out { whole } else { "" });
            return Ok(());
        }
        let installs = matches!(what, "install" | "i" | "ci" | "add" | "update" | "upgrade" | "up" | "remove" | "uninstall" | "rm" | "un" | "sync" | "get" | "import" | "download" | "tap" | "link" | "unlink" | "dedupe" | "use" | "pin" | "reinstall" | "cleanup" | "autoremove" | "toolchain" | "target" | "component" | "tool" | "pip" | "venv" | "ensurepath" | "plugin" | "self" | "default" | "require")
            || matches!(name, "msiexec" | "install-module" | "install-package") || name == "yarn" && what.is_empty() || matches!(name, "dpkg" | "pacman" | "bundle" | "composer");
        if installs {
            self.finds(Kind::Installs, if everywhere { COMPUTER } else { "" });
        } else {
            // It publishes, signs in, or runs what it brings.
            self.finds(Kind::Grave, whole);
        }
        Ok(())
    }
}

/// `words`, told apart.
fn given_of(words: &[Word]) -> Given {
    let all: Vec<String> = words.iter().map(|word| word.text.clone()).collect();
    Given { low: all.iter().map(|word| word.to_lowercase()).collect(), all }
}

/// Whether `word` is the name of a file, and not that of a branch.
fn is_a_file(word: &str) -> bool {
    let name = word.rsplit(['/', '\\']).next().unwrap_or_default();
    name.rsplit_once('.').is_some_and(|(_, end)| {
        end.starts_with(|letter: char| letter.is_ascii_alphabetic()) && end.len() <= 5
    })
}

/// What is asked of the web, however it is written.
#[derive(Default)]
struct Asked {
    address: Option<String>,
    method: Option<String>,
    /// Something goes with it.
    gives: bool,
    /// What goes with it is put in the address.
    in_address: bool,
    /// How it is asked is in a file.
    from_file: bool,
    /// Where what comes is written.
    file: Option<String>,
    /// It is written under a name of its own.
    keeps: bool,
}

impl Asked {
    fn of_curl(name: &str, given: &Given) -> Self {
        let wget = name == "wget";
        let mut asked = Self { keeps: wget, ..Self::default() };
        let long = [
            "--request", "--method", "--data", "--data-raw", "--data-binary", "--data-urlencode",
            "--data-ascii", "--form", "--form-string", "--json", "--upload-file", "--url",
            "--output", "--output-document", "--config", "--header", "--user", "--user-agent",
            "--cookie", "--max-time", "--connect-timeout", "--post-data", "--post-file",
            "--body-data", "--body-file", "--retry", "--proxy", "--referer", "--cookie-jar",
        ];
        let apart = if wget { "OoPUitTwQaeBARDIXl" } else { "AbcCdDeEFHKmoPQrtTuUwxXyYz" };
        for (option, value) in told_apart(&given.all, apart, &long).0 {
            match option {
                "--url" => asked.address = Some(value.into()),
                "X" if !wget => asked.method = Some(value.into()),
                "--request" | "--method" => asked.method = Some(value.into()),
                "d" | "F" | "T" if !wget => asked.gives = true,
                _ if ["--data", "--form", "--json", "--upload-file", "--post", "--body"]
                    .iter()
                    .any(|known| option.starts_with(known)) =>
                {
                    asked.gives = true;
                }
                "G" | "--get" if !wget => asked.in_address = true,
                "K" | "--config" => asked.from_file = true,
                "o" | "--output" if !wget => asked.file = Some(value.into()),
                "O" | "--output-document" if wget => asked.file = Some(value.into()),
                "O" | "--remote-name" | "--output-dir" => asked.keeps = true,
                "--spider" => asked.keeps = false,
                _ => {}
            }
        }
        asked
    }

    /// `http POST example.com name=a`
    fn of_httpie(given: &Given) -> Self {
        let mut asked = Self::default();
        let (options, plain) = told_apart(&given.all, "oas", &["--output", "--auth", "--raw"]);
        let mut words = plain.into_iter().peekable();
        asked.method = words
            .next_if(|word| word.len() > 2 && word.chars().all(|letter| letter.is_ascii_uppercase()))
            .map(Into::into);
        asked.address = words.next().map(Into::into);
        // What is asked of the address is written with two signs.
        asked.gives = words.any(|word| word.replace("==", "").contains(['=', '@']))
            || options.iter().any(|(option, _)| *option == "--raw");
        asked.file = options
            .iter()
            .find(|(option, _)| matches!(*option, "o" | "--output"))
            .map(|(_, file)| file.to_string());
        asked.keeps = options.iter().any(|(option, _)| matches!(*option, "d" | "--download"));
        asked
    }

    fn of_powershell(given: &Given) -> Self {
        Self {
            address: given.param("uri", 1),
            method: given.param("method", 2).or_else(|| given.param("custommethod", 2)),
            gives: given.param("body", 1).is_some() || given.param("infile", 3).is_some() || given.param("form", 2).is_some(),
            file: given.param("outfile", 4),
            ..Self::default()
        }
    }
}
