//! Finding, reading and writing the SaveState configuration.
//!
//! - [`ConfigLocation::resolve`] decides the folder: `--config-dir`, portable
//!   (pointer next to the program), or `AppData`.
//! - [`ConfigStore`] reads `settings.json` and `game_save_profiles.json` and
//!   saves them: lock between processes, copy of the 3.x files into
//!   `backup-v3/` before the first change, atomic write, then the
//!   `.savestate` mirror in the backup folder.
//! - [`read_locked_backups`] reads the 3.x `locked_backups.json`, for the
//!   rotation.
//!
//! Parsing and the data types are in `ss-model`; this crate only deals with
//! files and folders. Every intended difference from 3.x is named in a test.

mod atomic;
mod backup_v3;
mod changes;
mod env;
mod location;
mod locked;
mod mirror;
mod stamp;
mod store;

pub use atomic::{Retry, write_atomic};
pub use backup_v3::{BACKUP_V3_DIR_NAME, FILES_3X, FOLDERS_3X, SafetyCopy, backup_3x_files};
pub use changes::json_changes;
pub use env::{
    APP_DIR_NAME, DEFAULT_BACKUP_DIR_NAME, Env, default_backup_dir, windows_default_backup_dir,
};
pub use location::{
    BACKUP_CONFIG_DIR_NAME, ConfigLocation, LocationError, LocationKind, LocationNote,
    PORTABLE_POINTER_FILE_NAME, portable_pointer_path,
};
pub use locked::{LOCKED_BACKUPS_FILE_NAME, LockedBackups, read_locked_backups};
pub use stamp::{file_stamp, iso_stamp};
pub use store::{
    APP_NAME, ConfigStore, FileStatus, LOCK_FILE_NAME, MirrorOutcome, SaveReport, StoreError,
};
