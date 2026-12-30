//! What is kept of the conversation from one start of the application to the
//! next: which one it is, how long it had become and when it was last gone on
//! with, which the agent doesn't tell when it is taken up again. None of its
//! words are in it.

use agents::Past;
use std::{
    io,
    path::{Path, PathBuf},
};

/// Where it is kept, in the folder of the agents.
pub fn file(agents: &Path) -> PathBuf {
    agents.join("conversation.json")
}

/// The conversation `session`, with what `file` tells of it when it is the
/// last one.
pub fn read(file: &Path, session: String) -> Past {
    std::fs::read(file)
        .ok()
        .and_then(|text| serde_json::from_slice(&text).ok())
        .filter(|past: &Past| past.session == session)
        .unwrap_or_else(|| session.into())
}

/// The last conversation there was, by the id its agent gave it, with what is
/// kept in the folder of the `agents`.
pub fn last(agents: &Path) -> Option<String> {
    let past: Past = serde_json::from_slice(&std::fs::read(file(agents)).ok()?).ok()?;
    Some(past.session)
}

/// Keeps it in `file`, in one step.
pub fn write(file: &Path, past: &Past) -> io::Result<()> {
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let partial = file.with_extension("partial");
    std::fs::write(&partial, serde_json::to_vec(past)?)?;
    std::fs::rename(partial, file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_is_of_the_same_conversation_is_told() {
        let folder = tempfile::tempdir().expect("a folder");
        let file = file(&folder.path().join("agents"));
        assert_eq!(read(&file, "s1".into()), String::from("s1").into());
        let kept: Past = serde_json::from_value(serde_json::json!({ "session": "s1", "used": [90_000, 200_000] }))
            .expect("a conversation");
        write(&file, &kept).expect("written");
        assert_eq!(read(&file, "s1".into()), kept);
        assert_eq!(last(&folder.path().join("agents")).as_deref(), Some("s1"));
        assert_eq!(read(&file, "s2".into()), String::from("s2").into());
        std::fs::write(&file, "{").expect("written");
        assert_eq!(read(&file, "s1".into()), String::from("s1").into());
    }
}
