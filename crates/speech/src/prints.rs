//! What a voice is known by: a few hundred numbers, made from what someone
//! says. They tell one voice from another, and nobody can be heard in them.

use crate::{
    hearing::RATE,
    models::{Model, Models},
    places::PLACES,
};
use sherpa_onnx::{SpeakerEmbeddingExtractor, SpeakerEmbeddingExtractorConfig};
use std::fmt;

/// How many numbers there are.
pub const NUMBERS: usize = 192;
/// Less than this says nothing of who speaks.
const SHORT: usize = RATE as usize / 5;

/// What a voice is known by.
#[derive(Clone, PartialEq)]
pub struct Print {
    /// Their squares add up to one.
    numbers: Vec<f32>,
    /// How many seconds of the voice it is made from.
    heard: f32,
}

/// It is somebody's: its numbers are never written anywhere by mistake, the
/// log least of all.
impl fmt::Debug for Print {
    fn fmt(&self, to: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(to, "Print(from {:.1} s)", self.heard)
    }
}

/// Nothing of it stays in memory once it is let go of.
impl Drop for Print {
    fn drop(&mut self) {
        self.numbers.fill(0.0);
        std::hint::black_box(&self.numbers);
    }
}

impl Print {
    /// From the numbers an engine finds in `heard` seconds.
    pub fn new(mut numbers: Vec<f32>, heard: f32) -> Option<Self> {
        let size = numbers.iter().map(|one| one * one).sum::<f32>().sqrt();
        if numbers.len() != NUMBERS || !size.is_finite() || size < 1e-6 || !heard.is_finite() {
            return None;
        }
        numbers.iter_mut().for_each(|one| *one /= size);
        Some(Self { numbers, heard })
    }

    /// How many seconds of the voice it is made from.
    pub fn heard(&self) -> f32 {
        self.heard
    }

    /// How alike the two voices are: 1 when they are the same sound, around 0
    /// when they are two people.
    pub fn like(&self, other: &Self) -> f32 {
        self.numbers.iter().zip(&other.numbers).map(|(one, other)| one * other).sum()
    }

    /// That of all of `these`, each for as long as it was heard. `None` when
    /// there is none.
    pub fn of_all<'a>(these: impl IntoIterator<Item = &'a Self>) -> Option<Self> {
        let (mut numbers, mut heard) = (vec![0.0; NUMBERS], 0.0);
        for one in these {
            heard += one.heard;
            for (all, number) in numbers.iter_mut().zip(&one.numbers) {
                *all += number * one.heard;
            }
        }
        Self::new(numbers, heard)
    }

    /// The same without what comes from where it was heard.
    fn wherever(mut self) -> Option<Self> {
        for place in &PLACES {
            let part: f32 = self.numbers.iter().zip(place).map(|(number, place)| number * place).sum();
            self.numbers.iter_mut().zip(place).for_each(|(number, place)| *number -= part * place);
        }
        Self::new(std::mem::take(&mut self.numbers), self.heard)
    }

    /// This one brought closer to `other`, by a part of the way.
    pub fn closer_to(&self, other: &Self, by: f32) -> Self {
        let numbers = self.numbers.iter().zip(&other.numbers).map(|(is, to)| is * (1.0 - by) + to * by);
        Self::new(numbers.collect(), self.heard + other.heard).unwrap_or_else(|| self.clone())
    }

    /// The same, as if it were made from `heard` seconds.
    #[cfg(test)]
    pub(crate) fn lasting(&self, heard: f32) -> Self {
        Self { numbers: self.numbers.clone(), heard }
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        [self.heard].iter().chain(&self.numbers).flat_map(|number| number.to_le_bytes()).collect()
    }

    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let (numbers, rest) = bytes.as_chunks::<4>();
        let mut numbers = numbers.iter().map(|bytes| f32::from_le_bytes(*bytes));
        let heard = numbers.next()?;
        rest.is_empty().then(|| Self::new(numbers.collect(), heard))?
    }
}

/// Finds what a voice is known by.
pub struct Prints(SpeakerEmbeddingExtractor);

impl Prints {
    pub fn load(models: &Models) -> Option<Self> {
        // The engine ends the program when a file isn't there.
        if !models.has(Model::Speaker) {
            return None;
        }
        let prints = SpeakerEmbeddingExtractor::create(&SpeakerEmbeddingExtractorConfig {
            model: Some(models.path(Model::Speaker).display().to_string()),
            num_threads: 1,
            ..Default::default()
        })?;
        (prints.dim() == NUMBERS as i32).then_some(Self(prints))
    }

    /// That of who speaks in `sound`, at [`RATE`], all along.
    pub fn of(&self, sound: &[f32]) -> Option<Print> {
        // The engine ends the program for a sound that isn't one.
        if sound.len() < SHORT || !sound.iter().all(|sample| sample.is_finite()) {
            return None;
        }
        let stream = self.0.create_stream()?;
        stream.accept_waveform(RATE as i32, sound);
        stream.input_finished();
        if !self.0.is_ready(&stream) {
            return None;
        }
        let whole = Print::new(self.0.compute(&stream)?, sound.len() as f32 / RATE as f32)?;
        whole.wherever()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A voice that is nobody's: `at` is all there is to it.
    pub(crate) fn voice(at: usize, heard: f32) -> Print {
        let mut numbers = vec![0.0; NUMBERS];
        numbers[at] = 1.0;
        Print::new(numbers, heard).expect("a print")
    }

    #[test]
    fn where_a_voice_is_heard_says_nothing_of_whose_it_is() {
        // Each is apart from the others: what one takes away doesn't come
        // back with the next.
        for (at, one) in PLACES.iter().enumerate() {
            for (to, other) in PLACES.iter().enumerate() {
                let like: f32 = one.iter().zip(other).map(|(one, other)| one * other).sum();
                assert!((like - f32::from(u8::from(at == to))).abs() < 1e-3, "{at} {to}: {like}");
            }
        }
        // The same voice from two places.
        let heard = |place: &[f32; NUMBERS]| {
            let numbers = voice(3, 4.0).numbers.iter().zip(place).map(|(own, place)| own + place).collect();
            Print::new(numbers, 4.0).expect("a print")
        };
        let (here, there) = (heard(&PLACES[0]), heard(&PLACES[1]));
        assert!(here.like(&there) < 0.8);
        assert!(here.wherever().expect("a print").like(&there.wherever().expect("a print")) > 0.999);
    }

    #[test]
    fn a_print_is_read_as_it_was_written() {
        let print = voice(3, 12.0).closer_to(&voice(5, 2.0), 0.25);
        let bytes = print.to_bytes();
        let read = Print::from_bytes(&bytes).expect("a print");
        assert!(read.like(&print) > 0.9999 && read.heard() == print.heard());
        for wrong in [&bytes[..bytes.len() - 1], &bytes[..40], &[], &vec![0; bytes.len()][..]] {
            assert_eq!(Print::from_bytes(wrong), None);
        }
    }

    #[test]
    fn nothing_of_it_is_told_but_how_long_it_was_heard() {
        assert_eq!(format!("{:?}", voice(3, 12.0)), "Print(from 12.0 s)");
    }

    #[test]
    fn what_was_heard_longer_counts_more() {
        let all = Print::of_all([&voice(1, 9.0), &voice(2, 3.0)]).expect("a print");
        assert!(all.like(&voice(1, 1.0)) > 2.5 * all.like(&voice(2, 1.0)));
        assert!((all.heard() - 12.0).abs() < 1e-3);
        assert_eq!(Print::of_all([]), None);
        let closer = voice(1, 9.0).closer_to(&voice(2, 1.0), 0.25);
        assert!(closer.like(&voice(1, 1.0)) > 0.9 && closer.like(&voice(2, 1.0)) > 0.3);
    }
}
