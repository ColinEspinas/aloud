//! The silence around what a voice says.

/// Takes the silence off what is said as it is made: that before the first
/// word, which would be waited through, and all but a little of that after
/// the last.
pub struct Trim {
    rate: usize,
    begun: bool,
    /// What may be the silence of the end.
    held: Vec<f32>,
}

impl Trim {
    const QUIET: f32 = 0.01;

    pub fn new(rate: i32) -> Self {
        Self {
            rate: rate.max(1) as usize,
            begun: false,
            held: Vec::new(),
        }
    }

    /// What can be played of all that was made so far.
    pub fn push(&mut self, samples: &[f32]) -> Vec<f32> {
        self.held.extend_from_slice(samples);
        let loud = |sample: &f32| sample.abs() > Self::QUIET;
        let (Some(first), Some(last)) = (
            self.held.iter().position(loud),
            self.held.iter().rposition(loud),
        ) else {
            if !self.begun {
                // The word may begin softly.
                let kept = self.held.len().min(self.rate / 100);
                self.held.drain(..self.held.len() - kept);
            }
            return Vec::new();
        };
        let mut end = (last + self.rate * 12 / 100).min(self.held.len());
        if !self.begun {
            self.begun = true;
            let start = first.saturating_sub(self.rate / 100);
            self.held.drain(..start);
            end -= start;
            // From nothing: the noise there is before a word would click.
            let before = first - start;
            for (at, sample) in self.held[..before].iter_mut().enumerate() {
                *sample *= at as f32 / before as f32;
            }
        }
        self.held.drain(..end).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_silence_around_what_is_said_is_cut() {
        let mut samples = vec![0.0; 1000];
        samples.extend([0.5; 100]);
        samples.extend([0.0; 1000]);
        assert_eq!(Trim::new(1000).push(&samples).len(), 10 + 99 + 120);
        assert!(Trim::new(1000).push(&[0.0; 50]).is_empty());
    }

    #[test]
    fn what_is_said_begins_from_nothing() {
        let mut samples = vec![0.009; 1000];
        samples.extend([0.5; 100]);
        let said = Trim::new(1000).push(&samples);
        assert_eq!((said[0], said[10]), (0.0, 0.5));
        assert!(said[1..10].windows(2).all(|two| two[0] < two[1]));
    }

    #[test]
    fn a_pause_in_what_is_said_stays_as_it_comes() {
        let mut trim = Trim::new(1000);
        assert!(trim.push(&[0.0; 500]).is_empty());
        assert_eq!(trim.push(&[0.5; 100]).len(), 110);
        // Longer than what is left at the end: told with the next word.
        assert!(trim.push(&[0.0; 300]).is_empty());
        assert_eq!(trim.push(&[0.5; 100]).len(), 400);
        assert!(trim.push(&[0.0; 1000]).is_empty());
    }
}
