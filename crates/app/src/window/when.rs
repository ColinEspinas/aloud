//! The words of a day and an hour, as short as they can be.

use jiff::{Zoned, civil::Date};
use speech::Language;
use std::time::SystemTime;

const DAYS: [[&str; 7]; 2] = [
    [
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
        "Sunday",
    ],
    [
        "Lundi", "Mardi", "Mercredi", "Jeudi", "Vendredi", "Samedi", "Dimanche",
    ],
];
const MONTHS: [[&str; 12]; 2] = [
    [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ],
    [
        "janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.",
        "déc.",
    ],
];

/// At what hour `at` is, on this computer.
pub fn hour(at: SystemTime) -> String {
    Zoned::try_from(at)
        .map(|at| format!("{:02}:{:02}", at.hour(), at.minute()))
        .unwrap_or_default()
}

/// The day of `at`, as one says it `now`.
pub fn day(at: SystemTime, now: &Zoned, l: Language) -> String {
    Zoned::try_from(at)
        .map(|at| named(at.date(), now.date(), l))
        .unwrap_or_default()
}

fn named(day: Date, today: Date, l: Language) -> String {
    let french = usize::from(l == Language::French);
    let ago = day.until(today).map_or(i32::MAX, |ago| ago.get_days());
    match ago {
        0 => l.pick("Today", "Aujourd'hui").into(),
        1 => l.pick("Yesterday", "Hier").into(),
        2..=6 => DAYS[french][day.weekday().to_monday_zero_offset() as usize].into(),
        _ => {
            let month = MONTHS[french][day.month() as usize - 1];
            // The first of the month has a number of its own in French.
            let number = match day.day() {
                1 if french == 1 => "1er".into(),
                number => number.to_string(),
            };
            if day.year() == today.year() {
                format!("{number} {month}")
            } else {
                format!("{number} {month} {}", day.year())
            }
        }
    }
}

/// From when to when something lasted: "Today, 11:46 to 12:20".
pub fn lasted(began: SystemTime, last: SystemTime, now: &Zoned, l: Language) -> String {
    let (day_of, from, to) = (day(began, now, l), hour(began), hour(last));
    let ended = day(last, now, l);
    if ended != day_of {
        // Taken up again since.
        let ended = lowered(&ended, l);
        return l.pick(
            format!("{day_of}, {from}, then {ended}"),
            format!("{day_of}, {from}, puis {ended}"),
        );
    }
    if from == to {
        return format!("{day_of}, {from}");
    }
    l.pick(
        format!("{day_of}, {from} to {to}"),
        format!("{day_of}, de {from} à {to}"),
    )
}

/// The same with the whole date, for a text that is kept: "23 Dec 2026, 11:46
/// to 12:20".
pub fn dated(began: SystemTime, last: SystemTime, l: Language) -> String {
    let never = Zoned::try_from(SystemTime::UNIX_EPOCH).unwrap_or_else(|_| Zoned::now());
    lasted(began, last, &never, l)
}

/// A day in the middle of a sentence: those of the week keep their capital in
/// English only.
fn lowered(day: &str, l: Language) -> String {
    let relative = matches!(day, "Today" | "Yesterday");
    if l == Language::French || relative {
        day.to_lowercase()
    } else {
        day.into()
    }
}

/// How long since `since`, as a watch counts it: "12:41", "1:02:07".
pub fn counted(since: SystemTime, now: SystemTime) -> String {
    let all = now.duration_since(since).unwrap_or_default().as_secs();
    let (hours, minutes, seconds) = (all / 3600, all / 60 % 60, all % 60);
    match hours {
        0 => format!("{minutes}:{seconds:02}"),
        _ => format!("{hours}:{minutes:02}:{seconds:02}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;
    use std::time::Duration;

    #[test]
    fn a_day_is_named_as_one_says_it() {
        // A Wednesday.
        let today = date(2026, 12, 23);
        for (day, english, french) in [
            (date(2026, 12, 23), "Today", "Aujourd'hui"),
            (date(2026, 12, 22), "Yesterday", "Hier"),
            (date(2026, 12, 21), "Monday", "Lundi"),
            (date(2026, 12, 17), "Thursday", "Jeudi"),
            // The same day of the week as today is another week's.
            (date(2026, 12, 16), "16 Dec", "16 déc."),
            (date(2026, 8, 1), "1 Aug", "1er août"),
            (date(2025, 12, 31), "31 Dec 2025", "31 déc. 2025"),
            // A clock that was put back.
            (date(2026, 12, 25), "25 Dec", "25 déc."),
        ] {
            assert_eq!(named(day, today, Language::English), english);
            assert_eq!(named(day, today, Language::French), french);
        }
    }

    #[test]
    fn how_long_something_lasted_is_said_once() {
        let at = |text: &str| -> SystemTime {
            text.parse::<jiff::civil::DateTime>()
                .expect("it is there")
                .to_zoned(jiff::tz::TimeZone::system())
                .expect("it is there")
                .into()
        };
        let now = Zoned::try_from(at("2026-12-23T18:00:00")).expect("it is there");
        let (began, last) = (at("2026-12-23T11:46:00"), at("2026-12-23T12:20:00"));
        assert_eq!(
            lasted(began, last, &now, Language::English),
            "Today, 11:46 to 12:20"
        );
        assert_eq!(
            lasted(began, last, &now, Language::French),
            "Aujourd'hui, de 11:46 à 12:20"
        );
        assert_eq!(
            lasted(began, began, &now, Language::English),
            "Today, 11:46"
        );
        let before = at("2026-12-21T09:05:00");
        assert_eq!(
            lasted(before, last, &now, Language::English),
            "Monday, 09:05, then today"
        );
        assert_eq!(
            lasted(before, last, &now, Language::French),
            "Lundi, 09:05, puis aujourd'hui"
        );
        assert_eq!(
            dated(began, last, Language::English),
            "23 Dec 2026, 11:46 to 12:20"
        );
        assert_eq!(counted(began, began + Duration::from_secs(761)), "12:41");
        assert_eq!(counted(began, began + Duration::from_secs(3727)), "1:02:07");
    }
}
