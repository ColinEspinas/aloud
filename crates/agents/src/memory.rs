//! What Claude noted by itself in the user's other sessions in a folder. It
//! is read, and never added to: what the application is asked to remember has
//! a place of its own.
//!
//! Claude has no setting to read only, so its memory is off in the sessions
//! started here, and it is told of the notes there are as Claude tells of
//! them: the index, whose lines name a file for each note.

use serde_json::{Value, json};
use std::{
    fs,
    io::Read as _,
    path::{Path, PathBuf},
};

/// As much of the index as Claude reads.
const LINES: usize = 200;
const BYTES: usize = 25_000;
const INDEX: &str = "MEMORY.md";
/// Longer than this, the name of a folder is cut, and told from others by a
/// number.
const LONGEST: usize = 200;

/// The notes there are for a folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notes {
    /// Where they are.
    folder: PathBuf,
    index: String,
}

/// Where Claude keeps what it knows of the user, for the programs started
/// from here.
pub fn claude_folder() -> Option<PathBuf> {
    let set = std::env::var_os("CLAUDE_CONFIG_DIR").filter(|folder| !folder.to_string_lossy().trim().is_empty());
    set.map(PathBuf::from).or_else(|| Some(super::process::home()?.join(".claude")))
}

/// Whether the user turned its memory off for all that is started from here.
pub fn is_off() -> bool {
    let set = std::env::var("CLAUDE_CODE_DISABLE_AUTO_MEMORY").unwrap_or_default();
    matches!(set.trim().to_lowercase().as_str(), "1" | "true" | "yes" | "on")
}

impl Notes {
    /// Those for a session in `folder`, in what Claude keeps in `claude`.
    /// `None` when there are none, or when the user turned its memory off.
    pub fn of(folder: &Path, claude: &Path) -> Option<Self> {
        let folder = real(folder);
        let root = repository(&folder);
        let mut settings = Vec::new();
        for file in ["settings.local.json", "settings.json"] {
            settings.push(folder.join(".claude").join(file));
            settings.extend(root.as_ref().map(|root| root.join(".claude").join(file)));
        }
        settings.push(claude.join("settings.json"));
        // The nearest that says is the one that counts, as for Claude.
        let said = settings.iter().find_map(|file| {
            let settings: Value = serde_json::from_slice(&fs::read(file).ok()?).ok()?;
            settings["autoMemoryEnabled"].as_bool()
        });
        if said == Some(false) {
            return None;
        }
        let name = name_of(root.as_ref().unwrap_or(&folder));
        let folder = claude.join("projects").join(name).join("memory");
        let index = first(&folder.join(INDEX))?;
        Some(Self { folder, index })
    }

    /// How the agent is told of them, with how it is to behave.
    pub fn told(&self) -> String {
        format!(
            "What follows is the list of the notes Claude took in the user's other sessions in this folder, a file for each in \"{}\": read one when it matters to what they ask. Never write there: to remember something for them, write your own /remember line, as you were told.\n\n{}",
            self.folder.display(),
            self.index,
        )
    }

    /// What has it so whatever the agent makes of that: they are read without
    /// a question, and no tool of its own writes there.
    pub fn rules(&self) -> Value {
        let path = self.folder.display().to_string();
        let path = if cfg!(windows) { path.replace('\\', "/") } else { path };
        // C:/Users is /c/Users there.
        let path = match path.split_once(":/") {
            Some((drive, rest)) if cfg!(windows) => format!("{}/{rest}", drive.to_lowercase()),
            _ => path.trim_start_matches('/').to_string(),
        };
        json!({ "allow": [format!("Read(//{path}/**)")], "deny": [format!("Edit(//{path}/**)")] })
    }
}

/// `folder` as the system names it, without its links.
fn real(folder: &Path) -> PathBuf {
    let Ok(real) = folder.canonicalize() else { return folder.into() };
    // Windows says so that no name in it is to be understood.
    let text = real.to_string_lossy();
    match text.strip_prefix(r"\\?\") {
        Some(rest) => match rest.strip_prefix(r"UNC\") {
            Some(share) => format!(r"\\{share}").into(),
            None => rest.into(),
        },
        None => real,
    }
}

/// The root of the repository `folder` is in: that of the first one, for one
/// of its worktrees.
fn repository(folder: &Path) -> Option<PathBuf> {
    let root = folder.ancestors().find(|folder| folder.join(".git").exists())?;
    Some(first_of(root).unwrap_or_else(|| root.into()))
}

/// The repository whose worktree `root` is. A repository that only says so,
/// and that the other doesn't know, would be given the notes of the other.
fn first_of(root: &Path) -> Option<PathBuf> {
    let file = root.join(".git");
    let told = fs::read_to_string(&file).ok()?;
    let own = real(&root.join(told.trim().strip_prefix("gitdir:")?.trim()));
    let common = real(&own.join(fs::read_to_string(own.join("commondir")).ok()?.trim()));
    let back = real(Path::new(fs::read_to_string(own.join("gitdir")).ok()?.trim()));
    if own.parent() != Some(&common.join("worktrees")) || back != real(&file) {
        return None;
    }
    // One with no files of its own has the worktrees beside it.
    let within = common.file_name().is_some_and(|name| name == ".git");
    if within { common.parent().map(Into::into) } else { Some(common) }
}

/// The name of what Claude keeps for `folder`: its letters and digits, as it
/// counts characters.
fn name_of(folder: &Path) -> String {
    let mut whole: Vec<u16> = Vec::new();
    for letter in folder.to_string_lossy().chars() {
        // An accent written apart from its letter is one with it.
        if matches!(letter, '\u{300}'..='\u{36f}') && whole.pop().is_some() {
            whole.push(u16::from(b'-'));
            continue;
        }
        whole.extend(letter.encode_utf16(&mut [0; 2]).iter());
    }
    let is_kept = |unit: &u16| u8::try_from(*unit).is_ok_and(|unit| unit.is_ascii_alphanumeric());
    let name: String = whole.iter().map(|unit| if is_kept(unit) { char::from(*unit as u8) } else { '-' }).collect();
    if name.len() <= LONGEST {
        return name;
    }
    let number = whole.iter().fold(0i32, |number, unit| {
        number.wrapping_shl(5).wrapping_sub(number).wrapping_add(i32::from(*unit))
    });
    format!("{}-{}", &name[..LONGEST], in_36(number.unsigned_abs()))
}

fn in_36(mut number: u32) -> String {
    let mut digits = Vec::new();
    loop {
        digits.extend(char::from_digit(number % 36, 36));
        number /= 36;
        if number == 0 {
            return digits.iter().rev().collect();
        }
    }
}

/// What Claude reads of `index`, whole lines. `None` when there is nothing.
fn first(index: &Path) -> Option<String> {
    let mut read = Vec::new();
    // A little more, to know that it is cut.
    fs::File::open(index).ok()?.take(BYTES as u64 + 1).read_to_end(&mut read).ok()?;
    let cut = read.len() > BYTES;
    read.truncate(BYTES);
    if cut && let Some(end) = read.iter().rposition(|byte| *byte == b'\n') {
        read.truncate(end);
    }
    let text = String::from_utf8_lossy(&read);
    let lines: Vec<&str> = text.trim().lines().collect();
    let some = lines.iter().take(LINES).copied().collect::<Vec<_>>().join("\n");
    let more = if cut || lines.len() > LINES { "\n[...]" } else { "" };
    (!some.is_empty()).then(|| format!("{some}{more}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder with what Claude keeps in it, and one to work in.
    fn made() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let all = tempfile::tempdir().expect("a folder");
        let (claude, work) = (all.path().join("claude"), all.path().join("My house (2)"));
        fs::create_dir_all(&work).expect("made");
        fs::create_dir_all(&claude).expect("made");
        (all, claude, work)
    }

    fn write(file: &Path, text: &str) {
        fs::create_dir_all(file.parent().expect("a folder")).expect("made");
        fs::write(file, text).expect("written");
    }

    /// Has Claude keep `index` for `folder`.
    fn keeps(claude: &Path, folder: &Path, index: &str) {
        write(&claude.join("projects").join(name_of(&real(folder))).join("memory").join(INDEX), index);
    }

    fn index(folder: &Path, claude: &Path) -> Option<String> {
        Notes::of(folder, claude).map(|notes| notes.index)
    }

    #[test]
    fn a_folder_is_named_as_claude_names_it() {
        for (folder, name) in [
            (r"C:\Users\Ada\projects\my_house.old", "C--Users-Ada-projects-my-house-old"),
            ("/Users/ada/.config/a b", "-Users-ada--config-a-b"),
            ("/été", "--t-"),
            ("/e\u{301}te\u{301}", "--t-"),
            // Two, as Claude counts.
            ("/🏠", "---"),
        ] {
            assert_eq!(name_of(Path::new(folder)), name, "{folder}");
        }
        // As Claude's own code gives it.
        let long = format!("/{}", "ab/".repeat(80));
        assert_eq!(name_of(Path::new(&long)), format!("{}-ot5dch", &"-ab".repeat(80)[..200]));
        assert_eq!(in_36(0), "0");
    }

    #[test]
    fn the_notes_of_a_folder_are_found_or_there_are_none() {
        let (_all, claude, work) = made();
        assert_eq!(index(&work, &claude), None);
        keeps(&claude, &work, "\n");
        assert_eq!(index(&work, &claude), None);
        keeps(&claude, &work, "- [Door](door.md) — it is blue\n");
        let notes = Notes::of(&work, &claude).expect("notes");
        let told = notes.told();
        assert!(told.contains("it is blue") && told.contains("My-house--2-"), "{told}");
        // Another folder has its own, even one inside.
        assert_eq!(index(&work.join(".."), &claude), None);
        // It reads them without a question, and writes none.
        let rules = notes.rules();
        let (read, write) = (rules["allow"][0].as_str().expect("one"), rules["deny"][0].as_str().expect("one"));
        assert!(read.starts_with("Read(//") && read.ends_with("/memory/**)") && !read.contains('\\'), "{read}");
        assert!(!read.contains(':') && write == read.replace("Read", "Edit"), "{read} {write}");
    }

    #[test]
    fn as_much_of_them_is_told_as_claude_reads() {
        let (_all, claude, work) = made();
        let many: String = (0..300).map(|line| format!("- line {line}\n")).collect();
        keeps(&claude, &work, &many);
        let told = index(&work, &claude).expect("notes");
        assert!(told.ends_with("- line 199\n[...]"), "{told}");
        // Long lines are cut before that, and none in the middle.
        let long: String = (0..100).map(|line| format!("- {line} {}\n", "é".repeat(300))).collect();
        keeps(&claude, &work, &long);
        let told = index(&work, &claude).expect("notes");
        assert!(told.len() <= BYTES + 6 && told.ends_with("é\n[...]"), "{}", told.len());
    }

    #[test]
    fn a_repository_has_the_same_everywhere_in_it_and_in_its_worktrees() {
        let (all, claude, work) = made();
        let (inside, tree) = (work.join("src").join("deep"), all.path().join("tree"));
        fs::create_dir_all(&inside).expect("made");
        let own = work.join(".git").join("worktrees").join("tree");
        write(&own.join("commondir"), "../..\n");
        write(&own.join("gitdir"), &format!("{}\n", tree.join(".git").display()));
        write(&tree.join(".git"), &format!("gitdir: {}\n", own.display()));
        keeps(&claude, &work, "- the house");
        for folder in [&work, &inside, &tree] {
            assert_eq!(index(folder, &claude).as_deref(), Some("- the house"), "{}", folder.display());
        }
        // One that only says that it is a worktree of it has its own.
        let other = all.path().join("other");
        write(&other.join(".git"), &format!("gitdir: {}\n", own.display()));
        assert_eq!(index(&other, &claude), None);
        // And one inside another, as a submodule, is another.
        let module = work.join("module");
        write(&module.join(".git"), "gitdir: ../.git/modules/module\n");
        fs::create_dir_all(work.join(".git").join("modules").join("module")).expect("made");
        assert_eq!(index(&module, &claude), None);
    }

    #[test]
    fn worktrees_of_a_repository_with_no_files_share_what_is_kept_for_it() {
        let (all, claude, tree) = made();
        let bare = all.path().join("house.git");
        let own = bare.join("worktrees").join("tree");
        write(&own.join("commondir"), "../..");
        write(&own.join("gitdir"), &tree.join(".git").display().to_string());
        write(&tree.join(".git"), &format!("gitdir: {}", own.display()));
        keeps(&claude, &bare, "- the bare one");
        assert_eq!(index(&tree, &claude).as_deref(), Some("- the bare one"));
    }

    #[test]
    fn nothing_is_told_when_the_user_turned_that_memory_off() {
        let (_all, claude, work) = made();
        keeps(&claude, &work, "- a note");
        let (own, project) = (claude.join("settings.json"), work.join(".claude").join("settings.json"));
        let local = work.join(".claude").join("settings.local.json");
        // One that can't be read says nothing.
        write(&own, "{");
        assert!(index(&work, &claude).is_some());
        write(&own, r#"{ "autoMemoryEnabled": false }"#);
        assert_eq!(index(&work, &claude), None);
        // The nearest one counts.
        write(&project, r#"{ "autoMemoryEnabled": true }"#);
        assert!(index(&work, &claude).is_some());
        write(&local, r#"{ "autoMemoryEnabled": false }"#);
        assert_eq!(index(&work, &claude), None);
    }
}
