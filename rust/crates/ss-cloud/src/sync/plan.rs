//! The sync planner: a pure function, no disk, no network.

use std::collections::HashSet;

use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use ss_archive::time_in_name;
use ss_model::FolderName;

use crate::names::{is_safe_remote_name, is_transfer_file};
use crate::provider::{RemoteFile, RemoteFolder};

/// A local backup (from `ss_archive::list_backups`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalBackup {
    pub name: String,
    pub size: u64,
    /// Time in the name, or the file time for a renamed file.
    pub time: DateTime,
}

/// Which backup of the profile is locked (`locked_backups.json`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LockState {
    None,
    /// The file name of the locked backup.
    Locked(String),
    /// `locked_backups.json` cannot be read: nothing may be deleted.
    Unknown,
}

/// The backups of one profile folder here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalFolder {
    pub folder: FolderName,
    /// Any order.
    pub backups: Vec<LocalBackup>,
    pub lock: LockState,
}

/// Which way the files go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// Every local backup goes up (button, periodic sync, sync at startup).
    Upload,
    /// Only the newest local backup goes up (after an automatic backup,
    /// 3.x `latest_only`).
    UploadLatest,
    /// Remote backups come down (button).
    Download,
}

/// "Max cloud storage": the root folder may not grow above `max_bytes`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StorageLimit {
    pub max_bytes: u64,
    /// Size of every file in the root folder now (all folders, not only
    /// the ones being synced).
    pub used_bytes: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SyncPolicy {
    pub direction: Direction,
    /// Backups kept per folder in the cloud, `None` = all.
    pub max_backups: Option<u32>,
    pub storage: Option<StorageLimit>,
    /// To turn remote file times into local times (backup names use the
    /// local time).
    pub time_zone: TimeZone,
}

/// One step of a plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Upload {
        folder: FolderName,
        file: LocalBackup,
        /// Size of the remote file with the same name that is replaced.
        replaces: Option<u64>,
    },
    Download {
        folder: FolderName,
        file: RemoteFile,
        /// A local file with this name (and another size) is replaced.
        replaces: bool,
    },
    /// The cloud rotation.
    DeleteRemote {
        folder: FolderName,
        file: RemoteFile,
    },
}

impl Action {
    pub fn folder(&self) -> &FolderName {
        match self {
            Self::Upload { folder, .. }
            | Self::Download { folder, .. }
            | Self::DeleteRemote { folder, .. } => folder,
        }
    }

    pub fn file_name(&self) -> &str {
        match self {
            Self::Upload { file, .. } => &file.name,
            Self::Download { file, .. } | Self::DeleteRemote { file, .. } => &file.name,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkipReason {
    /// Older than the backups kept in the cloud: it would be uploaded and
    /// deleted right away.
    RotatedAway,
    /// The upload would go above "max cloud storage".
    StorageLimit,
    /// A remote folder or file name that cannot exist here.
    UnsafeName,
    /// `locked_backups.json` cannot be read: no cloud rotation for this
    /// folder.
    LocksUnreadable,
}

impl SkipReason {
    /// A stable code for the GUI.
    pub fn code(self) -> &'static str {
        match self {
            Self::RotatedAway => "rotatedAway",
            Self::StorageLimit => "storageLimit",
            Self::UnsafeName => "unsafeName",
            Self::LocksUnreadable => "locksUnreadable",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skipped {
    pub folder: String,
    pub file: Option<String>,
    pub reason: SkipReason,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SyncPlan {
    /// Uploads (newest first), then the deletions, folder by folder; or the
    /// downloads.
    pub actions: Vec<Action>,
    pub skipped: Vec<Skipped>,
    /// Backups already the same on both sides.
    pub unchanged: usize,
}

impl SyncPlan {
    pub fn is_empty(&self) -> bool {
        self.actions.is_empty()
    }

    /// Bytes to send.
    pub fn upload_bytes(&self) -> u64 {
        self.actions
            .iter()
            .map(|action| match action {
                Action::Upload { file, .. } => file.size,
                _ => 0,
            })
            .sum()
    }

    /// Bytes to receive.
    pub fn download_bytes(&self) -> u64 {
        self.actions
            .iter()
            .map(|action| match action {
                Action::Download { file, .. } => file.size,
                _ => 0,
            })
            .sum()
    }
}

/// Decides what to move.
///
/// - Upload: one entry of `local` per folder to send; `remote` is the
///   listing of the root folder (folders not in `local` are ignored).
/// - Download: one entry of `remote` per folder to fetch; `local` holds what
///   is already here (missing folders count as empty).
pub fn plan(local: &[LocalFolder], remote: &[RemoteFolder], policy: &SyncPolicy) -> SyncPlan {
    match policy.direction {
        Direction::Download => plan_download(local, remote),
        Direction::Upload | Direction::UploadLatest => plan_upload(local, remote, policy),
    }
}

fn plan_download(local: &[LocalFolder], remote: &[RemoteFolder]) -> SyncPlan {
    let mut out = SyncPlan::default();
    for folder in remote {
        let Some(name) = FolderName::from_stored(&folder.name) else {
            out.skipped.push(Skipped {
                folder: folder.name.clone(),
                file: None,
                reason: SkipReason::UnsafeName,
            });
            continue;
        };
        let here = local.iter().find(|l| l.folder == name);
        let mut files: Vec<&RemoteFile> = folder.files.iter().collect();
        files.sort_by(|a, b| b.name.cmp(&a.name));
        for file in files {
            if !is_safe_remote_name(&file.name) {
                out.skipped.push(Skipped {
                    folder: folder.name.clone(),
                    file: Some(file.name.clone()),
                    reason: SkipReason::UnsafeName,
                });
                continue;
            }
            if !is_transfer_file(&file.name) {
                continue;
            }
            let existing = here.and_then(|l| l.backups.iter().find(|b| b.name == file.name));
            match existing {
                Some(backup) if backup.size == file.size => out.unchanged += 1,
                other => out.actions.push(Action::Download {
                    folder: name.clone(),
                    file: file.clone(),
                    replaces: other.is_some(),
                }),
            }
        }
    }
    out
}

/// A backup in the pool of the cloud rotation.
struct Ranked<'a> {
    name: &'a str,
    time: DateTime,
}

fn plan_upload(local: &[LocalFolder], remote: &[RemoteFolder], policy: &SyncPolicy) -> SyncPlan {
    let mut excluded: HashSet<(String, String)> = HashSet::new();
    loop {
        let out = plan_upload_once(local, remote, policy, &excluded);
        let Some(limit) = policy.storage else {
            return out;
        };
        let mut projected = i128::from(limit.used_bytes);
        for action in &out.actions {
            match action {
                Action::Upload { file, replaces, .. } => {
                    projected += i128::from(file.size) - i128::from(replaces.unwrap_or(0));
                }
                Action::DeleteRemote { file, .. } => projected -= i128::from(file.size),
                Action::Download { .. } => {}
            }
        }
        if projected <= i128::from(limit.max_bytes) {
            return finish_storage_skips(out, local, &excluded);
        }
        // Too big: leave out the oldest upload and plan again (the rotation
        // must then keep the remote backup that upload would have replaced).
        let oldest = out
            .actions
            .iter()
            .filter_map(|action| match action {
                Action::Upload { folder, file, .. } => Some((folder, file)),
                _ => None,
            })
            .min_by(|a, b| {
                a.1.time
                    .cmp(&b.1.time)
                    .then_with(|| a.1.name.cmp(&b.1.name))
            });
        match oldest {
            Some((folder, file)) => {
                excluded.insert((folder.as_str().to_owned(), file.name.clone()));
            }
            None => return finish_storage_skips(out, local, &excluded),
        }
    }
}

fn finish_storage_skips(
    mut out: SyncPlan,
    local: &[LocalFolder],
    excluded: &HashSet<(String, String)>,
) -> SyncPlan {
    // In the order of the folders, newest first, for a stable report.
    for folder in local {
        let mut names: Vec<&LocalBackup> = folder
            .backups
            .iter()
            .filter(|b| excluded.contains(&(folder.folder.as_str().to_owned(), b.name.clone())))
            .collect();
        names.sort_by(|a, b| b.time.cmp(&a.time).then_with(|| b.name.cmp(&a.name)));
        for backup in names {
            out.skipped.push(Skipped {
                folder: folder.folder.as_str().to_owned(),
                file: Some(backup.name.clone()),
                reason: SkipReason::StorageLimit,
            });
        }
    }
    out
}

fn plan_upload_once(
    local: &[LocalFolder],
    remote: &[RemoteFolder],
    policy: &SyncPolicy,
    excluded: &HashSet<(String, String)>,
) -> SyncPlan {
    let mut out = SyncPlan::default();
    for folder in local {
        let there = remote.iter().find(|r| r.name == folder.folder.as_str());
        let remote_backups: Vec<&RemoteFile> = there.map_or_else(Vec::new, |r| {
            r.files
                .iter()
                .filter(|f| is_transfer_file(&f.name))
                .collect()
        });

        let mut candidates: Vec<&LocalBackup> = folder.backups.iter().collect();
        candidates.sort_by(|a, b| b.time.cmp(&a.time).then_with(|| b.name.cmp(&a.name)));
        if policy.direction == Direction::UploadLatest {
            candidates.truncate(1);
        }
        candidates
            .retain(|b| !excluded.contains(&(folder.folder.as_str().to_owned(), b.name.clone())));

        let mut uploads = Vec::new();
        for backup in candidates {
            match remote_backups.iter().find(|r| r.name == backup.name) {
                Some(same) if same.size == backup.size => out.unchanged += 1,
                existing => uploads.push((backup, existing.map(|r| r.size))),
            }
        }

        let mut deletes = Vec::new();
        if let Some(keep) = policy.max_backups {
            match &folder.lock {
                LockState::Unknown => out.skipped.push(Skipped {
                    folder: folder.folder.as_str().to_owned(),
                    file: None,
                    reason: SkipReason::LocksUnreadable,
                }),
                lock => {
                    let locked = match lock {
                        LockState::Locked(name) => Some(name.as_str()),
                        _ => None,
                    };
                    let kept =
                        rotation_keeps(&remote_backups, &uploads, locked, keep, &policy.time_zone);
                    uploads.retain(|(backup, _)| {
                        // The locked one goes up whatever its age: it is
                        // the backup somebody wants to be sure of.
                        let keep_it = locked == Some(backup.name.as_str())
                            || kept.contains(backup.name.as_str());
                        if !keep_it {
                            out.skipped.push(Skipped {
                                folder: folder.folder.as_str().to_owned(),
                                file: Some(backup.name.clone()),
                                reason: SkipReason::RotatedAway,
                            });
                        }
                        keep_it
                    });
                    deletes = remote_backups
                        .iter()
                        .filter(|r| {
                            Some(r.name.as_str()) != locked && !kept.contains(r.name.as_str())
                        })
                        .copied()
                        .collect();
                }
            }
        }

        for (backup, replaces) in uploads {
            out.actions.push(Action::Upload {
                folder: folder.folder.clone(),
                file: backup.clone(),
                replaces,
            });
        }
        for file in deletes {
            out.actions.push(Action::DeleteRemote {
                folder: folder.folder.clone(),
                file: file.clone(),
            });
        }
    }
    out
}

/// Names kept by the cloud rotation: the newest `keep` of the remote
/// backups plus the planned uploads, by the time in their name. The locked
/// backup is not among them: it does not count, always goes up and is never
/// deleted (as `ss_archive::rotate`).
fn rotation_keeps<'a>(
    remote: &[&'a RemoteFile],
    uploads: &[(&'a LocalBackup, Option<u64>)],
    locked: Option<&str>,
    keep: u32,
    time_zone: &TimeZone,
) -> HashSet<&'a str> {
    let mut pool: Vec<Ranked<'a>> = Vec::new();
    for file in remote {
        pool.push(Ranked {
            name: &file.name,
            time: time_of_remote(file, time_zone).unwrap_or_default(),
        });
    }
    for (backup, _) in uploads {
        if !pool.iter().any(|r| r.name == backup.name) {
            pool.push(Ranked {
                name: &backup.name,
                time: backup.time,
            });
        }
    }
    pool.retain(|r| Some(r.name) != locked);
    pool.sort_by(|a, b| b.time.cmp(&a.time).then_with(|| b.name.cmp(a.name)));
    let keep = usize::try_from(keep.max(1)).unwrap_or(usize::MAX);
    pool.into_iter().take(keep).map(|r| r.name).collect()
}

/// Time in the name, else the server's time in local time; `None` when
/// neither is known.
pub(super) fn time_of_remote(file: &RemoteFile, time_zone: &TimeZone) -> Option<DateTime> {
    time_in_name(&file.name).or_else(|| {
        file.modified
            .map(|ts| ts.to_zoned_datetime(time_zone.clone()).datetime())
    })
}

#[cfg(test)]
mod tests;
