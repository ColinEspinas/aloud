//! A desktop nobody sees, and what is started on it.
//!
//! Everything started belongs to one job: it ends with this program,
//! whatever happens.

use std::{
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};
use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0},
        System::{
            JobObjects::{
                AssignProcessToJobObject, CreateJobObjectW, IsProcessInJob,
                JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
                JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
                SetInformationJobObject,
            },
            StationsAndDesktops::{
                CreateDesktopW, DESKTOP_CONTROL_FLAGS, GetThreadDesktop, GetUserObjectInformationW,
                UOI_NAME,
            },
            Threading::{
                CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT, CreateProcessW, GetCurrentThreadId,
                GetExitCodeProcess, OpenProcess, PROCESS_INFORMATION,
                PROCESS_QUERY_LIMITED_INFORMATION, ResumeThread, STARTF_USESHOWWINDOW,
                STARTUPINFOW, TerminateProcess, WaitForSingleObject,
            },
        },
        UI::WindowsAndMessaging::SW_SHOWNOACTIVATE,
    },
    core::{BOOL, HSTRING, PCWSTR, PWSTR},
};

/// What is started is on the user's own desktop: only for `shown.rs`, which
/// starts nothing unless it is told to in full.
pub static SHOWN: AtomicBool = AtomicBool::new(false);

/// The desktop nobody sees. Two trials at once are each on one of their own.
pub fn name() -> String {
    let own = std::env::var("ALOUD_TRIAL").unwrap_or_default();
    format!("AloudBehind{}", own.trim())
}

/// The name of the desktop this program runs on.
pub fn here() -> String {
    let mut name = [0_u16; 128];
    // SAFETY: the name is written within the buffer given.
    unsafe {
        let Ok(desk) = GetThreadDesktop(GetCurrentThreadId()) else {
            return String::new();
        };
        let _ = GetUserObjectInformationW(
            HANDLE(desk.0),
            UOI_NAME,
            Some(name.as_mut_ptr().cast()),
            size_of_val(&name) as u32,
            None,
        );
    }
    let end = name.iter().position(|unit| *unit == 0).unwrap_or(name.len());
    String::from_utf16_lossy(&name[..end])
}

/// Makes the hidden desktop. It lasts as long as something runs on it.
pub fn make() {
    // SAFETY: the handle is kept until this program ends.
    unsafe {
        CreateDesktopW(
            &HSTRING::from(name()),
            PCWSTR::null(),
            None,
            DESKTOP_CONTROL_FLAGS(0),
            // Everything.
            0x1000_0000,
            None,
        )
        .expect("a hidden desktop");
    }
}

/// What ends all that was started, when it is dropped.
pub struct Job(HANDLE);

impl Job {
    pub fn new() -> Self {
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // SAFETY: the limits are read during the call only.
        unsafe {
            let job = CreateJobObjectW(None, PCWSTR::null()).expect("a job");
            SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                size_of_val(&limits) as u32,
            )
            .expect("its limits");
            Self(job)
        }
    }
}

impl Job {
    /// Whether `process` is one of what was started in it.
    #[allow(dead_code)]
    pub fn has(&self, process: u32) -> bool {
        let mut is = BOOL(0);
        // SAFETY: the answer is written to during the call only, and what is
        // opened is closed.
        unsafe {
            let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process) else {
                return false;
            };
            let _ = IsProcessInJob(process, Some(self.0), &mut is);
            let _ = CloseHandle(process);
        }
        is.as_bool()
    }
}

// SAFETY: Windows lets any thread ask about a job.
unsafe impl Send for Job {}
// SAFETY: the same.
unsafe impl Sync for Job {}

impl Drop for Job {
    fn drop(&mut self) {
        // SAFETY: it is this one's own.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

pub struct Started {
    process: HANDLE,
    pub id: u32,
}

impl Started {
    /// Waits for its end: `None` when it still runs.
    pub fn ends_within(&self, milliseconds: u32) -> Option<u32> {
        let mut code = 0;
        // SAFETY: the handle is this one's own.
        unsafe {
            if WaitForSingleObject(self.process, milliseconds) != WAIT_OBJECT_0 {
                return None;
            }
            let _ = GetExitCodeProcess(self.process, &mut code);
        }
        Some(code)
    }

    pub fn end(&self) {
        // SAFETY: the handle is this one's own.
        let _ = unsafe { TerminateProcess(self.process, 1) };
    }
}

impl Drop for Started {
    fn drop(&mut self) {
        // SAFETY: it is this one's own.
        let _ = unsafe { CloseHandle(self.process) };
    }
}

fn quoted(argument: &str) -> String {
    if argument.contains(' ') { format!("\"{argument}\"") } else { argument.to_string() }
}

/// Starts `program` on the hidden desktop, in `job`: never on the user's, but
/// for [`SHOWN`].
pub fn start(job: &Job, program: &Path, arguments: &[&str], env: &[(&str, &str)]) -> Option<Started> {
    let mut line = format!("\"{}\"", program.display());
    for argument in arguments {
        line.push(' ');
        line.push_str(&quoted(argument));
    }
    let mut line: Vec<u16> = line.encode_utf16().chain([0]).collect();
    let on = if SHOWN.load(Ordering::SeqCst) { "Default".into() } else { name() };
    let mut desk: Vec<u16> = on.encode_utf16().chain([0]).collect();
    let mut all: Vec<(String, String)> = std::env::vars().collect();
    all.extend(env.iter().map(|(name, value)| (name.to_string(), value.to_string())));
    let block: Vec<u16> = all
        .iter()
        .flat_map(|(name, value)| format!("{name}={value}\0").encode_utf16().collect::<Vec<_>>())
        .chain([0])
        .collect();
    let startup = STARTUPINFOW {
        cb: size_of::<STARTUPINFOW>() as u32,
        lpDesktop: PWSTR(desk.as_mut_ptr()),
        // Asked to show itself without coming to the front.
        dwFlags: STARTF_USESHOWWINDOW,
        wShowWindow: SW_SHOWNOACTIVATE.0 as u16,
        ..Default::default()
    };
    let mut told = PROCESS_INFORMATION::default();
    // SAFETY: what is given outlives the call, and what is told is closed.
    unsafe {
        CreateProcessW(
            PCWSTR::null(),
            Some(PWSTR(line.as_mut_ptr())),
            None,
            None,
            false,
            CREATE_SUSPENDED | CREATE_UNICODE_ENVIRONMENT,
            Some(block.as_ptr().cast()),
            PCWSTR::null(),
            &startup,
            &mut told,
        )
        .map_err(|error| println!("{} isn't started: {error}", program.display()))
        .ok()?;
        // Before it runs: nothing it starts escapes.
        AssignProcessToJobObject(job.0, told.hProcess).expect("in the job");
        ResumeThread(told.hThread);
        let _ = CloseHandle(told.hThread);
    }
    Some(Started {
        process: told.hProcess,
        id: told.dwProcessId,
    })
}
