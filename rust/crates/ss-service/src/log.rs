//! What the service writes in the log (`ss-log`): the end of every job,
//! what the scheduler does and, through [`crate::ServiceError::view`], each
//! error that reaches the user. Always in English; secrets are removed by
//! `ss-log` itself.

use std::path::{Path, PathBuf};

use ss_scheduler::{MissingKind, SchedulerEvent, SchedulerSink};

use crate::cloud::{CloudFailure, CloudSyncView};
use crate::cloud_panel::CloudDeleteView;
use crate::guard::{Sandbox, check};
use crate::views::{DeleteReport, JobReport, OutcomeStatus};

/// `<config>/logs`, when the log may be written there.
pub(crate) fn log_dir(sandbox: Option<&Sandbox>, config_dir: &Path) -> Option<PathBuf> {
    let dir = config_dir.join(ss_log::LOG_DIR_NAME);
    check(sandbox, &dir).is_ok().then_some(dir)
}

/// The outcome of every profile of a backup or a restore.
pub(crate) fn job_done(what: &str, report: &JobReport) {
    for outcome in &report.results {
        let details = if outcome.details.is_empty() {
            String::new()
        } else {
            format!("; {}", outcome.details.join("; "))
        };
        let profile = &outcome.profile;
        let code = outcome.code.unwrap_or("");
        let message = outcome.message.as_deref().unwrap_or("");
        match outcome.status {
            OutcomeStatus::Done => tracing::info!(
                "{what} of '{profile}' done: {} ({} files, {} bytes){details}",
                outcome.archive.as_deref().unwrap_or(""),
                outcome.files.unwrap_or(0),
                outcome.bytes.unwrap_or(0),
            ),
            OutcomeStatus::Skipped => {
                tracing::warn!("{what} of '{profile}' skipped [{code}]: {message}{details}");
            }
            OutcomeStatus::Failed => {
                tracing::error!("{what} of '{profile}' failed [{code}]: {message}{details}");
            }
        }
    }
    if report.cancelled {
        tracing::info!("{what} cancelled");
    }
}

/// Backups the user deleted.
pub(crate) fn backups_deleted(profile: &str, report: &DeleteReport) {
    for path in &report.deleted {
        tracing::info!("Backup of '{profile}' deleted: {path}");
    }
    for (path, reason) in &report.failed {
        tracing::error!("Backup of '{profile}' not deleted: {path}: {reason}");
    }
}

/// A transfer the user started.
pub(crate) fn cloud_done(view: &CloudSyncView) {
    tracing::info!(
        "Cloud: {} sent, {} received, {} removed, {} already the same{}",
        view.uploaded.len(),
        view.downloaded.len(),
        view.deleted.len(),
        view.unchanged,
        if view.cancelled { ", cancelled" } else { "" }
    );
    for (name, reason) in &view.skipped {
        tracing::info!("Cloud: {name} skipped [{reason}]");
    }
    cloud_failures(&view.failed);
}

pub(crate) fn cloud_deleted(view: &CloudDeleteView) {
    if !view.deleted.is_empty() {
        tracing::info!("Deleted from the cloud: {}", view.deleted.join(", "));
    }
    cloud_failures(&view.failed);
}

fn cloud_failures(failed: &[CloudFailure]) {
    for failure in failed {
        tracing::error!(
            "Cloud: {} {} failed [{}]: {}",
            failure.folder,
            failure.file.as_deref().unwrap_or(""),
            failure.code,
            failure.message
        );
    }
}

/// Writes the events of the scheduler, then passes them on.
pub(crate) struct LoggedScheduler<'a>(pub &'a dyn SchedulerSink);

impl SchedulerSink for LoggedScheduler<'_> {
    fn emit(&self, event: SchedulerEvent) {
        log_event(&event);
        self.0.emit(event);
    }
}

fn log_event(event: &SchedulerEvent) {
    let retry = |seconds: &Option<u64>| {
        seconds.map_or_else(String::new, |s| format!("; tried again in {s} s"))
    };
    match event {
        SchedulerEvent::Watching { profiles } => {
            tracing::info!("Automatic backup watches {} profile(s)", profiles.len());
        }
        SchedulerEvent::GameStarted { profile } => tracing::info!("'{profile}' is running"),
        SchedulerEvent::GameClosed { profile } => tracing::info!("'{profile}' was closed"),
        SchedulerEvent::Unchanged { profile, .. } => {
            tracing::debug!("'{profile}': no change since the last backup");
        }
        SchedulerEvent::InUse {
            profile,
            retry_in_seconds,
        } => tracing::info!(
            "'{profile}': the saves keep changing; tried again in {retry_in_seconds} s"
        ),
        // The backup itself wrote its own line.
        SchedulerEvent::BackupDone {
            profile, trigger, ..
        } => tracing::debug!("Automatic backup of '{profile}' ({trigger:?})"),
        SchedulerEvent::BackupNotDone {
            profile,
            code,
            message,
            retry_in_seconds,
        } => tracing::warn!(
            "Automatic backup of '{profile}' not made [{code}]: {message}{}",
            retry(retry_in_seconds)
        ),
        SchedulerEvent::SavesMissing { kind, profiles } => {
            let what = match kind {
                MissingKind::Gone => "saves not found",
                MissingKind::DriveAway => "the drive of the saves is not there for a long time",
            };
            for missing in profiles {
                tracing::warn!(
                    "No automatic backup of '{}': {what}: {}",
                    missing.profile,
                    missing.paths.join(", ")
                );
            }
        }
        SchedulerEvent::UploadDone { uploaded, .. } => {
            tracing::info!("Sent to the cloud: {}", uploaded.join(", "));
        }
        SchedulerEvent::UploadWaiting { folder, seconds } => {
            tracing::debug!("'{folder}' goes to the cloud in {seconds} s");
        }
        SchedulerEvent::UploadNotDone {
            folders,
            code,
            message,
            retry_in_seconds,
        } => tracing::warn!(
            "Not sent to the cloud: {} [{code}]: {message}{}",
            folders.join(", "),
            retry(retry_in_seconds)
        ),
        SchedulerEvent::SyncDone { kind, uploaded } => {
            tracing::info!("Cloud sync ({kind:?}) done, {uploaded} sent");
        }
        SchedulerEvent::SyncNotDone {
            kind,
            code,
            message,
            retry_in_seconds,
        } => tracing::warn!(
            "Cloud sync ({kind:?}) not done [{code}]: {message}{}",
            retry(retry_in_seconds)
        ),
        SchedulerEvent::ProcessListFailed { message } => {
            tracing::warn!("The running programs cannot be listed: {message}");
        }
        SchedulerEvent::Resumed { away_seconds } => {
            tracing::info!("The computer was asleep for {away_seconds} s");
        }
    }
}

/// Mistakes and choices of the user, which the window shows next to the
/// field: details, not problems of SaveState.
const NOT_A_PROBLEM: [&str; 16] = [
    "alreadyInGroup",
    "busy",
    "cancelled",
    "cloudCancelled",
    "groupWithoutMembers",
    "invalidProfileName",
    "invalidValue",
    "nestedGroup",
    "noGameProcess",
    "pathEmpty",
    "pathInsideBackup",
    "pathIsRoot",
    "pathNotFound",
    "profileExists",
    "profileNameEmpty",
    "updateCancelled",
];

/// An error on its way to the user.
pub(crate) fn error(code: &str, message: &str, details: &[String]) {
    let details = if details.is_empty() {
        String::new()
    } else {
        format!("; {}", details.join("; "))
    };
    if NOT_A_PROBLEM.contains(&code) {
        tracing::debug!("Refused [{code}]: {message}");
    } else {
        tracing::error!("[{code}] {message}{details}");
    }
}
