//! What the scheduler needs from the program that hosts it: the profiles,
//! and someone who runs the jobs. `ss-service` is the host (the GUI and
//! the command line both run it), so automatic backups go through the same
//! service as every other backup: one job at a time, the same events, the
//! same sandbox.

use std::path::PathBuf;
use std::time::Duration;

use ss_model::{FolderName, ProfileId, ProfileSet};

use crate::missing::MissingRecord;

/// The configuration as it is now.
#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    pub profiles: ProfileSet,
    /// The backup folder (`backup_base_dir`).
    pub backup_root: PathBuf,
    pub cloud: CloudTiming,
}

/// The cloud keys that decide when to sync (`cloud_settings.json`, 3.x
/// keys and meaning).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CloudTiming {
    /// `auto_sync_on_startup`.
    pub startup_sync: bool,
    /// `auto_sync_enabled`.
    pub periodic: bool,
    /// `auto_sync_interval_hours`.
    pub interval_hours: f64,
}

impl Default for CloudTiming {
    /// The 3.x defaults: no automatic sync, 12 hours.
    fn default() -> Self {
        Self {
            startup_sync: false,
            periodic: false,
            interval_hours: 12.0,
        }
    }
}

/// Shortest and longest periodic sync: the range of the 3.x settings
/// panel (1 to 168 hours).
pub const SYNC_INTERVAL_RANGE_HOURS: (f64, f64) = (1.0, 168.0);

impl CloudTiming {
    /// The periodic sync interval, or `None` when it is off. A value written
    /// by hand outside the panel's range is kept inside it (3.x ran a
    /// 0.01-hour value as a 36-second timer).
    pub fn periodic_interval(&self) -> Option<Duration> {
        if !self.periodic {
            return None;
        }
        let (low, high) = SYNC_INTERVAL_RANGE_HOURS;
        let hours = if self.interval_hours.is_finite() {
            self.interval_hours.clamp(low, high)
        } else {
            12.0
        };
        Some(Duration::from_secs_f64(hours * 3600.0))
    }
}

/// How an automatic backup ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackupOutcome {
    Done {
        archive: PathBuf,
    },
    /// Another job runs (a backup or restore started by the user): try
    /// again soon. A backup never runs during a restore.
    Busy,
    /// Not made. `code` names the reason (the service's error codes);
    /// `retry`: the cause can go away by itself (the backup folder is on a
    /// drive that is not plugged in).
    NotDone {
        code: &'static str,
        message: String,
        retry: bool,
    },
}

/// One folder the cloud job could not finish.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CloudFailure {
    pub folder: String,
    pub code: &'static str,
    pub message: String,
}

/// How a cloud job ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CloudOutcome {
    /// Connected and done; `failed` lists what could not be sent.
    Done {
        /// `folder/file` sent.
        uploaded: Vec<String>,
        failed: Vec<CloudFailure>,
    },
    Busy,
    /// The cloud is not set up, or needs the user (sign-in, password,
    /// certificate): no retry until the settings change.
    NeedsSetup {
        code: &'static str,
        message: String,
    },
    /// Could not connect or the server failed (offline, server down): try
    /// again later.
    Failed {
        code: &'static str,
        message: String,
    },
}

/// The program that runs the jobs.
pub trait Host: Send + Sync {
    /// The profiles, the backup folder and the cloud timing, as they are
    /// now. Called at the start and then every minute.
    fn snapshot(&self) -> Snapshot;
    /// One automatic backup of one profile.
    fn backup(&self, profile: ProfileId) -> BackupOutcome;
    /// Uploads the newest backup of each folder (after automatic backups
    /// with "Sync backups online").
    fn upload_latest(&self, folders: &[FolderName]) -> CloudOutcome;
    /// The periodic sync and the sync at startup: uploads what "Sync all
    /// profiles" selects (the 3.x automatic sync only uploads).
    fn sync(&self) -> CloudOutcome;
    /// The missing save folders kept by [`Host::keep_missing`], also by an
    /// earlier run. Asked once.
    fn missing(&self) -> Vec<MissingRecord> {
        Vec::new()
    }
    /// Keeps the missing save folders for the next run, so the user is not
    /// told the same thing at every start.
    fn keep_missing(&self, _records: &[MissingRecord]) {}
}
