use super::*;
use jiff::{Zoned, civil::date, tz::TimeZone};
use std::time::Duration;

fn at(day: i8, hour: i8, minute: i8) -> SystemTime {
    date(2026, 12, day).at(hour, minute, 0, 0).to_zoned(TimeZone::system()).expect("a time").into()
}

fn said(who: Who, at: SystemTime, text: &str) -> Said {
    Said { at, who, text: text.into() }
}

/// A library with some conversations in it, each with the day of December it
/// was on, what was asked and what was answered.
fn with(all: &[(i8, &str, &str)]) -> (tempfile::TempDir, Library, Vec<String>) {
    let home = tempfile::tempdir().expect("a folder");
    let library = Library::of(home.path());
    let mut ids = Vec::new();
    for (day, asked, answered) in all {
        let mut record = library.begin(Of::Conversation);
        record.about.entry.began = at(*day, 9, 0);
        let said = vec![said(Who::User, at(*day, 9, 0), asked), said(Who::Aloud, at(*day, 9, 1), answered)];
        record.says(said, &[]).expect("written");
        ids.push(record.ends().expect("kept").id);
    }
    (home, library, ids)
}

#[test]
fn a_conversation_is_kept_as_it_goes() {
    let home = tempfile::tempdir().expect("a folder");
    let library = Library::of(home.path());
    let mut record = library.begin(Of::Conversation);
    assert!(record.is_empty() && library.list().is_empty());
    // Nothing is on the disk before something is said.
    assert!(!home.path().join("before").exists());
    record.says(vec![said(Who::User, at(23, 11, 46), "Go through the invoices of May.")], &[]).expect("written");
    // It is written while it is still being answered.
    let mut answer = said(Who::Aloud, at(23, 11, 47), "There are");
    record.says(Vec::new(), std::slice::from_ref(&answer)).expect("written");
    let text = || std::fs::read_to_string(record_file(&library)).expect("kept");
    assert_eq!(text(), "2026-12-23 11:46:00  You: Go through the invoices of May.\n2026-12-23 11:47:00  Aloud: There are\n");
    answer.text = "There are twelve.\nThe last one is late: 40 €.".into();
    // What is no longer given, as it was for someone else, is no longer there.
    let to_them = said(Who::User, at(23, 11, 46), "Lina, are you coming?");
    record.says(Vec::new(), &[to_them, answer.clone()]).expect("written");
    record.says(Vec::new(), &[]).expect("written");
    assert_eq!(text(), "2026-12-23 11:46:00  You: Go through the invoices of May.\n");
    record.says(vec![answer.clone()], &[]).expect("written");
    assert_eq!(
        text(),
        "2026-12-23 11:46:00  You: Go through the invoices of May.\n2026-12-23 11:47:00  Aloud: There are twelve.\n    The last one is late: 40 €.\n"
    );
    let entry = record.entry().clone();
    assert_eq!((entry.title.as_str(), entry.last), ("Go through the invoices of May", at(23, 11, 47)));
    // The application may stop here: it is all there.
    drop(record);
    assert_eq!(library.list(), std::slice::from_ref(&entry));
    let whole = library.read(&entry.id).expect("read");
    assert_eq!(whole.said, [said(Who::User, at(23, 11, 46), "Go through the invoices of May."), answer]);
}

fn record_file(library: &Library) -> std::path::PathBuf {
    library.place(&library.ids()[0]).join(SAID)
}

#[test]
fn one_nobody_answered_leaves_nothing() {
    let home = tempfile::tempdir().expect("a folder");
    let library = Library::of(home.path());
    assert_eq!(library.begin(Of::Conversation).ends(), None);
    let mut record = library.begin(Of::Conversation);
    record.says(vec![said(Who::User, at(23, 9, 0), "Hello.")], &[]).expect("written");
    assert_eq!(library.list().len(), 1);
    assert_eq!(record.ends(), None);
    assert!(library.list().is_empty() && library.ids().is_empty());
}

#[test]
fn a_better_title_takes_the_place_of_another_and_the_user_s_stays() {
    let home = tempfile::tempdir().expect("a folder");
    let library = Library::of(home.path());
    let mut record = library.begin(Of::Conversation);
    let title = |record: &Record| record.entry().title.clone();
    let says = |record: &mut Record, text: &str| {
        record.says(vec![said(Who::User, at(23, 9, 0), text)], &[]).expect("written");
    };
    says(&mut record, "Bonjour.");
    assert_eq!(title(&record), "");
    says(&mut record, "Tu peux me trouver une maison pour le mois d'août ?");
    assert_eq!(title(&record), "Me trouver une maison pour le mois d'août ?");
    says(&mut record, "Et une voiture aussi.");
    assert_eq!(title(&record), "Me trouver une maison pour le mois d'août ?");
    assert!(record.is_titled("Une maison pour août", Titled::Agent));
    assert!(!record.is_titled("Location de vacances", Titled::Agent));
    assert!(record.is_titled("  L'été  ", Titled::User));
    assert!(!record.is_titled("Encore un autre", Titled::Agent));
    assert!(!record.is_titled("", Titled::User));
    let id = record.entry().id.clone();
    assert_eq!(library.entry(&id).expect("kept").title, "L'été");
    library.rename(&id, "La mer").expect("renamed");
    assert_eq!(library.entry(&id).expect("kept").title, "La mer");
}

#[test]
fn what_isn_t_of_the_application_or_was_cut_is_let_be() {
    let (home, library, ids) = with(&[(20, "Read my mail.", "Three are new."), (21, "Open Slack.", "It is open.")]);
    let folder = home.path().join("before");
    std::fs::create_dir(folder.join("holidays")).expect("a folder");
    std::fs::create_dir(folder.join("2026-12-01-000000")).expect("a folder of nothing");
    std::fs::write(folder.join("2026-12-02-000000"), "a file").expect("written");
    // `about.json` was cut: it is known by what was said.
    let about = folder.join(&ids[0]).join(ABOUT);
    std::fs::write(&about, &std::fs::read(&about).expect("read")[..40]).expect("written");
    // And what was said, in the middle of a letter.
    let file = folder.join(&ids[1]).join(SAID);
    let mut text = std::fs::read(&file).expect("read");
    text.extend("2026-12-21 09:02:00  You: Et l'é".as_bytes());
    text.pop();
    std::fs::write(&file, text).expect("written");
    let list = library.list();
    assert_eq!(list.iter().map(|entry| entry.title.as_str()).collect::<Vec<_>>(), ["Open Slack", "Read my mail"]);
    assert_eq!((list[1].began, list[1].last), (at(20, 9, 0), at(20, 9, 1)));
    // One goes on after what was cut.
    let mut record = library.take_up(&ids[1]).expect("taken up");
    record.says(vec![said(Who::User, at(23, 9, 0), "And the second one?")], &[]).expect("written");
    let said = library.read(&ids[1]).expect("read").said;
    assert_eq!(said.len(), 4);
    assert!(said[2].text.starts_with("Et l'"));
    assert_eq!(said[3].text, "And the second one?");
    // Nothing else is ever deleted, nor read.
    for id in ["holidays", "..", "", "2026-12-01-000000", "2026-12-02-000000", "../before/holidays", "."] {
        assert!(library.delete(id).is_err() && library.read(id).is_none() && library.take_up(id).is_none(), "{id}");
    }
    assert!(folder.join("holidays").is_dir() && folder.join("2026-12-01-000000").is_dir());
    library.delete(&ids[1]).expect("deleted");
    assert_eq!(library.list().len(), 1);
    assert!(!folder.join(&ids[1]).exists() && !folder.join(format!("{GONE}{}", ids[1])).exists());
    // What a deletion that was cut short left goes, and only that.
    std::fs::create_dir(folder.join("gone-2026-12-01-000000")).expect("a folder");
    std::fs::create_dir(folder.join("gone-fishing")).expect("a folder");
    library.sweep();
    assert!(!folder.join("gone-2026-12-01-000000").exists() && folder.join("gone-fishing").exists());
}

#[test]
fn what_the_disk_refuses_is_written_later() {
    let home = tempfile::tempdir().expect("a folder");
    let library = Library::of(home.path());
    // Nothing can be made there.
    std::fs::write(home.path().join("before"), "").expect("a file");
    let mut record = library.begin(Of::Conversation);
    assert!(record.says(vec![said(Who::User, at(23, 9, 0), "Read my mail.")], &[]).is_err());
    assert!(!record.is_empty());
    assert_eq!(record.said().len(), 1);
    std::fs::remove_file(home.path().join("before")).expect("removed");
    record.says(vec![said(Who::Aloud, at(23, 9, 1), "Three are new.")], &[]).expect("written");
    assert_eq!(record.said().len(), 2);
    let entry = record.ends().expect("kept");
    assert_eq!(library.read(&entry.id).expect("read").said.len(), 2);
}

#[test]
fn a_meeting_is_in_the_same_list() {
    let (_home, library, _) = with(&[(20, "Read my mail.", "Three are new.")]);
    let mut record = library.begin(Of::Meeting);
    let lina = Who::Other("Lina".into());
    record.says(vec![said(lina.clone(), at(23, 11, 46), "The opening stays on the 14th.")], &[]).expect("written");
    record.jots("chairs: rent!").expect("written");
    record.jots("ask Tom about the lights").expect("written");
    record.notes("## Decided\n- The chairs are rented, not bought.\n").expect("written");
    assert!(record.is_titled("The opening", Titled::Agent));
    let entry = record.ends().expect("kept");
    assert_eq!(library.list()[0], entry);
    let whole = library.read(&entry.id).expect("read");
    assert_eq!((whole.entry.of, whole.said[0].who.clone()), (Of::Meeting, lina));
    assert_eq!(whole.jotted, "chairs: rent!\nask Tom about the lights\n");
    assert!(whole.notes.contains("rented"));
    // It is found by its notes too.
    let found = Finder::new(library.clone()).find("rented");
    assert_eq!(found[0].line.as_deref(), Some("- The chairs are rented, not bought."));
    let told = retold(&whole, &library.place(&entry.id));
    assert!(told.contains("Lina: The opening stays") && told.contains("rented") && told.contains("ask Tom"), "{told}");
}

#[test]
fn one_is_found_by_what_was_said() {
    let (_home, library, ids) = with(&[
        (18, "Trouve-moi une maison pour l'été.", "J'en ai trois, près de Nîmes."),
        (20, "Go through the invoices of May.", "There are twelve, and the last one is late."),
        (22, "Write to Lina.", "It is written, about the invoice of the boiler."),
    ]);
    let mut finder = Finder::new(library.clone());
    let mut found = |words: &str| finder.find(words).into_iter().map(|found| (found.entry.id, found.line)).collect::<Vec<_>>();
    // All of them, the newest first.
    assert_eq!(found("").iter().map(|(id, _)| id).collect::<Vec<_>>(), [&ids[2], &ids[1], &ids[0]]);
    assert_eq!(found("nimes ETE"), [(ids[0].clone(), Some("Trouve-moi une maison pour l'été.".into()))]);
    assert_eq!(found("nimes trois")[0].1.as_deref(), Some("J'en ai trois, près de Nîmes."));
    // By its title before what was said.
    let invoices = found("invoi");
    assert_eq!(invoices[0], (ids[1].clone(), None));
    assert_eq!(invoices[1], (ids[2].clone(), Some("It is written, about the invoice of the boiler.".into())));
    assert_eq!(found("invoice nimes"), []);
    // The middle of a word is no word.
    assert_eq!(found("voice"), []);
    library.delete(&ids[1]).expect("deleted");
    finder.looked = None;
    assert_eq!(finder.find("invoices").len(), 0);
}

#[test]
fn the_one_the_user_means_is_found() {
    let (_home, library, ids) = with(&[
        (14, "Find a train to Lyon.", "There is one at nine."),
        (20, "Go through the invoices of May.", "There are twelve, and the last one is late."),
        (22, "Find me a house for August.", "The second one has a garden. Its invoice is fair."),
        (23, "Write to Lina.", "It is written."),
    ]);
    let now: Zoned = date(2026, 12, 23).at(15, 0, 0, 0).to_zoned(TimeZone::system()).expect("a time");
    let mut finder = Finder::new(library);
    let mut meant = |said: &str, but: Option<&str>| match finder.meant(said, &now, but) {
        Meant::One(entry) => ids.iter().position(|id| *id == entry.id),
        Meant::None(last) => {
            assert_eq!(last.len(), ids.len() - usize::from(but.is_some()));
            None
        }
    };
    for (said, one) in [
        ("go on with yesterday's", 2),
        ("the one about the invoices", 1),
        ("yesterday's, about the house", 2),
        ("celle d'hier", 2),
        ("Reprends celle de lundi dernier, le train", 0),
        ("the last one", 3),
        ("last time", 3),
        ("what we were just saying", 3),
        ("ce qu'on disait la dernière fois", 3),
        ("de quoi on parlait tout à l'heure", 3),
        ("ce dont on parlait la dernière fois", 3),
        ("", 3),
        // They are wrong about the day.
        ("the invoices, yesterday", 2),
        ("Lyon, yesterday", 0),
    ] {
        assert_eq!(meant(said, None), Some(one), "{said}");
    }
    assert_eq!(meant("the last one", Some(&ids[3])), Some(2));
    assert_eq!(meant("the wedding", None), None);
    assert_eq!(meant("the wedding", Some(&ids[3])), None);
    assert_eq!(meant("last month's", None), None);
}

#[test]
fn one_is_told_again_shortened_to_who_wasn_t_there() {
    let long = "word ".repeat(1_000);
    let mut all = vec![said(Who::User, at(20, 9, 0), "Go through the invoices of May.")];
    for number in 0..60 {
        all.push(said(Who::Aloud, at(20, 9, 1), &format!("Answer {number}. {long}")));
        all.push(said(Who::User, at(20, 9, 1), &format!("Question {number}")));
    }
    let entry = Entry { id: "2026-12-20-090000".into(), of: Of::Conversation, title: String::new(), began: at(20, 9, 0), last: at(20, 9, 1) };
    let whole = Whole { entry, said: all, notes: String::new(), jotted: String::new() };
    let told = retold(&whole, Path::new("there"));
    assert!(told.len() < 18_000, "{}", told.len());
    // How it began, and how it ended.
    assert!(told.contains("User: Go through the invoices of May.\n[…]\n"));
    assert!(told.contains("Question 58") && told.contains("Answer 59."));
    // What nobody answered is asked again.
    assert!(!told.contains("Question 59"));
    assert!(told.contains("said.txt"));
    let empty = Whole { said: vec![said(Who::User, at(20, 9, 0), "Hello.")], ..whole };
    assert_eq!(retold(&empty, Path::new("there")), "");
}

/// How long it takes with a thousand of them: `--ignored --nocapture`.
#[test]
#[ignore = "a measure"]
fn a_thousand_are_quick_to_search() {
    let home = tempfile::tempdir().expect("a folder");
    let library = Library::of(home.path());
    let words = ["invoice", "maison", "budget", "Lina", "train", "écran", "the", "of", "pour", "après", "window", "mail"];
    for number in 0..1_000_u64 {
        let mut record = library.begin(Of::Conversation);
        record.about.entry.began = at(1, 0, 0) + Duration::from_secs(number * 60);
        let text = |seed: u64| (0..60).map(|at| words[((seed * 7 + at * at + number) % 12) as usize]).collect::<Vec<_>>().join(" ");
        let all = (0..40).map(|turn| said(if turn % 2 == 0 { Who::User } else { Who::Aloud }, at(1, 0, 0), &text(turn))).collect();
        record.says(all, &[]).expect("written");
    }
    let timed = |what: &str, does: &mut dyn FnMut() -> usize| {
        let began = std::time::Instant::now();
        let found = does();
        println!("{what}: {found} in {:?}", began.elapsed());
    };
    timed("list", &mut || library.list().len());
    timed("list again", &mut || library.list().len());
    let mut finder = Finder::new(library.clone());
    timed("first search", &mut || finder.find("budget mail").len());
    timed("first search again", &mut || Finder::new(library.clone()).find("budget mail").len());
    timed("next search", &mut || finder.find("budget mai").len());
    timed("a word that isn't there", &mut || finder.find("wedding").len());
    finder.looked = None;
    timed("once looked at again", &mut || finder.find("ecran").len());
}

#[test]
fn one_with_only_what_is_told_by_itself_leaves_nothing() {
    let folder = tempfile::tempdir().expect("a folder");
    let library = Library::of(folder.path());
    let mut record = library.begin(Of::Conversation);
    let told = Said { at: SystemTime::now(), who: Who::Aloud, text: "Reminder: Call Lina".into() };
    record.says(vec![told], &[]).expect("kept");
    assert_eq!(record.ends(), None);
    assert!(library.list().is_empty());
}
