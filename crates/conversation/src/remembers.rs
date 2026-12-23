//! What the user asked it to remember, in their own words: a line each, in a
//! plain file that they can read and change.
//!
//! Nothing gets there without being asked for, and never a password, the
//! number of a card or a code.

use crate::library::fold;
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::Arc,
};

/// The most of them, and the most letters of one: all of it is told to the
/// agent.
const MOST: usize = 60;
const LONGEST: usize = 240;

/// Why something isn't remembered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Not {
    /// It holds a password, the number of a card or a code.
    Secret,
    Known,
    /// There is no room left.
    Full,
    Empty,
}

/// What is remembered.
#[derive(Clone, Debug, Default)]
pub struct Remembers {
    file: PathBuf,
    lines: Arc<[String]>,
}

impl Remembers {
    /// What the application whose folder is `home` remembers.
    pub fn of(home: &Path) -> Self {
        let mut remembers = Self {
            file: home.join("remembers.txt"),
            lines: Arc::default(),
        };
        remembers.reads();
        remembers
    }

    /// Reads it again: the user may have changed the file.
    pub fn reads(&mut self) {
        // One that is there and can't be read is no reason to forget.
        match fs::read(&self.file) {
            Ok(text) => self.lines = tidied(String::from_utf8_lossy(&text).lines()).into(),
            Err(error) if error.kind() == io::ErrorKind::NotFound => self.lines = Arc::default(),
            Err(error) => log::warn!("remembers: it couldn't be read: {error}"),
        }
    }

    pub fn lines(&self) -> &Arc<[String]> {
        &self.lines
    }

    /// Remembers `lines`, and nothing else: as the user corrected them, or
    /// none at all. One that [`is_secret`] isn't.
    pub fn puts(&mut self, lines: &[String]) -> io::Result<()> {
        let lines = tidied(lines.iter().map(String::as_str));
        if let Some(folder) = self.file.parent() {
            fs::create_dir_all(folder)?;
        }
        let partial = self.file.with_extension("partial");
        fs::write(&partial, lines.iter().map(|line| format!("{line}\n")).collect::<String>())?;
        fs::rename(partial, &self.file)?;
        self.lines = lines.into();
        Ok(())
    }

    /// With `text` too: what is then to be put, or why it can't be.
    pub fn with(&self, text: &str) -> Result<Vec<String>, Not> {
        let text = tidy(text);
        if text.is_empty() {
            return Err(Not::Empty);
        }
        if is_secret(&text) {
            return Err(Not::Secret);
        }
        if self.lines.iter().any(|line| folded(line) == folded(&text)) {
            return Err(Not::Known);
        }
        if self.lines.len() >= MOST {
            return Err(Not::Full);
        }
        Ok(self.lines.iter().cloned().chain([text]).collect())
    }

    /// Without what is about `text`, or anything when it says "everything".
    /// `None` when nothing is.
    pub fn without(&self, text: &str) -> Option<Vec<String>> {
        let said = folded(text);
        let mut words: Vec<&str> = said.split_whitespace().collect();
        if !self.lines.is_empty() && matches!(words.as_slice(), ["all" | "everything" | "tout"]) {
            return Some(Vec::new());
        }
        if words.iter().any(|word| word.len() > 3) {
            words.retain(|word| word.len() > 3);
        }
        // The one that has the most of what is said, with half of it at least.
        let has = |line: &String| {
            let line = folded(line);
            words.iter().filter(|word| line.contains(&format!(" {word}"))).count()
        };
        let most = self.lines.iter().map(has).max().filter(|most| *most > 0 && *most * 2 >= words.len())?;
        Some(self.lines.iter().filter(|line| has(line) < most).cloned().collect())
    }

    /// As the agent is told it. Empty when there is nothing.
    pub fn told(&self) -> String {
        if self.lines.is_empty() {
            return String::new();
        }
        let lines: String = self.lines.iter().map(|line| format!("- {line}\n")).collect();
        format!("The user asked you, before, to remember this of them, in their words:\n{lines}")
    }
}

fn folded(text: &str) -> String {
    let mut folded = String::new();
    fold(text, &mut folded);
    folded
}

fn tidied<'a>(lines: impl Iterator<Item = &'a str>) -> Vec<String> {
    lines.map(tidy).filter(|line| !line.is_empty() && !is_secret(line)).take(MOST).collect()
}

/// `text` on one line, short, without what a list begins its lines with.
fn tidy(text: &str) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let text = text.trim_start_matches(['-', '*', '•', '\u{feff}', ' ']).trim_matches(['"', '“', '”', '«', '»', ' ']);
    text.chars().take(LONGEST).collect()
}

/// Whether `text` holds a password, the number of a card or a code.
pub fn is_secret(text: &str) -> bool {
    let words = folded(text);
    let words: Vec<&str> = words.split_whitespace().collect();
    let says = |known: &[&str]| words.iter().any(|word| known.contains(word));
    let phrase = |first: &str, then: &str, last: &str| {
        words.windows(3).any(|words| words == [first, then, last])
    };
    let digits = |word: &str| word.bytes().filter(u8::is_ascii_digit).count();
    // What keeps passwords is no password.
    let keeps = says(&["manager", "gestionnaire", "vault", "coffre"]);
    if !keeps
        && (says(&["password", "passwords", "passcode", "passphrase", "passwd", "pwd", "mdp", "pin", "cvv", "cvc"])
            || phrase("mot", "de", "passe")
            || phrase("mots", "de", "passe"))
    {
        return true;
    }
    let place = says(&["postal", "zip", "postcode", "area", "dress"]);
    let named = says(&[
        "code", "codes", "key", "cle", "token", "jeton", "secret", "digicode", "alarm", "alarme", "card", "carte",
        "iban", "ssn", "account", "compte", "securite", "security",
    ]);
    if named && !place && words.iter().any(|word| digits(word) >= 3) {
        return true;
    }
    // The number of a card, whatever is between its digits.
    let mut run = String::new();
    for letter in text.chars().chain(['.']) {
        if letter.is_ascii_digit() {
            run.push(letter);
        } else if !matches!(letter, ' ' | '-' | '\u{a0}' | '\u{202f}') {
            if is_card(&run) {
                return true;
            }
            run.clear();
        }
    }
    // What no one says: the key of an account, as it is copied.
    text.split(|letter: char| !(letter.is_ascii_alphanumeric() || matches!(letter, '-' | '_' | '+' | '='))).any(|word| {
        // Letters and digits in the same pieces: a long name has them apart.
        let mixed = |piece: &&str| digits(piece) > 0 && digits(piece) < piece.len();
        let mixed: usize = word.split(['-', '_']).filter(mixed).map(str::len).sum();
        ["sk-", "ghp_", "gho_", "github_pat_", "xoxb-", "AKIA", "AIza"].iter().any(|key| word.starts_with(key)) && word.len() > 10
            || mixed >= 16 && digits(word) >= 4
    })
}

/// Whether `digits` are the number of a card, by the last of them.
fn is_card(digits: &str) -> bool {
    let sum: u32 = digits
        .bytes()
        .rev()
        .enumerate()
        .map(|(at, digit)| {
            let digit = u32::from(digit - b'0');
            match digit * 2 {
                _ if at % 2 == 0 => digit,
                twice @ 10.. => twice - 9,
                twice => twice,
            }
        })
        .sum();
    (13..=19).contains(&digits.len()) && sum.is_multiple_of(10)
}

/// Whether the user's own words ask for something to be remembered.
pub fn asks_to_remember(said: &str) -> bool {
    const BEGIN: [&str; 20] = [
        "remember", "rappel", "souvien", "souven", "retien", "retenir", "reteni", "retenez", "memor", "oubli",
        "forget", "keep", "save", "garde", "sache", "enregistre", "know", "always", "toujours",
        "desormais",
    ];
    const SAID: [&str; 10] = [
        " from now on ", " next time ", " in mind ", " a partir de maintenant ", " la prochaine fois ",
        " en tete ", " dorenavant ", " note ", " notez ", " noter ",
    ];
    begins(said, &BEGIN) || SAID.iter().any(|phrase| format!("{} ", folded(said)).contains(phrase))
}

/// Whether they ask for something to be forgotten.
pub fn asks_to_forget(said: &str) -> bool {
    begins(
        said,
        &["forget", "oubli", "remember", "remove", "delete", "supprim", "efface", "erase", "longer", "plus", "retien", "souvien"],
    )
}

/// Whether a word of what is `said` begins with one of `words`.
fn begins(said: &str, words: &[&str]) -> bool {
    let said = folded(said);
    words.iter().any(|word| said.contains(&format!(" {word}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_asked_for_is_remembered_corrected_and_forgotten() {
        let home = tempfile::tempdir().expect("a folder");
        let mut remembers = Remembers::of(home.path());
        assert!(remembers.lines().is_empty() && remembers.told().is_empty());
        for text in ["I use Firefox.", " Lina is\nmy sister ", "- \"Je travaille à Nîmes\""] {
            let lines = remembers.with(text).expect("kept");
            remembers.puts(&lines).expect("written");
        }
        let file = home.path().join("remembers.txt");
        assert_eq!(std::fs::read_to_string(&file).expect("kept"), "I use Firefox.\nLina is my sister\nJe travaille à Nîmes\n");
        assert_eq!(remembers.with("i use firefox"), Err(Not::Known));
        assert_eq!(remembers.with("  "), Err(Not::Empty));
        assert!(remembers.told().ends_with("- I use Firefox.\n- Lina is my sister\n- Je travaille à Nîmes\n"));
        assert_eq!(remembers.without("Firefox").expect("it is there").len(), 2);
        assert_eq!(remembers.without("je travaille à nimes").expect("it is there"), ["I use Firefox.", "Lina is my sister"]);
        assert_eq!(remembers.without("the name of my dog"), None);
        assert_eq!(remembers.without("everything"), Some(Vec::new()));
        // The user may change it by hand.
        std::fs::write(&file, "* I use Edge\r\n\r\n").expect("written");
        remembers.reads();
        assert_eq!(remembers.lines().to_vec(), ["I use Edge"]);
        // Nor does what they write there have a secret in it.
        remembers.puts(&["I use Edge".into(), "The PIN is 4512".into()]).expect("written");
        assert_eq!(remembers.lines().to_vec(), ["I use Edge"]);
        remembers.puts(&[]).expect("written");
        assert!(Remembers::of(home.path()).lines().is_empty());
        assert_eq!(remembers.without("everything"), None);
        let full: Vec<String> = (0..90).map(|number| format!("Thing {number}")).collect();
        remembers.puts(&full).expect("written");
        assert_eq!((remembers.lines().len(), remembers.with("Another")), (MOST, Err(Not::Full)));
    }

    #[test]
    fn a_password_a_card_or_a_code_is_never_remembered() {
        for text in [
            "My password is teapot",
            "Mon mot de passe est théière",
            "The PIN of my phone is 4512",
            "le code de l'immeuble c'est 45B12",
            "The code of the alarm is 1234",
            "My card is 4242 4242 4242 4242",
            "4242-4242-4242-4242",
            "ma carte finit par 4242",
            "Use sk-ant-REDACTED",
            "the token abcd1234efgh5678ijkl9012mnop",
        ] {
            assert!(is_secret(text), "{text}");
        }
        for text in [
            "I use Firefox",
            "My password manager is Bitwarden",
            "Mon gestionnaire de mots de passe est Bitwarden",
            "My postal code is 30000",
            "The code of the site is in D:\\code\\site",
            "Lina's number is 06 12 34 56 78",
            "I was born on 3 June 1990",
            "My keyboard is AZERTY",
            "The project is C:\\Users\\me\\projects\\a-long-name-of-a-project-2024",
            "I pay with my card at the end of the month",
        ] {
            assert!(!is_secret(text), "{text}");
        }
    }

    #[test]
    fn it_is_known_when_the_user_asks_for_it() {
        for said in [
            "Remember that I use Firefox", "Don't forget that Lina is my sister", "Retiens que je travaille à Nîmes",
            "Souviens-toi de ça", "N'oublie pas mon nom", "Keep in mind that I'm left-handed", "From now on, call me Sam",
            "Garde en tête que je suis gaucher",
        ] {
            assert!(asks_to_remember(said), "{said}");
        }
        for said in ["Open Firefox", "Read this page to me", "Lis-moi cette page", "What does this mail say?"] {
            assert!(!asks_to_remember(said) && !asks_to_forget(said), "{said}");
        }
        assert!(asks_to_forget("You can forget where I work") && asks_to_forget("Ne retiens plus mon nom"));
    }
}
