//! Whose voice is heard: the user's, that of someone it knows, or someone
//! else's near them. It is looked at while they speak, on a thread of its own:
//! nobody waits for it.
//!
//! What can't be told counts as the user's: it is worse not to hear them than
//! to hear someone else. Unless it sounds more like someone it knows.

use crate::{
    ahead,
    deciphering::samples,
    hearing::{RATE, WINDOW},
    models::Models,
    prints::{Print, Prints},
};
use std::{
    collections::VecDeque,
    io,
    sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    time::{Duration, Instant},
};

/// Less speech than this says little of who it is: at most, that it is them.
const LEAST: Duration = Duration::from_millis(1000);
/// How much of it there is at the first look, and between two of them.
const FIRST: Duration = Duration::from_millis(600);
const EVERY: Duration = Duration::from_millis(400);
/// What there is to look again for in a silence.
const MORE: Duration = Duration::from_millis(120);
/// The most that is looked at at once: more says little more, and takes
/// longer.
const MOST: Duration = Duration::from_secs(4);
/// The same once it is someone else, for the user to be known when they speak
/// right after.
const LAST: Duration = Duration::from_secs(2);
/// What is taken of the sound from before someone is known to speak.
const BEFORE: Duration = Duration::from_millis(160);
/// How long the last look is waited for at the end: it began with the
/// silence, and is over by then unless the computer is busy.
const AWAITED: Duration = Duration::from_millis(60);

/// How alike a voice and the user's are at least when it is them, by how many
/// seconds of it were heard. Measured with `examples/yours.rs`.
const ALIKE: [(f32, f32); 4] = [(1.0, 0.20), (1.5, 0.23), (2.0, 0.25), (4.0, 0.28)];
/// The same for it to be sure, however much more is heard.
pub const SURE: f32 = 0.42;

/// The user's voice, for what others say to be left alone.
#[derive(Clone, Debug, PartialEq)]
pub struct Yours {
    pub print: Print,
    /// How much more alike than usual a voice has to be: others were taken
    /// for them.
    pub stricter: f32,
    /// The others it knows.
    pub others: Vec<Known>,
}

/// Someone else it knows.
#[derive(Clone, Debug, PartialEq)]
pub struct Known {
    pub id: u64,
    pub print: Print,
    /// What they say is for it too.
    pub heard: bool,
    /// What their voice is known by is told of what they say.
    pub learns: bool,
}

impl Yours {
    /// Who else it sounds like the most, and how much.
    fn closest(&self, print: &Print) -> Option<(&Known, f32)> {
        let all = self.others.iter().map(|known| (known, known.print.like(print)));
        all.max_by(|(_, one), (_, other)| one.total_cmp(other))
    }
}

/// How much more alike to someone else it knows than to the user a word has to
/// be, to be theirs.
const APART: f32 = 0.1;

/// Who speaks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Is {
    /// The user, whoever else is heard after them.
    #[default]
    Them,
    /// Nobody knows yet.
    Maybe,
    /// They, as far as it can be told.
    Likely,
    /// Someone else it knows, by their number.
    Known(u64),
    Another,
}

/// How alike to the user's a voice has to be, from `seconds` of it.
fn alike(seconds: f32) -> f32 {
    let (first, last) = (ALIKE[0], ALIKE[ALIKE.len() - 1]);
    if seconds <= first.0 {
        return first.1;
    }
    let part = ALIKE.windows(2).find(|part| seconds < part[1].0);
    part.map_or(last.1, |part| {
        let (from, to) = (part[0], part[1]);
        from.1 + (to.1 - from.1) * (seconds - from.0) / (to.0 - from.0)
    })
}

/// Who it is, when `seconds` of their voice are so `like` the user's.
fn who(like: f32, seconds: f32, stricter: f32) -> Is {
    if like >= SURE + stricter {
        Is::Them
    } else if like >= alike(seconds) + stricter {
        // Even from little of it, for their first words not to wait.
        Is::Likely
    } else if seconds < LEAST.as_secs_f32() {
        Is::Maybe
    } else {
        Is::Another
    }
}

/// The same, among all those it knows.
fn among(yours: &Yours, print: &Print, seconds: f32) -> Is {
    let own = yours.print.like(print);
    let is = who(own, seconds, yours.stricter);
    let Some((known, like)) = yours.closest(print).filter(|(_, like)| *like > own) else { return is };
    match who(like, seconds, 0.0) {
        // From this little, it only isn't the user for sure.
        Is::Likely if seconds < LEAST.as_secs_f32() => Is::Maybe,
        Is::Them | Is::Likely => Is::Known(known.id),
        other => other,
    }
}

struct Look {
    of: u64,
    sound: Vec<f32>,
}

/// The thread that finds the prints, one after the other.
struct Looking {
    looks: Sender<Look>,
    found: Receiver<(u64, Option<Print>)>,
}

/// Finds the print of a sound.
pub(crate) type Finds = Box<dyn Fn(&[f32]) -> Option<Print>>;

impl Looking {
    fn start(finds: impl FnOnce() -> Option<Finds> + Send + 'static) -> io::Result<Self> {
        let (looks, asked) = channel::<Look>();
        let (tells, found) = channel();
        std::thread::Builder::new().name("whose".into()).spawn(move || {
            ahead::of_the_rest();
            let finds = finds();
            if finds.is_none() {
                log::warn!("voices: nobody can be told from anybody else");
            }
            while let Ok(Look { of, sound }) = asked.recv() {
                let print = finds.as_ref().and_then(|finds| finds(&sound));
                if tells.send((of, print)).is_err() {
                    break;
                }
            }
        })?;
        Ok(Self { looks, found })
    }
}

/// Who said what is over.
pub(crate) struct Over {
    pub is: Is,
    /// What their voice is known by, if it was looked at.
    pub print: Option<Print>,
    /// Who else it sounds more like than the user, from however little.
    pub closer: Option<Closer>,
}

/// Someone else it knows, and whether it sounds like them much more: if it
/// doesn't, it only isn't the user's without a doubt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Closer {
    pub to: u64,
    pub much: bool,
}

/// What is being said, as to who says it.
#[derive(Default)]
struct Turn {
    is: Is,
    /// Nobody has to be told from it: they hold the key.
    held: bool,
    /// It is told that it may well be them from the first look on.
    soon: bool,
    /// The last of it, but for the silences: where each window of it was in
    /// all of the sound, and what it is.
    voiced: VecDeque<(usize, Vec<f32>)>,
    /// How much of it there was in all, and at the last look.
    long: usize,
    looked: usize,
    /// How much sound there was, silences and all.
    sound: usize,
    /// The number of the look that is waited for, and how much it is of.
    asked: Option<(u64, usize)>,
    /// The last that was found, or all when it is learnt.
    prints: Vec<Print>,
}

/// Tells who speaks, one turn after the other.
pub(crate) struct Whose {
    models: Models,
    looking: Option<Looking>,
    yours: Option<Yours>,
    /// The print of all that is said is wanted.
    learns: bool,
    last: u64,
    turn: Turn,
}

impl Whose {
    pub fn new(models: Models) -> Self {
        Self { models, looking: None, yours: None, learns: false, last: 0, turn: Turn::default() }
    }

    /// With `finds` instead of the model.
    #[cfg(test)]
    pub fn with(finds: impl FnOnce() -> Option<Finds> + Send + 'static) -> Self {
        Self { looking: Looking::start(finds).ok(), ..Self::new(Models::new("nowhere")) }
    }

    /// The user's voice from now on, or none: then everyone is listened to.
    pub fn knows(&mut self, yours: Option<Yours>) {
        self.yours = yours;
        self.settles();
    }

    /// Whether what a voice is known by is told of all that is said, whether
    /// the user's is known or not.
    pub fn learns(&mut self, learns: bool) {
        self.learns = learns;
        self.settles();
    }

    pub fn is_learning(&self) -> bool {
        self.learns
    }

    /// The model takes some memory: it is there while it is of use.
    fn settles(&mut self) {
        let used = self.yours.is_some() || self.learns;
        if !used {
            self.looking = None;
            self.turn = Turn::default();
        } else if self.looking.is_none() {
            let models = self.models.clone();
            let finds = move || {
                let prints = Prints::load(&models)?;
                Some(Box::new(move |sound: &[f32]| prints.of(sound)) as Finds)
            };
            self.looking = Looking::start(finds)
                .map_err(|error| log::warn!("voices: nobody can be told from anybody else: {error}"))
                .ok();
        }
    }

    /// Someone begins to speak, at the end of `words`. It is the user when it
    /// is `known`. Their first words are shown sooner when `soon`, and those
    /// of others a little more often: not when that cuts anything off.
    pub fn begins(&mut self, words: &[f32], known: bool, soon: bool) {
        let told = self.yours.is_some() && self.looking.is_some() && !known;
        self.turn = Turn { is: if told { Is::Maybe } else { Is::Them }, held: known, soon, ..Turn::default() };
        let before = &words[words.len().saturating_sub(samples(BEFORE))..];
        self.turn.sound = words.len() - before.len();
        for window in before.chunks(WINDOW) {
            self.adds(window, true);
        }
    }

    fn adds(&mut self, words: &[f32], voiced: bool) {
        let turn = &mut self.turn;
        if voiced {
            turn.voiced.push_back((turn.sound, words.to_vec()));
            turn.long += words.len();
        }
        turn.sound += words.len();
        // What is learnt was looked at already.
        let kept = if self.learns { samples(MOST) + (turn.long - turn.looked) } else { samples(MOST) };
        while turn.voiced.len() * WINDOW > kept + WINDOW {
            turn.voiced.pop_front();
        }
    }

    /// It is the user, whoever it seemed to be: they hold their key.
    pub fn is_them(&mut self) {
        (self.turn.is, self.turn.held) = (Is::Them, true);
    }

    /// Takes in more of what is said, `voiced` when someone speaks in it, and
    /// says who they are. `pausing` when it may soon be over.
    pub fn hears(&mut self, words: &[f32], voiced: bool, pausing: bool) -> Is {
        if self.looking.is_none() {
            return Is::Them;
        }
        self.adds(words, voiced);
        self.finds(None);
        let new = self.turn.long - self.turn.looked;
        let due = if self.compares() {
            self.turn.long >= samples(FIRST) && new >= samples(EVERY)
        } else {
            self.learns && new >= samples(MOST)
        };
        let ends = pausing && new >= samples(MORE) && (self.learns || self.compares());
        if (due || ends) && self.turn.asked.is_none() {
            self.looks();
        }
        self.turn.is
    }

    /// Whether it is still to be told who speaks: someone who is listened to
    /// too may go on after the user.
    fn compares(&self) -> bool {
        let others = |yours: &Yours| yours.others.iter().any(|known| known.heard);
        !self.turn.held && self.yours.as_ref().is_some_and(|yours| self.turn.is != Is::Them || others(yours))
    }

    /// Has the last of it looked at.
    fn looks(&mut self) {
        let most = if !self.compares() {
            self.turn.long - self.turn.looked
        } else if matches!(self.turn.is, Is::Another | Is::Them) {
            samples(LAST)
        } else {
            samples(MOST)
        };
        let turn = &mut self.turn;
        let from = turn.voiced.len().saturating_sub(most.div_ceil(WINDOW));
        let sound: Vec<f32> = turn.voiced.iter().skip(from).flat_map(|(_, window)| window).copied().collect();
        self.last += 1;
        turn.looked = turn.long;
        turn.asked = Some((self.last, sound.len()));
        if let Some(looking) = &self.looking {
            let _ = looking.looks.send(Look { of: self.last, sound });
        }
    }

    /// Takes in what was found, waited for until then.
    fn finds(&mut self, until: Option<Instant>) {
        let Some(looking) = &self.looking else { return };
        while let Some((asked, long)) = self.turn.asked {
            let left = until.map_or(Duration::ZERO, |until| until.saturating_duration_since(Instant::now()));
            let (of, print) = match looking.found.recv_timeout(left) {
                Ok(found) => found,
                Err(RecvTimeoutError::Timeout) => return,
                Err(RecvTimeoutError::Disconnected) => {
                    self.turn.asked = None;
                    return;
                }
            };
            // Another was asked of what was said before.
            if of != asked {
                continue;
            }
            self.turn.asked = None;
            let Some(print) = print else { continue };
            if !self.compares() {
                self.turn.prints.push(print);
                continue;
            }
            if let Some(yours) = &self.yours {
                let seconds = long as f32 / RATE as f32;
                let of = |id| yours.others.iter().find(|known| known.id == id);
                let sure = |id| of(id).is_some_and(|known| known.print.like(&print) >= SURE);
                let heard = |id| of(id).is_some_and(|known| known.heard);
                self.turn.is = match among(yours, &print, seconds) {
                    // The user, whoever else is heard after them: but not when
                    // that one is listened to.
                    Is::Known(id) if self.turn.is == Is::Them && heard(id) => Is::Known(id),
                    _ if self.turn.is == Is::Them => Is::Them,
                    // Who speaks after someone else has to be known for sure.
                    Is::Likely if self.turn.is == Is::Another => Is::Another,
                    Is::Known(id) if self.turn.is == Is::Another && !sure(id) => Is::Another,
                    Is::Likely if seconds < LEAST.as_secs_f32() && !self.turn.soon => Is::Maybe,
                    // It was told of from more than that.
                    Is::Maybe if matches!(self.turn.is, Is::Known(_)) => self.turn.is,
                    is => is,
                };
            }
            self.turn.prints = vec![print];
        }
    }

    /// How much sound there was since the last that was looked at began: all
    /// of the user's is in it when they spoke after someone else.
    pub fn since(&self) -> usize {
        let from = self.turn.voiced.len().saturating_sub(samples(LAST).div_ceil(WINDOW));
        self.turn.voiced.get(from).map_or(0, |(at, _)| self.turn.sound - at)
    }

    pub fn ends(&mut self) -> Over {
        self.finds(Some(Instant::now() + AWAITED));
        let turn = std::mem::take(&mut self.turn);
        let print = Print::of_all(&turn.prints);
        let compared = self.yours.as_ref().filter(|_| !turn.held).zip(print.as_ref());
        let closer = compared.and_then(|(yours, print)| {
            let (known, like) = yours.closest(print)?;
            let by = like - yours.print.like(print);
            (by > 0.0).then_some(Closer { to: known.id, much: by >= APART })
        });
        Over { is: turn.is, print, closer }
    }

    /// Someone else it knows.
    pub fn knows_as(&self, id: u64) -> Option<&Known> {
        self.yours.as_ref()?.others.iter().find(|known| known.id == id)
    }

    /// Nothing is left of what was said.
    pub fn forgets(&mut self) {
        self.turn = Turn::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prints::tests::voice;

    #[test]
    fn little_speech_never_says_that_it_is_someone_else() {
        for like in [-0.4, 0.0, 0.19] {
            assert_eq!(who(like, 0.6, 0.0), Is::Maybe);
        }
        // Nor waits to say that it may well be them.
        assert_eq!(who(0.2, 0.6, 0.0), Is::Likely);
        assert_eq!(who(0.2, 0.6, 0.03), Is::Maybe);
        assert_eq!(who(0.0, 1.0, 0.0), Is::Another);
        assert_eq!(who(SURE, 0.6, 0.0), Is::Them);
    }

    #[test]
    fn the_more_is_heard_the_more_alike_it_has_to_be() {
        let least: Vec<f32> = [0.5, 1.0, 1.2, 1.5, 2.0, 3.0, 4.0, 60.0].map(alike).into();
        assert!(least.is_sorted(), "{least:?}");
        assert_eq!((least[0], least[7]), (ALIKE[0].1, ALIKE[3].1));
        assert!(least[7] < SURE);
        // Since others were taken for them.
        assert_eq!(who(0.30, 5.0, 0.0), Is::Likely);
        assert_eq!(who(0.30, 5.0, 0.05), Is::Another);
    }

    /// Each sound is as loud as the number of the voice it is of.
    fn tried() -> Whose {
        Whose::with(|| {
            Some(Box::new(|sound: &[f32]| {
                let all: Vec<Print> = sound.iter().step_by(WINDOW).map(|at| voice(*at as usize, 0.03)).collect();
                Print::of_all(&all)
            }))
        })
    }

    fn says(whose: &mut Whose, who: usize, windows: usize) -> Is {
        let mut is = Is::Maybe;
        for _ in 0..windows {
            is = whose.hears(&[who as f32; WINDOW], true, false);
            std::thread::sleep(Duration::from_millis(1));
        }
        is
    }

    #[test]
    fn who_speaks_after_someone_else_is_known_and_since_when() {
        let mut whose = tried();
        whose.knows(Some(Yours { print: voice(1, 30.0), stricter: 0.0, others: Vec::new() }));
        whose.begins(&[2.0; WINDOW], false, true);
        assert_eq!(says(&mut whose, 2, 10), Is::Maybe);
        assert_eq!(says(&mut whose, 2, 60), Is::Another);
        assert_eq!(says(&mut whose, 1, 60), Is::Them);
        assert!(whose.since() <= samples(LAST) + WINDOW);
        // They stay the user, whoever speaks after.
        assert_eq!(says(&mut whose, 2, 60), Is::Them);
        assert_eq!(whose.ends().is, Is::Them);
    }

    /// The user is 1, and it knows 2 and 3.
    fn with_others() -> Whose {
        let mut whose = tried();
        let known = |at: usize| Known { id: at as u64, print: voice(at, 5.0), heard: true, learns: false };
        whose.knows(Some(Yours { print: voice(1, 30.0), stricter: 0.0, others: vec![known(2), known(3)] }));
        whose
    }

    #[test]
    fn someone_it_knows_is_told_from_the_user_and_from_the_others() {
        let mut whose = with_others();
        for (who, is) in [(1, Is::Them), (2, Is::Known(2)), (3, Is::Known(3)), (4, Is::Another)] {
            whose.begins(&[], false, true);
            assert_eq!(says(&mut whose, who, 60), is);
            let over = whose.ends();
            let closer = matches!(is, Is::Known(_)).then_some(Closer { to: who as u64, much: true });
            assert_eq!((over.is, over.closer), (is, closer));
        }
        // They speak after someone nobody knows.
        whose.begins(&[], false, true);
        assert_eq!(says(&mut whose, 4, 60), Is::Another);
        assert_eq!(says(&mut whose, 3, 60), Is::Known(3));
        // It was the user, once more is heard.
        whose.begins(&[], false, true);
        assert_eq!(says(&mut whose, 2, 40), Is::Known(2));
        assert_eq!(says(&mut whose, 1, 130), Is::Them);
        // Someone listened to goes on after them, and anyone else.
        assert_eq!(says(&mut whose, 4, 130), Is::Them);
        assert_eq!(says(&mut whose, 2, 130), Is::Known(2));
        // Whoever holds the key counts as them.
        whose.begins(&[], true, true);
        assert_eq!(says(&mut whose, 2, 130), Is::Them);
        assert_eq!(whose.ends().closer, None);
    }

    #[test]
    fn a_word_is_whose_it_sounds_like_the_most() {
        let mut whose = with_others();
        for (who, closer) in [(1, None), (2, Some(Closer { to: 2, much: true })), (4, None)] {
            whose.begins(&[], false, true);
            says(&mut whose, who, 10);
            whose.hears(&[0.0; WINDOW], false, true);
            let over = whose.ends();
            assert_eq!(over.closer, closer, "{who}");
            assert!(over.is != Is::Another);
        }
    }

    #[test]
    fn who_may_well_be_the_user_is_told_from_the_first_look_unless_it_cuts_something_off() {
        for (soon, is) in [(true, Is::Likely), (false, Is::Maybe)] {
            let mut whose = tried();
            whose.knows(Some(Yours { print: voice(1, 30.0), stricter: 0.0, others: Vec::new() }));
            whose.begins(&[], false, soon);
            // Some of it sounds like them.
            let hears = |whose: &mut Whose, windows: usize| {
                (0..windows).fold(Is::Maybe, |_, at| says(whose, if at % 4 == 0 { 1 } else { 2 }, 1))
            };
            assert_eq!(hears(&mut whose, 26), is);
            assert_eq!(hears(&mut whose, 14), Is::Likely);
        }
    }

    #[test]
    fn who_holds_the_key_is_the_user_and_so_is_everyone_without_a_print() {
        let mut whose = tried();
        whose.learns(true);
        whose.begins(&[2.0; WINDOW], false, true);
        assert_eq!(says(&mut whose, 2, 200), Is::Them);
        whose.hears(&[0.0; WINDOW], false, true);
        let over = whose.ends();
        let print = over.print.expect("a print");
        assert!(over.is == Is::Them && print.like(&voice(2, 1.0)) > 0.99 && print.heard() > 6.0, "{print:?}");
        whose.learns(false);
        whose = tried();
        whose.knows(Some(Yours { print: voice(1, 30.0), stricter: 0.0, others: Vec::new() }));
        whose.begins(&[2.0; WINDOW], true, true);
        assert_eq!(says(&mut whose, 2, 60), Is::Them);
    }

    #[test]
    fn a_voice_that_is_known_goes_on_being_learnt() {
        let mut whose = tried();
        whose.learns(true);
        whose.knows(Some(Yours { print: voice(1, 15.0), stricter: 0.0, others: Vec::new() }));
        whose.begins(&[1.0; WINDOW], false, true);
        assert_eq!(says(&mut whose, 1, 260), Is::Them);
        whose.hears(&[0.0; WINDOW], false, true);
        let heard = whose.ends().print.expect("a print").heard();
        assert!((7.0..9.0).contains(&heard), "{heard}");
        // Nor is anyone else heard for that.
        whose.begins(&[2.0; WINDOW], false, true);
        assert_eq!(says(&mut whose, 2, 100), Is::Another);
    }
}
