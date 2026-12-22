//! Opening an application, an address or a file.

use crate::{
    machine::{Done, Trouble},
    names::{far, unknown},
};
use objc2_foundation::{NSFileManager, NSString};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

/// An application: what the user reads it is called, what its file is called,
/// which is often its English name, and where it is.
struct App {
    name: String,
    file: String,
    path: PathBuf,
}

fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

fn apps() -> Vec<App> {
    let mut folders = vec![
        PathBuf::from("/Applications"),
        PathBuf::from("/System/Applications"),
    ];
    folders.extend(home().map(|home| home.join("Applications")));
    let mut found = Vec::new();
    // Those of a folder among the applications too: the utilities, a suite.
    let mut inner = Vec::new();
    for folder in &folders {
        list(folder, &mut found, Some(&mut inner));
    }
    for folder in &inner {
        list(folder, &mut found, None);
    }
    // The Finder isn't among the others.
    add(Path::new("/System/Library/CoreServices/Finder.app"), &mut found);
    found
}

fn list(folder: &Path, found: &mut Vec<App>, mut inner: Option<&mut Vec<PathBuf>>) {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|end| end == "app") {
            add(&path, found);
        } else if let Some(inner) = &mut inner
            && path.is_dir()
        {
            inner.push(path);
        }
    }
}

fn add(path: &Path, found: &mut Vec<App>) {
    let Some(file) = path.file_stem().map(|name| name.to_string_lossy().into_owned()) else {
        return;
    };
    let shown = NSFileManager::defaultManager()
        .displayNameAtPath(&NSString::from_str(&path.to_string_lossy()))
        .to_string();
    found.push(App {
        name: shown.strip_suffix(".app").unwrap_or(&shown).to_string(),
        file,
        path: path.to_path_buf(),
    });
}

fn execute(what: &std::ffi::OsStr) -> Done {
    let answer = Command::new("/usr/bin/open")
        .arg(what)
        .stdin(Stdio::null())
        .output()
        .map_err(|error| Trouble(format!("It couldn't be opened: {error}")))?;
    if answer.status.success() {
        Ok(())
    } else {
        let why = String::from_utf8_lossy(&answer.stderr);
        Err(Trouble(format!(
            "macOS couldn't open “{}”: {}",
            what.to_string_lossy(),
            why.lines().next().unwrap_or("it didn't say why")
        )))
    }
}

/// `what` as the file or the folder it names, when there is one.
fn file(what: &str) -> Option<PathBuf> {
    let path = match what.strip_prefix("~/") {
        Some(under) => home()?.join(under),
        None if what == "~" => home()?,
        None => PathBuf::from(what),
    };
    // Whole, for it never to be taken for one of the command's options.
    (path.is_absolute() && path.exists()).then_some(path)
}

pub fn open(what: &str) -> Done<String> {
    let what = what.trim();
    if crate::risk::is_address(what) {
        execute(what.as_ref())?;
        return Ok(what.to_string());
    }
    if let Some(path) = file(what) {
        execute(path.as_os_str())?;
        return Ok(what.to_string());
    }
    let apps = apps();
    let wanted = what.strip_suffix(".app").unwrap_or(what);
    let near = apps
        .iter()
        .filter_map(|app| {
            let far = [far(&app.name, wanted), far(&app.file, wanted)];
            Some((far.into_iter().flatten().min()?, app))
        })
        .min_by_key(|(far, _)| *far);
    if let Some((_, app)) = near {
        execute(app.path.as_os_str())?;
        return Ok(app.name.clone());
    }
    Err(Trouble(unknown(what, apps.iter().map(|app| app.name.as_str()))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_applications_here_are_listed() {
        let apps = apps();
        assert!(apps.iter().any(|app| app.file == "TextEdit"), "TextEdit isn't there");
        assert!(apps.iter().any(|app| app.file == "Finder"));
        assert!(apps.iter().all(|app| !app.name.is_empty() && !app.name.ends_with(".app")));
    }

    #[test]
    fn a_name_is_not_taken_for_a_file() {
        assert_eq!(file("-a"), None);
        assert_eq!(file("TextEdit"), None);
        assert_eq!(file("/usr"), Some(PathBuf::from("/usr")));
        assert!(file("~").is_some());
    }
}
