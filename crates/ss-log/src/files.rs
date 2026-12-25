//! The files: `<config>/logs/savestate.log` and the older
//! `savestate.1.log` ... `savestate.9.log`, at most 2 MB each: 20 MB are
//! weeks of normal use, and still days with the developer mode on.
//!
//! The window and the command line may write at the same time. Each batch of
//! lines is one append to a file opened just for it, so lines never mix and
//! a file renamed by the other program is simply left behind. Only the one
//! that holds `savestate.lock` renames.

use std::collections::VecDeque;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// The folder in the configuration folder.
pub const LOG_DIR_NAME: &str = "logs";
const CURRENT: &str = "savestate.log";
const LOCK: &str = "savestate.lock";

/// How much may stay on disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Limits {
    pub file_bytes: u64,
    /// Files in all, the one being written included.
    pub files: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            file_bytes: 2 * 1024 * 1024,
            files: 10,
        }
    }
}

/// The file being written: the one to open or to send.
pub fn current_file(logs: &Path) -> PathBuf {
    logs.join(CURRENT)
}

fn older(logs: &Path, number: u32) -> PathBuf {
    logs.join(format!("savestate.{number}.log"))
}

/// Adds `text` to the file. The `logs` folder is made when missing, but not
/// the configuration folder: a first launch leaves nothing behind when the
/// user says no, and an unplugged portable drive is not created anew.
pub(crate) fn append(logs: &Path, text: &str, limits: Limits) -> io::Result<()> {
    match fs::create_dir(logs) {
        Err(error) if error.kind() != io::ErrorKind::AlreadyExists => return Err(error),
        _ => {}
    }
    let path = current_file(logs);
    let len = fs::metadata(&path).map_or(0, |meta| meta.len());
    let more = text.len() as u64;
    if len > 0 && len + more > limits.file_bytes {
        let renamed = rotate(logs, more, limits);
        // The other program is renaming, or a viewer holds the file: go on
        // in the same file for a while, never without an end.
        if renamed.is_err() && len + more > limits.file_bytes.saturating_mul(2) {
            return renamed;
        }
    }
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)?
        .write_all(text.as_bytes())
}

fn rotate(logs: &Path, more: u64, limits: Limits) -> io::Result<()> {
    let lock = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(logs.join(LOCK))?;
    lock.try_lock().map_err(io::Error::from)?;
    // The other program may have done it a moment ago.
    let path = current_file(logs);
    if fs::metadata(&path).map_or(0, |meta| meta.len()) + more <= limits.file_bytes {
        return Ok(());
    }
    let last = limits.files.saturating_sub(1).max(1);
    for number in (1..last).rev() {
        match fs::rename(older(logs, number), older(logs, number + 1)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
    }
    fs::rename(&path, older(logs, 1))
}

/// The last `most` lines of level `ERROR`, the oldest first. Reads only the
/// log files, from the newest back, and stops when it has enough.
///
/// The lines were cleaned when written; they are cleaned again because the
/// file may come from another version (or another hand).
pub fn last_errors(logs: &Path, most: usize) -> Vec<String> {
    let mut found: VecDeque<String> = VecDeque::new();
    let limits = Limits::default();
    let files =
        std::iter::once(current_file(logs)).chain((1..limits.files).map(|n| older(logs, n)));
    for file in files {
        let Some(text) = tail(&file, limits.file_bytes * 2) else {
            continue;
        };
        for line in text.lines().rev() {
            if found.len() >= most {
                return found.into();
            }
            if line.split(" - ").nth(1) == Some("ERROR") {
                found.push_front(crate::redact::clean(line));
            }
        }
    }
    found.into()
}

/// The end of a file, at most `most` bytes of it.
fn tail(path: &Path, most: u64) -> Option<String> {
    let mut file = File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    file.seek(SeekFrom::Start(len.saturating_sub(most))).ok()?;
    let mut bytes = Vec::new();
    file.take(most).read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SMALL: Limits = Limits {
        file_bytes: 1000,
        files: 3,
    };

    fn logs_in(dir: &Path) -> PathBuf {
        dir.join(LOG_DIR_NAME)
    }

    fn on_disk(logs: &Path) -> (usize, u64) {
        let files: Vec<u64> = fs::read_dir(logs)
            .expect("logs")
            .map(|entry| entry.expect("entry").metadata().expect("meta").len())
            .collect();
        (files.len(), files.iter().sum())
    }

    #[test]
    fn the_files_stay_within_their_limit_and_the_newest_lines_stay() {
        let dir = tempfile::tempdir().expect("temp");
        let logs = logs_in(dir.path());
        for number in 0..500 {
            append(
                &logs,
                &format!("line {number:04} {}\n", "x".repeat(30)),
                SMALL,
            )
            .expect("append");
        }
        let (files, bytes) = on_disk(&logs);
        assert_eq!(files, 4, "three logs and the lock");
        assert!(bytes <= 3000, "{bytes}");
        let newest = fs::read_to_string(current_file(&logs)).expect("read");
        assert!(newest.contains("line 0499"));
        assert!(older(&logs, 1).is_file() && older(&logs, 2).is_file());
    }

    #[test]
    fn two_programs_write_whole_lines_and_lose_none() {
        let dir = tempfile::tempdir().expect("temp");
        let logs = logs_in(dir.path());
        let roomy = Limits {
            file_bytes: 20_000,
            files: 10,
        };
        std::thread::scope(|scope| {
            for who in ["window", "cli"] {
                let logs = &logs;
                scope.spawn(move || {
                    for number in 0..400 {
                        let line = format!("{who} {number:04} {}\n", "x".repeat(40));
                        // Another program that holds the lock for a moment
                        // must not cost a line.
                        append(logs, &line, roomy).expect("append");
                    }
                });
            }
        });
        let mut lines = Vec::new();
        for file in std::iter::once(current_file(&logs)).chain((1..10).map(|n| older(&logs, n))) {
            if let Ok(text) = fs::read_to_string(file) {
                lines.extend(text.lines().map(str::to_owned).collect::<Vec<_>>());
            }
        }
        assert_eq!(lines.len(), 800);
        assert!(lines.iter().all(|line| line.ends_with(&"x".repeat(40))));
    }

    #[test]
    fn nothing_is_made_without_the_configuration_folder() {
        let dir = tempfile::tempdir().expect("temp");
        let config = dir.path().join("config");
        assert!(append(&config.join(LOG_DIR_NAME), "x\n", SMALL).is_err());
        assert!(!config.exists());
    }

    #[test]
    fn a_file_that_cannot_be_renamed_stops_growing() {
        let dir = tempfile::tempdir().expect("temp");
        let logs = logs_in(dir.path());
        append(&logs, "first\n", SMALL).expect("append");
        let lock = File::create(logs.join(LOCK)).expect("lock");
        lock.lock().expect("locked");
        let refused = (0..200)
            .filter(|_| append(&logs, &format!("{}\n", "x".repeat(50)), SMALL).is_err())
            .count();
        assert!(refused > 100);
        assert!(fs::metadata(current_file(&logs)).expect("meta").len() <= 2000);
    }

    #[test]
    fn the_last_errors_come_from_all_the_files_and_without_secrets() {
        let dir = tempfile::tempdir().expect("temp");
        let logs = logs_in(dir.path());
        fs::create_dir(&logs).expect("mkdir");
        fs::write(
            older(&logs, 1),
            "2026-12-12 10:00:00,000 - ERROR - [cli 1] oldest\n\
             2026-12-12 10:00:01,000 - ERROR - [cli 1] old password=hunter2Secret\n",
        )
        .expect("write");
        fs::write(
            current_file(&logs),
            "2026-12-12 11:00:00,000 - INFO - [window 2] about - ERROR - words\n\
             2026-12-12 11:00:01,000 - ERROR - [window 2] new\n",
        )
        .expect("write");
        let errors = last_errors(&logs, 2);
        assert_eq!(errors.len(), 2);
        assert!(errors[0].ends_with("old password=***"), "{errors:?}");
        assert!(errors[1].ends_with("new"));
        assert_eq!(last_errors(&dir.path().join("none"), 5).len(), 0);
    }
}
