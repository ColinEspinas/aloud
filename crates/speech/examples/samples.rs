//! Packs the recordings of the voices that come with the application.
//!
//! `cargo run -p speech --example samples -- <folder of .wav> crates/speech/samples`
//!
//! Each is called `<en|fr>-<name of the voice>.wav`, in 24 kHz, 16 bits, one
//! channel. What is packed there is in the application once it is built
//! again. See `src/samples.rs`.

use anyhow::{Context as _, bail, ensure};
use speech::{
    Language,
    samples::{RATE, called, pack},
};
use std::path::PathBuf;

/// The sounds of a WAV file.
fn sounds(wav: &[u8]) -> anyhow::Result<Vec<f32>> {
    let number = |at: usize| wav.get(at..at + 4).map(|four| u32::from_le_bytes([four[0], four[1], four[2], four[3]]));
    let mut at = 12;
    loop {
        let long = number(at + 4).context("no sound in it")? as usize;
        let kind = &wav[at..at + 4];
        if kind == b"fmt " {
            let (channels, rate) = (number(at + 8).map(|both| both >> 16), number(at + 12));
            let bits = number(at + 20).map(|both| both >> 16);
            ensure!(
                (channels, rate, bits) == (Some(1), Some(RATE), Some(16)),
                "{channels:?} channels, {rate:?} a second, {bits:?} bits"
            );
        }
        if kind == b"data" {
            let end = (at + 8 + long).min(wav.len());
            let (all, _) = wav[at + 8..end].as_chunks::<2>();
            return Ok(all.iter().map(|two| f32::from(i16::from_le_bytes(*two)) / 32_768.).collect());
        }
        at += 8 + long + long % 2;
    }
}

fn main() -> anyhow::Result<()> {
    let mut folders = std::env::args_os().skip(1).map(PathBuf::from);
    let (from, to) = folders.next().zip(folders.next()).context("a folder of .wav, and where to pack them")?;
    let mut weight = 0;
    for file in std::fs::read_dir(from)? {
        let file = file?.path();
        if file.extension().is_none_or(|kind| kind != "wav") {
            continue;
        }
        let name = file.file_stem().and_then(|name| name.to_str()).context("no name")?;
        let (language, name) = name.split_once('-').context("no language")?;
        let language = match language {
            "en" => Language::English,
            "fr" => Language::French,
            other => bail!("{other} is no language of the voices"),
        };
        let name = called(name, language);
        let sound = sounds(&std::fs::read(&file)?).with_context(|| file.display().to_string())?;
        let packed = pack(&sound);
        weight += packed.len();
        println!("{name}: {:.1} s, {} bytes", sound.len() as f32 / RATE as f32, packed.len());
        std::fs::write(to.join(format!("{name}.adpcm")), packed)?;
    }
    println!("{weight} bytes in all");
    Ok(())
}
