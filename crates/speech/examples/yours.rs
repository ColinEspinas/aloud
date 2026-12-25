//! Measures of how well the user's voice is told from the others', on
//! recordings: files only.
//!
//! `cargo run --release -p speech --example yours -- <what> <models> <list.json> <out.json> [<part> <parts> <noise.wav>]`
//!
//! `list.json` has what was read by whom: `[{ lang, speaker, book, chapter,
//! text, file }]`, the files at 16 kHz. `scores` says how alike two pieces
//! of voice are, by how long they are, alone, in a noise and from far. `room`
//! has the user and others speak near the microphone, and says what is taken
//! for the user's: with their voice known, and without. PACE is how many
//! times faster than it is said it is heard: the times it measures are only
//! right at 1. KINDS has only some of it made: "user,others",
//! and KNOWN only with their voice known.

use serde_json::{Value, json};
use sherpa_onnx::{SileroVadModelConfig, VadModelConfig, VoiceActivityDetector, Wave};
use speech::{
    audio::Cleaner,
    hearing::{Clean, Heard, Hearing, Listen},
    models::{Model, Models},
    prints::{Print, Prints},
    whose::Yours,
};
use std::{
    cell::RefCell,
    collections::BTreeMap,
    time::{Duration, Instant},
};

const SECOND: usize = 16_000;

struct Piece {
    lang: String,
    speaker: String,
    /// The book, then the chapter: read another day, or at another time.
    book: String,
    chapter: String,
    text: String,
    file: String,
}

fn list(file: &str) -> Vec<Piece> {
    let all: Vec<Value> =
        serde_json::from_str(&std::fs::read_to_string(file).expect("a list")).expect("a list");
    let of = |one: &Value, name: &str| match &one[name] {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    };
    all.iter()
        .map(|one| Piece {
            lang: of(one, "lang"),
            speaker: of(one, "speaker"),
            book: of(one, "book"),
            chapter: of(one, "chapter"),
            text: of(one, "text"),
            file: of(one, "file"),
        })
        .collect()
}

fn read(file: &str) -> Vec<f32> {
    Wave::read(file).expect("a recording").samples().to_vec()
}

/// Where someone speaks in it, one after the other.
struct Voiced(VoiceActivityDetector);

impl Voiced {
    fn new(models: &Models) -> Self {
        Self(
            VoiceActivityDetector::create(
                &VadModelConfig {
                    silero_vad: SileroVadModelConfig {
                        model: Some(models.path(Model::Activity).display().to_string()),
                        threshold: 0.5,
                        min_silence_duration: 0.05,
                        min_speech_duration: 0.03,
                        window_size: 512,
                        ..Default::default()
                    },
                    sample_rate: SECOND as i32,
                    num_threads: 1,
                    ..Default::default()
                },
                30.0,
            )
            .expect("a detector"),
        )
    }

    fn of(&self, sound: &[f32]) -> Vec<f32> {
        self.0.reset();
        let mut all = Vec::new();
        for window in sound.as_chunks::<512>().0 {
            self.0.accept_waveform(window);
            if self.0.detected() {
                all.extend(window);
            }
            while !self.0.is_empty() {
                self.0.pop();
            }
        }
        all
    }
}

fn main() {
    let given: Vec<String> = std::env::args().skip(1).collect();
    let [what, models, pieces, out, rest @ ..] = &given[..] else {
        eprintln!("yours <what> <models> <list.json> <out.json> [<part> <parts>]");
        return;
    };
    let number = |at: usize, or: usize| rest.get(at).and_then(|one| one.parse().ok()).unwrap_or(or);
    let models = Models::new(models);
    let pieces = list(pieces);
    let noise = rest.get(2).map(|file| read(file)).unwrap_or_default();
    let result = match what.as_str() {
        "scores" => scores(&models, &pieces, &noise, number(0, 0), number(1, 1)),
        "room" => room(&models, &pieces, &noise, number(0, 0), number(1, 1)),
        other => panic!("{other} isn't a measure"),
    };
    std::fs::write(out, serde_json::to_string(&result).expect("json")).expect("written");
}

/// Those who read, with what they read at each time.
fn people<'a>(pieces: &'a [Piece], lang: &str) -> Vec<(String, Vec<Vec<&'a Piece>>)> {
    let mut all: BTreeMap<&str, BTreeMap<(&str, &str), Vec<&Piece>>> = BTreeMap::new();
    for one in pieces.iter().filter(|one| one.lang == lang) {
        let times = all.entry(&one.speaker).or_default();
        times.entry((&one.book, &one.chapter)).or_default().push(one);
    }
    all.into_iter().map(|(who, times)| (who.to_string(), times.into_values().collect())).collect()
}

/// Everyone learnt from half a minute, then compared with everyone, from what
/// they read at another time.
fn scores(models: &Models, pieces: &[Piece], noise: &[f32], part: usize, parts: usize) -> Vec<Value> {
    let (prints, voiced) = (Prints::load(models).expect("the model"), Voiced::new(models));
    let mut out = Vec::new();
    for lang in ["en", "fr"] {
        let people = people(pieces, lang);
        let people: Vec<_> = people.into_iter().filter(|(_, times)| times.len() > 1).collect();
        let sound = |time: &[&Piece], most: usize| {
            let mut all = Vec::new();
            for one in time {
                if all.len() >= most {
                    break;
                }
                all.extend(voiced.of(&read(&one.file)));
            }
            all.truncate(most);
            all
        };
        let known: Vec<Print> = people
            .iter()
            .map(|(_, times)| {
                let learnt = sound(&times[0], 30 * SECOND);
                let parts: Vec<Print> =
                    learnt.chunks(4 * SECOND).filter(|one| one.len() >= SECOND).filter_map(|one| prints.of(one)).collect();
                Print::of_all(&parts).expect("a print")
            })
            .collect();
        for (at, (_, times)) in people.iter().enumerate() {
            if at % parts != part {
                continue;
            }
            let other = sound(times.last().expect("another time"), 60 * SECOND);
            for long in [0.6f32, 0.8, 1.0, 1.5, 2.0, 3.0, 4.0, 6.0] {
                let size = (long * SECOND as f32) as usize;
                let step = (other.len().saturating_sub(size) / 7).max(size / 2).max(1);
                for from in (0..other.len().saturating_sub(size)).step_by(step) {
                    let near = level(other[from..from + size].to_vec(), 0.0);
                    let far = level(heard_in_a_room(&near, 1.0, from as u32), 0.0);
                    let noisy = |sound: &[f32], by: f32| under(sound, noise, by, from);
                    let ways = [
                        ("near", near.clone()),
                        ("noise 10", noisy(&near, -10.0)),
                        ("noise 5", noisy(&near, -5.0)),
                        ("far", far.clone()),
                        ("far, noise 10", noisy(&far, -10.0)),
                    ];
                    for (way, sound) in ways {
                        let Some(print) = prints.of(&sound) else { continue };
                        let like: Vec<f32> =
                            known.iter().map(|known| (known.like(&print) * 1000.0).round() / 1000.0).collect();
                        out.push(json!({ "lang": lang, "way": way, "at": at, "long": (f64::from(long) * 10.0).round() / 10.0, "like": like }));
                    }
                }
            }
            eprintln!("{lang} {at} of {}", people.len());
        }
    }
    out
}

fn power(sound: &[f32]) -> f32 {
    sound.iter().map(|sample| sample * sample).sum::<f32>() / sound.len().max(1) as f32
}

/// As loud as a voice near a usual microphone, and so many decibels more.
fn level(mut sound: Vec<f32>, more: f32) -> Vec<f32> {
    let parts: Vec<f32> = sound.chunks(320).map(power).collect();
    let most = parts.iter().copied().fold(0.0, f32::max);
    let spoken: Vec<f32> = parts.into_iter().filter(|part| *part > most * 0.004).collect();
    let is = spoken.iter().sum::<f32>() / spoken.len().max(1) as f32;
    let gain = 10f32.powf((more - 28.0) / 20.0) / is.max(1e-9).sqrt();
    sound.iter_mut().for_each(|sample| *sample *= gain);
    sound
}

/// The same with `noise` under it, so many decibels from a voice.
fn under(sound: &[f32], noise: &[f32], by: f32, from: usize) -> Vec<f32> {
    if noise.is_empty() {
        return sound.to_vec();
    }
    let gain = 10f32.powf((by - 28.0) / 20.0) / power(noise).max(1e-9).sqrt();
    sound.iter().enumerate().map(|(at, sample)| sample + noise[(from + at) % noise.len()] * gain).collect()
}

/// In a room that isn't there: what comes from the walls is as loud as what
/// comes straight when `walls` is 1.
fn heard_in_a_room(sound: &[f32], walls: f32, mut seed: u32) -> Vec<f32> {
    let mut chance = || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 16) as f32 / 65_536.0
    };
    // Half a second for it to die down by sixty decibels.
    let echoes: Vec<(usize, f32)> = (0..160)
        .map(|_| {
            let after = chance() * 0.3 + 0.003;
            let gain = (-6.9 * after / 0.5).exp() * if chance() > 0.5 { 1.0 } else { -1.0 };
            ((after * SECOND as f32) as usize, gain)
        })
        .collect();
    let whole = echoes.iter().map(|(_, gain)| gain * gain).sum::<f32>().sqrt();
    (0..sound.len())
        .map(|at| {
            let echo: f32 =
                echoes.iter().filter(|(late, _)| *late <= at).map(|(late, gain)| sound[at - late] * gain).sum();
            sound[at] + echo * walls / whole
        })
        .collect()
}

/// The time this program has worked for, on all of its threads.
fn worked() -> f64 {
    #[cfg(windows)]
    {
        use windows::Win32::{
            Foundation::FILETIME,
            System::Threading::{GetCurrentProcess, GetProcessTimes},
        };
        let mut times = [FILETIME::default(); 4];
        let [made, ended, kernel, user] = &mut times;
        // SAFETY: the handle is this process's own, and the times are there.
        if unsafe { GetProcessTimes(GetCurrentProcess(), made, ended, kernel, user) }.is_ok() {
            let long =
                |time: FILETIME| f64::from(time.dwHighDateTime) * 429.496_729_6 + f64::from(time.dwLowDateTime) * 1e-7;
            return long(times[2]) + long(times[3]);
        }
    }
    0.0
}

/// What was made of a sound.
#[derive(Default)]
struct Made {
    started: usize,
    said: Vec<Value>,
    others: Vec<Value>,
    voices: Vec<Print>,
    /// How long after someone started their first words were shown.
    shown: Vec<f32>,
}

/// Has `sound` heard as it comes, with what Aloud says meanwhile in `says`.
/// `ends` are where someone stops speaking.
fn hears(hearing: &mut Hearing, sound: &[f32], says: Option<&[f32]>, ends: &[usize], known: Option<&Print>) -> Made {
    let pace: f64 = std::env::var("PACE").ok().and_then(|pace| pace.parse().ok()).unwrap_or(1.0);
    // Nothing is timed while it is learnt.
    let pace = if ends.is_empty() { 4.0 * pace } else { pace };
    let mut cleaner = Cleaner::new(SECOND as u32, SECOND as u32).expect("a cleaner");
    let news = RefCell::new(Vec::new());
    let (mut made, mut started, mut shows) = (Made::default(), 0.0, false);
    let (began, mut heard_for) = (Instant::now(), 0usize);
    // What it says waits while someone speaks, and stops at their first words.
    let (mut at_voice, mut paused, mut hushed) = (0, false, false);
    let mut echoes: Vec<f32> = vec![0.0; SECOND / 4];
    let silence = vec![0.0; SECOND * 5 / 2];
    for frame in sound.as_chunks::<160>().0.iter().chain(silence.as_chunks::<160>().0) {
        let mut played = vec![0.0; 160];
        if let Some(says) = says
            && !paused
            && !hushed
            && at_voice + 160 <= says.len()
        {
            played.copy_from_slice(&says[at_voice..at_voice + 160]);
            at_voice += 160;
        }
        echoes.extend(&played);
        let late = echoes.len() - 160;
        let heard: Vec<f32> = (0..160)
            .map(|at| {
                let echo = |after: usize| echoes[late + at - after];
                (frame[at] + 0.4 * echo(560) + 0.12 * echo(1450) - 0.07 * echo(2700)).clamp(-1.0, 1.0)
            })
            .collect();
        echoes.drain(..160);
        cleaner.played(&played);
        let clean: Clean = cleaner.heard(&heard);
        let answers = says.is_some_and(|says| !paused && !hushed && at_voice < says.len());
        hearing.take(Listen::Sound(clean), answers, &|heard| news.borrow_mut().push(heard));
        heard_for += 160;
        let now = heard_for as f32 / SECOND as f32;
        for heard in news.borrow_mut().drain(..) {
            match heard {
                Heard::Started => {
                    made.started += 1;
                    (started, shows, paused) = (now, false, true);
                }
                Heard::Partly(_) => {
                    if !std::mem::replace(&mut shows, true) {
                        made.shown.push(now - started);
                    }
                    hushed = true;
                }
                Heard::Said { text, deciphered_in } => {
                    paused = false;
                    hushed &= !text.is_empty();
                    let ended =
                        ends.iter().rfind(|end| **end < heard_for).map(|end| now - *end as f32 / SECOND as f32);
                    let after = ended.map(|after| after + deciphered_in.as_secs_f32());
                    made.said.push(json!({ "text": text, "at": now, "after": after }));
                }
                Heard::Another { text, print, .. } => {
                    let like = known.zip(print.as_ref()).map(|(known, print)| known.like(print));
                    let long = print.map(|print| print.heard());
                    made.others.push(json!({ "text": text, "at": now, "like": like, "long": long }));
                }
                Heard::Voice(print) => made.voices.push(print),
                _ => {}
            }
        }
        let due = Duration::from_secs_f64(heard_for as f64 / SECOND as f64 / pace);
        std::thread::sleep(due.saturating_sub(began.elapsed()));
    }
    made
}

/// Up to six seconds of it: a sentence of the usual length.
fn sentence(one: &Piece) -> Vec<f32> {
    let sound = read(&one.file);
    sound[..sound.len().min(SECOND * 6)].to_vec()
}

/// The user and others near a microphone, one after the other.
fn room(models: &Models, pieces: &[Piece], noise: &[f32], part: usize, parts: usize) -> Vec<Value> {
    let mut hearing = Hearing::load(models).expect("the models");
    let users: usize = std::env::var("USERS").ok().and_then(|users| users.parse().ok()).unwrap_or(20);
    let mut out = Vec::new();
    for lang in ["en", "fr"] {
        let people = people(pieces, lang);
        let known: Vec<usize> = (0..people.len()).filter(|at| people[*at].1.len() > 1).take(users).collect();
        for (n, at) in known.into_iter().enumerate() {
            if n % parts != part {
                continue;
            }
            // Learnt as the application does, from one time they read.
            let (_, times) = &people[at];
            hearing.take(Listen::Yours(None), false, &|_| ());
            hearing.take(Listen::Learns(true), false, &|_| ());
            let mut learnt = Vec::new();
            for one in &times[0] {
                if learnt.iter().map(Print::heard).sum::<f32>() >= 25.0 {
                    break;
                }
                let mut sound = vec![0.0; SECOND];
                sound.extend(level(sentence(one), 0.0));
                sound.extend(vec![0.0; SECOND]);
                let sound = under(&sound, noise, -25.0, n * 7_919);
                learnt.extend(hears(&mut hearing, &sound, None, &[], None).voices);
            }
            hearing.take(Listen::Learns(false), false, &|_| ());
            let Some(print) = Print::of_all(&learnt) else {
                eprintln!("{lang} {n}: nothing was learnt");
                continue;
            };
            let mine: Vec<&Piece> = times.last().expect("another time").iter().take(4).copied().collect();
            let other = |by: usize| -> Vec<&Piece> {
                people[(at + by) % people.len()].1[0].iter().take(4).copied().collect()
            };
            let (theirs, voice) = (other(7), other(3));
            let near = |one: &Piece| heard_in_a_room(&level(sentence(one), 0.0), 0.2, 5);
            let far = |one: &Piece, more: f32| level(heard_in_a_room(&sentence(one), 1.0, 9), more);
            let kinds = ["user", "others", "others -20", "one after the other", "user over it", "others over it"];
            let only = std::env::var("KINDS").unwrap_or_default();
            for kind in kinds.into_iter().filter(|kind| only.is_empty() || only.split(',').any(|one| one == *kind)) {
                let (mut sound, mut ends) = (vec![0.0; SECOND * 3 / 2], Vec::new());
                let mut adds = |spoken: Vec<f32>, rest: f32| {
                    sound.extend(spoken);
                    ends.push(sound.len());
                    sound.extend(vec![0.0; (rest * SECOND as f32) as usize]);
                };
                let (mut said, mut around) = (Vec::new(), Vec::new());
                match kind {
                    "user" | "user over it" => {
                        for one in &mine {
                            adds(near(one), 2.2);
                            said.push(one.text.as_str());
                        }
                    }
                    "one after the other" => {
                        for (mine, theirs) in mine.iter().zip(&theirs) {
                            adds(far(theirs, -6.0), 0.15);
                            adds(near(mine), 0.6);
                            adds(far(theirs, -6.0), 2.2);
                            said.push(mine.text.as_str());
                            around.extend([theirs.text.as_str(); 2]);
                        }
                    }
                    _ => {
                        let more = kind.rsplit(' ').next().and_then(|more| more.parse().ok()).unwrap_or(0.0);
                        for one in &theirs {
                            adds(far(one, more), 2.2);
                            around.push(one.text.as_str());
                        }
                    }
                }
                let sound = under(&sound, noise, -22.0, n * 40_009);
                let says: Vec<f32> = voice.iter().flat_map(|one| level(read(&one.file), 4.0)).collect();
                let says = kind.ends_with("over it").then_some(&says[..]);
                let without = std::env::var_os("KNOWN").is_none();
                for knows in [false, true].into_iter().filter(|knows| *knows || without) {
                    let yours = knows.then(|| Yours { print: print.clone(), stricter: 0.0, others: Vec::new() });
                    hearing.take(Listen::Yours(yours), false, &|_| ());
                    let before = worked();
                    let made = hears(&mut hearing, &sound, says, &ends, Some(&print));
                    out.push(json!({
                        "lang": lang, "user": n, "kind": kind, "knows": knows, "learnt": print.heard(),
                        "said": made.said, "others": made.others, "started": made.started, "shown": made.shown,
                        "is": said, "around": around, "long": sound.len() as f32 / SECOND as f32,
                        "worked": worked() - before,
                    }));
                }
            }
            eprintln!("{lang} {n}");
        }
    }
    out
}
