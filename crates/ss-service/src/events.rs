//! Events: what the service tells the GUI while a backup or a restore runs.
//! The GUI forwards them to the page (Tauri `emit`); tests collect them.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde::Serialize;
use ss_archive::Observer;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum JobKind {
    Backup,
    Restore,
    /// A cloud sync (up or down).
    Cloud,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum ServiceEvent {
    /// The job starts: which profiles, and how many bytes in total.
    JobStarted {
        kind: JobKind,
        profiles: Vec<String>,
        bytes: u64,
    },
    /// Bytes done so far, out of `total`, over the whole job.
    JobProgress {
        kind: JobKind,
        done: u64,
        total: u64,
    },
    /// One profile is finished (backed up, restored, or failed).
    ProfileFinished {
        kind: JobKind,
        profile: String,
        ok: bool,
    },
    JobFinished {
        kind: JobKind,
    },
}

/// Receives the events. Must be cheap: it is called from the job thread.
pub trait EventSink: Send + Sync {
    fn emit(&self, event: ServiceEvent);
}

/// For callers that do not listen.
pub struct NoEvents;

impl EventSink for NoEvents {
    fn emit(&self, _event: ServiceEvent) {}
}

/// Turns the archive crate's progress calls into a few events: at most one
/// every 100 ms (a backup of 3000 small files would send 3000 otherwise).
pub(crate) struct ProgressObserver<'a> {
    pub(crate) kind: JobKind,
    pub(crate) sink: &'a dyn EventSink,
    pub(crate) cancel: Arc<AtomicBool>,
    last: Option<Instant>,
}

pub(crate) const PROGRESS_EVERY: Duration = Duration::from_millis(100);

impl<'a> ProgressObserver<'a> {
    pub(crate) fn new(kind: JobKind, sink: &'a dyn EventSink, cancel: Arc<AtomicBool>) -> Self {
        Self {
            kind,
            sink,
            cancel,
            last: None,
        }
    }
}

impl Observer for ProgressObserver<'_> {
    fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    fn progress(&mut self, done: u64, total: u64) {
        let now = Instant::now();
        let due = self
            .last
            .is_none_or(|last| now.duration_since(last) >= PROGRESS_EVERY);
        if due || done >= total {
            self.last = Some(now);
            ss_log::step(|| format!("{} of {}", ss_log::size(done), ss_log::size(total)));
            self.sink.emit(ServiceEvent::JobProgress {
                kind: self.kind,
                done,
                total,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_are_tagged_for_the_page() {
        let event = ServiceEvent::JobProgress {
            kind: JobKind::Backup,
            done: 1,
            total: 2,
        };
        assert_eq!(
            serde_json::to_string(&event).expect("json"),
            r#"{"type":"jobProgress","kind":"backup","done":1,"total":2}"#
        );
    }
}
