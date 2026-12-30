//! What the user chose, kept in a file of the application's folder. The key
//! of ElevenLabs is not in it: the system keeps it.

use agents::AgentKind;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use speech::{Language, voices::Manner};
use std::{
    collections::BTreeMap,
    io::Write as _,
    path::{Path, PathBuf},
};

/// Who says the answers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Voice {
    /// This computer, with nothing sent.
    #[default]
    Computer,
    /// Its graphics card, with nothing sent either.
    Natural,
    ElevenLabs,
}

/// When the user is asked before the agent does something.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Asks {
    /// Before what others see, what costs money, and what can't be undone.
    #[default]
    Risky,
    /// Each time the agent itself would ask, too.
    Always,
    Never,
}

/// How fast the agent goes about the screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Pace {
    Calm,
    #[default]
    Usual,
    Fast,
}

/// When what the user says is for it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Listens {
    #[default]
    Always,
    /// Once it hears its name.
    Named,
    /// Only while its key is held.
    Held,
}

/// What is done of what others say near it, once the user's voice is known.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Others {
    /// Left alone, and the user is asked about who calls it by its name.
    #[default]
    Ask,
    Alone,
    Heard,
}

impl Others {
    pub const ALL: [Self; 3] = [Self::Ask, Self::Alone, Self::Heard];
}

/// Whether the user was offered to have their voice learnt.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Offered {
    #[default]
    NotYet,
    /// They said neither yes nor no: they are once more, when it matters.
    Unanswered,
    /// They answered, or were twice.
    Over,
}

/// How long the answers are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Reading {
    #[default]
    Short,
    Everything,
}

/// What the ball is made of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Orb {
    /// A drop of something bright, that ripples as it talks.
    #[default]
    Drop,
    /// Sheets of light that turn on themselves.
    Veil,
    /// Soft gel, with cheeks and a small mouth.
    Mochi,
    /// Dust and light, with two stars for eyes.
    Nebula,
}

/// Where the pill stays: a corner of the screen, or the middle of an edge.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Place {
    // It was only at the top at first: these three had other names.
    #[serde(alias = "left")]
    TopLeft,
    #[default]
    #[serde(alias = "middle")]
    Top,
    #[serde(alias = "right")]
    TopRight,
    #[serde(rename = "middle-left")]
    Left,
    #[serde(rename = "middle-right")]
    Right,
    BottomLeft,
    Bottom,
    BottomRight,
}

impl Place {
    pub const ALL: [Self; 8] = [
        Self::TopLeft,
        Self::Top,
        Self::TopRight,
        Self::Left,
        Self::Right,
        Self::BottomLeft,
        Self::Bottom,
        Self::BottomRight,
    ];
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// The agent, by its id.
    pub agent: String,
    /// The folder it works in: the user's own when `None`.
    pub folder: Option<PathBuf>,
    /// The options chosen for each agent (its model, its effort), by the
    /// agent's id then the option's.
    pub options: BTreeMap<String, BTreeMap<String, String>>,
    pub voice: Voice,
    /// Who says them in French: the same when `None`.
    pub voice_in_french: Option<Voice>,
    pub manner: Manner,
    pub reading: Reading,
    /// The answers are written on the screen instead of said.
    pub writes: bool,
    /// How the user wants to be talked to, in their words.
    pub style: String,
    /// The silence that ends what the user says, in milliseconds.
    pub patience: u64,
    /// Whether the voice stops when the user speaks.
    pub interruptible: bool,
    /// Whether the agent sees the screen, and acts and draws on it.
    pub acts: bool,
    pub asks: Asks,
    pub pace: Pace,
    /// Whether a tool can be allowed out loud.
    pub approves_aloud: bool,
    pub microphone: Option<String>,
    pub speakers: Option<String>,
    /// The microphone is off until it is turned on.
    pub starts_muted: bool,
    /// Where the pill was last put, which is where it is on a screen it was
    /// never on. A version from before it went everywhere would refuse all the
    /// settings for a place it doesn't know: it finds none under the old name.
    #[serde(rename = "seat", alias = "place")]
    pub place: Place,
    /// Where it is on each screen it was put on, by the name the system gives
    /// that one.
    pub seats: BTreeMap<String, Place>,
    /// The screen it was last put on. While that one isn't there, it is on the
    /// main one.
    pub screen: Option<String>,
    pub orb: Orb,
    pub listens: Listens,
    /// The name it wakes at.
    pub name: String,
    /// The one key: held, it listens; pressed once, it is quiet, or listens
    /// again. Nothing when there is none.
    pub key: String,
    /// What it never looks at: words of a window's title, or of its program.
    pub private: Vec<String>,
    /// Before there was a question, all settings had `others` in them, as it
    /// was by itself: it has another name since.
    #[serde(rename = "near")]
    pub others: Others,
    /// Whether they were offered to have their voice learnt.
    pub learns: Offered,
    /// How many times they were told that someone else's words were left
    /// alone: after a few, they know.
    pub left_alone: u8,
    /// `light`, `dark`, or the system's.
    pub theme: String,
    /// New versions are fetched, and take the place of this one, by themselves.
    pub updates: bool,
}

impl Default for Settings {
    fn default() -> Self {
        // Talking takes quick answers: the most able model, thinking little.
        let claude = BTreeMap::from([
            ("model".to_string(), "opus".to_string()),
            ("effort".to_string(), "low".to_string()),
            // The user is asked: left alone, the agent may take the mode of
            // its own settings, and allow itself.
            ("mode".to_string(), "default".to_string()),
        ]);
        Self {
            agent: AgentKind::ClaudeCode.id().into(),
            folder: None,
            options: BTreeMap::from([(AgentKind::ClaudeCode.id().to_string(), claude)]),
            voice: Voice::default(),
            voice_in_french: None,
            manner: Manner::default(),
            reading: Reading::default(),
            writes: false,
            style: String::new(),
            patience: 400,
            interruptible: true,
            acts: true,
            asks: Asks::default(),
            pace: Pace::default(),
            approves_aloud: true,
            microphone: None,
            speakers: None,
            starts_muted: false,
            place: Place::default(),
            seats: BTreeMap::new(),
            screen: None,
            orb: Orb::default(),
            listens: Listens::default(),
            name: "Aloud".into(),
            // The keyboard of a MacBook has no Ctrl at its right.
            key: if cfg!(target_os = "macos") { "right-option" } else { "right-ctrl" }.into(),
            private: Vec::new(),
            others: Others::default(),
            learns: Offered::default(),
            left_alone: 0,
            theme: "system".into(),
            updates: true,
        }
    }
}

impl Settings {
    /// Who speaks `language`.
    pub fn voice_for(&self, language: Language) -> Voice {
        match language {
            Language::English => self.voice,
            Language::French => self.voice_in_french.unwrap_or(self.voice),
        }
    }

    /// Who speaks.
    pub fn who(&self) -> Voice {
        self.voice_for(self.manner.language)
    }

    /// Has `voice` speak `language`, and the other as before.
    pub fn speaks_with(&mut self, language: Language, voice: Voice) {
        match language {
            Language::English => {
                self.voice_in_french = Some(self.voice_for(Language::French));
                self.voice = voice;
            }
            Language::French => self.voice_in_french = Some(voice),
        }
    }

    /// It listens then from now on. When only its key has it listen, it has
    /// one: nothing would.
    pub fn listens_when(&mut self, listens: Listens) {
        self.listens = listens;
        if listens == Listens::Held && self.key.is_empty() {
            self.key = Self::default().key;
        }
    }

    pub fn agent(&self) -> AgentKind {
        AgentKind::of(&self.agent).unwrap_or(AgentKind::ClaudeCode)
    }

    /// The options chosen for the agent.
    pub fn chosen(&self) -> impl Iterator<Item = (&str, &str)> {
        self.options
            .get(self.agent().id())
            .into_iter()
            .flatten()
            .map(|(id, value)| (id.as_str(), value.as_str()))
    }

    /// Where the pill is on `screen`.
    pub fn place_on(&self, screen: &str) -> Place {
        self.seats.get(screen).copied().unwrap_or(self.place)
    }

    /// The pill is put there, on `screen`.
    pub fn puts(&mut self, place: Place, screen: &str) {
        self.place = place;
        self.seats.insert(screen.into(), place);
        self.screen = Some(screen.into());
    }

    /// The settings kept in `file`, or those of a first start.
    pub fn read(file: &Path) -> Self {
        let Ok(text) = std::fs::read(file) else {
            return Self::default();
        };
        let kept = serde_json::from_slice(&text).map(followed);
        let read = kept.and_then(|kept| {
            let settings = serde_json::from_value(kept.clone());
            settings.map_err(|error| (error, kept)).or_else(|(error, kept)| {
                let Value::Object(kept) = kept else { return Err(error) };
                log::warn!("settings: a part of {} can't be read: {error}", file.display());
                // As it was: the next change of a setting writes it again.
                let _ = std::fs::copy(file, file.with_extension("unreadable.json"));
                let reads = |kept: &Map<String, Value>| Self::deserialize(kept).is_ok();
                serde_json::from_value(Value::Object(readable(kept, &reads)))
            })
        });
        read.unwrap_or_else(|error| {
            log::warn!("settings: {} can't be read: {error}", file.display());
            // Kept aside: it is the user's.
            let _ = std::fs::rename(file, file.with_extension("unreadable.json"));
            Self::default()
        })
    }

    /// Keeps the settings in `file`, in one step.
    pub fn write(&self, file: &Path) -> std::io::Result<()> {
        if let Some(folder) = file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let partial = file.with_extension("partial");
        let mut writing = std::fs::File::create(&partial)?;
        writing.write_all(&serde_json::to_vec_pretty(self)?)?;
        writing.sync_all()?;
        drop(writing);
        std::fs::rename(partial, file)
    }
}

/// What `reads` of `kept`, one value after the other: one that doesn't takes
/// none of the others with it, nor of those it is with.
fn readable(kept: Map<String, Value>, reads: &dyn Fn(&Map<String, Value>) -> bool) -> Map<String, Value> {
    let mut good = Map::new();
    for (name, value) in kept {
        let with = |value: Value| {
            let mut all = good.clone();
            all.insert(name.clone(), value);
            all
        };
        let whole = with(value.clone());
        if reads(&whole) {
            good = whole;
            continue;
        }
        if let Value::Object(value) = value {
            let part = readable(value, &|part| reads(&with(Value::Object(part.clone()))));
            let part = with(Value::Object(part));
            if reads(&part) {
                good = part;
            }
        }
    }
    good
}

/// Settings as they were kept, with those that have changed since put as
/// they are now.
fn followed(mut kept: Value) -> Value {
    let Some(settings) = kept.as_object_mut() else { return kept };
    // Answers only written were a way of reading them aloud: none of it.
    if settings.get("reading").is_some_and(|reading| reading == "nothing") {
        settings.remove("reading");
        settings.insert("writes".into(), true.into());
    }
    // There were keys for the microphone, or none: now it is one key, or none.
    if settings.get("shortcut").is_some_and(|keys| keys == "") && !settings.contains_key("key") {
        settings.insert("key".into(), "".into());
    }
    // Who had everyone listened to still has.
    if settings.get("others").is_some_and(|others| others == "heard") && !settings.contains_key("near") {
        settings.insert("near".into(), "heard".into());
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_are_read_as_they_were_written() {
        let folder = tempfile::tempdir().expect("a folder");
        let file = folder.path().join("app").join("settings.json");
        let settings = Settings {
            voice: Voice::ElevenLabs,
            starts_muted: true,
            ..Default::default()
        };
        settings.write(&file).expect("written");
        assert_eq!(Settings::read(&file), settings);
        // One from before a setting was there, with one that is gone.
        std::fs::write(&file, r#"{ "patience": 700, "hears": "french" }"#).expect("written");
        assert_eq!(Settings::read(&file).patience, 700);
        assert_eq!(Settings::read(&file).agent(), AgentKind::ClaudeCode);
    }

    #[test]
    fn who_calls_it_is_asked_about_unless_everyone_was_listened_to() {
        let folder = tempfile::tempdir().expect("a folder");
        let file = folder.path().join("settings.json");
        for (kept, others) in [("alone", Others::Ask), ("heard", Others::Heard)] {
            std::fs::write(&file, format!(r#"{{ "others": "{kept}" }}"#)).expect("written");
            assert_eq!(Settings::read(&file).others, others);
        }
        let settings = Settings { others: Others::Alone, ..Settings::default() };
        settings.write(&file).expect("written");
        assert_eq!(Settings::read(&file).others, Others::Alone);
    }

    #[test]
    fn each_language_may_have_its_own_voice() {
        let mut settings = Settings { voice: Voice::ElevenLabs, ..Settings::default() };
        assert_eq!(settings.voice_for(Language::French), Voice::ElevenLabs);
        settings.speaks_with(Language::English, Voice::Natural);
        assert_eq!((settings.who(), settings.voice_for(Language::French)), (Voice::Natural, Voice::ElevenLabs));
        settings.speaks_with(Language::French, Voice::Computer);
        settings.manner.language = Language::French;
        assert_eq!((settings.who(), settings.voice), (Voice::Computer, Voice::Natural));
    }

    #[test]
    fn answers_that_were_only_written_still_are() {
        let folder = tempfile::tempdir().expect("a folder");
        let file = folder.path().join("settings.json");
        std::fs::write(&file, r#"{ "reading": "nothing", "patience": 700, "style": "Dry." }"#)
            .expect("written");
        let settings = Settings::read(&file);
        assert!(settings.writes);
        assert_eq!(settings.reading, Reading::Short);
        // Nothing else of theirs is lost.
        assert_eq!((settings.patience, settings.style.as_str()), (700, "Dry."));
        assert!(!folder.path().join("settings.unreadable.json").exists());
        // Kept as it is now, it says so by itself.
        let aloud = Settings { writes: false, ..settings };
        aloud.write(&file).expect("written");
        assert!(!Settings::read(&file).writes);
        std::fs::write(&file, r#"{ "reading": "everything" }"#).expect("written");
        assert_eq!(Settings::read(&file).reading, Reading::Everything);
        assert!(!Settings::read(&file).writes);
    }

    #[test]
    fn the_two_shortcuts_there_were_are_one_key() {
        let folder = tempfile::tempdir().expect("a folder");
        let file = folder.path().join("settings.json");
        let read = |kept: &str| {
            std::fs::write(&file, kept).expect("written");
            let settings = Settings::read(&file);
            assert_eq!(settings.patience, 700);
            assert!(!folder.path().join("settings.unreadable.json").exists());
            settings.key
        };
        let usual = Settings::default().key;
        assert_eq!(read(r#"{ "shortcut": "ctrl+shift+m", "writes_shortcut": "", "patience": 700 }"#), usual);
        // Who wanted no keys for the microphone wants none now.
        assert_eq!(read(r#"{ "shortcut": "", "writes_shortcut": "alt+shift+t", "patience": 700 }"#), "");
        assert_eq!(read(r#"{ "shortcut": "", "key": "f13", "patience": 700 }"#), "f13");
    }

    #[test]
    fn the_pill_is_where_it_was_put_on_each_screen() {
        let folder = tempfile::tempdir().expect("a folder");
        let file = folder.path().join("settings.json");
        // From when it was only at the top.
        for (was, is) in [("left", Place::TopLeft), ("middle", Place::Top), ("right", Place::TopRight)] {
            std::fs::write(&file, format!(r#"{{ "place": "{was}", "patience": 700 }}"#)).expect("written");
            let settings = Settings::read(&file);
            assert_eq!((settings.place, settings.patience), (is, 700));
            assert_eq!(settings.place_on("any"), is);
        }
        let mut settings = Settings::default();
        settings.puts(Place::BottomRight, "one");
        settings.puts(Place::Left, "two");
        settings.write(&file).expect("written");
        let kept = Settings::read(&file);
        assert_eq!(kept, settings);
        assert_eq!((kept.place_on("one"), kept.place_on("two")), (Place::BottomRight, Place::Left));
        assert_eq!((kept.place_on("new"), kept.screen.as_deref()), (Place::Left, Some("two")));
        // A version that knows but three places finds none it can't read.
        assert!(!std::fs::read_to_string(&file).expect("read").contains("\"place\""));
        for place in Place::ALL {
            let told = serde_json::to_string(&place).expect("a name");
            assert_eq!(serde_json::from_str::<Place>(&told).expect("a place"), place);
        }
    }

    #[test]
    fn a_value_that_can_t_be_read_loses_only_itself() {
        let folder = tempfile::tempdir().expect("a folder");
        let file = folder.path().join("settings.json");
        let text = r#"{
            "patience": 700, "orb": "Cloud", "style": "Dry.", "acts": "maybe",
            "seats": { "one": "left", "two": "under" },
            "options": { "claude-code": { "model": "sonnet", "effort": 3 }, "codex": 4 },
            "manner": { "speed": "quick", "language": "french" },
            "screen": 2, "writes": true
        }"#;
        std::fs::write(&file, text).expect("written");
        let settings = Settings::read(&file);
        assert_eq!((settings.patience, settings.style.as_str(), settings.writes), (700, "Dry.", true));
        assert_eq!((settings.orb, settings.acts, &settings.screen), (Orb::default(), true, &None));
        assert_eq!(settings.seats, BTreeMap::from([("one".to_string(), Place::TopLeft)]));
        let model = BTreeMap::from([("model".to_string(), "sonnet".to_string())]);
        assert_eq!(settings.options, BTreeMap::from([("claude-code".to_string(), model)]));
        assert_eq!(settings.manner, Manner { language: Language::French, ..Manner::default() });
        // It is the user's, all of it.
        let aside = folder.path().join("settings.unreadable.json");
        assert_eq!(std::fs::read_to_string(&aside).expect("kept"), text);
        // Nothing is kept aside of what can be read.
        std::fs::remove_file(&aside).expect("removed");
        settings.write(&file).expect("written");
        assert_eq!(Settings::read(&file), settings);
        assert!(!aside.exists());
    }

    #[test]
    fn a_file_that_can_t_be_read_is_kept_aside() {
        let folder = tempfile::tempdir().expect("a folder");
        let file = folder.path().join("settings.json");
        std::fs::write(&file, "{").expect("written");
        assert_eq!(Settings::read(&file), Settings::default());
        assert!(folder.path().join("settings.unreadable.json").is_file());
    }
}
