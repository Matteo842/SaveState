//! The backups of one profile folder: listing, rotation and removal of
//! temporary files left by a crash.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use jiff::civil::DateTime;
use jiff::tz::TimeZone;

use crate::name::{is_backup_file_name, is_temporary_file_name, time_in_name};

/// A finished backup found in a profile folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupFile {
    pub path: PathBuf,
    pub file_name: String,
    /// Local time in the name; the time of the file only for a name without
    /// a valid stamp (renamed by hand).
    pub time: DateTime,
    pub size: u64,
}

/// The backups in `profile_dir`, newest first. A missing folder has none.
/// Only `Backup_*.zip` files count (as 3.x): a `.zip.tmp` still being
/// written and any other file are left out.
///
/// The order comes from the time in the name. 3.x sorts by the time of the
/// file, which a copy or a cloud download can change.
///
/// # Errors
/// The folder exists but cannot be read.
pub fn list_backups(profile_dir: &Path, time_zone: &TimeZone) -> io::Result<Vec<BackupFile>> {
    let entries = match fs::read_dir(profile_dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut backups = Vec::new();
    for entry in entries {
        let entry = entry?;
        let Some(file_name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if !is_backup_file_name(&file_name) {
            continue;
        }
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        if !metadata.is_file() {
            continue;
        }
        let time = time_in_name(&file_name)
            .or_else(|| local_time(metadata.modified().ok()?, time_zone))
            .unwrap_or_default();
        backups.push(BackupFile {
            path: entry.path(),
            file_name,
            time,
            size: metadata.len(),
        });
    }
    backups.sort_by(|a, b| {
        b.time
            .cmp(&a.time)
            .then_with(|| b.file_name.cmp(&a.file_name))
    });
    Ok(backups)
}

fn local_time(time: SystemTime, time_zone: &TimeZone) -> Option<DateTime> {
    let timestamp = jiff::Timestamp::try_from(time).ok()?;
    Some(timestamp.to_zoned_datetime(time_zone.clone()).datetime())
}

/// What a rotation did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RotationReport {
    pub deleted: Vec<PathBuf>,
    /// Backups that should have gone but could not be deleted.
    pub failed: Vec<(PathBuf, String)>,
}

/// Keeps the newest `keep` backups and deletes the older ones.
///
/// - Locked backups (`locked`) do not count and are never deleted (as 3.x).
/// - `just_written` is never deleted and counts as one of the kept ones,
///   even if its name sorts older (a backup copied from a PC whose clock
///   was ahead).
/// - `keep` is at least 1.
///
/// # Errors
/// The folder cannot be read.
pub fn rotate(
    profile_dir: &Path,
    keep: u32,
    locked: &[PathBuf],
    just_written: Option<&Path>,
    time_zone: &TimeZone,
) -> io::Result<RotationReport> {
    let keep = usize::try_from(keep.max(1)).unwrap_or(usize::MAX);
    let is_locked = |path: &Path| locked.iter().any(|lock| same_file(lock, path));
    let is_new = |path: &Path| just_written.is_some_and(|new| same_file(new, path));

    let candidates: Vec<BackupFile> = list_backups(profile_dir, time_zone)?
        .into_iter()
        .filter(|backup| !is_locked(&backup.path))
        .collect();
    let mut kept = usize::from(candidates.iter().any(|backup| is_new(&backup.path)));
    let mut report = RotationReport::default();
    for backup in candidates {
        if is_new(&backup.path) {
            continue;
        }
        if kept < keep {
            kept += 1;
            continue;
        }
        match fs::remove_file(&backup.path) {
            Ok(()) => report.deleted.push(backup.path),
            Err(error) => report.failed.push((backup.path, error.to_string())),
        }
    }
    Ok(report)
}

/// Deletes `Backup_*.zip.tmp` files not changed for `older_than`: what a
/// crash or a power cut left behind. A backup being written right now
/// changes its file all the time, so it is not touched.
pub fn remove_stale_temporary_files(profile_dir: &Path, older_than: Duration) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(profile_dir) else {
        return Vec::new();
    };
    let now = SystemTime::now();
    let mut removed = Vec::new();
    for entry in entries.filter_map(Result::ok) {
        let is_temporary = entry
            .file_name()
            .to_str()
            .is_some_and(is_temporary_file_name);
        let stale = entry
            .metadata()
            .and_then(|metadata| metadata.modified())
            .is_ok_and(|modified| now.duration_since(modified).unwrap_or_default() >= older_than);
        if is_temporary && stale && fs::remove_file(entry.path()).is_ok() {
            removed.push(entry.path());
        }
    }
    removed
}

/// Same file on disk. 3.x compares the paths ignoring case; when both files
/// exist the system decides instead.
fn same_file(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ if cfg!(windows) => {
            a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
        }
        _ => a == b,
    }
}
