//! The SaveState backup format: zip archives compatible with 3.x and the
//! Android app, the `savestate/manifest.json` manifest, writing through a
//! temporary file with verification, listing and rotation.
//!
//! Restore (preflight, staging, Zip Slip protection) comes next, in the
//! same crate. Every intended difference from 3.x is named in a test.

mod error;
mod layout;
mod listing;
mod manifest;
mod name;
mod writer;

pub use error::{ArchiveError, UnreadableFile};
pub use layout::{PlannedFile, SourcePlan, plan_sources};
pub use listing::{BackupFile, RotationReport, list_backups, remove_stale_temporary_files, rotate};
pub use manifest::{
    FileEntry, Handler, MANIFEST_PATH, MANIFEST_SCHEMA, MAX_MANIFEST_BYTES, Manifest,
    ManifestError, SourceEntry, SourceKind, current_platform, manifest_to_json, parse_manifest,
};
pub use name::{
    BACKUP_EXTENSION, BACKUP_PREFIX, TEMPORARY_SUFFIX, backup_file_name, is_backup_file_name,
    is_temporary_file_name, time_in_name,
};
pub use writer::{
    APP_NAME, ArchiveWriter, BackupRequest, NoObserver, Observer, UnreadablePolicy, WrittenBackup,
    write_backup,
};
