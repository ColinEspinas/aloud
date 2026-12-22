//! Opening an application, an address or a file.

use crate::{
    machine::{Done, Trouble},
    names::{far, unknown},
};
use std::path::Path;
use windows::{
    Win32::{
        System::Com::{
            COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize,
        },
        UI::{
            Shell::{
                BHID_EnumItems, FOLDERID_AppsFolder, IEnumShellItems, IShellItem, KF_FLAG_DEFAULT,
                SHGetKnownFolderItem, SIGDN, SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING,
                ShellExecuteW,
            },
            WindowsAndMessaging::SW_SHOWNORMAL,
        },
    },
    core::{HSTRING, w},
};

/// An application of the Start menu: its name, and what opens it.
struct App {
    name: String,
    id: String,
}

fn told(item: &IShellItem, what: SIGDN) -> Option<String> {
    // SAFETY: the text is the system's, copied then given back.
    unsafe {
        let text = item.GetDisplayName(what).ok()?;
        let copied = text.to_string().ok();
        CoTaskMemFree(Some(text.0.cast()));
        copied
    }
}

fn apps() -> windows::core::Result<Vec<App>> {
    let mut found = Vec::new();
    // SAFETY: every object is used on this thread, and counted; `items` is
    // written to during the call only.
    unsafe {
        let folder: IShellItem = SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)?;
        let every: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
        loop {
            let mut items = [None];
            if every.Next(&mut items, None).is_err() {
                break;
            }
            let [Some(item)] = items else { break };
            if let (Some(name), Some(id)) = (
                told(&item, SIGDN_NORMALDISPLAY),
                told(&item, SIGDN_PARENTRELATIVEPARSING),
            ) {
                found.push(App { name, id });
            }
        }
    }
    Ok(found)
}

fn execute(what: &str) -> Done {
    // SAFETY: the texts live for the time of the call.
    let answer = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            &HSTRING::from(what),
            None,
            None,
            SW_SHOWNORMAL,
        )
    };
    // It says so with a number above 32.
    if answer.0 as usize > 32 {
        Ok(())
    } else {
        Err(Trouble(format!("Windows couldn't open “{what}”.")))
    }
}

/// What the shell opens is asked from a thread of its own kind.
pub fn open(what: &str) -> Done<String> {
    let what = what.trim().to_string();
    let opening = std::thread::spawn(move || {
        // SAFETY: the thread is this one's own, and undone before its end.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        let opened = opened(&what);
        // SAFETY: as above.
        unsafe { CoUninitialize() };
        opened
    });
    opening
        .join()
        .unwrap_or_else(|_| Err(Trouble("It couldn't be opened.".into())))
}

fn opened(what: &str) -> Done<String> {
    if crate::risk::is_address(what) || Path::new(what).exists() {
        execute(what)?;
        return Ok(what.to_string());
    }
    let apps = apps().map_err(|error| Trouble(format!("The applications can't be listed: {error}")))?;
    let mut near: Vec<(usize, &App)> = apps
        .iter()
        .filter_map(|app| Some((far(&app.name, what)?, app)))
        .collect();
    near.sort_by_key(|(far, _)| *far);
    if let Some((_, app)) = near.first() {
        execute(&format!("shell:AppsFolder\\{}", app.id))?;
        return Ok(app.name.clone());
    }
    Err(Trouble(unknown(what, apps.iter().map(|app| app.name.as_str()))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_nearest_name_is_opened() {
        let names = [
            "Word",
            "WordPad",
            "Google Chrome",
            "Visual Studio Code",
            "Visual Studio 2026",
            "Paramètres",
            "Bloc-notes",
        ];
        let best = |wanted: &str| {
            names
                .into_iter()
                .filter_map(|name| Some((far(name, wanted)?, name)))
                .min()
                .map(|(_, name)| name)
        };
        assert_eq!(best("word"), Some("Word"));
        assert_eq!(best("chrome"), Some("Google Chrome"));
        assert_eq!(best("vs code"), None);
        assert_eq!(best("Visual Studio Code"), Some("Visual Studio Code"));
        assert_eq!(best("bloc notes"), Some("Bloc-notes"));
        assert_eq!(best("paramètres"), Some("Paramètres"));
        assert_eq!(best("studio code"), Some("Visual Studio Code"));
        assert_eq!(best(""), None);
    }

    #[test]
    fn the_applications_here_are_listed() {
        // SAFETY: the thread is the test's own.
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let apps = apps().expect("a list");
        assert!(!apps.is_empty());
        assert!(apps.iter().all(|app| !app.id.is_empty()));
    }
}
