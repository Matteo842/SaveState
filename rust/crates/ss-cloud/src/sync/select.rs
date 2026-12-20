//! Which folders a sync covers, and what is in them here.

use std::io;
use std::path::Path;

use jiff::tz::TimeZone;
use ss_archive::list_backups;
use ss_model::{FolderName, ProfileSet};
use ss_store::LockedBackups;

use crate::provider::RemoteFolder;
use crate::sync::plan::{LocalBackup, LocalFolder, LockState};

/// "Sync all profiles" in the cloud settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncSelection {
    /// Ticked (the 3.x default): every profile.
    All,
    /// Unticked: only the profiles that already have a folder in the cloud.
    /// 3.x did the same thing in both cases (bug 22,
    /// `cloud_panel.py:4746-4749`).
    AlreadyInCloud,
}

impl SyncSelection {
    pub fn from_setting(sync_all_profiles: bool) -> Self {
        if sync_all_profiles {
            Self::All
        } else {
            Self::AlreadyInCloud
        }
    }
}

/// The backup folders a periodic sync (or sync at startup) uploads, with
/// the profile name each belongs to, in profile order, each folder once.
/// Groups have no folder of their own: their members are profiles of the
/// list and are synced as such.
pub fn sync_folders(
    profiles: &ProfileSet,
    remote: &[RemoteFolder],
    selection: SyncSelection,
) -> Vec<(FolderName, String)> {
    let mut out: Vec<(FolderName, String)> = Vec::new();
    for profile in &profiles.profiles {
        let Some(saves) = profile.as_saves() else {
            continue;
        };
        let folder = &saves.backup_folder;
        if out.iter().any(|(f, _)| f == folder) {
            continue;
        }
        if selection == SyncSelection::AlreadyInCloud
            && !remote.iter().any(|r| r.name == folder.as_str())
        {
            continue;
        }
        out.push((folder.clone(), profile.name.clone()));
    }
    out
}

/// The backups of `<backup_root>/<folder>` and the lock of `profile_name`
/// (`None` for a folder no profile uses yet).
///
/// # Errors
/// The folder exists but cannot be read.
pub fn local_folder(
    backup_root: &Path,
    folder: &FolderName,
    profile_name: Option<&str>,
    locked: &LockedBackups,
    time_zone: &TimeZone,
) -> io::Result<LocalFolder> {
    let backups = list_backups(&backup_root.join(folder.as_str()), time_zone)?
        .into_iter()
        .map(|b| LocalBackup {
            name: b.file_name,
            size: b.size,
            time: b.time,
        })
        .collect();
    let lock = match (locked, profile_name) {
        (LockedBackups::Unreadable(_), _) => LockState::Unknown,
        (_, Some(name)) => match locked.of(name).and_then(Path::file_name) {
            Some(file) => LockState::Locked(file.to_string_lossy().into_owned()),
            None => LockState::None,
        },
        (_, None) => LockState::None,
    };
    Ok(LocalFolder {
        folder: folder.clone(),
        backups,
        lock,
    })
}

#[cfg(test)]
mod tests;
