//! The sound of other programs, as Windows 11 gives it: of one of them, or of
//! all but this one. Before that, only what the speakers play can be heard.

use super::{How, RATE, Sound};
use std::{
    mem::ManuallyDrop,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{Sender, channel},
    },
    time::Duration,
};
use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0},
        Media::Audio::{
            AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
            AUDCLNT_STREAMFLAGS_LOOPBACK, AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
            AUDIOCLIENT_ACTIVATION_PARAMS, AUDIOCLIENT_ACTIVATION_PARAMS_0,
            AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK, AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS,
            ActivateAudioInterfaceAsync, IActivateAudioInterfaceAsyncOperation,
            IActivateAudioInterfaceCompletionHandler,
            IActivateAudioInterfaceCompletionHandler_Impl, IAudioCaptureClient, IAudioClient,
            IMMDeviceEnumerator, MMDeviceEnumerator,
            PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE,
            PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
            VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, WAVEFORMATEX, eConsole, eRender,
        },
        System::{
            Com::{
                BLOB, CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
                StructuredStorage::{
                    PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0,
                },
            },
            Threading::{CreateEventW, WaitForSingleObject},
            Variant::VT_BLOB,
        },
    },
    core::{Error, HRESULT, IUnknown, Interface, Ref, Result, implement},
};

/// Whether what the speakers play can be heard, for want of better.
pub(super) const SPEAKERS: bool = true;

/// What this program started is left out with it: a browser it opened for the
/// user is heard by itself.
pub(super) fn left_out() -> Option<u32> {
    crate::calls::plays_and_is_ours()
}

/// Gives on what is heard until it is `over`, or says why it can't be.
pub(super) fn listen(
    how: How,
    over: &AtomicBool,
    heard: &dyn Fn(Sound),
) -> std::result::Result<(), String> {
    // SAFETY: this thread's own.
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let client = match how {
        How::Speakers => speakers(),
        How::Program(process) => apart(process, true),
        How::Others => apart(std::process::id(), false),
    };
    client
        .and_then(|client| follow(&client, over, how == How::Speakers, heard))
        .map_err(|error| error.to_string())
}

/// An event, closed with it.
struct Event(HANDLE);

impl Drop for Event {
    fn drop(&mut self) {
        // SAFETY: it was made here.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

fn follow(
    client: &IAudioClient,
    over: &AtomicBool,
    mixed: bool,
    heard: &dyn Fn(Sound),
) -> Result<()> {
    let format = WAVEFORMATEX {
        // Numbers with a point.
        wFormatTag: 3,
        nChannels: 1,
        nSamplesPerSec: RATE,
        nAvgBytesPerSec: RATE * 4,
        nBlockAlign: 4,
        wBitsPerSample: 32,
        cbSize: 0,
    };
    // SAFETY: the calls are those of Microsoft's own sample
    // (ApplicationLoopback), in its order. Each buffer is read before it is
    // given back, for as many samples as it is said to have.
    unsafe {
        client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_LOOPBACK
                | AUDCLNT_STREAMFLAGS_EVENTCALLBACK
                | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
                | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
            2_000_000,
            0,
            &format,
            None,
        )?;
        let event = Event(CreateEventW(None, false, false, None)?);
        client.SetEventHandle(event.0)?;
        let capture: IAudioCaptureClient = client.GetService()?;
        client.Start()?;
        while !over.load(Ordering::Relaxed) {
            if WaitForSingleObject(event.0, 200) != WAIT_OBJECT_0 {
                // The speakers say nothing while nothing plays: it is asked
                // for them to say that they went away.
                capture.GetNextPacketSize()?;
                continue;
            }
            while capture.GetNextPacketSize()? > 0 {
                let (mut data, mut count, mut flags) = (std::ptr::null_mut(), 0, 0);
                capture.GetBuffer(&mut data, &mut count, &mut flags, None, None)?;
                let silent = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null();
                let samples = if silent {
                    vec![0.0; count as usize]
                } else {
                    std::slice::from_raw_parts(data.cast::<f32>(), count as usize).to_vec()
                };
                capture.ReleaseBuffer(count)?;
                heard(if mixed { Sound::Mixed(samples) } else { Sound::Apart(samples) });
            }
        }
        client.Stop()
    }
}

/// The speakers, opened for what they play.
fn speakers() -> Result<IAudioClient> {
    // SAFETY: plain calls of the system's interfaces.
    unsafe {
        let devices: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        devices.GetDefaultAudioEndpoint(eRender, eConsole)?.Activate(CLSCTX_ALL, None)
    }
}

#[implement(IActivateAudioInterfaceCompletionHandler)]
struct Done(Sender<()>);

impl IActivateAudioInterfaceCompletionHandler_Impl for Done_Impl {
    fn ActivateCompleted(&self, _: Ref<IActivateAudioInterfaceAsyncOperation>) -> Result<()> {
        let _ = self.0.send(());
        Ok(())
    }
}

/// What `process` and those it started play when `alone`, and all but that
/// otherwise.
fn apart(process: u32, alone: bool) -> Result<IAudioClient> {
    let mut asks = AUDIOCLIENT_ACTIVATION_PARAMS {
        ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
        Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
            ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                TargetProcessId: process,
                ProcessLoopbackMode: if alone {
                    PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE
                } else {
                    PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE
                },
            },
        },
    };
    // Not to be let go of as a value of its own: what it holds is on the
    // stack.
    let given = ManuallyDrop::new(PROPVARIANT {
        Anonymous: PROPVARIANT_0 {
            Anonymous: ManuallyDrop::new(PROPVARIANT_0_0 {
                vt: VT_BLOB,
                wReserved1: 0,
                wReserved2: 0,
                wReserved3: 0,
                Anonymous: PROPVARIANT_0_0_0 {
                    blob: BLOB {
                        cbSize: size_of_val(&asks) as u32,
                        pBlobData: (&raw mut asks).cast(),
                    },
                },
            }),
        },
    });
    let (told, done) = channel();
    let handler: IActivateAudioInterfaceCompletionHandler = Done(told).into();
    // SAFETY: what is given lives until this returns, and the system copies
    // it as it is asked.
    unsafe {
        let operation = ActivateAudioInterfaceAsync(
            VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
            &IAudioClient::IID,
            Some(&raw const *given),
            &handler,
        )?;
        let _ = done.recv_timeout(Duration::from_secs(5));
        let (mut result, mut made) = (HRESULT(0), None::<IUnknown>);
        operation.GetActivateResult(&mut result, &mut made)?;
        result.ok()?;
        made.ok_or_else(Error::empty)?.cast()
    }
}
