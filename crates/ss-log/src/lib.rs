//! The log of SaveState, for the window and the command line.
//!
//! Every crate logs with the `tracing` macros. [`start`] installs a small
//! subscriber that takes the lines of our own crates (never those of a
//! library: an HTTP client may log a header), cleans them of secrets
//! ([`redact`]), keeps the newest in memory for the "Console Log" panel
//! ([`lines_after`]) and gives them to a thread that writes them to
//! `<config>/logs/`. Whoever logs never waits for the disk; when the disk
//! cannot keep up or cannot be written, lines are lost and counted, and the
//! program goes on.

mod files;
mod line;
pub mod redact;
mod subscriber;
mod text;
mod work;
mod writer;

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;

pub use files::{LOG_DIR_NAME, current_file, last_errors};
pub use line::{Level, Line};
pub use text::{count, size, took};
pub use work::{Work, looked, looking_in, step};

use writer::Writer;

/// Lines kept in memory for the panel.
const IN_MEMORY: usize = 2000;
/// And at most this much text.
const IN_MEMORY_BYTES: usize = 1024 * 1024;

#[derive(Default)]
struct Memory {
    last: u64,
    bytes: usize,
    lines: VecDeque<Line>,
}

pub(crate) struct Log {
    memory: Mutex<Memory>,
    writer: Writer,
    detailed: AtomicBool,
}

static LOG: OnceLock<Log> = OnceLock::new();

impl Log {
    fn new(who: &str) -> Self {
        Self {
            memory: Mutex::default(),
            writer: Writer::start(format!("{who} {}", std::process::id())),
            detailed: AtomicBool::new(false),
        }
    }

    fn memory(&self) -> MutexGuard<'_, Memory> {
        self.memory.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn takes(&self, level: Level) -> bool {
        level > Level::Debug || self.detailed.load(Ordering::Relaxed)
    }

    pub(crate) fn add(&self, level: Level, text: &str) {
        // The filter runs outside the lock: a panic there must find it free.
        let mut line = Line::new(0, level, text);
        let mut memory = self.memory();
        memory.last += 1;
        line.number = memory.last;
        memory.bytes += line.text.len();
        memory.lines.push_back(line.clone());
        while memory.lines.len() > IN_MEMORY || memory.bytes > IN_MEMORY_BYTES {
            let Some(gone) = memory.lines.pop_front() else {
                break;
            };
            memory.bytes -= gone.text.len();
        }
        // Inside the lock: the file has the lines in the same order.
        self.writer.give(&line);
    }

    fn after(&self, number: u64) -> Vec<Line> {
        let memory = self.memory();
        let new = usize::try_from(memory.last.saturating_sub(number)).unwrap_or(usize::MAX);
        let skip = memory.lines.len().saturating_sub(new);
        memory.lines.iter().skip(skip).cloned().collect()
    }
}

/// Starts the log of this program; `who` is written on each line of the
/// file (`window`, `cli`). Lines wait in memory until [`set_dir`] says
/// where they go. Also catches the panics of every thread. A second call
/// does nothing.
pub fn start(who: &str) {
    let mut first = false;
    LOG.get_or_init(|| {
        first = true;
        Log::new(who)
    });
    if first {
        // Fails only when a test already installed another one.
        let _ = tracing::subscriber::set_global_default(subscriber::Subscriber);
        catch_panics();
    }
}

/// Writes to this `logs` folder from now on, the waiting lines included.
/// `None`: only memory. The folder is made at the first line, when the
/// folder it is in exists.
pub fn set_dir(logs: Option<PathBuf>) {
    if let Some(log) = LOG.get() {
        log.writer.set_dir(logs);
    }
}

/// Developer mode: `DEBUG` lines too.
pub fn set_detailed(on: bool) {
    if let Some(log) = LOG.get() {
        log.detailed.store(on, Ordering::Relaxed);
    }
}

pub fn is_detailed() -> bool {
    LOG.get()
        .is_some_and(|log| log.detailed.load(Ordering::Relaxed))
}

/// The lines in memory newer than `number` (0: all of them).
pub fn lines_after(number: u64) -> Vec<Line> {
    LOG.get().map_or_default(|log| log.after(number))
}

/// Waits until the lines so far are on disk, at most `limit`: for a program
/// about to end.
pub fn flush(limit: Duration) {
    if let Some(log) = LOG.get() {
        log.writer.flush(limit);
    }
}

fn catch_panics() {
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if let Some(log) = LOG.get() {
            let thread = std::thread::current();
            let text = panic_text(
                thread.name().unwrap_or("unnamed"),
                info.location().map(ToString::to_string).as_deref(),
                info.payload_as_str(),
            );
            log.add(Level::Error, &text);
            // The program may end right after this.
            log.writer.flush(Duration::from_secs(2));
        }
        before(info);
    }));
}

fn panic_text(thread: &str, place: Option<&str>, message: Option<&str>) -> String {
    format!(
        "Panic in thread '{thread}' at {}: {}",
        place.unwrap_or("an unknown place"),
        message.unwrap_or("(no message)")
    )
}
