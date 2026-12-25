//! Automatic backup through the service, on a temporary sandbox: the
//! scheduler with a fake clock and the real service as its host.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use ss_cloud::{MemorySecretStore, SecretStore};
use ss_cloud_testkit::WebDavServer;
use ss_model::ProfileId;
use ss_platform::process::{ProcessError, ProcessList};
use ss_scheduler::{
    BackupOutcome, CloudOutcome, FakeClock, Host, NextRun, NoFeed, RecordedEvents, Scheduler,
    SchedulerEvent, Tuning,
};
use ss_service::{
    AUTO_BACKUP_LOCK_FILE_NAME, AUTO_BACKUP_STATE_FILE_NAME, AppService, BackupChoices, NoEvents,
    SANDBOX_MARKER_FILE_NAME, ServiceConfig, ServiceError, ServiceHost,
};

struct Fixture {
    _dir: tempfile::TempDir,
    root: PathBuf,
}

impl Fixture {
    /// Sandbox with the profile Alpha (one save file, automatic backup
    /// `auto`) and `cloud` as `cloud_settings.json`.
    fn new(auto: &serde_json::Value, cloud: Option<&serde_json::Value>) -> Self {
        let dir = tempfile::tempdir().expect("temp dir");
        let root = dir.path().join("sandbox");
        fs::create_dir_all(root.join("config")).expect("mkdir");
        fs::create_dir_all(root.join("backups")).expect("mkdir");
        fs::write(root.join(SANDBOX_MARKER_FILE_NAME), "test").expect("marker");
        let saves = root.join("saves/alpha");
        fs::create_dir_all(&saves).expect("mkdir");
        fs::write(saves.join("slot1.sav"), "alpha v1").expect("save");
        let fixture = Self { _dir: dir, root };
        fixture.write_settings(&fixture.root.join("backups"));
        fixture.write_profiles(auto);
        if let Some(cloud) = cloud {
            fs::write(
                fixture.config().join("cloud_settings.json"),
                cloud.to_string(),
            )
            .expect("cloud");
        }
        fixture
    }

    fn write_settings(&self, backups: &Path) {
        let settings = json!({
            "backup_base_dir": backups,
            "max_backups": 5,
            "check_free_space_enabled": false
        });
        fs::write(self.config().join("settings.json"), settings.to_string()).expect("settings");
    }

    fn write_profiles(&self, auto: &serde_json::Value) {
        let profiles = json!({
            "__metadata__": {"version": 1, "saved_at": "2026-12-01T10:00:00"},
            "profiles": {"Alpha": {
                "paths": [self.root.join("saves/alpha")],
                "backup_folder_name": "Alpha",
                "auto_backup": auto
            }}
        });
        fs::write(
            self.config().join("game_save_profiles.json"),
            profiles.to_string(),
        )
        .expect("profiles");
    }

    fn config(&self) -> PathBuf {
        self.root.join("config")
    }

    fn open(&self) -> AppService {
        AppService::open(ServiceConfig {
            config_dir: Some(self.config()),
            sandbox_root: Some(self.root.clone()),
        })
        .expect("open")
        .with_secret_store(Arc::new(MemorySecretStore::new()) as Arc<dyn SecretStore>)
    }
}

fn every_minute(sync_online: bool) -> serde_json::Value {
    json!({"enabled": true, "mode": "interval_changed", "interval_minutes": 1, "sync_online": sync_online})
}

fn zips(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir).map_or_default(|entries| {
        entries
            .filter_map(Result::ok)
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.to_ascii_lowercase().ends_with(".zip"))
            .collect()
    });
    names.sort();
    names
}

struct NoProcesses;

impl ProcessList for NoProcesses {
    fn running_names(&self) -> Result<std::collections::BTreeSet<String>, ProcessError> {
        Err(ProcessError::Unsupported)
    }
}

fn alpha(service: &AppService) -> ProfileId {
    let id = service.profiles().into_iter().next().expect("Alpha").id;
    ProfileId::parse(&id).expect("id")
}

/// Steps the scheduler over `span` of fake time.
fn run(
    scheduler: &mut Scheduler,
    clock: &FakeClock,
    host: &dyn Host,
    events: &RecordedEvents,
    span: Duration,
) {
    let mut left = span;
    for _ in 0..10_000 {
        let wait = scheduler.step(host, events);
        if left.is_zero() {
            return;
        }
        let by = wait.min(left);
        clock.advance(by);
        left -= by;
    }
    panic!("the scheduler never waits");
}

fn scheduler(clock: &Arc<FakeClock>) -> Scheduler {
    Scheduler::new(
        Arc::clone(clock) as Arc<dyn ss_scheduler::Clock>,
        Box::new(NoProcesses),
        Box::new(NoFeed),
        Tuning::default(),
    )
}

#[test]
fn an_automatic_backup_runs_through_the_service() {
    let fixture = Fixture::new(&every_minute(false), None);
    let service = fixture.open();
    let clock = Arc::new(FakeClock::starting_at(jiff::Timestamp::now()));
    let mut scheduler = scheduler(&clock);
    let events = RecordedEvents::default();
    let host = ServiceHost::new(&service, &NoEvents);
    run(
        &mut scheduler,
        &clock,
        &host,
        &events,
        Duration::from_secs(70),
    );
    assert_eq!(zips(&fixture.root.join("backups/Alpha")).len(), 1);
    assert!(
        events
            .take()
            .iter()
            .any(|e| matches!(e, SchedulerEvent::BackupDone { profile, .. } if profile == "Alpha"))
    );
    // Nothing changed: the next minutes make no copy.
    run(
        &mut scheduler,
        &clock,
        &host,
        &events,
        Duration::from_mins(3),
    );
    assert_eq!(zips(&fixture.root.join("backups/Alpha")).len(), 1);
}

#[test]
fn differs_from_3x_an_automatic_backup_never_creates_a_missing_backup_folder() {
    // 3.x made the folder (os.makedirs). With the backup drive unplugged,
    // or a Linux mount point not mounted, the backups went to another disk.
    let fixture = Fixture::new(&every_minute(false), None);
    let missing = fixture.root.join("unplugged/Backups");
    fixture.write_settings(&missing);
    let service = fixture.open();
    let id = alpha(&service);
    let error = service.auto_backup(id, &NoEvents).expect_err("no folder");
    assert!(matches!(error, ServiceError::BackupFolderMissing(_)));
    assert_eq!(error.code(), "backupFolderMissing");
    assert!(!missing.exists());
    // Through the host it is tried again later.
    let host = ServiceHost::new(&service, &NoEvents);
    assert!(matches!(
        host.backup(id),
        BackupOutcome::NotDone {
            code: "backupFolderMissing",
            retry: true,
            ..
        }
    ));
    assert!(!missing.exists());
    // The Backup button still makes it, as before.
    service
        .backup(
            &[id.to_string()],
            false,
            BackupChoices::default(),
            &NoEvents,
        )
        .expect("backup");
    assert_eq!(zips(&missing.join("Alpha")).len(), 1);
}

#[test]
fn missing_saves_are_reported_not_backed_up() {
    let fixture = Fixture::new(&every_minute(false), None);
    fs::remove_dir_all(fixture.root.join("saves/alpha")).expect("rm");
    let service = fixture.open();
    let host = ServiceHost::new(&service, &NoEvents);
    assert!(matches!(
        host.backup(alpha(&service)),
        BackupOutcome::NotDone {
            code: "pathsMissing",
            retry: false,
            ..
        }
    ));
}

#[test]
fn a_missing_save_folder_is_told_once_also_after_a_restart() {
    let fixture = Fixture::new(&every_minute(false), None);
    let state = fixture.config().join(AUTO_BACKUP_STATE_FILE_NAME);
    let saves = fixture.root.join("saves/alpha");
    let told_in_ten_minutes = || {
        // A new service and scheduler: SaveState started again.
        let service = fixture.open();
        let clock = Arc::new(FakeClock::starting_at(jiff::Timestamp::now()));
        let events = RecordedEvents::default();
        let host = ServiceHost::new(&service, &NoEvents);
        run(
            &mut scheduler(&clock),
            &clock,
            &host,
            &events,
            Duration::from_mins(10),
        );
        let told = events
            .take()
            .into_iter()
            .filter(|e| matches!(e, SchedulerEvent::SavesMissing { .. }))
            .count();
        (told, state.exists())
    };
    assert_eq!(told_in_ten_minutes(), (0, false));
    let backups = zips(&fixture.root.join("backups/Alpha"));
    assert_eq!(backups.len(), 1);
    let away = fixture.root.join("saves/moved");
    fs::rename(&saves, &away).expect("move");
    assert_eq!(told_in_ten_minutes(), (1, true));
    assert_eq!(told_in_ten_minutes(), (0, true));
    // Nothing was written or deleted because of it.
    assert!(!saves.exists());
    assert_eq!(zips(&fixture.root.join("backups/Alpha")), backups);
    fs::rename(&away, &saves).expect("back");
    assert_eq!(told_in_ten_minutes(), (0, false));
}

#[test]
fn the_upload_after_an_automatic_backup_reaches_the_cloud() {
    let remote = tempfile::tempdir().expect("temp dir");
    let server = WebDavServer::start(remote.path());
    let fixture = Fixture::new(
        &every_minute(true),
        Some(&json!({"active_provider": "webdav", "webdav_url": server.url()})),
    );
    let service = fixture.open();
    let clock = Arc::new(FakeClock::starting_at(jiff::Timestamp::now()));
    let mut scheduler = scheduler(&clock);
    let events = RecordedEvents::default();
    let host = ServiceHost::new(&service, &NoEvents);
    run(
        &mut scheduler,
        &clock,
        &host,
        &events,
        Duration::from_secs(70),
    );
    let local = zips(&fixture.root.join("backups/Alpha"));
    assert_eq!(local.len(), 1);
    let uploaded: Vec<String> = walk(remote.path())
        .into_iter()
        .filter(|n| n.to_ascii_lowercase().ends_with(".zip"))
        .collect();
    assert_eq!(uploaded, local);
    assert!(
        events
            .take()
            .iter()
            .any(|e| matches!(e, SchedulerEvent::UploadDone { .. }))
    );
}

fn walk(dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    for entry in fs::read_dir(dir).expect("dir").filter_map(Result::ok) {
        let path = entry.path();
        if path.is_dir() {
            out.extend(walk(&path));
        } else {
            out.push(entry.file_name().to_string_lossy().into_owned());
        }
    }
    out
}

#[test]
fn an_unreachable_cloud_is_tried_again_and_a_missing_setup_is_not() {
    // Nothing listens on port 9 (discard) of this computer.
    let fixture = Fixture::new(
        &every_minute(true),
        Some(&json!({"active_provider": "webdav", "webdav_url": "http://127.0.0.1:9/dav"})),
    );
    let service = fixture.open();
    let host = ServiceHost::new(&service, &NoEvents);
    let folder = ss_model::FolderName::from_stored("Alpha").expect("folder");
    assert!(matches!(
        host.upload_latest(std::slice::from_ref(&folder)),
        CloudOutcome::Failed { .. }
    ));
    // No cloud_settings.json: Google Drive without a sign-in.
    let fixture = Fixture::new(&every_minute(true), None);
    let service = fixture.open();
    let host = ServiceHost::new(&service, &NoEvents);
    assert!(matches!(host.sync(), CloudOutcome::NeedsSetup { .. }));
}

#[test]
fn only_one_automatic_backup_runs_per_configuration() {
    let fixture = Fixture::new(&every_minute(false), None);
    let service = fixture.open();
    let lock = service.lock_auto_backup().expect("first");
    assert_eq!(
        lock.path(),
        fixture.config().join(AUTO_BACKUP_LOCK_FILE_NAME)
    );
    let other = fixture.open();
    assert!(matches!(
        other.lock_auto_backup(),
        Err(ServiceError::AutoBackupRunning(_))
    ));
    drop(lock);
    other.lock_auto_backup().expect("free again");
}

#[test]
fn profiles_changed_by_another_program_are_read_again() {
    let fixture = Fixture::new(&every_minute(false), None);
    let service = fixture.open();
    assert!(!service.reload_if_changed());
    let watched = |service: &AppService| {
        ss_scheduler::watched_profiles(
            &service.auto_backup_snapshot().profiles,
            &fixture.root.join("backups"),
        )
        .len()
    };
    assert_eq!(watched(&service), 1);
    fixture.write_profiles(&json!({"enabled": false}));
    // A different size: noticed even if the time did not move yet.
    assert!(service.reload_if_changed());
    assert_eq!(watched(&service), 0);
}

#[test]
fn the_snapshot_reads_the_cloud_timing() {
    let fixture = Fixture::new(
        &every_minute(false),
        Some(
            &json!({"auto_sync_on_startup": true, "auto_sync_enabled": true, "auto_sync_interval_hours": 6}),
        ),
    );
    let service = fixture.open();
    let timing = service.auto_backup_snapshot().cloud;
    assert!(timing.startup_sync);
    assert_eq!(timing.periodic_interval(), Some(Duration::from_hours(6)));
}

#[test]
fn the_status_runs_nothing() {
    let fixture = Fixture::new(&every_minute(false), None);
    let service = fixture.open();
    let view = service.auto_backup_status();
    assert_eq!(view.profiles.len(), 1);
    assert_eq!(view.profiles[0].changed, Some(true), "no backup yet");
    assert!(matches!(view.profiles[0].next, NextRun::CheckAt { .. }));
    assert_eq!(
        zips(&fixture.root.join("backups/Alpha")),
        Vec::<String>::new()
    );
}

#[test]
fn a_notification_knows_the_backups_kept_of_the_profile() {
    let fixture = Fixture::new(&every_minute(true), None);
    let service = fixture.open();
    service
        .auto_backup(alpha(&service), &NoEvents)
        .expect("backup");
    let notice = service.notice_profile("Alpha").expect("Alpha");
    assert_eq!((notice.kept, notice.max_backups), (Some(1), 5));
    assert_eq!(notice.folder.as_deref(), Some("Alpha"));
    assert_eq!(service.notice_profile("Nobody"), None);
}
