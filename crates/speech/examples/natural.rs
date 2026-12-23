//! Measures the voices of a graphics card as the application uses them: how
//! soon each speaks in both languages, warm and after a silence, how soon it
//! stops, and whether the recogniser reads back what was said.
//!
//! `cargo run --release -p speech --example natural -- <models folder> <recogniser's folder> [<folder for the sounds>]`

use sherpa_onnx::{LinearResampler, write};
use speech::{
    Language,
    deciphering::Recogniser,
    hearing::RATE,
    models::Models,
    voices::{Floor, Manner, Say, Spoken, known::NATURAL, natural},
};
use std::{
    sync::mpsc::{Receiver, Sender, channel},
    thread::sleep,
    time::{Duration, Instant},
};

const SAID: [[&str; 4]; 2] = [
    [
        "Sure, I'm opening your calendar now.",
        "I found three files that changed last night. Do you want me to open them?",
        "The meeting is at 3:30 pm on March 3, and the ticket costs $42.50.",
        "Done, the message is sent.",
    ],
    [
        "D'accord, j'ouvre votre agenda.",
        "J'ai trouvé trois fichiers modifiés hier soir. Tu veux que je les ouvre ?",
        "La réunion est à 15h30, le 3 mars, et le billet coûte 42,50 €.",
        "C'est fait, le message est envoyé.",
    ],
];

struct Trial {
    say: Sender<Say>,
    spoken: Receiver<(Instant, Spoken)>,
    turn: u64,
}

/// How a piece was said.
struct Heard {
    /// How long before its first sound.
    first: Duration,
    whole: Duration,
    /// The longest wait for more of it once it began.
    late: Duration,
    sound: Vec<f32>,
    rate: u32,
}

impl Trial {
    fn say(&mut self, text: &str) -> anyhow::Result<Heard> {
        self.turn += 1;
        let turn = self.turn;
        let asked = Instant::now();
        self.say.send(Say::Piece { turn, text: text.into() })?;
        self.say.send(Say::End { turn })?;
        let (mut first, mut late) = (None, Duration::ZERO);
        let (mut sound, mut rate) = (Vec::new(), 24_000);
        loop {
            match self.spoken.recv_timeout(Duration::from_secs(30))? {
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
        Ok(Heard {
            first: first.unwrap_or(asked).duration_since(asked),
            whole: asked.elapsed(),
            late,
            sound,
            rate,
        })
    }
}

fn main() -> anyhow::Result<()> {
    let mut arguments = std::env::args().skip(1);
    let models = Models::new(arguments.next().unwrap_or_else(|| ".models".into()));
    let ears = arguments.next().unwrap_or_else(|| ".models".into());
    let folder = arguments.next();
    let ears = Recogniser::load(&Models::new(ears)).ok_or_else(|| anyhow::anyhow!("no recogniser"))?;
    println!("a card that can: {}", natural::has_card());
    println!("all is there: {}", natural::speaks(&models));
    let (told, spoken) = channel();
    let floor = Floor::default();
    let asked = Instant::now();
    let voice = natural::start(models, floor.clone(), move |spoken| {
        let _ = told.send((Instant::now(), spoken));
    })?;
    voice.say.send(Say::Manner(Manner::default()))?;
    while voice.is_loading() {
        sleep(Duration::from_millis(20));
    }
    println!("loaded after {:.1?}", asked.elapsed());
    let mut trial = Trial {
        say: voice.say.clone(),
        spoken,
        turn: 0,
    };
    for (at, known) in NATURAL.iter().enumerate() {
        for (language, texts) in Language::ALL.into_iter().zip(&SAID) {
            println!("{} {}", known.name, language.code());
            trial.say.send(Say::Manner(Manner {
                language,
                natural: at as i32,
                natural_in_french: at as i32,
                ..Manner::default()
            }))?;
            for (n, text) in texts.iter().enumerate() {
                let heard = trial.say(text)?;
                let long = heard.sound.len() as f32 / heard.rate as f32;
                let read = LinearResampler::create(heard.rate as i32, RATE as i32)
                    .map(|resampler| ears.decipher(&resampler.resample(&heard.sound, true)))
                    .unwrap_or_default();
                println!(
                    "  first {:>4} ms, whole {:>4} ms for {long:.1} s, late {:>3} ms | {read}",
                    heard.first.as_millis(),
                    heard.whole.as_millis(),
                    heard.late.as_millis()
                );
                if let Some(folder) = &folder {
                    let file = format!("{folder}/{}-{}-{n}.wav", language.code(), known.name);
                    write(&file, &heard.sound, heard.rate as i32);
                }
            }
        }
    }
    for (language, texts) in Language::ALL.into_iter().zip(&SAID) {
        trial.say.send(Say::Manner(Manner { language, ..Manner::default() }))?;
        for woken in [false, true] {
            let mut firsts = Vec::new();
            for text in texts {
                sleep(Duration::from_secs(10));
                if woken {
                    // The user begins to speak, then the agent thinks.
                    trial.say.send(Say::Soon)?;
                    sleep(Duration::from_secs(4));
                }
                firsts.push(trial.say(text)?.first.as_millis());
            }
            let how = if woken { ", told that it will speak" } else { "" };
            println!("{} after 10 s of silence{how}: first {firsts:?} ms", language.code());
        }
    }
    // Cut in the middle of a sentence, then asked for another.
    let turn = trial.turn + 1;
    trial.say.send(Say::Piece { turn, text: SAID[1][1].repeat(3) })?;
    trial.spoken.recv_timeout(Duration::from_secs(10))?;
    let cut = Instant::now();
    floor.give(turn + 1);
    trial.turn = turn;
    trial.say.send(Say::Soon)?;
    let heard = {
        // What was on its way when it was cut.
        sleep(Duration::from_millis(1));
        while trial.spoken.try_recv().is_ok() {}
        trial.say(SAID[1][0])?
    };
    println!("cut, then the next answer {:?} later", cut.elapsed() - heard.whole + heard.first);
    drop(trial);
    let asked = Instant::now();
    drop(voice);
    sleep(Duration::from_millis(500));
    println!("let go of {:.1?} ago", asked.elapsed());
    Ok(())
}
