//! Whether what the user says allows what they were asked.
//!
//! Only a short answer that says nothing else is taken: "yes, but not that
//! file" allows nothing.

/// What an answer out loud means.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Allow,
    Deny,
}

/// Each of these allows by itself.
const ALLOW: [&str; 54] = [
    "yes", "yeah", "yep", "yup", "sure", "sure thing", "ok", "okay", "allow", "allow it", "approve",
    "approved", "go ahead", "go for it", "do it", "of course", "absolutely", "certainly", "you can",
    "you may", "i confirm", "perfect", "oui", "ouais", "d accord", "vas y", "allez y", "autorise",
    "accepte", "fais le", "faites le", "c est bon", "bien sûr", "bien entendu", "absolument",
    "tout à fait", "tu peux", "vous pouvez", "je confirme", "parfait", "ça marche", "ça me va",
    "volontiers", "pas de problème", "that s all right", "it s all right", "that s ok", "that s okay", "it s ok",
    "it s okay", "ça me convient", "cela me convient", "c est ok", "allez",
];

/// These are said with one of them, and allow nothing alone.
const WITH_IT: [&str; 19] = [
    "please", "thanks", "thank you", "great", "good", "no problem", "that s fine", "it s fine",
    "send it", "s il te plaît", "s il vous plaît", "merci", "merci beaucoup", "super", "très bien",
    "envoie le", "envoie la", "envoyez le", "envoyez la",
];

const DENY: [&str; 19] = [
    "no", "nope", "no thanks", "don t", "do not", "don t do it", "deny", "refuse", "reject",
    "no don t", "non", "non merci", "refuser", "ne fais pas ça", "ne le fais pas", "surtout pas",
    "pas ça", "non ne fais pas ça", "refuse le",
];

const STOP: [&str; 14] = [
    "stop", "stop it", "stop that", "cancel", "cancel that", "never mind", "nevermind", "arrête",
    "arrête toi", "arrête ça", "annule", "laisse tomber", "stop stop", "shut up",
];

/// What is said to someone at work without asking them anything: it is all
/// right, or it goes on.
const ALONG: [&str; 82] = [
    "ok", "okay", "yes", "yeah", "yep", "sure", "right", "alright", "all right", "good", "great",
    "nice", "nice one", "cool", "perfect", "awesome", "excellent", "amazing", "lovely", "very good",
    "looks good", "well done", "good job", "thanks", "thank you", "got it", "i see", "go on",
    "keep going", "continue", "carry on", "go ahead", "no problem", "take your time", "exactly",
    "interesting", "wow", "mm", "mmm", "hm", "hmm", "mhm", "uh huh", "oh", "ah", "oui", "ouais",
    "d accord", "super", "parfait", "génial", "très bien", "bien", "c est bien", "nickel", "top",
    "impeccable", "merci", "merci beaucoup", "vas y", "allez y", "continuez", "exactement", "voilà",
    "je vois", "compris", "prends ton temps", "pas de souci", "pas de problème", "intéressant",
    "bravo", "bien joué", "beau travail", "hum", "euh", "uh", "um", "eh bien", "bon", "ça marche",
    "ça roule", "très joli",
];

/// Whether `said` is only that, once or several times. With `begun`, whether
/// it may still be, once whole.
fn along(said: &str, begun: bool) -> bool {
    let after = |rest: &str| rest.is_empty() || rest.starts_with(' ');
    said.is_empty()
        || ALONG.iter().any(|one| {
            begun && one.starts_with(said)
                || said
                    .strip_prefix(one)
                    .is_some_and(|rest| after(rest) && along(rest.trim_start(), begun))
        })
}

/// Whether `said` is only words of `some` and `others`, one after the other,
/// with one of `some` at least.
fn made_of(said: &str, some: &[&str], others: &[&str]) -> bool {
    let rest = |one: &&str| {
        let rest = said.strip_prefix(*one)?;
        (rest.is_empty() || rest.starts_with(' ')).then(|| rest.trim_start())
    };
    let ends = |rest: &str| {
        rest.is_empty() || made_of(rest, some, others) || made_of(rest, others, &[])
    };
    some.iter().filter_map(rest).any(ends)
        || others.iter().filter_map(rest).any(|rest| made_of(rest, some, others))
}

/// Whether `said`, to an agent at work, changes nothing of what it does.
pub fn goes_along(said: &str) -> bool {
    along(&plain(said), false)
}

/// Whether `said`, that isn't whole, may still change nothing.
pub fn may_go_along(said: &str) -> bool {
    along(&plain(said), true)
}

/// What `said` means as an answer: `None` when it is anything else.
pub fn verdict(said: &str) -> Option<Verdict> {
    let said = plain(said);
    if made_of(&said, &DENY, &[]) || STOP.contains(&said.as_str()) {
        Some(Verdict::Deny)
    } else if made_of(&said, &ALLOW, &WITH_IT) {
        Some(Verdict::Allow)
    } else {
        None
    }
}

/// The same, to what was `asked`: a yes may say again what it is to, and
/// nothing else. "Yes, delete it", when asked to delete.
pub fn answers(said: &str, asked: &str) -> Option<Verdict> {
    /// What stands for a thing that was named.
    const IT: [&str; 22] = [
        "it", "this", "that", "them", "these", "those", "the", "a", "to", "you", "can", "for", "in", "le", "la",
        "les", "l", "ça", "cela", "ceci", "tu", "vous",
    ];
    if let Some(verdict) = verdict(said) {
        return Some(verdict);
    }
    let said = plain(said);
    let asked = plain(asked);
    let asked: Vec<&str> = asked.split(' ').collect();
    // The same word, whatever its end: "supprime" and "supprimer".
    let same = |one: &str, other: &str| {
        let long = one.chars().zip(other.chars()).take_while(|(one, other)| one == other).count();
        one == other || long >= 4 && one.chars().count().max(other.chars().count()) - long <= 3
    };
    const NOT: [&str; 9] = ["not", "don", "t", "no", "never", "pas", "ne", "non", "jamais"];
    let again = |word: &str| !NOT.contains(&word) && (IT.contains(&word) || asked.iter().any(|one| same(one, word)));
    let yes = ALLOW.iter().filter_map(|one| said.strip_prefix(one)).any(|rest| {
        let rest = rest.strip_prefix(' ').unwrap_or_default();
        !rest.is_empty() && rest.split(' ').all(again)
    });
    yes.then_some(Verdict::Allow)
}

/// Whether `said` names a step that isn't the one `asked`: a yes to something
/// else.
pub fn is_of_another(said: &str, asked: &str) -> bool {
    let has = |text: &str, some: &[&str]| {
        plain(text).split(' ').any(|word| some.iter().any(|of| word.starts_with(of)))
    };
    let sends = ["send", "envo"];
    has(said, &sends) && !has(asked, &sends) && !has(asked, &TO_OTHERS)
}

/// How words start that are about sending something.
const TO_OTHERS: [&str; 17] = [
    "answer", "comment", "email", "forward", "invit", "mail", "message", "post", "publi", "repl",
    "répon", "share", "partag", "submit", "soumet", "transf", "tweet",
];

/// Whether `said` only asks to stop.
pub fn stops(said: &str) -> bool {
    STOP.contains(&plain(said).as_str())
}

/// Whether all `said` asks is to take back what was just done. While the agent
/// `works`, "cancel" is for it.
pub fn undoes(said: &str, works: bool) -> bool {
    const UNDO: [&str; 18] = [
        "undo", "undo it", "undo that", "undo this", "undo please", "please undo", "no undo that", "no undo",
        "put it back", "annule ça", "annulez ça", "annule cela", "non annule", "non annule ça",
        "annule s il te plaît", "annulez s il vous plaît", "reviens en arrière", "revenez en arrière",
    ];
    let said = plain(said);
    UNDO.contains(&said.as_str()) || !works && ["cancel", "cancel that", "annule", "annulez"].contains(&said.as_str())
}

/// `said` in lower case, its words apart by one space, without marks.
pub fn plain(said: &str) -> String {
    said.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_answer_is_taken_in_both_languages() {
        for said in ["Yes.", "yes, go ahead", "OK!", "Oui.", "D'accord", "Vas-y !", "C'est bon."] {
            assert_eq!(verdict(said), Some(Verdict::Allow), "{said}");
        }
        for said in ["No.", "Don't!", "Non merci.", "Ne fais pas ça.", "Stop.", "Annule.", "Non, non !"] {
            assert_eq!(verdict(said), Some(Verdict::Deny), "{said}");
        }
    }

    #[test]
    fn a_yes_in_other_words_is_one() {
        for said in [
            "Yes, please.", "Sure, go ahead.", "Yes, of course.", "Of course.", "Yes, you can.", "Yes, send it.",
            "Yes yes.", "Absolutely.", "Oui oui.", "Bien sûr.", "Oui bien sûr.", "Oui, s'il te plaît.",
            "S'il te plaît, oui.", "Ok vas-y.", "D'accord, vas-y.", "Oui, tu peux.", "Oui, envoie-le.",
            "Oui, merci.", "Ouais vas-y.", "Oui, c'est bon.", "Parfait.", "Parfait, merci.", "Oui, je confirme.",
        ] {
            assert_eq!(verdict(said), Some(Verdict::Allow), "{said}");
        }
        // Said alone, these are to something else.
        for said in ["Merci.", "Please.", "Send it.", "Envoie-le.", "Très bien, merci."] {
            assert_eq!(verdict(said), None, "{said}");
        }
        // One to another step than the one asked.
        assert!(is_of_another("Yes, send it.", "Can I delete this for good?"));
        assert!(!is_of_another("Oui, envoie-le.", "Je peux l'envoyer, dans Slack ?"));
        assert!(!is_of_another("Yes, send it.", "Can I reply to Nora?"));
        assert!(!is_of_another("Oui, vas-y.", "Je peux supprimer ceci définitivement ?"));
    }

    #[test]
    fn a_yes_may_say_again_what_it_is_to() {
        for (said, asked) in [
            ("Yes, delete it.", "Can I delete this for good?"),
            ("Oui, supprime-le.", "Je peux supprimer ceci définitivement ?"),
            ("Yes, you can send it in Slack.", "Can I send it, in Slack?"),
            ("OK, envoie-le.", "Je peux l'envoyer, dans Slack ?"),
            ("Yes, that's all right.", "I need your permission. Is that all right?"),
            ("Oui, ça me convient.", "Cela vous convient ?"),
        ] {
            assert_eq!(answers(said, asked), Some(Verdict::Allow), "{said}");
        }
        for (said, asked) in [
            ("Yes, send it to Marc.", "Can I send it, in Slack?"),
            ("Yes, but not that.", "Can I delete that, but not this?"),
            ("Yes, don't delete it.", "Can I delete this for good?"),
            ("Oui, ne le supprime pas.", "Je peux supprimer ceci ?"),
            ("Delete it.", "Can I delete this for good?"),
            ("Yes, delete the other one.", "Can I delete this for good?"),
            ("Can you delete it?", "Can I delete this for good?"),
        ] {
            assert_eq!(answers(said, asked), None, "{said}");
        }
        assert_eq!(answers("No.", "Can I delete this?"), Some(Verdict::Deny));
    }

    #[test]
    fn an_answer_that_says_more_allows_nothing() {
        for said in [
            "Yes, but not that file.",
            "Yes yes yes no",
            "Did you say yes?",
            "Oui mais pas maintenant",
            "Oui, mais envoie-le à Paul.",
            "Ok, attends.",
            "Yes, you can't.",
            "Oui, non.",
            "Yes, send it to Marc.",
            "Don't stop.",
            "I would not",
            "",
        ] {
            assert_eq!(verdict(said), None, "{said}");
        }
    }

    #[test]
    fn a_word_to_someone_at_work_is_told_from_a_request() {
        for said in [
            "OK.", "Super, merci !", "Yes, perfect. Go on.", "D'accord, très bien.", "Hmm...",
            "Oh, nice!", "Vas-y, continue.",
        ] {
            assert!(goes_along(said) && may_go_along(said), "{said}");
        }
        for said in [
            "OK, but in the other folder.", "No.", "Wait.", "Attends", "Continue with the second one",
            "C'est bon.", "Oui mais pas celui-là", "Good question", "Goodbye",
        ] {
            assert!(!goes_along(said), "{said}");
        }
        assert!(may_go_along("Super, mer") && may_go_along("très"));
        assert!(!may_go_along("Super, mais"));
    }

    #[test]
    fn stopping_is_said_alone() {
        assert!(stops("Stop!"));
        assert!(stops("Laisse tomber."));
        assert!(!stops("Stop the server."));
    }
}
