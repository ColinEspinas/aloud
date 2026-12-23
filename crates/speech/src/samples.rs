//! What the voices sound like: a recording of each comes with the
//! application, for the user to hear those that aren't downloaded, or that
//! their computer can't run. The voices of ElevenLabs have theirs at an
//! address.
//!
//! Those that come with the application are packed four bits a sound (IMA
//! ADPCM), a quarter of what they would weigh: `examples/samples.rs` packs
//! them.

use crate::Language;
use std::{io::Read as _, sync::Arc, time::Duration};

/// How many sounds a second the recordings that come with the application
/// have.
pub const RATE: u32 = 24_000;
/// How many bars a recording is drawn with.
pub const BARS: usize = 56;

/// A recording of a voice.
#[derive(Clone, Debug, PartialEq)]
pub struct Sample {
    pub sound: Arc<[f32]>,
    pub rate: u32,
    /// How loud it is all along, from 0 to 1.
    pub bars: [f32; BARS],
}

impl Sample {
    pub fn new(sound: Vec<f32>, rate: u32) -> Self {
        Self {
            bars: bars(&sound),
            sound: sound.into(),
            rate,
        }
    }

    /// How long it lasts, in seconds.
    pub fn long(&self) -> f32 {
        self.sound.len() as f32 / self.rate.max(1) as f32
    }
}

// Those of `samples/`, by what they are called.
include!(concat!(env!("OUT_DIR"), "/samples.rs"));

/// What the recording of the voice called `name`, speaking `language`, is
/// called: in letters that every system writes the same.
pub fn called(name: &str, language: Language) -> String {
    let plain: String = name
        .chars()
        .map(|letter| match letter {
            'à' | 'â' => 'a',
            'ç' => 'c',
            'è' | 'é' | 'ê' | 'ë' => 'e',
            'î' | 'ï' => 'i',
            'ô' => 'o',
            'ù' | 'û' => 'u',
            other => other,
        })
        .collect();
    format!("{}-{plain}", language.pick("en", "fr"))
}

/// Whether there is a recording of the voice called `name`, speaking
/// `language`.
pub fn has(name: &str, language: Language) -> bool {
    packed(&called(name, language)).is_some()
}

/// That recording.
pub fn of(name: &str, language: Language) -> Option<Sample> {
    Some(Sample::new(unpack(packed(&called(name, language))?), RATE))
}

/// The recording at `address`, in MP3, as ElevenLabs keeps them. Waits on
/// the network. `None` when there is none, or nothing that can be played.
pub fn at(address: &str) -> Option<Sample> {
    /// One is a few hundred thousand: what is far larger isn't one.
    const LARGEST: u64 = 8_000_000;
    const PATIENCE: Duration = Duration::from_secs(20);
    if !address.starts_with("https://") {
        return None;
    }
    let answer = ureq::get(address).timeout(PATIENCE).call().ok()?;
    let mut bytes = Vec::new();
    answer.into_reader().take(LARGEST).read_to_end(&mut bytes).ok()?;
    from_mp3(&bytes)
}

fn from_mp3(bytes: &[u8]) -> Option<Sample> {
    /// Longer than that, a recording is cut.
    const LONGEST: usize = 30;
    let decoded = nanomp3::decode_all::<f32>(bytes);
    let channels = decoded.channels? as usize;
    let sound: Vec<f32> = decoded
        .samples
        .chunks_exact(channels)
        .take(decoded.sample_rate as usize * LONGEST)
        .map(|sounds| sounds.iter().sum::<f32>() / channels as f32)
        .collect();
    (!sound.is_empty() && decoded.sample_rate > 0).then(|| Sample::new(sound, decoded.sample_rate))
}

/// How loud `sound` is, in as many parts as there are bars, the loudest
/// being 1.
fn bars(sound: &[f32]) -> [f32; BARS] {
    let mut bars = [0.; BARS];
    for (at, bar) in bars.iter_mut().enumerate() {
        let part = &sound[at * sound.len() / BARS..(at + 1) * sound.len() / BARS];
        if !part.is_empty() {
            *bar = (part.iter().map(|sound| sound * sound).sum::<f32>() / part.len() as f32).sqrt();
        }
    }
    let loudest = bars.iter().copied().fold(0., f32::max);
    if loudest > 0. {
        bars.iter_mut().for_each(|bar| *bar /= loudest);
    }
    bars
}

/// How far a step goes, from the finest to the coarsest: the table of IMA
/// ADPCM.
const STEPS: [i32; 89] = [
    7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60, 66, 73,
    80, 88, 97, 107, 118, 130, 143, 157, 173, 190, 209, 230, 253, 279, 307, 337, 371, 408, 449,
    494, 544, 598, 658, 724, 796, 876, 963, 1060, 1166, 1282, 1411, 1552, 1707, 1878, 2066, 2272,
    2499, 2749, 3024, 3327, 3660, 4026, 4428, 4871, 5358, 5894, 6484, 7132, 7845, 8630, 9493,
    10442, 11487, 12635, 13899, 15289, 16818, 18500, 20350, 22385, 24623, 27086, 29794, 32767,
];

/// Where a recording is as it is unpacked: the last sound, and the step.
#[derive(Clone, Copy, Default)]
struct Place {
    sound: i32,
    step: usize,
}

impl Place {
    /// Where four bits go from here.
    fn after(self, code: u8) -> Self {
        const MOVES: [isize; 8] = [-1, -1, -1, -1, 2, 4, 6, 8];
        let step = STEPS[self.step];
        let size = usize::from(code & 7);
        let far = (step >> 3)
            + if code & 4 > 0 { step } else { 0 }
            + if code & 2 > 0 { step >> 1 } else { 0 }
            + if code & 1 > 0 { step >> 2 } else { 0 };
        let far = if code & 8 > 0 { -far } else { far };
        Self {
            sound: (self.sound + far).clamp(-32_768, 32_767),
            step: self.step.saturating_add_signed(MOVES[size]).min(STEPS.len() - 1),
        }
    }
}

/// The sounds that [`pack`] packed.
fn unpack(packed: &[u8]) -> Vec<f32> {
    let mut place = Place::default();
    packed
        .iter()
        .flat_map(|byte| [byte & 15, byte >> 4])
        .map(|code| {
            place = place.after(code);
            place.sound as f32 / 32_768.
        })
        .collect()
}

/// Packs `sound`, at [`RATE`], a byte for two of it.
///
/// Among the ways to say it, the nearest over all is kept: some that begin
/// farther end nearer.
pub fn pack(sound: &[f32]) -> Vec<u8> {
    const WAYS: usize = 24;
    /// A way to say what came so far, and how far from it it is.
    struct Way {
        place: Place,
        far: f64,
        /// Its last step, among `steps`.
        last: usize,
    }
    let mut steps: Vec<(usize, u8)> = Vec::new();
    let mut ways = vec![Way { place: Place::default(), far: 0., last: usize::MAX }];
    // Two sounds a byte: silence fills the last one.
    let whole = sound.iter().copied().chain((sound.len() % 2 == 1).then_some(0.));
    for sound in whole {
        let wanted = f64::from(sound.clamp(-1., 1.)) * 32_768.;
        let mut next: Vec<(Place, f64, usize, u8)> = ways
            .iter()
            .flat_map(|way| {
                (0..16).map(move |code| {
                    let place = way.place.after(code);
                    let off = f64::from(place.sound) - wanted;
                    (place, way.far + off * off, way.last, code)
                })
            })
            .collect();
        next.sort_by(|a, b| a.1.total_cmp(&b.1));
        ways.clear();
        for (place, far, last, code) in next {
            let same = |way: &Way| way.place.sound == place.sound && way.place.step == place.step;
            if ways.iter().any(same) {
                continue;
            }
            steps.push((last, code));
            ways.push(Way { place, far, last: steps.len() - 1 });
            if ways.len() == WAYS {
                break;
            }
        }
    }
    let mut codes = Vec::new();
    let mut at = ways.first().map_or(usize::MAX, |way| way.last);
    while let Some((before, code)) = steps.get(at) {
        codes.push(*code);
        at = *before;
    }
    codes.reverse();
    codes.chunks(2).map(|two| two[0] | two[1] << 4).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::voices::known;
    use std::f32::consts::TAU;

    /// How much of `sound` is left out of `heard`, in decibels below it.
    fn below(sound: &[f32], heard: &[f32]) -> f32 {
        let power = |all: &mut dyn Iterator<Item = f32>| all.map(|sound| sound * sound).sum::<f32>();
        let off = power(&mut sound.iter().zip(heard).map(|(sound, heard)| sound - heard));
        10. * (power(&mut sound.iter().copied()) / off).log10()
    }

    /// A sound that rises, falls and changes of pitch, as a voice does.
    fn voice_like(seconds: f32) -> Vec<f32> {
        (0..(seconds * RATE as f32) as usize)
            .map(|at| {
                let now = at as f32 / RATE as f32;
                let pitch = 140. + 30. * (now * 3.).sin();
                let loud = 0.4 * (now * 7.).sin().abs();
                let turn = now * pitch * TAU;
                loud * (turn.sin() + 0.4 * (4. * turn).sin()) / 1.4
            })
            .collect()
    }

    #[test]
    fn what_is_packed_sounds_the_same_and_weighs_a_quarter() {
        let sound = voice_like(0.5);
        let packed = pack(&sound);
        assert_eq!(packed.len(), sound.len() / 2);
        assert!(below(&sound, &unpack(&packed)) > 25.);
    }

    #[test]
    fn an_odd_sound_more_is_kept() {
        assert_eq!(unpack(&pack(&[0.1, 0.2, 0.3])).len(), 4);
        assert!(pack(&[]).is_empty());
    }

    #[test]
    fn the_bars_are_as_loud_as_the_sound_and_the_loudest_is_whole() {
        let mut sound = vec![0.; BARS * 10];
        sound[..10].fill(0.25);
        sound[10..20].fill(-0.5);
        let bars = bars(&sound);
        assert_eq!((bars[0], bars[1], bars[2]), (0.5, 1., 0.));
        // Silence, and less than a sound for each.
        assert_eq!(super::bars(&[]), [0.; BARS]);
        assert_eq!(super::bars(&[0.; 3]), [0.; BARS]);
    }

    #[test]
    fn every_voice_of_any_computer_can_be_heard_in_the_languages_it_speaks() {
        let all = known::LIGHT.iter().map(|voice| (voice, Language::English));
        let all = all.chain(known::LIGHT.iter().map(|voice| (voice, Language::French)));
        for (voice, language) in all.chain(known::FRANCE.iter().map(|voice| (voice, Language::French))) {
            let sample = of(voice.name, language).expect(voice.name);
            assert!((3. ..8.).contains(&sample.long()), "{} lasts {}", voice.name, sample.long());
            assert!(sample.bars.contains(&1.));
        }
        // Those speak French only.
        assert_eq!(of("Estelle", Language::English), None);
        assert_eq!(of("Nobody", Language::French), None);
    }

    #[test]
    fn every_voice_of_a_graphics_card_can_be_heard_or_none() {
        let all = known::NATURAL.iter().flat_map(|voice| Language::ALL.map(|l| (voice.name, l)));
        let there = all.filter(|(name, language)| has(name, *language)).count();
        assert!([0, known::NATURAL.len() * 2].contains(&there), "{there} of them");
        assert_eq!(called("Inès", Language::French), "fr-Ines");
    }

    #[test]
    fn an_mp3_is_read_as_long_as_it_is() {
        // A frame of silence, at 64 kbit/s, 44.1 kHz, one channel.
        let mut frame = vec![0xff, 0xfb, 0x50, 0xc0];
        frame.resize(208, 0);
        let sample = from_mp3(&frame.repeat(40)).expect("read");
        assert_eq!(sample.rate, 44_100);
        assert!((0.9..1.1).contains(&sample.long()), "{}", sample.long());
        assert_eq!(sample.bars, [0.; BARS]);
    }

    #[test]
    fn only_a_recording_is_played() {
        assert_eq!(from_mp3(b"<html>not found</html>"), None);
        assert_eq!(from_mp3(&[]), None);
        // Nothing is asked in the clear.
        assert_eq!(at("http://example.com/voice.mp3"), None);
    }
}
