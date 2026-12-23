//! The `PATH` the user's programs are found on: the one of their shell.
//!
//! On macOS, a program opened from the Dock or the Finder gets the few
//! folders launchd gives (`/usr/bin:/bin:/usr/sbin:/sbin`), not the
//! `PATH` the user's shell makes: tools installed through Homebrew, nvm,
//! Volta or asdf are not on it, and a tool installed through npm, a script
//! run by `node`, finds no `node`. So, as other programs with a window do,
//! the application asks the user's login shell once for its `PATH`, away from
//! the window, and looks for the tools it runs there, and gives that
//! `PATH` to them. A shell that fails or takes too long leaves the
//! application's own `PATH` with the folders tools are most often installed
//! in. On Windows, programs get the user's `PATH` whatever starts them, as it
//! was then: what was installed since the application started is in the
//! registry's, which is read each time.

use std::{
    ffi::{OsStr, OsString},
    path::PathBuf,
    sync::{Mutex, PoisonError, RwLock},
};

/// The `PATH` of the user's shell, once read.
static PATH: RwLock<Option<OsString>> = RwLock::new(None);
/// Held while the shell is asked for it: once is enough.
static READING: Mutex<()> = Mutex::new(());

fn known() -> Option<OsString> {
    PATH.read().unwrap_or_else(PoisonError::into_inner).clone()
}

/// Starts reading the shell's `PATH` on a thread of its own, for it to be
/// read when a tool is first looked for.
pub fn start_reading() {
    if cfg!(windows) || known().is_some() {
        return;
    }
    let started = std::thread::Builder::new()
        .name("user-path".into())
        .spawn(|| {
            path();
        });
    if let Err(error) = started {
        log::warn!("the shell's PATH could not be read: {error}");
    }
}

/// The `PATH` tools are looked for on and run with. Waits for the shell's
/// answer, a few seconds at most: not to be called from the window's
/// thread.
pub fn path() -> OsString {
    if cfg!(windows) {
        return read();
    }
    let _reading = READING.lock().unwrap_or_else(PoisonError::into_inner);
    known().unwrap_or_else(|| {
        let path = read();
        *PATH.write().unwrap_or_else(PoisonError::into_inner) = Some(path.clone());
        path
    })
}

/// The same, with what was installed since it was read.
pub fn path_again() -> OsString {
    let path = read();
    if !cfg!(windows) {
        *PATH.write().unwrap_or_else(PoisonError::into_inner) = Some(path.clone());
    }
    path
}

/// The `PATH` as it is known now, without waiting for the shell: its
/// answer once it came, the application's own `PATH` with the usual folders
/// before.
pub fn path_now() -> OsString {
    known().unwrap_or_else(fallback)
}

/// Gives `path` to `command`, for the programs it starts to be found as
/// the user's shell finds them: `node`, for a tool that is a script run by
/// it.
pub fn give(command: &mut std::process::Command, path: &OsStr) {
    command.env("PATH", path);
}

#[cfg(windows)]
fn read() -> OsString {
    use windows_registry::{CURRENT_USER, LOCAL_MACHINE};
    let everyone = LOCAL_MACHINE.open(r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment");
    let kept = [everyone, CURRENT_USER.open("Environment")]
        .into_iter()
        // A user may have none of their own.
        .filter_map(|key| key.ok()?.get_string("Path").ok())
        .map(|path| expanded(&path, |name| std::env::var(name).ok()))
        .collect::<Vec<_>>();
    let own = std::env::var_os("PATH").unwrap_or_default();
    // Where npm is looked for too: what it installs is run by the `node` there.
    let node = std::env::var_os("ProgramFiles").map(|files| PathBuf::from(files).join("nodejs"));
    each_once(
        std::iter::once(own.as_os_str())
            .chain(kept.iter().map(OsStr::new))
            .flat_map(std::env::split_paths)
            .chain(node.filter(|node| node.is_dir())),
    )
}

/// `path` as it is kept in the registry, with each `%NAME%` what `value` says.
#[cfg_attr(not(windows), allow(dead_code))]
fn expanded(path: &str, value: impl Fn(&str) -> Option<String>) -> String {
    let mut parts = path.split('%');
    let mut whole = parts.next().unwrap_or_default().to_string();
    let mut open = true;
    let mut parts = parts.peekable();
    while let Some(part) = parts.next() {
        // The last one has no end.
        match value(part).filter(|_| open && parts.peek().is_some()) {
            Some(value) => {
                whole.push_str(&value);
                open = false;
            }
            None => {
                if open {
                    whole.push('%');
                }
                whole.push_str(part);
                open = true;
            }
        }
    }
    whole
}

#[cfg(windows)]
fn fallback() -> OsString {
    read()
}

#[cfg(not(windows))]
fn read() -> OsString {
    let shell = shell::read();
    if shell.is_none() {
        log::warn!("the shell's PATH could not be read: tools are looked for on the application's own");
    }
    merged(
        shell.as_deref().map(OsStr::new),
        std::env::var_os("PATH").as_deref(),
        dirs::home_dir().as_deref(),
    )
}

#[cfg(not(windows))]
fn fallback() -> OsString {
    merged(
        None,
        std::env::var_os("PATH").as_deref(),
        dirs::home_dir().as_deref(),
    )
}

/// The folders tools are most often installed in, under the user's home
/// for those that start with `~/`.
const USUAL_FOLDERS: [&str; 6] = [
    "/opt/homebrew/bin",
    "/usr/local/bin",
    "~/.local/bin",
    "~/.volta/bin",
    "~/.asdf/shims",
    "~/.cargo/bin",
];

/// The `PATH` made of the shell's folders, then the application's own, then
/// the usual folders, each once and in that order.
#[cfg_attr(windows, allow(dead_code))]
fn merged(shell: Option<&OsStr>, own: Option<&OsStr>, home: Option<&std::path::Path>) -> OsString {
    let usual = USUAL_FOLDERS
        .iter()
        .filter_map(|folder| match folder.strip_prefix("~/") {
            Some(under) => home.map(|home| home.join(under)),
            None => Some(PathBuf::from(folder)),
        });
    let given = [shell, own]
        .into_iter()
        .flatten()
        .flat_map(std::env::split_paths);
    each_once(given.chain(usual))
}

/// The `PATH` made of `all` the folders, each once and in that order.
fn each_once(all: impl Iterator<Item = PathBuf>) -> OsString {
    let mut folders: Vec<PathBuf> = Vec::new();
    for folder in all {
        // An empty folder in a PATH means the current one: not where a
        // tool is to be found from an application. One with the separator in
        // its name, under an odd home, cannot be in a PATH at all.
        if !folder.as_os_str().is_empty()
            && !folders.contains(&folder)
            && std::env::join_paths([&folder]).is_ok()
        {
            folders.push(folder);
        }
    }
    std::env::join_paths(folders).unwrap_or_default()
}

#[cfg(not(windows))]
mod shell {
    //! The user's login shell, asked for its `PATH`.

    use std::{
        io::Read as _,
        path::Path,
        process::{Command, Stdio},
        sync::mpsc,
        time::Duration,
    };

    /// How long the shell may take to start and answer.
    const TIME: Duration = Duration::from_secs(5);
    /// What the shell prints before and after its `PATH`, for what its
    /// startup files print to be told from it.
    const BEFORE: &str = "_NAVI_PATH_BEGINS_7c1e_";
    const AFTER: &str = "_NAVI_PATH_ENDS_7c1e_";
    /// Set for the shell, for startup files that would rather not do
    /// everything when it is a program asking.
    const ASKING: &str = "NAVI_READING_PATH";

    /// The `PATH` of the user's login shell, interactive for it to read
    /// the files most set it in (`.zshrc`, where nvm is loaded): `None`
    /// when it could not be had in time.
    pub fn read() -> Option<String> {
        let shell = std::env::var_os("SHELL")
            .filter(|shell| Path::new(shell).is_absolute())
            .unwrap_or_else(|| {
                if cfg!(target_os = "macos") {
                    "/bin/zsh"
                } else {
                    "/bin/sh"
                }
                .into()
            });
        let script = format!("printf '%s%s%s' '{BEFORE}' \"$PATH\" '{AFTER}'");
        let mut child = Command::new(&shell)
            .args(["-i", "-l", "-c", &script])
            .env(ASKING, "1")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| log::warn!("{} could not be started: {error}", shell.display()))
            .ok()?;
        let mut out = child.stdout.take()?;
        let (answered, answer) = mpsc::channel();
        // Read until the end is printed: a program the startup files left
        // running may hold the output open past the shell.
        std::thread::spawn(move || {
            let mut read = Vec::new();
            let mut chunk = [0u8; 4096];
            loop {
                match out.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(count) => {
                        read.extend_from_slice(&chunk[..count]);
                        if read.windows(AFTER.len()).any(|at| at == AFTER.as_bytes()) {
                            break;
                        }
                    }
                }
            }
            let _ = answered.send(read);
        });
        let printed = answer.recv_timeout(TIME);
        if printed.is_err() {
            log::warn!(
                "{} did not say its PATH within {} seconds",
                shell.display(),
                TIME.as_secs()
            );
        }
        // Its logout files are of no use here.
        let _ = child.kill();
        let _ = child.wait();
        super::between_markers(&String::from_utf8_lossy(&printed.ok()?), BEFORE, AFTER)
            .map(str::to_string)
    }
}

/// What was printed between `before` and `after`, when it looks like a
/// `PATH`: what else the shell printed is left out.
#[cfg_attr(windows, allow(dead_code))]
fn between_markers<'a>(printed: &'a str, before: &str, after: &str) -> Option<&'a str> {
    let end = printed.find(after)?;
    let start = printed[..end].rfind(before)? + before.len();
    let path = printed[start..end].trim();
    (!path.is_empty() && path.contains('/')).then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn the_path_is_what_is_between_the_markers() {
        let printed = "Last login: today\n\u{1b}]7;file://mac\u{7}welcome!\n<<<\
            /opt/homebrew/bin:/usr/bin:/bin>>>bye\n";
        assert_eq!(
            between_markers(printed, "<<<", ">>>"),
            Some("/opt/homebrew/bin:/usr/bin:/bin")
        );
    }

    #[test]
    fn no_path_is_read_from_what_has_no_markers_or_nothing_between() {
        assert_eq!(between_markers("/usr/bin:/bin", "<<<", ">>>"), None);
        assert_eq!(between_markers("<<</usr/bin:/bin", "<<<", ">>>"), None);
        assert_eq!(between_markers("<<<>>>", "<<<", ">>>"), None);
        assert_eq!(between_markers("<<<  \n>>>", "<<<", ">>>"), None);
        assert_eq!(
            between_markers("<<<command not found>>>", "<<<", ">>>"),
            None
        );
    }

    #[test]
    fn a_begin_marker_printed_before_the_answer_is_not_taken_for_it() {
        let printed = "<<<half a line\n<<</usr/bin>>>";
        assert_eq!(between_markers(printed, "<<<", ">>>"), Some("/usr/bin"));
    }

    /// A `PATH` of `folders`, with the separator of the system the tests
    /// run on.
    fn path_of(folders: &[&str]) -> OsString {
        std::env::join_paths(folders).expect("path")
    }

    fn folders(path: &OsStr) -> Vec<PathBuf> {
        std::env::split_paths(path).collect()
    }

    #[test]
    fn the_shell_comes_first_then_the_browser_then_the_usual_folders_each_once() {
        let home = Path::new("/Users/me");
        let path = merged(
            Some(&path_of(&[
                "/Users/me/.nvm/versions/node/v26/bin",
                "/opt/homebrew/bin",
                "/usr/bin",
            ])),
            Some(&path_of(&["/usr/bin", "/bin", "", "/usr/sbin"])),
            Some(home),
        );
        let expected: Vec<PathBuf> = vec![
            "/Users/me/.nvm/versions/node/v26/bin".into(),
            "/opt/homebrew/bin".into(),
            "/usr/bin".into(),
            "/bin".into(),
            "/usr/sbin".into(),
            "/usr/local/bin".into(),
            home.join(".local/bin"),
            home.join(".volta/bin"),
            home.join(".asdf/shims"),
            home.join(".cargo/bin"),
        ];
        assert_eq!(folders(&path), expected);
    }

    #[test]
    fn without_the_shell_or_a_home_the_browsers_own_path_and_the_usual_folders_are_left() {
        let path = merged(None, Some(&path_of(&["/usr/bin", "/bin"])), None);
        let expected: Vec<PathBuf> = ["/usr/bin", "/bin", "/opt/homebrew/bin", "/usr/local/bin"]
            .into_iter()
            .map(PathBuf::from)
            .collect();
        assert_eq!(folders(&path), expected);
    }

    #[test]
    fn what_the_registry_names_is_put_in_its_place() {
        let value = |name: &str| (name == "ProgramFiles").then(|| r"C:\Program Files".to_string());
        let is = |path: &str, expected: &str| assert_eq!(expanded(path, value), expected);
        is(r"%ProgramFiles%\nodejs\;C:\Windows", r"C:\Program Files\nodejs\;C:\Windows");
        is(r"D:\a;%ProgramFiles%\b;%ProgramFiles%\c", r"D:\a;C:\Program Files\b;C:\Program Files\c");
        // What names nothing stays as it is.
        is(r"%GONE%\a;%ProgramFiles%\b", r"%GONE%\a;C:\Program Files\b");
        is(r"C:\100%;%ProgramFiles%", r"C:\100%;C:\Program Files");
        is("", "");
    }

    #[cfg(windows)]
    #[test]
    fn on_windows_what_was_installed_since_is_found_after_the_applications_own() {
        let path = folders(&path());
        let own = folders(&each_once(std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())));
        assert_eq!(path[..own.len()], own);
        // Every Windows has this one there, which is written with a name.
        let system = std::env::var("SystemRoot").expect("a system");
        let there = |folder: &PathBuf| folder.to_string_lossy().eq_ignore_ascii_case(&format!(r"{system}\system32"));
        assert!(path.iter().any(there), "{path:?}");
        assert_eq!(path_now(), super::path());
    }

    /// Node.js installed while the application runs: a program started then
    /// finds it, whatever the `PATH` it was started with.
    #[cfg(windows)]
    #[test]
    fn a_program_is_given_the_path_it_is_looked_for_on() {
        let mut command = std::process::Command::new("cmd");
        give(&mut command, OsStr::new(r"C:\nodejs"));
        let given = command.get_envs().find(|(name, _)| *name == "PATH");
        assert_eq!(given, Some((OsStr::new("PATH"), Some(OsStr::new(r"C:\nodejs")))));
    }
}
