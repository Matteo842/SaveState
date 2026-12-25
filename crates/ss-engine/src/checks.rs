//! Checks shared by backup and restore. They only read the disk.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use ss_archive::{is_inside, physical_path};

use crate::context::AppContext;
use crate::error::{BackupFolderError, ProfileError};

/// Free space kept on the disk after a backup: `config.MIN_FREE_SPACE_GB`
/// of 3.x (2 GB, counted as 2 × 1024³ bytes as 3.x does).
pub const FREE_SPACE_MARGIN: u64 = 2 * 1024 * 1024 * 1024;

/// The backup folder with links resolved. It may not exist yet.
pub(crate) fn backup_folder(ctx: &AppContext) -> Result<PathBuf, BackupFolderError> {
    let folder = &ctx.settings.backup_base_dir;
    if !folder.is_absolute() {
        return Err(BackupFolderError::NotAbsolute(folder.clone()));
    }
    physical_path(folder).map_err(|source| BackupFolderError::Unusable {
        path: folder.clone(),
        source,
    })
}

/// No save path inside the backup folder, and the backup folder inside no
/// save path. Paths are compared part by part after resolving links, so
/// `D:\Backup2` is not inside `D:\Backup` (3.x compares text, bug 8).
pub(crate) fn check_overlap(paths: &[PathBuf], backup_folder: &Path) -> Result<(), ProfileError> {
    for path in paths {
        let real = physical_path(path).map_err(|source| ProfileError::Path {
            path: path.clone(),
            source,
        })?;
        if is_inside(&real, backup_folder) {
            return Err(ProfileError::InsideBackupFolder {
                path: path.clone(),
                backup_folder: backup_folder.to_path_buf(),
            });
        }
        if is_inside(backup_folder, &real) {
            return Err(ProfileError::ContainsBackupFolder {
                path: path.clone(),
                backup_folder: backup_folder.to_path_buf(),
            });
        }
    }
    Ok(())
}

/// The paths that do not exist. A path that exists but cannot be opened is
/// not missing: the backup reports it as unreadable.
pub(crate) fn missing_paths(paths: &[PathBuf]) -> Vec<PathBuf> {
    paths
        .iter()
        .filter(|path| {
            fs::metadata(path).is_err_and(|error| error.kind() == io::ErrorKind::NotFound)
        })
        .cloned()
        .collect()
}

/// Enough space for `bytes` plus [`FREE_SPACE_MARGIN`] on the disk that
/// will hold `profile_dir`. The size before compression is used, so the
/// estimate is on the safe side.
pub(crate) fn check_free_space(
    ctx: &AppContext,
    profile_dir: &Path,
    bytes: u64,
) -> Result<(), ProfileError> {
    // The profile folder is created by the backup; measure the nearest
    // folder that exists (3.x creates the folder already here).
    let mut folder = profile_dir;
    while !folder.exists() {
        match folder.parent() {
            Some(parent) => folder = parent,
            None => break,
        }
    }
    let available =
        ctx.disk
            .available_space(folder)
            .map_err(|source| ProfileError::SpaceUnknown {
                folder: folder.to_path_buf(),
                source,
            })?;
    let needed = bytes.saturating_add(FREE_SPACE_MARGIN);
    if available < needed {
        return Err(ProfileError::NotEnoughSpace {
            folder: folder.to_path_buf(),
            available,
            needed,
        });
    }
    Ok(())
}
