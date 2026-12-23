//! The sound of other programs, as macOS 14.2 gives it: of one of them, or of
//! all but this one, whatever they play on.
//!
//! The system asks the user the first time, and needs the words of
//! `NSAudioCaptureUsageDescription` to do so. When they refuse, nothing says
//! so: all that comes is silence.

use super::{How, Sound, bringing};
use crate::calls::{SYSTEM, address, read};
use objc2::{AnyThread, rc::Retained, runtime::{AnyClass, AnyObject}};
use objc2_core_audio::{
    AudioDeviceCreateIOProcID, AudioDeviceDestroyIOProcID, AudioDeviceIOProcID, AudioDeviceStart,
    AudioDeviceStop, AudioHardwareCreateAggregateDevice, AudioHardwareCreateProcessTap,
    AudioHardwareDestroyAggregateDevice, AudioHardwareDestroyProcessTap,
    AudioObjectGetPropertyData, AudioObjectID, CATapDescription, CATapMuteBehavior,
    kAudioAggregateDeviceIsPrivateKey, kAudioAggregateDeviceNameKey,
    kAudioAggregateDeviceTapAutoStartKey, kAudioAggregateDeviceTapListKey,
    kAudioAggregateDeviceUIDKey, kAudioHardwarePropertyTranslatePIDToProcessObject,
    kAudioSubTapDriftCompensationKey, kAudioSubTapUIDKey, kAudioTapPropertyFormat,
};
use objc2_core_audio_types::{AudioBufferList, AudioStreamBasicDescription, AudioTimeStamp};
use objc2_core_foundation::CFDictionary;
use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSString};
use std::{
    ffi::{CStr, c_void},
    ptr::NonNull,
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering},
        mpsc::{RecvTimeoutError, Sender, channel},
    },
    time::{Duration, Instant},
};

/// The system's own call leaves this program out from its first version.
pub(super) const SPEAKERS: bool = false;

/// Nothing this program started is left out with it.
pub(super) fn left_out() -> Option<u32> {
    None
}

/// How long nothing at all comes for before it is opened again: silence does.
const NOTHING: Duration = Duration::from_secs(10);
/// How often its rate is looked at: other speakers may have another.
const LOOKED_AT: Duration = Duration::from_secs(1);

/// Gives on what is heard until it is `over`, or says why it can't be.
pub(super) fn listen(
    how: How,
    over: &AtomicBool,
    heard: &dyn Fn(Sound),
) -> Result<(), String> {
    if AnyClass::get(c"CATapDescription").is_none() {
        return Err("macOS 14.2 is needed".into());
    }
    let tap = Tap::new(how)?;
    let rate = tap.rate().ok_or("its rate isn't known")?;
    let bring = bringing(rate);
    let (told, came) = channel::<Vec<f32>>();
    let _device = Device::start(&tap, told)?;
    let (mut last, mut looked) = (Instant::now(), Instant::now());
    while !over.load(Ordering::Relaxed) {
        match came.recv_timeout(Duration::from_millis(200)) {
            Ok(samples) => {
                last = Instant::now();
                heard(Sound::Apart(match &bring {
                    // Nothing at first makes it say anything at all afterwards.
                    Some(bring) if !samples.is_empty() => bring.resample(&samples, false),
                    _ => samples,
                }));
            }
            Err(RecvTimeoutError::Timeout) if last.elapsed() < NOTHING => {}
            Err(_) => return Err("nothing comes".into()),
        }
        if looked.elapsed() >= LOOKED_AT {
            looked = Instant::now();
            if tap.rate() != Some(rate) {
                // Opened again at once, by who called.
                return Ok(());
            }
        }
    }
    Ok(())
}

fn ok(what: &str, status: i32) -> Result<(), String> {
    if status == 0 { Ok(()) } else { Err(format!("{what} failed: {status}")) }
}

/// A process, as the sound system knows it. One that never used the sound
/// isn't known.
fn known(process: u32) -> Option<AudioObjectID> {
    let (mut object, mut size) = (0 as AudioObjectID, size_of::<AudioObjectID>() as u32);
    let process = i32::try_from(process).ok()?;
    // SAFETY: the sizes are those of what is given and written in.
    let status = unsafe {
        AudioObjectGetPropertyData(
            SYSTEM,
            NonNull::from(&address(kAudioHardwarePropertyTranslatePIDToProcessObject)),
            size_of::<i32>() as u32,
            (&raw const process).cast(),
            NonNull::from(&mut size),
            NonNull::from(&mut object).cast(),
        )
    };
    (status == 0 && object != 0).then_some(object)
}

/// What takes the sound of the programs, which still plays.
struct Tap {
    number: AudioObjectID,
    known_by: Retained<NSString>,
}

impl Tap {
    fn new(how: How) -> Result<Self, String> {
        let numbers = |object: Option<AudioObjectID>| {
            let all: Vec<_> = object.into_iter().map(NSNumber::new_u32).collect();
            NSArray::from_retained_slice(&all)
        };
        // SAFETY: plain setters, on what is made here.
        let tap = unsafe {
            let tap = match how {
                How::Program(process) => CATapDescription::initMonoMixdownOfProcesses(
                    CATapDescription::alloc(),
                    &numbers(Some(known(process).ok_or("the program plays nothing")?)),
                ),
                How::Others | How::Speakers => {
                    CATapDescription::initMonoGlobalTapButExcludeProcesses(
                        CATapDescription::alloc(),
                        &numbers(known(std::process::id())),
                    )
                }
            };
            tap.setPrivate(true);
            tap.setMuteBehavior(CATapMuteBehavior::Unmuted);
            tap
        };
        let mut number = 0;
        // SAFETY: the number is written in a place of its own.
        ok("listening to the others", unsafe {
            AudioHardwareCreateProcessTap(Some(&tap), &raw mut number)
        })?;
        Ok(Self {
            number,
            // SAFETY: a getter.
            known_by: unsafe { tap.UUID() }.UUIDString(),
        })
    }

    fn rate(&self) -> Option<u32> {
        // SAFETY: it is all numbers, and what the system writes for it.
        let format = unsafe {
            let none: AudioStreamBasicDescription = std::mem::zeroed();
            read(self.number, kAudioTapPropertyFormat, none)?
        };
        (format.mSampleRate >= 8_000.0).then_some(format.mSampleRate as u32)
    }
}

impl Drop for Tap {
    fn drop(&mut self) {
        // SAFETY: it was made here.
        unsafe { AudioHardwareDestroyProcessTap(self.number) };
    }
}

fn key(name: &CStr) -> Retained<NSString> {
    NSString::from_str(&name.to_string_lossy())
}

fn dictionary(
    of: &[(&CStr, Retained<AnyObject>)],
) -> Retained<NSDictionary<NSString, AnyObject>> {
    let keys: Vec<_> = of.iter().map(|(name, _)| key(name)).collect();
    let keys: Vec<&NSString> = keys.iter().map(|key| &**key).collect();
    let values: Vec<&AnyObject> = of.iter().map(|(_, value)| &**value).collect();
    NSDictionary::from_slices(&keys, &values)
}

/// A device of this program's alone, that has the sound of the tap.
struct Device {
    number: AudioObjectID,
    call: AudioDeviceIOProcID,
    /// Given to the system, and let go of once it is stopped.
    told: *mut Sender<Vec<f32>>,
}

impl Device {
    fn start(tap: &Tap, told: Sender<Vec<f32>>) -> Result<Self, String> {
        // Two may be there at once, as one takes the place of the other.
        static MADE: AtomicU32 = AtomicU32::new(0);
        let known_by = format!(
            "aloud.computer.{}.{}",
            std::process::id(),
            MADE.fetch_add(1, Ordering::Relaxed)
        );
        let yes = || Retained::<AnyObject>::from(NSNumber::new_bool(true));
        let text = |text: &str| Retained::<AnyObject>::from(NSString::from_str(text));
        let taps = NSArray::from_retained_slice(&[dictionary(&[
            (kAudioSubTapUIDKey, tap.known_by.clone().into()),
            (kAudioSubTapDriftCompensationKey, yes()),
        ])]);
        let of = dictionary(&[
            (kAudioAggregateDeviceNameKey, text("Aloud")),
            (kAudioAggregateDeviceUIDKey, text(&known_by)),
            (kAudioAggregateDeviceTapListKey, taps.into()),
            (kAudioAggregateDeviceTapAutoStartKey, yes()),
            (kAudioAggregateDeviceIsPrivateKey, yes()),
        ]);
        let mut number = 0;
        // SAFETY: a dictionary of one framework is one of the other.
        ok("making the device", unsafe {
            AudioHardwareCreateAggregateDevice(
                &*(&raw const *of).cast::<CFDictionary>(),
                NonNull::from(&mut number),
            )
        })?;
        let mut device = Self {
            number,
            call: None,
            told: Box::into_raw(Box::new(told)),
        };
        // SAFETY: what it is given lives until the device is stopped and its
        // call let go of.
        unsafe {
            ok(
                "following the device",
                AudioDeviceCreateIOProcID(
                    number,
                    Some(came),
                    device.told.cast(),
                    NonNull::from(&mut device.call),
                ),
            )?;
            ok("starting the device", AudioDeviceStart(number, device.call))?;
        }
        Ok(device)
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        // SAFETY: all of it was made here, and is let go of in turn: the
        // system calls no more once the call is.
        unsafe {
            if self.call.is_some() {
                AudioDeviceStop(self.number, self.call);
                AudioDeviceDestroyIOProcID(self.number, self.call);
            }
            AudioHardwareDestroyAggregateDevice(self.number);
            drop(Box::from_raw(self.told));
        }
    }
}

/// Called on a thread of the system's with what was played.
unsafe extern "C-unwind" fn came(
    _: AudioObjectID,
    _: NonNull<AudioTimeStamp>,
    given: NonNull<AudioBufferList>,
    _: NonNull<AudioTimeStamp>,
    _: NonNull<AudioBufferList>,
    _: NonNull<AudioTimeStamp>,
    told: *mut c_void,
) -> i32 {
    // SAFETY: both live until the device is stopped, and the first buffer is
    // there when there is one.
    unsafe {
        let given = given.as_ref();
        if given.mNumberBuffers > 0 {
            let buffer = given.mBuffers[0];
            if !buffer.mData.is_null() {
                let count = buffer.mDataByteSize as usize / size_of::<f32>();
                let samples = std::slice::from_raw_parts(buffer.mData.cast::<f32>(), count);
                let channels = buffer.mNumberChannels.max(1) as usize;
                let _ = (*told.cast::<Sender<Vec<f32>>>())
                    .send(samples.iter().step_by(channels).copied().collect());
            }
        }
    }
    0
}
