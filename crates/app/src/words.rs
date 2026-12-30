//! What the application is called, and what it says in both languages.

use conversation::{Status, settings::Place};
use screen::key::Key;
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
        Status::Muted => ("Quiet", "En silence"),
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

/// Once the user began a new conversation.
pub fn begun(language: Language) -> &'static str {
    language.pick("New conversation", "Nouvelle conversation")
}

/// Where the agent works while the folder it was given can't be found.
pub fn elsewhere(agent: &str, language: Language) -> String {
    language.pick(
        format!("It can't be found: {agent} works in your home folder."),
        format!("Il est introuvable : {agent} travaille dans votre dossier personnel."),
    )
}

/// The same, told when the application starts.
pub fn folder_gone(folder: &str, agent: &str, language: Language) -> String {
    language.pick(
        format!("The folder {folder} can't be found: {agent} works in your home folder."),
        format!("Le dossier {folder} est introuvable : {agent} travaille dans votre dossier personnel."),
    )
}

/// What a tool does, as it is read: a path or a command is left as it is.
pub fn tool(name: &str) -> String {
    name.replace('`', "")
}

/// The one key, as the keyboard has it. Nothing when there is none.
pub fn one_key(key: &str, language: Language) -> &'static str {
    match Key::named(key) {
        Some(Key::RightCtrl) => language.pick("Right Ctrl", "Ctrl droite"),
        Some(Key::LeftCtrl) => language.pick("Left Ctrl", "Ctrl gauche"),
        Some(Key::RightOption) => language.pick("Right Option", "Option droite"),
        Some(Key::RightCommand) => language.pick("Right Command", "Commande droite"),
        Some(Key::ScrollLock) => language.pick("Scroll Lock", "Arrêt défil"),
        Some(Key::F13) => "F13",
        None => "",
    }
}

/// What an empty field says, a hair away from the caret that stands before it.
pub fn hint(says: &str) -> String {
    format!("\u{2009}{says}")
}

/// The keys that send what is written, and what stops the agent.
pub fn enter(language: Language) -> &'static str {
    language.pick("Enter", "Entrée")
}
pub fn escape_twice(language: Language) -> &'static str {
    language.pick("Esc twice", "Échap deux fois")
}

/// How the pill comes back, when no key brings it.
/// It is another version than the last time.
pub fn updated(language: Language) -> String {
    let version = env!("CARGO_PKG_VERSION");
    match language {
        Language::English => format!("Updated to version {version}"),
        Language::French => format!("Mis à jour en version {version}"),
    }
}

pub fn comes_back(language: Language) -> &'static str {
    if cfg!(windows) {
        language.pick(
            "The pill goes away. Right-click Aloud's icon by the clock to bring it back.",
            "La pastille s'en va. Un clic droit sur l'icône d'Aloud, près de l'horloge, la ramène.",
        )
    } else if cfg!(target_os = "macos") {
        language.pick(
            "The pill goes away. Aloud's icon in the menu bar brings it back.",
            "La pastille s'en va. L'icône d'Aloud dans la barre des menus la ramène.",
        )
    } else {
        language.pick(
            "The pill goes away. Start Aloud again to bring it back.",
            "La pastille s'en va. Lancez Aloud à nouveau pour la retrouver.",
        )
    }
}

/// Brings what it is about to the front.
pub fn show_me(language: Language) -> &'static str {
    language.pick("Show me", "Voir")
}

/// A size of a download.
pub fn megabytes(bytes: u64, language: Language) -> String {
    format!("{} {}", bytes / 1_000_000, language.pick("MB", "Mo"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_key_is_read_as_the_keyboard_has_it() {
        for language in Language::ALL {
            let mut names: Vec<_> = Key::offered().iter().map(|key| one_key(key.name(), language)).collect();
            assert!(names.iter().all(|name| !name.is_empty()));
            names.dedup();
            assert_eq!(names.len(), Key::offered().len());
            assert_eq!(one_key("", language), "");
        }
        assert_eq!(one_key("right-ctrl", Language::French), "Ctrl droite");
    }
}
