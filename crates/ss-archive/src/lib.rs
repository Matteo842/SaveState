//! The SaveState backup format: zip archives compatible with 3.x and the
//! Android app, the `savestate/manifest.json` manifest, writing through a
//! temporary file with verification, listing, rotation, and restore
//! (checks first, then extraction next to the saves, then swap with undo).
//!
//! Every intended difference from 3.x is named in a test.

mod error;
mod layout;
mod layout_3x;
mod listing;
mod manifest;
mod name;
mod paths;
mod restore;
mod restore_plan;
mod writer;

pub use error::{ArchiveError, RestoreError, RollbackProblem, UnreadableFile};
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
pub use paths::{is_inside, physical_path, same_file};
pub use restore::{PENDING_PREFIX, PREVIOUS_PREFIX, RestoreReport, restore};
pub use restore_plan::{Mapping, RestorePlan, RestoreTarget, TargetContents, plan_restore};
pub use writer::{
    APP_NAME, ArchiveWriter, BackupRequest, NoObserver, Observer, UnreadablePolicy, WrittenBackup,
    write_backup,
};
