//! What is written, as it is read aloud in French.
//!
//! The voices were taught with words: they stumble on `15h30` or `42,50 €`,
//! which are given to them as words too. What is shown keeps its figures.

const UNITS: [&str; 17] = [
    "zéro", "un", "deux", "trois", "quatre", "cinq", "six", "sept", "huit", "neuf", "dix", "onze",
    "douze", "treize", "quatorze", "quinze", "seize",
];
const TENS: [&str; 7] = ["", "", "vingt", "trente", "quarante", "cinquante", "soixante"];
const MONTHS: [&str; 12] = [
    "janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre",
    "octobre", "novembre", "décembre",
];
/// What follows a number: as written, for one, for more, and whether it is
/// feminine.
const MEASURES: [(&str, &str, &str, bool); 24] = [
    ("km/h", "kilomètre heure", "kilomètres heure", false),
    ("°C", "degré", "degrés", false),
    ("°", "degré", "degrés", false),
    ("%", "pour cent", "pour cent", false),
    ("km", "kilomètre", "kilomètres", false),
    ("cm", "centimètre", "centimètres", false),
    ("mm", "millimètre", "millimètres", false),
    ("m²", "mètre carré", "mètres carrés", false),
    ("m", "mètre", "mètres", false),
    ("kg", "kilo", "kilos", false),
    ("g", "gramme", "grammes", false),
    ("cl", "centilitre", "centilitres", false),
    ("ml", "millilitre", "millilitres", false),
    ("l", "litre", "litres", false),
    ("L", "litre", "litres", false),
    ("To", "téraoctet", "téraoctets", false),
    ("Go", "gigaoctet", "gigaoctets", false),
    ("Mo", "mégaoctet", "mégaoctets", false),
    ("Ko", "kilooctet", "kilooctets", false),
    ("Hz", "hertz", "hertz", false),
    ("ms", "milliseconde", "millisecondes", true),
    ("s", "seconde", "secondes", true),
    ("min", "minute", "minutes", true),
    ("W", "watt", "watts", false),
];
const MONEY: [(&str, &str); 3] = [("€", "euro"), ("$", "dollar"), ("£", "livre")];

/// The spaces French writes between figures, or before a sign.
fn is_space(letter: char) -> bool {
    matches!(letter, ' ' | '\u{a0}' | '\u{202f}' | '\u{2009}')
}

/// A whole number under a thousand. `last` when nothing follows it, which
/// has some words agree.
fn small(number: u64, last: bool) -> String {
    let (hundreds, rest) = (number / 100, number % 100);
    let mut words: Vec<String> = Vec::new();
    match hundreds {
        0 => {}
        1 => words.push("cent".into()),
        many => {
            words.push(UNITS[many as usize].into());
            words.push(if rest == 0 && last { "cents" } else { "cent" }.into());
        }
    }
    let (ten, unit) = (rest / 10, rest % 10);
    match rest {
        0 => {}
        1..=16 => words.push(UNITS[rest as usize].into()),
        17..=19 => words.push(format!("dix-{}", UNITS[unit as usize])),
        20..=69 => words.push(match unit {
            0 => TENS[ten as usize].into(),
            1 => format!("{} et un", TENS[ten as usize]),
            _ => format!("{}-{}", TENS[ten as usize], UNITS[unit as usize]),
        }),
        71 => words.push("soixante et onze".into()),
        70..=79 => words.push(format!("soixante-{}", small(rest - 60, true))),
        80 => words.push(if last { "quatre-vingts" } else { "quatre-vingt" }.into()),
        _ => words.push(format!("quatre-vingt-{}", small(rest - 80, true))),
    }
    words.join(" ")
}

/// A whole number.
pub fn cardinal(number: u64) -> String {
    if number == 0 {
        return UNITS[0].into();
    }
    let mut words = Vec::new();
    for (size, one, many) in [
        (1_000_000_000, "milliard", "milliards"),
        (1_000_000, "million", "millions"),
    ] {
        match number / size % 1000 {
            0 => {}
            1 => words.push(format!("un {one}")),
            count => words.push(format!("{} {many}", small(count, true))),
        }
    }
    match number / 1000 % 1000 {
        0 => {}
        1 => words.push("mille".into()),
        count => words.push(format!("{} mille", small(count, false))),
    }
    if !number.is_multiple_of(1000) {
        words.push(small(number % 1000, true));
    }
    words.join(" ")
}

/// The same before a feminine word.
fn feminine(number: u64) -> String {
    let words = cardinal(number);
    if words == "un" || words.ends_with(" un") || words.ends_with("-un") {
        words + "e"
    } else {
        words
    }
}

fn ordinal(number: u64, feminine: bool) -> String {
    if number == 1 {
        return if feminine { "première" } else { "premier" }.into();
    }
    let words = cardinal(number);
    let stem = words
        .strip_suffix("quatre-vingts")
        .map(|start| format!("{start}quatre-vingt"))
        .unwrap_or(words);
    if let Some(start) = stem.strip_suffix("cinq") {
        return format!("{start}cinquième");
    }
    if let Some(start) = stem.strip_suffix("neuf") {
        return format!("{start}neuvième");
    }
    format!("{}ième", stem.strip_suffix('e').unwrap_or(&stem))
}

/// Figures one after the other: what begins with a zero is no quantity.
fn figures(digits: &str) -> String {
    let zeros = digits.len() - digits.trim_start_matches('0').len();
    let rest = &digits[zeros..];
    let mut words = vec![UNITS[0].to_string(); zeros];
    if rest.len() > 3 || (rest.len() > 2 && zeros > 0) {
        words.extend(rest.bytes().map(|digit| UNITS[usize::from(digit - b'0')].into()));
    } else if !rest.is_empty() {
        words.push(cardinal(rest.parse().unwrap_or_default()));
    }
    words.join(" ")
}

struct Reader<'a> {
    text: &'a [char],
    at: usize,
}

impl Reader<'_> {
    fn next(&self, ahead: usize) -> Option<char> {
        self.text.get(self.at + ahead).copied()
    }

    fn digits(&mut self) -> String {
        let start = self.at;
        while self.next(0).is_some_and(|letter| letter.is_ascii_digit()) {
            self.at += 1;
        }
        self.text[start..self.at].iter().collect()
    }

    /// Takes `sign` if it is next, after a space or not, with no letter
    /// after it that would make it the start of a word.
    fn takes(&mut self, sign: &str) -> bool {
        let space = usize::from(self.next(0).is_some_and(is_space));
        let length = sign.chars().count();
        let there = sign
            .chars()
            .enumerate()
            .all(|(at, letter)| self.next(space + at) == Some(letter));
        let whole = !sign.ends_with(char::is_alphabetic)
            || !self
                .next(space + length)
                .is_some_and(|letter| letter.is_alphanumeric());
        // A single letter after a space is as often a word: « le 3 s'il ».
        let word = space == 1
            && length == 1
            && self.next(space + length).is_some_and(|letter| matches!(letter, '\'' | '’'));
        if there && whole && !word {
            self.at += space + length;
        }
        there && whole && !word
    }

    /// Takes `count` figures after `sign`, and no more.
    fn figures_after(&mut self, sign: char, counts: std::ops::RangeInclusive<usize>) -> Option<u64> {
        if self.next(0) != Some(sign) {
            return None;
        }
        let before = self.at;
        self.at += 1;
        let digits = self.digits();
        if counts.contains(&digits.len()) {
            return digits.parse().ok();
        }
        self.at = before;
        None
    }

    /// A date whose day was read: `/3/2027`.
    fn date(&mut self, day: u64) -> Option<String> {
        let before = self.at;
        let month = self.figures_after('/', 1..=2);
        let year = month.and_then(|_| self.figures_after('/', 2..=4));
        match month {
            Some(month @ 1..=12) if (1..=31).contains(&day) && year.is_some() => {
                Some(on(day, month, year.unwrap_or_default()))
            }
            _ => {
                self.at = before;
                None
            }
        }
    }

    /// What is read of the number that starts here.
    fn number(&mut self) -> String {
        let first = self.digits();
        let number: u64 = match first.parse() {
            Ok(number) if first.len() <= 12 && (first.len() == 1 || !first.starts_with('0')) => number,
            // `03/03/2027`, `08h30`, `06 12 34 56 78`.
            _ => {
                let number: u64 = first.parse().unwrap_or_default();
                if first.len() == 2 {
                    if let Some(date) = self.date(number) {
                        return date;
                    }
                    if let Some(time) = self.time(number) {
                        return time;
                    }
                }
                return figures(&first);
            }
        };
        if first.len() <= 2 {
            if let Some(date) = self.date(number) {
                return date;
            }
            if let Some(time) = self.time(number) {
                return time;
            }
        }
        if first.len() == 4 && self.next(0) == Some('-') {
            let before = self.at;
            let month = self.figures_after('-', 2..=2);
            let day = month.and_then(|_| self.figures_after('-', 2..=2));
            if let (Some(month @ 1..=12), Some(day @ 1..=31)) = (month, day) {
                return on(day, month, number);
            }
            self.at = before;
        }
        // `1 234 567`.
        let mut number = number;
        if first.len() <= 3 && number > 0 {
            while number < 1_000_000_000
                && self.next(0).is_some_and(is_space)
                && (1..=3).all(|ahead| self.next(ahead).is_some_and(|c| c.is_ascii_digit()))
                && !self.next(4).is_some_and(|c| c.is_ascii_digit())
            {
                self.at += 1;
                number = number * 1000 + self.digits().parse::<u64>().unwrap_or_default();
            }
        }
        for (written, feminine) in [
            ("ère", true),
            ("er", false),
            ("re", true),
            ("ème", false),
            ("è", false),
            ("e", false),
        ] {
            // Against the number: « 2 et » isn't « 2e ».
            if !self.next(0).is_some_and(is_space) && self.takes(written) {
                return ordinal(number, feminine);
            }
        }
        // `3,5`, and `3.5` or `3.5.2`, which is a version.
        let mut parts = Vec::new();
        while let Some(sign @ (',' | '.')) = self.next(0) {
            if !self.next(1).is_some_and(|c| c.is_ascii_digit()) || (sign == ',' && !parts.is_empty()) {
                break;
            }
            self.at += 1;
            parts.push((sign, self.digits()));
        }
        for (sign, name) in MONEY {
            if self.takes(sign) {
                let plural = if number >= 2 { "s" } else { "" };
                let count = if name == "livre" { feminine(number) } else { cardinal(number) };
                let link = match (number >= 1_000_000 && number.is_multiple_of(1_000_000), name) {
                    (false, _) => " ",
                    (true, "euro") => " d'",
                    (true, _) => " de ",
                };
                let cents = match parts.first().map(|(_, digits)| digits.as_str()) {
                    Some(digits) if digits.len() <= 2 => {
                        let cents: u64 = format!("{digits:0<2}").parse().unwrap_or_default();
                        if cents > 0 {
                            format!(" {}", cardinal(cents))
                        } else {
                            String::new()
                        }
                    }
                    _ => String::new(),
                };
                return format!("{count}{link}{name}{plural}{cents}");
            }
        }
        let version = parts.len() > 1;
        let mut words = String::new();
        for (_, digits) in &parts {
            words.push_str(if version { " point " } else { " virgule " });
            words.push_str(&figures(digits));
        }
        for (written, one, many, is_feminine) in MEASURES {
            if self.takes(written) {
                let count = if is_feminine && parts.is_empty() { feminine(number) } else { cardinal(number) };
                return format!("{count}{words} {}", if number < 2 { one } else { many });
            }
        }
        // `10-12`.
        if self.next(0).is_some_and(|c| matches!(c, '-' | '–'))
            && self.next(1).is_some_and(|c| c.is_ascii_digit())
        {
            self.at += 1;
            return format!("{}{words} à {}", cardinal(number), self.number());
        }
        cardinal(number) + &words
    }

    /// A time whose hour was read: `h30`, ` h `, `:30`.
    fn time(&mut self, hour: u64) -> Option<String> {
        if hour > 24 {
            return None;
        }
        let before = self.at;
        let minutes = if let Some(minutes) = self.figures_after(':', 2..=2) {
            Some(minutes)
        } else {
            if self.next(0).is_some_and(is_space) {
                self.at += 1;
            }
            if self.next(0) != Some('h') {
                self.at = before;
                return None;
            }
            self.at += 1;
            let space = usize::from(self.next(0).is_some_and(is_space));
            let minutes: String = self.text[self.at + space..]
                .iter()
                .take_while(|letter| letter.is_ascii_digit())
                .collect();
            if minutes.len() == 2 {
                self.at += space + 2;
                minutes.parse().ok()
            } else if self.next(0).is_some_and(char::is_alphanumeric) {
                self.at = before;
                return None;
            } else {
                None
            }
        };
        if minutes.is_some_and(|minutes| minutes > 59) {
            self.at = before;
            return None;
        }
        let mut words = format!("{} heure{}", feminine(hour), if hour < 2 { "" } else { "s" });
        if let Some(minutes) = minutes.filter(|minutes| *minutes > 0) {
            words.push(' ');
            words.push_str(&feminine(minutes));
        }
        Some(words)
    }
}

fn on(day: u64, month: u64, year: u64) -> String {
    let day = if day == 1 { "premier".into() } else { cardinal(day) };
    let year = if year < 100 { figures(&format!("{year:02}")) } else { cardinal(year) };
    format!("{day} {} {year}", MONTHS[(month - 1) as usize])
}

/// `text` with its figures and signs in words.
pub fn in_french(text: &str) -> String {
    let letters: Vec<char> = text.chars().collect();
    let mut reader = Reader {
        text: &letters,
        at: 0,
    };
    let mut read = String::with_capacity(text.len() * 2);
    // Words apart from what is written against them.
    let apart = |read: &mut String| {
        if read.ends_with(char::is_alphanumeric) {
            read.push(' ');
        }
    };
    while let Some(letter) = reader.next(0) {
        let next = reader.next(1);
        let digit = |letter: Option<char>| letter.is_some_and(|c| c.is_ascii_digit());
        let after_a_space = reader.at == 0 || letters[reader.at - 1].is_whitespace();
        match letter {
            '0'..='9' => {
                apart(&mut read);
                read.push_str(&reader.number());
                if reader.next(0).is_some_and(char::is_alphanumeric) {
                    read.push(' ');
                }
                continue;
            }
            '-' | '−' if after_a_space && digit(next) => read.push_str("moins "),
            // `$20`, as in English.
            '$' | '£' | '€' if digit(next) => {
                reader.at += 1;
                let before = reader.at;
                let digits = reader.digits();
                let name = MONEY.iter().find(|(sign, _)| sign.starts_with(letter));
                let many = digits.parse::<u64>().is_ok_and(|number| number >= 2);
                reader.at = before;
                apart(&mut read);
                read.push_str(&reader.number());
                if let Some((_, name)) = name {
                    read.push_str(&format!(" {name}{}", if many { "s" } else { "" }));
                }
                continue;
            }
            'n' | 'N' if after_a_space && next == Some('°') => {
                read.push_str("numéro ");
                reader.at += 2;
                continue;
            }
            '&' => read.push_str("et"),
            '+' => {
                apart(&mut read);
                read.push_str("plus");
                if next.is_some_and(char::is_alphanumeric) {
                    read.push(' ');
                }
            }
            '=' => read.push_str("égale"),
            '@' => {
                apart(&mut read);
                read.push_str("arobase ");
            }
            '%' => read.push_str("pour cent"),
            '€' => read.push_str("euros"),
            _ => read.push(letter),
        }
        reader.at += 1;
    }
    read
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_said_as_in_france() {
        for (number, said) in [
            (0, "zéro"),
            (17, "dix-sept"),
            (21, "vingt et un"),
            (71, "soixante et onze"),
            (77, "soixante-dix-sept"),
            (80, "quatre-vingts"),
            (81, "quatre-vingt-un"),
            (91, "quatre-vingt-onze"),
            (99, "quatre-vingt-dix-neuf"),
            (100, "cent"),
            (200, "deux cents"),
            (201, "deux cent un"),
            (1000, "mille"),
            (1987, "mille neuf cent quatre-vingt-sept"),
            (2027, "deux mille vingt-sept"),
            (80_000, "quatre-vingt mille"),
            (200_000, "deux cent mille"),
            (3_000_000, "trois millions"),
            (1_200_350, "un million deux cent mille trois cent cinquante"),
        ] {
            assert_eq!(cardinal(number), said);
        }
    }

    #[test]
    fn what_is_written_in_figures_is_read_in_words() {
        for (written, read) in [
            (
                "La réunion est à 15h30, le 3 mars 2027, et le billet coûte 42,50 €.",
                "La réunion est à quinze heures trente, le trois mars deux mille vingt-sept, et le billet coûte quarante-deux euros cinquante.",
            ),
            (
                "Il fait 12 °C à Lyon, avec 80 % de chances de pluie.",
                "Il fait douze degrés à Lyon, avec quatre-vingts pour cent de chances de pluie.",
            ),
            ("À 21 h, ou 8 h 05 ?", "À vingt et une heures, ou huit heures cinq ?"),
            ("à 1h et à 14:20", "à une heure et à quatorze heures vingt"),
            ("Le 01/03/2027 ou le 2027-12-25.", "Le premier mars deux mille vingt-sept ou le vingt-cinq décembre deux mille vingt-sept."),
            ("le 1er juin, la 1re page, le 5e, le 9ème", "le premier juin, la première page, le cinquième, le neuvième"),
            ("Le 21e et le 80e", "Le vingt et unième et le quatre-vingtième"),
            ("1 234 567 lignes", "un million deux cent trente-quatre mille cinq cent soixante-sept lignes"),
            ("2 000 000 €", "deux millions d'euros"),
            ("1 € et $20", "un euro et vingt dollars"),
            ("3,14 ou 2,05", "trois virgule quatorze ou deux virgule zéro cinq"),
            ("La version 1.4.2 pèse 45 Mo", "La version un point quatre point deux pèse quarante-cinq mégaoctets"),
            ("de 10-12 km", "de dix à douze kilomètres"),
            ("Il fait -5°", "Il fait moins cinq degrés"),
            ("06 12 34 56 78", "zéro six douze trente-quatre cinquante-six soixante-dix-huit"),
            ("n°3, un mp3 & 2 PDF", "numéro trois, un mp trois et deux PDF"),
            ("3 s'il vous plaît, 1 s", "trois s'il vous plaît, une seconde"),
            ("2 et 3.", "deux et trois."),
            ("Rien à changer.", "Rien à changer."),
        ] {
            assert_eq!(in_french(written).replace("  ", " "), read, "{written}");
        }
    }

    #[test]
    fn anything_written_is_read() {
        let mut seed = 7_u32;
        let signs: Vec<char> = "0123456789  ,.:/-hers€$%°Cn+@éx'".chars().collect();
        for _ in 0..20_000 {
            let text: String = (0..12)
                .map(|_| {
                    seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    signs[(seed >> 16) as usize % signs.len()]
                })
                .collect();
            let read = in_french(&text);
            assert!(!read.contains(|c: char| c.is_ascii_digit()), "{text}: {read}");
        }
    }
}
