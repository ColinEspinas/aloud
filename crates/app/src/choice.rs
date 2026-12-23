//! A voice the user can choose: what it is called, what it needs, and how
//! the settings hold it.

use conversation::{Settings, settings::Voice};
use speech::{
    Language,
    models::Model,
    voices::known::{FRANCE, Known, LIGHT, NATURAL},
};

/// A voice, by its place among those of its kind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choice {
    /// One of [`LIGHT`]: any computer makes it, French with an accent.
    Light(usize),
    /// One of [`FRANCE`]: any computer makes it, in French only.
    France(usize),
    /// One of [`NATURAL`]: a graphics card makes it.
    Natural(usize),
    /// A voice of the user's ElevenLabs account, by its id.
    ElevenLabs(String),
}

impl Choice {
    /// The voice that speaks `language`.
    pub fn of(settings: &Settings, language: Language) -> Self {
        let manner = &settings.manner;
        // A file of settings may hold any number.
        let within = |at: i32, all: usize| usize::try_from(at).unwrap_or_default().min(all - 1);
        match (settings.voice_for(language), language) {
            (Voice::ElevenLabs, _) => Self::ElevenLabs(manner.elevenlabs_voice.clone()),
            (Voice::Natural, _) => {
                let at = language.pick(manner.natural, manner.natural_in_french);
                Self::Natural(within(at, NATURAL.len()))
            }
            (Voice::Computer, Language::English) => Self::Light(within(manner.speaker, LIGHT.len())),
            (Voice::Computer, Language::French) => {
                match within(manner.in_french, FRANCE.len() + LIGHT.len()) {
                    at if at < FRANCE.len() => Self::France(at),
                    at => Self::Light(at - FRANCE.len()),
                }
            }
        }
    }

    /// Has it speak `language` from now on.
    pub fn speaks(&self, language: Language, settings: &mut Settings) {
        let manner = &mut settings.manner;
        let number = |at: usize| i32::try_from(at).unwrap_or_default();
        let voice = match self {
            Self::Light(at) if language == Language::English => {
                manner.speaker = number(*at);
                Voice::Computer
            }
            Self::Light(at) => {
                manner.in_french = number(FRANCE.len() + at);
                Voice::Computer
            }
            Self::France(at) => {
                manner.in_french = number(*at);
                Voice::Computer
            }
            Self::Natural(at) => {
                *language.pick(&mut manner.natural, &mut manner.natural_in_french) = number(*at);
                Voice::Natural
            }
            Self::ElevenLabs(id) => {
                manner.elevenlabs_voice.clone_from(id);
                Voice::ElevenLabs
            }
        };
        settings.speaks_with(language, voice);
    }

    /// Its name and what it sounds like. Those of ElevenLabs are known by
    /// the account.
    pub fn known(&self) -> Option<&'static Known> {
        match self {
            Self::Light(at) => LIGHT.get(*at),
            Self::France(at) => FRANCE.get(*at),
            Self::Natural(at) => NATURAL.get(*at),
            Self::ElevenLabs(_) => None,
        }
    }

    /// What must be on the computer for it to speak.
    pub fn needs(&self) -> &'static [Model] {
        match self {
            Self::Light(_) => &[Model::Voice],
            Self::France(_) => &[Model::French],
            Self::Natural(_) => &Model::NATURAL,
            Self::ElevenLabs(_) => &[],
        }
    }

    /// Whether it speaks `language`.
    pub fn knows(&self, language: Language) -> bool {
        language == Language::French || !matches!(self, Self::France(_))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all() -> Vec<Choice> {
        (0..LIGHT.len())
            .map(Choice::Light)
            .chain((0..FRANCE.len()).map(Choice::France))
            .chain((0..NATURAL.len()).map(Choice::Natural))
            .chain([Choice::ElevenLabs("mine".into())])
            .collect()
    }

    #[test]
    fn the_voice_chosen_for_a_language_is_the_one_that_speaks_it() {
        for language in Language::ALL {
            for choice in all().into_iter().filter(|choice| choice.knows(language)) {
                let mut settings = Settings::default();
                choice.speaks(language, &mut settings);
                assert_eq!(Choice::of(&settings, language), choice);
            }
        }
    }

    #[test]
    fn choosing_for_a_language_leaves_the_other_as_it_was() {
        for choice in all() {
            let mut settings = Settings::default();
            let before = Choice::of(&settings, Language::English);
            choice.speaks(Language::French, &mut settings);
            assert_eq!(Choice::of(&settings, Language::English), before);
        }
        let mut settings = Settings::default();
        Choice::Natural(2).speaks(Language::English, &mut settings);
        assert_eq!(Choice::of(&settings, Language::French), Choice::France(0));
    }

    #[test]
    fn the_settings_of_those_who_chose_before_keep_their_voices() {
        let mut settings = Settings::default();
        settings.manner.in_french = 1;
        settings.manner.speaker = 3;
        let named = |language| Choice::of(&settings, language).known().map(|known| known.name);
        assert_eq!(named(Language::French), Some("Fabien"));
        assert_eq!(named(Language::English), Some("Olivia"));
        // The accented ones came after those of France.
        settings.manner.in_french = 2;
        assert_eq!(Choice::of(&settings, Language::French), Choice::Light(0));
        // What no version wrote.
        settings.manner.in_french = -4;
        settings.manner.speaker = 99;
        assert_eq!(Choice::of(&settings, Language::French), Choice::France(0));
        assert_eq!(Choice::of(&settings, Language::English), Choice::Light(9));
    }
}
