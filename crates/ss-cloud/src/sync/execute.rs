//! Runs a [`SyncPlan`] with a provider: local files, progress, cancel, the
//! bandwidth limit and the safety checks around each step.

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{BufReader, Write};
use std::path::{Path, PathBuf};

use ss_archive::TEMPORARY_SUFFIX;

use crate::error::CloudError;
use crate::provider::{RemoteFile, RemoteFolder, StorageProvider};
use crate::sync::plan::{Action, SyncPlan};
use crate::transfer::{CancelToken, Meter, Progress};

pub struct ExecuteOptions<'a> {
    /// The local backup folder (`backup_base_dir`).
    pub backup_root: &'a Path,
    /// Bandwidth limit, `None` = none (applied to every provider; 3.x only
    /// limited Google Drive).
    pub bytes_per_second: Option<u64>,
    /// Message of the Git commit, if the provider makes one.
    pub commit_message: &'a str,
}

#[derive(Debug)]
pub struct ActionOutcome {
    pub action: Action,
    pub result: Result<(), CloudError>,
}

#[derive(Debug, Default)]
pub struct SyncReport {
    pub outcomes: Vec<ActionOutcome>,
    /// Deletions not done because an upload of the same folder failed: the
    /// rotation counted that upload as one of the kept backups.
    pub not_run: Vec<Action>,
    pub cancelled: bool,
    /// Result of the provider's closing step (Git commit and push), when
    /// something changed.
    pub finish: Option<Result<(), CloudError>>,
}

impl SyncReport {
    /// True when every step (and the closing one) worked and nothing was
    /// cancelled.
    pub fn is_success(&self) -> bool {
        !self.cancelled
            && self.not_run.is_empty()
            && self.outcomes.iter().all(|o| o.result.is_ok())
            && !matches!(self.finish, Some(Err(_)))
    }

    pub fn succeeded(&self) -> impl Iterator<Item = &Action> {
        self.outcomes
            .iter()
            .filter(|o| o.result.is_ok())
            .map(|o| &o.action)
    }

    /// The listing `before` with what this sync sent and deleted, so that
    /// the server need not be asked again. `None` when a step failed: what
    /// is in the cloud now is not known.
    pub fn listing_after(&self, mut before: Vec<RemoteFolder>) -> Option<Vec<RemoteFolder>> {
        if matches!(self.finish, Some(Err(_))) {
            return None;
        }
        for outcome in &self.outcomes {
            let (folder, sent) = match &outcome.action {
                Action::Upload { folder, file, .. } => (folder, Some(file)),
                Action::DeleteRemote { folder, .. } => (folder, None),
                Action::Download { .. } => continue,
            };
            if outcome.result.is_err() {
                return None;
            }
            let at = before
                .iter()
                .position(|r| r.name == folder.as_str())
                .unwrap_or_else(|| {
                    before.push(RemoteFolder {
                        name: folder.as_str().to_owned(),
                        files: Vec::new(),
                    });
                    before.len() - 1
                });
            let files = &mut before[at].files;
            files.retain(|file| file.name != outcome.action.file_name());
            files.extend(sent.map(|file| RemoteFile {
                name: file.name.clone(),
                size: file.size,
                modified: None,
            }));
        }
        Some(before)
    }

    pub fn failed(&self) -> impl Iterator<Item = (&Action, &CloudError)> {
        self.outcomes
            .iter()
            .filter_map(|o| o.result.as_ref().err().map(|e| (&o.action, e)))
    }
}

/// Runs `plan` step by step. A failed step does not stop the others (as
/// 3.x), but a cancel does.
pub fn execute(
    provider: &mut dyn StorageProvider,
    plan: &SyncPlan,
    options: &ExecuteOptions<'_>,
    progress: &mut dyn Progress,
    cancel: &CancelToken,
) -> SyncReport {
    let mut report = SyncReport::default();
    let mut failed_upload_folders: HashSet<String> = HashSet::new();
    let total = plan.actions.len();
    for (index, action) in plan.actions.iter().enumerate() {
        if cancel.is_cancelled() {
            report.cancelled = true;
            break;
        }
        if let Action::DeleteRemote { folder, .. } = action
            && failed_upload_folders.contains(folder.as_str())
        {
            report.not_run.push(action.clone());
            continue;
        }
        progress.step(
            index + 1,
            total,
            &format!("{}/{}", action.folder(), action.file_name()),
        );
        let result = run_one(provider, action, options, progress, cancel);
        let result = match result {
            Err(_) if cancel.is_cancelled() => {
                report.cancelled = true;
                Err(CloudError::Cancelled)
            }
            other => other,
        };
        if result.is_err()
            && let Action::Upload { folder, .. } = action
        {
            failed_upload_folders.insert(folder.as_str().to_owned());
        }
        let stop = report.cancelled;
        report.outcomes.push(ActionOutcome {
            action: action.clone(),
            result,
        });
        if stop {
            break;
        }
    }
    if report.outcomes.iter().any(|o| o.result.is_ok()) {
        report.finish = Some(provider.finish(options.commit_message));
    }
    report
}

fn run_one(
    provider: &mut dyn StorageProvider,
    action: &Action,
    options: &ExecuteOptions<'_>,
    progress: &mut dyn Progress,
    cancel: &CancelToken,
) -> Result<(), CloudError> {
    match action {
        Action::Upload { folder, file, .. } => {
            let path = options.backup_root.join(folder.as_str()).join(&file.name);
            let handle = File::open(&path).map_err(|e| CloudError::io(&path, e))?;
            let size = handle
                .metadata()
                .map_err(|e| CloudError::io(&path, e))?
                .len();
            let mut body = Meter::new(
                BufReader::new(handle),
                size,
                options.bytes_per_second,
                cancel,
                progress,
            );
            provider.upload(folder, &file.name, &mut body, size)
        }
        Action::Download { folder, file, .. } => {
            let dir = options.backup_root.join(folder.as_str());
            fs::create_dir_all(&dir).map_err(|e| CloudError::io(&dir, e))?;
            let dest = dir.join(&file.name);
            let temp = temporary_path(&dest);
            let result = download_to(provider, action, &temp, options, progress, cancel);
            match result {
                Ok(()) => fs::rename(&temp, &dest).map_err(|e| {
                    let _ = fs::remove_file(&temp);
                    CloudError::io(&dest, e)
                }),
                Err(error) => {
                    let _ = fs::remove_file(&temp);
                    Err(error)
                }
            }
        }
        Action::DeleteRemote { folder, file } => provider.delete_file(folder, &file.name),
    }
}

/// `<name>.tmp`: the name `ss-archive` gives a backup being written, so it
/// is never listed as a backup and a crash leftover gets cleaned.
fn temporary_path(dest: &Path) -> PathBuf {
    let mut name = dest.file_name().unwrap_or_default().to_os_string();
    name.push(TEMPORARY_SUFFIX);
    dest.with_file_name(name)
}

/// Downloads into `temp`, then checks it: same size as on the server and a
/// zip that opens. 3.x wrote straight into the final file, so a broken
/// connection left a cut backup that replaced a good one (test
/// `differs_from_3x_a_damaged_download_keeps_the_local_file`).
fn download_to(
    provider: &mut dyn StorageProvider,
    action: &Action,
    temp: &Path,
    options: &ExecuteOptions<'_>,
    progress: &mut dyn Progress,
    cancel: &CancelToken,
) -> Result<(), CloudError> {
    let Action::Download { folder, file, .. } = action else {
        return Ok(());
    };
    let out = File::create(temp).map_err(|e| CloudError::io(temp, e))?;
    let mut meter = Meter::new(out, file.size, options.bytes_per_second, cancel, progress);
    provider.download(folder, file, &mut meter)?;
    meter.flush().map_err(|e| CloudError::io(temp, e))?;
    let written = meter.done();
    drop(meter);
    if file.size > 0 && written != file.size {
        return Err(CloudError::DamagedDownload {
            name: file.name.clone(),
            detail: format!("{written} bytes instead of {}", file.size),
        });
    }
    let check = File::open(temp).map_err(|e| CloudError::io(temp, e))?;
    zip::ZipArchive::new(check).map_err(|e| CloudError::DamagedDownload {
        name: file.name.clone(),
        detail: e.to_string(),
    })?;
    Ok(())
}

#[cfg(test)]
mod tests;
