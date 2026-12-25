//! Backup and restore orchestration. Every trigger (button, Backup All,
//! group, desktop shortcut, controller, auto-backup, command line) goes
//! through the same functions, so the checks are the same everywhere:
//!
//! - [`plan_backup`] checks the profiles and writes nothing;
//!   [`run_backup`] writes the archives, then rotates.
//! - [`plan_profile_restore`] / [`plan_latest_restore`] check a restore;
//!   [`run_restore`] runs it. [`plan_loose_restore`] checks a zip that
//!   belongs to no profile, from its manifest.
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
mod loose;
mod pcsx2;
mod restore;
mod select;
mod xemu;
mod ymir;

pub use backup::{
    BackupDone, BackupJob, BackupOptions, BackupPlan, JobOutcome, MissingPaths, Rotation, Trigger,
    plan_backup, run_backup,
};
pub use checks::FREE_SPACE_MARGIN;
pub use context::{AppContext, Clock, Disk, Programs, SystemClock, SystemDisk, UnknownPrograms};
pub use error::{BackupFolderError, LooseArchiveError, PlanError, ProfileError, RestoreFailure};
pub use handler::{MissingHandler, SaveHandler};
pub use loose::{plan_loose_restore, read_archive_manifest};
pub use pcsx2::Pcsx2Restore;
pub use restore::{
    Destination, LatestRestorePlan, ListedBackup, ProfileRestore, RestoreJob, RestoreWarning,
    list_profile_backups, plan_latest_restore, plan_profile_restore, run_restore,
};
pub use select::Skipped;
/// The error inside [`ProfileError::Card`].
pub use ss_ps2mc::CardError;
/// The error inside [`XemuError::Disk`].
pub use ss_xemu::Error as XemuDiskError;
pub use xemu::{XemuDisk, XemuError, XemuRestore, xemu_disk};
pub use ymir::{YmirError, YmirRestore};
