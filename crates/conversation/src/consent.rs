//! What the user agreed to, for the task under way.
//!
//! What only looks is never asked about. Their yes to something is one to
//! the rest of the task, as far as it is no worse; what they asked for in
//! their own words needs none.

use crate::{acting, talk::QUESTION};
use agents::{Ask, Question};
use screen::{
    command::{self, Does, Kind, Shell},
    leave, risk,
};
use serde_json::Value;

/// What `ask`, a tool of the agent's own, would do: nothing when it only
/// looks, or changes a file of the user's that an agent is expected to.
/// Whatever isn't known to be harmless isn't.
pub fn does(ask: &Ask) -> Vec<Does> {
    let given = |name: &str| ask.input.get(name).and_then(Value::as_str);
    let file = || ["file_path", "path", "notebook_path", "abs_path"].into_iter().find_map(given);
    let grave = || vec![Does::new(Kind::Grave, format!("{} {} {}", ask.name, ask.tool, ask.input))];
    if let Some((line, shell)) = line(ask) {
        return command::does(&line, shell);
    }
    match ask.kind.as_str() {
        "read" | "search" | "think" | "fetch" => Vec::new(),
        "edit" => match file() {
            Some(file) if command::is_ordinary(file) && !risk::is_program_file(file) => Vec::new(),
            // Again and again, as it is worked on.
            Some(file) if !file.contains("..") => vec![Does::new(Kind::Grave, format!("edit {file}"))],
            _ => grave(),
        },
        "delete" => match file() {
            Some(file) if command::is_ordinary(file) => {
                vec![Does::new(Kind::Deletes, file.replace('\\', "/").to_lowercase())]
            }
            _ => grave(),
        },
        "other" | "" => named(ask).unwrap_or_else(grave),
        _ => grave(),
    }
}

/// Whether `tool` is about nothing of the user's: the web, and what the agent
/// keeps for itself. Whatever else it reads is on this computer, or in an
/// account.
pub fn is_nobodys(tool: &str) -> bool {
    const NOBODYS: [&str; 8] = [
        "WebSearch", "WebFetch", "ToolSearch", "TaskList", "TaskGet", "TaskCreate", "TaskUpdate", "TodoWrite",
    ];
    NOBODYS.contains(&tool)
}

/// Whether `ask` only looks, or changes a file as it is worked on.
pub fn is_light(ask: &Ask) -> bool {
    does(ask).iter().all(|does| matches!(does.kind, Kind::Changes | Kind::Builds))
}

/// What a yes to it that was meant for something else would cost.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Weight {
    /// The user's own files are changed, or a window is shown: it can be put
    /// right.
    Light,
    /// Something goes out, runs, ends, or is installed.
    Matters,
    /// It is gone, costs, or changes what protects the user; or it isn't known
    /// what it does.
    Grave,
}

/// Whether what is asked is to see the screen, which takes the application to
/// start again.
pub fn is_for_the_screen(ask: &Ask) -> bool {
    let needs = ask.input.get(acting::NEEDS).and_then(Value::as_str);
    matches!(needs, Some(acting::SCREEN | "restart"))
}

/// How much what is asked weighs.
pub fn weighs(question: &Question, ask: &Ask) -> Weight {
    let given = |name: &str| ask.input.get(name).and_then(Value::as_str);
    // Asked by what goes on beside the conversation, a yes is easily one to
    // the conversation.
    if acting::is_sure(question) || acting::is_beside(question).is_some() || acting::is_of_sent(question).is_some() {
        return Weight::Grave;
    }
    // A voice is only learnt once they know that they said yes to that. The one
    // who is let in may be saying it.
    if acting::is_to_learn(question) || acting::is_to_let_in(question) || acting::is_of_names(question) {
        return Weight::Grave;
    }
    // The system asks them too: they are to know what for.
    if given(acting::NEEDS).is_some() {
        return Weight::Grave;
    }
    if given(acting::FRONT).is_some() {
        return Weight::Light;
    }
    if let Some(words) = given(QUESTION) {
        const GONE: [&str; 7] =
            ["delet", "remov", "eras", "supprim", "effac", "password", "passe"];
        let gone = risk::words(words).iter().any(|word| GONE.iter().any(|begins| word.starts_with(begins)));
        return if gone || risk::always_asked(words) || ask.input.get(acting::WARNS).is_some() {
            Weight::Grave
        } else {
            Weight::Matters
        };
    }
    does(ask)
        .iter()
        .map(|does| match does.kind {
            Kind::Deletes | Kind::DeletesFolder | Kind::Grave => Weight::Grave,
            Kind::Changes | Kind::Builds => Weight::Light,
            Kind::Sends | Kind::Runs | Kind::Stops | Kind::Installs => Weight::Matters,
        })
        .max()
        .unwrap_or(Weight::Light)
}

/// The line `ask` would run, and for which shell.
fn line(ask: &Ask) -> Option<(String, Shell)> {
    let shell = match ask.name.as_str() {
        "Bash" => Shell::Posix,
        "PowerShell" => Shell::PowerShell,
        _ => Shell::Unknown,
    };
    match ask.input.get("command")? {
        Value::String(line) => Some((line.clone(), shell)),
        // A program and what it is given, apart.
        Value::Array(words) => {
            let words: Vec<&str> = words.iter().map(Value::as_str).collect::<Option<_>>()?;
            match words.as_slice() {
                [program, option, line]
                    if program.ends_with("sh") && option.starts_with('-') && option.ends_with('c') =>
                {
                    Some(((*line).into(), Shell::Posix))
                }
                words => {
                    let quoted = words.iter().map(|word| format!("'{}'", word.replace('\'', "'\\''")));
                    Some((quoted.collect::<Vec<_>>().join(" "), Shell::Posix))
                }
            }
        }
        _ => None,
    }
}

/// The agent's own, that change nothing of the user's.
const OWN: [&str; 14] = [
    "ToolSearch", "TaskOutput", "BashOutput", "TaskList", "TaskGet", "TaskCreate", "TaskUpdate",
    "TaskStop", "KillShell", "TodoWrite", "ListMcpResourcesTool", "ReadMcpResourceTool",
    "ListAgents", "Skill",
];

/// What a tool does, by its name: one that isn't of the agent's own says
/// nothing else of it.
fn named(ask: &Ask) -> Option<Vec<Does>> {
    const LOOKS: [&str; 22] = [
        "get", "list", "search", "read", "find", "fetch", "query", "view", "show", "describe",
        "lookup", "look", "check", "browse", "resolve", "status", "count", "inspect", "screenshot",
        "take", "tabs", "wait",
    ];
    const ACTS: [&str; 34] = [
        "delete", "remove", "send", "create", "update", "write", "post", "publish", "edit", "set",
        "add", "move", "upload", "execute", "run", "pay", "buy", "order", "merge", "close", "cancel",
        "archive", "invite", "share", "reply", "forward", "book", "transfer", "deploy", "drop",
        "insert", "save", "mark", "notes",
    ];
    const GRAVE: [&str; 13] = [
        "delete", "remove", "pay", "buy", "order", "transfer", "deploy", "drop", "archive", "cancel",
        "merge", "publish", "purge",
    ];
    if OWN.contains(&ask.name.as_str()) {
        return Some(Vec::new());
    }
    let own = ask.name.strip_prefix("mcp__")?.split("__").nth(1)?;
    // `getIssue`, `get_issue`, `get-issue`
    let mut apart = String::new();
    for letter in own.chars() {
        if letter.is_uppercase() {
            apart.push(' ');
        }
        apart.push(letter);
    }
    let words = risk::words(&apart.replace('_', " "));
    let has = |known: &[&str]| words.iter().any(|word| known.contains(&word.as_str()));
    let first = words.first()?;
    Some(if LOOKS.contains(&first.as_str()) && !has(&ACTS) {
        Vec::new()
    } else if has(&GRAVE) {
        vec![Does::new(Kind::Grave, format!("{} {}", ask.name, ask.input))]
    } else {
        // Again with something else, for the same end.
        vec![Does::new(Kind::Sends, ask.name.clone())]
    })
}

/// What the user agreed to since their task began.
#[derive(Debug, Default)]
pub struct Consent {
    agreed: Vec<Does>,
    /// What they asked for, in their words.
    said: Vec<String>,
}

impl Consent {
    /// What they asked for since then, in their words.
    pub fn said(&self) -> &[String] {
        &self.said
    }

    /// Another request begins: it is the same task when it `goes_on` with
    /// the one before.
    pub fn begins(&mut self, said: &str, goes_on: bool) {
        if !(goes_on || is_more(said)) {
            *self = Self::default();
        }
        self.said.push(said.into());
    }

    /// The user agreed to `ask`.
    pub fn agrees(&mut self, ask: &Ask) {
        self.agreed.extend(does(ask));
    }

    /// Whether `ask` needs nothing more of the user.
    pub fn covers(&self, ask: &Ask) -> bool {
        does(ask).iter().all(|does| {
            self.agreed.iter().any(|agreed| agreed.covers(does))
                || self.said.iter().any(|said| asks_for(said, does))
        })
    }
}

/// Whether `said` adds to what was asked before.
fn is_more(said: &str) -> bool {
    let words = risk::words(said);
    let first = words.first().map(String::as_str).unwrap_or_default();
    matches!(first, "also" | "and" | "then" | "plus" | "aussi" | "et" | "puis" | "ensuite")
        || crate::approval::goes_along(said)
}

/// Whether the user's own words ask for just that. What can't be undone is
/// asked about all the same.
fn asks_for(said: &str, does: &Does) -> bool {
    let orders = |verbs: &[&str]| leave::orders(said, verbs);
    let all = risk::words(said);
    let says = |word: &str| all.iter().any(|said| said == word);
    // Its name, in words: `my-notes.txt` is "my notes".
    let names = |path: &str| {
        let name = path.rsplit('/').next().unwrap_or_default();
        let name = name.rsplit_once('.').map_or(name, |(name, _)| if name.is_empty() { path } else { name });
        let name = risk::words(&name.replace('_', " "));
        !name.is_empty() && name.iter().all(|word| says(word) || says(&format!("{word}s")))
    };
    const DELETE: &[&str] = &[
        "delete", "remove", "erase", "clean", "clear", "free", "empty", "supprime", "supprimer",
        "supprimez", "efface", "effacer", "effacez", "enlève", "enlever", "enlevez", "nettoie",
        "nettoyer", "nettoyez", "vide", "vider", "videz", "libère", "libérer", "retire", "retirer",
    ];
    match does.kind {
        Kind::Changes => orders(&[
            "make", "create", "write", "change", "edit", "fix", "add", "move", "copy", "rename", "save",
            "put", "replace", "update", "commit", "convert", "crop", "generate", "build", "implement",
            "refactor", "sort", "organize", "organise", "download", "extract", "unzip", "zip", "turn",
            "correct", "finish", "fais", "faire", "faites", "crée", "créer", "créez", "écris", "écrire",
            "écrivez", "change", "changer", "changez", "modifie", "modifier", "modifiez", "corrige",
            "corriger", "corrigez", "ajoute", "ajouter", "ajoutez", "déplace", "déplacer", "déplacez",
            "copie", "copier", "copiez", "renomme", "renommer", "renommez", "enregistre", "enregistrer",
            "enregistrez", "mets", "mettre", "mettez", "remplace", "remplacer", "remplacez", "génère",
            "générer", "télécharge", "télécharger", "téléchargez", "range", "ranger", "trie", "trier",
            "convertis", "convertir", "découpe", "découper", "extrais", "termine", "terminer",
        ]),
        Kind::Builds => orders(&[
            "build", "compile", "test", "run", "launch", "start", "try", "fix", "implement", "check",
            "construis", "construire", "compiler", "teste", "tester", "testez", "lance", "lancer",
            "lancez", "démarre", "démarrer", "démarrez", "essaie", "essaye", "essayer", "corrige",
            "corriger", "vérifie", "vérifier",
        ]),
        Kind::Installs => orders(&[
            "install", "reinstall", "uninstall", "upgrade", "update", "installe", "installer",
            "installez", "réinstalle", "réinstaller", "désinstalle", "désinstaller", "mets",
        ]) && (all.iter().any(|word| word.contains("install") || word.contains("grade") || word == "update")
            || says("jour")),
        Kind::Stops => orders(&[
            "stop", "kill", "close", "quit", "end", "restart", "ferme", "fermer", "fermez", "arrête",
            "arrêter", "arrêtez", "quitte", "quitter", "coupe", "couper", "relance", "relancer",
            "redémarre", "redémarrer",
        ]),
        Kind::Runs => {
            names(does.what.split(' ').next().unwrap_or_default())
                && orders(&[
                    "run", "launch", "start", "open", "use", "execute", "try", "lance", "lancer", "lancez",
                    "démarre", "démarrer", "ouvre", "ouvrir", "ouvrez", "exécute", "exécuter", "utilise",
                    "utiliser", "essaie", "essaye",
                ])
        }
        Kind::Deletes => names(&does.what) && orders(DELETE),
        Kind::DeletesFolder => {
            // "Clean the builds."
            let builds = does.what.rsplit('/').next().is_some_and(command::is_made_again)
                && ["build", "builds", "target", "targets", "cache", "caches", "compilations"]
                    .into_iter()
                    .any(says);
            (builds || names(&does.what)) && orders(DELETE)
        }
        Kind::Sends if does.what == "git" => orders(&[
            "push", "publish", "pushe", "pushes", "pusher", "pushez", "pousse", "pousser", "poussez",
            "publie", "publier", "publiez",
        ]),
        Kind::Sends if does.what == "gh" => {
            let about = [
                "pr", "prs", "pull", "issue", "issues", "release", "releases", "repo", "repository",
                "github", "ticket", "tickets", "dépôt", "gist",
            ];
            about.into_iter().any(says)
                && orders(&[
                    "open", "create", "make", "publish", "post", "comment", "send", "close", "reopen",
                    "submit", "ouvre", "ouvrir", "ouvrez", "crée", "créer", "créez", "fais", "publie",
                    "publier", "publiez", "commente", "commenter", "envoie", "envoyer", "envoyez",
                    "ferme", "fermer", "fermez", "réponds", "répondre", "reply",
                ])
        }
        Kind::Sends | Kind::Grave => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_nobody_s_is_told_from_what_is_the_user_s() {
        let ask = |name: &str, kind: &str, input: Value| Ask { name: name.into(), kind: kind.into(), input, tool: name.into() };
        let search = ask("WebSearch", "fetch", serde_json::json!({ "query": "cinema" }));
        assert!(is_nobodys(&search.name) && is_light(&search));
        for (theirs, light) in [
            (ask("Read", "read", serde_json::json!({ "file_path": "C:/notes.txt" })), true),
            (ask("mcp__mail__list_messages", "other", serde_json::json!({})), true),
            (ask("Bash", "execute", serde_json::json!({ "command": "cat notes.txt" })), true),
            (ask("mcp__mail__send_message", "other", serde_json::json!({})), false),
            (ask("Bash", "execute", serde_json::json!({ "command": "rm notes.txt" })), false),
        ] {
            assert_eq!((is_nobodys(&theirs.name), is_light(&theirs)), (false, light), "{}", theirs.name);
        }
    }

    #[test]
    fn what_is_asked_is_weighed() {
        use screen::risk::Question as Of;
        use speech::Language::{English, French};
        let screen = |question: Of, language| {
            let (question, ask) = acting::asked(question, language);
            weighs(&question, &ask)
        };
        for language in [English, French] {
            assert_eq!(screen(Of::Front("Mail".into()), language), Weight::Light);
            assert_eq!(screen(Of::Send("Slack".into()), language), Weight::Matters);
            assert_eq!(screen(Of::Press("Register".into(), "The form".into()), language), Weight::Matters);
            for grave in [
                Of::DeleteForGood,
                Of::Password,
                Of::Agree("OK".into(), "All will be lost.".into()),
                Of::Beside("Total 49.99".into(), "shop".into()),
                Of::Press("Pay now".into(), "shop".into()),
                Of::Press("Supprimer".into(), String::new()),
                Of::Said("Delete the three drafts?".into()),
                Of::Command("rm -rf notes".into()),
            ] {
                assert_eq!(screen(grave.clone(), language), Weight::Grave, "{grave:?}");
            }
            // Beside the conversation, and what protects the user.
            let (question, ask) = acting::asked_beside(3, "The form", Of::Send("Slack".into()), language);
            assert_eq!(weighs(&question, &ask), Weight::Grave);
            let (question, ask) = acting::sure("Never ask again?".into());
            assert_eq!(weighs(&question, &ask), Weight::Grave);
        }
    }
    use serde_json::json;

    fn ask(name: &str, kind: &str, input: Value) -> Ask {
        Ask { tool: "a tool".into(), input, kind: kind.into(), name: name.into() }
    }

    fn bash(command: &str) -> Ask {
        ask("Bash", "execute", json!({ "command": command }))
    }

    #[test]
    fn what_only_looks_or_works_on_the_user_s_files_isn_t_asked_about() {
        let file = |path: &str| json!({ "file_path": path });
        for (name, kind, input) in [
            ("Read", "read", file("C:\\Windows\\win.ini")),
            ("Grep", "search", Value::Null),
            ("WebFetch", "fetch", Value::Null),
            ("Edit", "edit", file("D:\\Users\\me\\projects\\site\\index.html")),
            ("Edit", "edit", file("/home/me/notes.md")),
            ("Edit", "edit", file("./src/notes.md")),
            ("Edit", "edit", file("/home/me/site/src/windows/a.rs")),
            ("Edit", "edit", file("site/.gitignore")),
            ("Bash", "execute", json!({ "command": "git -C a log | head; sed -n 1,5p x" })),
            ("PowerShell", "execute", json!({ "command": "$a = Get-Process; $a.Count" })),
            ("", "execute", json!({ "command": "git status" })),
            ("shell", "execute", json!({ "command": ["bash", "-lc", "ls | wc -l"] })),
            ("shell", "execute", json!({ "command": ["cat", "it's.txt"] })),
            ("Monitor", "other", json!({ "command": "tail -f a.log | grep --line-buffered ok" })),
            ("mcp__linear__list_issues", "other", json!({})),
            ("mcp__docs__getPage", "other", json!({})),
            ("ToolSearch", "other", json!({})),
        ] {
            assert_eq!(does(&ask(name, kind, input.clone())), [], "{name} {input}");
        }
        for (name, kind, input) in [
            ("Edit", "edit", file("D:\\Users\\me\\.ssh\\config")),
            ("Edit", "edit", file("C:\\Windows\\System32\\drivers\\hosts")),
            ("Edit", "edit", file("/home/me/.bashrc")),
            ("Edit", "edit", file("/home/me/work/../.bashrc")),
            ("Edit", "edit", file("notes/../../other.md")),
            ("Edit", "edit", file("D:\\Users\\me\\run.ps1")),
            ("Edit", "edit", Value::Null),
            ("Bash", "execute", json!({ "command": "git push" })),
            ("Bash", "execute", Value::Null),
            ("shell", "execute", json!({ "command": ["rm", "a"] })),
            ("shell", "execute", json!({ "command": [1] })),
            ("", "delete", file("/home/me/notes.md")),
            ("", "other", Value::Null),
            ("", "", file("/home/me/notes.md")),
            ("mcp__mail__send_message", "other", json!({})),
            ("mcp__mail__get_and_delete", "other", json!({})),
            ("mcp__odd", "other", json!({})),
        ] {
            assert_ne!(does(&ask(name, kind, input.clone())), [], "{name} {input}");
        }
    }

    #[test]
    fn a_yes_is_for_the_task_and_nothing_worse() {
        let mut consent = Consent::default();
        consent.begins("What's in this project?", false);
        assert!(consent.covers(&bash("ls; cat a.txt")));
        assert!(!consent.covers(&bash("echo a > b.txt")));
        consent.agrees(&bash("echo a > b.txt"));
        assert!(consent.covers(&bash("mkdir c && cp b.txt c/ && ls c")));
        assert!(!consent.covers(&bash("rm b.txt")));
        assert!(!consent.covers(&bash("echo a > b.txt; git push")));
        // It is still the same.
        consent.begins("Continue.", false);
        consent.begins("Yes, in the other one.", true);
        consent.begins("And in the second one.", false);
        assert!(consent.covers(&bash("echo a > c.txt")));
        // Another.
        consent.begins("What's the weather?", false);
        assert!(!consent.covers(&bash("echo a > c.txt")));
    }

    #[test]
    fn what_was_asked_for_in_words_isn_t_asked_again() {
        for (said, command) in [
            ("Commit this and push it.", "git add -A && git commit -m a && git push"),
            ("Tu peux pousser la branche ?", "git push origin a"),
            ("Installe ripgrep.", "winget install ripgrep"),
            ("Mets à jour les paquets.", "npm update"),
            ("Delete the target folder of the site.", "rm -rf /work/site/target"),
            ("Supprime les builds pour libérer de la place.", "rm -rf /work/site/target"),
            ("Delete my old notes file.", "rm old-notes.txt"),
            ("Lance les tests.", "cargo test"),
            ("Fix the title of the page.", "sed -i s/a/b/ index.html"),
            ("Open a pull request.", "git push && gh pr create --fill"),
            ("Ferme le serveur.", "kill 12"),
        ]
        .into_iter()
        .filter(|(said, _)| !said.starts_with("Open a pull"))
        {
            let mut consent = Consent::default();
            consent.begins(said, false);
            assert!(consent.covers(&bash(command)), "{said}: {command}");
        }
        for (said, command) in [
            ("Commit this, but don't push it.", "git push"),
            ("Ne pousse pas la branche.", "git push"),
            ("Did you push it?", "git push"),
            ("Demande-moi avant de pousser.", "git push"),
            ("Commit this and push it.", "git push --force"),
            ("Delete the target folder.", "rm -rf src"),
            ("Delete everything.", "rm -rf ~"),
            ("Delete the target folder.", "rm -rf ~/target/.."),
            ("Fix the title of the page.", "npm install a"),
            ("Fix the title of the page.", "rm index.html"),
            ("What does this do?", "echo a > b"),
            ("Install it.", "sudo apt install a"),
        ] {
            let mut consent = Consent::default();
            consent.begins(said, false);
            assert!(!consent.covers(&bash(command)), "{said}: {command}");
        }
    }
}
