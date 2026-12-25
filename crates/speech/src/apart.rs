//! Who says what in a sound that has several people in it: those around a
//! table, heard by one microphone, or the other side of a call.
//!
//! - In each stretch, [`Apart`] finds who speaks when, and what each voice is
//!   known by. The sound is let go of then, as always.
//! - Once it is all over, [`sorts`] tells which of all those voices are one
//!   person's. It is sure of itself then, and not before: what is told
//!   meanwhile is a guess.

use crate::{
    hearing::RATE,
    models::{Model, Models},
    prints::{Print, Prints},
};
use sherpa_onnx::{
    FastClusteringConfig, OfflineSpeakerDiarization, OfflineSpeakerDiarizationConfig,
    OfflineSpeakerSegmentationModelConfig, OfflineSpeakerSegmentationPyannoteModelConfig,
    SpeakerEmbeddingExtractorConfig,
};

/// How unlike two voices of one stretch are at least, for the engine. Two of
/// the same person are sorted out at the end, two people as one never are.
const UNLIKE: f32 = 0.5;
/// The shortest it tells apart, and the silence someone goes on after.
const SHORTEST: f32 = 0.2;
const GOES_ON: f32 = 0.3;

/// How many seconds of a voice there are at least for it to begin a person.
/// With less, it is only given to one.
const BEGINS: f32 = 2.0;
/// How alike two groups of voices are to be one person's, on the average of
/// all that is in them: when nobody said how many people there are, and when
/// it is known, as the smallest groups are then left out. Measured on two
/// meetings heard by the microphone on the table, where values around these
/// give the same.
const ALIKE: f32 = 0.3;
const ALIKE_TOLD: f32 = 0.4;
/// Nor are two groups one person's when they are less alike than this part of
/// how alike each is within itself: some people sound like each other. In
/// rooms made of 34 public voices, that keeps apart the two in a hundred that
/// were taken for one.
const WITHIN: f32 = 0.5;
/// How much someone says to be a person, when nobody said how many there are:
/// so many seconds, or this part of all that is said when that is less.
const SAYS: f32 = 10.0;
const PART: f32 = 0.05;
/// How many times it looks again at who each voice is the closest to.
const ROUNDS: usize = 3;

/// One of those who speak in a stretch.
#[derive(Clone, Debug, PartialEq)]
pub struct Speaker {
    pub print: Print,
    /// From when to when they do, in seconds.
    pub spoken: Vec<(f32, f32)>,
}

/// Tells who speaks when in a sound.
pub struct Apart {
    engine: OfflineSpeakerDiarization,
    prints: Prints,
}

impl Apart {
    /// `None` when its models aren't there.
    pub fn load(models: &Models) -> Option<Self> {
        // The engine ends the program when a file isn't there.
        if !models.has(Model::Turns) || !models.has(Model::Speaker) {
            return None;
        }
        let engine = OfflineSpeakerDiarization::create(&OfflineSpeakerDiarizationConfig {
            segmentation: OfflineSpeakerSegmentationModelConfig {
                pyannote: OfflineSpeakerSegmentationPyannoteModelConfig {
                    model: models.file(Model::Turns, "model.onnx"),
                    ..Default::default()
                },
                num_threads: 1,
                ..Default::default()
            },
            embedding: SpeakerEmbeddingExtractorConfig {
                model: Some(models.path(Model::Speaker).display().to_string()),
                num_threads: 2,
                ..Default::default()
            },
            clustering: FastClusteringConfig {
                num_clusters: -1,
                threshold: UNLIKE,
                ..Default::default()
            },
            min_duration_on: SHORTEST,
            min_duration_off: GOES_ON,
        })?;
        Some(Self { engine, prints: Prints::load(models)? })
    }

    /// Who speaks in `sound`, at [`RATE`]. Those of whom there is too little
    /// aren't in it.
    pub fn of(&self, sound: &[f32]) -> Vec<Speaker> {
        // The engine ends the program for a sound that isn't one.
        if sound.len() < RATE as usize / 2 || !sound.iter().all(|sample| sample.is_finite()) {
            return Vec::new();
        }
        let Some(found) = self.engine.process(sound) else { return Vec::new() };
        let found = found.sort_by_start_time();
        let mut who: Vec<i32> = found.iter().map(|part| part.speaker).collect();
        who.sort_unstable();
        who.dedup();
        let at = |seconds: f32| ((seconds * RATE as f32) as usize).min(sound.len());
        who.into_iter()
            .filter_map(|who| {
                let own = found.iter().filter(|part| part.speaker == who);
                let spoken: Vec<(f32, f32)> = own.map(|part| (part.start, part.end)).collect();
                let theirs: Vec<f32> =
                    spoken.iter().flat_map(|(from, to)| &sound[at(*from)..at(*to)]).copied().collect();
                Some(Speaker { print: self.prints.of(&theirs)?, spoken })
            })
            .collect()
    }
}

/// Which person each of `voices` is, by a number: they are as many as `people`
/// at most when that is known. Nobody is told from the others by what they
/// say, only by how they sound.
pub fn sorts(voices: &[&Print], people: Option<usize>) -> Vec<usize> {
    let begin: Vec<usize> = {
        let long: Vec<usize> = (0..voices.len()).filter(|at| voices[*at].heard() >= BEGINS).collect();
        if long.is_empty() { (0..voices.len()).collect() } else { long }
    };
    let groups = links(voices, &begin, people);
    let mut centres: Vec<Print> =
        groups.iter().filter_map(|group| Print::of_all(group.iter().map(|at| voices[*at]))).collect();
    if centres.is_empty() {
        return vec![0; voices.len()];
    }
    let mut round = 0;
    loop {
        let closest = |voice: &&Print| {
            let like = |at: &usize| centres[*at].like(voice);
            (0..centres.len()).max_by(|one, other| like(one).total_cmp(&like(other))).unwrap_or(0)
        };
        let of: Vec<usize> = voices.iter().map(closest).collect();
        if round == ROUNDS {
            return of;
        }
        round += 1;
        for (at, centre) in centres.iter_mut().enumerate() {
            let theirs = begin.iter().filter(|voice| of[**voice] == at).map(|voice| voices[*voice]);
            if let Some(all) = Print::of_all(theirs) {
                *centre = all;
            }
        }
    }
}

/// Puts together those of `begin` that sound alike, the most alike first: the
/// groups that are people, the one who speaks most first.
fn links(voices: &[&Print], begin: &[usize], people: Option<usize>) -> Vec<Vec<usize>> {
    let many = begin.len();
    let mut groups: Vec<Vec<usize>> = begin.iter().map(|at| vec![*at]).collect();
    let mut long: Vec<f32> = begin.iter().map(|at| voices[*at].heard()).collect();
    // How alike all of one group is to all of another, each pair of voices
    // for as long as they are.
    let mut like: Vec<Vec<f32>> = begin
        .iter()
        .map(|one| begin.iter().map(|other| voices[*one].like(voices[*other]) * voices[*one].heard() * voices[*other].heard()).collect())
        .collect();
    // The same within each, a voice left out with itself: nothing is known of
    // a group of one.
    let mut within: Vec<(f32, f32)> = vec![(0.0, 0.0); many];
    let mut left: Vec<usize> = (0..many).collect();
    // How alike two groups are, when they may be one person's.
    let alike = |one: usize, other: usize, like: &[Vec<f32>], long: &[f32], within: &[(f32, f32)]| {
        let alike = like[one][other] / (long[one] * long[other]);
        let own = |at: usize| (within[at].1 > 0.0).then(|| WITHIN * within[at].0 / within[at].1);
        let both = own(one).zip(own(other));
        if both.is_some_and(|(one, other)| alike < one.min(other)) { f32::MIN } else { alike }
    };
    let closest = |of: usize, left: &[usize], like: &[Vec<f32>], long: &[f32], within: &[(f32, f32)]| {
        let others = left.iter().filter(|other| **other != of).map(|other| (alike(of, *other, like, long, within), *other));
        others.max_by(|one, other| one.0.total_cmp(&other.0)).unwrap_or((f32::MIN, of))
    };
    // The closest to each is kept: hours of talk are sorted in a moment.
    let mut near: Vec<(f32, usize)> = left.iter().map(|at| closest(*at, &left, &like, &long, &within)).collect();
    let least = if people.is_some() { ALIKE_TOLD } else { ALIKE };
    while left.len() > people.unwrap_or(1).max(1) {
        let most = left.iter().max_by(|one, other| near[**one].0.total_cmp(&near[**other].0)).copied();
        let Some(one) = most.filter(|one| near[*one].0 >= least) else { break };
        let other = near[one].1;
        let taken = std::mem::take(&mut groups[other]);
        groups[one].extend(taken);
        within[one].0 += within[other].0 + 2.0 * like[one][other];
        within[one].1 += within[other].1 + 2.0 * long[one] * long[other];
        long[one] += long[other];
        for third in 0..many {
            let both = like[one][third] + like[other][third];
            (like[one][third], like[third][one]) = (both, both);
        }
        left.retain(|at| *at != other);
        for at in left.iter().copied() {
            if at == one || near[at].1 == one || near[at].1 == other {
                near[at] = closest(at, &left, &like, &long, &within);
            } else {
                let now = alike(at, one, &like, &long, &within);
                if now > near[at].0 {
                    near[at] = (now, one);
                }
            }
        }
    }
    left.sort_by(|one, other| long[*other].total_cmp(&long[*one]));
    match people {
        Some(people) => left.truncate(people.max(1)),
        None => {
            let all: f32 = long.iter().zip(&groups).filter(|(_, group)| !group.is_empty()).map(|(long, _)| long).sum();
            let least = SAYS.min(PART * all);
            let first = left.first().copied();
            left.retain(|at| long[*at] >= least || Some(*at) == first);
        }
    }
    left.into_iter().map(|at| std::mem::take(&mut groups[at])).collect()
}

/// What was said by one of the speakers of a stretch without a stop.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Turn {
    /// Which of them.
    pub who: usize,
    pub words: std::ops::Range<usize>,
}

/// Who says each of the words of a stretch, given when each is said: those of
/// one person that follow each other are one turn. `None` when it is all from
/// one, or from nobody it can tell.
pub(crate) fn turns(words: &[(f32, f32)], speakers: &[Speaker]) -> Option<Vec<Turn>> {
    if speakers.len() < 2 || words.is_empty() {
        return None;
    }
    let who = |(from, to): &(f32, f32)| {
        let at = (from + to) / 2.0;
        // Where two speak at once, the one who says less: their words are in
        // the middle of the other's.
        let near = |(from, to): &(f32, f32)| ((from - at).max(at - to).max(0.0), to - from);
        let all = speakers.iter().enumerate();
        let all = all.flat_map(|(who, speaker)| speaker.spoken.iter().map(move |part| (near(part), who)));
        all.min_by(|(one, _), (other, _)| one.0.total_cmp(&other.0).then(one.1.total_cmp(&other.1))).map_or(0, |(_, who)| who)
    };
    let mut of: Vec<usize> = words.iter().map(who).collect();
    // One word alone in the middle of someone's is theirs.
    for at in 1..of.len().saturating_sub(1) {
        if of[at - 1] == of[at + 1] {
            of[at] = of[at - 1];
        }
    }
    let mut turns: Vec<Turn> = Vec::new();
    for (at, who) in of.into_iter().enumerate() {
        match turns.last_mut() {
            Some(last) if last.who == who => last.words.end = at + 1,
            _ => turns.push(Turn { who, words: at..at + 1 }),
        }
    }
    Some(turns)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prints::tests::voice;

    /// One that is `part` of the voice `at`, and for the rest a sound of its
    /// own.
    fn near(at: usize, part: f32, own: usize, heard: f32) -> Print {
        voice(at, 1.0).closer_to(&voice(own, 1.0), 1.0 - part).lasting(heard)
    }

    #[test]
    fn voices_that_sound_alike_are_one_person_and_a_few_words_are_none() {
        let (lina, tom) = ([near(0, 0.6, 10, 8.0), near(0, 0.6, 11, 6.0)], [near(1, 0.6, 12, 5.0), near(1, 0.6, 13, 4.0)]);
        let (short, noise) = (near(1, 0.7, 14, 0.8), voice(20, 2.5));
        let all = [&lina[0], &tom[0], &short, &lina[1], &noise, &tom[1]];
        let of = sorts(&all, None);
        assert_eq!((of[0], of[1], of[2]), (of[3], of[5], of[1]));
        assert_ne!(of[0], of[1]);
        // Told how many they are, the smallest is let go of.
        let of = sorts(&all, Some(2));
        assert_eq!(of.iter().max(), Some(&1));
        assert_eq!(sorts(&all, Some(9)).len(), 6);
        assert_eq!(sorts(&all, Some(1)), [0; 6]);
    }

    #[test]
    fn two_who_sound_like_each_other_are_two_people() {
        // As alike as 0.35, and each of them much more like themselves.
        let like = |own: usize| {
            let one = voice(own, 1.0).closer_to(&voice(9, 1.0), 0.425);
            move |other: usize| one.closer_to(&voice(other, 1.0), 0.25).lasting(4.0)
        };
        let (lina, tom) = (like(0), like(1));
        let all = [lina(10), tom(11), lina(12), tom(13), lina(14), tom(15)];
        let (own, other) = (all[0].like(&all[2]), all[0].like(&all[1]));
        assert!(own > 0.7 && other > ALIKE && other < WITHIN * own, "{own} {other}");
        assert_eq!(sorts(&all.each_ref(), None), [0, 1, 0, 1, 0, 1]);
    }

    #[test]
    fn there_may_be_nobody_or_too_little_of_everyone() {
        assert!(sorts(&[], None).is_empty() && sorts(&[], Some(3)).is_empty());
        let (one, other) = (voice(1, 0.5), voice(2, 0.7));
        assert_ne!(sorts(&[&one, &other], None)[0], sorts(&[&one, &other], None)[1]);
        assert_eq!(sorts(&[&one], None), [0]);
    }

    fn speaker(at: usize, spoken: &[(f32, f32)]) -> Speaker {
        Speaker { print: voice(at, 2.0), spoken: spoken.to_vec() }
    }

    #[test]
    fn a_stretch_is_cut_where_another_speaks() {
        let words: Vec<(f32, f32)> = (0..10).map(|n| (n as f32 * 0.4, n as f32 * 0.4 + 0.3)).collect();
        let turns = |speakers: &[Speaker]| -> Option<Vec<(usize, usize, usize)>> {
            Some(super::turns(&words, speakers)?.into_iter().map(|turn| (turn.who, turn.words.start, turn.words.end)).collect())
        };
        assert_eq!(turns(&[speaker(1, &[(0.0, 2.0)]), speaker(2, &[(2.1, 4.0)])]), Some(vec![(0, 0, 5), (1, 5, 10)]));
        // Said over the other, for more than a word.
        let over = turns(&[speaker(1, &[(0.0, 4.0)]), speaker(2, &[(1.2, 1.9)])]);
        assert_eq!(over, Some(vec![(0, 0, 3), (1, 3, 5), (0, 5, 10)]));
        let word = turns(&[speaker(1, &[(0.0, 4.0)]), speaker(2, &[(1.2, 1.5)])]);
        assert_eq!(word, Some(vec![(0, 0, 10)]));
        // One alone has it all, as nobody does.
        assert_eq!((turns(&[speaker(1, &[(0.0, 1.0)])]), turns(&[])), (None, None));
    }
}
