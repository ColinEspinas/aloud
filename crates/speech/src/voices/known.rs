//! The voices there are on every computer, and those a graphics card makes:
//! their names, and what they sound like.

use crate::Language;

/// A voice, by its name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Known {
    pub name: &'static str,
    /// What it sounds like, in English and in French.
    about: [&'static str; 2],
}

impl Known {
    const fn new(name: &'static str, english: &'static str, french: &'static str) -> Self {
        Self {
            name,
            about: [english, french],
        }
    }

    pub fn about(&self, language: Language) -> &'static str {
        language.pick(self.about[0], self.about[1])
    }
}

/// Those that speak both languages on any computer, French with an accent, by
/// their number (`Manner::speaker`).
pub const LIGHT: [Known; 10] = [
    Known::new("Sarah", "Calm, steady and composed", "Calme et posée"),
    Known::new("Lily", "Bright, cheerful and playful", "Vive, gaie et joueuse"),
    Known::new("Jessica", "Clear, like a radio host", "Nette, comme à la radio"),
    Known::new("Olivia", "Crisp and confident", "Franche et assurée"),
    Known::new("Emily", "Kind, gentle and soothing", "Douce et apaisante"),
    Known::new("Alex", "Lively and upbeat", "Vif et enjoué"),
    Known::new("James", "Deep, calm and serious", "Grave, calme et sérieux"),
    Known::new("Robert", "Polished and assured", "Soigné et sûr de lui"),
    Known::new("Sam", "Soft, young and friendly", "Doux, jeune et amical"),
    Known::new("Daniel", "Warm, like a storyteller", "Chaleureux, comme un conteur"),
];

/// Those that speak French as in France, on any computer: the first numbers
/// of `Manner::in_french`, before those of [`LIGHT`].
pub const FRANCE: [Known; 2] = [
    Known::new("Estelle", "Bright and natural", "Claire et naturelle"),
    Known::new("Fabien", "Calm and natural", "Calme et naturel"),
];

/// Those a graphics card makes, that speak both languages as their own
/// (`Manner::natural`, `Manner::natural_in_french`).
pub const NATURAL: [Known; 5] = [
    Known::new("Camille", "Warm, quick, with a smile", "Chaleureuse, rapide, souriante"),
    Known::new("Inès", "Low and unhurried", "Grave, prend son temps"),
    Known::new("Hugo", "Young and relaxed", "Jeune et décontracté"),
    Known::new("Nora", "Clear and precise", "Claire et précise"),
    Known::new("Theo", "Deep, a little husky", "Grave, un peu rauque"),
];
