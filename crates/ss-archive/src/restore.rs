//! Restore, second half, as in 3.x:
//! 1. every destination is extracted next to itself, into
//!    `.savestate-pending-<random>`; the current saves are not touched;
//! 2. only when everything is extracted, each destination is renamed to
//!    `.savestate-previous-<random>` and the extracted copy takes its place;
//! 3. if a rename fails (often: the game holds a file), the ones already
//!    done are undone and the old saves go back;
//! 4. at the end the old saves are deleted.

use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use sha2::{Digest, Sha256};

use crate::error::{RestoreError, RollbackProblem};
use crate::restore_plan::{Member, RestorePlan, RestoreTarget, TargetContents};
use crate::writer::{Observer, hex};

/// Prefixes of the temporary names, the same as 3.x.
pub const PENDING_PREFIX: &str = ".savestate-pending-";
pub const PREVIOUS_PREFIX: &str = ".savestate-previous-";

const BUFFER_SIZE: usize = 1024 * 1024;
const ATTEMPTS: u32 = 5;
const PAUSE: Duration = Duration::from_millis(100);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestoreReport {
    /// Destinations replaced with the backup.
    pub restored: Vec<PathBuf>,
    /// Destinations left as they were: the backup had nothing for them.
    pub untouched: Vec<PathBuf>,
    pub files: usize,
    pub bytes: u64,
    /// Old saves (`.savestate-previous-...`) that could not be deleted at
    /// the end. The restore worked; they can be deleted by hand.
    pub leftovers: Vec<PathBuf>,
}

/// Runs a plan made by [`crate::plan_restore`].
///
/// # Errors
/// Any error except [`RestoreError::SwapNotUndone`] leaves the saves as
/// they were before the restore.
pub fn restore(
    plan: RestorePlan,
    observer: &mut dyn Observer,
) -> Result<RestoreReport, RestoreError> {
    restore_with(plan, observer, &mut |from, to| {
        retrying(|| fs::rename(from, to))
    })
}

/// `rename` is replaceable so tests can make the swap fail.
pub(crate) fn restore_with(
    mut plan: RestorePlan,
    observer: &mut dyn Observer,
    rename: &mut dyn FnMut(&Path, &Path) -> io::Result<()>,
) -> Result<RestoreReport, RestoreError> {
    let mut progress = Progress {
        done: 0,
        total: plan.bytes(),
    };
    // (target index, extracted copy)
    let mut staged: Vec<(usize, PathBuf)> = Vec::new();
    for (index, target) in plan.targets.iter().enumerate() {
        if target.members.is_empty() {
            continue;
        }
        let result = stage(
            &mut plan.zip,
            target,
            &plan.expected_sha256,
            observer,
            &mut progress,
        )
        .map(|staging| staged.push((index, staging)));
        if let Err((error, partial)) = result {
            // The current saves were not touched: drop what was extracted.
            for staging in staged.iter().map(|(_, path)| path).chain(partial.as_ref()) {
                let _ = remove_path(staging);
            }
            return Err(error);
        }
    }

    let previous = commit(&plan.targets, &staged, rename)?;
    let leftovers = previous
        .into_iter()
        .filter(|path| remove_path(path).is_err())
        .collect();
    let (restored, untouched): (Vec<_>, Vec<_>) = plan
        .targets
        .iter()
        .partition(|target| !target.members.is_empty());
    let destinations = |targets: Vec<&RestoreTarget>| {
        targets
            .into_iter()
            .map(|target| target.destination.clone())
            .collect()
    };
    Ok(RestoreReport {
        restored: destinations(restored),
        untouched: destinations(untouched),
        files: plan.files(),
        bytes: plan.bytes(),
        leftovers,
    })
}

struct Progress {
    done: u64,
    total: u64,
}

/// Extracts one target next to its destination. On error also returns the
/// partial copy, if one was started, so it can be removed.
fn stage(
    zip: &mut zip::ZipArchive<fs::File>,
    target: &RestoreTarget,
    expected: &std::collections::HashMap<String, String>,
    observer: &mut dyn Observer,
    progress: &mut Progress,
) -> Result<PathBuf, (RestoreError, Option<PathBuf>)> {
    let destination = &target.physical;
    let parent = destination.parent().ok_or_else(|| {
        (
            RestoreError::DestinationIsRoot(target.destination.clone()),
            None,
        )
    })?;
    fs::create_dir_all(parent).map_err(|source| (io_error(parent, source), None))?;
    let staging =
        unused_name(parent, PENDING_PREFIX).map_err(|source| (io_error(parent, source), None))?;

    if matches!(target.contents, TargetContents::Folder { .. }) {
        fs::create_dir(&staging).map_err(|source| (io_error(&staging, source), None))?;
    }
    let fail = |error| (error, Some(staging.clone()));
    for member in &target.members {
        let path = member
            .relative
            .iter()
            .fold(staging.clone(), |path, part| path.join(part));
        if member.is_dir {
            fs::create_dir_all(&path).map_err(|source| fail(io_error(&path, source)))?;
            continue;
        }
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder).map_err(|source| fail(io_error(folder, source)))?;
        }
        extract(
            zip,
            member,
            &path,
            expected.get(&member.name),
            observer,
            progress,
        )
        .map_err(fail)?;
    }
    Ok(staging)
}

/// Writes one entry to a new file, checking size, CRC (the zip reader does
/// it at the end of the entry) and, for 4.0 backups, SHA-256.
fn extract(
    zip: &mut zip::ZipArchive<fs::File>,
    member: &Member,
    path: &Path,
    expected_sha256: Option<&String>,
    observer: &mut dyn Observer,
    progress: &mut Progress,
) -> Result<(), RestoreError> {
    let damaged = |detail: String| RestoreError::Damaged {
        entry: member.name.clone(),
        detail,
    };
    let mut entry = zip
        .by_index(member.index)
        .map_err(|error| damaged(error.to_string()))?;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|source| io_error(path, source))?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; BUFFER_SIZE];
    let mut written = 0u64;
    loop {
        if observer.is_cancelled() {
            return Err(RestoreError::Cancelled);
        }
        let read = match entry.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(damaged(error.to_string())),
        };
        file.write_all(&buffer[..read])
            .map_err(|source| io_error(path, source))?;
        hasher.update(&buffer[..read]);
        written += read as u64;
        progress.done += read as u64;
        observer.progress(progress.done, progress.total);
    }
    if written != member.size {
        return Err(damaged(format!(
            "{written} bytes instead of {}",
            member.size
        )));
    }
    if let Some(expected) = expected_sha256
        && !hex(&hasher.finalize()).eq_ignore_ascii_case(expected)
    {
        return Err(damaged("its SHA-256 differs from the manifest".into()));
    }
    file.sync_all().map_err(|source| io_error(path, source))
}

/// Puts every extracted copy in place. On failure undoes what was done.
/// Returns the old saves, to delete.
fn commit(
    targets: &[RestoreTarget],
    staged: &[(usize, PathBuf)],
    rename: &mut dyn FnMut(&Path, &Path) -> io::Result<()>,
) -> Result<Vec<PathBuf>, RestoreError> {
    // (destination, where its old saves went)
    let mut previous: Vec<(PathBuf, PathBuf)> = Vec::new();
    let mut installed: Vec<PathBuf> = Vec::new();
    for (index, staging) in staged {
        let target = &targets[*index];
        let destination = &target.physical;
        let result = install(destination, staging, rename, &mut previous);
        match result {
            Ok(()) => {
                installed.push(destination.clone());
                sync_parent(destination);
            }
            Err(source) => {
                let problems = roll_back(&installed, &previous, staged);
                let destination = target.destination.clone();
                return Err(if problems.is_empty() {
                    RestoreError::Swap {
                        destination,
                        source,
                    }
                } else {
                    RestoreError::SwapNotUndone {
                        destination,
                        source,
                        problems,
                    }
                });
            }
        }
    }
    Ok(previous.into_iter().map(|(_, old)| old).collect())
}

fn install(
    destination: &Path,
    staging: &Path,
    rename: &mut dyn FnMut(&Path, &Path) -> io::Result<()>,
    previous: &mut Vec<(PathBuf, PathBuf)>,
) -> io::Result<()> {
    if fs::symlink_metadata(destination).is_ok() {
        let parent = destination.parent().unwrap_or(destination);
        let old = unused_name(parent, PREVIOUS_PREFIX)?;
        rename(destination, &old)?;
        previous.push((destination.to_path_buf(), old));
    }
    rename(staging, destination)
}

/// Removes the new saves already in place, puts the old ones back, and
/// removes the extracted copies. Returns what could not be done.
fn roll_back(
    installed: &[PathBuf],
    previous: &[(PathBuf, PathBuf)],
    staged: &[(usize, PathBuf)],
) -> Vec<RollbackProblem> {
    let mut problems = Vec::new();
    let mut problem = |path: &Path, detail: String| {
        problems.push(RollbackProblem {
            path: path.to_path_buf(),
            detail,
        });
    };
    for destination in installed.iter().rev() {
        if let Err(error) = remove_path(destination) {
            problem(destination, format!("restored copy not removed: {error}"));
        }
    }
    for (destination, old) in previous.iter().rev() {
        if fs::symlink_metadata(destination).is_ok() {
            problem(
                old,
                format!("old saves kept here: {} is in use", destination.display()),
            );
        } else if let Err(error) = retrying(|| fs::rename(old, destination)) {
            problem(old, format!("old saves kept here: {error}"));
        }
    }
    for (_, staging) in staged {
        if fs::symlink_metadata(staging).is_ok()
            && let Err(error) = remove_path(staging)
        {
            problem(staging, format!("extracted copy not removed: {error}"));
        }
    }
    problems
}

/// `<parent>/<prefix><12 random hex digits>`, not used yet.
fn unused_name(parent: &Path, prefix: &str) -> io::Result<PathBuf> {
    loop {
        let random = uuid::Uuid::new_v4().simple().to_string();
        let path = parent.join(format!("{prefix}{}", &random[..12]));
        match fs::symlink_metadata(&path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(path),
            Err(error) => return Err(error),
            Ok(_) => {}
        }
    }
}

/// Deletes a file or a whole folder; a link is removed, never followed.
fn remove_path(path: &Path) -> io::Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    retrying(|| {
        if metadata.is_dir() {
            fs::remove_dir_all(path)
        } else {
            fs::remove_file(path)
        }
    })
}

/// On Windows an antivirus or the search indexer may hold a file just
/// written for a moment: try again a few times.
fn retrying<T>(mut operation: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    let mut attempt = 1;
    loop {
        match operation() {
            Err(error) if attempt < ATTEMPTS && is_transient(&error) => {
                thread::sleep(PAUSE);
                attempt += 1;
            }
            result => return result,
        }
    }
}

fn is_transient(error: &io::Error) -> bool {
    // 32: sharing violation, 33: lock violation.
    cfg!(windows)
        && (error.kind() == io::ErrorKind::PermissionDenied
            || matches!(error.raw_os_error(), Some(32 | 33)))
}

fn io_error(path: &Path, source: io::Error) -> RestoreError {
    RestoreError::Io {
        path: path.to_path_buf(),
        source,
    }
}

fn sync_parent(path: &Path) {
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
    use super::*;
    use crate::restore_plan::plan_restore;
    use crate::writer::{BackupRequest, NoObserver, UnreadablePolicy, write_backup};
    use ss_model::{CompressionMode, FolderName};

    /// Two folders backed up, then changed. Returns (sources, zip).
    fn two_changed_folders(root: &Path) -> ([PathBuf; 2], PathBuf) {
        let sources = [root.join("saves/Config"), root.join("saves/Saves")];
        for (folder, text) in sources.iter().zip(["options", "slot"]) {
            fs::create_dir_all(folder).expect("create");
            fs::write(folder.join("data.txt"), text).expect("write");
        }
        let folder = FolderName::from_profile_name("Game");
        let profile_dir = root.join("backups/Game");
        let now = "2026-12-12T17:05:50+01:00[+01:00]".parse().expect("time");
        let request = BackupRequest {
            profile_name: "Game",
            folder: &folder,
            profile_dir: &profile_dir,
            sources: &sources,
            compression: CompressionMode::Standard,
            unreadable: UnreadablePolicy::Fail,
            now: &now,
        };
        let archive = write_backup(&request, &mut NoObserver)
            .expect("backup")
            .path;
        for folder in &sources {
            fs::write(folder.join("data.txt"), "changed").expect("write");
            fs::write(folder.join("new.txt"), "new").expect("write");
        }
        (sources, archive)
    }

    fn contents(folder: &Path) -> Vec<(String, String)> {
        let mut found: Vec<(String, String)> = fs::read_dir(folder)
            .expect("read dir")
            .map(|entry| {
                let path = entry.expect("entry").path();
                let name = path
                    .file_name()
                    .expect("name")
                    .to_string_lossy()
                    .into_owned();
                (name, fs::read_to_string(&path).unwrap_or_default())
            })
            .collect();
        found.sort();
        found
    }

    /// Fails the swap at rename number `fail_at` and checks that every
    /// folder is back as it was before the restore.
    fn check_undo(fail_at: usize) {
        let root = tempfile::tempdir().expect("temp dir");
        let (sources, archive) = two_changed_folders(root.path());
        let before: Vec<_> = sources.iter().map(|folder| contents(folder)).collect();
        let plan = plan_restore(&archive, &sources).expect("plan");
        let mut calls = 0;
        let mut rename = |from: &Path, to: &Path| {
            calls += 1;
            if calls == fail_at {
                Err(io::Error::other("held by the game"))
            } else {
                fs::rename(from, to)
            }
        };

        let error = restore_with(plan, &mut NoObserver, &mut rename).expect_err("swap fails");

        assert!(matches!(error, RestoreError::Swap { .. }), "{error}");
        let after: Vec<_> = sources.iter().map(|folder| contents(folder)).collect();
        assert_eq!(after, before);
        let mut names: Vec<String> = fs::read_dir(root.path().join("saves"))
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
        assert_eq!(names, ["Config", "Saves"]);
    }

    // Renames: 1 Config -> previous, 2 copy -> Config, 3 Saves -> previous,
    // 4 copy -> Saves.
    #[test]
    fn a_failed_first_rename_changes_nothing() {
        check_undo(1);
    }

    #[test]
    fn a_failed_copy_puts_the_old_folder_back() {
        check_undo(2);
    }

    #[test]
    fn a_failed_second_folder_puts_the_first_one_back() {
        check_undo(3);
    }

    #[test]
    fn a_failed_last_rename_puts_both_folders_back() {
        check_undo(4);
    }
}
