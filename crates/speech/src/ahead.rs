//! What is heard and said comes before what the computer works on while
//! nobody waits for it: the voice would take three times as long to speak
//! while something is compiled, and its sound would have holes.

/// Has what runs on this thread come first, by a little.
pub(crate) fn of_the_rest() {
    system::of_the_rest();
}

/// The same for a thread that has a few milliseconds to give the speakers
/// their sound, or to take the microphone's.
pub(crate) fn of_all() {
    system::of_all();
}

#[cfg(windows)]
mod system {
    use windows::{
        Win32::System::Threading::{
            ABOVE_NORMAL_PRIORITY_CLASS, AvSetMmThreadCharacteristicsW, GetCurrentProcess,
            GetCurrentThread, GetPriorityClass, NORMAL_PRIORITY_CLASS, SetPriorityClass,
            SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL,
        },
        core::w,
    };

    /// The engines have threads of their own, which can only be told with all
    /// of the application's: its windows are drawn on time as well. The
    /// programs it starts are not concerned.
    pub fn of_the_rest() {
        // SAFETY: the handle is this process's own, and isn't to be closed.
        let told = unsafe {
            let this = GetCurrentProcess();
            // The user may have chosen another.
            if GetPriorityClass(this) != NORMAL_PRIORITY_CLASS.0 {
                return;
            }
            SetPriorityClass(this, ABOVE_NORMAL_PRIORITY_CLASS)
        };
        if let Err(error) = told {
            log::warn!("the voice may be slow when the computer is busy: {error}");
        }
    }

    pub fn of_all() {
        let mut task = 0;
        // SAFETY: the name is a constant, and what is told is of this thread:
        // it is forgotten when the thread ends.
        let told = unsafe {
            AvSetMmThreadCharacteristicsW(w!("Pro Audio"), &mut task)
                .map(|_| ())
                .or_else(|_| SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL))
        };
        if let Err(error) = told {
            log::warn!("the sound may have holes when the computer is busy: {error}");
        }
    }
}

#[cfg(target_os = "macos")]
mod system {
    /// What the user asked for, and waits for.
    const USER_INITIATED: u32 = 0x19;

    unsafe extern "C" {
        fn pthread_set_qos_class_self_np(class: u32, relative: i32) -> i32;
    }

    /// Each thread is told by itself: those the engines make stay as they are.
    pub fn of_the_rest() {
        // SAFETY: what is told is of this thread, and only numbers.
        let refused = unsafe { pthread_set_qos_class_self_np(USER_INITIATED, 0) };
        if refused != 0 {
            log::warn!("the voice may be slow when the computer is busy: {refused}");
        }
    }

    /// The system's own thread for sound: it already does.
    pub fn of_all() {}
}

#[cfg(not(any(windows, target_os = "macos")))]
mod system {
    pub fn of_the_rest() {}
    pub fn of_all() {}
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::{
        os::windows::io::AsRawHandle as _,
        process::{Command, Stdio},
    };
    use windows::Win32::{
        Foundation::HANDLE,
        System::Threading::{
            ABOVE_NORMAL_PRIORITY_CLASS, GetCurrentProcess, GetCurrentThread, GetPriorityClass,
            GetThreadPriority, NORMAL_PRIORITY_CLASS, SetPriorityClass,
        },
    };

    #[test]
    fn the_application_comes_first_and_not_what_it_starts() {
        // What runs the tests may have been put after the rest.
        // SAFETY: the handle is this process's own.
        unsafe { SetPriorityClass(GetCurrentProcess(), NORMAL_PRIORITY_CLASS) }.expect("told");
        of_the_rest();
        // SAFETY: both handles are open.
        assert_eq!(
            unsafe { GetPriorityClass(GetCurrentProcess()) },
            ABOVE_NORMAL_PRIORITY_CLASS.0
        );
        let mut child = Command::new("cmd")
            .args(["/c", "pause"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .expect("a program");
        let priority = unsafe { GetPriorityClass(HANDLE(child.as_raw_handle())) };
        child.kill().expect("ended");
        child.wait().expect("ended");
        assert_eq!(priority, NORMAL_PRIORITY_CLASS.0);
    }

    #[test]
    fn the_sound_s_thread_is_let_come_first() {
        std::thread::spawn(|| {
            // SAFETY: the handle is this thread's own.
            let priority = || unsafe { GetThreadPriority(GetCurrentThread()) };
            let before = priority();
            of_all();
            assert!(priority() > before);
        })
        .join()
        .expect("no panic");
    }
}
