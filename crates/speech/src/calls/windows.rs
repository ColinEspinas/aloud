//! Who uses the sound, as Windows tells it of each program: its sessions.

use super::{News, Use};
use std::{collections::HashMap, sync::mpsc::Sender};
use windows::{
    Win32::{
        Foundation::{CloseHandle, PROPERTYKEY},
        Media::Audio::{
            AudioSessionDisconnectReason, AudioSessionState, AudioSessionStateActive,
            DEVICE_STATE, DEVICE_STATE_ACTIVE, EDataFlow, ERole, IAudioSessionControl,
            IAudioSessionControl2, IAudioSessionEvents, IAudioSessionEvents_Impl,
            IAudioSessionManager2, IAudioSessionNotification, IAudioSessionNotification_Impl,
            IMMDevice, IMMDeviceEnumerator, IMMNotificationClient, IMMNotificationClient_Impl,
            MMDeviceEnumerator, eCapture, eRender,
        },
        System::{
            Com::{
                CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
            },
            Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
                TH32CS_SNAPPROCESS,
            },
            Threading::{
                OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
                QueryFullProcessImageNameW,
            },
        },
    },
    core::{BOOL, GUID, Interface, PCWSTR, PWSTR, Ref, Result, implement},
};

/// The sessions of the microphones, followed, and what is told of them.
pub(super) struct System {
    news: Sender<News>,
    /// Whose sessions are followed: the microphones'.
    flow: EDataFlow,
    devices: IMMDeviceEnumerator,
    plugged: IMMNotificationClient,
    created: IAudioSessionNotification,
    followed: HashMap<String, IAudioSessionManager2>,
    sessions: HashMap<String, (IAudioSessionControl2, IAudioSessionEvents)>,
}

/// Who uses the sound of a device: a session's process, and whether it runs.
type Session = (u32, bool);

impl System {
    pub fn new(news: Sender<News>) -> Option<Self> {
        Self::of(eCapture, news)
            .map_err(|error| log::warn!("calls: {error}"))
            .ok()
    }

    fn of(flow: EDataFlow, news: Sender<News>) -> Result<Self> {
        // SAFETY: plain calls of the system's interfaces. What is registered
        // is let go of when this is.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let devices: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let plugged: IMMNotificationClient = Plugged(news.clone()).into();
            devices.RegisterEndpointNotificationCallback(&plugged)?;
            Ok(Self {
                created: Created(news.clone()).into(),
                news,
                flow,
                devices,
                plugged,
                followed: HashMap::new(),
                sessions: HashMap::new(),
            })
        }
    }

    /// Every program that uses the sound, but this one.
    pub fn uses(&mut self) -> Vec<Use> {
        let own = std::process::id();
        let mut uses: Vec<Use> = Vec::new();
        let hear = told(self.follow());
        for (process, _) in hear.into_iter().filter(|(it, runs)| *runs && *it != own) {
            let program = program(process);
            if !uses.iter().any(|it| it.program == program) {
                uses.push(Use {
                    program,
                    hears: true,
                    plays: None,
                });
            }
        }
        if uses.is_empty() {
            return uses;
        }
        for process in told(playing(&self.devices)) {
            let program = program(process);
            match uses.iter_mut().find(|it| it.program == program) {
                Some(it) => it.plays = Some(process),
                None if process == own => {}
                None => uses.push(Use {
                    program,
                    hears: false,
                    plays: Some(process),
                }),
            }
        }
        uses
    }

    /// The sessions of the microphones, each followed from now on.
    fn follow(&mut self) -> Result<Vec<Session>> {
        let mut there = Vec::new();
        for device in active(&self.devices, self.flow)? {
            // SAFETY: plain calls of the system's interfaces.
            let id = unsafe { text(device.GetId()?) };
            if !self.followed.contains_key(&id) {
                // SAFETY: the same.
                unsafe {
                    let manager: IAudioSessionManager2 = device.Activate(CLSCTX_ALL, None)?;
                    manager.RegisterSessionNotification(&self.created)?;
                    self.followed.insert(id.clone(), manager);
                }
            }
            there.push(id);
        }
        self.followed.retain(|id, manager| {
            let kept = there.contains(id);
            if !kept {
                // SAFETY: it was registered above.
                let _ = unsafe { manager.UnregisterSessionNotification(&self.created) };
            }
            kept
        });
        let (mut all, mut listed) = (Vec::new(), Vec::new());
        for manager in self.followed.values() {
            for session in sessions(manager)? {
                // One that ends meanwhile takes none of the others with it.
                // SAFETY: plain calls of the system's interfaces.
                let Ok(id) = (unsafe { session.GetSessionInstanceIdentifier() }) else { continue };
                // SAFETY: the system's own text, given once.
                let id = unsafe { text(id) };
                if !self.sessions.contains_key(&id) {
                    let changes: IAudioSessionEvents = Changes(self.news.clone()).into();
                    // Before its state is read: none of its changes is missed.
                    // SAFETY: it is let go of below, or with this.
                    unsafe { session.RegisterAudioSessionNotification(&changes)? };
                    self.sessions.insert(id.clone(), (session.clone(), changes));
                }
                all.extend(state(&session).ok());
                listed.push(id);
            }
        }
        self.sessions.retain(|id, (session, changes)| {
            let kept = listed.contains(id);
            if !kept {
                // SAFETY: it was registered above.
                let _ = unsafe { session.UnregisterAudioSessionNotification(&*changes) };
            }
            kept
        });
        Ok(all)
    }
}

impl Drop for System {
    fn drop(&mut self) {
        // SAFETY: each was registered here.
        unsafe {
            let _ = self.devices.UnregisterEndpointNotificationCallback(&self.plugged);
            for manager in self.followed.values() {
                let _ = manager.UnregisterSessionNotification(&self.created);
            }
            for (session, changes) in self.sessions.values() {
                let _ = session.UnregisterAudioSessionNotification(changes);
            }
        }
    }
}

/// What was found, or nothing when it couldn't be looked for.
fn told<T>(found: Result<Vec<T>>) -> Vec<T> {
    found.unwrap_or_else(|error| {
        log::debug!("calls: {error}");
        Vec::new()
    })
}

fn active(devices: &IMMDeviceEnumerator, flow: EDataFlow) -> Result<Vec<IMMDevice>> {
    // SAFETY: plain calls of the system's interfaces.
    unsafe {
        let all = devices.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE)?;
        (0..all.GetCount()?).map(|at| all.Item(at)).collect()
    }
}

fn sessions(manager: &IAudioSessionManager2) -> Result<Vec<IAudioSessionControl2>> {
    // SAFETY: the same.
    unsafe {
        let all = manager.GetSessionEnumerator()?;
        (0..all.GetCount()?).map(|at| all.GetSession(at)?.cast()).collect()
    }
}

fn state(session: &IAudioSessionControl2) -> Result<Session> {
    // SAFETY: the same.
    unsafe {
        let runs = session.GetState()? == AudioSessionStateActive;
        // The system's own sounds are of no process.
        Ok((session.GetProcessId().unwrap_or(0), runs))
    }
}

/// The processes that play something.
fn playing(devices: &IMMDeviceEnumerator) -> Result<Vec<u32>> {
    let mut all = Vec::new();
    for device in active(devices, eRender)? {
        // SAFETY: the same.
        let manager: IAudioSessionManager2 = unsafe { device.Activate(CLSCTX_ALL, None)? };
        for session in sessions(&manager)? {
            let (process, runs) = state(&session)?;
            if runs && process != 0 {
                all.push(process);
            }
        }
    }
    Ok(all)
}

/// The same, but for this one.
fn others() -> Vec<u32> {
    // SAFETY: plain calls of the system's interfaces.
    let devices: Result<IMMDeviceEnumerator> = unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
    };
    let own = std::process::id();
    let mut playing = devices.and_then(|devices| playing(&devices)).unwrap_or_default();
    playing.retain(|process| *process != own);
    playing
}

/// Whether another program plays something.
pub(crate) fn others_play() -> bool {
    !others().is_empty()
}

/// A process that plays something and that this program started, itself or
/// through another: what Windows leaves out with this program's own sound, as
/// a browser it opened for the user.
pub(crate) fn plays_and_is_ours() -> Option<u32> {
    let playing = others();
    if playing.is_empty() {
        return None;
    }
    let (own, parents) = (std::process::id(), parents());
    playing.into_iter().find(|process| descends(*process, own, &parents))
}

/// Whether `process` was started by `from`, or by one that was.
fn descends(process: u32, from: u32, parents: &HashMap<u32, u32>) -> bool {
    // A number is used again: they may go round.
    std::iter::successors(parents.get(&process), |parent| parents.get(parent))
        .take(32)
        .any(|parent| *parent == from)
}

/// The process each one was started by.
fn parents() -> HashMap<u32, u32> {
    let mut all = HashMap::new();
    // SAFETY: the size given is the one of what is written in.
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return all;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut next = Process32FirstW(snapshot, &mut entry);
        while next.is_ok() {
            all.insert(entry.th32ProcessID, entry.th32ParentProcessID);
            next = Process32NextW(snapshot, &mut entry);
        }
        let _ = CloseHandle(snapshot);
    }
    all
}

/// The file name of the program numbered `process`.
fn program(process: u32) -> String {
    let unknown = || format!("process {process}");
    // SAFETY: the name is written in a buffer whose size is given.
    unsafe {
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process) else {
            return unknown();
        };
        let mut name = [0u16; 1024];
        let mut long = name.len() as u32;
        let into = PWSTR(name.as_mut_ptr());
        let named = QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, into, &mut long);
        let _ = CloseHandle(handle);
        if named.is_err() {
            return unknown();
        }
        let whole = String::from_utf16_lossy(&name[..long as usize]);
        whole.rsplit('\\').next().unwrap_or_default().to_string()
    }
}

/// A text the system gave, and that is to be let go of.
///
/// # Safety
/// It is one of those the system says so of, and is used no more.
unsafe fn text(given: PWSTR) -> String {
    unsafe {
        let text = given.to_string().unwrap_or_default();
        CoTaskMemFree(Some(given.0.cast_const().cast()));
        text
    }
}

/// A program opens a microphone.
#[implement(IAudioSessionNotification)]
struct Created(Sender<News>);

impl IAudioSessionNotification_Impl for Created_Impl {
    fn OnSessionCreated(&self, _: Ref<IAudioSessionControl>) -> Result<()> {
        // Looked at from the thread that watches: not from here, as the
        // system asks.
        let _ = self.0.send(News::Changed);
        Ok(())
    }
}

/// It starts, or stops, to use it.
#[implement(IAudioSessionEvents)]
struct Changes(Sender<News>);

impl IAudioSessionEvents_Impl for Changes_Impl {
    fn OnStateChanged(&self, _: AudioSessionState) -> Result<()> {
        let _ = self.0.send(News::Changed);
        Ok(())
    }
    fn OnSessionDisconnected(&self, _: AudioSessionDisconnectReason) -> Result<()> {
        let _ = self.0.send(News::Changed);
        Ok(())
    }
    fn OnDisplayNameChanged(&self, _: &PCWSTR, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnIconPathChanged(&self, _: &PCWSTR, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnSimpleVolumeChanged(&self, _: f32, _: BOOL, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnChannelVolumeChanged(
        &self,
        _: u32,
        _: *const f32,
        _: u32,
        _: *const GUID,
    ) -> Result<()> {
        Ok(())
    }
    fn OnGroupingParamChanged(&self, _: *const GUID, _: *const GUID) -> Result<()> {
        Ok(())
    }
}

/// A microphone comes, or goes.
#[implement(IMMNotificationClient)]
struct Plugged(Sender<News>);

impl IMMNotificationClient_Impl for Plugged_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> Result<()> {
        let _ = self.0.send(News::Changed);
        Ok(())
    }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> Result<()> {
        let _ = self.0.send(News::Changed);
        Ok(())
    }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> Result<()> {
        let _ = self.0.send(News::Changed);
        Ok(())
    }
    fn OnDefaultDeviceChanged(&self, _: EDataFlow, _: ERole, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::computer::Computer;
    use std::{
        sync::mpsc::channel,
        time::{Duration, Instant},
    };

    /// The same sessions, of the speakers: opened for what they play to be
    /// heard, they have one more. The microphone is never opened by a test.
    #[test]
    fn a_use_of_the_sound_is_told_as_it_begins_and_as_it_ends() {
        let (news, told) = channel();
        let Ok(mut system) = System::of(eRender, news) else {
            return;
        };
        let own = std::process::id();
        let mut runs = || {
            let all = system.follow().unwrap_or_default();
            all.contains(&(own, true))
        };
        if runs() {
            return;
        }
        // All of it is let go of at once.
        let (closes, closed) = channel();
        let Ok(computer) = Computer::of_the_speakers(closes) else {
            return;
        };
        // It is told of a little before it can be seen.
        let mut until = |wanted: bool| {
            let (asked, mut is_told) = (Instant::now(), false);
            while asked.elapsed() < Duration::from_secs(10) {
                is_told |= told.recv_timeout(Duration::from_millis(200)).is_ok();
                if is_told && runs() == wanted {
                    return true;
                }
            }
            false
        };
        let begins = until(true);
        if let Ok(Err(_)) = closed.try_recv() {
            // There are no speakers.
            return;
        }
        assert!(begins, "it isn't told that it begins");
        drop(computer);
        assert!(until(false), "it isn't told that it ends");
    }

    #[test]
    fn what_this_program_started_is_known_whoever_it_was_through() {
        let parents = HashMap::from([(5, 4), (4, 1), (9, 8), (8, 9)]);
        assert!(descends(5, 1, &parents));
        assert!(!descends(1, 5, &parents));
        assert!(!descends(9, 1, &parents));
        let own = std::process::id();
        assert!(super::parents().contains_key(&own));
        assert!(program(own).ends_with(".exe"));
    }
}
