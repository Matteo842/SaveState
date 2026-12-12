//! Errors of the engine. Like the other crates, they carry data, not user
//! text: the GUI and the CLI write their own messages.

use std::io;
use std::path::PathBuf;

use ss_archive::{ArchiveError, RestoreError, UnreadableFile};
use ss_model::ProfileId;

use crate::handler::MissingHandler;

/// The backup folder of the settings cannot be used.
#[derive(Debug, thiserror::Error)]
pub enum BackupFolderError {
    #[error("the backup folder is not a full path: {0:?}")]
    NotAbsolute(PathBuf),
    #[error("cannot use the backup folder {path}: {source}")]
    Unusable {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
}

/// Why no backup plan could be made at all.
#[derive(Debug, thiserror::Error)]
pub enum PlanError {
    #[error("no profile was chosen")]
    NoProfiles,
    #[error(transparent)]
    BackupFolder(BackupFolderError),
}

/// Why one profile cannot be backed up or restored. Nothing has been
/// written when one of these is returned.
#[derive(Debug, thiserror::Error)]
pub enum ProfileError {
    #[error("no profile with id {0}")]
    UnknownProfile(ProfileId),
    /// A group was given where a profile with saves is needed.
    #[error("this is a group, not a profile with saves")]
    IsAGroup,
    /// A group inside a group (the profile file allows it, 3.x ignores it).
    #[error("a group inside a group is not backed up")]
    NestedGroup,
    #[error("the group has no profiles")]
    EmptyGroup,
    #[error("the {} handler comes in a later version", .0.as_str())]
    HandlerMissing(MissingHandler),
    #[error(transparent)]
    BackupFolder(BackupFolderError),
    /// Every missing path is listed, not only the first one.
    #[error("{} save path(s) not found", .0.len())]
    PathsMissing(Vec<PathBuf>),
    #[error("cannot use the save path {path}: {source}")]
    Path {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    /// 3.x checks this only in the "Backup" button, and as text (bug 8).
    #[error("the save path {path} is inside the backup folder {backup_folder}")]
    InsideBackupFolder {
        path: PathBuf,
        backup_folder: PathBuf,
    },
    /// The backups would end up inside their own source (3.x never checks).
    #[error("the backup folder {backup_folder} is inside the save path {path}")]
    ContainsBackupFolder {
        path: PathBuf,
        backup_folder: PathBuf,
    },
    #[error(transparent)]
    Sources(ArchiveError),
    #[error("{} file(s) could not be read", .0.len())]
    Unreadable(Vec<UnreadableFile>),
    #[error("there is no file to back up")]
    NoFiles,
    #[error("the saves take {bytes} bytes, over the limit of {limit} bytes")]
    TooBig { bytes: u64, limit: u64 },
    #[error("{available} bytes free on the disk of {folder}, {needed} needed")]
    NotEnoughSpace {
        folder: PathBuf,
        available: u64,
        needed: u64,
    },
    /// 3.x stops the backup in this case too.
    #[error("cannot read the free space of {folder}: {source}")]
    SpaceUnknown {
        folder: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("the profile has no backup")]
    NoBackup,
    #[error("cannot read the backups in {path}: {source}")]
    List {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error(transparent)]
    Restore(RestoreError),
}
