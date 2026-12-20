//! What the scheduler would do, and when: for `savestate-cli auto-backup
//! status` and, later, the GUI.

use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusView {
    pub profiles: Vec<ProfileStatus>,
    pub cloud: CloudStatus,
    /// The process list can be read on this system (`None`: not read yet).
    pub process_list: Option<bool>,
    /// Waiting after a wake-up until this time (RFC 3339, UTC).
    pub held_until: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileStatus {
    pub id: String,
    pub name: String,
    /// `interval_changed`, `interval_fixed` or `process_close`.
    pub mode: &'static str,
    pub interval_minutes: u64,
    pub process_names: Vec<String>,
    pub sync_online: bool,
    pub next: NextRun,
    /// Whether the saves changed since the last backup, when looked at
    /// (the status command looks; a running scheduler looks at the
    /// interval).
    pub changed: Option<bool>,
}

/// When the next automatic backup can happen. Times are RFC 3339, UTC.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum NextRun {
    /// The saves are looked at then; backed up if they changed.
    CheckAt { at: String },
    /// When one of the processes closes. `running`: seen now (`None`: the
    /// list could not be read).
    OnGameClose { running: Option<bool> },
    /// "When the game closes" without a process name: never runs (3.x did
    /// the same, with a warning in the log only).
    NoProcessNames,
    /// A backup is wanted: waiting for the saves to be quiet.
    WaitingForQuiet,
    /// A backup is wanted, tried again then.
    RetryAt { at: String },
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudStatus {
    pub startup_sync: bool,
    /// The periodic sync interval in hours, when on.
    pub periodic_hours: Option<f64>,
    /// The next automatic sync.
    pub next_sync: Option<String>,
    /// Backup folders waiting for an upload, and when.
    pub pending_uploads: Vec<(String, String)>,
}
