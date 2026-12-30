//! Whether the user is in a call, and in which program.
//!
//! The system says when a program starts to use the microphone and when it
//! lets go of it: nothing is opened, nothing is heard, and nothing is asked
//! while no program uses it. One that uses the microphone and plays something
//! too is in a call. In a browser, the page isn't known.

use std::{
    collections::HashMap,
    io,
    sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    time::{Duration, Instant},
};

#[cfg(target_os = "macos")]
#[path = "calls/macos.rs"]
mod system;
#[cfg(windows)]
#[path = "calls/windows.rs"]
mod system;
/// The other systems have it to come.
#[cfg(not(any(windows, target_os = "macos")))]
mod system {
    use super::{News, Use};
    use std::sync::mpsc::Sender;

    pub(super) struct System;

    pub(crate) fn others_play() -> bool {
        false
    }

    impl System {
        pub fn new(_: Sender<News>) -> Option<Self> {
            None
        }

        pub fn uses(&mut self) -> Vec<Use> {
            Vec::new()
        }
    }
}

pub(crate) use system::others_play;
#[cfg(windows)]
pub(crate) use system::plays_and_is_ours;
#[cfg(target_os = "macos")]
pub(crate) use system::{SYSTEM, address, read};

/// A call under way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Call {
    /// The program, by its file on Windows and its identifier on macOS.
    pub program: String,
    /// The process that plays the others, once it does. It may change.
    pub process: Option<u32>,
}

/// A program that uses the microphone, or plays something.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Use {
    program: String,
    hears: bool,
    /// The process that plays, when one does.
    plays: Option<u32>,
}

/// What the thread that watches is told.
enum News {
    Changed,
    Over,
}

/// Calls are watched for as long as it is kept.
pub struct Watching(Sender<News>);

impl Drop for Watching {
    fn drop(&mut self) {
        let _ = self.0.send(News::Over);
    }
}

/// Watches for calls: `told` of the one under way when one begins and when
/// its process changes, and of none when it ends.
pub fn watch(told: impl Fn(Option<Call>) + Send + 'static) -> io::Result<Watching> {
    let (news, receiver) = channel();
    let watching = Watching(news.clone());
    std::thread::Builder::new()
        .name("calls".into())
        .spawn(move || match system::System::new(news) {
            Some(mut system) => follow(|| system.uses(), &receiver, &told),
            None => log::warn!("calls: they can't be told on this computer"),
        })?;
    Ok(watching)
}

fn follow(mut uses: impl FnMut() -> Vec<Use>, news: &Receiver<News>, told: &dyn Fn(Option<Call>)) {
    let mut judge = Judge::default();
    let mut settles = 0;
    loop {
        if judge.look(Instant::now(), &uses()) {
            told(judge.call.clone());
        }
        let again = judge.again(Instant::now());
        let again = if settles > 0 { Some(again.map_or(SETTLES, |again| again.min(SETTLES))) } else { again };
        settles = u32::saturating_sub(settles, 1);
        let next = match again {
            Some(after) => news.recv_timeout(after),
            None => news.recv().map_err(RecvTimeoutError::from),
        };
        // Several come at once.
        let over = |news| matches!(news, News::Over);
        match next {
            Ok(News::Over) | Err(RecvTimeoutError::Disconnected) => return,
            Ok(News::Changed) if news.try_iter().any(over) => return,
            Ok(News::Changed) => settles = LOOKS,
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
}

/// What is new is told of a little before it can be seen, and nothing more is
/// told: it is looked for again after this long, so many times.
const SETTLES: Duration = Duration::from_millis(400);
const LOOKS: u32 = 3;
/// How long a program uses the microphone for before it is a call: a page
/// that only tries it is not.
const SURE: Duration = Duration::from_secs(2);
/// How long after it let go of the microphone it is over. Another microphone
/// chosen in the middle of it takes less.
const LEFT: Duration = Duration::from_secs(5);
/// The same while the program still plays: some let go of the microphone of
/// who is muted.
const LEFT_PLAYING: Duration = Duration::from_secs(30);

/// Programs that stand between the microphone and the others all day long,
/// or record what is played: none of them is a call.
const BETWEEN: [&str; 11] = [
    "voicemeeter",
    "wavelink",
    "sonar",
    "nvidia broadcast",
    "krisp",
    "rtx voice",
    "obs32",
    "obs64",
    "obsproject",
    "audacity",
    "audiorelay",
];

/// Programs made for calls: they may use one process to hear and another to
/// play.
const MEETS: [&str; 5] = ["teams", "zoom", "webex", "facetime", "aomhost"];

/// Programs people talk in for hours: one of them that uses the microphone and
/// plays something is in a call, since before it was first looked at too.
const TALKS: [&str; 6] = ["discord", "slack", "skype", "whatsapp", "telegram", "signal"];

fn is_one(program: &str, of: &[&str]) -> bool {
    let program = program.to_lowercase();
    of.iter().any(|one| program.contains(one))
}

/// Tells a call from any other use of the microphone.
#[derive(Default)]
struct Judge {
    /// The programs that use the microphone, each since when: none for one
    /// that did already when it was first looked at, which may well do all day,
    /// unless people talk in it.
    hearing: HashMap<String, Option<Instant>>,
    looked: bool,
    call: Option<Call>,
    /// Since when the program of the call has let go of the microphone.
    left: Option<Instant>,
}

impl Judge {
    /// Takes in what uses the sound now: whether the call changed.
    fn look(&mut self, now: Instant, uses: &[Use]) -> bool {
        let first = !std::mem::replace(&mut self.looked, true);
        let hears = |program: &str| uses.iter().any(|it| it.hears && it.program == program);
        self.hearing.retain(|program, _| hears(program));
        for it in uses.iter().filter(|it| it.hears && !is_one(&it.program, &BETWEEN)) {
            let talks = is_one(&it.program, &MEETS) || is_one(&it.program, &TALKS);
            self.hearing.entry(it.program.clone()).or_insert((!first || talks).then_some(now));
        }
        let before = self.call.clone();
        if let Some(call) = &mut self.call {
            let plays = uses.iter().find(|it| it.program == call.program).and_then(|it| it.plays);
            if hears(&call.program) {
                self.left = None;
                call.process = plays.or(call.process);
            } else {
                let left = *self.left.get_or_insert(now);
                let most = if plays.is_some() { LEFT_PLAYING } else { LEFT };
                if now.duration_since(left) >= most {
                    self.call = None;
                    self.left = None;
                }
            }
        } else {
            let sure = |program: &str| {
                let since = self.hearing.get(program).copied().flatten();
                since.is_some_and(|since| now.duration_since(since) >= SURE)
            };
            let begun = uses.iter().find(|it| {
                let calls = it.plays.is_some() || is_one(&it.program, &MEETS);
                it.hears && calls && sure(&it.program)
            });
            self.call = begun.map(|it| Call {
                program: it.program.clone(),
                process: it.plays,
            });
        }
        self.call != before
    }

    /// When it is to look again by itself: what plays isn't told of. Never
    /// when no program that could be in a call uses the microphone.
    fn again(&self, now: Instant) -> Option<Duration> {
        if self.call.is_some() {
            return Some(Duration::from_secs(1));
        }
        let latest = self.hearing.values().flatten().max()?;
        Some(if now.duration_since(*latest) < Duration::from_secs(20) {
            Duration::from_millis(500)
        } else {
            Duration::from_secs(5)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_call_that_is_told_of_before_it_can_be_seen_isn_t_missed() {
        let (news, receiver) = channel();
        news.send(News::Changed).expect("told");
        let (told, came) = channel();
        let mut looks = 0;
        let sees = move || {
            looks += 1;
            // Neither at first, nor as it is told of.
            if looks > 2 { uses("teams.exe", true, Some(7)) } else { Vec::new() }
        };
        let follows = std::thread::spawn(move || {
            follow(sees, &receiver, &|call| {
                let _ = told.send(call);
            });
        });
        let call = came.recv_timeout(SURE * 4).expect("told");
        assert_eq!(call.map(|call| call.program).as_deref(), Some("teams.exe"));
        news.send(News::Over).expect("told");
        follows.join().expect("over");
    }

    fn uses(program: &str, hears: bool, plays: Option<u32>) -> Vec<Use> {
        vec![Use {
            program: program.into(),
            hears,
            plays,
        }]
    }

    /// What is told, second by second, of what each look finds.
    fn told(looks: &[(u64, Vec<Use>)]) -> Vec<(u64, Option<Call>)> {
        let (mut judge, start) = (Judge::default(), Instant::now());
        looks
            .iter()
            .filter_map(|(second, uses)| {
                let changed = judge.look(start + Duration::from_secs(*second), uses);
                changed.then(|| (*second, judge.call.clone()))
            })
            .collect()
    }

    fn call(program: &str, process: Option<u32>) -> Option<Call> {
        Some(Call {
            program: program.into(),
            process,
        })
    }

    #[test]
    fn who_hears_and_plays_is_in_a_call_until_it_lets_go_of_the_microphone() {
        let talks = || uses("chrome.exe", true, Some(7));
        let looks = [
            (0, vec![]),
            (1, talks()),
            (2, talks()),
            (3, talks()),
            (60, talks()),
            (61, vec![]),
            (65, vec![]),
            (66, vec![]),
            (70, vec![]),
        ];
        assert_eq!(told(&looks), [(3, call("chrome.exe", Some(7))), (66, None)]);
    }

    #[test]
    fn another_microphone_or_another_process_is_the_same_call() {
        let looks = [
            (0, vec![]),
            (1, uses("chrome.exe", true, Some(7))),
            (4, uses("chrome.exe", true, Some(7))),
            (10, uses("chrome.exe", false, None)),
            (13, uses("chrome.exe", true, Some(9))),
            // Muted: it lets go of the microphone, and the others go on.
            (20, uses("chrome.exe", false, Some(9))),
            (40, uses("chrome.exe", false, Some(9))),
            (41, uses("chrome.exe", true, Some(9))),
        ];
        let first = call("chrome.exe", Some(7));
        assert_eq!(told(&looks), [(4, first), (13, call("chrome.exe", Some(9)))]);
    }

    #[test]
    fn who_only_hears_is_not_in_a_call_unless_it_is_made_for_them() {
        let dictates = || uses("dictation.exe", true, None);
        assert_eq!(told(&[(0, vec![]), (1, dictates()), (9, dictates())]), []);
        // It goes on to play something: a call where nobody had spoken yet.
        let plays = uses("dictation.exe", true, Some(3));
        let looks = [(0, vec![]), (1, dictates()), (9, plays)];
        assert_eq!(told(&looks), [(9, call("dictation.exe", Some(3)))]);
        let meets = || uses("ms-teams.exe", true, None);
        let looks = [(0, vec![]), (1, meets()), (3, meets())];
        assert_eq!(told(&looks), [(3, call("ms-teams.exe", None))]);
    }

    #[test]
    fn what_uses_the_microphone_all_day_is_not_a_call() {
        let there = || uses("something.exe", true, Some(3));
        assert_eq!(told(&[(0, there()), (10, there()), (900, there())]), []);
        let between = || uses("voicemeeter8x64.exe", true, Some(3));
        assert_eq!(told(&[(0, vec![]), (1, between()), (9, between())]), []);
        // Once it has let go of it, it is as any other.
        let looks = [(0, there()), (5, vec![]), (6, there()), (9, there())];
        assert_eq!(told(&looks), [(9, call("something.exe", Some(3)))]);
    }

    #[test]
    fn a_call_that_began_before_it_was_looked_at_is_one() {
        for program in ["Discord.exe", "ms-teams.exe", "com.hnc.Discord"] {
            let talks = || uses(program, true, Some(3));
            assert_eq!(told(&[(0, talks()), (1, talks()), (2, talks())]), [(2, call(program, Some(3)))]);
        }
        // It only has the microphone, and nobody is heard.
        let hears = || uses("Discord.exe", true, None);
        assert_eq!(told(&[(0, hears()), (9, hears())]), []);
    }

    #[test]
    fn a_call_after_another_is_told_as_two() {
        let both = || [uses("zoom.exe", false, None), uses("chrome.exe", true, Some(2))].concat();
        let looks = [
            (0, vec![]),
            (1, uses("zoom.exe", true, Some(1))),
            (3, uses("zoom.exe", true, Some(1))),
            (4, both()),
            (9, both()),
            (10, both()),
        ];
        let zoom = call("zoom.exe", Some(1));
        assert_eq!(
            told(&looks),
            [(3, zoom), (9, None), (10, call("chrome.exe", Some(2)))]
        );
    }

    #[test]
    fn nothing_is_looked_at_while_nobody_uses_the_microphone() {
        let (mut judge, now) = (Judge::default(), Instant::now());
        judge.look(now, &uses("chrome.exe", false, Some(1)));
        assert_eq!(judge.again(now), None);
        judge.look(now, &uses("chrome.exe", true, None));
        assert!(judge.again(now).is_some_and(|after| after < SURE));
        // One that hears all day is looked at now and then.
        let later = now + Duration::from_secs(60);
        assert_eq!(judge.again(later), Some(Duration::from_secs(5)));
    }

    #[test]
    fn it_stops_watching_when_it_is_let_go_of() {
        let (news, receiver) = channel();
        let watching = Watching(news.clone());
        let thread = std::thread::spawn(move || follow(Vec::new, &receiver, &|_| ()));
        let _ = news.send(News::Changed);
        drop(watching);
        assert!(thread.join().is_ok());
    }
}
