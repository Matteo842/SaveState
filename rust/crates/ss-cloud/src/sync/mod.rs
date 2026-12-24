//! Sync between the local backup folder and the cloud.
//!
//! [`plan`] is a pure function: it compares what is here with what is there
//! and returns a [`SyncPlan`]. [`execute`] runs a plan with a provider. The
//! plan is tested with case tables, without network. [`compare`] counts what
//! a plan would find in one folder, for the list of the Cloud panel.
//!
//! What 3.x does, and what 4.0 keeps:
//! - "Upload" (button, periodic sync, sync at startup, after an automatic
//!   backup): local backups go up, never down. A file with the same name
//!   and size is already there. After an automatic backup only the newest
//!   backup goes up (`latest_only`).
//! - "Download" (button): remote backups come down into
//!   `<backup folder>/<folder>/`, a file with the same name and size is
//!   skipped, a different size replaces the local file.
//! - "Max backups in the cloud" keeps the newest N per folder;
//!   "max cloud storage" stops uploads above the limit.
//!
//! What 4.0 does better (each with a `differs_from_3x_*` test):
//! - The order of backups comes from the time in their name, not from the
//!   time of the remote file (which is the upload time): 3.x could delete a
//!   newer backup uploaded from another PC and keep an older one.
//! - Locked backups always go up, are never deleted from the cloud and do
//!   not count, as for the local rotation.
//! - A backup that the rotation would delete right away is not uploaded.
//! - The rotation also runs after an automatic backup's upload (3.x only
//!   at the next full sync).
//! - The storage limit is checked for every upload, also the automatic
//!   ones, against the size after the upload (3.x: only before a manual
//!   upload, on Google Drive, with the size before it).
//! - Remote folders are the profiles' backup folders (3.x periodic sync
//!   used profile names, which differ for renamed profiles, and tried to
//!   upload groups).

mod compare;
mod execute;
mod plan;
mod select;

pub use compare::{Comparison, compare};
pub use execute::{ActionOutcome, ExecuteOptions, SyncReport, execute};
pub use plan::{
    Action, Direction, LocalBackup, LocalFolder, LockState, SkipReason, Skipped, StorageLimit,
    SyncPlan, SyncPolicy, plan,
};
pub use select::{SyncSelection, local_folder, sync_folders};
