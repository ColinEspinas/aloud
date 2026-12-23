//! Has recordings heard as the application hears its user, and writes what
//! was understood of each: to compare recognisers, or ways to use one.
//!
//! `cargo run --release -p speech --example hearing -- <models> <folder of .wav> [live [others.wav]]`
//!
//! With `live` the sound comes at the pace of a microphone, for the delays to
//! be those of the application. With a second recording, notes are taken of it
//! meanwhile, as in a meeting.

use speech::{
    hearing::{Clean, Heard, Hearing, Listen, RATE},
    models::Models,
    scribe::{Scribe, Who, Wrote},
};
use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, Instant},
};

/// What a microphone gives at once: 10 ms.
const FRAME: usize = RATE as usize / 100;

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let (Some(models), Some(folder)) = (arguments.first(), arguments.get(1)) else {
        eprintln!("hearing <models> <folder of .wav> [live [others.wav]]");
        return;
    };
    let live = arguments.get(2).is_some_and(|how| how == "live");
    let models = Models::new(models);
    let mut hearing = Hearing::load(&models).expect("the models");
    static WRITTEN: AtomicUsize = AtomicUsize::new(0);
    let notes = arguments.get(3).map(|others| takes_notes(others, models));
    let mut files: Vec<PathBuf> = std::fs::read_dir(folder)
        .expect("a folder")
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "wav"))
        .collect();
    files.sort();
    let mut seed = 11u32;
    // The faint noise of a quiet room.
    let mut room = |lasting: usize| -> Vec<f32> {
        (0..lasting)
            .map(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                ((seed >> 16) as f32 / 32_768.0 - 1.0) * 0.0005
            })
            .collect()
    };
    let list = PathBuf::from(folder);
    let list = list.file_name().expect("a name").to_string_lossy();
    let mut out = Vec::new();
    for file in files {
        let sound = [room(RATE as usize), recording(&file), room(RATE as usize * 3 / 2)].concat();
        let news = RefCell::new(Vec::new());
        let began = Instant::now();
        let (mut words, mut late, mut partly) = (Vec::new(), Vec::new(), 0);
        for (at, frame) in sound.chunks(FRAME).enumerate() {
            if live {
                let due = Duration::from_millis(10 * (at as u64 + 1));
                std::thread::sleep(due.saturating_sub(began.elapsed()));
            }
            let clean = Clean {
                voice: frame.to_vec(),
                words: frame.to_vec(),
            };
            hearing.take(Listen::Sound(clean), false, &|heard| news.borrow_mut().push(heard));
            for heard in news.borrow_mut().drain(..) {
                match heard {
                    Heard::Partly(_) => partly += 1,
                    Heard::Said { text, deciphered_in } => {
                        words.push(text);
                        late.push(deciphered_in.as_millis() as u64);
                    }
                    _ => {}
                }
            }
        }
        out.push(serde_json::json!({
            "file": format!("{list}/{}", file.file_name().expect("a name").to_string_lossy()),
            "hyp": words.join(" ").trim(),
            "last": late.last(),
            "late": late,
            "partly": partly,
        }));
    }
    println!("{}", serde_json::to_string_pretty(&out).expect("written"));
    if notes.is_some() {
        eprintln!("{} lines were written down meanwhile", WRITTEN.load(Ordering::Relaxed));
    }

    /// Has notes taken of `others`, again and again, at the pace it is said.
    fn takes_notes(others: &str, models: Models) -> Scribe {
        let sound = recording(others.as_ref());
        let scribe = Scribe::start(models, |wrote| {
            WRITTEN.fetch_add(usize::from(matches!(wrote, Wrote::Said(_))), Ordering::Relaxed);
        })
        .expect("started");
        let ear = scribe.ear();
        std::thread::spawn(move || {
            let began = Instant::now();
            for (at, frame) in sound.chunks(FRAME).cycle().enumerate() {
                std::thread::sleep(Duration::from_millis(10 * at as u64).saturating_sub(began.elapsed()));
                ear.hear(Who::Others, Clean { voice: frame.to_vec(), words: frame.to_vec() });
            }
        });
        scribe
    }
}

/// The sound of `file`, at [`RATE`].
fn recording(file: &Path) -> Vec<f32> {
    let wave = sherpa_onnx::Wave::read(&file.display().to_string()).expect("a recording");
    if wave.sample_rate() == RATE as i32 {
        return wave.samples().to_vec();
    }
    sherpa_onnx::LinearResampler::create(wave.sample_rate(), RATE as i32)
        .expect("a resampler")
        .resample(wave.samples(), true)
}
