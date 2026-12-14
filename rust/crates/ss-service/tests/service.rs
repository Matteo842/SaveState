//! The service on a real temporary folder: a sandbox with a 3.x
//! configuration, saves and a backup folder. Nothing outside the temporary
//! folder is read or written (`--config-dir` is always given).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde_json::json;
use ss_service::{
    AppService, BackupChoices, EventSink, JobKind, NoEvents, OutcomeStatus, RestoreRequest,
    SANDBOX_MARKER_FILE_NAME, ServiceConfig, ServiceError, ServiceEvent,
};

struct Fixture {
    _dir: tempfile::TempDir,
    root: PathBuf,
}

impl Fixture {
    /// Sandbox with Alpha and Beta (Beta is a favorite), and the group
    /// Pack with Gamma inside. Each profile has one save folder with one file.
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("temp dir");
        let root = dir.path().join("sandbox");
        fs::create_dir_all(root.join("config")).expect("mkdir");
        fs::write(root.join(SANDBOX_MARKER_FILE_NAME), "test").expect("marker");
        for game in ["alpha", "beta", "gamma"] {
            let saves = root.join("saves").join(game);
            fs::create_dir_all(&saves).expect("mkdir");
            fs::write(saves.join("slot1.sav"), format!("{game} v1")).expect("save");
        }
        let fixture = Self { _dir: dir, root };
        fixture.write_settings(&fixture.root.join("backups"));
        let saves = |game: &str| fixture.root.join("saves").join(game);
        let profiles = json!({
            "__metadata__": {"version": 1, "saved_at": "2026-12-01T10:00:00"},
            "profiles": {
                "Alpha": {"paths": [saves("alpha")], "backup_folder_name": "Alpha"},
                "Beta": {"paths": [saves("beta")], "backup_folder_name": "Beta"},
                "Pack": {"type": "group", "profiles": ["Gamma"]},
                "Gamma": {
                    "paths": [saves("gamma")],
                    "backup_folder_name": "Gamma",
                    "member_of_group": "Pack"
                }
            }
        });
        fs::write(
            fixture.config().join("game_save_profiles.json"),
            serde_json::to_string_pretty(&profiles).expect("json"),
        )
        .expect("profiles");
        fs::write(
            fixture.config().join("favorites_status.json"),
            r#"{"Beta": true}"#,
        )
        .expect("favorites");
        fixture
    }

    fn config(&self) -> PathBuf {
        self.root.join("config")
    }

    fn write_settings(&self, backups: &Path) {
        let settings = json!({
            "backup_base_dir": backups,
            "max_backups": 2,
            "check_free_space_enabled": false,
            "theme": "dark"
        });
        fs::write(
            self.config().join("settings.json"),
            serde_json::to_string_pretty(&settings).expect("json"),
        )
        .expect("settings");
    }

    fn open(&self) -> AppService {
        AppService::open(ServiceConfig {
            config_dir: Some(self.config()),
            sandbox_root: Some(self.root.clone()),
        })
        .expect("open")
    }
}

fn id(service: &AppService, name: &str) -> String {
    service
        .profiles()
        .into_iter()
        .find(|row| row.name == name)
        .map(|row| row.id)
        .or_else(|| {
            service
                .profiles()
                .into_iter()
                .flat_map(|row| row.members)
                .find(|member| member.name == name)
                .map(|member| member.id)
        })
        .expect("profile")
}

#[derive(Default)]
struct Collect(Mutex<Vec<ServiceEvent>>);

impl EventSink for Collect {
    fn emit(&self, event: ServiceEvent) {
        self.0.lock().expect("lock").push(event);
    }
}

#[test]
fn home_rows_put_favorites_first_and_show_groups_not_their_members() {
    let fixture = Fixture::new();
    let service = fixture.open();
    let rows = service.profiles();
    let names: Vec<&str> = rows.iter().map(|row| row.name.as_str()).collect();
    assert_eq!(names, ["Beta", "Alpha", "Pack"]);
    assert!(rows[0].favorite);
    assert!(rows[2].is_group);
    assert_eq!(rows[2].members.len(), 1);
    assert!(rows.iter().all(|row| row.backup_count == 0));

    let info = service.info();
    assert_eq!(info.theme, "dark");
    assert_eq!(info.config_location, "explicit");
    assert!(info.sandbox_root.is_some());
}

#[test]
fn backup_then_list_then_rotation_keeps_the_newest() {
    let fixture = Fixture::new();
    let service = fixture.open();
    let alpha = id(&service, "Alpha");
    let events = Collect::default();

    let report = service
        .backup(
            std::slice::from_ref(&alpha),
            false,
            BackupChoices::default(),
            &events,
        )
        .expect("backup");
    assert_eq!(report.count(OutcomeStatus::Done), 1);
    let done = &report.results[0];
    assert_eq!(done.kept, Some(1));
    assert_eq!(done.max_backups, Some(2));
    let events = events.0.into_inner().expect("events");
    assert!(matches!(
        events.first(),
        Some(ServiceEvent::JobStarted {
            kind: JobKind::Backup,
            ..
        })
    ));
    assert!(matches!(
        events.last(),
        Some(ServiceEvent::JobFinished { .. })
    ));

    // Backup All: every profile with saves, group members included. The
    // names carry the time to the second, so wait for a new one.
    std::thread::sleep(std::time::Duration::from_millis(1100));
    let report = service
        .backup(&[], true, BackupChoices::default(), &NoEvents)
        .expect("backup all");
    assert_eq!(report.count(OutcomeStatus::Done), 3);
    let rows = service.profiles();
    let alpha_row = rows.iter().find(|row| row.name == "Alpha").expect("row");
    assert_eq!(alpha_row.backup_count, 2);
    assert!(alpha_row.last_backup.is_some());
    let pack = rows.iter().find(|row| row.name == "Pack").expect("row");
    assert_eq!(pack.backup_count, 1);

    std::thread::sleep(std::time::Duration::from_millis(1100));
    service
        .backup(
            std::slice::from_ref(&alpha),
            false,
            BackupChoices::default(),
            &NoEvents,
        )
        .expect("third backup");
    assert_eq!(service.backups(&alpha).expect("list").len(), 2);
}

#[test]
fn lock_is_kept_by_delete_and_restore_brings_the_saves_back() {
    let fixture = Fixture::new();
    let service = fixture.open();
    let alpha = id(&service, "Alpha");
    service
        .backup(
            std::slice::from_ref(&alpha),
            false,
            BackupChoices::default(),
            &NoEvents,
        )
        .expect("backup");
    let save = fixture.root.join("saves/alpha/slot1.sav");
    fs::write(&save, "alpha broken").expect("damage");

    let backups = service.backups(&alpha).expect("list");
    let archive = PathBuf::from(&backups[0].path);
    let request = RestoreRequest::Archive {
        profile: alpha.clone(),
        archive: archive.clone(),
    };
    let preview = service.preview_restore(&request).expect("preview");
    assert_eq!(preview.restores.len(), 1);
    assert!(preview.restores[0].targets[0].replaced);
    let report = service.restore(&request, &NoEvents).expect("restore");
    assert_eq!(report.count(OutcomeStatus::Done), 1);
    assert_eq!(fs::read_to_string(&save).expect("read"), "alpha v1");

    service.set_lock(&alpha, Some(&archive)).expect("lock");
    assert!(service.backups(&alpha).expect("list")[0].locked);
    let deleted = service
        .delete_backups(&alpha, std::slice::from_ref(&archive))
        .expect("delete");
    assert_eq!(deleted.deleted, Vec::<String>::new());
    assert_eq!(deleted.kept_locked.len(), 1);
    service.set_lock(&alpha, None).expect("unlock");
    let deleted = service
        .delete_backups(&alpha, std::slice::from_ref(&archive))
        .expect("delete");
    assert_eq!(deleted.deleted.len(), 1);
    assert!(service.backups(&alpha).expect("list").is_empty());
}

#[test]
fn group_restore_restores_the_newest_backup_of_each_member() {
    let fixture = Fixture::new();
    let service = fixture.open();
    let pack = id(&service, "Pack");
    service
        .backup(
            std::slice::from_ref(&pack),
            false,
            BackupChoices::default(),
            &NoEvents,
        )
        .expect("backup");
    let save = fixture.root.join("saves/gamma/slot1.sav");
    fs::write(&save, "gamma broken").expect("damage");
    let report = service
        .restore(
            &RestoreRequest::Latest {
                profiles: vec![pack],
            },
            &NoEvents,
        )
        .expect("restore");
    assert_eq!(report.count(OutcomeStatus::Done), 1);
    assert_eq!(fs::read_to_string(&save).expect("read"), "gamma v1");
}

#[test]
fn writes_outside_the_sandbox_are_refused() {
    let fixture = Fixture::new();
    let outside = fixture.root.parent().expect("parent").join("real-backups");
    fixture.write_settings(&outside);
    let service = fixture.open();
    let alpha = id(&service, "Alpha");
    let error = service
        .backup(&[alpha], false, BackupChoices::default(), &NoEvents)
        .expect_err("refused");
    assert!(matches!(error, ServiceError::OutsideSandbox { .. }));
    assert!(!outside.exists());
    assert!(matches!(
        service.set_theme("light"),
        Err(ServiceError::OutsideSandbox { .. })
    ));

    // A configuration folder outside the sandbox is refused at once.
    let error = AppService::open(ServiceConfig {
        config_dir: Some(fixture.config()),
        sandbox_root: Some(fixture.root.join("saves")),
    })
    .err()
    .expect("refused");
    assert!(matches!(error, ServiceError::OutsideSandbox { .. }));
}

#[test]
fn favorites_and_theme_are_saved() {
    let fixture = Fixture::new();
    let service = fixture.open();
    let alpha = id(&service, "Alpha");
    service.set_favorite(&alpha, true).expect("star");
    let names: Vec<String> = service.profiles().into_iter().map(|row| row.name).collect();
    assert_eq!(names, ["Alpha", "Beta", "Pack"]);

    service.set_theme("light").expect("theme");
    assert_eq!(service.info().theme, "light");
    let reopened = fixture.open();
    assert_eq!(reopened.info().theme, "light");
}

#[test]
fn unknown_profiles_are_errors_not_panics() {
    let fixture = Fixture::new();
    let service = fixture.open();
    assert!(matches!(
        service.backups("not-an-id"),
        Err(ServiceError::UnknownProfile(_))
    ));
    assert!(service.save_folder("not-an-id").is_none());
    assert!(
        service
            .backup_folder(None)
            .ends_with(Path::new("sandbox").join("backups"))
    );
}
