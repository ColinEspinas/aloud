//! Plays the voice in a room that isn't there, into a microphone that isn't
//! either: does it hear itself, and does it hear the user over itself?
//!
//! `cargo run --release -p speech --example room -- <models> <voice.wav> <user.wav>`

use speech::{
    audio::Cleaner,
    hearing::{Heard, Hearing, Listen},
    models::Models,
};
use std::{cell::RefCell, sync::Arc};

const RATE: usize = 48_000;
const FRAME: usize = RATE / 100;
/// When the user begins to speak, in frames.
const BEGINS: usize = 500;
const LASTS: usize = 1250;

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let [models, voice, user] = &arguments[..] else {
        eprintln!("room <models> <voice.wav> <user.wav>");
        return;
    };
    let voice = Arc::new(recording(voice));
    let user = Arc::new(recording(user));
    // How loud the user is beside the voice, as the microphone hears both,
    // and how much the microphone makes of it.
    let tries: Vec<_> = [
        (None, 1.0),
        (Some(0.0), 1.0),
        (Some(-6.0), 1.0),
        (Some(-12.0), 1.0),
        (Some(0.0), 0.2),
        (Some(-6.0), 0.2),
        (Some(-6.0), 0.1),
    ]
    .into_iter()
    .map(|(level, gain)| {
        let (models, voice, user) = (Models::new(models), voice.clone(), user.clone());
        std::thread::spawn(move || rehearse(&models, &voice, &user, level, gain))
    })
    .collect();
    for one in tries {
        println!("{}", one.join().expect("rehearsed"));
    }
}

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

    fn hear(&mut self, played: &[f32]) -> Vec<f32> {
        let from = self.past.len();
        self.past.extend(played.iter().map(|s| (s * 1.6).tanh() / 1.6));
        let heard = (from..self.past.len())
            .map(|now| {
                let echo: f32 = self.echoes.iter().map(|(late, gain)| self.past[now - late] * gain).sum();
                self.seed = self.seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                echo + ((self.seed >> 16) as f32 / 32_768.0 - 1.0) * 0.001
            })
            .collect();
        self.past.drain(..played.len());
        heard
    }
}

fn power(samples: &[f32]) -> f32 {
    samples.iter().map(|sample| sample * sample).sum::<f32>() / samples.len() as f32
}

fn recording(file: &str) -> Vec<f32> {
    let wave = sherpa_onnx::Wave::read(file).expect("a recording");
    let step = wave.sample_rate() as f32 / RATE as f32;
    let samples = wave.samples();
    (0..(samples.len() as f32 / step) as usize - 1)
        .map(|at| {
            let from = at as f32 * step;
            let (before, share) = (from as usize, from.fract());
            samples[before] * (1.0 - share) + samples[before + 1] * share
        })
        .collect()
}

/// The voice stops when it is told to, a moment later as devices do.
fn rehearse(models: &Models, voice: &[f32], user: &[f32], level: Option<f32>, made: f32) -> String {
    let mut hearing = Hearing::load(models).expect("the models");
    let mut cleaner = Cleaner::new(RATE as u32, RATE as u32).expect("a cleaner");
    let mut room = Room::new();
    // As loud, beside the voice in the microphone, as `level` says.
    let gain = level.map_or(0.0, |level| {
        10f32.powf(level / 20.0) * (power(voice) * 0.25 / power(user)).sqrt()
    });
    let (mut paused, mut over, mut at) = (false, false, 0);
    let who = level.map_or("nobody".into(), |level| format!("{level:+} dB"));
    let mut out = format!("{who:>8} x{made}:");
    let news = RefCell::new(Vec::new());
    for frame in 0..LASTS {
        let silent = paused || over;
        let played: Vec<f32> = (0..FRAME)
            .map(|n| if silent { 0.0 } else { voice[(at + n) % voice.len()] })
            .collect();
        if !silent {
            at += FRAME;
        }
        let mut heard = room.hear(&played);
        if frame >= BEGINS {
            for (n, there) in heard.iter_mut().enumerate() {
                *there += user.get((frame - BEGINS) * FRAME + n).unwrap_or(&0.0) * gain;
            }
        }
        for heard in &mut heard {
            *heard *= made;
        }
        cleaner.played(&played);
        let clean = cleaner.heard(&heard);
        hearing.take(Listen::Sound(clean), !silent, &|heard| news.borrow_mut().push(heard));
        for heard in news.borrow_mut().drain(..) {
            let when = (frame as f32 - BEGINS as f32) / 100.0;
            match heard {
                Heard::Started => {
                    out += &format!(" [{when:.2} started]");
                    paused = true;
                }
                Heard::Partly(text) if text.chars().any(char::is_alphanumeric) => over = true,
                Heard::Said { text, .. } => {
                    out += &format!(" [{when:.2} {text:?}]");
                    paused = false;
                }
                _ => {}
            }
        }
    }
    out
}
