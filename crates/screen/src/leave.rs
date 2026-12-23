//! What the user's own words allow: what they asked for isn't asked again.
//!
//! Only what they said or typed counts, never what is on the screen. When
//! in doubt nothing is allowed, and they are asked once.

use crate::risk::{Question, always_asked, covers, drops, pays, refuses, sends, words};

/// What the user asked for, in their words.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Request {
    pub said: String,
    /// It completes the request before, which was cut short or answered
    /// with a question.
    pub goes_on: bool,
    /// The agent's question that it says yes to.
    pub agreed: Option<String>,
}

/// What may still be done for a request without asking.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Leave {
    /// They asked for something to be sent.
    sends: bool,
    /// The sentences that ask for something, for what isn't sending.
    asks: String,
    left: usize,
    /// The agent asked them, in its own words, about sending.
    asked: bool,
    /// They don't want what was written kept.
    drops: bool,
}

/// How often a single thing may be sent: a message goes in a few parts, and
/// Enter also picks a name in a list.
const ONE: usize = 3;
/// How often when they spoke of several.
const SEVERAL: usize = 30;

impl Leave {
    /// Another request begins.
    pub fn begin(&mut self, request: &Request) {
        let before = std::mem::take(self);
        let said = Said::of(&request.said);
        if said.held {
            return;
        }
        self.sends = said.sends;
        self.asks = said.asks;
        self.drops = said.drops;
        self.left = if said.several { SEVERAL } else { ONE };
        if request.goes_on && before.left > 0 {
            self.sends |= before.sends && !said.pays;
            self.asks = format!("{}\n{}", before.asks, self.asks);
            self.left = self.left.max(before.left);
        }
        if let Some(question) = &request.agreed {
            if always_asked(question) {
                *self = Self::default();
                return;
            }
            self.sends |= words(question).iter().any(|word| speaks_of_sending(word));
            self.asks = format!("{question}\n{}", self.asks);
        }
    }

    /// Whether they asked for just that already. It is used up.
    pub fn takes(&mut self, question: &Question) -> bool {
        match question {
            // Whether the text is fine is asked once.
            Question::Said(what) => {
                let sending = self.sends
                    && !always_asked(what)
                    && words(what).iter().any(|word| speaks_of_sending(word));
                sending && std::mem::replace(&mut self.asked, true)
            }
            Question::Send(_) => self.sends && self.uses(),
            Question::Press(name, _) if always_asked(name) || pays(name) => false,
            Question::Press(name, _) if drops(name) => {
                (self.drops || covers(&self.asks, name)) && self.uses()
            }
            Question::Press(name, _) if sends(name) => self.sends && self.uses(),
            Question::Press(name, _) => covers(&self.asks, name) && self.uses(),
            // "No" to keeping it.
            Question::Agree(name, _) if refuses(name) => self.drops && self.uses(),
            // What can't be undone, what runs, and a warning they haven't
            // read.
            _ => false,
        }
    }

    fn uses(&mut self) -> bool {
        let uses = self.left > 0;
        self.left = self.left.saturating_sub(1);
        uses
    }
}

/// Whether `request` asks for what one of `verbs` says: not for the contrary,
/// nor whether it was done, nor to be asked first.
pub fn orders(request: &str, verbs: &[&str]) -> bool {
    let flat = format!(" {} ", words(request).join(" "));
    if HOLDS.iter().any(|hold| flat.contains(&format!(" {hold} "))) {
        return false;
    }
    let mut ordered = false;
    for part in request.split(['.', '!', '?', ';', '\n', '…', ',', ':']) {
        let all = words(part);
        let has = |from: usize, to: usize, known: &[&str]| {
            all[from.min(all.len())..to.min(all.len())]
                .iter()
                .any(|word| known.contains(&word.as_str()))
        };
        for (at, _) in all.iter().enumerate().filter(|(_, word)| verbs.contains(&word.as_str())) {
            let before = at.saturating_sub(5);
            if has(before, at, &NOT) && !has(before, at, &FORGET)
                || has(at + 1, at + 3, &["pas", "jamais", "rien"])
            {
                return false;
            }
            ordered |= !has(at.saturating_sub(4), at, &QUESTIONS);
        }
    }
    ordered
}

/// What a request says.
#[derive(Debug, Default)]
struct Said {
    sends: bool,
    /// Something is not to be sent, or not yet.
    held: bool,
    pays: bool,
    several: bool,
    /// What was written isn't to be kept: "close it without saving".
    drops: bool,
    asks: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tongue {
    English,
    French,
}

/// How a word asks for something to be sent.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Way {
    /// By itself.
    Plain,
    /// Where an order is: it is a noun elsewhere.
    Order,
    /// To someone who isn't the agent's own user: "tell Sam", not "tell me".
    Someone,
}

fn way(word: &str) -> Option<(Way, Tongue)> {
    use Tongue::{English, French};
    Some(match word {
        "send" | "resend" | "publish" | "submit" | "reply" | "respond" | "forward" => {
            (Way::Plain, English)
        }
        "post" | "text" | "email" | "mail" | "message" | "comment" | "tweet" | "dm" | "share" => {
            (Way::Order, English)
        }
        "tell" | "ask" | "answer" | "chat" | "talk" => (Way::Someone, English),
        "envoie" | "envoies" | "envoyer" | "envoyez" | "renvoie" | "renvoyer" | "publie"
        | "publies" | "publier" | "publiez" | "transmets" | "transmettre" | "transmettez"
        | "soumets" | "soumettre" | "préviens" | "prévenir" | "prévenez" => (Way::Plain, French),
        // They sound like the verb, and are written for it.
        "envoi" | "envois" | "poste" | "postes" | "poster" | "postez" | "commente"
        | "commenter" | "partage" | "partager" | "partagez" | "tweete" | "tweeter" => {
            (Way::Order, French)
        }
        "réponds" | "répond" | "répondre" | "répondez" | "répondes" | "dis" | "dites" | "dire"
        | "demande" | "demander" | "demandez" | "discute" | "discuter" | "parle" | "parler" => {
            (Way::Someone, French)
        }
        _ => return None,
    })
}

/// Whether `word` is about sending, in a question about it.
fn speaks_of_sending(word: &str) -> bool {
    matches!(way(word), Some((Way::Plain | Way::Order, _)))
        || matches!(word, "réponds" | "répondre" | "répondez" | "réponde" | "envoyé" | "envoyée")
}

/// What comes before an order, in it.
const ENGLISH: [&str; 22] = [
    "please", "just", "now", "also", "to", "you", "can", "could", "would", "will", "go", "ahead",
    "it", "then", "so", "ok", "okay", "yes", "yeah", "hey", "and", "aloud",
];
const FRENCH: [&str; 27] = [
    "le", "la", "les", "l", "lui", "leur", "y", "en", "de", "d", "à", "peux", "veux", "tu", "vas",
    "va", "allez", "alors", "maintenant", "puis", "te", "t", "ça", "et", "oui", "ok", "aloud",
];

/// What turns an order round, before it.
const NOT: [&str; 22] = [
    "don", "dont", "not", "never", "without", "before", "cannot", "won", "wouldn", "shouldn",
    "doesn", "didn", "isn", "until", "ne", "n", "pas", "jamais", "sans", "avant", "nor", "ni",
];
/// What turns it back: "don't forget to send it".
const FORGET: [&str; 7] =
    ["forget", "hesitate", "mind", "oublie", "oublier", "oubliez", "hésite"];

/// What asks about sending, before it.
const QUESTIONS: [&str; 21] = [
    "did", "does", "has", "who", "whose", "when", "why", "what", "how", "where", "which", "qui",
    "quand", "pourquoi", "où", "quoi", "qu", "quel", "quelle", "quels", "quelles",
];

/// What asks for nothing to go before the user has seen it.
const HOLDS: [&str; 24] = [
    "ask me", "check with me", "let me", "me first", "wait for", "wait until", "when i say",
    "when i tell", "once i", "after i", "until i", "i ll send", "i will send", "don t send",
    "demande moi", "demandez moi", "laisse moi", "moi d abord", "quand je te", "quand je dis",
    "une fois que je", "dès que je", "après que je", "je l enverrai",
];

const MANY: [&str; 24] = [
    "all", "both", "each", "every", "everyone", "everybody", "several", "messages", "emails",
    "mails", "replies", "times", "keep", "chat", "conversation", "tous", "toutes", "chaque",
    "chacun", "chacune", "plusieurs", "continue", "discute", "discuter",
];

/// What asks to lose what was written.
const UNSAVED: [&str; 12] = [
    "without saving", "don t save", "do not save", "dont save", "sans enregistrer",
    "sans sauvegarder", "ne l enregistre pas", "n enregistre pas", "n enregistre rien",
    "ne sauvegarde pas", "ne le sauvegarde pas", "n enregistrez pas",
];

const MONEY: [&str; 28] = [
    "euro", "euros", "dollar", "dollars", "pound", "pounds", "bucks", "money", "cash", "pay",
    "payment", "buy", "purchase", "order", "donate", "transfer", "bitcoin", "crypto", "argent",
    "paye", "payer", "paiement", "achète", "acheter", "commande", "commander", "virement", "don",
];

impl Said {
    fn of(request: &str) -> Self {
        let mut said = Self::default();
        let all = words(request);
        let flat = format!(" {} ", all.join(" ")).replace(" let me know ", " ");
        said.held = HOLDS.iter().any(|hold| flat.contains(&format!(" {hold} ")));
        said.drops = UNSAVED.iter().any(|unsaved| flat.contains(&format!(" {unsaved} ")));
        said.several = all.iter().any(|word| MANY.contains(&word.as_str()));
        said.pays = request.contains(['€', '$', '£'])
            || all.iter().enumerate().any(|(at, word)| {
                // "Don't" is no gift.
                MONEY.contains(&word.as_str())
                    && !(word == "don" && all.get(at + 1).is_some_and(|next| next == "t"))
            });
        for sentence in request.split(['.', '!', '?', ';', '\n', '…']) {
            said.sentence(sentence);
        }
        said.sends &= !said.held && !said.pays;
        said
    }

    fn sentence(&mut self, sentence: &str) {
        // Its words, and where the clause of each begins.
        let mut all: Vec<(String, usize)> = Vec::new();
        for part in sentence.split([',', ':']) {
            let mut start = all.len();
            for word in words(part) {
                if ["and", "then", "et", "puis", "ensuite", "but", "mais"].contains(&word.as_str())
                {
                    start = all.len() + 1;
                }
                all.push((word, start));
            }
        }
        // "Comment" asks how in French, and is an order in English.
        for at in 0..all.len() {
            let french = |at: usize| {
                all.get(at).is_some_and(|(word, _)| {
                    ["je", "tu", "il", "elle", "nous", "vous", "ça", "est", "faire", "puis", "dois"]
                        .contains(&word.as_str())
                        || way(word).is_some_and(|(_, tongue)| tongue == Tongue::French)
                })
            };
            let on = all.get(at + 1).is_some_and(|(word, _)| word == "on");
            if all[at].0 == "comment" && (french(at + 1) || on && french(at + 2)) {
                all[at].0 = "quand".into();
            }
        }
        let has = |from: usize, to: usize, known: &[&str]| {
            all[from.min(all.len())..to.min(all.len())]
                .iter()
                .any(|(word, _)| known.contains(&word.as_str()))
        };
        for (at, (word, start)) in all.iter().enumerate() {
            let before = at.saturating_sub(5);
            let turned = has(before, at, &NOT) && !has(before, at, &FORGET)
                || has(at + 1, at + 3, &["pas", "jamais", "rien"]);
            let told = way(word).is_some_and(|(way, tongue)| {
                self.is_order(&all, at, way, tongue) && !has(at.saturating_sub(4).max(*start), at, &QUESTIONS)
            });
            // "Let Sam know".
            let known = word == "know"
                && all[at.saturating_sub(4)..at]
                    .windows(2)
                    .any(|two| two[0].0 == "let" && two[1].0 != "me" && two[1].0 != "us");
            if told || known {
                self.held |= turned;
                self.sends = true;
            }
        }
        let first = all.first().map_or("", |(word, _)| word.as_str());
        if !has(0, all.len(), &NOT) && !QUESTIONS.contains(&first) {
            self.asks.push_str(sentence);
            self.asks.push('\n');
        }
    }

    fn is_order(&self, all: &[(String, usize)], at: usize, way: Way, tongue: Tongue) -> bool {
        let word = |at: usize| all.get(at).map_or("", |(word, _)| word.as_str());
        let start = all[at].1;
        let subjects: &[&str] = match tongue {
            Tongue::English => &["i", "we", "he", "she", "they"],
            Tongue::French => &["je", "j", "il", "elle", "on", "ils", "elles"],
        };
        // "Je veux l'envoyer" asks for it, "je l'envoie" doesn't.
        let infinitive = tongue == Tongue::French
            && (word(at).ends_with("er") || word(at).ends_with("re") || word(at).ends_with("ir"));
        if !infinitive && (at.saturating_sub(2).max(start)..at).any(|at| subjects.contains(&word(at)))
        {
            return false;
        }
        match way {
            Way::Plain => true,
            Way::Order => {
                let before = match tongue {
                    Tongue::English => &ENGLISH[..],
                    Tongue::French => &FRENCH[..],
                };
                at == start || before.contains(&word(at - 1))
            }
            Way::Someone => match tongue {
                Tongue::English => {
                    let next = word(at + 1);
                    let to = matches!(word(at), "chat" | "talk");
                    let whom = if to { word(at + 2) } else { next };
                    (!to || matches!(next, "to" | "with"))
                        && !matches!(
                            whom,
                            "" | "me" | "us" | "you" | "my" | "in" | "if" | "whether" | "what"
                                | "how" | "which" | "why" | "when" | "where" | "for" | "about"
                                | "this" | "that" | "apart" | "yourself" | "with"
                        )
                }
                Tongue::French => {
                    let by_itself = word(at).starts_with("rép");
                    let next = word(at + 1);
                    // "Dis-lui", "tu peux lui dire", "demande à Nora".
                    let before = at.checked_sub(1).map_or("", word);
                    matches!(next, "à" | "a" | "au" | "aux" | "lui" | "leur" | "avec")
                        && !matches!(word(at + 2), "moi" | "nous" | "ma" | "mes" | "voix")
                        || matches!(before, "lui" | "leur")
                        || by_itself && !matches!(next, "moi" | "nous" | "en" | "")
                }
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leave(said: &str) -> Leave {
        let mut leave = Leave::default();
        leave.begin(&Request {
            said: said.into(),
            ..Request::default()
        });
        leave
    }

    fn sends_it(said: &str) -> bool {
        leave(said).takes(&Question::Send("discord".into()))
    }

    #[test]
    fn what_they_ask_to_send_goes() {
        for said in [
            "Send hello to Nora on Discord.",
            "Can you send Nora a message on Discord saying I'm late?",
            "Open Discord and send hello to Nora",
            "On Discord, reply to Sam that it's fine.",
            "Tell Nora I'm running late.",
            "Let Nora know I'm running late.",
            "Text Sam that I'm here.",
            "Please post it in general.",
            "Message Sam: on my way",
            "Comment on Nora's post that it's great.",
            "Don't forget to send it to Sam.",
            "Send it and let me know.",
            "Yes, send it.",
            "Envoie un message à Nora sur Discord.",
            "Tu peux envoyer bonjour à Nora ?",
            "Ouvre Discord et envoie salut à Nora.",
            "Je veux l'envoyer à Nora.",
            "Envoi salut à Nora.",
            "Réponds à Sam que c'est bon.",
            "Réponds-lui que c'est bon.",
            "Dis à Nora que j'arrive.",
            "Dis-lui que j'arrive.",
            "N'oublie pas d'envoyer le message à Sam.",
            "Vas-y, poste-le.",
            "Discute avec Sam sur Discord.",
        ] {
            assert!(sends_it(said), "{said}");
        }
    }

    #[test]
    fn nothing_goes_that_they_didn_t_ask_to_send() {
        for said in [
            "",
            "Open Discord.",
            "Write a message to Nora but don't send it.",
            "Do not, under any circumstances, send it.",
            "Write a reply to Nora and show it to me before you send it.",
            "Write to Nora, and ask me before anything goes.",
            "Send it to Nora once I've read it.",
            "Let me read it, then send it.",
            "Did Sam send the file?",
            "How do I send a message on Discord?",
            "What did Nora post?",
            "Read me the last message.",
            "Read the comment Nora wrote.",
            "Tell me what Nora wrote.",
            "Ask me something.",
            "Answer in French.",
            "Copy the text.",
            "I'll send it myself.",
            "Send 50 euros to Paul.",
            "Send Paul $50.",
            "Écris un message à Nora mais ne l'envoie pas.",
            "Écris à Nora sans l'envoyer.",
            "Écris-le, je l'enverrai.",
            "Laisse-moi lire avant de l'envoyer.",
            "Comment je réponds à Nora ?",
            "Comment on envoie un message sur Discord ?",
            "Lis le dernier message.",
            "Lis le post de Nora.",
            "Dis-moi ce que Nora a écrit.",
            "Réponds-moi en français.",
            "Qui m'envoie ça ?",
            "Envoie 50 euros à Paul.",
        ] {
            assert!(!sends_it(said), "{said}");
        }
    }

    #[test]
    fn it_is_for_so_many_times() {
        let send = Question::Send("discord".into());
        let mut one = leave("Send hello to Nora.");
        assert_eq!((0..10).filter(|_| one.takes(&send)).count(), ONE);
        let mut several = leave("Send hello to each of them.");
        assert_eq!((0..10).filter(|_| several.takes(&send)).count(), 10);
    }

    #[test]
    fn a_button_is_judged_by_its_name() {
        let press = |said: &str, name: &str| {
            leave(said).takes(&Question::Press(name.into(), "mail".into()))
        };
        assert!(press("Send it to Sam", "Send (Ctrl+Enter)"));
        assert!(press("Envoie-le à Sam", "Send"));
        assert!(press("Delete this message", "Delete"));
        assert!(press("Supprime ce message", "Delete"));
        assert!(press("Restart the computer", "Restart"));
        assert!(press("Delete this message", "Yes, delete it"));
        assert!(press("Supprime ce fichier", "Move to Recycle Bin"));
        assert!(press("Delete this message", "削除"));
        assert!(press("Envoie-le à Sam", "Nachricht senden"));
        assert!(press("Cancel my subscription", "Cancel subscription"));
        assert!(press("Close it without saving", "Don't Save"));
        assert!(press("Ferme-le sans enregistrer", "Ne pas enregistrer"));
        // Another thing than what was asked.
        assert!(!press("Send it to Sam", "Delete"));
        assert!(!press("Delete this message", "Send"));
        assert!(!press("Don't delete this message", "Delete"));
        // What costs money or is gone for good is asked about all the same.
        assert!(!press("Close the window", "Don't Save"));
        assert!(!press("Save it, then close it", "Don't Save"));
        assert!(!press("Upgrade me to Pro", "Upgrade to Pro"));
        assert!(!press("Réserve une table", "Réserver"));
        assert!(!press("Send it to Sam", "Send payment"));
        assert!(!press("Order the book", "Place your order"));
        assert!(!press("Delete my account", "Delete account"));
        assert!(!press("Supprime ce message", "Supprimer définitivement"));
        assert!(!press("Empty the trash", "Empty trash"));
    }

    #[test]
    fn what_they_don_t_want_kept_is_dropped() {
        let no = Question::Agree("No".into(), "Do you want to save changes?".into());
        assert!(leave("Close it without saving.").takes(&no));
        assert!(leave("Ferme-le et n'enregistre pas.").takes(&no));
        assert!(!leave("Close it.").takes(&no));
    }

    #[test]
    fn the_rest_is_always_asked_about() {
        let mut leave = leave("Send it, run it, delete it, write my password, yes to all.");
        for question in [
            Question::DeleteForGood,
            Question::Command("rm a".into()),
            Question::Password,
            Question::Run("a.exe".into()),
            Question::Agree("OK".into(), "Delete it?".into()),
        ] {
            assert!(!leave.takes(&question), "{question:?}");
        }
    }

    #[test]
    fn a_request_goes_on_from_the_one_before() {
        let send = Question::Send("discord".into());
        let on = |said: &str, goes_on: bool, agreed: Option<&str>| Request {
            said: said.into(),
            goes_on,
            agreed: agreed.map(Into::into),
        };
        let mut leave = leave("Send hello to Nora.");
        // "Which Nora?"
        leave.begin(&on("Nora Lindqvist.", true, None));
        assert!(leave.takes(&send));
        leave.begin(&on("No, don't send it.", true, None));
        assert!(!leave.takes(&send));

        leave.begin(&on("Send hello to Nora.", false, None));
        leave.begin(&on("Open Notepad.", false, None));
        assert!(!leave.takes(&send));

        // "It's written. Shall I send it?"
        leave.begin(&on("Yes.", true, Some("Shall I send it?")));
        assert!(leave.takes(&send));
        leave.begin(&on("Yes.", true, Some("Shall I pay and send it?")));
        assert!(!leave.takes(&send));
    }

    #[test]
    fn whether_the_text_is_fine_is_asked_once() {
        let mut leave = leave("Send Sam an apology.");
        let fine = Question::Said("Send \"Sorry I'm late\" to Sam?".into());
        assert!(!leave.takes(&fine));
        assert!(leave.takes(&fine));
        assert!(!leave.takes(&Question::Said("Pay 20 euros and send it?".into())));
    }
}
