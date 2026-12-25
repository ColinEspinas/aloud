//! What is written of a room heard by one microphone, and who says it. Files
//! only: nothing is opened nor played.
//!
//! `cargo run --release -p speech --example around -- <models> <sound.wav> <from s> <to s> <out.json> [noise]`
//!
//! The sound is at 16 kHz. `noise` is added to it, as loud as that part of
//! how loud people speak, for those who are far to be heard less well.

use sherpa_onnx::Wave;
use speech::{
    hearing::Clean,
    models::Models,
    scribe::{Said, Who, Writing, Wrote},
};
use std::{
    cell::{Cell, RefCell},
    time::{Duration, Instant},
};

const RATE: f32 = 16_000.0;
const FRAME: usize = 1_600;

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let [models, sound, from, to, out, rest @ ..] = &arguments[..] else {
        eprintln!("around <models> <sound.wav> <from s> <to s> <out.json> [noise]");
        return;
    };
    let wave = Wave::read(sound).expect("a recording");
    assert_eq!(wave.sample_rate(), RATE as i32, "its rate");
    let at = |seconds: &String| (seconds.parse::<f32>().expect("seconds") * RATE) as usize;
    let all = wave.samples();
    let mut sound = all[at(from).min(all.len())..at(to).min(all.len())].to_vec();
    // As loud as speech is once the microphone's gain has done its work.
    let mut loud: Vec<f32> = sound.chunks(FRAME).map(loudness).collect();
    loud.sort_by(f32::total_cmp);
    let gain = (0.06 / loud[loud.len() * 85 / 100].max(1e-5)).min(40.0);
    let noise: f32 = rest.first().map_or(0.0, |noise| noise.parse().expect("how loud"));
    let mut seed = 11u32;
    for sample in &mut sound {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let hiss = (seed >> 16) as f32 / 32_768.0 - 1.0;
        *sample = (*sample * gain + hiss * 0.06 * 1.7 * noise).clamp(-1.0, 1.0);
    }
    let mut writing = Writing::load(&Models::new(models)).expect("the models");
    let (said, hears) = (RefCell::<Vec<Said>>::default(), Cell::new(None));
    let now = Cell::new(Duration::ZERO);
    let wrote = |wrote| match wrote {
        Wrote::Said(it) => said.borrow_mut().push(it),
        Wrote::Hears(how) => {
            println!("{:.0} s: {how:?}", now.get().as_secs_f32());
            hears.set(Some(how));
        }
        _ => {}
    };
    let (began, mut slowest) = (Instant::now(), 0.0f32);
    for (n, part) in sound.chunks(FRAME).enumerate() {
        now.set(Duration::from_secs_f32((n + 1) as f32 * FRAME as f32 / RATE));
        writing.take(Who::You, Clean { voice: part.to_vec(), words: part.to_vec() }, now.get());
        loop {
            let one = Instant::now();
            if !writing.write_next(&wrote) {
                break;
            }
            slowest = slowest.max(one.elapsed().as_secs_f32());
        }
        if n % 10 == 0 {
            writing.look(now.get(), &wrote);
        }
    }
    writing.finish(&wrote);
    let said = said.into_inner();
    let words: usize = said.iter().map(|said| said.text.split_whitespace().count()).sum();
    println!(
        "{} lines, {words} words, {:.0} s in {:.1} s, the slowest stretch {slowest:.2} s",
        said.len(),
        sound.len() as f32 / RATE,
        began.elapsed().as_secs_f32(),
    );
    let since = at(from) as f32 / RATE;
    let lines: Vec<_> = said
        .iter()
        .map(|said| {
            let voice = said.voice.as_ref().map(|voice| {
                let bytes = voice.print.to_bytes();
                let numbers = bytes.as_chunks::<4>().0.iter().map(|number| f32::from_le_bytes(*number));
                serde_json::json!({ "id": voice.id, "print": numbers.collect::<Vec<f32>>() })
            });
            serde_json::json!({
                "from": said.from.as_secs_f32() + since,
                "to": said.to.as_secs_f32() + since,
                "text": said.text,
                "voice": voice,
            })
        })
        .collect();
    std::fs::write(out, serde_json::to_string(&lines).expect("written")).expect("a file");
}

fn loudness(sound: &[f32]) -> f32 {
    (sound.iter().map(|sample| sample * sample).sum::<f32>() / sound.len() as f32).sqrt()
}
