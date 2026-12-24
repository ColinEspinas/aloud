//! Who uses the sound, as macOS 14.2 tells it of each program. Before that,
//! no call is noticed.

use super::{News, Use};
use objc2::rc::Retained;
use objc2_core_audio::{
    AudioObjectAddPropertyListener, AudioObjectGetPropertyData, AudioObjectGetPropertyDataSize,
    AudioObjectID, AudioObjectPropertyAddress, AudioObjectPropertySelector,
    AudioObjectRemovePropertyListener, kAudioHardwarePropertyProcessObjectList,
    kAudioObjectPropertyElementMain, kAudioObjectPropertyScopeGlobal, kAudioObjectSystemObject,
    kAudioProcessPropertyBundleID, kAudioProcessPropertyIsRunningInput,
    kAudioProcessPropertyIsRunningOutput, kAudioProcessPropertyPID,
};
use objc2_foundation::NSString;
use std::{
    collections::HashSet,
    ffi::c_void,
    ptr::{NonNull, null},
    sync::mpsc::Sender,
};

pub(crate) const SYSTEM: AudioObjectID = kAudioObjectSystemObject as AudioObjectID;

pub(crate) fn address(of: AudioObjectPropertySelector) -> AudioObjectPropertyAddress {
    AudioObjectPropertyAddress {
        mSelector: of,
        mScope: kAudioObjectPropertyScopeGlobal,
        mElement: kAudioObjectPropertyElementMain,
    }
}

/// What the system keeps of `object`, a number or several, read over `value`.
///
/// # Safety
/// It is of the type the system writes for `of`.
pub(crate) unsafe fn read<T: Copy>(
    object: AudioObjectID,
    of: AudioObjectPropertySelector,
    mut value: T,
) -> Option<T> {
    let mut size = size_of::<T>() as u32;
    // SAFETY: the size given is the one of what is written in.
    let status = unsafe {
        AudioObjectGetPropertyData(
            object,
            NonNull::from(&address(of)),
            0,
            null(),
            NonNull::from(&mut size),
            NonNull::from(&mut value).cast(),
        )
    };
    (status == 0).then_some(value)
}

/// The programs the sound system knows, or none when it doesn't tell.
fn programs() -> Option<Vec<AudioObjectID>> {
    let mut size = 0;
    let of = address(kAudioHardwarePropertyProcessObjectList);
    let one = size_of::<AudioObjectID>();
    // SAFETY: the list is written in as much room as was asked for.
    unsafe {
        let (of, into) = (NonNull::from(&of), NonNull::from(&mut size));
        if AudioObjectGetPropertyDataSize(SYSTEM, of, 0, null(), into) != 0 {
            return None;
        }
        let mut all: Vec<AudioObjectID> = vec![0; size as usize / one];
        let room = NonNull::new(all.as_mut_ptr())?;
        let status = AudioObjectGetPropertyData(
            SYSTEM,
            of,
            0,
            null(),
            NonNull::from(&mut size),
            room.cast(),
        );
        all.truncate(if status == 0 { size as usize / one } else { 0 });
        Some(all)
    }
}

/// Whether `program` does it now: hear, or play.
fn does(program: AudioObjectID, what: AudioObjectPropertySelector) -> bool {
    // SAFETY: both are such a number.
    unsafe { read(program, what, 0u32) == Some(1) }
}

/// Whether another program than this one plays something.
pub(crate) fn others_play() -> bool {
    let plays = |one: &AudioObjectID| does(*one, kAudioProcessPropertyIsRunningOutput);
    let mut playing = programs().unwrap_or_default().into_iter().filter(plays);
    playing.any(|one| process(one).is_some_and(|it| it != std::process::id()))
}

fn process(program: AudioObjectID) -> Option<u32> {
    // SAFETY: it is such a number.
    unsafe { read(program, kAudioProcessPropertyPID, 0i32) }.and_then(|it| u32::try_from(it).ok())
}

/// What macOS knows the program by, as `com.google.Chrome`: those that help
/// it have its name first.
fn named(program: AudioObjectID, process: u32) -> String {
    // SAFETY: the name is given to who asks, who lets go of it.
    let name = unsafe {
        read(program, kAudioProcessPropertyBundleID, null::<NSString>())
            .and_then(|name| Retained::from_raw(name.cast_mut()))
    };
    let name = name.map(|name| name.to_string()).unwrap_or_default();
    match name.find(".helper").or_else(|| name.find(".Helper")) {
        _ if name.is_empty() => format!("process {process}"),
        Some(at) => name[..at].into(),
        None => name,
    }
}

/// Called on a thread of the system's.
unsafe extern "C-unwind" fn changed(
    _: AudioObjectID,
    _: u32,
    _: NonNull<AudioObjectPropertyAddress>,
    news: *mut c_void,
) -> i32 {
    // SAFETY: it is never let go of.
    let _ = unsafe { &*news.cast::<Sender<News>>() }.send(News::Changed);
    0
}

/// The programs the sound system knows, followed.
pub(super) struct System {
    /// Given to the system, which may still use it after it is told not to:
    /// it is never let go of.
    news: *mut c_void,
    followed: HashSet<AudioObjectID>,
}

impl System {
    pub fn new(news: Sender<News>) -> Option<Self> {
        programs()?;
        let system = Self {
            news: Box::into_raw(Box::new(news)).cast(),
            followed: HashSet::new(),
        };
        system.listen(SYSTEM, kAudioHardwarePropertyProcessObjectList);
        Some(system)
    }

    fn listen(&self, to: AudioObjectID, of: AudioObjectPropertySelector) {
        // SAFETY: what it is given is never let go of.
        unsafe {
            AudioObjectAddPropertyListener(
                to,
                NonNull::from(&address(of)),
                Some(changed),
                self.news,
            );
        }
    }

    fn unlisten(&self, to: AudioObjectID, of: AudioObjectPropertySelector) {
        // SAFETY: the same as it was given. One that is gone is refused.
        unsafe {
            AudioObjectRemovePropertyListener(
                to,
                NonNull::from(&address(of)),
                Some(changed),
                self.news,
            );
        }
    }

    /// Every program that uses the sound, but this one.
    pub fn uses(&mut self) -> Vec<Use> {
        let own = std::process::id();
        let there = programs().unwrap_or_default();
        self.followed.retain(|one| there.contains(one));
        for one in &there {
            if self.followed.insert(*one) {
                self.listen(*one, kAudioProcessPropertyIsRunningInput);
            }
        }
        let mut uses: Vec<Use> = Vec::new();
        for one in there {
            let hears = does(one, kAudioProcessPropertyIsRunningInput);
            let plays = does(one, kAudioProcessPropertyIsRunningOutput);
            let Some(process) = process(one).filter(|it| (hears || plays) && *it != own) else {
                continue;
            };
            let (program, plays) = (named(one, process), plays.then_some(process));
            match uses.iter_mut().find(|it| it.program == program) {
                Some(it) => {
                    it.hears |= hears;
                    it.plays = it.plays.or(plays);
                }
                None => uses.push(Use {
                    program,
                    hears,
                    plays,
                }),
            }
        }
        uses
    }
}

impl Drop for System {
    fn drop(&mut self) {
        self.unlisten(SYSTEM, kAudioHardwarePropertyProcessObjectList);
        for one in &self.followed {
            self.unlisten(*one, kAudioProcessPropertyIsRunningInput);
        }
    }
}
