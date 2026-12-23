//! Installing an agent in one click, from the registry of the Agent Client
//! Protocol (see [`super::registry`]), for the user who never opened a
//! terminal.
//!
//! The agents are installed in a folder of the application's own, each in a folder of its id there, a folder for each version
//! in it:
//!
//! ```text
//! agents/
//!   opencode/
//!     installed.json      the version, its program and arguments
//!     2.6.6/opencode
//!   gemini/
//!     installed.json
//!     0.74.1/node_modules/.bin/gemini
//! ```
//!
//! A program built for this computer is downloaded (see [`Https`]) into a
//! file beside the folders,
//! not into memory, as an archive can be larger than a hundred megabytes.
//! Its SHA-256 is checked against the registry's when the registry has one,
//! and the archive refused when it differs. One without a checksum comes
//! over HTTPS from where the registry names, as it would from its maker's
//! installer. The archive, a .zip or a .tar.gz, is unpacked into a folder
//! that isn't the version's yet, refused whole when a name in it would
//! lead out of that folder, its programs kept runnable. Nothing marks it
//! as downloaded from the internet for macOS's Gatekeeper to stop: what
//! the application writes itself carries no quarantine, and an archive's own
//! extended attributes are not unpacked. A package of npm's is installed by
//! the user's npm, run with no shell, when the user has Node.js.
//!
//! Only once the version is whole is its folder given the version's name
//! and `installed.json` written, in one step: a half-done install is
//! never run. The versions before are then removed.
//!
//! Everything here waits: it is called away from the window, and tells how
//! far it is through a callback. The network and the programs run are
//! behind [`Fetch`] and [`Run`], for the tests to give fakes.

use super::{
    AgentKind, Launch, System, process,
    registry::{self, Distribution, Registry},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use std::{
    collections::BTreeMap,
    ffi::OsString,
    fs,
    io::{self, Read as _, Seek as _, Write as _},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

/// The file of an agent's folder that says which version is installed.
const MANIFEST: &str = "installed.json";
/// The largest archive downloaded, in bytes.
const MOST_DOWNLOADED: u64 = 1 << 30;
/// The most an archive unpacks to, in bytes: what is more is not an
/// agent's, and would fill the disk.
const MOST_UNPACKED: u64 = 4 << 30;
/// The most files an archive holds.
const MOST_ENTRIES: usize = 200_000;
/// The largest registry read, in bytes: it is under a hundred kilobytes.
const MOST_REGISTRY: u64 = 16 << 20;
/// How long npm is given to install a package.
const NPM_TIME: Duration = Duration::from_secs(10 * 60);
/// What is said when the user has no npm.
pub const NEEDS_NODE: &str =
    "This agent needs Node.js. Install it from https://nodejs.org, then try again.";

/// How far an install is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    /// So many bytes of the archive are downloaded, of `total` when it is
    /// known.
    Downloading { done: u64, total: Option<u64> },
    /// The archive is checked and unpacked.
    Unpacking,
    /// The agent is put in place, or installed by npm.
    Installing,
}

/// An agent installed here: its program and how it is run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installed {
    /// The version installed, as the registry names it.
    pub version: String,
    pub program: PathBuf,
    /// The arguments it speaks the protocol with.
    pub arguments: Vec<String>,
    /// What it finds in its environment, as the registry asks.
    pub environment: BTreeMap<String, String>,
}

/// What `installed.json` keeps.
#[derive(Debug, Deserialize, Serialize)]
struct Manifest {
    version: String,
    /// The program, from the agent's folder, in parts: the folder of its
    /// version first. Kept so for the folder to be moved whole.
    program: Vec<String>,
    arguments: Vec<String>,
    #[serde(default)]
    environment: BTreeMap<String, String>,
}

/// Downloads a file. Waits until it is whole.
pub trait Fetch {
    /// Writes what is at `url` into `file`, `limit` bytes at most, telling
    /// `progress` how many bytes came, and of how many when it is known.
    /// Why it couldn't, in a sentence for the user.
    fn fetch_into(
        &self,
        url: &str,
        file: &Path,
        limit: u64,
        progress: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<(), String>;
}

/// Runs a program to its end.
pub trait Run {
    /// Runs `launch` with nothing on its input, `time` at most: what it
    /// wrote on its error output when it failed.
    fn run_to_end(&self, launch: &Launch, time: Duration) -> Result<(), String>;
}

/// What an install uses of the computer.
pub struct Tools<'a> {
    pub fetch: &'a dyn Fetch,
    pub run: &'a dyn Run,
    /// Where npm is, looked for when it is needed.
    pub npm: &'a dyn Fn() -> Option<PathBuf>,
}

/// The agent `kind` installed in `root`, when its program is still there.
pub fn installed(kind: AgentKind, root: &Path) -> Option<Installed> {
    let folder = root.join(registry::registry_id(kind));
    let manifest: Manifest = serde_json::from_slice(&fs::read(folder.join(MANIFEST)).ok()?).ok()?;
    if manifest.program.is_empty() || !manifest.program.iter().all(|part| is_name(part)) {
        return None;
    }
    let program = manifest
        .program
        .iter()
        .fold(folder, |path, part| path.join(part));
    program.is_file().then_some(Installed {
        version: manifest.version,
        program,
        arguments: manifest.arguments,
        environment: manifest.environment,
    })
}

/// Removes the agent `kind` installed in `root`, every version of it.
pub fn uninstall(kind: AgentKind, root: &Path) -> Result<(), String> {
    match fs::remove_dir_all(root.join(registry::registry_id(kind))) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => {
            log::warn!("agents: {} couldn't be removed: {error}", kind.name());
            Err(format!("{} couldn't be removed.", kind.name()))
        }
    }
}

/// The registry, fetched with `fetch` through a file in `root`.
pub fn fetch_registry(fetch: &dyn Fetch, root: &Path) -> Result<Registry, String> {
    fs::create_dir_all(root).map_err(|error| unwritable(root, error))?;
    let file = Partial(root.join(".registry.download"));
    fetch.fetch_into(registry::URL, &file.0, MOST_REGISTRY, &mut |_, _| {})?;
    let text = fs::read(&file.0).map_err(|error| unwritable(&file.0, error))?;
    registry::parse(&text)
}

/// Installs the newest version of `kind` the registry has in `root`,
/// downloading with `fetch`, telling `progress` how far it is: what is
/// installed, or why it couldn't be, in a sentence for the user. A version
/// already installed is kept. Waits: not to be called from the window's
/// thread, nor twice at once for one agent.
pub fn install(
    kind: AgentKind,
    root: &Path,
    fetch: &dyn Fetch,
    progress: &mut dyn FnMut(Progress),
) -> Result<Installed, String> {
    let find_npm = || find_npm();
    let tools = Tools {
        fetch,
        run: &System,
        npm: &find_npm,
    };
    install_with(kind, root, &tools, progress)
}

/// [`install`], with `tools`.
pub fn install_with(
    kind: AgentKind,
    root: &Path,
    tools: &Tools,
    progress: &mut dyn FnMut(Progress),
) -> Result<Installed, String> {
    let registry = fetch_registry(tools.fetch, root)?;
    let platform = registry::platform()
        .ok_or_else(|| format!("{} can't be installed on this computer.", kind.name()))?;
    let distribution = registry.distribution(kind, platform)?;
    if let Some(installed) = installed(kind, root)
        && installed.version == distribution.version()
    {
        return Ok(installed);
    }
    install_from(kind, &distribution, root, tools, progress)
}

/// Installs `kind` as `distribution` says, in `root`.
pub fn install_from(
    kind: AgentKind,
    distribution: &Distribution,
    root: &Path,
    tools: &Tools,
    progress: &mut dyn FnMut(Progress),
) -> Result<Installed, String> {
    let id = registry::registry_id(kind);
    let folder = root.join(id);
    let version = distribution.version();
    fs::create_dir_all(&folder).map_err(|error| unwritable(&folder, error))?;
    // Unpacked here, and named as the version once whole.
    let staging = Partial(folder.join(format!(".{version}.partial")));
    remove(&staging.0);
    let (program, arguments, environment) = match distribution {
        Distribution::Binary {
            archive_url,
            cmd,
            args,
            env,
            sha256,
            ..
        } => {
            let archive = Partial(root.join(format!(".{id}-{version}.download")));
            tools.fetch.fetch_into(
                archive_url,
                &archive.0,
                MOST_DOWNLOADED,
                &mut |done, total| progress(Progress::Downloading { done, total }),
            )?;
            progress(Progress::Unpacking);
            if let Some(expected) = sha256 {
                let found = sha256_of(&archive.0).map_err(|error| unwritable(&archive.0, error))?;
                if &found != expected {
                    log::warn!(
                        "agents: {id} {version} from {archive_url} has the SHA-256 {found}, not {expected}"
                    );
                    return Err(format!(
                        "The download of {} isn't the one the list of agents names, so it wasn't installed.",
                        kind.name()
                    ));
                }
            }
            unpack(&archive.0, &staging.0)?;
            let program = join(&staging.0, cmd);
            if !program.is_file() {
                return Err(format!(
                    "The download of {} doesn't hold its program.",
                    kind.name()
                ));
            }
            runnable(&program).map_err(|error| unwritable(&program, error))?;
            progress(Progress::Installing);
            (cmd.clone(), args.clone(), env.clone())
        }
        Distribution::Npm {
            package, args, env, ..
        } => {
            let npm = (tools.npm)().ok_or_else(|| NEEDS_NODE.to_string())?;
            progress(Progress::Installing);
            fs::create_dir_all(&staging.0).map_err(|error| unwritable(&staging.0, error))?;
            let launch = npm_install(&npm, &staging.0, package);
            tools.run.run_to_end(&launch, NPM_TIME).map_err(|error| {
                log::warn!("agents: npm couldn't install {package}: {error}");
                match last_line(&error) {
                    Some(line) => format!("npm couldn't install {}: {line}", kind.name()),
                    None => format!("npm couldn't install {}.", kind.name()),
                }
            })?;
            let program = npm_program(&staging.0, package)
                .ok_or_else(|| format!("npm installed {} without its program.", kind.name()))?;
            (program, args.clone(), env.clone())
        }
    };
    let installed = folder.join(version);
    remove(&installed);
    fs::rename(&staging.0, &installed).map_err(|error| unwritable(&installed, error))?;
    let manifest = Manifest {
        version: version.to_string(),
        program: std::iter::once(version.to_string())
            .chain(program.iter().cloned())
            .collect(),
        arguments,
        environment,
    };
    write_manifest(&folder, &manifest).map_err(|error| unwritable(&folder, error))?;
    // The versions before, and what an install that stopped left. One
    // still running on Windows can't be removed: the next install does.
    if let Ok(entries) = fs::read_dir(&folder) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            if name != *version && name != MANIFEST {
                remove(&entry.path());
            }
        }
    }
    log::info!("agents: {id} {version} installed");
    installed_or_said(kind, root)
}

/// What [`installed`] reads of what was just installed.
fn installed_or_said(kind: AgentKind, root: &Path) -> Result<Installed, String> {
    installed(kind, root).ok_or_else(|| format!("{} couldn't be installed.", kind.name()))
}

/// Writes `manifest` in `folder`, in one step: a reader finds the one
/// before or this one, whole.
fn write_manifest(folder: &Path, manifest: &Manifest) -> io::Result<()> {
    let partial = folder.join(format!("{MANIFEST}.partial"));
    let text = serde_json::to_vec_pretty(manifest).map_err(io::Error::other)?;
    let mut file = fs::File::create(&partial)?;
    file.write_all(&text)?;
    file.sync_all()?;
    drop(file);
    fs::rename(&partial, folder.join(MANIFEST))
}

/// What is said when `path` couldn't be written.
fn unwritable(path: &Path, error: io::Error) -> String {
    log::warn!("agents: {} couldn't be written: {error}", path.display());
    "The agent couldn't be saved on this computer.".to_string()
}

/// A file or folder of an install under way, removed when it is done with,
/// whether it went well or not.
struct Partial(PathBuf);

impl Drop for Partial {
    fn drop(&mut self) {
        remove(&self.0);
    }
}

/// Removes the file or folder at `path`, if there is one.
fn remove(path: &Path) {
    let removed = match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_dir() => fs::remove_dir_all(path),
        Ok(_) => fs::remove_file(path),
        Err(_) => return,
    };
    if let Err(error) = removed {
        log::warn!("agents: {} couldn't be removed: {error}", path.display());
    }
}

/// `folder` with `parts` after it.
fn join(folder: &Path, parts: &[String]) -> PathBuf {
    parts
        .iter()
        .fold(folder.to_path_buf(), |path, part| path.join(part))
}

/// Whether `part` is one part of a path, a file's or a folder's name.
fn is_name(part: &str) -> bool {
    !part.is_empty() && part != "." && part != ".." && !part.contains(['/', '\\', ':'])
}

/// The SHA-256 of the file at `path`, in lower-case hexadecimal.
fn sha256_of(path: &Path) -> io::Result<String> {
    let mut file = fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut chunk = vec![0u8; 64 * 1024];
    loop {
        let read = file.read(&mut chunk)?;
        if read == 0 {
            break;
        }
        hasher.update(&chunk[..read]);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

/// Makes the program at `path` one that runs, whatever the archive said.
fn runnable(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mut permissions = fs::metadata(path)?.permissions();
        permissions.set_mode(permissions.mode() | 0o555);
        fs::set_permissions(path, permissions)?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

/// What is said of an archive that couldn't be unpacked.
const UNREADABLE: &str = "The download couldn't be unpacked.";
/// What is said of an archive with a file that would land elsewhere.
const LEADS_OUT: &str =
    "The download holds a file that would be put outside its folder, so it wasn't installed.";
/// What is said of an archive that unpacks to too much.
const TOO_LARGE: &str = "The download unpacks to more than an agent can be.";

/// Unpacks the archive at `archive`, a .zip or a .tar.gz, into the folder
/// `into`. Refused whole when a name in it would lead out of `into`.
fn unpack(archive: &Path, into: &Path) -> Result<(), String> {
    let mut head = [0u8; 4];
    let read = fs::File::open(archive)
        .and_then(|mut file| file.read(&mut head))
        .map_err(|error| unwritable(archive, error))?;
    fs::create_dir_all(into).map_err(|error| unwritable(into, error))?;
    match &head[..read] {
        [b'P', b'K', 3, 4] => unzip(archive, into),
        [0x1f, 0x8b, ..] => untar(archive, into),
        _ => Err("The download isn't an archive that can be unpacked.".into()),
    }
}

/// What a link in an archive points to, as parts from the archive's
/// folder, when it stays in it: `target` read from the folder of the link
/// at `link`. Only `..` before every other part is taken, for a link to
/// another link not to lead out where the names say it doesn't.
fn link_target(link: &[String], target: &str) -> Option<Vec<String>> {
    if target.starts_with(['/', '\\']) || target.contains(':') {
        return None;
    }
    let mut resolved: Vec<String> = link[..link.len().checked_sub(1)?].to_vec();
    let mut going_up = true;
    for part in target.split(['/', '\\']) {
        match part {
            "" | "." => {}
            ".." if going_up => {
                resolved.pop()?;
            }
            ".." => return None,
            part => {
                going_up = false;
                resolved.push(part.to_string());
            }
        }
    }
    Some(resolved)
}

/// Makes the folders up to the entry at `parts` in `into`, refusing when
/// one of them is a link: an entry written through a link the archive made
/// could land anywhere the link points.
fn folders_for(into: &Path, parts: &[String]) -> Result<PathBuf, String> {
    let mut path = into.to_path_buf();
    for part in &parts[..parts.len().saturating_sub(1)] {
        path.push(part);
        match fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.file_type().is_symlink() => return Err(LEADS_OUT.into()),
            Ok(metadata) if metadata.is_dir() => {}
            Ok(_) => return Err(UNREADABLE.into()),
            Err(_) => fs::create_dir(&path).map_err(|error| unwritable(&path, error))?,
        }
    }
    let entry = into.join(parts.iter().collect::<PathBuf>());
    if fs::symlink_metadata(&entry).is_ok_and(|metadata| metadata.file_type().is_symlink()) {
        return Err(LEADS_OUT.into());
    }
    Ok(entry)
}

/// Unpacks the .zip at `archive` into `into`.
fn unzip(archive: &Path, into: &Path) -> Result<(), String> {
    let unreadable = |error: zip::result::ZipError| {
        log::warn!("agents: the archive couldn't be read: {error}");
        UNREADABLE.to_string()
    };
    let file = fs::File::open(archive).map_err(|error| unwritable(archive, error))?;
    let mut zip = zip::ZipArchive::new(io::BufReader::new(file)).map_err(unreadable)?;
    if zip.len() > MOST_ENTRIES {
        return Err(TOO_LARGE.into());
    }
    let mut left = MOST_UNPACKED;
    for at in 0..zip.len() {
        let mut entry = zip.by_index(at).map_err(unreadable)?;
        let name = entry.name().map_err(unreadable)?.to_string();
        let parts = registry::parts_of(&name).ok_or(LEADS_OUT)?;
        if parts.is_empty() {
            continue;
        }
        let path = folders_for(into, &parts)?;
        if entry.is_dir() {
            fs::create_dir_all(&path).map_err(|error| unwritable(&path, error))?;
            continue;
        }
        if entry.is_symlink() {
            let mut target = String::new();
            (&mut entry)
                .take(4096)
                .read_to_string(&mut target)
                .map_err(|_| UNREADABLE.to_string())?;
            link_target(&parts, &target).ok_or(LEADS_OUT)?;
            make_link(&target, &path)?;
            continue;
        }
        let mut file = fs::File::create(&path).map_err(|error| unwritable(&path, error))?;
        // What an entry says of its size is not trusted: no more is read.
        let written = io::copy(&mut (&mut entry).take(left + 1), &mut file)
            .map_err(|_| UNREADABLE.to_string())?;
        left = left.checked_sub(written).ok_or(TOO_LARGE)?;
        #[cfg(unix)]
        if let Some(mode) = entry.unix_mode() {
            use std::os::unix::fs::PermissionsExt as _;
            fs::set_permissions(&path, fs::Permissions::from_mode(mode & 0o777))
                .map_err(|error| unwritable(&path, error))?;
        }
    }
    Ok(())
}

/// Makes a link at `path` to `target`, which stays in the archive's folder.
#[cfg(unix)]
fn make_link(target: &str, path: &Path) -> Result<(), String> {
    std::os::unix::fs::symlink(target, path).map_err(|error| unwritable(path, error))
}

/// A link in a .zip is not made on Windows, where making one takes a right
/// the user may not have: no agent's archive for Windows holds one.
#[cfg(not(unix))]
fn make_link(_target: &str, _path: &Path) -> Result<(), String> {
    Err(UNREADABLE.into())
}

/// Unpacks the .tar.gz at `archive` into `into`.
fn untar(archive: &Path, into: &Path) -> Result<(), String> {
    let unreadable = |error: io::Error| {
        log::warn!("agents: the archive couldn't be read: {error}");
        UNREADABLE.to_string()
    };
    let file = fs::File::open(archive).map_err(|error| unwritable(archive, error))?;
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(io::BufReader::new(file)));
    let mut left = MOST_UNPACKED;
    for (count, entry) in tar.entries().map_err(unreadable)?.enumerate() {
        if count >= MOST_ENTRIES {
            return Err(TOO_LARGE.into());
        }
        let mut entry = entry.map_err(unreadable)?;
        let name = entry.path_bytes();
        let parts = registry::parts_of(&String::from_utf8_lossy(&name)).ok_or(LEADS_OUT)?;
        if parts.is_empty() {
            continue;
        }
        let kind = entry.header().entry_type();
        match kind {
            tar::EntryType::Symlink | tar::EntryType::Link => {
                let target = entry
                    .link_name_bytes()
                    .map(|target| String::from_utf8_lossy(&target).into_owned())
                    .ok_or(UNREADABLE)?;
                let stays = if kind == tar::EntryType::Link {
                    // A hard link names another entry, from the archive's
                    // folder.
                    registry::parts_of(&target).is_some_and(|parts| !parts.is_empty())
                } else {
                    link_target(&parts, &target).is_some()
                };
                if !stays {
                    return Err(LEADS_OUT.into());
                }
            }
            tar::EntryType::Regular | tar::EntryType::Continuous => {
                left = left.checked_sub(entry.size()).ok_or(TOO_LARGE)?;
            }
            tar::EntryType::Directory => {}
            // Devices, pipes and the like are no agent's.
            _ => continue,
        }
        folders_for(into, &parts)?;
        // The archive's own checks too: it refuses what would land outside.
        if !entry.unpack_in(into).map_err(unreadable)? {
            return Err(LEADS_OUT.into());
        }
    }
    Ok(())
}

/// How npm at `npm` installs `package` in the folder `prefix`, for that
/// folder alone: the user's other programs never see it.
fn npm_install(npm: &Path, prefix: &Path, package: &str) -> Launch {
    let arguments: Vec<OsString> = vec![
        "install".into(),
        "--prefix".into(),
        prefix.into(),
        "--no-global".into(),
        "--no-audit".into(),
        "--no-fund".into(),
        "--loglevel=error".into(),
        package.into(),
    ];
    Launch {
        program: npm.to_path_buf(),
        arguments,
        environment: Vec::new(),
        folder: prefix.to_path_buf(),
    }
}

/// The name of the package `spec` names with its version:
/// `@google/gemini-cli` of `@google/gemini-cli@0.74.1`.
fn package_name(spec: &str) -> &str {
    let after_scope = usize::from(spec.starts_with('@'));
    match spec[after_scope..].find('@') {
        Some(at) => &spec[..after_scope + at],
        None => spec,
    }
}

/// The program npm installed for `package` in `prefix`, from `prefix`, in
/// parts: the one its `package.json` names in `bin`, the only one or the
/// one of the package's name, as `npx` would run.
fn npm_program(prefix: &Path, package: &str) -> Option<Vec<String>> {
    let name = package_name(package);
    let mut path = prefix.join("node_modules");
    for part in name.split('/') {
        if !is_name(part) {
            return None;
        }
        path.push(part);
    }
    let manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(path.join("package.json")).ok()?).ok()?;
    let unscoped = name.rsplit('/').next().unwrap_or(name);
    let bin = match &manifest["bin"] {
        serde_json::Value::String(_) => unscoped.to_string(),
        serde_json::Value::Object(bins) if bins.len() == 1 => bins.keys().next()?.clone(),
        serde_json::Value::Object(bins) => {
            bins.contains_key(unscoped).then(|| unscoped.to_string())?
        }
        _ => return None,
    };
    if !is_name(&bin) {
        return None;
    }
    let file = if cfg!(windows) {
        format!("{bin}.cmd")
    } else {
        bin
    };
    let program = vec!["node_modules".to_string(), ".bin".to_string(), file];
    join(prefix, &program).is_file().then_some(program)
}

/// The last line of `text` that says something.
fn last_line(text: &str) -> Option<&str> {
    text.lines().map(str::trim).rfind(|line| !line.is_empty())
}

/// Where the user's npm is: on the `PATH` of their shell, or where Node.js
/// installs it. Waits for the shell's `PATH`, asked for again as Node.js may
/// just have been installed: not to be called from the window's thread.
pub fn find_npm() -> Option<PathBuf> {
    let _ = crate::user_path::path_again();
    let mut also = Vec::new();
    if let Some(home) = process::home() {
        also.push(home.join(".volta").join("bin"));
    }
    if cfg!(windows) {
        if let Some(files) = std::env::var_os("ProgramFiles") {
            also.push(PathBuf::from(files).join("nodejs"));
        }
        process::find_program(&["npm.cmd", "npm.exe"], &also)
    } else {
        process::find_program(&["npm"], &also)
    }
}

/// The most of what a program wrote on its error output that is kept, in
/// bytes.
const ERRORS_KEPT: usize = 8192;

impl Run for System {
    fn run_to_end(&self, launch: &Launch, time: Duration) -> Result<(), String> {
        let mut command = Command::new(&launch.program);
        command
            .args(&launch.arguments)
            .current_dir(&launch.folder)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        // npm is a script that `node` runs, and runs it again.
        crate::user_path::give(&mut command, &crate::user_path::path());
        // It doesn't look for the system's.
        if let Some(proxy) = crate::proxy::address() {
            command.env("HTTPS_PROXY", proxy);
        }
        for (name, value) in &launch.environment {
            command.env(name, value);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt as _;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = command.spawn().map_err(|error| error.to_string())?;
        let written = Arc::new(Mutex::new(Vec::new()));
        let reading = child.stderr.take().map(|mut errors| {
            let written = written.clone();
            std::thread::spawn(move || {
                let mut chunk = [0u8; 1024];
                while let Ok(read) = errors.read(&mut chunk) {
                    if read == 0 {
                        break;
                    }
                    let mut written = written.lock().unwrap_or_else(|e| e.into_inner());
                    written.extend_from_slice(&chunk[..read]);
                    let over = written.len().saturating_sub(ERRORS_KEPT);
                    written.drain(..over);
                }
            })
        });
        let deadline = Instant::now() + time;
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break Ok(status),
                Ok(None) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(100));
                }
                Ok(None) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    break Err("it took too long".to_string());
                }
                Err(error) => break Err(error.to_string()),
            }
        };
        if let Some(reading) = reading {
            let _ = reading.join();
        }
        let status = status?;
        if status.success() {
            return Ok(());
        }
        let written = written.lock().unwrap_or_else(|e| e.into_inner());
        let errors = String::from_utf8_lossy(&written).trim().to_string();
        Err(if errors.is_empty() {
            format!("it ended with {status}")
        } else {
            errors
        })
    }
}

/// Downloads over HTTPS, and over nothing else.
pub struct Https;

impl Fetch for Https {
    fn fetch_into(
        &self,
        url: &str,
        file: &Path,
        limit: u64,
        progress: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<(), String> {
        // What another download left there is of no use.
        let _ = fs::remove_file(file);
        bring(&https(crate::proxy::address()), url, file, limit, progress)
    }
}

impl Https {
    /// Like [`Fetch::fetch_into`], but goes on with what `file` holds of an
    /// earlier download, for one that is long not to start over. What it is
    /// worth is to be checked once it is whole.
    pub fn go_on_into(
        &self,
        url: &str,
        file: &Path,
        limit: u64,
        progress: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<(), String> {
        bring(&https(crate::proxy::address()), url, file, limit, progress)
    }
}

/// What downloads, through `proxy` when there is one.
fn https(proxy: Option<String>) -> ureq::Agent {
    let agent = ureq::AgentBuilder::new()
        .https_only(true)
        .timeout_connect(Duration::from_secs(20))
        .timeout_read(Duration::from_secs(60));
    // One of another kind isn't one it can go through.
    match proxy.filter(|proxy| !proxy.starts_with("socks")).map(ureq::Proxy::new) {
        Some(Ok(proxy)) => agent.proxy(proxy),
        Some(Err(error)) => {
            log::warn!("agents: the proxy can't be used: {error}");
            agent
        }
        None => agent,
    }
    .build()
}

const UNFINISHED: &str = "The download didn't finish. Check your connection.";
const TOO_LONG: &str = "The download is larger than it can be.";
/// How many times in a row a download that was cut is asked for again without
/// anything more coming.
const ASKED_AGAIN: u32 = 4;

/// Brings what is at `url` after what `file` holds of it. A connection that
/// is cut is made again, from where it stopped.
fn bring(
    agent: &ureq::Agent,
    url: &str,
    file: &Path,
    limit: u64,
    progress: &mut dyn FnMut(u64, Option<u64>),
) -> Result<(), String> {
    let mut into = fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(file)
        .map_err(|error| unwritable(file, error))?;
    let mut done = into
        .seek(io::SeekFrom::End(0))
        .map_err(|error| unwritable(file, error))?;
    let mut asked = 0;
    loop {
        let before = done;
        let mut more = More {
            agent,
            url,
            file,
            limit,
        };
        match more.bring(&mut into, &mut done, progress) {
            Ok(()) => return into.flush().map_err(|error| unwritable(file, error)),
            Err(Some(why)) => return Err(why),
            Err(None) => {}
        }
        asked = if done > before { 1 } else { asked + 1 };
        // Nothing ever came: it isn't reached at all.
        if done == 0 || asked > ASKED_AGAIN {
            return Err(UNFINISHED.into());
        }
        std::thread::sleep(Duration::from_secs(asked.into()));
    }
}

/// What is left of a download.
struct More<'a> {
    agent: &'a ureq::Agent,
    url: &'a str,
    file: &'a Path,
    limit: u64,
}

impl More<'_> {
    /// Brings it to its end. An error without a reason is a connection that
    /// was cut.
    fn bring(
        &mut self,
        into: &mut fs::File,
        done: &mut u64,
        progress: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<(), Option<String>> {
        let (url, file, limit) = (self.url, self.file, self.limit);
        let mut asked = self.agent.get(url);
        if *done > 0 {
            asked = asked.set("Range", &format!("bytes={done}-"));
        }
        let response = match asked.call() {
            Ok(response) => response,
            // Nothing is left to bring.
            Err(ureq::Error::Status(416, _)) if *done > 0 => return Ok(()),
            Err(error) => {
                log::warn!("agents: {url} couldn't be fetched: {error}");
                return Err(match error {
                    ureq::Error::Status(status, _) => Some(format!(
                        "The download failed: the server answered {status}."
                    )),
                    ureq::Error::Transport(_) => None,
                });
            }
        };
        // It gives it all again.
        if *done > 0 && response.status() != 206 {
            into.set_len(0)
                .and_then(|()| into.seek(io::SeekFrom::Start(0)))
                .map_err(|error| unwritable(file, error))?;
            *done = 0;
        }
        let total: Option<u64> = response
            .header("Content-Length")
            .and_then(|length| length.parse().ok())
            .map(|left: u64| *done + left);
        if total.is_some_and(|total| total > limit) {
            return Err(Some(TOO_LONG.into()));
        }
        let mut from = response.into_reader();
        let mut chunk = vec![0u8; 128 * 1024];
        loop {
            let read = from.read(&mut chunk).map_err(|error| {
                log::warn!("agents: {url} stopped: {error}");
                None
            })?;
            if read == 0 {
                break;
            }
            *done += read as u64;
            if *done > limit {
                return Err(Some(TOO_LONG.into()));
            }
            into.write_all(&chunk[..read])
                .map_err(|error| unwritable(file, error))?;
            progress(*done, total);
        }
        if total.is_some_and(|total| total != *done) {
            return Err(None);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
