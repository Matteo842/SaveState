//! Atomic file writes, as `core/safe_json.py` in 3.x: the new content goes to
//! a temporary file in the same folder, is flushed to disk, then replaces the
//! old file in one step. A crash or a failed write leaves the old file as it was.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

/// How many times the final rename is tried when another program (antivirus,
/// `OneDrive`, an editor) holds the file for a moment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Retry {
    pub attempts: u32,
    pub pause: Duration,
}

impl Retry {
    /// Same values as `write_json_safely` in 3.x.
    pub const DEFAULT: Self = Self {
        attempts: 5,
        pause: Duration::from_millis(100),
    };
}

impl Default for Retry {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Writes `bytes` to `path` without ever leaving a half-written file.
///
/// # Errors
/// The temporary file cannot be written, or the rename still fails after the
/// retries. The old file is then untouched and the temporary file removed.
pub fn write_atomic(path: &Path, bytes: &[u8], retry: Retry) -> io::Result<()> {
    write_atomic_with(path, bytes, retry, &mut |from, to| fs::rename(from, to))
}

/// [`write_atomic`] with the rename step given by the caller, so tests can
/// make it fail or stop before it.
pub(crate) fn write_atomic_with(
    path: &Path,
    bytes: &[u8],
    retry: Retry,
    rename: &mut dyn FnMut(&Path, &Path) -> io::Result<()>,
) -> io::Result<()> {
    let temp = temp_path_for(path);
    let result =
        write_temp(&temp, bytes).and_then(|()| rename_with_retry(&temp, path, retry, rename));
    match result {
        Ok(()) => {
            sync_parent_dir(path);
            Ok(())
        }
        Err(error) => {
            // The old file is untouched; only the temporary file goes away.
            let _ = fs::remove_file(&temp);
            Err(error)
        }
    }
}

/// `<name>.<8 random hex digits>.tmp` in the same folder (as 3.x).
fn temp_path_for(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    let random = uuid::Uuid::new_v4().simple().to_string();
    name.push(format!(".{}.tmp", &random[..8]));
    path.with_file_name(name)
}

fn write_temp(temp: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = OpenOptions::new().write(true).create_new(true).open(temp)?;
    file.write_all(bytes)?;
    file.sync_all()
}

fn rename_with_retry(
    temp: &Path,
    path: &Path,
    retry: Retry,
    rename: &mut dyn FnMut(&Path, &Path) -> io::Result<()>,
) -> io::Result<()> {
    let mut attempt = 1;
    loop {
        match rename(temp, path) {
            Ok(()) => return Ok(()),
            Err(error) if attempt < retry.attempts && is_transient(&error) => {
                thread::sleep(retry.pause);
                attempt += 1;
            }
            Err(error) => return Err(error),
        }
    }
}

/// Errors that usually go away after a moment: access denied (3.x retries on
/// `PermissionError`), and on Windows "file in use by another process" and
/// "part of the file is locked".
fn is_transient(error: &io::Error) -> bool {
    error.kind() == io::ErrorKind::PermissionDenied
        || (cfg!(windows) && matches!(error.raw_os_error(), Some(32 | 33)))
}

/// On Linux the rename itself reaches the disk only when the folder is
/// flushed too. Best effort: the new file is already complete either way.
fn sync_parent_dir(path: &Path) {
    #[cfg(unix)]
    if let Some(parent) = path.parent()
        && let Ok(dir) = fs::File::open(parent)
    {
        let _ = dir.sync_all();
    }
    #[cfg(not(unix))]
    let _ = path;
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    const NO_PAUSE: Retry = Retry {
        attempts: 5,
        pause: Duration::ZERO,
    };

    fn files_in(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .expect("read dir")
            .map(|entry| {
                entry
                    .expect("entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        names.sort();
        names
    }

    fn denied() -> io::Error {
        io::Error::from(io::ErrorKind::PermissionDenied)
    }

    #[test]
    fn writes_and_replaces_without_leaving_temporary_files() {
        let root = tempfile::tempdir().expect("temp dir");
        let path = root.path().join("settings.json");
        write_atomic(&path, b"first", NO_PAUSE).expect("first write");
        write_atomic(&path, b"second", NO_PAUSE).expect("second write");
        assert_eq!(fs::read(&path).expect("read"), b"second");
        assert_eq!(files_in(root.path()), ["settings.json"]);
    }

    #[test]
    fn a_crash_before_the_rename_leaves_the_old_file_intact() {
        let root = tempfile::tempdir().expect("temp dir");
        let path = root.path().join("game_save_profiles.json");
        fs::write(&path, b"old content").expect("old file");

        // The program stops right after writing the temporary file: the
        // rename never happens and nothing cleans up.
        write_atomic_with(&path, b"new content", NO_PAUSE, &mut |_, _| Ok(())).expect("no rename");

        assert_eq!(fs::read(&path).expect("read"), b"old content");
        let names = files_in(root.path());
        assert_eq!(names.len(), 2, "{names:?}");
        let temp = &names[1];
        assert!(
            temp.starts_with("game_save_profiles.json.") && temp.strip_suffix(".tmp").is_some()
        );
    }

    #[test]
    fn a_failed_rename_keeps_the_old_file_and_removes_the_temporary_one() {
        let root = tempfile::tempdir().expect("temp dir");
        let path = root.path().join("settings.json");
        fs::write(&path, b"old content").expect("old file");

        let error = write_atomic_with(&path, b"new", NO_PAUSE, &mut |_, _| {
            Err(io::Error::other("disk full"))
        })
        .expect_err("must fail");

        assert_eq!(error.to_string(), "disk full");
        assert_eq!(fs::read(&path).expect("read"), b"old content");
        assert_eq!(files_in(root.path()), ["settings.json"]);
    }

    #[test]
    fn a_file_held_for_a_moment_by_another_program_is_retried() {
        let root = tempfile::tempdir().expect("temp dir");
        let path = root.path().join("settings.json");
        let calls = Cell::new(0);

        write_atomic_with(&path, b"new", NO_PAUSE, &mut |from, to| {
            calls.set(calls.get() + 1);
            if calls.get() < 3 {
                Err(denied())
            } else {
                fs::rename(from, to)
            }
        })
        .expect("third attempt works");

        assert_eq!(calls.get(), 3);
        assert_eq!(fs::read(&path).expect("read"), b"new");
    }

    #[test]
    fn retries_stop_after_the_last_attempt() {
        let root = tempfile::tempdir().expect("temp dir");
        let path = root.path().join("settings.json");
        fs::write(&path, b"old content").expect("old file");
        let calls = Cell::new(0);

        let error = write_atomic_with(&path, b"new", NO_PAUSE, &mut |_, _| {
            calls.set(calls.get() + 1);
            Err(denied())
        })
        .expect_err("must fail");

        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(calls.get(), NO_PAUSE.attempts);
        assert_eq!(fs::read(&path).expect("read"), b"old content");
        assert_eq!(files_in(root.path()), ["settings.json"]);
    }

    #[test]
    fn other_errors_are_not_retried() {
        let root = tempfile::tempdir().expect("temp dir");
        let path = root.path().join("settings.json");
        let calls = Cell::new(0);

        write_atomic_with(&path, b"new", NO_PAUSE, &mut |_, _| {
            calls.set(calls.get() + 1);
            Err(io::Error::from(io::ErrorKind::NotFound))
        })
        .expect_err("must fail");

        assert_eq!(calls.get(), 1);
    }
}
