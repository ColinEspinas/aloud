//! Its own settings, changed by saying it: "speak slower", "ask me before
//! everything", "use the other microphone".
//!
//! The agent writes `/setting speed slower`. The name and what it is to be
//! are checked here against what each accepts: anything else is told back to
//! it, with what can be. What takes some of the user's protection away takes
//! their own words, and their yes.

use crate::{
    library::fold,
    settings::{Asks, Listens, Orb, Pace, Place, Reading, Settings, Voice},
};
use agents::ConfigOption;
use serde_json::{Map, Value};
use speech::{
    Language,
    audio::Device,
    voices::known::{FRANCE, Known, LIGHT, NATURAL},
};

/// How the agent is told of what the application itself does when it writes a
/// line for it: this, and what [`crate::remembers`] and [`crate::library`] keep.
pub const WORDS: &str = r##"

What the user wants of you from now on, and not just in this answer (how you talk, whether you ask before you act, what to keep in mind), is done by a line you write yourself, alone, among your words, with no tool. They never see nor write these lines: they are shown what came of it, and can undo it. Agreeing changes nothing, only the line does. Write it as soon as they ask, without asking back, and never otherwise.
/setting speed slower   or faster. Also: length short, long; answers spoken, written; asks always, important, never (before you act); language; microphone other. /setting alone shows you the rest: voice, name, pauses, windows never looked at, colors, place...
/remember "my sister is Ada"   in their own words and language, for every conversation. /forget "my sister", or everything
/resume "yesterday's, the invoices"   takes you back to an earlier conversation, by what they say of it. It ends your message
Told "speak slower, and keep in mind that my sister is Ada", write:
Sure.
/setting speed slower
/remember "my sister is Ada"
Asked what was said, or to go on with something, that you know nothing of, as "what were we saying about Rome?", "last time?" or "back to Rome", write only:
/resume "what we were saying about Rome"

So is what goes on while they do something else: only the line, no tool first. They are told of it once it is there:
/behind "the window's title" "Filling in the form" "all there is to know"   another agent does a task in that window, and theirs stays in front. It knows only what you write here, so give it every name and figure
/when "the window's title" has "100 %" "The export is over"   tells them this once that is so. Or: lacks "Exporting", closes, still. Or, in place of a window, file "C:\film.mp4", program "ffmpeg"
/remind 15:00 "Call Lina"   or 20m, 1h30m, tomorrow 9:00, friday 9:00, 2027-01-12 9:00
/when "the window's title" still then "read its answer, and tell them"   with then, it is you who go on once it has come, shown the screen as it is. The same for all of these, and for /remind 1m then "look whether it answered"
/end "Call Lina"   ends one of these, by its name
Never make them wait while you wait for something yourself, as a page, a build or the answer of another session: they may speak at any moment, and you wouldn't hear them. No sleep, no looking again and again. Write a /when or a /remind with then, say in a few words that you'll see to it, and end there. Still is the sign of a page or a session that is done.
Told "while I finish this mail, sign Ada Byron up for the club", with the club's form in another window, bring nothing to the front: they are writing. Write only:
I'll do it behind.
/behind "Club - Sign up" "Signing Ada up" "Sign Ada Byron up for the club with this form"
Told the same without "while" or "meanwhile", they wait for it: do it yourself, in front."##;

/// English, then French.
type Words = [&'static str; 2];

/// A setting that is one of a few things.
struct Choice {
    /// As the agent writes it.
    name: &'static str,
    /// As the user reads it.
    called: Words,
    values: &'static [(&'static str, Words)],
    is: fn(&Settings) -> usize,
    put: fn(&mut Settings, usize),
}

const ON: &[(&str, Words)] = &[("off", ["no", "non"]), ("on", ["yes", "oui"])];
/// The paces of the voice, from the slowest: the usual one is in the middle.
const SPEEDS: [f32; 7] = [0.7, 0.8, 0.9, 1.05, 1.1, 1.15, 1.2];
/// The silences that end what the user says.
const PAUSES: [u64; 3] = [300, 400, 900];
/// The most letters of a name, and of a manner to talk in.
const LONGEST_NAME: usize = 24;
const LONGEST_STYLE: usize = 200;

/// The one that says whether it answers aloud or in writing.
pub const ANSWERS: &str = "answers";

const CHOICES: &[Choice] = &[
    Choice {
        name: ANSWERS,
        called: ["Answers", "Réponses"],
        values: &[("spoken", ["aloud", "à voix haute"]), ("written", ["in writing", "par écrit"])],
        is: |settings| usize::from(settings.writes),
        put: |settings, at| settings.writes = at == 1,
    },
    Choice {
        name: "length",
        called: ["Answers", "Réponses"],
        values: &[("short", ["short", "courtes"]), ("long", ["with more details", "plus détaillées"])],
        is: |settings| usize::from(settings.reading == Reading::Everything),
        put: |settings, at| settings.reading = [Reading::Short, Reading::Everything][at],
    },
    Choice {
        name: "language",
        called: ["Language", "Langue"],
        values: &[("english", ["English", "anglais"]), ("french", ["French", "français"])],
        is: |settings| usize::from(settings.manner.language == Language::French),
        put: |settings, at| settings.manner.language = Language::ALL[at],
    },
    Choice {
        name: "pauses",
        called: ["Your pauses", "Vos pauses"],
        values: &[("short", ["quick", "vif"]), ("normal", ["normal", "normal"]), ("long", ["patient", "patient"])],
        is: |settings| nearest(&PAUSES.map(|pause| pause as f32), settings.patience as f32),
        put: |settings, at| settings.patience = PAUSES[at],
    },
    Choice {
        name: "interrupts",
        called: ["Talk over the voice", "L'interrompre en parlant"],
        values: ON,
        is: |settings| usize::from(settings.interruptible),
        put: |settings, at| settings.interruptible = at == 1,
    },
    Choice {
        name: "listens",
        called: ["Listens", "Écoute"],
        values: &[
            ("always", ["always", "toujours"]),
            ("name", ["when you say its name", "quand vous dites son nom"]),
            ("key", ["while you hold its key", "quand vous tenez sa touche"]),
        ],
        is: |settings| settings.listens as usize,
        put: |settings, at| settings.listens_when([Listens::Always, Listens::Named, Listens::Held][at]),
    },
    Choice {
        name: "screen",
        called: ["See and act", "Voir et agir"],
        values: ON,
        is: |settings| usize::from(settings.acts),
        put: |settings, at| settings.acts = at == 1,
    },
    Choice {
        name: "asks",
        called: ["Asks you first", "Vous demande avant"],
        values: &[
            ("important", ["what is important", "ce qui est important"]),
            ("always", ["always", "toujours"]),
            ("never", ["never", "jamais"]),
        ],
        is: |settings| settings.asks as usize,
        put: |settings, at| settings.asks = [Asks::Risky, Asks::Always, Asks::Never][at],
    },
    Choice {
        name: "spoken-yes",
        called: ["A yes out loud", "Un oui à voix haute"],
        values: ON,
        is: |settings| usize::from(settings.approves_aloud),
        put: |settings, at| settings.approves_aloud = at == 1,
    },
    Choice {
        name: "pace",
        called: ["Pace on the screen", "Rythme à l'écran"],
        values: &[("calm", ["calm", "posé"]), ("normal", ["normal", "normal"]), ("fast", ["fast", "rapide"])],
        is: |settings| settings.pace as usize,
        put: |settings, at| settings.pace = [Pace::Calm, Pace::Usual, Pace::Fast][at],
    },
    Choice {
        name: "theme",
        called: ["Colors", "Couleurs"],
        values: &[("system", ["the system's", "du système"]), ("light", ["light", "claires"]), ("dark", ["dark", "sombres"])],
        is: |settings| ["system", "light", "dark"].iter().position(|theme| *theme == settings.theme).unwrap_or(0),
        put: |settings, at| settings.theme = ["system", "light", "dark"][at].into(),
    },
    Choice {
        name: "ball",
        called: ["Companion", "Compagnon"],
        values: &[
            ("drop", ["Drop", "Drop"]),
            ("veil", ["Veil", "Veil"]),
            ("mochi", ["Mochi", "Mochi"]),
            ("nebula", ["Nebula", "Nebula"]),
        ],
        is: |settings| settings.orb as usize,
        put: |settings, at| settings.orb = [Orb::Drop, Orb::Veil, Orb::Mochi, Orb::Nebula][at],
    },
    Choice {
        name: "place",
        called: ["On your screen", "Sur votre écran"],
        values: &[
            ("top-left", ["top left", "en haut à gauche"]),
            ("top", ["top", "en haut"]),
            ("top-right", ["top right", "en haut à droite"]),
            ("left", ["left", "à gauche"]),
            ("right", ["right", "à droite"]),
            ("bottom-left", ["bottom left", "en bas à gauche"]),
            ("bottom", ["bottom", "en bas"]),
            ("bottom-right", ["bottom right", "en bas à droite"]),
        ],
        is: |settings| Place::ALL.iter().position(|place| *place == placed(settings)).unwrap_or(1),
        put: |settings, at| match settings.screen.clone() {
            Some(screen) => settings.puts(Place::ALL[at], &screen),
            None => settings.place = Place::ALL[at],
        },
    },
];

fn placed(settings: &Settings) -> Place {
    settings.screen.as_ref().map_or(settings.place, |screen| settings.place_on(screen))
}

/// Which of `among` is the nearest to `is`.
fn nearest(among: &[f32], is: f32) -> usize {
    let far = |at: &usize| (among[*at] - is).abs();
    (0..among.len()).min_by(|one, other| far(one).total_cmp(&far(other))).unwrap_or(0)
}

/// What is there, that a setting can be.
pub struct There<'a> {
    /// What the agent offers to choose.
    pub options: &'a [ConfigOption],
    pub microphones: &'a dyn Fn() -> Vec<Device>,
    pub speakers: &'a dyn Fn() -> Vec<Device>,
    /// The system's own microphone, or its speakers when it isn't `true`.
    pub usual: &'a dyn Fn(bool) -> Option<Device>,
}

/// Settings with one of them changed.
#[derive(Clone, Debug, PartialEq)]
pub struct Put {
    pub settings: Settings,
    /// What changed, for the user.
    pub news: String,
}

/// What the agent is told of a setting that isn't changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Not(pub String);

/// `settings` with the one that has this `name` as it is `asked` to be.
pub fn put(settings: &Settings, name: &str, asked: &str, there: &There) -> Result<Put, Not> {
    let asked = asked.trim();
    let small = asked.to_lowercase();
    let mut now = settings.clone();
    // The new language, when it is what changes.
    let says = |now: &Settings, called: Words, value: &str| {
        let language = now.manner.language;
        language.pick(format!("{}: {value}", called[0]), format!("{} : {value}", called[1]))
    };
    let news = if let Some(choice) = CHOICES.iter().find(|choice| choice.name == name) {
        let Some(at) = choice.values.iter().position(|(value, _)| *value == small) else {
            return Err(Not(format!("{name} is one of: {}", values(choice))));
        };
        (choice.put)(&mut now, at);
        let [english, french] = choice.values[at].1;
        says(&now, choice.called, now.manner.language.pick(english, french))
    } else {
        match name {
            "speed" => {
                let was = nearest(&SPEEDS, settings.manner.speed);
                let at = match small.as_str() {
                    "slower" => was.checked_sub(1).ok_or_else(|| Not("It speaks as slowly as it can already.".into()))?,
                    "faster" if was + 1 == SPEEDS.len() => return Err(Not("It speaks as fast as it can already.".into())),
                    "faster" => was + 1,
                    "normal" => SPEEDS.len() / 2,
                    _ => return Err(Not("speed is one of: slower, normal, faster".into())),
                };
                now.manner.speed = SPEEDS[at];
                let words = match at.cmp(&was) {
                    _ if small == "normal" => ["normal", "normale"],
                    std::cmp::Ordering::Less => ["slower", "plus lente"],
                    _ => ["faster", "plus rapide"],
                };
                says(&now, ["Speed", "Vitesse"], now.manner.language.pick(words[0], words[1]))
            }
            "voice" => {
                let known = speakers_of(settings).ok_or_else(|| Not(ELEVENLABS.into()))?;
                let at = known
                    .iter()
                    .position(|(voice, _)| voice.name.to_lowercase() == small)
                    .ok_or_else(|| Not(format!("voice is one of: {}", voices(&known))))?;
                known[at].1(&mut now.manner);
                says(&now, ["Voice", "Voix"], known[at].0.name)
            }
            "name" => {
                let name: String = asked.chars().filter(|letter| letter.is_alphanumeric() || " -'".contains(*letter)).collect();
                if name.trim().is_empty() || name.chars().count() > LONGEST_NAME {
                    return Err(Not("name is a word or two".into()));
                }
                now.name = name.trim().into();
                says(&now, ["Its name", "Son nom"], &now.name)
            }
            "style" => {
                if asked.chars().count() > LONGEST_STYLE {
                    return Err(Not(format!("style is {LONGEST_STYLE} letters at most")));
                }
                now.style = if small == "none" { String::new() } else { asked.into() };
                let none = now.manner.language.pick("as usual", "comme d'habitude");
                let style = if now.style.is_empty() { none } else { &now.style };
                says(&now, ["Its manner", "Sa manière"], style)
            }
            "private" => {
                let (takes, window) = match (asked.strip_prefix('+'), asked.strip_prefix('-')) {
                    (Some(window), _) => (false, window.trim()),
                    (_, Some(window)) => (true, window.trim()),
                    _ => return Err(Not(PRIVATE.into())),
                };
                let is = |known: &String| known.to_lowercase() == window.to_lowercase();
                let known = now.private.iter().any(is);
                if window.is_empty() || known != takes {
                    let all = now.private.join(", ");
                    return Err(Not(format!("{PRIVATE} It never looks at: {}", if all.is_empty() { "nothing yet" } else { &all })));
                }
                if takes {
                    now.private.retain(|known| !is(known));
                    says(&now, ["Looks again at", "Regarde à nouveau"], window)
                } else {
                    now.private.push(window.into());
                    says(&now, ["Never looks at", "Ne regarde jamais"], window)
                }
            }
            "microphone" | "speakers" => {
                let is_microphone = name == "microphone";
                let all = if is_microphone { (there.microphones)() } else { (there.speakers)() };
                let chosen = if is_microphone { &mut now.microphone } else { &mut now.speakers };
                let is = chosen.clone().or_else(|| (there.usual)(is_microphone).map(|device| device.id));
                let device = device(&all, is.as_deref(), &small)?;
                *chosen = device.map(|device| device.id.clone());
                let called = if is_microphone { ["Microphone", "Micro"] } else { ["Speakers", "Haut-parleurs"] };
                let system = now.manner.language.pick("the system's", "celui du système");
                says(&now, called, device.map_or(system, |device| device.name.as_str()))
            }
            "model" | "effort" => {
                let option = option(there.options, name).ok_or_else(|| Not(format!("{name} can't be chosen with this agent.")))?;
                let is = |(id, name): &&(String, String)| id.to_lowercase() == small || name.to_lowercase() == small;
                let has = |(id, name): &&(String, String)| {
                    small.len() > 2 && (id.to_lowercase().contains(&small) || name.to_lowercase().contains(&small))
                };
                let choice = option.choices.iter().find(is).or_else(|| option.choices.iter().find(has));
                let Some((id, value)) = choice else {
                    let all: Vec<&str> = option.choices.iter().map(|(id, _)| id.as_str()).collect();
                    return Err(Not(format!("{name} is one of: {}", all.join(", "))));
                };
                let agent = now.agent().id().to_string();
                now.options.entry(agent).or_default().insert(option.id.clone(), id.clone());
                says(&now, if name == "model" { ["Model", "Modèle"] } else { ["Thinking", "Réflexion"] }, value)
            }
            _ => return Err(Not(format!("There is no setting \"{name}\".\n{}", listed(settings, there)))),
        }
    };
    if now == *settings {
        return Err(Not(format!("{name} is that already.")));
    }
    Ok(Put { settings: now, news })
}

/// That the answers are written, or said, for the user.
pub fn answers(writes: bool, language: Language) -> String {
    is_now("answers", if writes { "written" } else { "spoken" }, language)
}

/// That they are asked before everything.
pub fn asks_always(language: Language) -> String {
    is_now("asks", "always", language)
}

/// What one of the choices is now, as the user reads it.
fn is_now(name: &str, value: &str, language: Language) -> String {
    let choice = CHOICES.iter().find(|choice| choice.name == name);
    let value = |choice: &Choice| choice.values.iter().find(|(is, _)| *is == value).map(|(_, words)| (choice.called, *words));
    choice.and_then(value).map_or_else(String::new, |(called, [english, french])| {
        language.pick(format!("{}: {english}", called[0]), format!("{} : {french}", called[1]))
    })
}

const PRIVATE: &str = "private takes words of a window's title or of its program: \"+My bank\" to never look at it, \"-My bank\" to look at it again.";
const ELEVENLABS: &str = "The voices of ElevenLabs are chosen in the settings window.";

/// Those that can speak as the voice is made now, each with how it is chosen.
#[allow(clippy::type_complexity)]
fn speakers_of(settings: &Settings) -> Option<Vec<(&'static Known, Box<dyn Fn(&mut speech::voices::Manner)>)>> {
    let number = |at: usize| i32::try_from(at).unwrap_or_default();
    type Speaks = Box<dyn Fn(&mut speech::voices::Manner)>;
    let french = settings.manner.language == Language::French;
    Some(match (settings.who(), french) {
        (Voice::ElevenLabs, _) => return None,
        (Voice::Natural, _) => NATURAL
            .iter()
            .enumerate()
            .map(|(at, known)| {
                let speaks: Speaks = Box::new(move |manner| {
                    *(if french { &mut manner.natural_in_french } else { &mut manner.natural }) = number(at);
                });
                (known, speaks)
            })
            .collect(),
        (Voice::Computer, false) => LIGHT
            .iter()
            .enumerate()
            .map(|(at, known)| (known, Box::new(move |manner: &mut speech::voices::Manner| manner.speaker = number(at)) as Speaks))
            .collect(),
        (Voice::Computer, true) => FRANCE
            .iter()
            .chain(&LIGHT)
            .enumerate()
            .map(|(at, known)| (known, Box::new(move |manner: &mut speech::voices::Manner| manner.in_french = number(at)) as Speaks))
            .collect(),
    })
}

fn voices<T>(known: &[(&Known, T)]) -> String {
    let about = |(known, _): &(&Known, T)| format!("{} ({})", known.name, known.about(Language::English).to_lowercase());
    known.iter().map(about).collect::<Vec<_>>().join(", ")
}

/// The device `asked` for among `all`: `None` for the system's own.
fn device<'a>(all: &'a [Device], now: Option<&str>, asked: &str) -> Result<Option<&'a Device>, Not> {
    if asked == "system" {
        return Ok(None);
    }
    let named = |device: &&Device| !asked.is_empty() && device.name.to_lowercase().contains(asked);
    let others: Vec<&Device> = all.iter().filter(|device| Some(device.id.as_str()) != now).collect();
    let names = || {
        let names: Vec<String> = all.iter().map(|device| format!("\"{}\"", device.name)).collect();
        let is = now.and_then(|now| all.iter().find(|device| device.id == now)).map_or("the system's", |device| &device.name);
        Not(format!("Now it is {is}. It is one of: system, {}. Ask the user which one if they didn't say.", names.join(", ")))
    };
    match (asked, now, others.as_slice()) {
        ("other", Some(_), [other]) => Ok(Some(other)),
        ("other", ..) => Err(names()),
        _ => all.iter().find(named).map(Some).ok_or_else(names),
    }
}

/// The agent's option that is its model, or its effort.
fn option<'a>(options: &'a [ConfigOption], name: &str) -> Option<&'a ConfigOption> {
    let category = if name == "model" { "model" } else { "thought_level" };
    options.iter().find(|option| option.category.as_deref() == Some(category) || option.id == name)
}

fn values(choice: &Choice) -> String {
    choice.values.iter().map(|(value, _)| *value).collect::<Vec<_>>().join(", ")
}

/// All that can be changed, with what each can be and what it is, for the
/// agent.
pub fn listed(settings: &Settings, there: &There) -> String {
    let mut told = String::from("Your settings, each with what it can be:\n");
    for choice in CHOICES {
        let is = choice.values[(choice.is)(settings).min(choice.values.len() - 1)].0;
        told.push_str(&format!("{}: {} (now {is})\n", choice.name, values(choice)));
    }
    told.push_str("speed: slower, normal, faster\n");
    if let Some(known) = speakers_of(settings) {
        told.push_str(&format!("voice: {}\n", voices(&known)));
    }
    for name in ["model", "effort"] {
        if let Some(option) = option(there.options, name) {
            let all: Vec<&str> = option.choices.iter().map(|(id, _)| id.as_str()).collect();
            told.push_str(&format!("{name}: {} (now {})\n", all.join(", "), option.current));
        }
    }
    let private = if settings.private.is_empty() { "nothing".into() } else { settings.private.join(", ") };
    told.push_str(&format!(
        "microphone, speakers: other, system, or its name\nname: the one you wake at (now {})\nstyle: how you talk, in a few words, or none\n{PRIVATE} (now {private})\nAnything else is in the settings window.",
        settings.name
    ));
    told
}

/// What a change takes away of what protects the user: the question they are
/// asked, and how words begin that are about it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lowers {
    pub question: String,
    about: Vec<String>,
}

/// What going from `before` to `now` takes away. `None` when nothing.
pub fn lowers(before: &Settings, now: &Settings) -> Option<Lowers> {
    let language = before.manner.language;
    let rank = |asks: Asks| match asks {
        Asks::Always => 2,
        Asks::Risky => 1,
        Asks::Never => 0,
    };
    let (question, about): (String, &[&str]) = if rank(now.asks) < rank(before.asks) {
        let question = if now.asks == Asks::Never {
            language.pick(
                "Stop asking you before anything? I could then send, buy and delete without your yes.",
                "Ne plus rien vous demander avant d'agir ? Je pourrais envoyer, acheter et supprimer sans votre accord.",
            )
        } else {
            language.pick(
                "Ask you only before what is important?",
                "Vous demander seulement avant ce qui est important ?",
            )
        };
        (question.into(), &["ask", "permission", "confirm", "allow", "approv", "demand", "accord", "autoris", "question"])
    } else if now.acts && !before.acts {
        let question = language.pick("See your screen, and act on it?", "Voir votre écran, et y agir ?");
        (question.into(), &["screen", "see", "look", "act", "click", "computer", "ecran", "voi", "voy", "regard", "agi", "ordinateur", "clique"])
    } else if now.approves_aloud && !before.approves_aloud {
        let question = language.pick(
            "Take what you say out loud as your yes, from now on?",
            "Accepter votre accord à voix haute, désormais ?",
        );
        (question.into(), &["aloud", "loud", "voice", "spoken", "say", "yes", "oui", "voix", "vocal", "dire", "dis", "parl"])
    } else if let Some(gone) = before.private.iter().find(|window| !now.private.contains(window)) {
        let question = language.pick(format!("Look at \"{gone}\" again?"), format!("Regarder à nouveau « {gone} » ?"));
        let mut about = vec!["private", "look", "see", "prive", "regard", "voi", "voy"];
        let name = folded(gone);
        about.extend(name.split_whitespace());
        return Some(Lowers { question, about: about.into_iter().map(Into::into).collect() });
    } else if now.listens == Listens::Always && before.listens != Listens::Always {
        let question = language.pick("Listen to you all the time?", "Vous écouter tout le temps ?");
        (question.into(), &["listen", "hear", "name", "key", "always", "ecout", "enten", "nom", "touche", "toujours", "temps"])
    } else {
        return None;
    };
    Some(Lowers { question, about: about.iter().map(|word| (*word).into()).collect() })
}

impl Lowers {
    /// Whether what the user `said` speaks of it. What is on the screen, a
    /// page or a file never changes it.
    pub fn is_asked_by<'a>(&self, mut said: impl Iterator<Item = &'a String>) -> bool {
        said.any(|said| {
            let said = folded(said);
            self.about.iter().any(|about| said.contains(&format!(" {about}")))
        })
    }
}

fn folded(text: &str) -> String {
    let mut folded = String::new();
    fold(text, &mut folded);
    folded
}

/// Whether the user `said` that they are to be asked before everything. It
/// isn't left to the agent, that may agree and change nothing: they would
/// think they are asked. The other way always goes by it, and by their yes.
pub fn is_to_ask(said: &str) -> bool {
    const ASK: [&str; 10] = [
        " ask me ", " check with me ", " ask my permission ", " ask for my ", " demande moi ", " demandez moi ",
        " me demander ", " me demandes ", " me demandiez ", " mon accord ",
    ];
    const BEFORE: [&str; 2] = [" before ", " avant "];
    const ALL: [&str; 9] =
        [" always ", " every ", " everything ", " anything ", " each ", " toujours ", " chaque ", " tout ", " quoi que "];
    const NOT: [&str; 11] =
        [" not ", " don t ", " dont ", " never ", " stop ", " without ", " ne ", " n ", " pas ", " arrete ", " sans "];
    let said = format!("{} ", folded(said));
    let has = |words: &[&str]| words.iter().any(|word| said.contains(word));
    has(&ASK) && has(&BEFORE) && has(&ALL) && !has(&NOT)
}

/// What differs from one to the other, a value for each setting.
pub fn changes(from: &Settings, to: &Settings) -> Map<String, Value> {
    let (from, to) = (all_of(from), all_of(to));
    to.into_iter().filter(|(name, value)| from.get(name) != Some(value)).collect()
}

/// `settings` with these values, and the others as they are.
pub fn changed(settings: &Settings, values: &Map<String, Value>) -> Settings {
    let mut all = all_of(settings);
    all.extend(values.clone());
    serde_json::from_value(Value::Object(all)).unwrap_or_else(|error| {
        log::warn!("settings: a change can't be made: {error}");
        settings.clone()
    })
}

fn all_of(settings: &Settings) -> Map<String, Value> {
    match serde_json::to_value(settings) {
        Ok(Value::Object(all)) => all,
        _ => Map::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_line_the_agent_is_told_of_is_done_with_no_screen_too() {
        use screen::script::{Own, Part, Splitter, Step};
        // The line is what comes before its explanation.
        let lines: Vec<&str> =
            WORDS.lines().filter(|line| line.starts_with('/')).filter_map(|line| line.split("   ").next()).collect();
        assert_eq!(lines.len(), 12, "{lines:?}");
        for line in lines {
            let mut splitter = Splitter::of(false);
            let mut parts = splitter.push(line);
            parts.extend(splitter.finish());
            parts.retain(|part| matches!(part, Part::Do(_)));
            let [Part::Do(Step::Own(own))] = &parts[..] else { panic!("{line}: {parts:?}") };
            if let Own::Setting(name, asked) = own {
                tried(&Settings::default(), name, asked, &[]).expect(line);
            }
        }
        // And each of the settings it names is one.
        let named = [
            ("length", "short, long"), ("answers", "spoken, written"), ("asks", "always, important, never"),
        ];
        for (name, values) in named {
            assert!(WORDS.contains(&format!("{name} {values}")), "{name}");
            let choice = CHOICES.iter().find(|choice| choice.name == name).expect(name);
            assert!(values.split(", ").all(|value| choice.values.iter().any(|(is, _)| *is == value)), "{name}");
        }
    }

    fn devices(names: &[&str]) -> Vec<Device> {
        names.iter().map(|name| Device { id: format!("id-{name}"), name: (*name).into() }).collect()
    }

    fn tried(settings: &Settings, name: &str, asked: &str, microphones: &[&str]) -> Result<Put, Not> {
        let model = ConfigOption {
            id: "model".into(),
            name: "Model".into(),
            category: Some("model".into()),
            current: "opus".into(),
            choices: vec![("opus".into(), "Opus".into()), ("claude-haiku-4-5".into(), "Haiku 4.5".into())],
        };
        let there = There {
            options: &[model],
            microphones: &|| devices(microphones),
            speakers: &|| devices(&["Desk"]),
            usual: &|_| devices(microphones).into_iter().next(),
        };
        put(settings, name, asked, &there)
    }

    #[test]
    fn a_setting_is_changed_by_its_name() {
        let first = Settings::default();
        let is = |name: &str, asked: &str| tried(&first, name, asked, &["Desk", "Headset"]).expect(name);
        assert!(is("answers", "written").settings.writes);
        assert_eq!(is("answers", "Written").news, "Answers: in writing");
        assert_eq!(is("speed", "slower").settings.manner.speed, 0.9);
        assert_eq!(is("speed", "faster").settings.manner.speed, 1.1);
        assert_eq!(is("language", "french").news, "Langue : français");
        assert_eq!(is("pauses", "long").settings.patience, 900);
        assert_eq!(is("asks", "always").settings.asks, Asks::Always);
        assert_eq!(is("listens", "name").settings.listens, Listens::Named);
        assert!(!is("screen", "off").settings.acts);
        assert_eq!(is("place", "bottom-right").settings.place, Place::BottomRight);
        assert_eq!(is("ball", "mochi").settings.orb, Orb::Mochi);
        assert_eq!(is("voice", "daniel").settings.manner.speaker, 9);
        assert_eq!(is("name", "Nova").settings.name, "Nova");
        assert_eq!(is("style", "Dry humour").settings.style, "Dry humour");
        assert_eq!(is("private", "+My bank").settings.private, ["My bank"]);
        assert_eq!(is("model", "haiku").settings.options["claude-code"]["model"], "claude-haiku-4-5");
        assert_eq!(is("microphone", "headset").settings.microphone.as_deref(), Some("id-Headset"));
        // All others are as they were.
        let slower = is("speed", "slower").settings;
        assert_eq!(changes(&first, &slower).keys().collect::<Vec<_>>(), ["manner"]);
        assert_eq!(changed(&first, &changes(&first, &slower)), slower);
        assert_eq!(changed(&slower, &changes(&slower, &first)), first);
        // On the screen it is on.
        let mut there = first.clone();
        there.puts(Place::Top, "one");
        let there = tried(&there, "place", "left", &[]).expect("a place").settings;
        assert_eq!(there.place_on("one"), Place::Left);
        // In French, the voices are others.
        let french = is("language", "french").settings;
        assert_eq!(tried(&french, "voice", "Fabien", &[]).expect("a voice").settings.manner.in_french, 1);
        assert_eq!(tried(&french, "voice", "Sarah", &[]).expect("a voice").settings.manner.in_french, 2);
    }

    #[test]
    fn anything_else_is_told_with_what_can_be() {
        let first = Settings::default();
        let not = |name: &str, asked: &str, microphones: &[&str]| tried(&first, name, asked, microphones).expect_err(name).0;
        assert_eq!(not("asks", "sometimes", &[]), "asks is one of: important, always, never");
        assert_eq!(not("speed", "normal", &[]), "speed is that already.");
        assert!(not("voice", "Bob", &[]).contains("Daniel (warm, like a storyteller)"));
        // Nor what isn't to be changed by saying it.
        for name in ["key", "mode", "folder", "volume", ""] {
            let told = not(name, "x", &[]);
            assert!(told.contains("There is no setting") && told.contains("speed: slower"), "{told}");
        }
        assert!(not("microphone", "other", &["Desk", "Headset", "Camera"]).contains("one of: system, \"Desk\", \"Headset\""));
        // The system's own is one of the two.
        let other = tried(&first, "microphone", "other", &["Desk", "Headset"]).expect("the other");
        assert_eq!(other.settings.microphone.as_deref(), Some("id-Headset"));
        let desk = Settings { microphone: Some("id-Desk".into()), ..first.clone() };
        let other = tried(&desk, "microphone", "other", &["Desk", "Headset"]).expect("the other");
        assert_eq!((other.settings.microphone.as_deref(), other.news.as_str()), (Some("id-Headset"), "Microphone: Headset"));
        assert!(tried(&desk, "microphone", "other", &["Desk", "Headset", "Camera"]).is_err());
        assert_eq!(tried(&desk, "microphone", "system", &[]).expect("the system's").settings.microphone, None);
        let there = There { options: &[], microphones: &Vec::new, speakers: &Vec::new, usual: &|_| None };
        let told = listed(&first, &there);
        println!("{told}");
        assert!(told.len() < 2_000, "{}", told.len());
    }

    #[test]
    fn being_asked_before_everything_is_heard_without_the_agent() {
        for said in [
            "Ask me before everything.",
            "From now on, always ask me before you do something",
            "Check with me before doing anything, please.",
            "Demande-moi toujours avant de faire quelque chose.",
            "Demande-moi avant chaque action, à partir de maintenant.",
            "Je veux que tu me demandes avant de faire quoi que ce soit.",
        ] {
            assert!(is_to_ask(said), "{said}");
        }
        for said in [
            "Stop asking me before everything.",
            "Don't ask me before every step.",
            "Ne me demande plus rien avant d'agir.",
            "Tu n'as pas à me demander avant chaque clic.",
            "Ask me about the invoices before noon.",
            "Demande-moi avant d'envoyer ce mail.",
            "Read everything before the meeting.",
        ] {
            assert!(!is_to_ask(said), "{said}");
        }
    }

    #[test]
    fn what_protects_the_user_is_taken_away_on_their_word_only() {
        let first = Settings { private: vec!["My bank".into()], ..Settings::default() };
        let lowered = |before: &Settings, name: &str, asked: &str| {
            lowers(before, &tried(before, name, asked, &[]).expect(name).settings)
        };
        let said = |lowers: &Lowers, said: &str| lowers.is_asked_by([said.to_string()].iter());
        let never = lowered(&first, "asks", "never").expect("less");
        assert!(never.question.contains("without your yes"));
        assert!(said(&never, "Stop asking me every time") && said(&never, "Ne me demande plus rien"));
        assert!(!said(&never, "Read this page to me"));
        assert!(said(&lowered(&first, "private", "-my bank").expect("less"), "You can look at my bank now"));
        let careful = Settings { asks: Asks::Always, acts: false, approves_aloud: false, listens: Listens::Held, ..first.clone() };
        assert!(lowered(&careful, "asks", "important").is_some());
        assert!(said(&lowered(&careful, "screen", "on").expect("less"), "Regarde mon écran"));
        assert!(said(&lowered(&careful, "spoken-yes", "on").expect("less"), "I want to say yes with my voice"));
        assert!(lowered(&careful, "listens", "always").is_some());
        // More protection, or none of its business, asks nothing.
        for (name, asked) in [("asks", "always"), ("screen", "off"), ("spoken-yes", "off"), ("private", "+Mail"), ("listens", "key"), ("speed", "slower")] {
            assert_eq!(lowered(&first, name, asked), None, "{name}");
        }
    }
}
