//! The thread that writes the file, and the queue in front of it.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use crate::files::{Limits, append};
use crate::line::{Level, Line};

/// Lines that wait (for the disk, or for a folder to write to).
const WAITING: usize = 5000;
const WAITING_BYTES: usize = 2 * 1024 * 1024;
/// One append.
const BATCH_BYTES: usize = 256 * 1024;
/// After a failed write.
const RETRY: Duration = Duration::from_secs(5);

#[derive(Default)]
struct Queue {
    lines: VecDeque<String>,
    bytes: usize,
    /// Lines thrown away since the last one written.
    lost: u64,
    logs: Option<PathBuf>,
    /// Try again now: a new folder, or somebody waits in `flush`.
    hurry: bool,
    writing: bool,
    /// Writes tried, successful or not.
    tries: u64,
    /// The last one was not.
    failed: bool,
}

impl Queue {
    fn shrink(&mut self) {
        while self.lines.len() > WAITING || self.bytes > WAITING_BYTES {
            let Some(gone) = self.lines.pop_front() else {
                break;
            };
            self.bytes -= gone.len();
            self.lost += 1;
        }
    }

    fn take_batch(&mut self) -> Vec<String> {
        let mut batch = Vec::new();
        let mut bytes = 0;
        while bytes < BATCH_BYTES
            && let Some(line) = self.lines.pop_front()
        {
            bytes += line.len();
            self.bytes -= line.len();
            batch.push(line);
        }
        batch
    }

    fn put_back(&mut self, batch: Vec<String>) {
        for line in batch.into_iter().rev() {
            self.bytes += line.len();
            self.lines.push_front(line);
        }
        self.shrink();
    }
}

#[derive(Default)]
struct Shared {
    queue: Mutex<Queue>,
    /// Something for the thread to do.
    work: Condvar,
    /// A write was tried.
    tried: Condvar,
}

impl Shared {
    fn queue(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

pub(crate) struct Writer {
    who: String,
    shared: Arc<Shared>,
}

impl Writer {
    pub(crate) fn start(who: String) -> Self {
        let shared = Arc::new(Shared::default());
        let (own, name) = (Arc::clone(&shared), who.clone());
        // Without the thread the lines stay in memory (and are dropped when
        // too many): never a reason to stop the program.
        let _ = std::thread::Builder::new()
            .name("log".to_owned())
            .spawn(move || write_forever(&own, &name, Limits::default()));
        Self { who, shared }
    }

    pub(crate) fn give(&self, line: &Line) {
        let text = line.in_file(&self.who);
        let mut queue = self.shared.queue();
        queue.bytes += text.len();
        queue.lines.push_back(text);
        queue.shrink();
        drop(queue);
        self.shared.work.notify_one();
    }

    pub(crate) fn set_dir(&self, logs: Option<PathBuf>) {
        let mut queue = self.shared.queue();
        queue.logs = logs;
        queue.hurry = true;
        drop(queue);
        self.shared.work.notify_one();
    }

    pub(crate) fn flush(&self, limit: Duration) {
        let until = Instant::now() + limit;
        let mut queue = self.shared.queue();
        // A write already running may miss the newest lines, and it may
        // fail: one that starts now decides.
        let enough = queue.tries + 1 + u64::from(queue.writing);
        queue.hurry = true;
        self.shared.work.notify_one();
        loop {
            let done = !queue.writing && queue.lines.is_empty();
            let failed = queue.failed && !queue.writing && queue.tries >= enough;
            if queue.logs.is_none() || done || failed {
                return;
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return;
            }
            queue = self
                .shared
                .tried
                .wait_timeout(queue, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }
}

fn write_forever(shared: &Shared, who: &str, limits: Limits) {
    let mut told = false;
    loop {
        let mut queue = shared.queue();
        let since = Instant::now();
        loop {
            let ready = queue.logs.is_some() && !queue.lines.is_empty();
            if ready && (queue.hurry || !queue.failed || since.elapsed() >= RETRY) {
                break;
            }
            queue = if ready {
                let left = RETRY.saturating_sub(since.elapsed());
                shared
                    .work
                    .wait_timeout(queue, left)
                    .unwrap_or_else(PoisonError::into_inner)
                    .0
            } else {
                shared
                    .work
                    .wait(queue)
                    .unwrap_or_else(PoisonError::into_inner)
            };
        }
        let Some(logs) = queue.logs.clone() else {
            continue;
        };
        queue.hurry = false;
        queue.writing = true;
        let batch = queue.take_batch();
        let lost = std::mem::take(&mut queue.lost);
        drop(queue);

        let mut text = String::new();
        if lost > 0 {
            text = Line::new(
                0,
                Level::Warning,
                &format!("{lost} older lines were lost: the log could not be written in time"),
            )
            .in_file(who);
        }
        text.extend(batch.iter().map(String::as_str));
        let result = append(&logs, &text, limits);

        let mut queue = shared.queue();
        queue.writing = false;
        queue.tries += 1;
        queue.failed = result.is_err();
        if queue.failed {
            queue.lost += lost;
            queue.put_back(batch);
        }
        drop(queue);
        shared.tried.notify_all();

        match result {
            Ok(()) => told = false,
            // Said once, in the panel. Without a configuration folder there
            // is nothing wrong: this is a first launch.
            Err(error) if !told && logs.parent().is_some_and(std::path::Path::is_dir) => {
                told = true;
                if let Some(log) = crate::LOG.get() {
                    let text = format!("The log file cannot be written: {error}");
                    log.add(Level::Warning, &text);
                }
            }
            Err(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::{LOG_DIR_NAME, current_file};

    const SOON: Duration = Duration::from_secs(5);

    fn line(number: u64) -> Line {
        Line::new(number, Level::Info, &format!("line {number}"))
    }

    #[test]
    fn lines_wait_for_the_folder_and_then_arrive_in_order() {
        let dir = tempfile::tempdir().expect("temp");
        let config = dir.path().join("config");
        let logs = config.join(LOG_DIR_NAME);
        let writer = Writer::start("test".into());
        writer.give(&line(1));
        // No folder yet: returns at once.
        writer.flush(SOON);
        writer.set_dir(Some(logs.clone()));
        writer.give(&line(2));
        let before = Instant::now();
        writer.flush(SOON);
        assert!(
            before.elapsed() < SOON,
            "a write that fails is not waited for"
        );
        assert!(!config.exists());

        std::fs::create_dir(&config).expect("mkdir");
        writer.give(&line(3));
        writer.flush(SOON);
        let text = std::fs::read_to_string(current_file(&logs)).expect("log");
        let ends: Vec<&str> = text
            .lines()
            .map(|l| l.rsplit("] ").next().expect("text"))
            .collect();
        assert_eq!(ends, ["line 1", "line 2", "line 3"]);
    }

    #[test]
    fn a_folder_that_cannot_be_written_costs_neither_time_nor_memory() {
        let dir = tempfile::tempdir().expect("temp");
        // A file where the folder should be.
        std::fs::write(dir.path().join(LOG_DIR_NAME), "x").expect("write");
        let writer = Writer::start("test".into());
        writer.set_dir(Some(dir.path().join(LOG_DIR_NAME)));
        let before = Instant::now();
        for number in 0..20_000 {
            writer.give(&line(number));
        }
        assert!(before.elapsed() < Duration::from_secs(10));
        let queue = writer.shared.queue();
        assert!(queue.lines.len() <= WAITING);
        assert!(queue.lost > 0);
        drop(queue);

        // The disk is back: the newest lines and how many were lost.
        std::fs::remove_file(dir.path().join(LOG_DIR_NAME)).expect("rm");
        writer.flush(SOON);
        let text =
            std::fs::read_to_string(current_file(&dir.path().join(LOG_DIR_NAME))).expect("log");
        assert!(text.contains("older lines were lost"));
        assert!(text.trim_end().ends_with("line 19999"));
    }
}
