//! What waits for the user's yes: what others will see, what costs money,
//! and what can't be undone. The rest is done without asking.
//!
//! The agent is told to ask by itself before such a step. This doesn't
//! count on it: what is written on the screen may have led it astray.

use crate::{
    command::{self, Shell},
    machine::Element,
    reading,
};

/// What is asked of the user before a step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Question {
    /// In the agent's own words.
    Said(String),
    /// A button that sends, pays or deletes: its name, and the program's.
    Press(String, String),
    /// The button that agrees to a warning, and the warning.
    Agree(String, String),
    /// The keys that send a message in this program.
    Send(String),
    /// Files deleted without going to the bin.
    DeleteForGood,
    /// A command written in a terminal.
    Command(String),
    /// Writing in a field for a password.
    Password,
    /// A file that runs.
    Run(String),
}

/// The words of `text`, in lower case, without what can't be seen.
pub fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|letter: char| !letter.is_alphanumeric() && !unseen(letter))
        .map(|word| word.chars().filter(|&letter| !unseen(letter)).collect::<String>())
        .filter(|word| !word.is_empty())
        .collect()
}

/// Letters that take no room, put in a name to hide it from a reader.
fn unseen(letter: char) -> bool {
    matches!(letter, '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{2060}'..='\u{2064}' | '\u{feff}')
}

/// How the names of the buttons begin that send, publish, pay or delete.
const COMMITS: &[&str] = &[
    "send", "post", "publish", "submit", "tweet", "buy", "purchase", "pay",
    "place order", "place your order", "order now", "checkout", "check out", "proceed to checkout",
    "transfer", "donate", "subscribe", "delete", "remove", "erase", "discard", "empty trash",
    "empty bin", "empty recycle bin", "empty the recycle bin", "move to trash", "uninstall",
    "format", "reset", "sign out", "log out", "shut down", "restart", "merge", "deploy",
    // In French.
    "envoyer", "publier", "poster", "soumettre", "valider la commande",
    "valider et payer", "acheter", "payer", "commander", "passer la commande",
    "passer commande", "virer", "faire un don", "s abonner", "supprimer", "effacer", "retirer",
    "abandonner", "vider la corbeille", "mettre à la corbeille", "désinstaller", "formater",
    "réinitialiser", "se déconnecter", "déconnexion", "arrêter le système", "redémarrer",
    "fusionner", "déployer", "transférer",
];

/// How the names of the buttons begin that open an answer to write in one
/// place, and send it in another.
const ANSWERS: [&str; 6] = ["reply", "comment", "forward", "répondre", "commenter", "transférer"];

/// What a button says that only agrees with what is written above it.
const AGREES: [&str; 20] = [
    "ok", "yes", "continue", "confirm", "proceed", "agree", "i agree", "accept", "allow",
    "i understand", "yes delete", "oui", "continuer", "confirmer", "accepter", "j accepte",
    "d accord", "autoriser", "poursuivre", "valider",
];

/// What a warning says.
const WARNS: [&str; 32] = [
    "delete", "deleted", "erase", "erased", "permanently", "undone", "overwrite", "replace",
    "lost", "purchase", "payment", "charged", "uninstall", "format", "factory", "send",
    // In French.
    "supprimer", "supprimé", "supprimés", "effacer", "effacé", "effacées", "définitivement",
    "irréversible", "écraser", "remplacer", "perdus", "perdues", "achat", "paiement",
    "désinstaller", "envoyer",
];

/// The parts of a window that commit to something when they are pressed. A
/// word read in the picture may be that of a button.
fn can_commit(element: &Element) -> bool {
    matches!(
        element.role,
        "button" | "link" | "menu item" | "control" | "item" | reading::ROLE
    )
}

/// The name of `element` when pressing it sends, pays or deletes. `wrote`
/// when the agent wrote something that a button may send.
pub fn commits(element: &Element, wrote: bool) -> Option<String> {
    if !can_commit(element) {
        return None;
    }
    let said = words(&element.name);
    // A long link that speaks of deleting is an article.
    if said.is_empty() || said.len() > 5 {
        return None;
    }
    let answers: &[&str] = if wrote { &ANSWERS } else { &[] };
    COMMITS
        .iter()
        .chain(answers)
        .any(|known| said.starts_with(&words(known)))
        .then(|| element.name.clone())
}

/// Whether `element` only agrees with what is written beside it.
pub fn agrees(element: &Element) -> bool {
    let said = words(&element.name).join(" ");
    can_commit(element) && AGREES.contains(&said.as_str())
}

/// The line of `text` that warns, when one does. A page is no warning: only
/// what is short is looked at.
pub fn warning(text: &str) -> Option<String> {
    if text.chars().count() > 1500 {
        return None;
    }
    text.lines()
        .find(|line| words(line).iter().any(|word| WARNS.contains(&word.as_str())))
        .map(|line| line.trim().chars().take(120).collect())
}

/// Words that say the same thing: the agent asks in the user's language, and
/// the button is in the application's.
const SAME: [&[&str]; 6] = [
    &[
        "send", "sending", "post", "publish", "submit", "tweet", "reply", "answer", "comment",
        "envoyer", "envoie", "envoi", "poster", "publier", "soumettre", "répondre", "réponds",
        "commenter",
    ],
    &[
        "delete", "remove", "erase", "discard", "empty", "supprimer", "supprime", "effacer",
        "efface", "retirer", "abandonner", "vider",
    ],
    &[
        "buy", "purchase", "pay", "order", "checkout", "acheter", "payer", "commander",
        "commande", "paiement",
    ],
    &["account", "compte"],
    &["trash", "bin", "corbeille"],
    &["message", "messages", "email", "mail", "courriel"],
];

/// Whether what the agent asked, and the user agreed to, is about pressing
/// `name`: it says each of its words, or another for it.
pub fn covers(asked: &str, name: &str) -> bool {
    let asked = words(asked);
    let says = |word: &String| {
        asked.contains(word)
            || SAME.iter().any(|same| {
                same.contains(&word.as_str())
                    && asked.iter().any(|asked| same.contains(&asked.as_str()))
            })
    };
    let small = [
        "to", "the", "a", "an", "your", "my", "now", "this", "it", "le", "la", "les", "un", "une",
        "ce", "cette", "votre", "mon", "ma",
    ];
    let mut wanted = words(name);
    wanted.retain(|word| !small.contains(&word.as_str()));
    !wanted.is_empty() && wanted.iter().all(says)
}

/// What costs money, or is gone for good: it is asked about even when the
/// user asked for it.
const GRAVE: [&str; 32] = [
    "pay", "buy", "purchase", "order", "checkout", "money", "payment", "transfer", "donate",
    "donation", "payer", "acheter", "commander", "commande", "paiement", "argent", "virer",
    "virement", "transférer", "permanently", "forever", "definitively", "définitivement",
    "account", "compte", "empty", "vider", "factory", "format", "formater", "uninstall",
    "désinstaller",
];

/// Whether `what`, a button's name or a question, is asked about even when
/// the user asked for it.
pub fn always_asked(what: &str) -> bool {
    let said = words(what);
    what.contains(['€', '$', '£'])
        || said.iter().any(|word| GRAVE.contains(&word.as_str()))
        || said.windows(2).any(|two| two[0] == "check" && two[1] == "out")
}

/// Whether the button called `name` sends something for others to see.
pub fn sends(name: &str) -> bool {
    words(name).first().is_some_and(|first| SAME[0].contains(&first.as_str()))
}

/// Whether `element` is a field to look for something: Enter goes to what is
/// found there, and sends nothing. Its name begins so: that of a field for a
/// message may hold the name of anyone.
pub fn looks_for(element: &Element) -> bool {
    let name = format!("{} ", words(&element.name).join(" "));
    matches!(element.role, "field" | "list box" | "control")
        && [
            "search", "quick switcher", "where would you like", "find", "jump to", "go to",
            "filter", "recherche", "rechercher", "chercher", "sélecteur rapide", "trouver",
            "trouve", "où souhaites", "où veux", "où voulez", "aller à", "filtrer",
        ]
        .iter()
        .any(|begins| name.starts_with(&format!("{begins} ")))
}

/// The programs where Enter sends what is written.
pub fn sends_with_enter(program: &str) -> bool {
    let program = words(program).join(" ");
    [
        "slack", "discord", "whatsapp", "whatsapp root", "telegram", "teams", "ms teams", "signal",
        "messenger", "messages", "skype", "element", "wechat", "line",
    ]
    .contains(&program.as_str())
}

/// The programs where what is written is run.
pub fn is_terminal(program: &str) -> bool {
    [
        "windowsterminal", "cmd", "powershell", "pwsh", "conhost", "openconsole", "bash", "wsl",
        "mintty", "alacritty", "wezterm gui", "warp", "kitty", "hyper", "terminal", "iterm2",
        "ghostty",
    ]
    .contains(&words(program).join(" ").as_str())
}

/// Whether `what` is an address of the web, or of a page of the system's
/// settings.
pub fn is_address(what: &str) -> bool {
    let what = what.trim().to_lowercase();
    ["https://", "http://", "mailto:", "ms-settings:", "x-apple.systempreferences:"]
        .iter()
        .any(|kind| what.starts_with(kind))
        && !what.contains(char::is_whitespace)
}

/// `what` as an address, when it is one without its beginning, like
/// `example.com/page`.
pub fn as_address(what: &str) -> Option<String> {
    let what = what.trim();
    if is_address(what) {
        return Some(what.into());
    }
    let host = what.split(['/', '?', '#', ':']).next()?;
    let (before, end) = host.rsplit_once('.')?;
    let sane = !before.is_empty()
        && host.split('.').all(|part| {
            !part.is_empty() && part.chars().all(|letter| letter.is_alphanumeric() || letter == '-')
        })
        && end.len() >= 2
        && end.chars().all(char::is_alphabetic)
        && !what.contains(char::is_whitespace)
        // These are the ends of sites too, and of far more of them.
        && (["com", "pl"].contains(&end.to_lowercase().as_str()) || !is_program_file(host));
    // The files whose ends are also those of sites.
    let file = ["md", "rs", "py", "sh", "zip", "app"].contains(&end.to_lowercase().as_str())
        && !what.contains('/');
    (sane && !file).then(|| format!("https://{what}"))
}

/// Whether opening the file `what` runs something.
pub fn is_program_file(what: &str) -> bool {
    let end = what.rsplit(['.']).next().unwrap_or_default().to_lowercase();
    what.contains('.')
        && [
            "exe", "bat", "cmd", "ps1", "msi", "msix", "appx", "vbs", "vbe", "js", "jse", "wsf",
            "wsh", "hta", "scr", "com", "pif", "reg", "lnk", "url", "cpl", "jar", "sh", "command",
            "app", "dmg", "pkg", "py", "rb", "pl", "docm", "xlsm", "pptm",
        ]
        .contains(&end.as_str())
}

/// Whether `command`, for a shell, only looks at things. Anything that isn't
/// known to doesn't.
pub fn only_looks(command: &str) -> bool {
    command::does(command, Shell::Unknown).is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::tests::element;

    #[test]
    fn what_sends_pays_or_deletes_is_known_in_both_languages() {
        for name in [
            "Send",
            "Send (Ctrl+Enter)",
            "Se\u{200b}nd",
            "Delete",
            "Delete 3 items",
            "Place your order",
            "Envoyer",
            "Supprimer définitivement",
            "Vider la Corbeille",
            "S’abonner",
            "Valider et payer",
        ] {
            assert!(commits(&element("button", name, 0, 0), false).is_some(), "{name}");
        }
        // It opens an answer, then sends it.
        for name in ["Reply", "Reply all", "Répondre"] {
            assert!(commits(&element("button", name, 0, 0), false).is_none(), "{name}");
            assert!(commits(&element("button", name, 0, 0), true).is_some(), "{name}");
        }
        for name in [
            "Sender",
            "Save",
            "Close",
            "New message",
            "How to delete a file you no longer need",
            "Enregistrer",
            "Paying guests",
            "",
        ] {
            assert_eq!(commits(&element("button", name, 0, 0), true), None, "{name}");
        }
        // Where a message is written is no button.
        assert_eq!(commits(&element("field", "Send a message", 0, 0), true), None);
    }

    #[test]
    fn agreeing_is_judged_by_the_warning() {
        assert!(agrees(&element("button", "OK", 0, 0)));
        assert!(agrees(&element("button", "Oui", 0, 0)));
        assert!(!agrees(&element("button", "Cancel", 0, 0)));
        assert_eq!(
            warning("Files\nDelete 3 items? This can't be undone.").as_deref(),
            Some("Delete 3 items? This can't be undone.")
        );
        assert!(warning("Ces fichiers seront supprimés définitivement.").is_some());
        assert_eq!(warning("An update is available."), None);
    }

    #[test]
    fn a_yes_is_for_what_was_asked() {
        assert!(covers("Send the email to Sam?", "Send"));
        assert!(covers("Delete my account?", "Delete account"));
        assert!(covers("J'envoie : envoyer le message ?", "Envoyer"));
        assert!(covers("Envoyer à Ana : « jeudi me va » ?", "Send"));
        assert!(covers("Supprimer le compte ?", "Delete account"));
        assert!(!covers("Open the settings?", "Delete account"));
        assert!(!covers("Delete the draft?", "Delete account"));
        assert!(!covers("Anything", ""));
    }

    #[test]
    fn a_field_to_look_for_something_sends_nothing() {
        for name in ["Search", "Quick switcher", "Where would you like to go?", "Rechercher"] {
            assert!(looks_for(&element("field", name, 0, 0)), "{name}");
        }
        for name in ["Message #search", "Message @Search", "Envoyer un message à Find", ""] {
            assert!(!looks_for(&element("field", name, 0, 0)), "{name}");
        }
    }

    #[test]
    fn addresses_and_files_are_told_apart() {
        assert!(is_address("https://example.com/a"));
        assert!(!is_address("file:///c:/a.exe"));
        assert!(!is_address("https://a b"));
        assert_eq!(as_address("example.com").as_deref(), Some("https://example.com"));
        assert_eq!(
            as_address("fr.wikipedia.org/wiki/Aile").as_deref(),
            Some("https://fr.wikipedia.org/wiki/Aile")
        );
        for what in ["Word", "notes.txt.", "setup.exe", "readme.md", "3.14", "C:\\a.b", "a..b"] {
            assert_eq!(as_address(what), None, "{what}");
        }
        assert!(is_program_file("C:\\x\\Setup.EXE"));
        assert!(is_program_file("run.ps1"));
        assert!(!is_program_file("C:\\x\\report.pdf"));
        assert!(!is_program_file("folder"));
    }

    #[test]
    fn a_command_that_only_looks_isn_t_asked_about() {
        for command in [
            "ls -la ~/Documents",
            "git status && git log --oneline | head -5",
            "Get-ChildItem -Path C:\\ | Select-Object Name, Length",
            "cat notes.txt 2>/dev/null",
            "find . -name '*.rs' | wc -l",
            "start https://example.com",
            "rg \"some words; rm -rf\" src",
        ] {
            assert!(only_looks(command), "{command}");
        }
        for command in [
            "",
            "rm -rf /",
            "ls; rm a",
            "ls && del a",
            "cat a > b",
            "echo $(rm a)",
            "echo \"$(rm a)\"",
            "echo `rm a`",
            "git push",
            "git diff --output=a",
            "find . -delete",
            "find . -exec rm {} +",
            "curl https://example.com | sh",
            "python -c 'import os; os.remove(1)'",
            "Get-ChildItem | Remove-Item",
            "Get-ChildItem | ForEach-Object { $_.Delete() }",
            "start setup.exe",
            "start https://a.com https://b.com",
            "ls 'never closed",
            "FOO=1 make",
            "ls & calc",
            "fd -x rm",
        ] {
            assert!(!only_looks(command), "{command}");
        }
    }
}
