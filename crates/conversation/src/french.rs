//! The messages of the agents and of the downloads, in French.
//!
//! They are written in English where they arise; here each is known by its
//! shape, `{}` for what changes.

use speech::Language;

const FRENCH: [(&str, &str); 38] = [
    ("{} couldn't answer.", "{} n'a pas pu répondre."),
    ("{} couldn't answer: {}", "{} n'a pas pu répondre : {}"),
    ("{} couldn't start: {}", "{} n'a pas pu démarrer : {}"),
    ("{} reached your usage limit.", "{} a atteint votre limite d'utilisation."),
    ("{} reached your usage limit: {}", "{} a atteint votre limite d'utilisation : {}"),
    (
        "{} speaks another version of the Agent Client Protocol. Update it, or this application.",
        "{} parle une autre version de l'Agent Client Protocol. Mettez-le à jour, ou cette application.",
    ),
    ("{} didn't start a conversation.", "{} n'a pas commencé de conversation."),
    ("{} reached its limit and stopped.", "{} a atteint sa limite et s'est arrêté."),
    ("{} took too many steps and stopped.", "{} a fait trop d'étapes et s'est arrêté."),
    ("{} declined to answer this.", "{} a refusé de répondre à cela."),
    ("{} isn't signed in. Sign in, then try again.", "{} n'est pas connecté. Connectez-vous, puis réessayez."),
    (
        "{} isn't signed in. Run `{}` in a terminal, then try again.",
        "{} n'est pas connecté. Lancez `{}` dans un terminal, puis réessayez.",
    ),
    ("{} couldn't be started: {}", "{} n'a pas pu être lancé : {}"),
    (
        "This agent needs Node.js. Install it from https://nodejs.org, then try again.",
        "Cet agent a besoin de Node.js. Installez-le depuis https://nodejs.org, puis réessayez.",
    ),
    ("{} couldn't be removed.", "{} n'a pas pu être supprimé."),
    ("{} can't be installed on this computer.", "{} ne peut pas être installé sur cet ordinateur."),
    (
        "The download of {} isn't the one the list of agents names, so it wasn't installed.",
        "Le téléchargement de {} n'est pas celui que la liste des agents annonce : il n'a pas été installé.",
    ),
    (
        "The download of {} doesn't hold its program.",
        "Le téléchargement de {} ne contient pas son programme.",
    ),
    ("npm couldn't install {}: {}", "npm n'a pas pu installer {} : {}"),
    ("npm couldn't install {}.", "npm n'a pas pu installer {}."),
    ("npm installed {} without its program.", "npm a installé {} sans son programme."),
    ("{} couldn't be installed.", "{} n'a pas pu être installé."),
    (
        "The agent couldn't be saved on this computer.",
        "L'agent n'a pas pu être enregistré sur cet ordinateur.",
    ),
    ("The download couldn't be unpacked.", "Le téléchargement n'a pas pu être décompressé."),
    (
        "The download holds a file that would be put outside its folder, so it wasn't installed.",
        "Le téléchargement contient un fichier qui sortirait de son dossier : il n'a pas été installé.",
    ),
    (
        "The download unpacks to more than an agent can be.",
        "Le téléchargement est plus gros, décompressé, que ne peut l'être un agent.",
    ),
    (
        "The download isn't an archive that can be unpacked.",
        "Le téléchargement n'est pas une archive qui peut être décompressée.",
    ),
    (
        "The download didn't finish. Check your connection.",
        "Le téléchargement ne s'est pas terminé. Vérifiez votre connexion.",
    ),
    (
        "The download is larger than it can be.",
        "Le téléchargement est plus gros qu'il ne peut l'être.",
    ),
    (
        "The download failed: the server answered {}.",
        "Le téléchargement a échoué : le serveur a répondu {}.",
    ),
    (
        "The model couldn't be saved on this computer.",
        "Le modèle n'a pas pu être enregistré sur cet ordinateur.",
    ),
    (
        "The download isn't the one expected, so it wasn't kept.",
        "Le téléchargement n'est pas celui attendu : il n'a pas été gardé.",
    ),
    (
        "The graphics card couldn't speak.",
        "La carte graphique n'a pas pu parler.",
    ),
    ("{} stopped.", "{} s'est arrêté."),
    ("{} isn't set up yet.", "{} n'est pas encore prêt."),
    ("{} isn't in the list of agents.", "{} n'est pas dans la liste des agents."),
    (
        "{} can't be installed from the list of agents.",
        "{} ne peut pas être installé depuis la liste des agents.",
    ),
    ("The list of agents couldn't be read.", "La liste des agents n'a pas pu être lue."),
];

/// What the programs report when nothing answers them, as they write it.
const UNREACHED: [&str; 12] = [
    "ENOTFOUND",
    "EAI_AGAIN",
    "ECONNREFUSED",
    "ECONNRESET",
    "ETIMEDOUT",
    "ENETUNREACH",
    "EHOSTUNREACH",
    "UND_ERR_CONNECT_TIMEOUT",
    "getaddrinfo",
    "fetch failed",
    "Connection error",
    "Unable to connect",
];

/// What a program `reported` in its own words, after what went wrong: those
/// are for who made it, and in English.
fn told_of(reported: &str, language: Language) -> String {
    if UNREACHED.iter().any(|sign| reported.contains(sign)) {
        language
            .pick(
                "its service can't be reached. Check your connection.",
                "son service est injoignable. Vérifiez votre connexion.",
            )
            .into()
    } else {
        language.pick(reported.to_string(), format!("« {reported} »"))
    }
}

/// `text`, a message in English, in the `language` of the user. One that
/// isn't known is left as it is.
pub fn told_in(language: Language, text: &str) -> String {
    // The one that says the most of it by itself: "npm couldn't install" is
    // no agent that couldn't.
    FRENCH
        .iter()
        .filter_map(|(english, french)| Some((english, french, holes(english, text)?)))
        .max_by_key(|(english, ..)| english.len())
        .map_or_else(
            || text.to_string(),
            |(english, french, mut holes)| {
                let reported = english.ends_with(": {}").then(|| holes.pop()).flatten();
                let reported = reported.map(|reported| told_of(reported, language));
                let mut holes = holes.into_iter().chain(reported.as_deref());
                let mut parts = language.pick(english, french).split("{}");
                let first = parts.next().unwrap_or_default().to_string();
                parts.fold(first, |told, part| {
                    told + holes.next().unwrap_or_default() + part
                })
            },
        )
}

/// What stands for each `{}` of `shape` in `text`, when it has its shape.
fn holes<'a>(shape: &str, text: &'a str) -> Option<Vec<&'a str>> {
    let mut parts = shape.split("{}");
    let mut left = text.strip_prefix(parts.next()?)?;
    let mut holes = Vec::new();
    let parts: Vec<&str> = parts.collect();
    for (at, part) in parts.iter().enumerate() {
        let to = if at + 1 == parts.len() {
            left.strip_suffix(part)?.len()
        } else {
            left.find(part)?
        };
        holes.push(&left[..to]);
        left = &left[to + part.len()..];
    }
    left.is_empty().then_some(holes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_is_told_in_french_with_what_it_is_about() {
        let french = |text| told_in(Language::French, text);
        assert_eq!(
            french("Claude couldn't answer: it broke: badly"),
            "Claude n'a pas pu répondre : « it broke: badly »"
        );
        assert_eq!(french("npm couldn't install Claude."), "npm n'a pas pu installer Claude.");
        assert_eq!(
            french("Codex isn't signed in. Run `codex login` in a terminal, then try again."),
            "Codex n'est pas connecté. Lancez `codex login` dans un terminal, puis réessayez."
        );
        assert_eq!(french("Anything else."), "Anything else.");
        assert_eq!(told_in(Language::English, "Claude stopped."), "Claude stopped.");
    }

    #[test]
    fn that_nothing_answers_is_said_plainly() {
        let raw = "Claude couldn't answer: Internal error: getaddrinfo ENOTFOUND api.anthropic.com";
        assert_eq!(
            told_in(Language::English, raw),
            "Claude couldn't answer: its service can't be reached. Check your connection."
        );
        assert_eq!(
            told_in(Language::French, raw),
            "Claude n'a pas pu répondre : son service est injoignable. Vérifiez votre connexion."
        );
        let other = "npm couldn't install Codex: no space left";
        assert_eq!(told_in(Language::English, other), other);
    }

    /// One changed where it arises would be told in English again.
    #[test]
    fn each_message_known_is_one_that_arises() {
        let sources = [
            include_str!("../../agents/src/acp.rs"),
            include_str!("../../agents/src/install.rs"),
            include_str!("../../agents/src/lib.rs"),
            include_str!("../../agents/src/registry.rs"),
            include_str!("../../speech/src/models.rs"),
            include_str!("../../speech/src/voices/natural.rs"),
            include_str!("engine.rs"),
        ]
        .concat();
        // `{name}` as `{}`.
        let mut plain = String::new();
        let mut inside = false;
        for c in sources.chars() {
            match c {
                '{' => {
                    inside = true;
                    plain.push('{');
                }
                '}' => {
                    inside = false;
                    plain.push('}');
                }
                _ if inside && (c.is_alphanumeric() || c == '_') => {}
                _ => {
                    inside = false;
                    plain.push(c);
                }
            }
        }
        for (english, french) in FRENCH {
            assert!(plain.contains(english), "{english}");
            assert_eq!(english.matches("{}").count(), french.matches("{}").count());
        }
    }
}
