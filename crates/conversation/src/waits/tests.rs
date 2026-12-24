use super::*;
use jiff::{civil::date, tz::TimeZone};

/// A Wednesday, at ten in the morning.
fn now() -> Zoned {
    date(2026, 12, 23).at(10, 0, 0, 0).to_zoned(TimeZone::UTC).expect("a time")
}

fn at(said: &str) -> Option<String> {
    let at = jiff::Timestamp::try_from(time(said, &now())?).expect("a time");
    Some(at.to_zoned(TimeZone::UTC).strftime("%m-%d %H:%M:%S").to_string())
}

#[test]
fn a_time_is_the_next_that_is_so() {
    let is = |said: &str, wanted: &str| assert_eq!(at(said).as_deref(), Some(wanted), "{said}");
    is("15:00", "12-23 15:00:00");
    is("15h30", "12-23 15:30:00");
    is("3pm", "12-23 15:00:00");
    is("9:00", "12-24 09:00:00");
    is("20m", "12-23 10:20:00");
    is("1h30m", "12-23 11:30:00");
    is("2 h", "12-23 12:00:00");
    is("45s", "12-23 10:00:45");
    is("tomorrow 9:00", "12-24 09:00:00");
    is("friday 9:00", "12-25 09:00:00");
    is("wednesday 11:00", "12-30 11:00:00");
    is("2027-01-12 8:15", "01-12 08:15:00");
    // The clock, or how long? Whoever wrote it is told how to.
    for said in ["", "soon", "today 9:00", "2020-01-01 9:00", "25:00", "0m", "20", "1h30", "-5m", "99999999h"] {
        assert_eq!(at(said), None, "{said}");
    }
}

#[test]
fn it_is_called_after_what_is_waited_for() {
    let window = |say: &str| Kept { say: say.into(), what: Waited::Closes { window: "Export".into() }, goes_on: false };
    assert_eq!(name(&window("The export is over."), Language::English), "When the export is over");
    assert_eq!(name(&window("Lina has answered"), Language::English), "When Lina has answered");
    assert_eq!(name(&window("L'export est fini"), Language::French), "Quand l'export est fini");
    let clock = Kept { say: "Call Lina.".into(), what: Waited::Clock(SystemTime::UNIX_EPOCH), goes_on: false };
    assert_eq!(name(&clock, Language::English), "Call Lina");
    // What the agent does then is what is under way.
    assert_eq!(name(&Kept { goes_on: true, ..window("écrire à Léa.") }, Language::French), "Écrire à Léa");
}

#[test]
fn they_are_kept_until_there_is_none() {
    let folder = tempfile::tempdir().expect("a folder");
    let file = file(&folder.path().join("agents"));
    let kept = [
        Kept { say: "Call Lina".into(), what: Waited::Clock(SystemTime::UNIX_EPOCH), goes_on: false },
        Kept { say: "It is over".into(), what: Waited::Has { window: "Export".into(), text: "100 %".into() }, goes_on: true },
    ];
    write(&file, &kept).expect("written");
    assert_eq!(read(&file), kept);
    write(&file, &[]).expect("written");
    assert!(!file.exists() && read(&file).is_empty());
    write(&file, &[]).expect("nothing to take away");
}

#[test]
fn a_file_has_come_once_nothing_more_is_written_in_it() {
    let folder = tempfile::tempdir().expect("a folder");
    let file = folder.path().join("film.mp4");
    let mut looks = Looks::new(Waited::File(file.clone()), None, &|_| None).expect("it can be waited for");
    let looked = |looks: &mut Looks, times: usize| (0..times).map(|_| looks.look()).collect::<Vec<_>>();
    assert_eq!(looked(&mut looks, 8), vec![Found::Nothing; 8]);
    std::fs::write(&file, "a").expect("written");
    assert_eq!(looked(&mut looks, SAME), vec![Found::Nothing; SAME]);
    std::fs::write(&file, "ab").expect("written");
    assert_eq!(looked(&mut looks, SAME), vec![Found::Nothing; SAME]);
    assert_eq!(looks.look(), Found::Come);
}

/// Windows lets a program keep the others from writing in a file.
#[test]
#[cfg(windows)]
fn a_file_that_a_program_holds_is_still_written() {
    use std::os::windows::fs::OpenOptionsExt as _;
    let folder = tempfile::tempdir().expect("a folder");
    let file = folder.path().join("film.mp4");
    std::fs::write(&file, "a").expect("written");
    // Others may only read it.
    let held = OpenOptions::new().append(true).share_mode(1).open(&file).expect("held");
    let mut looks = Looks::new(Waited::File(file), None, &|_| None).expect("it can be waited for");
    for _ in 0..2 * SAME {
        assert_eq!(looks.look(), Found::Nothing);
    }
    drop(held);
    assert!((0..=SAME).any(|_| looks.look() == Found::Come));
}

#[test]
fn what_an_agent_says_of_it_is_told_unless_it_hasn_t_come() {
    for said in ["no", "No.", " no\n", "Non.", "No, it is at 40 %.", "", "…"] {
        assert_eq!(answered(said), None, "{said}");
    }
    assert_eq!(answered("The export is over.\n").as_deref(), Some("The export is over."));
    assert_eq!(answered("Nothing is left to export.").as_deref(), Some("Nothing is left to export."));
}

#[test]
fn what_has_come_is_said_when_the_agent_wrote_nothing() {
    let window = || "The lake - Album".to_string();
    let said = |what: Waited| {
        let said = [Language::English, Language::French].map(|language| says(&what, language));
        let called = name(&Kept { say: said[0].clone(), what, goes_on: false }, Language::English);
        (said[0].clone(), said[1].clone(), called)
    };
    let (english, french, called) = said(Waited::Closes { window: window() });
    assert_eq!((english.as_str(), french.as_str()), ("“The lake - Album” is closed.", "« The lake - Album » est fermé."));
    assert_eq!(called, "When “The lake - Album” is closed");
    let (english, french, _) = said(Waited::Has { window: window(), text: "100 %".into() });
    assert_eq!((english.as_str(), french.as_str()), ("“100 %” is in “The lake - Album”.", "« 100 % » est dans « The lake - Album »."));
    let (english, french, _) = said(Waited::Program("ffmpeg".into()));
    assert_eq!((english.as_str(), french.as_str()), ("ffmpeg is over.", "ffmpeg a fini."));
}
