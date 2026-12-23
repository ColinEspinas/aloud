//! Where a step is done: the same keys send a message in one program, run a
//! command in another, and start a line in a third.

use super::{looks_for, words};
use crate::machine::{Chord, Element, Key, Modifier};

/// The window in front: the program it is of, and its title.
#[derive(Clone, Copy, Debug, Default)]
pub struct Place<'a> {
    pub program: &'a str,
    pub title: &'a str,
}

impl Place<'_> {
    fn is(self, programs: &[&str]) -> bool {
        programs.contains(&words(self.program).join(" ").as_str())
    }

    fn is_titled(self, titles: &[&str]) -> bool {
        let title = format!(" {} ", words(self.title).join(" "));
        titles.iter().any(|known| title.contains(&format!(" {known} ")))
    }
}

/// The programs where what is written is run.
const TERMINALS: &[&str] = &[
    "windowsterminal", "windowsterminalpreview", "cmd", "powershell", "pwsh", "pwsh preview",
    "powershell ise", "conhost", "openconsole", "bash", "zsh", "fish", "nu", "wsl", "wslhost",
    "ubuntu", "debian", "mintty", "git bash", "alacritty", "wezterm", "wezterm gui", "warp",
    "kitty", "hyper", "terminal", "windows terminal", "iterm2", "iterm", "ghostty", "tabby", "rio",
    "wave", "conemu", "conemu64", "conemuc64", "cmder", "mobaxterm", "putty", "kitty portable",
    "securecrt", "xshell", "termius", "fluentterminal app", "extraterm", "contour", "herdr",
    "herdr app",
];
/// Those with terminals among other things: what has the keyboard tells.
const EDITORS: &[&str] = &[
    "code", "code insiders", "visual studio code", "visual studio code insiders", "vscodium",
    "codium", "cursor", "windsurf", "trae", "kiro", "positron", "antigravity", "void", "zed",
    "zed editor", "idea", "idea64", "intellij idea", "intellij idea ce", "pycharm", "pycharm64",
    "webstorm", "webstorm64", "rustrover", "rustrover64", "goland", "goland64", "clion", "clion64",
    "phpstorm", "phpstorm64", "rubymine", "rubymine64", "rider", "rider64", "datagrip", "datagrip64",
    "android studio", "studio64", "fleet", "devenv", "visual studio", "eclipse", "nova", "emacs",
    "orca", "claude", "docker desktop",
];
const OFFICE: &[&str] = &[
    "winword", "excel", "powerpnt", "onenote", "microsoft word", "microsoft excel",
    "microsoft powerpoint", "microsoft onenote", "soffice", "soffice bin", "scalc", "swriter",
    "simpress", "libreoffice", "numbers", "pages", "keynote", "wps", "et", "wpp",
];
const FILES: &[&str] = &["explorer", "finder", "doublecmd", "totalcmd", "totalcmd64", "files"];
const BROWSERS: &[&str] = &[
    "chrome", "google chrome", "msedge", "microsoft edge", "firefox", "safari", "brave",
    "brave browser", "opera", "vivaldi", "arc", "chromium", "zen", "dia", "comet", "librewolf",
    "waterfox", "opera gx", "duckduckgo", "orion", "browser",
];
/// Where Enter sends what is written.
const CHATS: &[&str] = &[
    "slack", "discord", "discordptb", "discordcanary", "discord ptb", "discord canary", "vesktop",
    "whatsapp", "whatsapp root", "whatsapp business", "telegram", "telegram desktop", "teams",
    "ms teams", "msteams", "microsoft teams", "microsoft teams classic", "signal", "messenger",
    "messages", "skype", "skype for business", "lync", "element", "wechat", "weixin", "line",
    "mattermost", "zoom", "zoom us", "zoom workplace", "viber", "beeper", "instagram",
    "rocket chat", "zulip", "google chat", "webex", "ciscocollabhost", "kakaotalk", "qq", "threema",
    "session", "wire", "feishu", "lark", "dingtalk", "texts", "franz", "ferdium", "rambox",
    "snapchat", "groupme",
];
/// The same, open in a browser.
const CHATS_ON_THE_WEB: &[&str] = &[
    "whatsapp", "messenger", "discord", "slack", "telegram", "telegram web", "microsoft teams",
    "google chat", "instagram", "linkedin", "mattermost", "rocket chat", "zulip", "element",
    "google messages", "google voice", "wechat", "skype", "snapchat", "reddit chat", "twitch",
    "bluesky", "intercom", "zoom", "webex", "beeper",
];
/// Where what is written goes to a program, and to no one.
const ASSISTANTS: &[&str] = &[
    "chatgpt", "claude", "gemini", "copilot", "perplexity", "le chat", "mistral", "deepseek",
    "grok", "ai", "assistant",
];
/// Where a song or a film starts again.
const PLAYERS: &[&str] = &[
    "spotify", "vlc", "itunes", "music", "apple music", "applemusic", "tidal", "deezer",
    "amazon music", "foobar2000", "wmplayer", "windows media player", "media player",
    "microsoft media player", "tv", "podcasts", "quicktime player", "plex", "netflix", "musicbee",
    "aimp", "winamp", "mpv", "iina", "youtube music", "soundcloud", "audible", "pocket casts",
];
const PLAYED_ON_THE_WEB: &[&str] = &[
    "spotify", "youtube", "youtube music", "deezer", "soundcloud", "netflix", "apple music",
    "tidal", "prime video", "disney", "twitch", "arte", "plex",
];
const MAILS: &[&str] = &["outlook", "olk", "hxoutlook", "microsoft outlook", "mail", "thunderbird"];
/// Where Control and Enter only write, fill or run what is there.
const WRITES: &[&str] = &["obsidian", "notion", "notepad", "notepad++", "sublime text", "evernote", "bear", "notes"];

/// Where a page is only drawn, and an amount is one among others of a table:
/// the program, or what the title of its page says.
const DRAWS: &[&str] = &[
    "figma", "canva", "penpot", "sketch", "photoshop", "illustrator", "affinity designer", "gimp",
    "inkscape", "miro", "excalidraw", "whimsical", "framer", "blender", "google sheets",
    "google docs", "google slides", "excel", "powerpoint", "airtable", "tableau", "power bi",
    "grafana", "tradingview",
];

/// Whether what is written there is what the user makes, and nothing that a
/// press there does.
pub fn only_draws(place: Place) -> bool {
    [OFFICE, TERMINALS, EDITORS, DRAWS].iter().any(|known| place.is(known)) || place.is_titled(DRAWS)
}

/// The programs where what is written is run.
pub fn is_terminal(program: &str) -> bool {
    Place { program, title: "" }.is(TERMINALS)
}

/// Whether what is written with the keyboard there is run by a shell.
pub fn runs_what_is_written(place: Place, focused: Option<&Element>) -> bool {
    if place.is(TERMINALS) {
        // What is looked for among what it wrote isn't run.
        return !focused.is_some_and(|focused| focused.role == "field" && looks_for(focused));
    }
    focused.is_some_and(is_a_terminal)
}

/// Whether `element` is the terminal of an editor, or of a page, which says
/// so: "Terminal 1, pwsh".
fn is_a_terminal(element: &Element) -> bool {
    let name = words(&element.name);
    matches!(element.role, "field" | "document" | "text" | "control" | "part")
        && name.first().is_some_and(|first| {
            ["terminal", "xterm", "konsole", "ターミナル", "终端", "терминал", "terminale"]
                .contains(&first.as_str())
        })
        && name.len() <= 24
}

/// Whether nothing tells if it is a terminal, where there may be one: only
/// what is plainly a command is taken for one.
pub fn may_run(place: Place, focused: Option<&Element>) -> bool {
    place.is(EDITORS) && focused.is_none_or(|focused| words(&focused.name).is_empty())
}

/// Whether it is the box that runs what is written in it, or the address of
/// a folder, which does too.
pub fn is_run_box(place: Place, focused: Option<&Element>) -> bool {
    let named = |known: &[&str]| {
        focused.is_some_and(|focused| {
            matches!(focused.role, "field" | "list box")
                && words(&focused.name).first().is_some_and(|name| known.contains(&name.as_str()))
        })
    };
    place.is(&["explorer"])
        && (named(&["open", "ouvrir", "öffnen", "abrir", "apri", "openen", "address", "adresse"])
            || ["run", "exécuter", "ausführen", "ejecutar", "esegui", "executar", "uitvoeren"]
                .contains(&words(place.title).join(" ").as_str()))
}

pub fn is_office(program: &str) -> bool {
    Place { program, title: "" }.is(OFFICE)
}

/// Whether songs or films are played there.
pub fn plays(place: Place) -> bool {
    place.is(PLAYERS) || place.is(BROWSERS) && place.is_titled(PLAYED_ON_THE_WEB)
}

/// Whether Enter sends what is written there.
pub fn sends_with_enter(place: Place, focused: Option<&Element>) -> bool {
    // Someone or something looked for by its name, or what is said to a
    // program.
    if focused.is_some_and(|focused| looks_for(focused) || is_for_an_assistant(focused)) {
        return false;
    }
    if place.is(CHATS) {
        return true;
    }
    let Some(focused) = focused.filter(|focused| {
        matches!(focused.role, "field" | "document" | "control" | "part" | "text")
    }) else {
        return false;
    };
    let name = format!("{} ", words(&focused.name).join(" "));
    let begins = |known: &[&str]| known.iter().any(|known| name.starts_with(&format!("{known} ")));
    // A mail, and the form of a site, have several lines.
    if place.is(BROWSERS) && place.is_titled(CHATS_ON_THE_WEB) {
        return begins(ASKS_FOR_A_MESSAGE)
            || begins(&[
                "message", "messages", "aa", "reply", "nachricht", "mensaje", "messaggio",
                "mensagem", "bericht", "сообщение", "répondre",
            ]);
    }
    !place.is(MAILS) && begins(ASKS_FOR_A_MESSAGE)
}

/// How the field of a conversation is called, and that of a letter isn't.
const ASKS_FOR_A_MESSAGE: &[&str] = &[
    "type a message", "type your message", "type a new message", "type message", "send a message",
    "send message", "write a message", "write message", "enter a message", "enter message",
    "text message", "imessage", "send a chat", "send a text", "message to", "tapez un message",
    "tapez votre message", "saisissez un message", "saisir un message", "entrez un message",
    "écrivez un message", "écrire un message", "écris un message", "envoyer un message",
    "envoyez un message", "rédigez un message", "nachricht schreiben", "schreib eine nachricht",
    "nachricht senden", "escribe un mensaje", "enviar un mensaje", "enviar mensaje",
    "scrivi un messaggio", "digite uma mensagem", "enviar mensagem", "typ een bericht",
    "введите сообщение", "напишите сообщение", "write a comment", "add a comment",
    "écrire un commentaire", "écrivez un commentaire", "ajouter un commentaire",
];

fn is_for_an_assistant(element: &Element) -> bool {
    words(&element.name).iter().any(|word| ASSISTANTS.contains(&word.as_str()))
}

/// What keys do that is asked about, by themselves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keys {
    Send,
    DeleteForGood,
}

/// What `chord` does there, when it isn't Enter alone.
pub fn shortcut(chord: &Chord, place: Place, focused: Option<&Element>) -> Option<Keys> {
    let held = |wanted: &[Modifier]| {
        chord.held.len() == wanted.len() && wanted.iter().all(|key| chord.held.contains(key))
    };
    let with = |key: Modifier| chord.held.contains(&key);
    match chord.key {
        Key::Delete | Key::Backspace if with(Modifier::System) => {
            // "Delete immediately", and the bin that is emptied.
            (place.is(FILES) && (with(Modifier::Alt) || with(Modifier::Shift)))
                .then_some(Keys::DeleteForGood)
        }
        Key::Delete if held(&[Modifier::Shift]) => {
            // It cuts what is chosen in a text.
            let in_a_text = focused.is_some_and(|focused| {
                matches!(focused.role, "field" | "document" | "number field")
            }) || place.is(EDITORS)
                || place.is(OFFICE)
                || place.is(TERMINALS);
            (place.is(FILES) || !in_a_text).then_some(Keys::DeleteForGood)
        }
        Key::Enter if with(Modifier::Control) || with(Modifier::System) => {
            let writes = place.is(OFFICE)
                || place.is(EDITORS)
                || place.is(TERMINALS)
                || place.is(FILES)
                || place.is(WRITES)
                || focused.is_some_and(|focused| {
                    looks_for(focused) || is_address_bar(focused) || is_for_an_assistant(focused)
                });
            (!writes).then_some(Keys::Send)
        }
        Key::Writes(letter) => {
            let sends = match letter.to_ascii_lowercase() {
                's' => held(&[Modifier::Alt]) && place.is(MAILS),
                'd' => {
                    held(&[Modifier::System, Modifier::Shift])
                        && place.is(&["mail", "apple mail"])
                }
                _ => false,
            };
            sends.then_some(Keys::Send)
        }
        _ => None,
    }
}

/// Where a browser is told where to go.
fn is_address_bar(element: &Element) -> bool {
    let name = words(&element.name);
    name.iter().any(|word| ["address", "adresse", "adressleiste", "url"].contains(&word.as_str()))
        && element.role == "field"
}

/// Whether `chord` ends the line of a terminal, as Enter does.
pub fn ends_a_line(chord: &Chord) -> bool {
    chord.key == Key::Enter
        || chord.held == [Modifier::Control]
            && matches!(chord.key, Key::Writes('m' | 'j' | 'o' | 'M' | 'J' | 'O'))
}

/// The command on the last line of a terminal, after what its shell writes
/// before it. `None` when nothing there looks like a shell that waits.
pub fn last_command(text: &str) -> Option<String> {
    let line = text.lines().map(str::trim_end).rfind(|line| !line.trim().is_empty())?;
    let (end, sign) = line
        .char_indices()
        .find(|(at, letter)| {
            // The sign, then a space or the end: `C:\>dir` is of the old one.
            let after = &line[at + letter.len_utf8()..];
            let told = "$%#❯➜λ»".contains(*letter) && (after.is_empty() || after.starts_with(' '));
            told || *letter == '>'
                && (after.is_empty()
                    || after.starts_with(' ')
                    || line[..*at].ends_with('\\')
                    || line.get(1..3) == Some(":\\"))
        })?;
    Some(line[end + sign.len_utf8()..].trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_line_of_a_terminal_is_told_from_what_is_before_it() {
        for (text, command) in [
            ("PS C:\\Users\\a> rm -r notes\n\n", Some("rm -r notes")),
            ("C:\\Users\\a>dir > b.txt", Some("dir > b.txt")),
            ("a@b:~/c$ git push  ", Some("git push")),
            ("one\n❯ ls", Some("ls")),
            ("a@mac ~ % ", Some("")),
            ("Continue? [y/N]", None),
            ("", None),
        ] {
            assert_eq!(last_command(text).as_deref(), command, "{text}");
        }
    }
}
