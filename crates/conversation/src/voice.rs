//! The user's voice, and those of the others it knows, from one day to the
//! next: what each is known by, a few hundred numbers, in a file of the
//! application's folder.
//!
//! The file is written with a key that isn't beside it: the system keeps that
//! one, as it does passwords. Without it the file says nothing, and once both
//! are gone nothing of the voice is left. No sound is ever in it.

use ring::{
    aead::{AES_256_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey},
    rand::{SecureRandom as _, SystemRandom},
};
use crate::people::People;
use speech::prints::{NUMBERS, Print};
use std::{
    fmt, fs, io,
    io::Write as _,
    path::{Path, PathBuf},
    sync::Arc,
};

/// Where the system keeps a secret of the application's.
pub trait Keeps: Send + Sync + fmt::Debug {
    /// The secret, or nothing.
    fn reads(&self) -> Option<String>;
    /// Keeps this one, or none any more. Whether it was done.
    fn keeps(&self, secret: Option<&str>) -> bool;
}

/// How a voice is learnt.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum How {
    /// From what the user says to it.
    #[default]
    Talking,
    /// From sentences they read aloud.
    Reading,
}

/// How much is heard of a voice before it is known, and until nothing more is
/// learnt of it.
pub const KNOWN: f32 = 25.0;
pub const WHOLE: f32 = 60.0;
/// The least of it that is learnt from at once: less says too little.
pub const LEAST: f32 = 1.5;
/// How alike two things said by one person are at least, as short as they are
/// when it is learnt from what they say.
const ALIKE: f32 = 0.22;
/// The most that is remembered of what was said, until it is known whose it is.
const MOST: usize = 40;
/// How much more alike a voice has to be each time someone was taken for them,
/// and at the most: they would be taken for someone else.
const STRICTER: f32 = 0.03;
const STRICTEST: f32 = 0.09;
/// How far a voice goes to what was theirs, though it didn't sound so.
const CLOSER: f32 = 0.25;

/// The user's voice, or what is known of it so far.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Voice {
    pub how: How,
    /// It is known: until then, everyone is listened to.
    pub known: bool,
    /// How much more alike than usual a voice has to be to be theirs.
    pub stricter: f32,
    /// One when it is known, one for each thing said until then.
    prints: Vec<Print>,
}

impl Voice {
    /// Known from what they read.
    pub fn read(print: Print) -> Self {
        Self { how: How::Reading, known: true, stricter: 0.0, prints: vec![print] }
    }

    /// What was read of it isn't enough: the rest is learnt as they talk.
    pub fn begun(print: Option<Print>) -> Self {
        Self { prints: print.into_iter().collect(), ..Self::default() }
    }

    /// What it is known by, once it is.
    pub fn print(&self) -> Option<&Print> {
        self.prints.first().filter(|_| self.known)
    }

    /// How much of it was heard, in seconds.
    pub fn heard(&self) -> f32 {
        self.prints.iter().map(Print::heard).sum()
    }

    /// Whether there is more to learn of it.
    pub fn learns(&self) -> bool {
        !self.known || self.heard() < WHOLE
    }

    /// Takes in what someone says to it. Whether anything is new.
    pub fn says(&mut self, print: Print) -> bool {
        if print.heard() < LEAST || !self.learns() {
            return false;
        }
        if let Some(known) = self.print() {
            // Only from what is theirs without a doubt: it would go to someone
            // else little by little.
            let sure = known.like(&print) >= speech::whose::SURE + self.stricter;
            if !sure {
                return false;
            }
            self.prints = Print::of_all([known, &print]).into_iter().collect();
            return true;
        }
        self.prints.push(print);
        if self.prints.len() > MOST {
            self.prints.remove(0);
        }
        // Whoever says the most of it is the user: a word of someone else's
        // isn't in what is learnt.
        if let Some(theirs) = Print::of_all(self.most()).filter(|theirs| theirs.heard() >= KNOWN) {
            (self.prints, self.known) = (vec![theirs], true);
        }
        true
    }

    /// What one person said of all this, the one who said the most.
    fn most(&self) -> Vec<&Print> {
        let by = |one: &Print| -> Vec<&Print> { self.prints.iter().filter(|other| one.like(other) >= ALIKE).collect() };
        let long = |all: &Vec<&Print>| all.iter().map(|print| print.heard()).sum::<f32>();
        self.prints.iter().map(by).max_by(|one, other| long(one).total_cmp(&long(other))).unwrap_or_default()
    }

    /// It was them, though it didn't sound so.
    pub fn was_them(&mut self, print: &Print) {
        self.stricter = (self.stricter - STRICTER).max(0.0);
        if let Some(known) = self.print() {
            self.prints = vec![known.closer_to(print, CLOSER)];
        }
    }

    /// Someone else was taken for them.
    pub fn was_another(&mut self) {
        self.stricter = (self.stricter + STRICTER).min(STRICTEST);
    }

    fn to_bytes(&self) -> Vec<u8> {
        let mut bytes = vec![u8::from(self.how == How::Reading), u8::from(self.known)];
        bytes.extend(self.stricter.to_le_bytes());
        self.prints.iter().for_each(|print| bytes.extend(print.to_bytes()));
        bytes
    }

    fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let ([how, known, stricter @ ..], prints) = bytes.split_first_chunk::<6>()?;
        let prints: Option<Vec<Print>> = prints.chunks(4 * (NUMBERS + 1)).map(Print::from_bytes).collect();
        let voice = Self {
            how: if *how == 1 { How::Reading } else { How::Talking },
            known: *known == 1,
            stricter: Some(f32::from_le_bytes(*stricter)).filter(|by| (0.0..=STRICTEST).contains(by))?,
            prints: prints?,
        };
        (!voice.known || voice.prints.len() == 1).then_some(voice)
    }
}

/// All that is kept.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct All {
    /// The user's.
    pub yours: Option<Voice>,
    pub people: People,
}

impl All {
    fn is_empty(&self) -> bool {
        self.yours.is_none() && self.people.iter().all(|one| one.name.is_none())
    }

    /// How long the user's is, then what there is of it, then the others: an
    /// older version reads the first and leaves the rest.
    fn to_bytes(&self) -> Vec<u8> {
        let yours = self.yours.as_ref().map(Voice::to_bytes).unwrap_or_default();
        [&(yours.len() as u32).to_le_bytes()[..], &yours, &self.people.to_bytes()].concat()
    }

    fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let (long, bytes) = bytes.split_first_chunk::<4>()?;
        let (yours, others) = bytes.split_at_checked(u32::from_le_bytes(*long) as usize)?;
        let yours = if yours.is_empty() { None } else { Some(Voice::from_bytes(yours)?) };
        Some(Self { yours, people: People::from_bytes(others) })
    }
}

/// What the file begins with: another version may be written otherwise.
const FIRST: &[u8] = b"aloud voices 1\n";

/// Where it is kept.
#[derive(Clone, Debug)]
pub struct Kept {
    file: PathBuf,
    /// A copy for trying keeps nothing.
    by: Option<Arc<dyn Keeps>>,
}

fn other(why: &str) -> io::Error {
    io::Error::other(why)
}

/// A secret, as the system keeps it: in letters.
fn lettered(secret: &[u8; 32]) -> String {
    secret.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn key(lettered: &str) -> Option<LessSafeKey> {
    let digits = lettered.as_bytes();
    if digits.len() != 64 || !lettered.is_ascii() {
        return None;
    }
    let secret: Option<Vec<u8>> =
        (0..32).map(|at| u8::from_str_radix(&lettered[2 * at..2 * at + 2], 16).ok()).collect();
    Some(LessSafeKey::new(UnboundKey::new(&AES_256_GCM, &secret?).ok()?))
}

impl Kept {
    pub fn new(home: &Path, by: Option<Arc<dyn Keeps>>) -> Self {
        Self { file: home.join("voices.kept"), by }
    }

    /// Whether anything is.
    pub fn keeps(&self) -> bool {
        self.by.is_some()
    }

    pub fn is_there(&self) -> bool {
        self.keeps() && self.file.exists()
    }

    /// What is kept. The system may ask the user for its key.
    pub fn read(&self) -> Option<All> {
        let bytes = self.by.as_ref().and_then(|_| fs::read(&self.file).ok())?;
        let all = self.by.as_ref()?.reads().and_then(|secret| {
            let (nonce, written) = bytes.strip_prefix(FIRST)?.split_first_chunk::<NONCE_LEN>()?;
            let mut written = written.to_vec();
            let nonce = Nonce::assume_unique_for_key(*nonce);
            let read = key(&secret)?.open_in_place(nonce, Aad::from(FIRST), &mut written).ok()?;
            let all = All::from_bytes(read);
            read.fill(0);
            all
        });
        if all.is_none() {
            log::warn!("voice: what was kept can't be read, it is to be learnt again");
        }
        all
    }

    /// Nothing is left of it when there is nothing to keep.
    pub fn write(&self, all: &All) -> io::Result<()> {
        if all.is_empty() {
            return self.forget();
        }
        let Some(by) = &self.by else { return Ok(()) };
        let random = SystemRandom::new();
        let secret = match by.reads().filter(|secret| key(secret).is_some()) {
            Some(secret) => secret,
            None => {
                let mut secret = [0; 32];
                random.fill(&mut secret).map_err(|_| other("no secret could be made"))?;
                let secret = lettered(&secret);
                if !by.keeps(Some(&secret)) {
                    return Err(other("the system doesn't keep its secret"));
                }
                secret
            }
        };
        let mut nonce = [0; NONCE_LEN];
        random.fill(&mut nonce).map_err(|_| other("no secret could be made"))?;
        let mut bytes = all.to_bytes();
        key(&secret)
            .and_then(|key| {
                key.seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::from(FIRST), &mut bytes).ok()
            })
            .ok_or_else(|| other("it couldn't be written so that nobody reads it"))?;
        let partial = self.file.with_extension("partial");
        let mut file = fs::File::create(&partial)?;
        [FIRST, &nonce, &bytes].iter().try_for_each(|part| file.write_all(part))?;
        file.sync_all()?;
        drop(file);
        fs::rename(partial, &self.file)
    }

    /// Nothing is left of it: neither the secret, without which the file says
    /// nothing wherever a copy of it may be, nor what is in the file.
    pub fn forget(&self) -> io::Result<()> {
        let Some(by) = &self.by else { return Ok(()) };
        let done = by.keeps(None);
        if self.file.exists() {
            let long = fs::metadata(&self.file)?.len();
            let mut file = fs::OpenOptions::new().write(true).open(&self.file)?;
            file.write_all(&vec![0; long as usize])?;
            file.sync_all()?;
            drop(file);
            fs::remove_file(&self.file)?;
        }
        if done { Ok(()) } else { Err(other("the system still keeps its secret")) }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::people::May;
    use std::{
        sync::Mutex,
        time::{Duration, UNIX_EPOCH},
    };

    fn alone(voice: Voice) -> All {
        All { yours: Some(voice), people: People::default() }
    }

    /// Keeps the secret for as long as a test lasts.
    #[derive(Debug, Default)]
    pub(crate) struct Keeper(pub Mutex<Option<String>>);

    impl Keeps for Keeper {
        fn reads(&self) -> Option<String> {
            self.0.lock().expect("not poisoned").clone()
        }
        fn keeps(&self, secret: Option<&str>) -> bool {
            *self.0.lock().expect("not poisoned") = secret.map(String::from);
            true
        }
    }

    /// A voice that is nobody's: `at` is all there is to it.
    pub(crate) fn print(at: usize, heard: f32) -> Print {
        let mut numbers = vec![0.0; NUMBERS];
        numbers[at] = 1.0;
        Print::new(numbers, heard).expect("done")
    }

    #[test]
    fn a_voice_is_read_as_it_was_kept_and_only_with_its_secret() {
        let folder = tempfile::tempdir().expect("a folder");
        let keeper = Arc::new(Keeper::default());
        let kept = Kept::new(folder.path(), Some(keeper.clone()));
        assert!(!kept.is_there() && kept.read().is_none());
        let mut voice = Voice::read(print(3, 15.0));
        voice.was_another();
        let mut people = People::default();
        people.adds(Some("Lina"), May::Ask, print(4, 5.0), UNIX_EPOCH + Duration::from_secs(1 << 30));
        let voice = All { yours: Some(voice), people };
        kept.write(&voice).expect("done");
        assert_eq!(kept.read(), Some(voice.clone()));
        // Written again, nothing in it is the same.
        let before = fs::read(folder.path().join("voices.kept")).expect("done");
        kept.write(&voice).expect("done");
        let after = fs::read(folder.path().join("voices.kept")).expect("done");
        assert!(before.iter().zip(&after).skip(FIRST.len()).filter(|(one, other)| one == other).count() < 40);
        // Nor is what the voice is known by to be found there.
        assert!(!after.windows(4).any(|four| four == 1f32.to_le_bytes()));
        let secret = keeper.reads();
        keeper.keeps(Some(&lettered(&[7; 32])));
        assert_eq!(kept.read(), None);
        keeper.keeps(secret.as_deref());
        assert!(kept.read().is_some());
        let mut changed = after.clone();
        changed[60] ^= 1;
        fs::write(folder.path().join("voices.kept"), changed).expect("done");
        assert_eq!(kept.read(), None);
    }

    #[test]
    fn nothing_is_left_of_a_voice_once_it_is_forgotten() {
        let folder = tempfile::tempdir().expect("a folder");
        let keeper = Arc::new(Keeper::default());
        let kept = Kept::new(folder.path(), Some(keeper.clone()));
        kept.write(&alone(Voice::read(print(3, 15.0)))).expect("done");
        kept.forget().expect("done");
        assert_eq!(keeper.reads(), None);
        assert_eq!(fs::read_dir(folder.path()).expect("done").count(), 0);
        kept.forget().expect("done");
        // A copy for trying never wrote anything.
        let trying = Kept::new(folder.path(), None);
        trying.write(&alone(Voice::read(print(3, 15.0)))).expect("done");
        assert_eq!(fs::read_dir(folder.path()).expect("done").count(), 0);
    }

    #[test]
    fn it_is_known_once_enough_was_said_by_the_same_person() {
        let mut voice = Voice::default();
        assert!(!voice.says(print(1, 1.0)), "too short");
        for turn in 0..8 {
            assert!(!voice.known);
            voice.says(print(1, 3.0));
            // Someone else says a word now and then.
            if turn % 3 == 0 {
                voice.says(print(2, 2.5));
            }
        }
        assert!(!voice.known, "24 seconds");
        voice.says(print(1, 3.0));
        assert!(voice.print().expect("known").like(&print(1, 1.0)) > 0.99);
        assert!((voice.heard() - 27.0).abs() < 0.1);
        assert_eq!(Voice::from_bytes(&voice.to_bytes()), Some(voice));
    }

    #[test]
    fn what_is_known_goes_on_being_learnt_from_what_is_theirs_for_sure() {
        let mut voice = Voice::read(print(1, 15.0));
        assert!(!voice.says(print(2, 5.0)) && !voice.says(print(2, 5.0)));
        assert!(voice.says(print(1, 30.0)) && voice.learns());
        assert!(voice.says(print(1, 30.0)) && !voice.learns());
        assert!(!voice.says(print(1, 30.0)), "it is whole");
    }

    #[test]
    fn it_follows_what_the_user_says_of_it() {
        let mut voice = Voice::read(print(1, 15.0));
        voice.was_them(&print(2, 3.0));
        let known = voice.print().expect("known");
        assert!(known.like(&print(1, 1.0)) > 0.9 && known.like(&print(2, 1.0)) > 0.2);
        for _ in 0..9 {
            voice.was_another();
        }
        assert_eq!(voice.stricter, STRICTEST);
        voice.was_them(&print(1, 3.0));
        assert!(voice.stricter < STRICTEST);
    }
}
