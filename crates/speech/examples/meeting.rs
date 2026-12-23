//! What is written of a meeting from two sounds, the microphone and what the
//! computer plays, how well and at what cost. Files only: nothing is opened
//! nor played.
//!
//! `cargo run --release -p speech --example meeting -- <models> <folder> <headset|speakers|plain> <out> [times]`
//!
//! The folder has `others.wav` and `user.wav` (see `meeting_made.rs`). With
//! `speakers`, a room carries the others into the microphone; `plain` is the
//! same without their sound taken out, to see what that would give. `times`
//! says the meeting again and again, for the memory over hours.

use sherpa_onnx::{LinearResampler, Wave};
use speech::{
    audio::Cleaner,
    computer::Sound,
    hearing::Clean,
    models::Models,
    scribe::{Said, Who, Writing, Wrote},
};
use std::{
    cell::RefCell,
    time::{Duration, Instant},
};

const RATE: usize = 48_000;
const FRAME: usize = RATE / 100;

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let [models, folder, how, out, rest @ ..] = &arguments[..] else {
        eprintln!("meeting <models> <folder> <headset|speakers|plain> <out> [times]");
        return;
    };
    let times: usize = rest.first().and_then(|n| n.parse().ok()).unwrap_or(1);
    let others = recording(&format!("{folder}/others.wav"));
    let user = recording(&format!("{folder}/user.wav"));
    let whole = others.len().max(user.len());
    let mut writing = Writing::load(&Models::new(models)).expect("the models");
    let mut cleaner = Cleaner::new(RATE as u32, RATE as u32).expect("a cleaner");
    let plain = LinearResampler::create(RATE as i32, 16_000).expect("a resampler");
    let mut room = Room::new();
    let said: RefCell<Vec<Said>> = RefCell::default();
    let wrote = |wrote| {
        if let Wrote::Said(it) = wrote {
            said.borrow_mut().push(it);
        }
    };
    let (began, worked_before) = (Instant::now(), worked());
    let (mut deciphering, mut slowest) = (Duration::ZERO, 0.0f32);
    println!("before: {}", memory());
    for turn in 0..times {
        for at in (0..whole).step_by(FRAME) {
            let frame = |of: &[f32]| -> Vec<f32> {
                (at..at + FRAME).map(|n| of.get(n).copied().unwrap_or(0.0)).collect()
            };
            let played = frame(&others);
            let echo = room.hear(&played, how != "headset");
            // As loud in the microphone as a person half a metre away.
            let heard: Vec<f32> =
                echo.iter().zip(frame(&user)).map(|(echo, user)| echo + user * 0.5).collect();
            let now = Duration::from_secs_f64((turn * whole + at + FRAME) as f64 / RATE as f64);
            // This program plays nothing.
            cleaner.played(&[0.0; FRAME]);
            writing.take(Who::Others, cleaner.others(Sound::Apart(played)), now);
            let clean = if how == "plain" {
                let words = plain.resample(&heard, false);
                Clean { voice: words.clone(), words }
            } else {
                cleaner.heard(&heard)
            };
            writing.take(Who::You, clean, now);
            loop {
                let (before, asked) = (worked(), Instant::now());
                if !writing.write_next(&wrote) {
                    break;
                }
                slowest = slowest.max(asked.elapsed().as_secs_f32());
                deciphering += worked() - before;
            }
        }
        if times > 1 {
            println!(
                "{:>4} min: {}, processor {:.1} %",
                (turn + 1) * whole / RATE / 60,
                memory(),
                100.0 * (worked() - worked_before).as_secs_f32()
                    / ((turn + 1) * whole) as f32
                    * RATE as f32
            );
        }
    }
    writing.finish(&wrote);
    let lasted = (times * whole) as f32 / RATE as f32;
    let all = (worked() - worked_before).as_secs_f32();
    println!(
        "{folder} {how}: {lasted:.0} s of meeting in {:.0} s; processor {all:.1} s, {:.1} % of one core: {:.1} for the words, {:.1} for the rest; the slowest stretch {slowest:.2} s; {}",
        began.elapsed().as_secs_f32(),
        100.0 * all / lasted,
        100.0 * deciphering.as_secs_f32() / lasted,
        100.0 * (all - deciphering.as_secs_f32()) / lasted,
        memory(),
    );
    let lines: Vec<_> = said
        .into_inner()
        .into_iter()
        .filter(|said| said.from.as_secs_f32() < whole as f32 / RATE as f32)
        .map(|said| {
            serde_json::json!({
                "source": format!("{:?}", said.who),
                "from": said.from.as_secs_f32(),
                "to": said.to.as_secs_f32(),
                "text": said.text,
            })
        })
        .collect();
    let written = serde_json::to_string_pretty(&lines).expect("written");
    std::fs::write(format!("{out}.json"), written).expect("a file");
}

/// The room of `room.rs`.
struct Room {
    echoes: Vec<(usize, f32)>,
    past: Vec<f32>,
    seed: u32,
}

impl Room {
    fn new() -> Self {
        let mut room = Self {
            echoes: vec![(RATE * 35 / 1000, 0.5)],
            past: vec![0.0; RATE / 4],
            seed: 11,
        };
        for n in 0..120 {
            let late = RATE * 38 / 1000 + n * RATE / 5 / 120;
            let gain = room.noise() * 0.12 * (-(n as f32) / 30.0).exp();
            room.echoes.push((late, gain));
        }
        room
    }

    fn noise(&mut self) -> f32 {
        self.seed = self.seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.seed >> 16) as f32 / 32_768.0 - 1.0
    }

    fn hear(&mut self, played: &[f32], aloud: bool) -> Vec<f32> {
        let from = self.past.len();
        self.past.extend(played.iter().map(|sample| (sample * 1.6).tanh() / 1.6));
        let heard = (from..self.past.len())
            .map(|now| {
                let echo: f32 = if aloud {
                    self.echoes.iter().map(|(late, gain)| self.past[now - late] * gain).sum()
                } else {
                    0.0
                };
                echo + self.noise() * 0.001
            })
            .collect();
        self.past.drain(..played.len());
        heard
    }
}

fn recording(file: &str) -> Vec<f32> {
    let wave = Wave::read(file).expect("a recording");
    let samples = wave.samples();
    if wave.sample_rate() == RATE as i32 {
        return samples.to_vec();
    }
    LinearResampler::create(wave.sample_rate(), RATE as i32)
        .expect("a resampler")
        .resample(samples, true)
}

/// The processor's time this program took, all threads together.
#[cfg(windows)]
fn worked() -> Duration {
    use windows::Win32::{
        Foundation::FILETIME,
        System::Threading::{GetCurrentProcess, GetProcessTimes},
    };
    let mut times = [FILETIME::default(); 4];
    let [made, ended, kernel, user] = &mut times;
    // SAFETY: each is a place to write a time in.
    let _ = unsafe { GetProcessTimes(GetCurrentProcess(), made, ended, kernel, user) };
    let of = |time: &FILETIME| {
        (u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime)) * 100
    };
    Duration::from_nanos(of(kernel) + of(user))
}

#[cfg(windows)]
fn memory() -> String {
    use windows::Win32::System::{
        ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX},
        Threading::GetCurrentProcess,
    };
    let mut counters = PROCESS_MEMORY_COUNTERS_EX::default();
    // SAFETY: the size given is the one of what is written in.
    let _ = unsafe {
        GetProcessMemoryInfo(
            GetCurrentProcess(),
            (&raw mut counters).cast::<PROCESS_MEMORY_COUNTERS>(),
            size_of_val(&counters) as u32,
        )
    };
    format!("{} MB, {} its own", counters.WorkingSetSize >> 20, counters.PrivateUsage >> 20)
}

#[cfg(not(windows))]
fn worked() -> Duration {
    Duration::ZERO
}

#[cfg(not(windows))]
fn memory() -> String {
    String::new()
}
