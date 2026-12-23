//! A title for a conversation no agent gave one: the beginning of the first
//! thing the user asked for.

/// The most letters of one.
const LONGEST: usize = 48;

/// What is said before what is wanted, and says nothing of it.
const BEFORE: [&str; 44] = [
    "hey", "hi", "hello", "ok", "okay", "so", "well", "please", "aloud", "could you", "can you", "would you",
    "will you", "i want you to", "i'd like you to", "i need you to", "i would like you to", "help me", "tell me",
    "bonjour", "salut", "coucou", "alors", "bon", "bah", "euh", "um", "uh", "s'il te plaît", "s'il vous plaît",
    "est-ce que tu peux", "est-ce que tu pourrais", "est-ce que vous pouvez", "est-ce que vous pourriez",
    "tu peux", "tu pourrais", "peux-tu", "pourrais-tu", "vous pouvez", "pouvez-vous", "pourriez-vous",
    "j'aimerais que tu", "je voudrais que tu", "dis-moi",
];

/// Where a title may be cut.
const JOINS: [&str; 16] = [
    "and", "then", "because", "so", "but", "which", "with", "for", "et", "puis", "parce", "mais", "qui", "avec",
    "pour", "que",
];

/// A title out of `request`: its first words that say something. Empty when
/// none does.
pub fn of_request(request: &str) -> String {
    request.lines().map(of_line).find(|title| !title.is_empty()).unwrap_or_default()
}

fn of_line(line: &str) -> String {
    let mut text = line;
    loop {
        text = text.trim_start_matches(|letter: char| !letter.is_alphanumeric());
        let Some(rest) = BEFORE.iter().find_map(|before| after(text, before)) else { break };
        text = rest;
    }
    // One sentence of it, if that says enough.
    let sentence = text.split_inclusive(['.', '?', '!', ';', '…']).next().unwrap_or_default();
    let sentence = if sentence.split_whitespace().count() >= 2 { sentence } else { text };
    tidy(sentence.trim().trim_end_matches(['.', '!', ';', '…', ',']))
}

/// What follows `before` in `text`, when it begins with these words.
fn after<'a>(text: &'a str, before: &str) -> Option<&'a str> {
    let mut letters = text.chars();
    for wanted in before.chars() {
        let letter = letters.next()?;
        if !letter.to_lowercase().eq([wanted]) && !(letter == '’' && wanted == '\'') {
            return None;
        }
    }
    let rest = letters.as_str();
    rest.chars().next().is_none_or(|next| !next.is_alphanumeric() && !"'’-".contains(next)).then_some(rest)
}

/// `title` on one line, short, with a capital.
pub fn tidy(title: &str) -> String {
    let title = title.trim().trim_matches(['"', '“', '”', '«', '»']).trim();
    let words: Vec<&str> = title.split_whitespace().collect();
    let mut kept = 0;
    let mut long = 0;
    for word in &words {
        long += word.chars().count() + usize::from(kept > 0);
        if long > LONGEST {
            break;
        }
        kept += 1;
    }
    if kept < words.len() {
        // Not in the middle of what a word begins.
        let at = words[..kept].iter().rposition(|word| JOINS.contains(&word.to_lowercase().as_str()));
        kept = at.filter(|at| *at >= 3).unwrap_or(kept);
    }
    let short = if kept == 0 {
        title.chars().take(LONGEST).collect()
    } else {
        words[..kept].join(" ")
    };
    let mut letters = short.trim_end_matches([',', ':', ';']).chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_title_is_the_beginning_of_what_was_asked_first() {
        for (said, title) in [
            ("Go through the invoices of May.", "Go through the invoices of May"),
            ("Hey, could you find a house for August? Near the sea.", "Find a house for August?"),
            ("OK so, please open Slack", "Open Slack"),
            (
                "Est-ce que tu peux me trouver un train pour Lyon demain matin et m'envoyer les horaires par mail",
                "Me trouver un train pour Lyon demain matin",
            ),
            ("S'il te plaît, écris à Lina.", "Écris à Lina"),
            ("Éteins la musique", "Éteins la musique"),
            ("Hello.", ""),
            ("...", ""),
            ("Okay google maps", "Google maps"),
            ("So.\nWhat is this?", "What is this?"),
        ] {
            assert_eq!(of_request(said), title, "{said}");
        }
        let long = "x".repeat(300);
        assert_eq!(of_request(&long).chars().count(), LONGEST);
        assert_eq!(tidy("\"Invoices of May\"\n"), "Invoices of May");
    }
}
