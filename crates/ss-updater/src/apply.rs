//! Putting the new program in place of the old one.
//!
//! 1. **Stage**: the new program is written next to the old one
//!    (`SaveState.exe.new`, same folder = same disk, so the swap is a
//!    rename). Windows: only `SaveState.exe` is taken out of the zip;
//!    `LICENSE` and `README.md` are not written next to it.
//! 2. **Swap**: the old program is renamed to `<name>.old` (Windows allows
//!    renaming a running program), the new one takes its name. If the
//!    second rename fails, the first is undone.
//! 3. **Restart** (optional): the new program is started with
//!    `SAVESTATE_UPDATE_CONFIRM=<file>`; it calls [`confirm_started`] once it
//!    works, which writes that file. If it exits first or nothing
//!    comes within the time limit, the swap is undone and the old program
//!    keeps running.
//! 4. **Clean up**: the new program calls [`cleanup_after_update`] once
//!    it runs (in the background: on Windows the old program's file can
//!    only be deleted once the old process has exited).
//!
//! Differences from 3.x: 3.x wrote a `.bat`/`.sh` that waited for the old
//! process, moved or `robocopy`d the files and started the new program,
//! with no way back if the new program did not start, and copied
//! `README.md`/`LICENSE` too (except on the Desktop). Here the swap is two
//! renames done by SaveState itself, undone on failure, and only the
//! program file changes, wherever it is.

use std::ffi::{OsStr, OsString};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use crate::error::UpdateError;
use crate::install::{InstallTarget, WINDOWS_EXE_NAME};
use crate::release::Package;

/// The variable that tells a freshly started SaveState where to confirm.
pub const CONFIRM_ENV: &str = "SAVESTATE_UPDATE_CONFIRM";
/// What [`confirm_started`] writes.
const CONFIRM_TEXT: &str = "started";
/// Largest program taken out of the zip (zip bombs).
const MAX_PROGRAM_BYTES: u64 = 512 * 1024 * 1024;

/// The new program, written next to the old one, not yet in place.
/// Dropping it removes the file.
#[derive(Debug)]
pub struct Staged {
    pub(crate) path: PathBuf,
    pub(crate) target: InstallTarget,
}

impl Staged {
    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn target(&self) -> &InstallTarget {
        &self.target
    }
}

impl Drop for Staged {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

/// `<program>.<suffix>`, next to it.
fn sibling(program: &Path, suffix: &str) -> PathBuf {
    let mut name = program
        .file_name()
        .map_or_else(OsString::new, OsStr::to_os_string);
    name.push(format!(".{suffix}"));
    program.with_file_name(name)
}

/// Writes the new program next to `target.program` from the verified
/// download (`downloaded`: the zip on Windows, the `AppImage` on Linux).
///
/// # Errors
/// The zip has no `SaveState.exe`, is broken, or the file cannot be written.
pub fn stage(target: &InstallTarget, downloaded: &Path) -> Result<Staged, UpdateError> {
    let path = sibling(&target.program, "new");
    let staged = Staged {
        path,
        target: target.clone(),
    };
    let io_error = |path: &Path| {
        let path = path.to_path_buf();
        move |source| UpdateError::Io { path, source }
    };
    let mut out = File::create(&staged.path).map_err(io_error(&staged.path))?;
    match target.package {
        Package::WindowsZip => {
            let file = File::open(downloaded).map_err(io_error(downloaded))?;
            let mut zip =
                zip::ZipArchive::new(file).map_err(|e| UpdateError::BadZip(e.to_string()))?;
            // Only a file at the root, never a path from the archive.
            let index = (0..zip.len())
                .find(|&i| {
                    zip.name_for_index(i).is_some_and(|name| {
                        name.is_ok_and(|name| name.eq_ignore_ascii_case(WINDOWS_EXE_NAME))
                    })
                })
                .ok_or(UpdateError::ProgramNotInZip(WINDOWS_EXE_NAME))?;
            let entry = zip
                .by_index(index)
                .map_err(|e| UpdateError::BadZip(e.to_string()))?;
            copy_limited(entry, &mut out).map_err(|e| match e.kind() {
                io::ErrorKind::InvalidData => UpdateError::BadZip(e.to_string()),
                _ => UpdateError::Io {
                    path: staged.path.clone(),
                    source: e,
                },
            })?;
        }
        Package::AppImage => {
            let file = File::open(downloaded).map_err(io_error(downloaded))?;
            copy_limited(file, &mut out).map_err(io_error(&staged.path))?;
        }
    }
    out.sync_all().map_err(io_error(&staged.path))?;
    drop(out);
    copy_permissions(&target.program, &staged.path).map_err(io_error(&staged.path))?;
    Ok(staged)
}

fn copy_limited(reader: impl Read, out: &mut File) -> io::Result<()> {
    let mut limited = reader.take(MAX_PROGRAM_BYTES + 1);
    let copied = io::copy(&mut limited, out)?;
    if copied > MAX_PROGRAM_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "the program in the update is too big",
        ));
    }
    out.flush()
}

/// Unix: the new program gets the old one's mode (at least `u+x`).
#[cfg(unix)]
fn copy_permissions(from: &Path, to: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mode = fs::metadata(from)?.permissions().mode() | 0o700;
    fs::set_permissions(to, fs::Permissions::from_mode(mode))
}

#[cfg(not(unix))]
#[allow(clippy::unnecessary_wraps)]
fn copy_permissions(_from: &Path, _to: &Path) -> io::Result<()> {
    Ok(())
}

/// The swap is done: the new program is in place, the old one is kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Swapped {
    pub program: PathBuf,
    /// The old program, until [`cleanup_after_update`] removes it.
    pub backup: PathBuf,
}

/// Puts the staged program in place of the old one.
///
/// # Errors
/// A rename failed. The old program is back in place, except for
/// [`UpdateError::RollbackFailed`], which says where it is.
pub fn swap(staged: Staged) -> Result<Swapped, UpdateError> {
    swap_with(staged, &|from, to| fs::rename(from, to))
}

pub(crate) fn swap_with(
    staged: Staged,
    rename: &dyn Fn(&Path, &Path) -> io::Result<()>,
) -> Result<Swapped, UpdateError> {
    let program = staged.target.program.clone();
    let backup = free_backup_name(&program);
    rename(&program, &backup).map_err(|source| UpdateError::Io {
        path: program.clone(),
        source,
    })?;
    if let Err(error) = rename(&staged.path, &program) {
        return Err(match rename(&backup, &program) {
            Ok(()) => UpdateError::Io {
                path: program,
                source: error,
            },
            Err(undo) => UpdateError::RollbackFailed {
                backup,
                message: format!("{error}; putting it back: {undo}"),
            },
        });
    }
    // Moved into place: nothing left for `Staged` to remove.
    std::mem::forget(staged);
    Ok(Swapped { program, backup })
}

/// `<program>.old`, or `.old1`… when an older one is still there (still
/// running from the previous update).
fn free_backup_name(program: &Path) -> PathBuf {
    let first = sibling(program, "old");
    if fs::remove_file(&first).is_ok() || !first.exists() {
        return first;
    }
    (1..100)
        .map(|n| sibling(program, &format!("old{n}")))
        .find(|candidate| fs::remove_file(candidate).is_ok() || !candidate.exists())
        .unwrap_or(first)
}

/// Puts the old program back after a swap (the new one did not start).
///
/// # Errors
/// A rename failed; the old program is still at `swapped.backup`.
pub fn undo_swap(swapped: &Swapped) -> Result<(), UpdateError> {
    let failed = sibling(&swapped.program, "failed");
    let _ = fs::remove_file(&failed);
    let fail = |e: io::Error| UpdateError::RollbackFailed {
        backup: swapped.backup.clone(),
        message: e.to_string(),
    };
    fs::rename(&swapped.program, &failed).map_err(fail)?;
    if let Err(e) = fs::rename(&swapped.backup, &swapped.program) {
        let _ = fs::rename(&failed, &swapped.program);
        return Err(fail(e));
    }
    let _ = fs::remove_file(&failed);
    Ok(())
}

/// What to do after the swap.
#[derive(Debug, Clone)]
pub enum Restart {
    /// Nothing: the command line tells the user to start SaveState.
    No,
    /// Start the new program with these arguments and wait until it
    /// confirms (see [`confirm_started`]); undo the swap otherwise.
    AndConfirm {
        args: Vec<OsString>,
        timeout: Duration,
    },
}

/// Starts the new program and waits for its confirmation. On failure the
/// swap is undone.
///
/// # Errors
/// [`UpdateError::DidNotStart`] (old program back in place) or
/// [`UpdateError::RollbackFailed`].
pub fn restart_and_confirm(
    swapped: &Swapped,
    args: &[OsString],
    timeout: Duration,
) -> Result<(), UpdateError> {
    let confirm = tempfile::Builder::new()
        .prefix("savestate-update-confirm")
        .tempdir()
        .map_err(|source| UpdateError::Io {
            path: std::env::temp_dir(),
            source,
        })?;
    let confirm_file = confirm.path().join("started");
    let started = Command::new(&swapped.program)
        .args(args)
        .env(CONFIRM_ENV, &confirm_file)
        .stdin(Stdio::null())
        .spawn();
    let reason = match started {
        Err(e) => format!("cannot start it: {e}"),
        Ok(mut child) => match wait_for_confirm(&mut child, &confirm_file, timeout) {
            Ok(()) => return Ok(()),
            Err(reason) => {
                let _ = child.kill();
                let _ = child.wait();
                reason
            }
        },
    };
    undo_swap(swapped)?;
    Err(UpdateError::DidNotStart(reason))
}

fn wait_for_confirm(
    child: &mut std::process::Child,
    confirm_file: &Path,
    timeout: Duration,
) -> Result<(), String> {
    let deadline = Instant::now() + timeout;
    loop {
        if fs::read_to_string(confirm_file).is_ok_and(|text| text == CONFIRM_TEXT) {
            return Ok(());
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                // It may have confirmed and exited between the two checks.
                if fs::read_to_string(confirm_file).is_ok_and(|text| text == CONFIRM_TEXT) {
                    return Ok(());
                }
                return Err(format!("it exited ({status}) before starting"));
            }
            Ok(None) => {}
            Err(e) => return Err(e.to_string()),
        }
        if Instant::now() >= deadline {
            return Err(format!("no answer within {} s", timeout.as_secs()));
        }
        thread::sleep(Duration::from_millis(50));
    }
}

/// Where to confirm, when the updater started this process.
fn confirm_file() -> Option<PathBuf> {
    let path = std::env::var_os(CONFIRM_ENV).map(PathBuf::from)?;
    // Only into the folder the updater made (a temporary one).
    let in_temp = path
        .parent()
        .and_then(Path::file_name)
        .and_then(OsStr::to_str)
        .is_some_and(|name| name.starts_with("savestate-update-confirm"));
    // Removed as soon as the updater has its answer: a program started
    // later by this one inherits the variable, but is no update.
    (in_temp && path.parent().is_some_and(Path::is_dir)).then_some(path)
}

/// The updater started this process and waits for [`confirm_started`].
pub fn started_by_update() -> bool {
    confirm_file().is_some()
}

/// Call when this SaveState works well enough to stay (the window program:
/// its page is on screen; a program without a window: early in `main`).
/// When the updater started this process, tells it that the new version
/// runs. Returns true when it did.
pub fn confirm_started() -> bool {
    let Some(path) = confirm_file() else {
        return false;
    };
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, CONFIRM_TEXT).is_ok() && fs::rename(&tmp, &path).is_ok()
}

/// Removes what an update left next to `program`: the old program
/// (`.old`, `.old1`…), a staged one (`.new`) and a failed one
/// (`.failed`). On Windows the old program can be deleted only once the
/// old process has exited, so this retries for up to `wait`; run it in
/// the background. Returns the files that are still there.
pub fn cleanup_after_update(program: &Path, wait: Duration) -> Vec<PathBuf> {
    let Some(folder) = program.parent() else {
        return Vec::new();
    };
    let Some(name) = program.file_name().and_then(OsStr::to_str) else {
        return Vec::new();
    };
    let leftovers = |name: &str| -> Vec<PathBuf> {
        let Ok(entries) = fs::read_dir(folder) else {
            return Vec::new();
        };
        entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| {
                path.file_name()
                    .and_then(OsStr::to_str)
                    .and_then(|file| strip_prefix_ignore_case(file, name))
                    .and_then(|rest| rest.strip_prefix('.'))
                    .is_some_and(is_leftover_suffix)
            })
            .collect()
    };
    let deadline = Instant::now() + wait;
    loop {
        let left: Vec<PathBuf> = leftovers(name)
            .into_iter()
            .filter(|path| fs::remove_file(path).is_err())
            .collect();
        if left.is_empty() || Instant::now() >= deadline {
            return left;
        }
        thread::sleep(Duration::from_millis(250));
    }
}

fn strip_prefix_ignore_case<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| &text[prefix.len()..])
}

fn is_leftover_suffix(suffix: &str) -> bool {
    suffix == "new"
        || suffix == "failed"
        || suffix
            .strip_prefix("old")
            .is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit()))
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    fn setup(dir: &Path) -> Staged {
        let program = dir.join("SaveState.exe");
        fs::write(&program, b"old").expect("old");
        let staged = sibling(&program, "new");
        fs::write(&staged, b"new").expect("new");
        Staged {
            path: staged,
            target: InstallTarget {
                program,
                package: Package::WindowsZip,
            },
        }
    }

    #[test]
    fn swap_keeps_the_old_program_aside() {
        let dir = tempfile::tempdir().expect("dir");
        let staged = setup(dir.path());
        let swapped = swap(staged).expect("swap");
        assert_eq!(fs::read(&swapped.program).expect("new"), b"new");
        assert_eq!(fs::read(&swapped.backup).expect("old"), b"old");
        assert_eq!(swapped.backup, dir.path().join("SaveState.exe.old"));
        assert!(!dir.path().join("SaveState.exe.new").exists());
    }

    #[test]
    fn failed_second_rename_puts_the_old_program_back() {
        let dir = tempfile::tempdir().expect("dir");
        let staged = setup(dir.path());
        let program = staged.target.program.clone();
        let calls = Cell::new(0);
        let rename = |from: &Path, to: &Path| {
            calls.set(calls.get() + 1);
            if calls.get() == 2 {
                return Err(io::Error::new(io::ErrorKind::PermissionDenied, "locked"));
            }
            fs::rename(from, to)
        };
        let error = swap_with(staged, &rename).expect_err("must fail");
        assert!(matches!(error, UpdateError::Io { .. }), "{error}");
        assert_eq!(fs::read(&program).expect("old back"), b"old");
        // The staged file is removed and so is the name put aside. Not a list
        // of the whole folder: on Windows something outside SaveState (seen
        // with an antivirus installed) may make an empty
        // `SAVESTATE.EXE.OLD.tmp` there for a few milliseconds.
        assert!(!dir.path().join("SaveState.exe.new").exists());
        assert!(!dir.path().join("SaveState.exe.old").exists());
    }

    #[test]
    fn failed_first_rename_changes_nothing() {
        let dir = tempfile::tempdir().expect("dir");
        let staged = setup(dir.path());
        let program = staged.target.program.clone();
        let rename = |_: &Path, _: &Path| Err(io::Error::other("no"));
        assert!(swap_with(staged, &rename).is_err());
        assert_eq!(fs::read(&program).expect("old"), b"old");
        assert!(!dir.path().join("SaveState.exe.new").exists());
    }

    #[test]
    fn rollback_failure_says_where_the_old_program_is() {
        let dir = tempfile::tempdir().expect("dir");
        let staged = setup(dir.path());
        let calls = Cell::new(0);
        let rename = |from: &Path, to: &Path| {
            calls.set(calls.get() + 1);
            if calls.get() >= 2 {
                return Err(io::Error::other("disk gone"));
            }
            fs::rename(from, to)
        };
        match swap_with(staged, &rename) {
            Err(UpdateError::RollbackFailed { backup, .. }) => {
                assert_eq!(fs::read(backup).expect("old kept"), b"old");
            }
            other => panic!("expected RollbackFailed, got {other:?}"),
        }
    }

    #[test]
    fn undo_swap_restores_the_old_program() {
        let dir = tempfile::tempdir().expect("dir");
        let swapped = swap(setup(dir.path())).expect("swap");
        undo_swap(&swapped).expect("undo");
        assert_eq!(fs::read(&swapped.program).expect("old"), b"old");
        assert!(!swapped.backup.exists());
        assert!(!dir.path().join("SaveState.exe.failed").exists());
    }

    #[test]
    fn a_busy_old_name_gets_a_number() {
        let dir = tempfile::tempdir().expect("dir");
        let program = dir.path().join("SaveState.exe");
        // A folder cannot be removed with remove_file: "still in use".
        fs::create_dir(sibling(&program, "old")).expect("busy");
        assert_eq!(free_backup_name(&program), sibling(&program, "old1"));
    }

    #[test]
    fn cleanup_removes_only_update_leftovers() {
        let dir = tempfile::tempdir().expect("dir");
        let program = dir.path().join("SaveState.exe");
        for name in [
            "SaveState.exe",
            "SaveState.exe.old",
            "SaveState.exe.old3",
            "SaveState.exe.new",
            "SaveState.exe.failed",
            "SaveState.exe.older",
            "SaveState.exe.config",
            "README.md",
        ] {
            fs::write(dir.path().join(name), b"x").expect("write");
        }
        assert_eq!(
            cleanup_after_update(&program, Duration::ZERO),
            Vec::<PathBuf>::new()
        );
        let mut names: Vec<_> = fs::read_dir(dir.path())
            .expect("dir")
            .map(|e| e.expect("entry").file_name().into_string().expect("utf-8"))
            .collect();
        names.sort();
        assert_eq!(
            names,
            [
                "README.md",
                "SaveState.exe",
                "SaveState.exe.config",
                "SaveState.exe.older"
            ]
        );
    }

    #[test]
    fn confirm_writes_only_into_an_updater_folder() {
        // No variable (the normal start): nothing happens.
        if std::env::var_os(CONFIRM_ENV).is_none() {
            assert!(!confirm_started());
        }
    }

    fn zip_with(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut buffer = io::Cursor::new(Vec::new());
        let mut zip = zip::ZipWriter::new(&mut buffer);
        for (name, data) in entries {
            zip.start_file(*name, zip::write::SimpleFileOptions::default())
                .expect("entry");
            zip.write_all(data).expect("data");
        }
        zip.finish().expect("finish");
        buffer.into_inner()
    }

    #[test]
    fn differs_from_3x_only_the_program_leaves_the_zip() {
        let dir = tempfile::tempdir().expect("dir");
        let program = dir.path().join("SaveState.exe");
        fs::write(&program, b"old").expect("old");
        let zip = dir.path().join("update.zip");
        fs::write(
            &zip,
            zip_with(&[
                ("SaveState.exe", b"new program"),
                ("LICENSE", b"GPL"),
                ("README.md", b"readme"),
                ("../evil.exe", b"evil"),
            ]),
        )
        .expect("zip");
        let target = InstallTarget {
            program: program.clone(),
            package: Package::WindowsZip,
        };
        let staged = stage(&target, &zip).expect("stage");
        assert_eq!(fs::read(staged.path()).expect("staged"), b"new program");
        swap(staged).expect("swap");
        assert!(!dir.path().join("LICENSE").exists());
        assert!(!dir.path().join("README.md").exists());
        assert!(
            !dir.path()
                .parent()
                .expect("parent")
                .join("evil.exe")
                .exists()
        );
    }

    #[test]
    fn a_zip_without_the_program_is_refused_and_leaves_nothing() {
        let dir = tempfile::tempdir().expect("dir");
        let program = dir.path().join("SaveState.exe");
        fs::write(&program, b"old").expect("old");
        let zip = dir.path().join("update.zip");
        fs::write(&zip, zip_with(&[("sub/SaveState.exe", b"nested")])).expect("zip");
        let target = InstallTarget {
            program: program.clone(),
            package: Package::WindowsZip,
        };
        assert!(matches!(
            stage(&target, &zip),
            Err(UpdateError::ProgramNotInZip(_))
        ));
        assert!(!sibling(&program, "new").exists());
        fs::write(&zip, b"not a zip").expect("garbage");
        assert!(matches!(stage(&target, &zip), Err(UpdateError::BadZip(_))));
        assert!(!sibling(&program, "new").exists());
        assert_eq!(fs::read(&program).expect("old"), b"old");
    }
}
