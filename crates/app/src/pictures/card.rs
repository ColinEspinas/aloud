//! The one card, what goes on beside the conversation, and how one becomes
//! the other: at each scale, on an upper and a lower edge.

use super::film::{self, HIGH, Part, Scene, Step, Tells, WIDE, scene, sheet, step};
use agents::Ask;
use conversation::{
    Line, Status,
    engine::{Knows, Reads, Shown},
    library::{Entry, Of},
    notes::By,
    settings::Place,
    talk,
    under_way::{News, Notes, Peek, Said, Stands, Then, UnderWay, What},
};
use fndn::Mode;
use gpui::AsyncApp;
use serde_json::json;
use speech::{Language, models::Model};
use std::{
    path::Path,
    time::{Duration, SystemTime},
};

/// A window as work behind sees it: what is in it doesn't matter.
pub fn peek(id: u64) -> Peek {
    let (wide, high) = (600u32, 400u32);
    let mut pixels = [248, 246, 245, 255].repeat((wide * high) as usize);
    let mut draws = |x: u32, y: u32, w: u32, h: u32, color: [u8; 4]| {
        for (row, column) in (y..y + h).flat_map(|row| (x..x + w).map(move |column| (row, column))) {
            let at = ((row * wide + column) * 4) as usize;
            pixels[at..at + 4].copy_from_slice(&color);
        }
    };
    let (dark, line, white, blue) = ([70, 60, 58, 255], [214, 208, 205, 255], [255; 4], [214, 122, 62, 255]);
    draws(0, 0, wide, 44, [226, 221, 219, 255]);
    draws(40, 74, 190, 20, dark);
    for (at, filled) in [(0, true), (1, true), (2, true), (3, false)] {
        let y = 120 + at * 58;
        draws(40, y, 110, 9, [150, 142, 138, 255]);
        draws(40, y + 16, 520, 30, line);
        draws(41, y + 17, 518, 28, white);
        if filled {
            draws(52, y + 26, 150 + at * 40, 10, dark);
        }
    }
    draws(40, 354, 120, 30, blue);
    Peek { id, wide, high, pixels: pixels.into() }
}

pub struct Goes(pub Tells);

impl Goes {
    fn says(&self, english: &'static str, french: &'static str) -> &'static str {
        self.0.0.pick(english, french)
    }

    fn calm(&self) -> Shown {
        Tells::is(Status::Listening)
    }

    /// It is quiet while others are there.
    fn quiet(&self) -> Shown {
        Shown { muted: true, ..Tells::is(Status::Muted) }
    }

    fn one(&self, id: u64, what: What, name: &str) -> UnderWay {
        UnderWay { id, what, name: name.into(), now: String::new(), far: None, stands: Stands::Goes }
    }

    fn form(&self) -> UnderWay {
        let window = self.says("Registration", "Inscription").into();
        UnderWay {
            now: self.says("Milo is in. The family's address now.", "Milo y est. L'adresse, maintenant.").into(),
            far: Some((4, 6)),
            ..self.one(1, What::Behind { window }, self.says("Filling in the form", "Je remplis le formulaire"))
        }
    }

    fn export(&self) -> UnderWay {
        self.one(2, What::Watch, self.says("When the export is over", "Quand l'export est fini"))
    }

    fn call(&self) -> UnderWay {
        let at = SystemTime::now() + Duration::from_secs(3600);
        self.one(3, What::Reminder { at }, self.says("Call Tom back", "Rappeler Tom"))
    }

    fn notes(&self) -> UnderWay {
        let since = SystemTime::now() - Duration::from_secs(761);
        self.one(4, What::Notes { since }, self.says("Taking notes", "Prise de notes"))
    }

    fn earlier(&self) -> Vec<Entry> {
        let days = |days: u64| SystemTime::now() - Duration::from_secs(days * 86_400);
        let entry = |id: &str, of, title: &str, last| Entry { id: id.into(), of, title: title.into(), began: last, last };
        vec![
            entry("a", Of::Meeting, self.says("Opening of the shop", "Ouverture de la boutique"), days(0)),
            entry("b", Of::Conversation, self.says("Milo's registration", "Inscription de Milo"), days(1)),
            entry("c", Of::Conversation, self.says("The invoices", "Les factures"), days(4)),
        ]
    }

    pub fn all_of_it(&self) -> Shown {
        Shown { under_way: vec![self.form(), self.export(), self.call()], earlier: self.earlier(), ..self.calm() }
    }

    fn taken(&self) -> Shown {
        let notes = self.notes();
        let What::Notes { since } = notes.what else { unreachable!("notes") };
        let said = |at: u64, user, text: &str| {
            let by = if user { By::You } else { By::Others };
            Said { at: since + Duration::from_secs(at), by, text: text.into() }
        };
        Shown {
            under_way: vec![notes],
            earlier: self.earlier(),
            notes: Some(Notes {
                said: vec![
                    said(712, false, self.says("So we open on the fifteenth.", "Donc on ouvre le quinze.")),
                    said(724, true, self.says("Yes. I'll see to the chairs.", "Oui. Je m'occupe des chaises.")),
                    said(741, false, self.says(
                        "And the leaflets, can they be printed before Thursday, or is that too short for them?",
                        "Et les dépliants, on peut les avoir avant jeudi, ou c'est trop court pour eux ?",
                    )),
                ],
                wrote: vec![self.says("chairs: rent, not buy", "chaises : louer").into()],
                ..Notes::default()
            }),
            in_call: true,
            ..self.quiet()
        }
    }

    /// The same where people are around the user: it waits for its name.
    fn room(&self) -> Shown {
        let mut room = self.taken();
        let What::Notes { since } = room.under_way[0].what else { unreachable!("notes") };
        let said = |at: u64, by, text: &str| Said { at: since + Duration::from_secs(at), by, text: text.into() };
        room.notes = Some(Notes {
            said: vec![
                said(698, By::Named("Lina".into()), self.says(
                    "The chairs come on Thursday, all sixty.",
                    "Les chaises arrivent jeudi, les soixante.",
                )),
                said(715, By::Maybe("Tom".into()), self.says(
                    "Then I can set up the room that evening.",
                    "Alors je peux installer la salle ce soir-là.",
                )),
                said(731, By::You, self.says("I'll have the keys by then.", "J'aurai les clés d'ici là.")),
                said(744, By::Voice(3), self.says("And who does the lights?", "Et qui s'occupe des lumières ?")),
            ],
            ..Notes::default()
        });
        Shown { under_way: room.under_way, notes: room.notes, dozes: true, ..self.calm() }
    }

    /// What is told of who is there, a line each.
    fn there(&self) -> Vec<(&'static str, Shown)> {
        let notes = |does: fn(&mut Notes)| {
            let mut room = self.room();
            room.notes.iter_mut().for_each(does);
            room
        };
        let told = |text: &str, then| Shown { news: Some(News { id: 9, text: text.into(), then }), ..self.room() };
        vec![
            ("room", self.room()),
            ("room, asks who", notes(|notes| notes.asks_who = true)),
            ("room and call", Shown { in_call: true, ..notes(|notes| notes.both = true) }),
            ("room, far", told(
                self.says("I don't hear everyone. Move me closer?", "Je n'entends pas tout le monde. Vous me rapprochez ?"),
                Then::Nothing,
            )),
            ("room, named", told(self.says("I know Nora's voice", "Je connais la voix de Nora"), Then::Undo)),
            ("room, theirs", told(self.says("Voice 2 is you", "Voix 2, c'est vous"), Then::Undo)),
        ]
    }

    /// Who was there, once the notes are ready.
    fn names(&self) -> Shown {
        let ask = json!({
            "question": self.says("Was that Lina and Tom?", "C'était Lina et Tom ?"),
            "who": [
                {
                    "name": "Lina",
                    "asked": self.says("Lina, can you order the chairs?", "Lina, tu peux commander les chaises ?"),
                    "said": self.says("Yes, today.", "Oui, aujourd'hui."),
                },
                {
                    "name": "Tom",
                    "asked": self.says("And the poster, Tom?", "Et l'affiche, Tom ?"),
                    "said": self.says("Almost done.", "Presque finie."),
                },
            ],
        });
        Shown { under_way: Vec::new(), asks_for: None, peek: None, ..self.asks(ask) }
    }

    fn tells(&self, text: &str, then: Then) -> Shown {
        Shown { news: Some(News { id: 9, text: text.into(), then }), ..self.calm() }
    }

    fn asks(&self, input: serde_json::Value) -> Shown {
        let ask = Ask { tool: String::new(), input, kind: "other".into(), name: String::new() };
        let mut shown = Tells::is(Status::Asking);
        shown.view.asked = Some((ask, false));
        shown.under_way = vec![UnderWay { stands: Stands::Asks, ..self.form() }];
        shown.asks_for = Some(1);
        shown.peek = Some(peek(1));
        shown
    }

    fn sends(&self) -> Shown {
        self.asks(json!({
            "question": self.says("Send the registration?", "Envoyer l'inscription ?"),
            "description": self.says("Milo, judo on Tuesdays, 120 a year.", "Milo, judo le mardi, 120 € par an."),
        }))
    }

    /// What is asked, from a line to all there can be to read, and while the
    /// user writes.
    fn questions(&self) -> Vec<(&'static str, Shown, Option<&'static str>)> {
        let asks = |input| self.0.asks("", input, "execute", false);
        let send = json!({ "question": self.says("Send it to Lina as it is?", "L'envoyer à Lina tel quel ?") });
        let mut run = asks(json!({
            "command": "cargo test --package parser",
            "description": self.says("Run the parser's tests", "Lancer les tests du parseur"),
        }));
        if let Some((_, lasting)) = &mut run.view.asked {
            *lasting = true;
        }
        let gone = json!({
            "question": self.says("Delete these two files for good?", "Supprimer définitivement ces deux fichiers ?"),
            "description": self.says("Budget 2024.xlsx, Old notes.txt", "Budget 2024.xlsx, Vieilles notes.txt"),
        });
        let form = json!({
            "question": self.says(
                "Send Milo's registration to the sports club?",
                "Envoyer l'inscription de Milo au club de sport ?",
            ),
            "description": self.says(
                "Swimming on Wednesdays, 120 a year, to be paid in September.",
                "Natation le mercredi, 120 € par an, à payer en septembre.",
            ),
        });
        let front = json!({ "question": "", "front": self.says("Registration", "Inscription") });
        let words = self.says("Put the meeting of tomorrow at three", "Mets la réunion de demain à trois heures");
        vec![
            ("send", asks(send), None),
            ("run", run.clone(), None),
            ("gone", asks(gone), None),
            ("form", self.asks(form), None),
            ("front", self.asks(front), None),
            ("names", self.names(), None),
            ("writes", run, Some(words)),
        ]
    }

    /// What is asked before the system asks the same.
    fn needs(&self) -> Vec<(&'static str, Shown)> {
        let asks = |what: &str, words: &str, why: &str| {
            let ask = json!({ "question": format!("{words} {why}"), "why": why, "needs": what });
            Shown { under_way: Vec::new(), asks_for: None, peek: None, ..self.asks(ask) }
        };
        vec![
            ("microphone", asks(
                "microphone",
                self.says("Can I listen to you?", "Je peux vous écouter ?"),
                self.says("Your words are understood on this Mac.", "Vos paroles sont comprises sur ce Mac."),
            )),
            ("windows", asks(
                "windows",
                self.says("Can I use your windows?", "Je peux utiliser vos fenêtres ?"),
                self.says(
                    "To do this, I have to read Mail and type in it. You switch that on in macOS.",
                    "Pour cela, je dois lire Mail et y écrire. Cela s'active dans macOS.",
                ),
            )),
            ("screen", asks(
                "screen",
                self.says("Can I see your screen?", "Je peux voir votre écran ?"),
                self.says(
                    "This can't be read, only seen. macOS will reopen Aloud, then I go on.",
                    "Cela ne se lit pas, il faut le voir. macOS va rouvrir Aloud, puis je reprends.",
                ),
            )),
            ("restart", asks(
                "restart",
                self.says("Start again to see your screen?", "Redémarrer pour voir votre écran ?"),
                self.says("macOS shows it to me only after that.", "macOS ne me le montre qu'après."),
            )),
        ]
    }

    /// The user's voice, from the question to what is left alone of the others.
    fn learnt(&self) -> Vec<(&'static str, Shown)> {
        let comes = |far, shown: Shown| Shown {
            missing: vec![Model::Recogniser],
            coming: vec![Model::Recogniser],
            downloading: Some(far),
            ..shown
        };
        let learns = json!({
            "question": self.says(
                "Can I learn your voice? Then I leave alone what others say. I keep a print of it on this computer, never the sound.",
                "Je peux apprendre votre voix ? Je laisse alors de côté ce que disent les autres. Je garde une empreinte de votre voix sur cet ordinateur, jamais le son.",
            ),
            "why": self.says(
                "Then I leave alone what others say. I keep a print of it on this computer, never the sound.",
                "Je laisse alors de côté ce que disent les autres. Je garde une empreinte de votre voix sur cet ordinateur, jamais le son.",
            ),
            "learns": true,
        });
        let asks = Shown { under_way: Vec::new(), asks_for: None, peek: None, ..self.asks(learns) };
        let reads = |at, again, text: &str| {
            let reads = Some(Reads { text: text.into(), at, of: 3, again });
            Shown { knows: Knows { reads, ..Knows::default() }, ..self.calm() }
        };
        let first = self.says(
            "On Sunday we walked along the river, and the children counted eleven boats.",
            "Dimanche, nous avons longé la rivière, et les enfants ont compté onze bateaux.",
        );
        let second = self.says(
            "The train was late, so I bought two coffees and a paper.",
            "Le train avait du retard, alors j'ai pris deux cafés et un journal.",
        );
        let known = self.tells(self.says("I know your voice", "Je connais votre voix"), Then::Undo);
        vec![
            ("asks", comes(0.24, asks.clone())),
            ("asks later", asks),
            ("reads", comes(0.41, reads(1, false, first))),
            ("again", comes(0.58, reads(2, true, second))),
            ("reads later", reads(2, false, second)),
            ("knows", comes(0.87, known)),
            ("comes", comes(0.91, self.calm())),
            ("another", self.tells(self.says("That wasn't you", "Ce n'était pas vous"), Then::WasMe)),
            ("looks up", Shown { left_alone: 1, ..self.calm() }),
        ]
    }

    /// Someone else talks to it, from the moment they call it.
    fn guests(&self) -> Vec<(&'static str, Shown)> {
        let alone = |ask| Shown { under_way: Vec::new(), asks_for: None, peek: None, ..self.asks(ask) };
        let hears = |who: &str, words: &str| {
            let mut shown = self.calm();
            let mut line = Line::new(talk::By::User, words);
            (line.who, line.going) = (Some(who.into()), true);
            (shown.view.status, shown.view.lines) = (Status::Hearing, vec![line]);
            shown
        };
        let calls = json!({
            "question": self.says(
                "Someone else is calling me. Shall I listen to them too?",
                "Quelqu'un d'autre m'appelle. J'écoute aussi cette personne ?",
            ),
            "why": self.says("Shall I listen to them too?", "J'écoute aussi cette personne ?"),
            "said": self.says("“What's on at the cinema tonight?”", "« Qu'est-ce qui passe au cinéma ce soir ? »"),
        });
        let looks = json!({
            "question": self.says(
                "Lina asks: “Is Friday free?” I'd look at your screen. All right?",
                "Lina demande : « Vendredi, c'est libre ? » Je regarderais votre écran. D'accord ?",
            ),
            "why": self.says("I'd look at your screen. All right?", "Je regarderais votre écran. D'accord ?"),
        });
        let sends = json!({
            "question": self.says("Send this to Tom?", "Envoyer ceci à Tom ?"),
            "for": self.says("Lina asks", "Lina le demande"),
            "description": self.says("Tonight at the Lux: 18:15, 20:00 and 22:10.", "Ce soir au Lux : 18 h 15, 20 h et 22 h 10."),
        });
        vec![
            ("calls", alone(calls)),
            ("asks", hears("Lina", self.says("Is there one in English?", "Il y en a un en anglais ?"))),
            ("names", hears(self.says("Guest", "Invité"), self.says("I'm Lina, by the way", "Au fait, je suis Lina"))),
            ("hello", self.tells(self.says("Hello Lina", "Bonjour Lina"), Then::Undo)),
            ("lets in", self.tells(self.says("I'm listening to Lina too", "J'écoute aussi Lina"), Then::Undo)),
            ("lets out", self.tells(self.says("Only you, then", "Rien que vous, alors"), Then::Undo)),
            ("looks", alone(looks)),
            ("sends", alone(sends)),
        ]
    }

    /// They come one after the other, each answered.
    fn questioned(&self) -> (Scene, Part) {
        let (mut steps, mut at) = (vec![step(0, self.calm())], RESTS + 500);
        for (name, shown, writing) in self.questions() {
            let calm = |from| Step { writing, ..step(from, self.calm()) };
            if writing.is_some() {
                steps.push(calm(at));
                at += 1300;
            }
            steps.push(Step { writing, ..step(at, shown) });
            at += match name {
                "send" | "front" => 1700,
                "form" | "first" | "names" => 3000,
                _ => 2300,
            };
            steps.push(calm(at));
            at += 900;
        }
        (film::video("questions", steps, RESTS, at + 500), (280., 0., 480., 316.))
    }

    fn lesson(&self, step: &str, far: Option<(usize, usize)>) -> Shown {
        let lesson = UnderWay { now: step.into(), far, ..self.one(5, What::Lesson, "Hide the background") };
        Shown { under_way: vec![lesson], ..self.calm() }
    }

    fn states(&self) -> Vec<(Scene, f32)> {
        let one = |name, shown: Shown| (scene(name, vec![step(0, shown)], vec![1600]), 60.);
        let later = |name, shown: Shown| (scene(name, vec![step(0, shown)], vec![14_000]), 60.);
        let card = |name, shown: Shown, words, opened, high| {
            let step = Step { writing: Some(words), opened, ..step(0, shown) };
            (scene(name, vec![step], vec![1600]), high)
        };
        let mut open = self.all_of_it();
        open.peek = Some(peek(1));
        let mut paused = self.all_of_it();
        paused.under_way[0].stands = Stands::GivesWay;
        paused.under_way.truncate(1);
        let mut form = self.all_of_it();
        form.under_way.truncate(1);
        let mut deaf = self.taken();
        deaf.notes = Some(Notes { deaf: true, ..Notes::default() });
        deaf.under_way[0].now = self.says("I hear the call, but no words.", "J'entends l'appel, mais aucun mot.").into();
        let mut refused = deaf.clone();
        refused.under_way[0].now = self
            .says(
                "I can't hear the others. Allow Aloud in System Settings, Privacy & Security, Screen & System Audio Recording.",
                "Je n'entends pas les autres. Autorisez Aloud dans Réglages Système, Confidentialité et sécurité, Enregistrement de l'écran et de l'audio du système.",
            )
            .into();
        let mut written = Shown { under_way: self.taken().under_way, ..self.calm() };
        written.under_way[0].stands = Stands::Ends;
        written.under_way[0].name = self.says("Writing the notes", "Rédaction des notes").into();
        let mut held = Tells::is(Status::Hearing);
        held.held = true;
        let mut busy = self.all_of_it();
        busy.view.status = Status::Working;
        busy.muted = true;
        let mut all = vec![
            card("one", self.all_of_it(), "", None, 340.),
            card("one, open", open.clone(), "", Some(1), 340.),
            card("one, notes", self.taken(), "", Some(4), 340.),
            card("one, room", self.room(), "", Some(4), 340.),
            card("one, alone", self.calm(), "", None, 130.),
            card("one, words", busy, self.says(
                "Put the meeting of tomorrow at three, and tell everyone about it before noon please",
                "Mets la réunion de demain à trois heures, et préviens tout le monde avant midi s'il te plaît",
            ), None, 380.),
            card("one, refused", refused.clone(), "", Some(4), 260.),
            (self.sends_scene(), 290.),
            later("goes, later", form.clone()),
            one("goes", form),
            one("paused", paused),
            one("filled", self.tells(self.says("The form is filled in", "Le formulaire est rempli"), Then::ShowMe)),
            one("quiet", self.quiet()),
            one("call", Shown { in_call: true, ..self.quiet() }),
            one("notes", self.taken()),
            later("notes, later", self.taken()),
            one("deaf", deaf),
            one("refused", refused),
            one("writes the notes", written),
            one("ready", self.tells(self.says("The notes are ready", "Les notes sont prêtes"), Then::Open)),
            one("updated", self.tells(&crate::words::updated(self.0.0), Then::Nothing)),
            one("will tell", self.tells(self.says("I'll tell you", "Je vous préviens"), Then::Nothing)),
            one("export", self.tells(self.says("The export is over", "L'export est terminé"), Then::ShowMe)),
            one("remembers", self.tells(self.says("I'll remember", "Je m'en souviendrai"), Then::Undo)),
            one("shorter", self.tells(self.says("Shorter", "Plus court"), Then::Undo)),
            one("invoices", self.tells(self.says("The invoices of May", "Les factures de mai"), Then::Undo)),
            one("bank", self.tells(self.says("I don't look at My bank any more", "Je ne regarde plus Ma banque"), Then::Undo)),
            one("lesson", self.lesson(self.says("Add a mask", "Ajoutez un masque"), Some((2, 4)))),
            one("lesson, lost", self.lesson(self.says("Go back to Layers first", "Revenez d'abord aux calques"), None)),
            one("held", held),
        ];
        all.extend(self.there().into_iter().map(|(name, shown)| one(name, shown)));
        all
    }

    fn sends_scene(&self) -> Scene {
        scene("asks, behind", vec![step(0, self.sends())], vec![1600])
    }

    fn films(&self) -> Vec<(Scene, Part, usize)> {
        let every = |from: u64, by: u64, count: u64| (0..count).map(|at| from + at * by).collect::<Vec<_>>();
        let opens = |from, shown: Shown, words, opened| Step { writing: Some(words), opened, ..step(from, shown) };
        let all = self.all_of_it();
        let mut seen = all.clone();
        seen.peek = Some(peek(1));
        let mut more = all.clone();
        let photos = self.one(8, What::Behind { window: String::new() }, "Renaming the photos");
        more.under_way.insert(0, UnderWay { far: Some((1, 3)), ..photos });
        let mut less = more.clone();
        less.under_way.remove(2);
        let words = "Put the meeting of tomorrow at three, and tell everyone about it before noon please";
        let speaks = self.0.speaks("I'm on it");
        let mut goes = self.calm();
        goes.under_way = vec![self.form()];
        let call = Shown { in_call: true, ..self.quiet() };
        let mut notes = self.taken();
        notes.in_call = true;
        let tall = (300., 0., 440., 340.);
        let line = (300., 0., 440., 60.);
        vec![
            (
                scene(
                    "opens",
                    vec![step(0, all.clone()), opens(6500, all.clone(), "", None), step(7700, all.clone())],
                    [every(6504, 32, 14), every(7000, 200, 2), every(7704, 32, 14)].concat(),
                ),
                tall,
                6,
            ),
            (
                scene(
                    "folds",
                    vec![
                        opens(0, all.clone(), "", None),
                        opens(700, all.clone(), "", Some(1)),
                        opens(780, seen.clone(), "", Some(1)),
                        opens(1900, seen, "", None),
                    ],
                    [every(704, 40, 12), vec![1500], every(1904, 40, 11)].concat(),
                ),
                tall,
                6,
            ),
            (
                scene(
                    "lines come and go",
                    vec![opens(0, all.clone(), "", None), opens(700, more, "", None), opens(1500, less, "", None)],
                    [every(704, 40, 9), every(1504, 40, 9)].concat(),
                ),
                tall,
                6,
            ),
            (
                scene(
                    "field",
                    vec![opens(0, all.clone(), "", None), opens(700, all.clone(), words, None), step(1500, all)],
                    [every(704, 32, 9), every(1504, 32, 9)].concat(),
                ),
                tall,
                6,
            ),
            (
                scene(
                    "told, then the dot",
                    vec![step(0, speaks), step(800, goes.clone())],
                    [every(800, 200, 4), every(1900, 40, 12), vec![2900], every(6860, 40, 20)].concat(),
                ),
                line,
                5,
            ),
            (
                scene(
                    "asks",
                    vec![step(0, goes.clone()), step(6500, self.sends()), step(7700, goes)],
                    [every(6504, 32, 14), vec![7600], every(7704, 32, 15)].concat(),
                ),
                tall,
                6,
            ),
            (
                scene(
                    "call",
                    vec![
                        step(0, self.calm()),
                        step(300, call.clone()),
                        step(1500, notes),
                    ],
                    [every(304, 40, 10), every(1504, 40, 12), every(6500, 40, 14)].concat(),
                ),
                (300., 0., 440., 220.),
                6,
            ),
        ]
    }
}

/// The ball has come by then.
const RESTS: u64 = 1500;

impl Goes {
    /// The ball opens, one of what is under way does, and it goes back.
    fn opened(&self) -> (Scene, Part) {
        let opens = |from, shown: &Shown, opened| Step { writing: Some(""), opened, ..step(from, shown.clone()) };
        let all = self.all_of_it();
        let mut seen = all.clone();
        seen.peek = Some(peek(1));
        let steps = vec![
            step(0, all.clone()),
            opens(7400, &all, None),
            opens(10_200, &all, Some(1)),
            opens(10_280, &seen, Some(1)),
            step(13_800, all),
        ];
        // Only the dot is left of what was told as it began.
        (film::video("opens", steps, 6200, 15_600), (280., 0., 480., 372.))
    }

    /// From a call that begins to its notes.
    fn noted(&self) -> (Scene, Part) {
        const TAKES: u64 = RESTS + 2900;
        let mut notes = self.taken();
        notes.in_call = true;
        notes.under_way[0].what = What::Notes { since: SystemTime::now() + Duration::from_millis(TAKES) };
        let mut written = notes.clone();
        (written.in_call, written.muted, written.notes) = (false, false, None);
        written.view.status = Status::Listening;
        written.under_way[0].stands = Stands::Ends;
        written.under_way[0].name = self.says("Writing the notes", "Rédaction des notes").into();
        let ready = self.tells(self.says("The notes are ready", "Les notes sont prêtes"), Then::Open);
        let steps = vec![
            step(0, self.calm()),
            step(RESTS + 400, Shown { in_call: true, ..self.quiet() }),
            step(TAKES, notes),
            step(TAKES + 3000, written),
            step(TAKES + 4800, ready),
        ];
        (film::video("call", steps, RESTS, TAKES + 7300), (280., 0., 480., 240.))
    }

    /// Work behind asks something, and goes on once it is answered.
    fn answered(&self) -> (Scene, Part) {
        let mut goes = self.calm();
        goes.under_way = vec![self.form()];
        let filled = self.tells(self.says("The form is filled in", "Le formulaire est rempli"), Then::ShowMe);
        let steps = vec![
            step(0, self.calm()),
            step(RESTS + 400, goes.clone()),
            step(RESTS + 2900, self.sends()),
            step(RESTS + 7100, goes),
            step(RESTS + 9500, filled),
        ];
        (film::video("asks", steps, RESTS, RESTS + 12_100), (280., 0., 480., 316.))
    }
}

/// What moves, as a screen shows it: a folder of frames each, sixty a second.
/// Only the one that is named after `--video`, when one is. To make one a video:
/// `ffmpeg -framerate 60 -i opens/%04d.png -c:v libx264 -crf 16 -pix_fmt yuv420p -movflags +faststart opens.mp4`
pub async fn videos(folder: &Path, cx: &mut AsyncApp) -> anyhow::Result<()> {
    let goes = Goes(Tells(Language::English));
    let only = std::env::args().skip_while(|argument| argument != "--video").nth(1);
    for video in [Goes::opened, Goes::noted, Goes::answered, Goes::questioned] {
        let (mut scene, part) = video(&goes);
        if only.as_ref().is_some_and(|only| only != scene.name) {
            continue;
        }
        scene.scale = Some(1.5);
        let frames = folder.join(scene.name);
        std::fs::create_dir_all(&frames)?;
        let mut at = 0;
        let keeps = |mut picture| {
            film::on_desk(&mut picture, Mode::Light);
            at += 1;
            Ok(picture.save(frames.join(format!("{at:04}.png")))?)
        };
        film::plays(&scene, Language::English, Mode::Light, part, keeps, cx).await?;
    }
    Ok(())
}

const LOOKS: [(&str, Language, Mode, f32); 4] = [
    ("en-light-100", Language::English, Mode::Light, 1.),
    ("en-dark-150", Language::English, Mode::Dark, 1.5),
    ("fr-light-150", Language::French, Mode::Light, 1.5),
    ("fr-dark-100", Language::French, Mode::Dark, 1.),
];

/// All that is asked, side by side.
pub async fn questions(folder: &Path, cx: &mut AsyncApp) -> anyhow::Result<()> {
    for (name, language, mode, scale) in LOOKS {
        let goes = Goes(Tells(language));
        let alone = |all: Vec<(&'static str, Shown)>| all.into_iter().map(|(name, shown)| (name, shown, None)).collect();
        for (of, all, columns, high) in [
            ("questions", goes.questions(), 3, 310.),
            ("needs", alone(goes.needs()), 2, 150.),
            ("voice", alone(goes.learnt()), 3, 170.),
            ("guests", alone(goes.guests()), 3, 170.),
        ] {
            let mut pictures = Vec::new();
            for (name, shown, writing) in all {
                // What someone else says comes once the ball is there.
                let mut steps = vec![Step { writing, ..step(0, shown.clone()) }];
                if shown.left_alone > 0 {
                    steps = vec![step(0, goes.calm()), step(1000, shown)];
                }
                let mut scene = scene(name, steps, vec![1600]);
                scene.scale = Some(scale);
                pictures.extend(film::play(&scene, language, mode, (300., 0., 440., high), cx).await?);
            }
            sheet(&pictures, columns, mode).save(folder.join(format!("{of}-{name}.png")))?;
        }
    }
    Ok(())
}

pub async fn all(folder: &Path, cx: &mut AsyncApp) -> anyhow::Result<()> {
    questions(folder, cx).await?;
    for (name, language, mode, scale) in LOOKS {
        for place in [Place::Top, Place::Bottom] {
            let (mut cards, mut lines) = (Vec::new(), Vec::new());
            for (mut scene, high) in Goes(Tells(language)).states() {
                (scene.place, scene.scale) = (place, Some(scale));
                let from = if place == Place::Bottom { HIGH - high } else { 0. };
                let part = ((WIDE - 440.) / 2., from, 440., high);
                let pictures = film::play(&scene, language, mode, part, cx).await?;
                if high > 60. { &mut cards } else { &mut lines }.extend(pictures);
            }
            sheet(&cards, 3, mode).save(folder.join(format!("cards-{name}-{place:?}.png")))?;
            sheet(&lines, 3, mode).save(folder.join(format!("lines-{name}-{place:?}.png")))?;
        }
    }
    let goes = Goes(Tells(Language::English));
    for (mut scene, part, columns) in goes.films() {
        scene.scale = Some(1.);
        let pictures = film::play(&scene, Language::English, Mode::Light, part, cx).await?;
        sheet(&pictures, columns, Mode::Light).save(folder.join(format!("card-film {}.png", scene.name)))?;
    }
    // From below, from a side and from a corner.
    for (place, left, from) in [
        (Place::Bottom, 300., 280.),
        (Place::Left, 0., 140.),
        (Place::TopRight, WIDE - 440., 0.),
    ] {
        for (mut scene, _, columns) in goes.films().into_iter().take(4) {
            (scene.scale, scene.place) = (Some(1.), place);
            let part = (left, from, 440., 340.);
            let pictures = film::play(&scene, Language::English, Mode::Dark, part, cx).await?;
            sheet(&pictures, columns, Mode::Dark).save(folder.join(format!("card-film {place:?} {}.png", scene.name)))?;
        }
    }
    Ok(())
}
