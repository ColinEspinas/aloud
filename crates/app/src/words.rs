//! What the application is called, and what it says in both languages.

use conversation::{Status, settings::Place};
use speech::Language;

/// The application's name, wherever it is shown or names something.
pub const NAME: &str = "Aloud";

/// What is happening, as the pill says it.
pub fn status(status: Status, language: Language) -> &'static str {
    let (english, french) = match status {
        Status::Starting => ("Getting ready", "Préparation"),
        Status::Listening => ("Listening", "À l'écoute"),
        Status::Hearing => ("Hearing you", "Je vous entends"),
        Status::Thinking => ("Thinking", "Réflexion"),
        Status::Working => ("Working", "Au travail"),
        Status::Speaking => ("Speaking", "Parle"),
        Status::Asking => ("Needs your permission", "Demande votre accord"),
        Status::Yielding => ("Waiting for you", "Je vous laisse la main"),
        Status::Muted => ("Microphone off", "Micro coupé"),
    };
    language.pick(english, french)
}

/// The places of the screen the pill can be at.
pub fn place(place: Place, language: Language) -> &'static str {
    let (english, french) = match place {
        Place::TopLeft => ("Top left", "En haut à gauche"),
        Place::Top => ("Top", "En haut"),
        Place::TopRight => ("Top right", "En haut à droite"),
        Place::Left => ("Left", "À gauche"),
        Place::Right => ("Right", "À droite"),
        Place::BottomLeft => ("Bottom left", "En bas à gauche"),
        Place::Bottom => ("Bottom", "En bas"),
        Place::BottomRight => ("Bottom right", "En bas à droite"),
    };
    language.pick(english, french)
}

/// What the agent is busy with while it compacts what it remembers.
pub fn compacting(language: Language) -> &'static str {
    language.pick("Tidying up my memory", "Je range ma mémoire")
}

/// What it says meanwhile, when that takes long.
pub fn keep_talking(language: Language) -> &'static str {
    language.pick("Keep talking, I'm listening", "Parlez toujours, j'écoute")
}

/// How the answers come, once it was changed.
pub fn answers(written: bool, language: Language) -> &'static str {
    if written {
        language.pick("Answers in writing", "Répond par écrit")
    } else {
        language.pick("Answers aloud", "Répond à voix haute")
    }
}

/// What a tool does, as it is read: a path or a command is left as it is.
pub fn tool(name: &str) -> String {
    name.replace('`', "")
}

/// The keys of a shortcut, as the user's keyboard has them.
pub fn keys(shortcut: &str) -> String {
    let mac = cfg!(target_os = "macos");
    shortcut
        .split('+')
        .map(|key| match (key, mac) {
            ("ctrl", true) => "⌃".into(),
            ("shift", true) => "⇧".into(),
            ("alt", true) => "⌥".into(),
            ("ctrl", false) => "Ctrl".into(),
            ("shift", false) => "Shift".into(),
            ("alt", false) => "Alt".into(),
            ("space", _) => "Space".into(),
            (letter, _) => letter.to_uppercase(),
        })
        .collect::<Vec<String>>()
        .join(if mac { "" } else { "+" })
}

/// A size of a download.
pub fn megabytes(bytes: u64, language: Language) -> String {
    format!("{} {}", bytes / 1_000_000, language.pick("MB", "Mo"))
}
