//! What the scheduler tells the GUI and the command line. Data, not user
//! text: the front end picks the words (and decides which events become a
//! notification).

use std::sync::{Mutex, PoisonError};

use serde::Serialize;

use crate::missing::{MissingKind, MissingSaves};

/// What started an automatic backup.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Trigger {
    /// `interval_changed`: the interval passed and the saves changed.
    Interval,
    /// `interval_fixed`: the fixed interval passed (and the saves changed).
    Schedule,
    /// `process_close`: the game closed.
    GameClosed,
}

/// Which automatic cloud sync.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SyncKind {
    Startup,
    Periodic,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum SchedulerEvent {
    /// The watched profiles, after a start or a change of the profiles.
    Watching {
        profiles: Vec<String>,
    },
    /// A watched game started (process seen).
    GameStarted {
        profile: String,
    },
    /// A watched game closed: a backup follows if its saves changed.
    GameClosed {
        profile: String,
    },
    /// Looked at the saves: nothing changed since the last backup.
    Unchanged {
        profile: String,
        trigger: Trigger,
    },
    /// The saves kept changing for the whole wait: not backed up now, to
    /// never archive a half-written save. Tried again later.
    InUse {
        profile: String,
        retry_in_seconds: u64,
    },
    BackupDone {
        profile: String,
        trigger: Trigger,
        archive: String,
    },
    /// No backup was made. `retry_in_seconds`: when it is tried again;
    /// `None` = at the next trigger.
    BackupNotDone {
        profile: String,
        code: &'static str,
        message: String,
        retry_in_seconds: Option<u64>,
    },
    /// Save folders that are not there: their profiles are not backed up
    /// until they are back. Told once for each time they disappear; all
    /// the profiles found together are in one event.
    SavesMissing {
        kind: MissingKind,
        profiles: Vec<MissingSaves>,
    },
    /// The new backups went to the cloud.
    UploadDone {
        folders: Vec<String>,
        uploaded: Vec<String>,
    },
    /// The upload waits: at most one every few minutes per folder (it then
    /// sends only the newest backup).
    UploadWaiting {
        folder: String,
        seconds: u64,
    },
    /// The backups were saved here but NOT sent to the cloud.
    UploadNotDone {
        folders: Vec<String>,
        code: &'static str,
        message: String,
        retry_in_seconds: Option<u64>,
    },
    SyncDone {
        kind: SyncKind,
        uploaded: usize,
    },
    SyncNotDone {
        kind: SyncKind,
        code: &'static str,
        message: String,
        retry_in_seconds: Option<u64>,
    },
    /// The process list could not be read: "when the game closes" waits.
    ProcessListFailed {
        message: String,
    },
    /// The computer woke up (or the program was frozen) after this long.
    Resumed {
        away_seconds: u64,
    },
}

/// Receives the events. Called from the scheduler's thread.
pub trait SchedulerSink: Send + Sync {
    fn emit(&self, event: SchedulerEvent);
}

/// For callers that do not listen.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoSchedulerEvents;

impl SchedulerSink for NoSchedulerEvents {
    fn emit(&self, _event: SchedulerEvent) {}
}

/// Keeps every event (tests, the status view).
#[derive(Debug, Default)]
pub struct RecordedEvents {
    events: Mutex<Vec<SchedulerEvent>>,
}

impl RecordedEvents {
    pub fn take(&self) -> Vec<SchedulerEvent> {
        std::mem::take(&mut *self.events.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

impl SchedulerSink for RecordedEvents {
    fn emit(&self, event: SchedulerEvent) {
        self.events
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(event);
    }
}
