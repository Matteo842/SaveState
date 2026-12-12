//! Backup and restore orchestration. Every trigger (button, Backup All,
//! group, desktop shortcut, controller, auto-backup, command line) goes
//! through the same functions, so the checks are the same everywhere:
//!
//! - [`plan_backup`] checks the profiles and writes nothing;
//!   [`run_backup`] writes the archives, then rotates.
//! - [`plan_profile_restore`] / [`plan_latest_restore`] check a restore;
//!   [`run_restore`] runs it.
//!
//! Everything the engine reads comes from an [`AppContext`], so tests run
//! on temporary folders with a fixed clock and a fake disk.
//!
//! Every intended difference from 3.x is named in a test.

mod backup;
mod checks;
mod context;
mod error;
mod handler;
mod restore;
mod select;

pub use backup::{
    BackupDone, BackupJob, BackupOptions, BackupPlan, JobOutcome, MissingPaths, Rotation, Trigger,
    plan_backup, run_backup,
};
pub use checks::FREE_SPACE_MARGIN;
pub use context::{AppContext, Clock, Disk, SystemClock, SystemDisk};
pub use error::{BackupFolderError, PlanError, ProfileError};
pub use handler::{MissingHandler, SaveHandler};
pub use restore::{
    LatestRestorePlan, ListedBackup, ProfileRestore, RestoreWarning, list_profile_backups,
    plan_latest_restore, plan_profile_restore, run_restore,
};
pub use select::Skipped;
