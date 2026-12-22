//! `ss-scheduler`: the automatic backup and the cloud sync timing.
//!
//! - Automatic backup in the three 3.x modes (`interval_changed`,
//!   `interval_fixed`, `process_close`), with the same per-profile keys.
//! - Quiet check: a save that is being written is never archived.
//! - File events ([`NotifyFeed`]) end waits early and spare walking folders
//!   that did not change; network folders are always walked.
//! - Save folders that disappeared are told once, not taken for "nothing
//!   changed"; a drive that is only unplugged is not told for a week.
//! - Cloud: sync at startup, periodic sync, upload after an automatic
//!   backup ("Sync backups online"), with retries when offline.
//!
//! [`Scheduler`] holds every rule and never sleeps: tests drive it with a
//! [`FakeClock`]. [`run`] is the loop for the GUI and the command line. The
//! jobs themselves run in the [`Host`] (`ss-service`), like every other
//! backup.
//!
//! Every intended difference from 3.x is named in a `differs_from_3x_*`
//! test.

mod clock;
mod cloud;
mod events;
mod files;
mod host;
mod missing;
mod profiles;
mod runner;
mod scheduler;
mod status;
mod tuning;
mod watch;

pub use clock::{Clock, FakeClock, Moment, SystemClock};
pub use events::{
    NoSchedulerEvents, RecordedEvents, SchedulerEvent, SchedulerSink, SyncKind, Trigger,
};
pub use files::Fingerprint;
pub use host::{
    BackupOutcome, CloudFailure, CloudOutcome, CloudTiming, Host, SYNC_INTERVAL_RANGE_HOURS,
    Snapshot,
};
pub use missing::{MissingKind, MissingRecord, MissingSaves};
pub use profiles::{Watched, watched_profiles};
pub use runner::{Signal, run};
pub use scheduler::Scheduler;
pub use status::{CloudStatus, NextRun, ProfileStatus, StatusView};
pub use tuning::Tuning;
pub use watch::{ChangeFeed, Changes, FakeFeed, NoFeed, NotifyFeed, Wake, is_reliable};
