//! Startup time: from process creation (Windows) or from `main` (elsewhere)
//! to the moment a window reports it is ready.

use std::sync::OnceLock;
use std::time::Instant;

static MAIN_START: OnceLock<Instant> = OnceLock::new();

pub fn mark_main_start() {
    let _ = MAIN_START.set(Instant::now());
}

/// Windows: uses the real process creation time, so DLL loading is included.
#[cfg(windows)]
pub fn elapsed_since_process_start_ms() -> Option<u64> {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};

    let mut creation = FILETIME::default();
    let mut exit = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    // SAFETY: GetCurrentProcess returns a pseudo handle that needs no closing,
    // and every out pointer points to a local FILETIME.
    unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &raw mut creation,
            &raw mut exit,
            &raw mut kernel,
            &raw mut user,
        )
        .ok()?;
    }
    // SAFETY: no arguments, only returns the current system time.
    let now = unsafe { GetSystemTimeAsFileTime() };
    let ticks = |t: FILETIME| (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime);
    // FILETIME counts steps of 100 ns: 10 000 steps = 1 ms.
    Some(ticks(now).saturating_sub(ticks(creation)) / 10_000)
}

#[cfg(not(windows))]
pub fn elapsed_since_process_start_ms() -> Option<u64> {
    MAIN_START
        .get()
        .map(|start| u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX))
}
