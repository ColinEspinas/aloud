//! Keeping it up to date. The newest release is looked for a few times a day,
//! and what it has for this system fetched and got ready. The next start puts it
//! in the place of this version: one that comes by itself once nothing has gone
//! on for a while, or that the user asks for.
//!
//! Only what the key built in here signed is followed, wherever it came from.
//! Files are fetched as anyone would from GitHub: it is told nothing of the user.

use agents::install::{Fetch as _, Https};
use speech::Language;
use std::{
    ffi::OsString,
    fs::{self, File, TryLockError},
    path::{Path, PathBuf},
    sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    thread,
    time::{Duration, Instant},
};
use updater::{
    AFTER_QUIT, Install, NotUpdatable, Package, Platform, QUIT_WAIT, Release, Updates, Version,
};

/// Where the files of the newest release are.
const RELEASES: &str = "https://github.com/ColinEspinas/aloud/releases/latest/download";
/// What a release says of itself, and the signature of it.
const MANIFEST: &str = "aloud-release.json";
const SIGNATURE: &str = "aloud-release.json.sig";
/// The most a manifest or its signature can be.
const SMALL: u64 = 64 * 1024;
/// Names a folder that has a release in it, to try an update from there.
const UPDATE_FROM: &str = "ALOUD_UPDATE_FROM";

/// The public half of the key that releases are signed with.
const RELEASE_KEY: [u8; 32] = [
    0x22, 0xb8, 0x33, 0x56, 0x00, 0x7e, 0x12, 0x4a, 0x84, 0x15, 0x6f, 0x46, 0x7b, 0xc4, 0x2b, 0xa9,
    0x6b, 0xde, 0xd9, 0x3f, 0x35, 0x2a, 0x29, 0x17, 0xa5, 0x42, 0x09, 0x6a, 0x97, 0x8e, 0x6c, 0xe2,
];

/// How long after its start it first looks: it has better to do before.
const FIRST: Duration = Duration::from_secs(30);
/// How long it goes without looking again.
const EVERY: Duration = Duration::from_secs(6 * 60 * 60);
/// How long the programs of the one that quit may still hold its files.
const HELD: Duration = Duration::from_secs(10);
/// How long nothing has to have gone on for it to start again by itself.
pub const QUIET: Duration = Duration::from_secs(10 * 60);

/// How it is with the newest version.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Status {
    /// It hasn't looked yet.
    #[default]
    NotLooked,
    /// This one can't be updated where it is.
    Cannot(NotUpdatable),
    Looking,
    /// This is the newest.
    Newest,
    Unreachable,
    /// What was found isn't signed by who makes it.
    Untrusted,
    /// It is fetched, a hundredth after the other.
    Coming(Version, u64),
    /// It is there for the next start.
    Ready(Version),
    Failed(Version),
}

impl Status {
    /// What the user reads of it, updates being `on` or not.
    pub fn says(&self, on: bool, l: Language) -> String {
        match self {
            Self::Cannot(why) => match why {
                NotUpdatable::NoReleases => l.pick(
                    "There are no updates for this system yet.",
                    "Pas encore de mises à jour pour ce système.",
                ),
                NotUpdatable::BuiltHere => l.pick(
                    "Built on this computer: it doesn't update itself.",
                    "Compilé sur cet ordinateur : il ne se met pas à jour.",
                ),
                NotUpdatable::NotInstalled => l.pick(
                    "Move Aloud to the Applications folder for it to be updated.",
                    "Placez Aloud dans le dossier Applications pour qu'il se mette à jour.",
                ),
                NotUpdatable::ReadOnly => l.pick(
                    "The folder it is in can't be written to.",
                    "Le dossier où il se trouve n'est pas modifiable.",
                ),
                NotUpdatable::Managed => l.pick(
                    "It is updated by what installed it.",
                    "Il est mis à jour par ce qui l'a installé.",
                ),
                NotUpdatable::Trying => {
                    l.pick("A copy for trying isn't updated.", "Une copie d'essai n'est pas mise à jour.")
                }
            }
            .into(),
            Self::NotLooked if on => l
                .pick("It looks for a new version a few times a day.", "Une nouvelle version est cherchée plusieurs fois par jour.")
                .into(),
            Self::NotLooked => l.pick("New versions aren't looked for.", "Les nouvelles versions ne sont pas cherchées.").into(),
            Self::Looking => l.pick("Looking for a new version.", "Recherche d'une nouvelle version.").into(),
            Self::Newest => l.pick("This is the newest version.", "C'est la dernière version.").into(),
            Self::Unreachable => l
                .pick("GitHub couldn't be reached. It tries again later.", "GitHub est injoignable. Nouvel essai plus tard.")
                .into(),
            Self::Untrusted => l
                .pick(
                    "What was found isn't signed by Aloud's maker: it was left alone.",
                    "Ce qui a été trouvé n'est pas signé par l'auteur d'Aloud : rien n'a été installé.",
                )
                .into(),
            Self::Coming(version, part) => match l {
                Language::English => format!("Version {version} is coming: {part}%."),
                Language::French => format!("La version {version} arrive : {part} %."),
            },
            Self::Ready(version) => match (l, on) {
                (Language::English, true) => format!("Version {version} is ready. It comes once you're away."),
                (Language::French, true) => format!("La version {version} est prête. Elle s'installera en votre absence."),
                (Language::English, false) => format!("Version {version} is ready."),
                (Language::French, false) => format!("La version {version} est prête."),
            },
            Self::Failed(version) => match l {
                Language::English => format!("Version {version} couldn't be installed."),
                Language::French => format!("La version {version} n'a pas pu être installée."),
            },
        }
    }

    /// Whether the user may have it look now.
    pub fn may_look(&self) -> bool {
        !matches!(self, Self::Cannot(_) | Self::Looking | Self::Coming(..) | Self::Ready(_))
    }
}

/// The page that tells what is new: in the version that is ready, or in the one
/// that runs.
pub fn notes(is: &Status) -> String {
    let version = if let Status::Ready(version) = is { *version } else { Version::current() };
    format!("https://github.com/ColinEspinas/aloud/releases/tag/v{version}")
}

/// Holds the `lock` of the application, once the one this takes the place of has
/// let go of it.
pub fn holds(lock: File) -> Result<File, TryLockError> {
    let until = Instant::now() + if std::env::var_os(AFTER_QUIT).is_some() { QUIT_WAIT } else { Duration::ZERO };
    loop {
        match lock.try_lock() {
            Ok(()) => return Ok(lock),
            Err(error) if Instant::now() >= until => return Err(error),
            Err(_) => thread::sleep(Duration::from_millis(50)),
        }
    }
}

/// What it takes to update it, as its start found it.
#[derive(Clone, Debug)]
pub struct Kept {
    updates: Updates,
    install: Result<Install, NotUpdatable>,
    /// The version this one has just taken the place of.
    pub before: Option<Version>,
}

/// Puts the version that is ready in the place of this one, and starts it: this
/// one is to end when there is nothing given. For the start of the application,
/// once no other runs. A copy that is `trying` is left as it is.
pub fn begins(folder: &Path, trying: bool) -> Option<Kept> {
    let kept = Kept::of(folder, trying);
    let running = Version::current();
    if let Ok(install) = &kept.install
        && kept.updates.install(install, running, HELD).is_some()
    {
        install.made_known();
        match install.start() {
            Ok(()) => return None,
            // The files are the new version's: it is the next one that starts.
            Err(error) => log::error!("updates: the new version couldn't be started: {error}"),
        }
    }
    let before = kept.updates.before().filter(|before| *before < running);
    if let Some(before) = before {
        log::info!("updates: it was version {before}");
    }
    kept.updates.sweep(running);
    Some(Kept { before, ..kept })
}

impl Kept {
    pub fn of(folder: &Path, trying: bool) -> Self {
        let install = if trying && elsewhere().is_none() { Err(NotUpdatable::Trying) } else { Install::here() };
        Self { updates: Updates::new(folder.join("updates")), install, before: None }
    }

    /// Looks for new versions from now on, by itself when `on`, and has `tells`
    /// told how it is. How it is now, and what is asked of it: nothing when it
    /// can't be updated.
    pub fn looks(self, on: bool, tells: impl Fn(Status) + Send + 'static) -> (Status, Option<Updating>) {
        let install = match self.install {
            Ok(install) => install,
            Err(why) => return (Status::Cannot(why), None),
        };
        let running = Version::current();
        let status = match (self.updates.ready(running), self.updates.failed()) {
            (Some(ready), _) => Status::Ready(ready),
            (None, Some((failed, _))) if failed > running => Status::Failed(failed),
            _ => Status::NotLooked,
        };
        let from = elsewhere().map_or(Source::GitHub, Source::Folder);
        let looks = Looks { updates: self.updates, from, on, status: status.clone(), tells: Box::new(tells) };
        let (asks, asked) = channel();
        let started = thread::Builder::new().name("updates".into()).spawn(move || looks.runs(&install, &asked));
        match started {
            Ok(_) => (status, Some(Updating(asks))),
            Err(error) => {
                log::warn!("updates: they can't be looked for: {error}");
                (status, None)
            }
        }
    }
}

fn elsewhere() -> Option<PathBuf> {
    std::env::var_os(UPDATE_FROM).filter(|folder| !folder.is_empty()).map(PathBuf::from)
}

enum Ask {
    Look,
    On(bool),
}

/// What looks for new versions, while it is kept.
pub struct Updating(Sender<Ask>);

impl Updating {
    pub fn look(&self) {
        let _ = self.0.send(Ask::Look);
    }

    pub fn is_on(&self, on: bool) {
        let _ = self.0.send(Ask::On(on));
    }
}

/// Where a release is fetched from.
enum Source {
    GitHub,
    /// For trying: its files are all there.
    Folder(PathBuf),
}

impl Source {
    /// Brings what is at `url` into `file`, after what is there of it when it
    /// `goes_on`.
    fn brings(&self, url: &str, file: &Path, limit: u64, goes_on: bool, comes: &mut dyn FnMut(u64)) -> Result<(), String> {
        match self {
            Self::GitHub if goes_on => Https.go_on_into(url, file, limit, &mut |done, _| comes(done)),
            Self::GitHub => Https.fetch_into(url, file, limit, &mut |done, _| comes(done)),
            Self::Folder(folder) => {
                let name = url.rsplit('/').next().unwrap_or_default();
                fs::copy(folder.join(name), file).map(comes).map_err(|error| error.to_string())
            }
        }
    }
}

struct Looks {
    updates: Updates,
    from: Source,
    on: bool,
    status: Status,
    tells: Box<dyn Fn(Status) + Send>,
}

impl Looks {
    fn runs(mut self, install: &Install, asked: &Receiver<Ask>) {
        let mut next = FIRST;
        loop {
            let looks = match asked.recv_timeout(next) {
                Ok(Ask::Look) => true,
                Ok(Ask::On(on)) => !std::mem::replace(&mut self.on, on) && on,
                Err(RecvTimeoutError::Timeout) => {
                    // What the last update set aside was still in use then.
                    install.tidy();
                    next = EVERY;
                    self.on
                }
                Err(RecvTimeoutError::Disconnected) => break,
            };
            if looks && self.status.may_look() {
                self.is(Status::Looking);
                let found = self.looks();
                self.is(found);
            }
        }
    }

    fn is(&mut self, status: Status) {
        if self.status != status {
            self.status = status.clone();
            (self.tells)(status);
        }
    }

    /// Looks once, and gets what is newer ready.
    fn looks(&mut self) -> Status {
        let release = match self.newest() {
            Ok(release) => release,
            Err(status) => return status,
        };
        let (version, running) = (release.version, Version::current());
        if version <= running {
            return Status::Newest;
        }
        // It isn't fetched again for nothing.
        if self.updates.failed().is_some_and(|(failed, _)| failed == version) {
            return Status::Failed(version);
        }
        let Some(package) = Platform::here().and_then(|platform| release.package_for(platform)) else {
            log::info!("updates: version {version} has nothing for this system");
            return Status::Newest;
        };
        self.gets(version, package)
    }

    /// What the newest release says of itself.
    fn newest(&self) -> Result<Release, Status> {
        let brings = |name: &str| {
            let file = self.updates.archive(Version::current())?.with_file_name(name);
            let brought = self.from.brings(&format!("{RELEASES}/{name}"), &file, SMALL, false, &mut |_| {});
            let read = brought.map_err(std::io::Error::other).and_then(|()| fs::read(&file));
            let _ = fs::remove_file(&file);
            read
        };
        let unreachable = |error: std::io::Error| {
            log::info!("updates: the newest release wasn't reached: {error}");
            Status::Unreachable
        };
        let (manifest, signature) = (brings(MANIFEST).map_err(unreachable)?, brings(SIGNATURE).map_err(unreachable)?);
        Release::read(&manifest, &signature, &RELEASE_KEY).map_err(|refused| {
            log::warn!("updates: the newest release isn't followed: {refused}");
            Status::Untrusted
        })
    }

    /// Fetches `version` and gets it ready.
    fn gets(&mut self, version: Version, package: &Package) -> Status {
        let file = match self.updates.archive(version) {
            Ok(file) => file,
            Err(error) => {
                log::warn!("updates: version {version} can't be kept: {error}");
                return Status::Failed(version);
            }
        };
        log::info!("updates: version {version} is fetched, {} MB", package.size / 1_000_000);
        self.is(Status::Coming(version, 0));
        let (tells, size, mut told) = (&self.tells, package.size.max(1), 0);
        let brought = self.from.brings(&package.url, &file, package.size, true, &mut |done| {
            let part = (done.saturating_mul(100) / size).min(99);
            if part > told {
                told = part;
                tells(Status::Coming(version, part));
            }
        });
        if let Err(error) = brought {
            log::info!("updates: version {version} didn't come whole: {error}");
            return Status::Unreachable;
        }
        match self.updates.unpack(version, &package.digest) {
            Ok(()) => {
                log::info!("updates: version {version} is ready");
                Status::Ready(version)
            }
            Err(why) => {
                log::warn!("updates: version {version} couldn't be got ready: {why}");
                Status::Failed(version)
            }
        }
    }
}

/// How the application was, for it to be the same once it has started again.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Was {
    /// The conversation it was in, by the id the agent gave it.
    pub session: Option<String>,
    /// Whether the microphone is off. The settings say it otherwise.
    pub muted: Option<bool>,
    /// The pill is put away.
    pub away: bool,
}

impl Was {
    /// What it is started again with, after having been with `arguments`.
    pub fn told(&self, arguments: impl Iterator<Item = OsString>) -> Vec<OsString> {
        let mut told = Vec::new();
        let mut arguments = arguments;
        while let Some(argument) = arguments.next() {
            match argument.to_str() {
                Some("--resume") => drop(arguments.next()),
                Some("--muted" | "--listening" | "--away") => {}
                _ => told.push(argument),
            }
        }
        if let Some(session) = &self.session {
            told.extend(["--resume".into(), session.into()]);
        }
        told.extend(self.muted.map(|muted| if muted { "--muted".into() } else { "--listening".into() }));
        told.extend(self.away.then(|| "--away".into()));
        told
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[test]
    fn it_starts_again_as_it_was() {
        let told = |was: &Was, before: &[&str]| -> Vec<String> {
            let before = before.iter().map(OsString::from);
            was.told(before).into_iter().map(|one| one.into_string().expect("words")).collect()
        };
        let was = Was { session: Some("s2".into()), muted: Some(true), away: false };
        assert_eq!(told(&was, &[]), ["--resume", "s2", "--muted"]);
        let heard = Was { muted: Some(false), away: true, ..Was::default() };
        assert_eq!(told(&heard, &["--muted"]), ["--listening", "--away"]);
        // What it was the time before isn't what it is.
        let before = ["--profile", "try", "--resume", "s1", "--away", "--muted", "--silent"];
        assert_eq!(told(&was, &before), ["--profile", "try", "--silent", "--resume", "s2", "--muted"]);
        assert_eq!(told(&Was::default(), &before), ["--profile", "try", "--silent"]);
    }

    fn looks(from: &Path, kept: &Path) -> (Looks, Arc<Mutex<Vec<Status>>>) {
        let said = Arc::new(Mutex::new(Vec::new()));
        let told = said.clone();
        let tells = Box::new(move |status| told.lock().expect("told").push(status));
        let updates = Updates::new(kept.join("updates"));
        (Looks { updates, from: Source::Folder(from.into()), on: true, status: Status::NotLooked, tells }, said)
    }

    #[test]
    fn what_isn_t_there_or_isn_t_signed_is_left_alone() {
        let folder = tempfile::tempdir().expect("a folder");
        let (from, kept) = (folder.path().join("from"), folder.path().join("kept"));
        fs::create_dir_all(&from).expect("made");
        let (mut looks, said) = looks(&from, &kept);
        assert_eq!(looks.looks(), Status::Unreachable);
        fs::write(from.join(MANIFEST), r#"{"version": "99.0.0"}"#).expect("written");
        assert_eq!(looks.looks(), Status::Unreachable);
        fs::write(from.join(SIGNATURE), [7; 64]).expect("written");
        assert_eq!(looks.looks(), Status::Untrusted);
        assert!(said.lock().expect("told").is_empty());
        // Nothing of it is left.
        assert_eq!(fs::read_dir(kept.join("updates")).expect("there").count(), 0);
    }

    #[test]
    fn every_state_says_something_of_its_own() {
        let version = Version::current();
        let all = [
            Status::NotLooked,
            Status::Cannot(NotUpdatable::Trying),
            Status::Looking,
            Status::Newest,
            Status::Unreachable,
            Status::Untrusted,
            Status::Coming(version, 42),
            Status::Ready(version),
            Status::Failed(version),
        ];
        for language in [Language::English, Language::French] {
            let mut said: Vec<_> = all.iter().map(|status| status.says(true, language)).collect();
            said.sort();
            said.dedup();
            assert_eq!(said.len(), all.len());
        }
        assert!(Status::Coming(version, 42).says(true, Language::French).contains("42"));
        let next = Version::read("99.0.0").expect("a version");
        assert!(notes(&Status::Ready(next)).ends_with("/v99.0.0") && !notes(&Status::Newest).ends_with("/v99.0.0"));
        assert!(!Status::Ready(version).may_look() && Status::Failed(version).may_look());
    }
}
