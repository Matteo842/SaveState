//! When the cloud jobs run: the sync at startup, the periodic sync, and
//! the upload after automatic backups ("Sync backups online"). What a sync
//! sends is decided by `ss-cloud` (through the host); here only the timing.
//!
//! 3.x (`cloud_panel.py`) tried each of them once: a startup or periodic
//! sync with the network down waited for the next period (12 hours by
//! default), and an upload after a backup was dropped with a warning. Here a
//! job that could not connect is tried again, waiting longer each time.

use std::collections::BTreeMap;
use std::time::Duration;

use ss_model::FolderName;

use crate::events::{SchedulerEvent, SchedulerSink, SyncKind};
use crate::host::{CloudOutcome, CloudTiming, Host};
use crate::tuning::Tuning;

#[derive(Debug, Clone)]
struct Upload {
    folder: FolderName,
    /// A new backup waits to be sent.
    pending: bool,
    /// The last upload started here (scheduler time).
    last: Option<Duration>,
    /// Not before this (after a failure or "busy").
    retry_at: Option<Duration>,
    failures: u32,
}

#[derive(Debug, Clone)]
pub(crate) struct CloudState {
    timing: CloudTiming,
    started: bool,
    /// The next startup or periodic sync, and which one.
    next_sync: Option<(Duration, SyncKind)>,
    sync_failures: u32,
    /// By folder name.
    uploads: BTreeMap<String, Upload>,
}

impl CloudState {
    pub(crate) fn new() -> Self {
        Self {
            timing: CloudTiming::default(),
            started: false,
            next_sync: None,
            sync_failures: 0,
            uploads: BTreeMap::new(),
        }
    }

    pub(crate) fn timing(&self) -> CloudTiming {
        self.timing
    }

    /// New settings. The first call decides the sync at startup.
    pub(crate) fn apply(&mut self, timing: CloudTiming, now: Duration) {
        let periodic_changed = timing.periodic_interval() != self.timing.periodic_interval();
        self.timing = timing;
        if !self.started {
            self.started = true;
            self.next_sync = if timing.startup_sync {
                Some((now, SyncKind::Startup))
            } else {
                timing
                    .periodic_interval()
                    .map(|every| (now + every, SyncKind::Periodic))
            };
            return;
        }
        // A retry in progress is kept; otherwise follow the new period
        // (3.x restarted its timer when the settings were saved).
        if periodic_changed && self.sync_failures == 0 {
            let keep_startup = matches!(self.next_sync, Some((_, SyncKind::Startup)));
            if !keep_startup {
                self.next_sync = timing
                    .periodic_interval()
                    .map(|every| (now + every, SyncKind::Periodic));
            }
        }
    }

    /// A backup of `folder` was made and should go to the cloud.
    pub(crate) fn want_upload(
        &mut self,
        folder: &FolderName,
        now: Duration,
        tuning: &Tuning,
        sink: &dyn SchedulerSink,
    ) {
        let upload = self
            .uploads
            .entry(folder.as_str().to_owned())
            .or_insert_with(|| Upload {
                folder: folder.clone(),
                pending: false,
                last: None,
                retry_at: None,
                failures: 0,
            });
        upload.pending = true;
        if let Some(last) = upload.last {
            let ready = last + tuning.upload_cooldown;
            if ready > now {
                sink.emit(SchedulerEvent::UploadWaiting {
                    folder: folder.as_str().to_owned(),
                    seconds: ready.saturating_sub(now).as_secs(),
                });
            }
        }
    }

    fn upload_ready_at(upload: &Upload, tuning: &Tuning) -> Option<Duration> {
        if !upload.pending {
            return None;
        }
        let retry = upload.retry_at.unwrap_or(Duration::ZERO);
        if upload.failures > 0 {
            // A failed attempt sent nothing: it does not count toward the
            // cooldown, only the retry wait does.
            return Some(retry);
        }
        let after_cooldown = upload
            .last
            .map_or(Duration::ZERO, |l| l + tuning.upload_cooldown);
        Some(after_cooldown.max(retry))
    }

    /// The earliest time a cloud job is due.
    pub(crate) fn next_due(&self, tuning: &Tuning) -> Option<Duration> {
        let uploads = self
            .uploads
            .values()
            .filter_map(|u| Self::upload_ready_at(u, tuning))
            .min();
        let sync = self.next_sync.map(|(at, _)| at);
        match (uploads, sync) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    /// Runs at most one cloud job that is due. Returns whether one ran.
    pub(crate) fn run_due(
        &mut self,
        now: Duration,
        host: &dyn Host,
        tuning: &Tuning,
        sink: &dyn SchedulerSink,
    ) -> bool {
        let ready: Vec<FolderName> = self
            .uploads
            .values()
            .filter(|u| Self::upload_ready_at(u, tuning).is_some_and(|at| at <= now))
            .map(|u| u.folder.clone())
            .collect();
        if !ready.is_empty() {
            self.run_uploads(&ready, now, host, tuning, sink);
            return true;
        }
        if let Some((at, kind)) = self.next_sync
            && at <= now
        {
            self.run_sync(kind, now, host, tuning, sink);
            return true;
        }
        false
    }

    fn run_uploads(
        &mut self,
        folders: &[FolderName],
        now: Duration,
        host: &dyn Host,
        tuning: &Tuning,
        sink: &dyn SchedulerSink,
    ) {
        let names: Vec<String> = folders.iter().map(|f| f.as_str().to_owned()).collect();
        match host.upload_latest(folders) {
            CloudOutcome::Done { uploaded, failed } => {
                let mut retry_folders = Vec::new();
                for folder in folders {
                    let Some(upload) = self.uploads.get_mut(folder.as_str()) else {
                        continue;
                    };
                    if failed.iter().any(|f| f.folder == folder.as_str()) {
                        upload.failures += 1;
                        upload.retry_at = Some(now + tuning.cloud_retry(upload.failures));
                        retry_folders.push(folder.as_str().to_owned());
                    } else {
                        upload.last = Some(now);
                        upload.pending = false;
                        upload.failures = 0;
                        upload.retry_at = None;
                    }
                }
                let sent: Vec<String> = names
                    .iter()
                    .filter(|n| !retry_folders.contains(n))
                    .cloned()
                    .collect();
                if !sent.is_empty() {
                    sink.emit(SchedulerEvent::UploadDone {
                        folders: sent,
                        uploaded,
                    });
                }
                if let Some(first) = failed.first() {
                    let wait = self.retry_wait(&retry_folders, now);
                    sink.emit(SchedulerEvent::UploadNotDone {
                        folders: retry_folders,
                        code: first.code,
                        message: first.message.clone(),
                        retry_in_seconds: wait.map(|w| w.as_secs()),
                    });
                }
            }
            CloudOutcome::Busy => {
                for folder in folders {
                    if let Some(upload) = self.uploads.get_mut(folder.as_str()) {
                        // Busy is not a cloud failure: nothing was sent.
                        upload.retry_at = Some(now + tuning.busy_retry);
                    }
                }
            }
            CloudOutcome::NeedsSetup { code, message } => {
                for folder in folders {
                    if let Some(upload) = self.uploads.get_mut(folder.as_str()) {
                        upload.pending = false;
                        upload.failures = 0;
                        upload.retry_at = None;
                    }
                }
                sink.emit(SchedulerEvent::UploadNotDone {
                    folders: names,
                    code,
                    message,
                    retry_in_seconds: None,
                });
            }
            CloudOutcome::Failed { code, message } => {
                for folder in folders {
                    if let Some(upload) = self.uploads.get_mut(folder.as_str()) {
                        upload.failures += 1;
                        upload.retry_at = Some(now + tuning.cloud_retry(upload.failures));
                    }
                }
                let wait = self.retry_wait(&names, now);
                sink.emit(SchedulerEvent::UploadNotDone {
                    folders: names,
                    code,
                    message,
                    retry_in_seconds: wait.map(|w| w.as_secs()),
                });
            }
        }
    }

    /// The shortest wait among `folders` until their retry, for messages.
    fn retry_wait(&self, folders: &[String], now: Duration) -> Option<Duration> {
        self.uploads
            .iter()
            .filter(|(f, _)| folders.contains(f))
            .filter_map(|(_, u)| u.retry_at)
            .map(|retry| retry.saturating_sub(now))
            .min()
    }

    fn run_sync(
        &mut self,
        kind: SyncKind,
        now: Duration,
        host: &dyn Host,
        tuning: &Tuning,
        sink: &dyn SchedulerSink,
    ) {
        let next_period = self
            .timing
            .periodic_interval()
            .map(|every| (now + every, SyncKind::Periodic));
        match host.sync() {
            CloudOutcome::Done { uploaded, failed } => {
                self.sync_failures = 0;
                self.next_sync = next_period;
                sink.emit(SchedulerEvent::SyncDone {
                    kind,
                    uploaded: uploaded.len(),
                });
                // Files that failed are sent by the next sync.
                if let Some(first) = failed.first() {
                    sink.emit(SchedulerEvent::SyncNotDone {
                        kind,
                        code: first.code,
                        message: first.message.clone(),
                        retry_in_seconds: next_period
                            .map(|(at, _)| at.saturating_sub(now).as_secs()),
                    });
                }
            }
            CloudOutcome::Busy => {
                self.next_sync = Some((now + tuning.busy_retry, kind));
            }
            CloudOutcome::NeedsSetup { code, message } => {
                self.sync_failures = 0;
                self.next_sync = next_period;
                sink.emit(SchedulerEvent::SyncNotDone {
                    kind,
                    code,
                    message,
                    retry_in_seconds: next_period.map(|(at, _)| at.saturating_sub(now).as_secs()),
                });
            }
            CloudOutcome::Failed { code, message } => {
                self.sync_failures += 1;
                let mut wait = tuning.cloud_retry(self.sync_failures);
                // Never later than the next regular sync would be.
                if let Some(every) = self.timing.periodic_interval() {
                    wait = wait.min(every);
                }
                self.next_sync = Some((now + wait, kind));
                sink.emit(SchedulerEvent::SyncNotDone {
                    kind,
                    code,
                    message,
                    retry_in_seconds: Some(wait.as_secs()),
                });
            }
        }
    }

    /// For the status view.
    pub(crate) fn next_sync(&self) -> Option<(Duration, SyncKind)> {
        self.next_sync
    }

    /// Folders waiting for an upload, with the time they are due.
    pub(crate) fn pending_uploads(&self, tuning: &Tuning) -> Vec<(FolderName, Duration)> {
        self.uploads
            .values()
            .filter_map(|u| Self::upload_ready_at(u, tuning).map(|at| (u.folder.clone(), at)))
            .collect()
    }
}
