//! A trial: a film or a call in the speakers, in a room that isn't there.
//! Is it taken for the user, and is the user heard over it, when the sound
//! of the other applications is taken out of the microphone, and when it
//! isn't, as today?
//!
//! `cargo run --release -p speech --example others -- <models> <what plays.wav> <from second> <folder of a made-up meeting> [late=<ms>] [drift=<millionths>] [music] [apart=<ms>] [quiet] [answering] [known]`
//!
//! The user is the one of the made-up meeting (`meeting_made.rs`). `late` is
//! what the speakers add before the sound comes out, `drift` how much faster
//! the microphone counts, `music` adds some under what plays. `apart` has
//! Aloud speak too, known so much earlier than the rest. `quiet` plays nothing,
//! to know the most there is to understand. `answering` has the hearing told
//! that something plays, as it is of Aloud's own voice. `known` skips today's.

use speech::{
    audio::Cleaner,
    hearing::{Heard, Hearing, Listen},
    models::Models,
};
use std::{cell::RefCell, sync::Arc};

const RATE: usize = 48_000;
const FRAME: usize = RATE / 100;
/// How long what plays is heard alone, then how often the user speaks.
const ALONE: usize = 60 * RATE;
const EVERY: usize = 11 * RATE;

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let [models, plays, from, meeting, rest @ ..] = &arguments[..] else {
        eprintln!("others <models> <what plays.wav> <from> <meeting> [late=] [drift=] [music] [apart=]");
        return;
    };
    let given = |name: &str| {
        rest.iter().find_map(|one| one.strip_prefix(name)).and_then(|n| n.parse::<f32>().ok())
    };
    let from: usize = from.parse().unwrap_or(0) * RATE;
    let mut plays = recording(plays)[from..].to_vec();
    let asked = |name: &str| rest.iter().any(|one| one == name);
    if asked("music") {
        music(&mut plays);
    }
    // The user is as loud beside it as if it were heard.
    let loud = power(&plays).sqrt() * 0.5;
    if asked("quiet") {
        plays.fill(0.0);
    }
    // The longest things the user says in that meeting.
    let user = recording(&format!("{meeting}/user.wav"));
    let said: Vec<serde_json::Value> =
        serde_json::from_str(&std::fs::read_to_string(format!("{meeting}/said.json")).expect("a list"))
            .expect("a list");
    let mut sentences: Vec<(String, Vec<f32>)> = said
        .iter()
        .filter(|one| one["who"] == "U")
        .map(|one| {
            let at = |name: &str| (one[name].as_f64().unwrap_or_default() * RATE as f64) as usize;
            (one["text"].as_str().unwrap_or_default().to_string(), user[at("from")..at("to")].to_vec())
        })
        .filter(|(text, _)| text.split(' ').count() >= 9)
        .collect();
    sentences.truncate(8);
    let try_it = Try {
        late: (given("late=").unwrap_or(0.0) * RATE as f32 / 1000.0) as usize,
        drift: given("drift=").unwrap_or(0.0) / 1e6,
        answering: asked("answering"),
        loud,
        apart: given("apart=").map(|apart| (apart * RATE as f32 / 1000.0) as usize),
    };
    let (plays, sentences) = (Arc::new(plays), Arc::new(sentences));
    let mut tries = Vec::new();
    for known in if asked("known") || asked("quiet") { vec![true] } else { vec![false, true] } {
        for level in [6.0, 0.0, -6.0] {
            let (models, plays, sentences) = (Models::new(models), plays.clone(), sentences.clone());
            tries.push(std::thread::spawn(move || {
                rehearse(&models, &plays, &sentences, known, level, try_it)
            }));
        }
    }
    for one in tries {
        println!("{}", one.join().expect("rehearsed"));
    }
}

#[derive(Clone, Copy)]
struct Try {
    answering: bool,
    loud: f32,
    late: usize,
    drift: f32,
    apart: Option<usize>,
}

/// A chord held, with a beat: enough for the detector to have to choose.
fn music(under: &mut [f32]) {
    let notes = [110.0f32, 164.8, 220.0, 277.2, 329.6];
    let mut seed = 5u32;
    for (n, sample) in under.iter_mut().enumerate() {
        let at = n as f32 / RATE as f32;
        let chord: f32 = notes
            .iter()
            .flat_map(|note| (1..5).map(move |over| (at * note * over as f32 * std::f32::consts::TAU).sin() / over as f32))
            .sum();
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let beat = (-(at * 2.0).fract() * 18.0).exp() * ((seed >> 16) as f32 / 32_768.0 - 1.0);
        *sample += chord * 0.012 + beat * 0.12;
    }
}

struct Room {
    echoes: Vec<(usize, f32)>,
    past: Vec<f32>,
    seed: u32,
}

impl Room {
    fn new(late: usize) -> Self {
        let mut room = Self {
            echoes: vec![(late + RATE * 5 / 1000, 0.5)],
            past: vec![0.0; RATE / 4 + late],
            seed: 11,
        };
        for n in 0..120 {
            let after = late + RATE * 8 / 1000 + n * RATE / 5 / 120;
            let gain = room.noise() * 0.12 * (-(n as f32) / 30.0).exp();
            room.echoes.push((after, gain));
        }
        room
    }

    fn noise(&mut self) -> f32 {
        self.seed = self.seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.seed >> 16) as f32 / 32_768.0 - 1.0
    }

    fn hear(&mut self, played: &[f32]) -> Vec<f32> {
        let from = self.past.len();
        self.past.extend(played.iter().map(|sample| (sample * 1.6).tanh() / 1.6));
        let heard = (from..self.past.len())
            .map(|now| {
                let echo: f32 =
                    self.echoes.iter().map(|(late, gain)| self.past[now - late] * gain).sum();
                echo + self.noise() * 0.001
            })
            .collect();
        self.past.drain(..played.len());
        heard
    }
}

fn power(samples: &[f32]) -> f32 {
    samples.iter().map(|sample| sample * sample).sum::<f32>() / samples.len().max(1) as f32
}

fn recording(file: &str) -> Vec<f32> {
    let wave = sherpa_onnx::Wave::read(file).expect("a recording");
    match wave.sample_rate() {
        rate if rate == RATE as i32 => wave.samples().to_vec(),
        rate => sherpa_onnx::LinearResampler::create(rate, RATE as i32)
            .expect("a resampler")
            .resample(wave.samples(), true),
    }
}

fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|letter: char| !letter.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(Into::into)
        .collect()
}

fn rehearse(
    models: &Models,
    plays: &[f32],
    sentences: &[(String, Vec<f32>)],
    known: bool,
    level: f32,
    Try { late, drift, apart, answering, loud }: Try,
) -> String {
    let mut hearing = Hearing::load(models).expect("the models");
    let mut cleaner = Cleaner::new(RATE as u32, RATE as u32).expect("a cleaner");
    let mut room = Room::new(late);
    let whole = ALONE + sentences.len() * EVERY;
    let own = apart.map(|_| sentences.iter().flat_map(|(_, sound)| sound.clone()).collect::<Vec<_>>());
    let news = RefCell::new(Vec::new());
    let (mut alone, mut false_words) = (0, 0);
    let mut heard_then: Vec<Vec<String>> = vec![Vec::new(); sentences.len()];
    // What the room gives, waiting for the microphone to have counted it.
    let (mut waiting, mut at_mic) = (Vec::<f32>::new(), 0.0f64);
    for at in (0..whole).step_by(FRAME) {
        let other: Vec<f32> = (at..at + FRAME).map(|n| plays[n % plays.len()]).collect();
        let mine = |shift: usize| -> Vec<f32> {
            own.as_ref().map_or(vec![0.0; FRAME], |own| {
                (at..at + FRAME).map(|n| own[(n + shift) % own.len()]).collect()
            })
        };
        let played: Vec<f32> = other.iter().zip(mine(0)).map(|(a, b)| a + b).collect();
        let mut heard = room.hear(&played);
        if at >= ALONE {
            let (which, into) = ((at - ALONE) / EVERY, (at - ALONE) % EVERY);
            let sound = &sentences[which].1;
            let gain = loud * 10f32.powf(level / 20.0) / power(sound).sqrt();
            for (n, there) in heard.iter_mut().enumerate() {
                *there += sound.get((into + n).wrapping_sub(RATE)).unwrap_or(&0.0) * gain;
            }
        }
        if drift != 0.0 {
            waiting.extend(&heard);
            let mut counted = Vec::with_capacity(FRAME + 1);
            while at_mic + 1.0 < waiting.len() as f64 {
                let (before, share) = (at_mic as usize, at_mic.fract() as f32);
                counted.push(waiting[before] * (1.0 - share) + waiting[before + 1] * share);
                at_mic += 1.0 - f64::from(drift);
            }
            waiting.drain(..at_mic as usize);
            at_mic = at_mic.fract();
            heard = counted;
        }
        // Aloud knows its own voice as it hands it to the speakers, and what
        // the others play when the system mixes it, a moment later.
        let own = mine(apart.unwrap_or(0));
        let reference: Vec<f32> = if known {
            other.iter().zip(&own).map(|(a, b)| a + b).collect()
        } else {
            own
        };
        cleaner.played(&reference);
        let clean = cleaner.heard(&heard);
        hearing.take(Listen::Sound(clean), answering || apart.is_some(), &|heard| news.borrow_mut().push(heard));
        for heard in news.borrow_mut().drain(..) {
            if let Heard::Said { text, .. } = heard {
                let found = words(&text);
                if found.is_empty() {
                    continue;
                }
                if at < ALONE {
                    alone += 1;
                    false_words += found.len();
                } else {
                    // Known half a second to two after it is said.
                    let which = (at - ALONE).saturating_sub(RATE) / EVERY;
                    heard_then[which.min(sentences.len() - 1)].extend(found);
                }
            }
        }
    }
    let (mut right, mut total, mut more) = (0, 0, 0);
    for ((said, _), found) in sentences.iter().zip(&heard_then) {
        let said = words(said);
        let same = common(&said, found);
        right += same;
        total += said.len();
        more += found.len() - same;
        if std::env::var_os("SHOW").is_some() {
            println!("{known} {level}: {} | {}", said.join(" "), found.join(" "));
        }
    }
    format!(
        "{} user at {level:>3} dB: over {} s with nobody speaking, {alone:>2} things taken for the user ({false_words:>3} words); then {:>3} % of the user's {total} words understood, {more:>3} others in them",
        if known { "taken out,  " } else { "as today,   " },
        ALONE / RATE,
        100 * right / total.max(1),
    )
}

/// The most words found in both, in the same order.
fn common(one: &[String], other: &[String]) -> usize {
    let mut before = vec![0; other.len() + 1];
    for word in one {
        let mut now = vec![0; other.len() + 1];
        for (at, it) in other.iter().enumerate() {
            now[at + 1] = if word == it { before[at] + 1 } else { before[at + 1].max(now[at]) };
        }
        before = now;
    }
    before[other.len()]
}
