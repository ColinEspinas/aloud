//! Measures the voices of this computer as the application uses them: how
//! soon each speaks, how far ahead of itself it stays, and whether the
//! recogniser reads back what was said.
//!
//! `cargo run --release -p speech --example voices -- <models folder> [<folder for the sounds>]`

use sherpa_onnx::{LinearResampler, write};
use speech::{
    Language,
    deciphering::Recogniser,
    hearing::RATE,
    models::Models,
    voices::{Floor, Manner, Say, Spoken, local},
};
use std::{
    sync::mpsc::channel,
    time::{Duration, Instant},
};

const FIGURES: [&str; 4] = [
    "Sure,",
    "The meeting is at 3:30 pm on March 3, 2027, and the ticket costs $42.50.",
    "It is 54°F in Lyon, with an 80% chance of rain.",
    "Version 1.4.2 weighs 45 MB, and the 21st file is 1,234 lines long.",
];
const SAID: [&str; 6] = [
    "Oui,",
    "J'ai trouvé trois messages, et le dernier vient d'Ana.",
    "La réunion est à 15h30, le 3 mars 2027, et le billet coûte 42,50 €.",
    "Voilà : « Mode sombre » est activé dans les réglages.",
    "Je n'ai rien envoyé pour l'instant, dites-moi si je continue.",
    "Il fait 12 °C à Lyon, avec 80 % de chances de pluie.",
];

fn main() -> anyhow::Result<()> {
    let mut arguments = std::env::args().skip(1);
    let models = Models::new(arguments.next().unwrap_or_else(|| ".models".into()));
    let folder = arguments.next();
    let ears = Recogniser::load(&models).ok_or_else(|| anyhow::anyhow!("no recogniser"))?;
    let (told, spoken) = channel();
    let floor = Floor::default();
    let voice = local::start(models, floor, move |spoken| {
        let _ = told.send((Instant::now(), spoken));
    })?;
    let mut turn = 0;
    for (language, voiced, name) in [
        (Language::French, 0, "Estelle"),
        (Language::French, 1, "Fabien"),
        (Language::French, 2, "Voice 1"),
        (Language::English, 0, "Voice 1 en"),
    ] {
        let asked = Instant::now();
        voice.send(Say::Manner(Manner {
            language,
            in_french: voiced,
            speaker: voiced,
            ..Manner::default()
        }))?;
        // An empty turn ends once the engine is loaded.
        turn += 1;
        voice.send(Say::End { turn })?;
        spoken.recv_timeout(Duration::from_secs(30))?;
        println!("{name}: ready in {:?}", asked.elapsed());
        let said = match language {
            Language::French => &SAID[..],
            Language::English => &FIGURES[..],
        };
        for (at, text) in said.iter().enumerate() {
            turn += 1;
            let asked = Instant::now();
            voice.send(Say::Piece {
                turn,
                text: text.to_string(),
            })?;
            voice.send(Say::End { turn })?;
            let (mut first, mut sound, mut rate) = (None, Vec::new(), 24_000);
            // The silence heard while waiting for more of it.
            let mut late = Duration::ZERO;
            loop {
                match spoken.recv_timeout(Duration::from_secs(30))? {
                    (when, Spoken::Sound { samples, rate: r, .. }) => {
                        let start: Instant = *first.get_or_insert(when);
                        let played = Duration::from_secs_f32(sound.len() as f32 / r as f32);
                        late = late.max(when.duration_since(start).saturating_sub(played));
                        rate = r;
                        sound.extend(samples);
                    }
                    (_, Spoken::Works(_)) => {}
                    (_, Spoken::Done { .. }) => break,
                    (_, Spoken::Failed { why, .. }) => anyhow::bail!("{why:?}"),
                }
            }
            let whole = asked.elapsed();
            let long = Duration::from_secs_f32(sound.len() as f32 / rate as f32);
            let first = first.map(|first| first.duration_since(asked)).unwrap_or_default();
            if let Some(folder) = &folder {
                write(&format!("{folder}/{name} {at}.wav"), &sound, rate as i32);
            }
            let heard = LinearResampler::create(rate as i32, RATE as i32)
                .map(|resampler| ears.decipher(&resampler.resample(&sound, true)))
                .unwrap_or_default();
            println!(
                "  first {:>4} ms, whole {:>4} ms for {:>4} ms, late {:>3} ms | {heard}",
                first.as_millis(),
                whole.as_millis(),
                long.as_millis(),
                late.as_millis()
            );
        }
    }
    Ok(())
}
