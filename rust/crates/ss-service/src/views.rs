//! What the GUI receives: plain data, already sorted and summed, serialized
//! to JSON with camelCase names (the TypeScript side mirrors these types in
//! `ui/src/api/types.ts`). Dates are local civil times in ISO form
//! (`2026-12-12T09:20:00`); the page formats them for the user's locale.

use serde::Serialize;

/// The application and its configuration, for the title bar and the log.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    /// Version of the service crate (`4.0.0-alpha.0`).
    pub version: String,
    pub config_dir: String,
    /// `explicit` (`--config-dir`), `portable`, `legacyPortable` or `appData`.
    pub config_location: &'static str,
    /// The sandbox folder every write must stay in, when there is one.
    pub sandbox_root: Option<String>,
    pub backup_dir: String,
    /// `dark` or `light` (`theme` in `settings.json`, default `dark`).
    pub theme: String,
    /// A language code (`it`, `zh_CN`, ...) or `auto`.
    pub language: String,
    /// `show_profile_icons` in `settings.json` (default true).
    pub show_profile_icons: bool,
    /// Things worth a line in the log: broken files, unusable profiles.
    pub problems: Vec<String>,
}

/// One row of the Home table: a profile, or a group with its members.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileRow {
    pub id: String,
    pub name: String,
    pub is_group: bool,
    pub favorite: bool,
    /// The profile note (`profile_notes.json`).
    pub note: Option<String>,
    /// Set when there may be an icon to ask for
    /// (`AppService::profile_icon`); it changes when the icon does. The
    /// list does not look for the icon itself: that would make it wait.
    pub icon: Option<String>,
    /// For a group: the backups of all its members.
    pub backup_count: usize,
    pub last_backup: Option<String>,
    /// Members of a group, in group order. Empty for a profile.
    pub members: Vec<MemberRow>,
    /// Set when 4.0 cannot back this profile up yet (for example
    /// `PCSX2 memory card`): its backups are listed, the buttons say why.
    pub unsupported: Option<String>,
    /// The backup folder of the profile could not be read.
    pub list_error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemberRow {
    pub id: String,
    pub name: String,
    pub unsupported: Option<String>,
}

/// One backup of a profile, newest first in a list.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupRow {
    pub path: String,
    pub file_name: String,
    pub time: String,
    pub size: u64,
    pub locked: bool,
    pub note: Option<String>,
}

/// How one profile ended in a backup, restore or delete.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum OutcomeStatus {
    Done,
    Failed,
    /// Left out before anything was written (a check failed).
    Skipped,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileOutcome {
    pub profile: String,
    pub status: OutcomeStatus,
    /// Stable error code (see `ErrorView::code`), for failed and skipped.
    pub code: Option<&'static str>,
    /// English detail, for failed and skipped.
    pub message: Option<String>,
    /// One line per path or file the problem is about, or notes about a
    /// finished job (old backups that could not be deleted, ...).
    pub details: Vec<String>,
    /// The zip written by a backup, or restored by a restore.
    pub archive: Option<String>,
    /// After a backup: backups of the profile now on disk.
    pub kept: Option<usize>,
    /// After a backup: how many the rotation keeps.
    pub max_backups: Option<u32>,
    /// After a backup: the old backups the rotation deleted.
    pub rotated: Vec<String>,
    pub files: Option<usize>,
    pub bytes: Option<u64>,
}

impl ProfileOutcome {
    pub(crate) fn new(profile: String, status: OutcomeStatus) -> Self {
        Self {
            profile,
            status,
            code: None,
            message: None,
            details: Vec::new(),
            archive: None,
            kept: None,
            max_backups: None,
            rotated: Vec::new(),
            files: None,
            bytes: None,
        }
    }
}

/// Result of a backup or restore job.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JobReport {
    pub results: Vec<ProfileOutcome>,
    pub cancelled: bool,
}

impl JobReport {
    pub fn count(&self, status: OutcomeStatus) -> usize {
        self.results
            .iter()
            .filter(|outcome| outcome.status == status)
            .count()
    }
}

/// What a restore will do, shown before the user confirms.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RestorePreview {
    pub restores: Vec<RestorePlanView>,
    /// Profiles that cannot be restored (no backup, unsupported, ...).
    pub skipped: Vec<ProfileOutcome>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RestorePlanView {
    pub profile: String,
    pub archive: String,
    pub files: usize,
    pub bytes: u64,
    pub targets: Vec<TargetView>,
    /// The backup was made by a profile with another name.
    pub other_profile: Option<String>,
    /// It writes into an xemu disk: xemu must stay closed.
    pub xemu: bool,
}

/// The disk image a restore writes into (xemu), for the Restore window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreDiskView {
    pub path: String,
    pub state: RestoreDiskState,
    /// The exact problem, when there is one.
    pub message: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum RestoreDiskState {
    Ready,
    Missing,
    /// xemu runs and keeps the disk open.
    XemuRunning,
    /// Read-only, in use by another program, damaged or not an Xbox disk.
    Unusable,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TargetView {
    pub destination: String,
    pub files: usize,
    /// False when the backup has nothing for this path: it stays as it is.
    pub replaced: bool,
}

/// Result of deleting backups in Manage Backups.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteReport {
    pub deleted: Vec<String>,
    /// Locked backups are never deleted.
    pub kept_locked: Vec<String>,
    /// Path and reason.
    pub failed: Vec<(String, String)>,
}
