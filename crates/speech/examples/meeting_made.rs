//! Makes the sound of a meeting that never was, for `meeting.rs` to be
//! measured on: the others in one file, the user in another, and who said
//! what when. Nothing is played.
//!
//! `cargo run -p speech --example meeting_made -- <models> <script.txt> <folder>`
//!
//! The script's first line is `language voice-A voice-B voice-U`, then
//! `who|seconds after the one before|[language|]words`: less than 0 speaks
//! over the one before.

use speech::{
    Language,
    models::Models,
    voices::{Floor, Manner, Say, Spoken, local},
};
use std::{sync::mpsc::channel, time::Duration};

const RATE: usize = 48_000;

fn main() -> anyhow::Result<()> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let [models, script, folder] = &arguments[..] else {
        anyhow::bail!("meeting_made <models> <script.txt> <folder>");
    };
    let script = std::fs::read_to_string(script)?;
    let mut lines = script.lines().filter(|line| !line.starts_with('#') && !line.is_empty());
    let head: Vec<&str> = lines.next().unwrap_or_default().split(' ').collect();
    let usual = head[0];
    let voices: Vec<i32> = head[1..].iter().filter_map(|n| n.parse().ok()).collect();
    let (told, spoken) = channel();
    let voice = local::start(Models::new(models), Floor::default(), move |spoken| {
        let _ = told.send(spoken);
    })?;
    let mut said = Vec::new();
    let (mut others, mut user) = (Vec::<f32>::new(), Vec::<f32>::new());
    let mut ends = 0usize;
    for (turn, line) in lines.enumerate() {
        let turn = turn as u64 + 1;
        let mut parts = line.splitn(3, '|');
        let who = parts.next().unwrap_or_default();
        let gap: f32 = parts.next().unwrap_or_default().parse()?;
        let mut text = parts.next().unwrap_or_default();
        let mut language = usual;
        if let Some((code, rest)) = text.split_once('|') {
            (language, text) = (code, rest);
        }
        let at = voices["ABU".find(who).unwrap_or_default()];
        // A number is one of the voices of France first when it speaks
        // French, and the same person has another in English.
        voice.send(Say::Manner(Manner {
            language: if language == "fr" { Language::French } else { Language::English },
            speaker: at,
            in_french: at,
            speed: 1.1,
            ..Manner::default()
        }))?;
        voice.send(Say::Piece { turn, text: text.to_string() })?;
        voice.send(Say::End { turn })?;
        let mut sound = Vec::new();
        let mut rate = 24_000;
        loop {
            match spoken.recv_timeout(Duration::from_secs(60))? {
                Spoken::Sound { samples, rate: r, .. } => {
                    rate = r;
                    sound.extend(samples);
                }
                Spoken::Works(_) => {}
                Spoken::Done { .. } => break,
                Spoken::Failed { why, .. } => anyhow::bail!("{why:?}"),
            }
        }
        let sound = sherpa_onnx::LinearResampler::create(rate as i32, RATE as i32)
            .ok_or_else(|| anyhow::anyhow!("no resampler"))?
            .resample(&sound, true);
        // As loud as each other, as a call makes them.
        let power = sound.iter().map(|s| s * s).sum::<f32>() / sound.len() as f32;
        let gain = 0.08 / power.sqrt();
        let begins = (ends as f32 + gap * RATE as f32).max(0.0) as usize;
        ends = begins + sound.len();
        let track = if who == "U" { &mut user } else { &mut others };
        if track.len() < ends {
            track.resize(ends, 0.0);
        }
        for (n, sample) in sound.iter().enumerate() {
            track[begins + n] += sample * gain;
        }
        said.push(serde_json::json!({
            "who": who, "from": begins as f32 / RATE as f32, "to": ends as f32 / RATE as f32,
            "language": language, "text": text,
        }));
    }
    let whole = ends + RATE;
    others.resize(whole, 0.0);
    user.resize(whole, 0.0);
    std::fs::create_dir_all(folder)?;
    sherpa_onnx::write(&format!("{folder}/others.wav"), &others, RATE as i32);
    sherpa_onnx::write(&format!("{folder}/user.wav"), &user, RATE as i32);
    std::fs::write(format!("{folder}/said.json"), serde_json::to_string_pretty(&said)?)?;
    println!("{folder}: {} s, {} lines", whole / RATE, said.len());
    Ok(())
}
