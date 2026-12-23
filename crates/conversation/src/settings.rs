//! What the user chose, kept in a file of the application's folder. The key
//! of ElevenLabs is not in it: the system keeps it.

use agents::AgentKind;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use speech::voices::Manner;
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

/// Where along the top of the screen the pill stays.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Place {
    Left,
    #[default]
    Middle,
    Right,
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
    pub manner: Manner,
    pub reading: Reading,
    /// The answers are written on the screen instead of said.
    pub writes: bool,
    /// The keys that go from answers said to answers written and back, from
    /// any program, or nothing.
    pub writes_shortcut: String,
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
    /// The keys that open and close the microphone from any program, or
    /// nothing.
    pub shortcut: String,
    /// Where the pill is, along the top of the screen.
    pub place: Place,
    pub orb: Orb,
    /// `light`, `dark`, or the system's.
    pub theme: String,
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
            manner: Manner::default(),
            reading: Reading::default(),
            writes: false,
            // Some macOS 15 refuse those held with Option and Shift alone.
            writes_shortcut: if cfg!(target_os = "macos") {
                "ctrl+alt+t"
            } else {
                "alt+shift+t"
            }
            .into(),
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
            shortcut: "ctrl+shift+space".into(),
            place: Place::default(),
            orb: Orb::default(),
            theme: "system".into(),
        }
    }
}

impl Settings {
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

    /// The settings kept in `file`, or those of a first start.
    pub fn read(file: &Path) -> Self {
        let Ok(text) = std::fs::read(file) else {
            return Self::default();
        };
        let kept = serde_json::from_slice(&text).map(followed);
        kept.and_then(serde_json::from_value).unwrap_or_else(|error| {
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

/// Settings as they were kept, with those that have changed since put as
/// they are now.
fn followed(mut kept: Value) -> Value {
    // Answers only written were a way of reading them aloud: none of it.
    if let Some(settings) = kept.as_object_mut()
        && settings.get("reading").is_some_and(|reading| reading == "nothing")
    {
        settings.remove("reading");
        settings.insert("writes".into(), true.into());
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
    fn a_file_that_can_t_be_read_is_kept_aside() {
        let folder = tempfile::tempdir().expect("a folder");
        let file = folder.path().join("settings.json");
        std::fs::write(&file, "{").expect("written");
        assert_eq!(Settings::read(&file), Settings::default());
        assert!(folder.path().join("settings.unreadable.json").is_file());
    }
}
