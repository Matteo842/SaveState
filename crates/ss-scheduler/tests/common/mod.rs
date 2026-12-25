//! A small world for the scheduler tests: temporary save and backup
//! folders, a fake clock, a fake process list and a fake host that writes
//! empty backup files named like real ones.

#![allow(dead_code)]

use std::collections::{BTreeSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use jiff::Timestamp;
use jiff::tz::TimeZone;
use ss_model::{FolderName, ProfileId, ProfileSet, read_profiles};
use ss_platform::process::{ProcessError, ProcessList};
use ss_scheduler::{
    BackupOutcome, ChangeFeed, CloudOutcome, CloudTiming, FakeClock, Host, MissingRecord, NoFeed,
    RecordedEvents, Scheduler, SchedulerEvent, Snapshot, Tuning,
};

/// The fake clock starts at the real time (whole seconds): folders get the
/// real time as their modification time, and Windows cannot change that
/// for a folder, so the two clocks must agree at the start.
pub fn start() -> Timestamp {
    Timestamp::from_second(Timestamp::now().as_second()).expect("test world")
}

#[derive(Clone, Default)]
pub struct FakeProcesses(Arc<Mutex<Option<BTreeSet<String>>>>);

impl FakeProcesses {
    pub fn set(&self, names: &[&str]) {
        *self.0.lock().expect("lock") = Some(names.iter().map(|n| (*n).to_owned()).collect());
    }

    /// The list cannot be read.
    pub fn fail(&self) {
        *self.0.lock().expect("lock") = None;
    }
}

impl ProcessList for FakeProcesses {
    fn running_names(&self) -> Result<BTreeSet<String>, ProcessError> {
        self.0
            .lock()
            .expect("lock")
            .clone()
            .ok_or(ProcessError::Empty)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Call {
    Backup(String),
    Upload(Vec<String>),
    Sync,
}

pub struct FakeHost {
    pub clock: Arc<FakeClock>,
    pub snapshot: Mutex<Snapshot>,
    pub calls: Mutex<Vec<Call>>,
    pub backup_results: Mutex<VecDeque<BackupOutcome>>,
    pub cloud_results: Mutex<VecDeque<CloudOutcome>>,
    in_job: AtomicBool,
    /// Simulated length of a backup.
    pub backup_takes: Mutex<Duration>,
    /// The missing save folders kept between runs.
    pub missing: Mutex<Vec<MissingRecord>>,
}

impl FakeHost {
    fn start_job(&self) {
        assert!(
            !self.in_job.swap(true, Ordering::SeqCst),
            "two jobs at the same time"
        );
    }

    fn end_job(&self) {
        self.in_job.store(false, Ordering::SeqCst);
    }

    fn name_of(&self, id: ProfileId) -> (String, PathBuf) {
        let snapshot = self.snapshot.lock().expect("lock");
        let profile = snapshot.profiles.get(id).expect("profile");
        let folder = profile.as_saves().expect("saves").backup_folder.clone();
        (
            profile.name.clone(),
            snapshot.backup_root.join(folder.as_str()),
        )
    }

    fn cloud(&self) -> CloudOutcome {
        self.cloud_results
            .lock()
            .expect("lock")
            .pop_front()
            .unwrap_or(CloudOutcome::Done {
                uploaded: Vec::new(),
                failed: Vec::new(),
            })
    }
}

impl Host for FakeHost {
    fn snapshot(&self) -> Snapshot {
        self.snapshot.lock().expect("lock").clone()
    }

    fn backup(&self, profile: ProfileId) -> BackupOutcome {
        self.start_job();
        let (name, dir) = self.name_of(profile);
        self.calls.lock().expect("lock").push(Call::Backup(name));
        let outcome = self
            .backup_results
            .lock()
            .expect("lock")
            .pop_front()
            .unwrap_or_else(|| {
                // A real backup is named with the local time it started at
                // (UTC in these tests).
                let stamp = self.clock.now_wall().strftime("%Y%m%d_%H%M%S").to_string();
                let folder = dir
                    .file_name()
                    .expect("test world")
                    .to_string_lossy()
                    .into_owned();
                fs::create_dir_all(&dir).expect("test world");
                let archive = dir.join(format!("Backup_{folder}_{stamp}.zip"));
                fs::write(&archive, b"zip").expect("test world");
                BackupOutcome::Done { archive }
            });
        let takes = *self.backup_takes.lock().expect("lock");
        self.clock.advance(takes);
        self.end_job();
        outcome
    }

    fn upload_latest(&self, folders: &[FolderName]) -> CloudOutcome {
        self.start_job();
        self.calls.lock().expect("lock").push(Call::Upload(
            folders.iter().map(|f| f.as_str().to_owned()).collect(),
        ));
        let outcome = self.cloud();
        self.end_job();
        outcome
    }

    fn sync(&self) -> CloudOutcome {
        self.start_job();
        self.calls.lock().expect("lock").push(Call::Sync);
        let outcome = self.cloud();
        self.end_job();
        outcome
    }

    fn missing(&self) -> Vec<MissingRecord> {
        self.missing.lock().expect("lock").clone()
    }

    fn keep_missing(&self, records: &[MissingRecord]) {
        *self.missing.lock().expect("lock") = records.to_vec();
    }
}

pub trait WallNow {
    fn now_wall(&self) -> Timestamp;
}

impl WallNow for FakeClock {
    fn now_wall(&self) -> Timestamp {
        ss_scheduler::Clock::now(self).wall
    }
}

pub struct World {
    pub dir: tempfile::TempDir,
    pub backup_root: PathBuf,
    pub clock: Arc<FakeClock>,
    pub processes: FakeProcesses,
    pub host: Arc<FakeHost>,
    pub events: RecordedEvents,
    pub scheduler: Scheduler,
    pub elapsed: Duration,
}

fn scheduler(
    clock: &Arc<FakeClock>,
    processes: &FakeProcesses,
    feed: Box<dyn ChangeFeed>,
) -> Scheduler {
    Scheduler::new(
        Arc::clone(clock) as Arc<dyn ss_scheduler::Clock>,
        Box::new(processes.clone()),
        feed,
        Tuning::default(),
    )
    .with_time_zone(TimeZone::UTC)
}

/// One profile entry of `game_save_profiles.json`.
pub fn profile_json(name: &str, path: &Path, auto_backup: &str) -> String {
    let path = serde_json::to_string(&path.display().to_string()).expect("test world");
    format!(r#""{name}": {{"paths": [{path}], "auto_backup": {auto_backup}}}"#)
}

pub fn profiles(entries: &[String]) -> ProfileSet {
    read_profiles(&format!("{{{}}}", entries.join(",")))
        .expect("profiles")
        .set
}

impl World {
    pub fn new(entries: &[String]) -> Self {
        Self::with(entries, CloudTiming::default(), Box::new(NoFeed))
    }

    pub fn with(entries: &[String], cloud: CloudTiming, feed: Box<dyn ChangeFeed>) -> Self {
        Self::build(|_| profiles(entries), cloud, feed)
    }

    /// `make` gets the temporary folder, for profiles whose paths live in it.
    pub fn build(
        make: impl FnOnce(&Path) -> ProfileSet,
        cloud: CloudTiming,
        feed: Box<dyn ChangeFeed>,
    ) -> Self {
        let dir = tempfile::tempdir().expect("test world");
        let backup_root = dir.path().join("backups");
        fs::create_dir_all(&backup_root).expect("test world");
        let clock = Arc::new(FakeClock::starting_at(start()));
        let processes = FakeProcesses::default();
        processes.set(&["explorer.exe"]);
        let host = Arc::new(FakeHost {
            clock: Arc::clone(&clock),
            snapshot: Mutex::new(Snapshot {
                profiles: make(dir.path()),
                backup_root: backup_root.clone(),
                cloud,
            }),
            calls: Mutex::new(Vec::new()),
            backup_results: Mutex::new(VecDeque::new()),
            cloud_results: Mutex::new(VecDeque::new()),
            in_job: AtomicBool::new(false),
            backup_takes: Mutex::new(Duration::from_secs(2)),
            missing: Mutex::new(Vec::new()),
        });
        let scheduler = scheduler(&clock, &processes, feed);
        Self {
            dir,
            backup_root,
            clock,
            processes,
            host,
            events: RecordedEvents::default(),
            scheduler,
            elapsed: Duration::ZERO,
        }
    }

    /// SaveState is closed and started again: only what the host kept is
    /// still known.
    pub fn restart(&mut self) {
        self.scheduler = scheduler(&self.clock, &self.processes, Box::new(NoFeed));
    }

    pub fn path(&self, relative: &str) -> PathBuf {
        self.dir.path().join(relative)
    }

    /// Writes a save file with the fake clock's time as its time.
    pub fn write_save(&self, path: &Path, content: &[u8]) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("test world");
        }
        fs::write(path, content).expect("test world");
        let wall = self.clock.now_wall();
        let time = SystemTime::UNIX_EPOCH
            + Duration::from_secs(u64::try_from(wall.as_second()).expect("test world"));
        fs::File::options()
            .write(true)
            .open(path)
            .expect("test world")
            .set_modified(time)
            .expect("test world");
        // The folder's time too (3.x counted folders).
        if let Some(parent) = path.parent() {
            let _ = fs::File::open(parent).and_then(|f| f.set_modified(time));
        }
    }

    /// One step, then the clock moves by the wait it asked for (at most
    /// `limit`). Returns the wait.
    pub fn step(&mut self, limit: Duration) -> Duration {
        let wait = self.scheduler.step(self.host.as_ref(), &self.events);
        let by = wait.min(limit);
        self.clock.advance(by);
        self.elapsed += by;
        wait
    }

    /// One step, then exactly `by` of fake time.
    pub fn tick(&mut self, by: Duration) {
        self.scheduler.step(self.host.as_ref(), &self.events);
        self.clock.advance(by);
        self.elapsed += by;
    }

    /// Runs the scheduler for `span` of fake time.
    pub fn run_for(&mut self, span: Duration) {
        let end = self.elapsed + span;
        let mut zero_waits = 0;
        loop {
            let left = end.saturating_sub(self.elapsed);
            let wait = self.scheduler.step(self.host.as_ref(), &self.events);
            if left.is_zero() {
                break;
            }
            if wait.is_zero() {
                zero_waits += 1;
                assert!(zero_waits < 1000, "the scheduler never waits");
                continue;
            }
            let by = wait.min(left);
            self.clock.advance(by);
            self.elapsed += by;
        }
    }

    pub fn calls(&self) -> Vec<Call> {
        self.host.calls.lock().expect("lock").clone()
    }

    pub fn take_calls(&self) -> Vec<Call> {
        std::mem::take(&mut *self.host.calls.lock().expect("lock"))
    }

    pub fn backups_of(&self, name: &str) -> usize {
        self.calls()
            .iter()
            .filter(|c| **c == Call::Backup(name.to_owned()))
            .count()
    }

    pub fn events(&self) -> Vec<SchedulerEvent> {
        self.events.take()
    }

    pub fn push_backup_result(&self, outcome: BackupOutcome) {
        self.host
            .backup_results
            .lock()
            .expect("lock")
            .push_back(outcome);
    }

    pub fn push_cloud_result(&self, outcome: CloudOutcome) {
        self.host
            .cloud_results
            .lock()
            .expect("lock")
            .push_back(outcome);
    }

    pub fn set_profiles(&self, set: ProfileSet) {
        self.host.snapshot.lock().expect("lock").profiles = set;
    }
}

pub fn mins(n: u64) -> Duration {
    Duration::from_mins(n)
}

pub fn secs(n: u64) -> Duration {
    Duration::from_secs(n)
}

/// The wall time the world started at.
pub fn start_of(world: &World) -> Timestamp {
    let now = world.clock.now_wall();
    now.checked_sub(jiff::SignedDuration::try_from(world.elapsed).expect("test world"))
        .expect("test world")
}
