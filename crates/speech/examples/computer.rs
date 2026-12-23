//! Hears the computer for a moment, and says who is in a call.
//!
//! `cargo run -p speech --example computer -- [seconds] [process]`
//!
//! How much sound comes is told, and whether it is all silence, which is what
//! macOS gives to a program it doesn't let hear. Nothing else is looked at,
//! and none of it is kept.

use speech::{
    calls,
    computer::{Computer, RATE, Sound},
};
use std::{
    sync::mpsc::channel,
    time::{Duration, Instant},
};

enum Told {
    Call(Option<calls::Call>),
    Sound(Sound),
}

fn main() {
    let mut arguments = std::env::args().skip(1).map(|n| n.parse::<u32>().ok());
    let seconds = arguments.next().flatten().unwrap_or(5);
    let whose = arguments.next().flatten();
    let (told, came) = channel();
    let telling = told.clone();
    let _watching = calls::watch(move |call| {
        let _ = telling.send(Told::Call(call));
    });
    let began = Instant::now();
    let _computer = Computer::listen(whose, move |sound| {
        let _ = told.send(Told::Sound(sound));
    });
    let lasting = Duration::from_secs(seconds.into());
    let (mut packets, mut samples, mut sounding, mut first) = (0, 0, 0, None);
    while let Ok(told) = came.recv_timeout(lasting.saturating_sub(began.elapsed())) {
        match told {
            Told::Call(call) => println!("{:.2?} in a call: {call:?}", began.elapsed()),
            Told::Sound(Sound::Deaf(why)) => println!("{:.2?} deaf: {why}", began.elapsed()),
            Told::Sound(Sound::Apart(sound) | Sound::Mixed(sound)) => {
                first.get_or_insert(began.elapsed());
                packets += 1;
                samples += sound.len();
                sounding += usize::from(sound.iter().any(|sample| *sample != 0.0));
            }
        }
    }
    println!(
        "first after {first:.0?}, {packets} packets, {:.2} s of sound in {seconds} s, {sounding} of them not silent",
        samples as f64 / f64::from(RATE)
    );
}
