//! What taking notes asks of the user, said once, before the first ones.

use speech::Language;

/// What is asked, and what there is to read before answering: the rest of what
/// was `asked` out loud, then why, and where it goes.
pub fn says(asked: &str, agent: &str, language: Language) -> (String, String) {
    let why = match language {
        Language::English => format!(
            "In many countries, France among them, they must know and agree. The sound isn't kept. The text goes to \
             {agent}, for the notes and your questions."
        ),
        Language::French => format!(
            "Dans beaucoup de pays, dont la France, ils doivent le savoir et être d'accord. Le son n'est pas gardé. \
             Le texte est envoyé à {agent}, pour les notes et vos questions."
        ),
    };
    let (question, more) = match asked.split_once("? ") {
        Some((question, more)) => (format!("{question}?"), format!("{more} {why}")),
        None => (asked.to_string(), why),
    };
    (question, more)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_is_written_down_and_where_it_goes_is_said_in_both_languages() {
        for (language, sound) in
            [(Language::English, "The sound isn't kept"), (Language::French, "Le son n'est pas gardé")]
        {
            let (question, all) = says("Do the others know? All is written.", "Claude", language);
            assert_eq!(question, "Do the others know?");
            assert!(all.starts_with("All is written. "), "as it is asked out loud: {all}");
            assert!(all.contains("France") && all.contains(sound) && all.contains("Claude"), "{all}");
        }
    }
}
