//! What the service writes in the log (`ss-log`): the end of every job,
//! what the scheduler does and, through [`crate::ServiceError::view`], each
//! error that reaches the user. Always in English; secrets are removed by
//! `ss-log` itself.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;
use ss_cloud::{CLOUD_SETTINGS_FILE_NAME, read_cloud_settings};
use ss_engine::{BackupPlan, ProfileRestore};
use ss_log::{Work, count, size};
use ss_model::{Settings, SizeLimit};
use ss_scheduler::{MissingKind, SchedulerEvent, SchedulerSink};
use ss_store::{ConfigStore, LocationKind};

use crate::cloud::{CloudFailure, CloudSyncView, NOT_LINKED};
use crate::cloud_panel::CloudDeleteView;
use crate::guard::{Sandbox, check};
use crate::log_games::some_names;
use crate::service::RestoreRequest;
use crate::views::{DeleteReport, JobReport, OutcomeStatus, ProfileOutcome, ProfileRow};

/// `<config>/logs`, when the log may be written there.
pub(crate) fn log_dir(sandbox: Option<&Sandbox>, config_dir: &Path) -> Option<PathBuf> {
    let dir = config_dir.join(ss_log::LOG_DIR_NAME);
    check(sandbox, &dir).is_ok().then_some(dir)
}

/// The configuration just read: where it is, what is in it, the settings
/// that change what SaveState does.
pub(crate) fn configuration(store: &ConfigStore) {
    let location = store.location();
    let kind = match location.kind {
        LocationKind::Explicit => "given at the start",
        LocationKind::Portable { .. } | LocationKind::LegacyPortable => "portable",
        LocationKind::AppData => "not portable",
    };
    tracing::info!("Configuration folder ({kind}): {}", location.dir.display());
    let profiles = store.profiles();
    let groups = profiles.profiles.iter().filter(|p| p.as_group().is_some());
    let groups = groups.count();
    let automatic = profiles.profiles.iter().filter(|profile| {
        let auto = profile.as_saves().and_then(|s| s.auto_backup.as_ref());
        auto.is_some_and(|auto| auto.enabled)
    });
    tracing::info!(
        "{}, {}; automatic backup for {}",
        count(profiles.profiles.len() - groups, "profile"),
        count(groups, "group"),
        automatic.count()
    );
    tracing::info!("{}", settings_line(store.settings()));
    tracing::info!("{}", cloud_line(&location.dir));
}

fn settings_line(settings: &Settings) -> String {
    let text = |key: &str, default: &str| {
        let value = settings.extra.get(key).and_then(Value::as_str);
        value.unwrap_or(default).to_owned()
    };
    let on = |key: &str| {
        let value = settings.extra.get(key).and_then(Value::as_bool);
        if value.unwrap_or(false) { "yes" } else { "no" }
    };
    format!(
        "Settings: backups in {}, {} kept for each profile, size limit {}, compression {}, \
         free space check {}, closes to the tray {}, theme {} ({}), language {}",
        settings.backup_base_dir.display(),
        settings.max_backups,
        match settings.max_source_size {
            SizeLimit::Unlimited => "none".to_owned(),
            SizeLimit::Megabytes(mb) => format!("{mb} MB"),
        },
        settings.compression.as_str(),
        if settings.check_free_space {
            "yes"
        } else {
            "no"
        },
        on("minimize_to_tray_on_close"),
        text("theme", "dark"),
        if text("theme", "dark") == "light" {
            text("theme_light", "light")
        } else {
            text("theme_dark", "dark")
        },
        text("language", "auto"),
    )
}

/// Which cloud, never who: no address, user or password.
fn cloud_line(config_dir: &Path) -> String {
    let Ok(text) = std::fs::read_to_string(config_dir.join(CLOUD_SETTINGS_FILE_NAME)) else {
        return "Cloud: not set up".to_owned();
    };
    let Ok(loaded) = read_cloud_settings(&text) else {
        return format!("Cloud: {CLOUD_SETTINGS_FILE_NAME} cannot be read");
    };
    let settings = loaded.settings;
    let yes = |on: bool| if on { "yes" } else { "no" };
    format!(
        "Cloud: {}, connects at the start {}, sync at the start {}, sync by itself {}",
        settings.active_provider,
        yes(settings.auto_connect_on_startup),
        yes(settings.auto_sync_on_startup),
        if settings.auto_sync_enabled {
            format!("every {} hours", settings.auto_sync_interval_hours)
        } else {
            "no".to_owned()
        }
    )
}

/// A list read faster than this is a detail: it is read again after every
/// action.
const SLOW_LIST: Duration = Duration::from_millis(500);

pub(crate) fn profile_list(rows: &[ProfileRow], work: &Work) {
    let line = format!(
        "List read in {}: {}, {}",
        work.took(),
        count(rows.len(), "row"),
        count(
            rows.iter().map(|row| row.backup_count).sum::<usize>(),
            "backup"
        )
    );
    if work.elapsed() < SLOW_LIST {
        tracing::debug!("{line}");
    } else {
        tracing::info!("{line}");
    }
    for row in rows {
        if let Some(error) = &row.list_error {
            tracing::debug!("The backups of '{}' cannot be listed: {error}", row.name);
        }
    }
}

/// A backup starts: who asked for it, what goes in.
pub(crate) fn backup_starts(plan: &BackupPlan) {
    if plan.jobs.is_empty() {
        tracing::info!(
            "Backup asked ({}): nothing can be backed up",
            plan.trigger.as_str()
        );
        return;
    }
    tracing::info!(
        "Backup starts ({}): {}, {} in {}: {}",
        plan.trigger.as_str(),
        count(plan.jobs.len(), "profile"),
        size(plan.bytes()),
        count(plan.jobs.iter().map(|job| job.files).sum::<usize>(), "file"),
        some_names(plan.jobs.iter().map(|job| job.profile_name.as_str()))
    );
    for job in &plan.jobs {
        for path in &job.missing {
            tracing::warn!(
                "'{}': left out, it does not exist: {}",
                job.profile_name,
                path.display()
            );
        }
        tracing::debug!(
            "'{}': {} in {}, goes to {}",
            job.profile_name,
            size(job.bytes),
            count(job.files, "file"),
            job.profile_dir.display()
        );
    }
}

/// A restore starts: from which backup, over which saves.
pub(crate) fn restore_starts(request: &RestoreRequest, restores: &[ProfileRestore]) {
    let what = match request {
        RestoreRequest::Archive { .. } => "a chosen backup",
        RestoreRequest::Latest { .. } => "the newest backups",
        RestoreRequest::Loose { .. } => "a zip without a profile",
    };
    tracing::info!(
        "Restore starts ({what}): {}",
        count(restores.len(), "profile")
    );
    for restore in restores {
        let destinations = restore.plan.destinations();
        let paths: Vec<String> = destinations
            .iter()
            .map(|destination| destination.path.display().to_string())
            .collect();
        tracing::info!(
            "Restore of '{}': {} ({}) goes over {}",
            restore.profile_name,
            restore.plan.archive_path().display(),
            size(restore.plan.bytes()),
            paths.join(", ")
        );
        for warning in &restore.warnings {
            tracing::warn!("Restore of '{}': {warning:?}", restore.profile_name);
        }
    }
}

/// The outcome of every profile of a backup or a restore.
pub(crate) fn job_done(what: &str, report: &JobReport, work: &Work) {
    for outcome in &report.results {
        let mut details = String::new();
        for detail in &outcome.details {
            let _ = write!(details, "; {detail}");
        }
        for note in &outcome.notes {
            let _ = write!(details, "; {note}");
        }
        let profile = &outcome.profile;
        let code = outcome.code.unwrap_or("");
        let message = outcome.message.as_deref().unwrap_or("");
        match outcome.status {
            OutcomeStatus::Done => tracing::info!(
                "{what} of '{profile}' done: {} ({}, {}{}){details}",
                outcome.archive.as_deref().unwrap_or(""),
                count(outcome.files.unwrap_or(0), "file"),
                size(outcome.bytes.unwrap_or(0)),
                kept(outcome),
            ),
            OutcomeStatus::Skipped => {
                tracing::warn!("{what} of '{profile}' skipped [{code}]: {message}{details}");
            }
            OutcomeStatus::Failed if code == "cancelled" => {
                tracing::info!("{what} of '{profile}' stopped by the user");
            }
            OutcomeStatus::Failed => {
                tracing::error!("{what} of '{profile}' failed [{code}]: {message}{details}");
            }
        }
    }
    tracing::info!(
        "{what} {} after {}: {} done, {} left out, {} failed",
        if report.cancelled {
            "stopped by the user"
        } else {
            "ended"
        },
        work.took(),
        report.count(OutcomeStatus::Done),
        report.count(OutcomeStatus::Skipped),
        report.count(OutcomeStatus::Failed)
    );
}

/// What the rotation did: how many backups there are now, which went.
fn kept(outcome: &ProfileOutcome) -> String {
    let (Some(kept), Some(max)) = (outcome.kept, outcome.max_backups) else {
        return String::new();
    };
    let mut text = format!("; {kept} of {max} backups kept");
    if !outcome.rotated.is_empty() {
        let names = outcome.rotated.iter().map(|path| {
            let name = Path::new(path).file_name().and_then(|name| name.to_str());
            name.unwrap_or(path)
        });
        let _ = write!(text, ", old ones deleted: {}", some_names(names));
    }
    text
}

/// Backups the user deleted.
pub(crate) fn backups_deleted(profile: &str, report: &DeleteReport) {
    for path in &report.kept_locked {
        tracing::info!("Backup of '{profile}' not deleted, it is locked: {path}");
    }
    for path in &report.deleted {
        tracing::info!("Backup of '{profile}' deleted: {path}");
    }
    for (path, reason) in &report.failed {
        tracing::error!("Backup of '{profile}' not deleted: {path}: {reason}");
    }
}

/// A transfer the user started.
pub(crate) fn cloud_done(view: &CloudSyncView, work: &Work) {
    for name in &view.uploaded {
        tracing::debug!("Cloud: sent {name}");
    }
    for name in &view.downloaded {
        tracing::debug!("Cloud: received {name}");
    }
    for name in &view.deleted {
        tracing::debug!("Cloud: removed from the cloud {name}");
    }
    tracing::info!(
        "Cloud sync ended after {}: {} sent, {} received, {} removed, {} already the same{}",
        work.took(),
        view.uploaded.len(),
        view.downloaded.len(),
        view.deleted.len(),
        view.unchanged,
        if view.cancelled { ", cancelled" } else { "" }
    );
    let (homeless, skipped): (Vec<_>, Vec<_>) = view
        .skipped
        .iter()
        .partition(|(_, reason)| *reason == NOT_LINKED);
    for (name, reason) in skipped {
        tracing::info!("Cloud: {name} skipped [{reason}]");
    }
    // Usually most of the profiles: one line, not one for each.
    if !homeless.is_empty() {
        tracing::info!(
            "Cloud: {} skipped, not linked to a game: {}",
            count(homeless.len(), "folder"),
            some_names(homeless.iter().map(|(name, _)| name.as_str()))
        );
    }
    cloud_failures(&view.failed);
}

/// The settings of the cloud that changed. Users and secrets without their
/// value; an address without its password.
pub(crate) fn cloud_changes(before: &str, after: &str) {
    let object = |text: &str| match serde_json::from_str(text) {
        Ok(Value::Object(object)) => object,
        _ => serde_json::Map::new(),
    };
    for change in ss_store::json_changes(&object(before), &object(after)) {
        tracing::info!("Cloud setting {change}");
    }
}

pub(crate) fn cloud_deleted(view: &CloudDeleteView, work: &Work) {
    tracing::info!(
        "Deleted from the cloud in {}: {}{}",
        work.took(),
        if view.deleted.is_empty() {
            "nothing".to_owned()
        } else {
            view.deleted.join(", ")
        },
        if view.cancelled {
            "; stopped by the user"
        } else {
            ""
        }
    );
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
        tracing::info!("Refused [{code}]: {message}{details}");
    } else {
        tracing::error!("[{code}] {message}{details}");
    }
}
