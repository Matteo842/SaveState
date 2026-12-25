//! What the log says about the start and the end of the window: each phase
//! of the start with its time, until the list of the profiles is drawn,
//! and why the program ends.

use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::Instant;

use ss_service::ss_log::took;

static START: OnceLock<Instant> = OnceLock::new();
/// When the last phase ended.
static LAST: Mutex<Option<Instant>> = Mutex::new(None);

/// The first line of the log. `started`: when `main` began.
pub fn begin(started: Instant) {
    let _ = START.set(started);
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    tracing::info!(
        "SaveState {} starts on {} ({}), {}",
        env!("CARGO_PKG_VERSION"),
        ss_platform::system_name(),
        std::env::consts::ARCH,
        if args.is_empty() {
            "without arguments".to_owned()
        } else {
            format!("arguments: {}", args.join(" "))
        }
    );
    match std::env::current_exe() {
        Ok(program) => tracing::info!("Program: {}", program.display()),
        Err(error) => tracing::debug!("The program does not know its own path: {error}"),
    }
}

/// A phase of the start is done: when, and how long it took.
pub fn phase(what: &str) {
    let now = Instant::now();
    let Some(start) = START.get() else {
        return;
    };
    let before = LAST
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .replace(now)
        .unwrap_or(*start);
    tracing::info!(
        "Start, {}: {what} ({})",
        took(now - *start),
        took(now - before)
    );
}

pub fn end(why: &str) {
    tracing::info!(
        "SaveState ends: {why}; it ran for {}",
        START
            .get()
            .map_or_else(|| "a moment".to_owned(), |start| took(start.elapsed()))
    );
}

/// A phase that only the page can see.
#[tauri::command]
pub async fn start_phase(what: String) -> crate::commands::Answer<()> {
    phase(&what);
    Ok(())
}
