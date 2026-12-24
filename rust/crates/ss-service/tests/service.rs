//! The service on a real temporary folder: a sandbox with a 3.x
//! configuration, saves and a backup folder. Nothing outside the temporary
//! folder is read or written (`--config-dir` is always given).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde_json::json;
use ss_emulators::{EmuContext, Emulators};
use ss_service::{
    AppService, BackupChoices, Detection, DropView, EmulatorProfiles, EventSink, ForgetRomFolder,
    GameRequest, JobKind, NewProfile, NoEvents, OutcomeStatus, RestoreRequest, RomFolderRequest,
    SANDBOX_MARKER_FILE_NAME, ServiceConfig, ServiceError, ServiceEvent,
};
use ss_sources::drop::{DropPayload, DroppedItem};
use ss_sources::py::{Environ, Os};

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
        service.set_theme("light", None),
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

    service.set_theme("light", None).expect("theme");
    assert_eq!(service.info().theme, "light");
    let reopened = fixture.open();
    assert_eq!(reopened.info().theme, "light");
}

#[test]
fn each_side_remembers_its_theme() {
    let fixture = Fixture::new();
    let service = fixture.open();
    let sides = |service: &AppService| {
        let info = service.info();
        (info.theme, info.theme_dark, info.theme_light)
    };
    let are = |a: &str, b: &str, c: &str| (a.to_owned(), b.to_owned(), c.to_owned());
    assert_eq!(sides(&service), are("dark", "dark", "light"));

    service.set_theme("dark", Some("oled")).expect("oled");
    service.set_theme("light", None).expect("the sun");
    assert_eq!(sides(&service), are("light", "oled", "light"));
    service.set_theme("dark", None).expect("the moon");
    assert_eq!(sides(&fixture.open()), are("dark", "oled", "light"));

    // `theme` is what 3.x reads: never a name it does not know.
    let settings = settings_json(&fixture);
    assert_eq!(settings["theme"], "dark");
    assert_eq!(settings["theme_dark"], "oled");
    assert!(settings.get("theme_light").is_none());

    let long = "a".repeat(41);
    for id in ["", "-x", "../oled", "OLED", "a b", "a\u{e8}", &long] {
        service.set_theme("dark", Some(id)).expect_err(id);
    }
    assert_eq!(sides(&service), are("dark", "oled", "light"));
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

// ---- Drop and new profile ---------------------------------------------------

fn profiles_json(fixture: &Fixture) -> serde_json::Value {
    let text = fs::read_to_string(fixture.config().join("game_save_profiles.json")).expect("read");
    serde_json::from_str(&text).expect("json")
}

fn drop_file(service: &AppService, path: &Path) -> DropView {
    let payload = DropPayload {
        text: None,
        items: vec![DroppedItem::Local(path.display().to_string())],
    };
    service.identify_drop(&payload, None)
}

#[test]
fn a_launcher_link_is_a_game_and_a_website_link_is_refused() {
    let fixture = Fixture::new();
    let service = fixture.open();
    let links = fixture.root.join("links");
    fs::create_dir_all(&links).expect("mkdir");
    let epic = links.join("Celeste.url");
    fs::write(
        &epic,
        "[InternetShortcut]\nURL=com.epicgames.launcher://apps/abc?action=launch&silent=true\n",
    )
    .expect("url");
    let web = links.join("News.url");
    fs::write(&web, "[InternetShortcut]\nURL=https://example.com/\n").expect("url");

    let DropView::Game { request, existing } = drop_file(&service, &epic) else {
        panic!("expected a game");
    };
    assert_eq!(request.profile_name, "Celeste");
    assert_eq!(existing, None);

    assert_eq!(
        drop_file(&service, &web),
        DropView::Message {
            code: "notALauncherLink",
            values: vec!["News.url".into()]
        }
    );
}

#[test]
fn a_dropped_name_that_exists_is_reported() {
    let fixture = Fixture::new();
    let service = fixture.open();
    let link = fixture.root.join("Alpha.url");
    fs::write(&link, "[InternetShortcut]\nURL=uplay://launch/1\n").expect("url");
    let DropView::Game { existing, .. } = drop_file(&service, &link) else {
        panic!("expected a game");
    };
    assert_eq!(existing, Some("profile"));
}

#[test]
fn create_profile_checks_the_path_and_saves_the_profile() {
    let fixture = Fixture::new();
    let service = fixture.open();
    let saves = fixture.root.join("saves").join("delta");
    fs::create_dir_all(&saves).expect("mkdir");
    fs::write(saves.join("slot1.sav"), "delta").expect("save");
    let new = |name: &str, path: &Path| NewProfile {
        name: name.into(),
        path: path.display().to_string(),
        executable: None,
        install_dir: Some(fixture.root.display().to_string()),
        overwrite: false,
    };

    let missing = fixture.root.join("nope");
    let error = service
        .create_profile(&new("Delta", &missing))
        .expect_err("missing");
    assert_eq!(error.view().code, "pathNotFound");
    let error = service
        .create_profile(&new("Alpha", &saves))
        .expect_err("exists");
    assert_eq!(error.view().code, "profileExists");
    let error = service
        .create_profile(&new("Pack", &saves))
        .expect_err("group");
    assert_eq!(error.view().code, "profileExists");

    let id = service
        .create_profile(&new("Delta", &saves))
        .expect("created");
    assert_eq!(service.save_folder(&id), Some(saves.clone()));
    let file = profiles_json(&fixture);
    let delta = &file["profiles"]["Delta"];
    assert_eq!(delta["backup_folder_name"], "Delta");
    assert_eq!(
        delta["game_install_dir"],
        fixture.root.display().to_string()
    );
    assert!(delta.get("game_executable").is_none());
    // A backup of the new profile works.
    let report = service
        .backup(&[id], false, BackupChoices::default(), &NoEvents)
        .expect("backup");
    assert_eq!(report.results[0].status, OutcomeStatus::Done);
}

#[test]
fn differs_from_3x_overwrite_keeps_profile_settings() {
    // 3.x replaced the whole entry: the profile's own settings were lost.
    let fixture = Fixture::new();
    let mut file = profiles_json(&fixture);
    file["profiles"]["Alpha"]["use_profile_overrides"] = json!(true);
    file["profiles"]["Alpha"]["overrides"] = json!({"max_backups": 7});
    fs::write(
        fixture.config().join("game_save_profiles.json"),
        serde_json::to_string_pretty(&file).expect("json"),
    )
    .expect("write");
    let service = fixture.open();
    let rows_before = service.profiles().len();
    let saves = fixture.root.join("saves").join("beta");
    let id_after = service
        .create_profile(&NewProfile {
            name: "Alpha".into(),
            path: saves.display().to_string(),
            executable: None,
            install_dir: None,
            overwrite: true,
        })
        .expect("overwritten");
    // Same entry (a 3.x file gets its ids at the first save, so compare
    // after it): no second Alpha, the id is the one of Alpha.
    assert_eq!(id_after, id(&service, "Alpha"));
    assert_eq!(service.profiles().len(), rows_before);
    assert_eq!(service.save_folder(&id_after), Some(saves));
    let alpha = &profiles_json(&fixture)["profiles"]["Alpha"];
    assert_eq!(alpha["overrides"]["max_backups"], 7);
    assert_eq!(alpha["backup_folder_name"], "Alpha");
}

#[test]
fn detection_finds_the_folder_named_in_the_game_ini() {
    // Reads the real user folders too (the heuristic search), never writes.
    let fixture = Fixture::new();
    let service = fixture.open();
    let game = fixture.root.join("games").join("Zeta Quest");
    let saves = fixture.root.join("saves").join("zeta");
    fs::create_dir_all(&game).expect("mkdir");
    fs::create_dir_all(&saves).expect("mkdir");
    fs::write(saves.join("slot1.sav"), "zeta").expect("save");
    fs::write(
        game.join("settings.ini"),
        format!("[Settings]\nSavePath={}\n", saves.display()),
    )
    .expect("ini");
    let request = GameRequest {
        profile_name: "Zeta Quest".into(),
        install_dir: Some(game.display().to_string()),
        steam_app_id: None,
        executable: None,
        with_steam_games: false,
    };
    let Detection::Found { paths } = service.detect_save_paths(&request, None).expect("search")
    else {
        panic!("expected found");
    };
    let first = &paths[0];
    assert_eq!(first.path, saves.display().to_string());
    assert!(first.score >= 1000);
    // From an INI: no flag from the search, the quick look sees slot1.sav.
    assert_eq!(first.has_saves, Some(true));
    assert!(first.rest.ends_with("zeta"));
}

#[test]
fn new_profile_names_are_cleaned_and_checked_as_3x() {
    let fixture = Fixture::new();
    let service = fixture.open();
    assert_eq!(
        service
            .check_new_profile_name("  Delta: Quest ")
            .expect("ok"),
        "Delta Quest"
    );
    let code = |typed: &str| {
        service
            .check_new_profile_name(typed)
            .expect_err("refused")
            .view()
    };
    assert_eq!(code("   ").code, "profileNameEmpty");
    assert_eq!(code("???").code, "invalidProfileName");
    let taken = code("Alpha");
    assert_eq!(
        (taken.code, taken.details),
        ("profileExists", vec!["Alpha".to_string()])
    );
}

// ---- Profile editor and settings panel --------------------------------------

fn edit_of(service: &AppService, name: &str) -> ss_service::ProfileEdit {
    let view = service.profile_for_edit(&id(service, name)).expect("view");
    ss_service::ProfileEdit {
        id: view.id,
        name: view.name,
        path: view.path,
        overrides: view.overrides,
        auto_backup: None,
        icon: None,
    }
}

#[test]
fn the_editor_shows_global_values_until_the_profile_has_its_own() {
    let fixture = Fixture::new();
    let service = fixture.open();
    let view = service
        .profile_for_edit(&id(&service, "Alpha"))
        .expect("view");
    assert_eq!(view.name, "Alpha");
    assert_eq!(view.path_warning, None);
    assert!(!view.overrides.enabled);
    // Global values of the fixture (max_backups 2, no space check).
    assert_eq!(view.overrides.max_backups, 2);
    assert!(!view.overrides.check_free_space);
    assert_eq!(view.auto_backup.mode, "process_close");
    assert_eq!(view.auto_backup.interval_minutes, 60);
    assert!(!view.has_custom_icon);

    let mut edit = edit_of(&service, "Alpha");
    edit.overrides.enabled = true;
    edit.overrides.max_backups = 7;
    edit.overrides.compression = "stored".into();
    edit.overrides.max_source_size_mb = -1;
    assert_eq!(service.update_profile(&edit).expect("saved"), "Alpha");
    let reopened = fixture.open();
    let view = reopened
        .profile_for_edit(&id(&reopened, "Alpha"))
        .expect("view");
    assert!(view.overrides.enabled);
    assert_eq!(view.overrides.max_backups, 7);
    assert_eq!(view.overrides.compression, "stored");
    assert_eq!(view.overrides.max_source_size_mb, -1);

    // Switched off: the global values show, the stored ones stay.
    let mut edit = edit_of(&reopened, "Alpha");
    edit.overrides.enabled = false;
    reopened.update_profile(&edit).expect("saved");
    let file = profiles_json(&fixture);
    assert_eq!(file["profiles"]["Alpha"]["overrides"]["max_backups"], 7);
    assert_eq!(
        reopened
            .profile_for_edit(&id(&reopened, "Alpha"))
            .expect("view")
            .overrides
            .max_backups,
        2
    );
}

fn auto_edit(mode: &str, minutes: u32, process: &[&str]) -> ss_service::AutoBackupEdit {
    ss_service::AutoBackupEdit {
        enabled: true,
        mode: mode.into(),
        interval_minutes: minutes,
        process_names: process.iter().map(|name| (*name).to_string()).collect(),
        sync_online: false,
    }
}

#[test]
fn automatic_backup_is_saved_with_the_3x_keys() {
    let fixture = Fixture::new();
    let service = fixture.open();
    let mut edit = edit_of(&service, "Alpha");

    // Off on a profile that never had it: nothing is written.
    edit.auto_backup = Some(ss_service::AutoBackupEdit {
        enabled: false,
        ..auto_edit("process_close", 60, &[])
    });
    service.update_profile(&edit).expect("saved");
    assert!(profiles_json(&fixture)["profiles"]["Alpha"]["auto_backup"].is_null());

    edit.auto_backup = Some(auto_edit(
        "process_close",
        60,
        &[" Game.exe ", "", "Game.exe", "Launcher.exe"],
    ));
    service.update_profile(&edit).expect("saved");
    assert_eq!(
        profiles_json(&fixture)["profiles"]["Alpha"]["auto_backup"],
        serde_json::json!({
            "enabled": true,
            "mode": "process_close",
            "interval_minutes": 60,
            "process_names": ["Game.exe", "Launcher.exe"],
            "sync_online": false
        })
    );
    assert_eq!(service.background().auto_backup, ["Alpha"]);
    assert!(service.background().keeps_running());

    // The online sync allows no shorter interval than 15 minutes.
    edit.auto_backup = Some(ss_service::AutoBackupEdit {
        sync_online: true,
        ..auto_edit("interval_changed", 5, &["Game.exe"])
    });
    service.update_profile(&edit).expect("saved");
    let view = service
        .profile_for_edit(&id(&service, "Alpha"))
        .expect("view")
        .auto_backup;
    assert_eq!((view.mode, view.interval_minutes), ("interval_changed", 15));
    assert!(view.enabled && view.sync_online && view.process_names.is_empty());

    // Without the box, the profile keeps what it has.
    edit.auto_backup = None;
    service.update_profile(&edit).expect("saved");
    assert_eq!(service.background().auto_backup, ["Alpha"]);

    for (mode, minutes) in [
        ("sometimes", 60),
        ("interval_fixed", 0),
        ("interval_fixed", u32::MAX),
    ] {
        edit.auto_backup = Some(auto_edit(mode, minutes, &[]));
        let error = service.update_profile(&edit).expect_err("refused");
        assert_eq!(error.view().code, "invalidValue");
    }
}

#[test]
fn differs_from_3x_game_close_without_a_process_is_refused() {
    // 3.x saved "When the game is closed" with an empty list: the box was
    // ticked and no backup was ever made.
    let fixture = Fixture::new();
    let service = fixture.open();
    let mut edit = edit_of(&service, "Alpha");
    edit.auto_backup = Some(auto_edit("process_close", 60, &["  "]));
    let error = service.update_profile(&edit).expect_err("refused");
    assert_eq!(error.view().code, "noGameProcess");

    // A profile that knows its game needs nothing typed.
    let mut file = profiles_json(&fixture);
    file["profiles"]["Alpha"]["game_executable"] =
        serde_json::json!(fixture.root.join("game").join("Alpha Quest.exe"));
    fs::write(
        fixture.config().join("game_save_profiles.json"),
        file.to_string(),
    )
    .expect("write");
    let service = fixture.open();
    let view = service
        .profile_for_edit(&id(&service, "Alpha"))
        .expect("view");
    assert_eq!(view.detected_process.as_deref(), Some("Alpha Quest.exe"));
    let mut edit = edit_of(&service, "Alpha");
    edit.auto_backup = Some(auto_edit("process_close", 60, &[]));
    service.update_profile(&edit).expect("saved");
    assert_eq!(
        profiles_json(&fixture)["profiles"]["Alpha"]["auto_backup"]["process_names"],
        serde_json::json!(["Alpha Quest.exe"])
    );
}

#[test]
fn the_tray_setting_is_saved_and_can_turn_automatic_backup_off() {
    let fixture = Fixture::new();
    let service = fixture.open();
    assert!(!service.background().keeps_running());
    service.set_minimize_to_tray(true).expect("saved");
    assert!(fixture.open().settings_for_edit().minimize_to_tray);

    let mut profile = edit_of(&service, "Alpha");
    profile.auto_backup = Some(auto_edit("interval_fixed", 30, &[]));
    service.update_profile(&profile).expect("saved");
    let view = service.settings_for_edit();
    assert_eq!(view.auto_backup_profiles, ["Alpha"]);
    assert!(!view.periodic_sync);

    let mut edit = ss_service::SettingsEdit {
        backup_base_dir: view.backup_base_dir,
        create_dir: false,
        max_backups: view.max_backups,
        max_source_size_mb: view.max_source_size_mb,
        compression: view.compression,
        check_free_space: view.check_free_space,
        shorten_paths: view.shorten_paths,
        show_profile_icons: view.show_profile_icons,
        check_updates: true,
        minimize_to_tray: false,
        disable_auto_backup: false,
    };
    service.update_settings(&edit).expect("saved");
    // Still running in the background, for the profile.
    let background = service.background();
    assert!(!background.minimize_to_tray && background.keeps_running());

    edit.disable_auto_backup = true;
    service.update_settings(&edit).expect("saved");
    assert!(!service.background().keeps_running());
    let auto = &profiles_json(&fixture)["profiles"]["Alpha"]["auto_backup"];
    assert_eq!(
        (&auto["enabled"], &auto["interval_minutes"]),
        (&false.into(), &30.into())
    );
}

#[test]
fn the_editor_refuses_bad_names_and_paths() {
    let fixture = Fixture::new();
    let service = fixture.open();
    let code = |edit: &ss_service::ProfileEdit| {
        service
            .update_profile(edit)
            .expect_err("refused")
            .view()
            .code
    };
    let mut edit = edit_of(&service, "Alpha");
    edit.name = "Beta".into();
    assert_eq!(code(&edit), "profileExists");
    edit.name = "Pack".into();
    assert_eq!(code(&edit), "profileExists");
    edit.name = "  ".into();
    assert_eq!(code(&edit), "invalidProfileName");

    let mut edit = edit_of(&service, "Alpha");
    edit.path = fixture.root.join("nope").display().to_string();
    assert_eq!(code(&edit), "pathNotFound");
    let inside = fixture.root.join("backups").join("Alpha");
    fs::create_dir_all(&inside).expect("mkdir");
    edit.path = inside.display().to_string();
    assert_eq!(code(&edit), "pathInsideBackup");

    let group = id(&service, "Pack");
    assert!(service.profile_for_edit(&group).is_err());
}

#[test]
fn differs_from_3x_rename_keeps_note_and_lock() {
    // 3.x moved only the favorite star: the note and the lock were lost.
    let fixture = Fixture::new();
    fs::write(
        fixture.config().join("profile_notes.json"),
        r#"{"Beta": "boss next"}"#,
    )
    .expect("notes");
    let service = fixture.open();
    let beta = id(&service, "Beta");
    let report = service
        .backup(
            std::slice::from_ref(&beta),
            false,
            BackupChoices::default(),
            &NoEvents,
        )
        .expect("backup");
    let archive = PathBuf::from(report.results[0].archive.clone().expect("zip"));
    service.set_lock(&beta, Some(&archive)).expect("lock");

    let new_saves = fixture.root.join("saves").join("beta2");
    fs::create_dir_all(&new_saves).expect("mkdir");
    let mut edit = edit_of(&service, "Beta");
    edit.name = "Beta Remastered".into();
    edit.path = new_saves.display().to_string();
    assert_eq!(
        service.update_profile(&edit).expect("saved"),
        "Beta Remastered"
    );

    // The fixture is a 3.x file (no ids): the id read before the save is
    // the one written, so it still finds the renamed profile.
    let row = service
        .profiles()
        .into_iter()
        .find(|row| row.name == "Beta Remastered")
        .expect("renamed");
    assert_eq!(row.id, beta);
    assert!(row.favorite);
    assert_eq!(row.note.as_deref(), Some("boss next"));
    // Same backup folder: the backup and its lock are still there.
    let backups = service.backups(&beta).expect("backups");
    assert_eq!(backups.len(), 1);
    assert!(backups[0].locked);
    assert_eq!(service.save_folder(&beta), Some(new_saves));
}

#[test]
fn differs_from_3x_unchanged_missing_path_can_be_saved() {
    // 3.x refused every save while the path did not exist (uninstalled game).
    let fixture = Fixture::new();
    fs::remove_dir_all(fixture.root.join("saves").join("alpha")).expect("rm");
    let service = fixture.open();
    let view = service
        .profile_for_edit(&id(&service, "Alpha"))
        .expect("view");
    assert_eq!(view.path_warning, Some("missing"));
    let mut edit = edit_of(&service, "Alpha");
    edit.overrides.enabled = true;
    service.update_profile(&edit).expect("saved");
}

#[test]
fn settings_are_shown_with_3x_defaults_and_saved() {
    let fixture = Fixture::new();
    let service = fixture.open();
    let view = service.settings_for_edit();
    assert_eq!(view.max_backups, 2);
    assert!(view.shorten_paths && view.global_drag && view.show_profile_icons);
    assert!(!view.minimize_to_tray && !view.portable);
    // A missing `check_updates_on_startup` means on (Matteo, 2026-12-21).
    assert!(view.check_updates);
    assert_eq!(view.language, "auto");

    let new_dir = fixture.root.join("backups-new");
    let mut edit = ss_service::SettingsEdit {
        backup_base_dir: new_dir.display().to_string(),
        create_dir: false,
        max_backups: 9,
        max_source_size_mb: 1024,
        compression: "maximum".into(),
        check_free_space: true,
        shorten_paths: false,
        show_profile_icons: false,
        check_updates: true,
        minimize_to_tray: false,
        disable_auto_backup: false,
    };
    let error = service.update_settings(&edit).expect_err("missing");
    assert_eq!(error.view().code, "pathNotFound");
    assert!(!new_dir.exists());
    edit.create_dir = true;
    service.update_settings(&edit).expect("saved");
    assert!(new_dir.is_dir());

    let reopened = fixture.open();
    let view = reopened.settings_for_edit();
    assert_eq!(view.backup_base_dir, new_dir.display().to_string());
    assert_eq!(view.max_backups, 9);
    assert_eq!(view.max_source_size_mb, 1024);
    assert_eq!(view.compression, "maximum");
    assert!(view.check_free_space);
    assert!(!view.shorten_paths && !view.show_profile_icons);
    // Keys 4.0 does not change yet stay as they were.
    let text = fs::read_to_string(fixture.config().join("settings.json")).expect("read");
    assert!(text.contains("\"theme\": \"dark\""));

    reopened.set_language("it").expect("language");
    assert_eq!(reopened.settings_for_edit().language, "it");
    assert!(reopened.set_language("xx").is_err());
}

#[test]
fn settings_refuse_empty_and_outside_sandbox_folders() {
    let fixture = Fixture::new();
    let service = fixture.open();
    let outside = tempfile::tempdir().expect("temp dir");
    let mut edit = ss_service::SettingsEdit {
        backup_base_dir: "  ".into(),
        create_dir: true,
        max_backups: 3,
        max_source_size_mb: 500,
        compression: "standard".into(),
        check_free_space: true,
        shorten_paths: true,
        show_profile_icons: true,
        check_updates: true,
        minimize_to_tray: false,
        disable_auto_backup: false,
    };
    assert_eq!(
        service
            .update_settings(&edit)
            .expect_err("empty")
            .view()
            .code,
        "pathEmpty"
    );
    edit.backup_base_dir = outside.path().join("b").display().to_string();
    assert_eq!(
        service
            .update_settings(&edit)
            .expect_err("outside")
            .view()
            .code,
        "outsideSandbox"
    );
    assert!(!outside.path().join("b").exists());
    edit.backup_base_dir = fixture.root.join("backups").display().to_string();
    edit.max_backups = 0;
    assert_eq!(
        service
            .update_settings(&edit)
            .expect_err("zero")
            .view()
            .code,
        "invalidValue"
    );
}

// ---- Emulators --------------------------------------------------------------

/// A yuzu save in `<appdata>/<folder>/nand/...` for one Switch user.
fn switch_save(appdata: &Path, folder: &str, title_id: &str, file: Option<&str>) -> PathBuf {
    let save = appdata
        .join(folder)
        .join("nand/user/save/0000000000000000/97A1DAE861CD445AB9645267B3AB99BE")
        .join(title_id);
    fs::create_dir_all(&save).expect("mkdir");
    if let Some(text) = file {
        fs::write(save.join("slot.bin"), text).expect("save");
    }
    save
}

#[test]
fn a_dropped_yuzu_lists_its_games_and_makes_working_profiles() {
    let fixture = Fixture::new();
    let service = fixture.open();
    // Everything the emulator search reads is inside the fixture.
    let appdata = fixture.root.join("appdata");
    let exe = fixture.root.join("emus/yuzu/yuzu.exe");
    fs::create_dir_all(exe.parent().expect("parent")).expect("mkdir");
    fs::write(&exe, b"").expect("exe");
    let odyssey_yuzu = switch_save(&appdata, "yuzu", "0100000000010000", Some("odyssey"));
    let odyssey_citron = switch_save(&appdata, "citron", "0100000000010000", None);
    let other = switch_save(&appdata, "yuzu", "01000000000ABCDE", Some("other"));
    // The folders above are the Windows layout (`%APPDATA%\yuzu`): search as
    // on Windows on every host, Linux yuzu reads `~/.local/share/yuzu`.
    let emulators = Emulators::new(EmuContext {
        os: Os::Windows,
        environ: Environ::from_pairs([
            ("APPDATA", appdata.to_str().expect("utf-8")),
            (
                "USERPROFILE",
                fixture.root.join("home").to_str().expect("utf-8"),
            ),
            ("HOME", fixture.root.join("home").to_str().expect("utf-8")),
        ]),
    });
    let payload = DropPayload {
        text: None,
        items: vec![DroppedItem::Local(exe.display().to_string())],
    };

    let view = service.identify_drop_with(&payload, None, &emulators);
    let DropView::Emulator {
        key,
        executable,
        games,
        ..
    } = view.clone()
    else {
        panic!("expected the emulator game list, got {view:?}");
    };
    assert_eq!(key, "yuzu");
    assert_eq!(executable, Some(exe.display().to_string()));
    // One row per game, sorted by name; Odyssey has two folders, the one
    // with files first (3.x "Latest").
    assert_eq!(games.len(), 2);
    let odyssey = games
        .iter()
        .find(|game| game.name == "Super Mario Odyssey™")
        .expect("odyssey");
    let folders: Vec<PathBuf> = odyssey
        .options
        .iter()
        .map(|option| PathBuf::from(&option.save_path))
        .collect();
    assert_eq!(folders, [odyssey_yuzu.clone(), odyssey_citron]);
    assert!(odyssey.options[0].last_saved.is_some());
    assert_eq!(odyssey.options[1].last_saved, None);
    let place = odyssey.options[0].place.as_ref().expect("place");
    assert_eq!(place.text, "Yuzu folder");
    let names: Vec<String> = games.iter().map(|game| game.name.to_lowercase()).collect();
    let mut sorted = names.clone();
    sorted.sort();
    assert_eq!(names, sorted);

    let other_game = games
        .iter()
        .find(|game| Path::new(&game.options[0].save_path) == other)
        .expect("other game");
    let request = EmulatorProfiles {
        key: key.clone(),
        executable,
        games: vec![odyssey.options[0].clone(), other_game.options[0].clone()],
    };
    let added = service.create_emulator_profiles(&request).expect("added");
    assert_eq!(added.added.len(), 2);
    assert_eq!(added.skipped, 0);
    let profile_name = "yuzu - Super Mario Odyssey™ (Yuzu Folder)";
    let file = profiles_json(&fixture);
    let saved = &file["profiles"][profile_name];
    assert_eq!(saved["emulator"], "yuzu");
    assert_eq!(saved["title_id"], "0100000000010000");
    assert_eq!(saved["label"], "Yuzu Folder");
    assert_eq!(saved["id"], "0100000000010000_Yuzu_Folder");
    assert_eq!(saved["emulator_executable"], exe.display().to_string());
    // The same games again: skipped, not doubled (3.x).
    let again = service.create_emulator_profiles(&request).expect("again");
    assert_eq!((again.added.len(), again.skipped), (0, 2));

    // Backup and restore through the normal engine (plain folders).
    let odyssey_id = id(&service, profile_name);
    assert_eq!(service.save_folder(&odyssey_id), Some(odyssey_yuzu.clone()));
    let report = service
        .backup(
            std::slice::from_ref(&odyssey_id),
            false,
            BackupChoices::default(),
            &NoEvents,
        )
        .expect("backup");
    assert_eq!(report.results[0].status, OutcomeStatus::Done);
    let slot = odyssey_yuzu.join("slot.bin");
    fs::write(&slot, "broken").expect("damage");
    let report = service
        .restore(
            &RestoreRequest::Latest {
                profiles: vec![odyssey_id],
            },
            &NoEvents,
        )
        .expect("restore");
    assert_eq!(report.count(OutcomeStatus::Done), 1);
    assert_eq!(fs::read_to_string(&slot).expect("read"), "odyssey");
}

#[test]
fn an_emulator_without_games_or_not_ported_is_a_message() {
    let fixture = Fixture::new();
    let service = fixture.open();
    let emulators = Emulators::new(EmuContext {
        os: Os::HOST,
        environ: Environ::from_pairs([(
            "APPDATA",
            fixture.root.join("appdata").to_str().expect("utf-8"),
        )]),
    });
    let drop = |relative: &str| {
        let exe = fixture.root.join(relative);
        fs::create_dir_all(exe.parent().expect("parent")).expect("mkdir");
        fs::write(&exe, b"").expect("exe");
        let payload = DropPayload {
            text: None,
            items: vec![DroppedItem::Local(exe.display().to_string())],
        };
        service.identify_drop_with(&payload, None, &emulators)
    };
    assert_eq!(
        drop("emus/eden/eden.exe"),
        DropView::Message {
            code: "emulatorNoGames",
            values: vec!["Eden".into()]
        }
    );
    // melonDS without settings saves next to the ROMs, which are never
    // looked for: the page asks for the ROM folder.
    let exe = fixture.root.join("emus/melonds/melonDS.exe");
    assert_eq!(
        drop("emus/melonds/melonDS.exe"),
        DropView::RomFolder {
            key: "melonds".into(),
            name: "melonDS".into(),
            executable: Some(exe.display().to_string()),
            target: exe.display().to_string(),
            searched: None,
        }
    );
    // Every emulator of the registry is ported: a key that is not in it
    // is refused.
    let refused = service
        .create_emulator_profiles(&EmulatorProfiles {
            key: "not-an-emulator".into(),
            executable: None,
            games: vec![],
        })
        .expect_err("not ported");
    assert_eq!(refused.view().code, "invalidValue");
}

/// Drops `exe`, picks the game called `game`, makes its profile and backs
/// it up and restores it; `files` are files of the save to damage, one per
/// save folder (all in the one profile).
fn emulator_round(
    fixture: &Fixture,
    emulators: &Emulators,
    exe: &Path,
    key: &str,
    game: &str,
    files: &[&Path],
) {
    let service = fixture.open();
    let payload = DropPayload {
        text: None,
        items: vec![DroppedItem::Local(exe.display().to_string())],
    };
    let view = service.identify_drop_with(&payload, None, emulators);
    let DropView::Emulator {
        key: found_key,
        executable,
        games,
        ..
    } = view.clone()
    else {
        panic!("expected the {key} game list, got {view:?}");
    };
    assert_eq!(found_key, key);
    let row = games
        .iter()
        .find(|row| row.name == game)
        .unwrap_or_else(|| panic!("{game} not listed"));
    assert_eq!(row.options.len(), 1);
    assert_eq!(row.options[0].label, "");
    let request = EmulatorProfiles {
        key: key.to_owned(),
        executable,
        games: vec![row.options[0].clone()],
    };
    let added = service.create_emulator_profiles(&request).expect("added");
    assert_eq!((added.added.len(), added.skipped), (1, 0));
    let profile_name = format!("{key} - {game}");
    let saved = &profiles_json(fixture)["profiles"][&profile_name];
    assert_eq!(saved["emulator"], key);
    assert_eq!(saved["id"], saved["title_id"]);
    assert_eq!(saved["paths"].as_array().map(Vec::len), Some(files.len()));
    let profile = id(&service, &profile_name);
    let report = service
        .backup(
            std::slice::from_ref(&profile),
            false,
            BackupChoices::default(),
            &NoEvents,
        )
        .expect("backup");
    assert_eq!(report.results[0].status, OutcomeStatus::Done);
    let originals: Vec<Vec<u8>> = files.iter().map(|f| fs::read(f).expect("read")).collect();
    for file in files {
        fs::write(file, "broken").expect("damage");
    }
    let report = service
        .restore(
            &RestoreRequest::Latest {
                profiles: vec![profile],
            },
            &NoEvents,
        )
        .expect("restore");
    assert_eq!(report.count(OutcomeStatus::Done), 1);
    for (file, original) in files.iter().zip(originals) {
        assert_eq!(fs::read(file).expect("read"), original);
    }
}

#[test]
fn dropped_shadps4_and_kyty_make_working_profiles() {
    let fixture = Fixture::new();
    let emulators = Emulators::new(EmuContext {
        os: Os::HOST,
        environ: Environ::from_pairs([
            (
                "APPDATA",
                fixture.root.join("appdata").to_str().expect("utf-8"),
            ),
            ("HOME", fixture.root.join("home").to_str().expect("utf-8")),
        ]),
    });
    let write = |relative: &str, bytes: &[u8]| {
        let path = fixture.root.join(relative);
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        fs::write(&path, bytes).expect("write");
        path
    };

    // shadPS4 (portable, v0.21 layout): name from the PS4 title database.
    let exe = write("emus/shadps4/shadPS4.exe", b"");
    let sdata = write(
        "emus/shadps4/user/home/1/savedata/CUSA00004/SAVEDATA00/sdata.bin",
        b"second son",
    );
    emulator_round(
        &fixture,
        &emulators,
        &exe,
        "shadps4",
        "inFAMOUS Second Son",
        &[&sdata],
    );

    // KytyPS5 dropped through its launcher: name from the save title.
    write("emus/k5/kyty_emulator.exe", b"");
    let launcher = write("emus/k5/launcher.exe", b"");
    write(
        "emus/k5/_SaveData/PPSA00002/sce_sdmemory/1/param.bin",
        &ss_emulators::kyty::param_bin("Returnal_Save_Data_1"),
    );
    let memory = write(
        "emus/k5/_SaveData/PPSA00002/sce_sdmemory/1/memory.dat",
        b"loop 7",
    );
    emulator_round(
        &fixture,
        &emulators,
        &launcher,
        "kyty",
        "Returnal",
        &[&memory],
    );
}

/// The names of the games in the list of a dropped emulator.
fn listed_games(service: &AppService, emulators: &Emulators, exe: &Path) -> Vec<String> {
    let payload = DropPayload {
        text: None,
        items: vec![DroppedItem::Local(exe.display().to_string())],
    };
    let DropView::Emulator { games, .. } = service.identify_drop_with(&payload, None, emulators)
    else {
        panic!("expected a game list");
    };
    games.into_iter().map(|game| game.name).collect()
}

/// The same game saved by two users: two games in the list and two
/// profiles, each with the saves of its user. The profile of 3.x, made
/// when there was one user, is found by its folder: not renamed, not made
/// twice.
fn two_users_make_two_profiles(
    key: &str,
    exe: &str,
    saves: [&str; 2],
    prepare: impl Fn(&Path),
    names: [&str; 2],
) {
    let (fixture, emulators) = card_world();
    let exe = write_file(&fixture, exe, b"");
    let first = write_file(&fixture, &format!("{}/data.bin", saves[0]), b"first user");
    let folder = |file: &Path| file.parent().expect("folder").to_path_buf();
    prepare(&folder(&first));
    let old = serde_json::json!({format!("{key} - {}", names[0]): {
        "paths": [folder_of_game(key, &folder(&first))],
        "emulator": key,
        "backup_folder_name": "Old folder"
    }});
    let file = fixture.config().join("game_save_profiles.json");
    fs::write(&file, old.to_string()).expect("profiles");
    let service = fixture.open();
    // One user: the name of 3.x.
    assert_eq!(listed_games(&service, &emulators, &exe), [names[0]]);
    assert_eq!(pick_again(&service, &emulators, &exe).skipped, 1);

    let second = write_file(&fixture, &format!("{}/data.bin", saves[1]), b"second user");
    prepare(&folder(&second));
    let listed = listed_games(&service, &emulators, &exe);
    assert_eq!(
        listed,
        [
            format!("{} (user 1)", names[0]),
            format!("{} (user 2)", names[1])
        ]
    );
    let picked = pick_again(&service, &emulators, &exe);
    assert_eq!(
        (picked.added.len(), picked.joined.len(), picked.skipped),
        (1, 0, 1)
    );
    let profiles = profiles_json(&fixture);
    let profiles = profiles["profiles"].as_object().expect("profiles");
    let new_name = format!("{key} - {} (user 2)", names[1]);
    assert_eq!(profiles.len(), 2);
    assert_eq!(
        profiles[&format!("{key} - {}", names[0])]["backup_folder_name"],
        "Old folder"
    );
    assert_eq!(
        saved_paths(&profiles[&new_name]),
        [folder_of_game(key, &folder(&second))]
    );

    // Each one is backed up and restored on its own.
    let new = picked.added[0].clone();
    let old = id(&service, &format!("{key} - {}", names[0]));
    let report = service
        .backup(
            &[old.clone(), new.clone()],
            false,
            BackupChoices::default(),
            &NoEvents,
        )
        .expect("backup");
    assert_eq!(report.count(OutcomeStatus::Done), 2);
    fs::write(&first, "broken").expect("damage");
    fs::write(&second, "broken").expect("damage");
    restore_latest(&service, new);
    assert_eq!(fs::read(&first).expect("read"), b"broken");
    assert_eq!(fs::read(&second).expect("read"), b"second user");
    restore_latest(&service, old);
    assert_eq!(fs::read(&first).expect("read"), b"first user");
}

/// shadPS4 backs up the folder of the game, RPCS3 each save folder.
fn folder_of_game(key: &str, save: &Path) -> PathBuf {
    if key == "shadps4" {
        save.parent().expect("game").to_path_buf()
    } else {
        save.to_path_buf()
    }
}

#[test]
fn two_ps4_users_with_the_same_game() {
    two_users_make_two_profiles(
        "shadps4",
        "emus/shadps4/shadPS4.exe",
        [
            "emus/shadps4/user/home/1000/savedata/CUSA00001/SAVEDATA00",
            "emus/shadps4/user/home/1001/savedata/CUSA00001/SAVEDATA00",
        ],
        |_| {},
        ["THE PLAYROOM", "THE PLAYROOM"],
    );
}

/// One user with the saves of a game in the folder of an old shadPS4 and in
/// the one of today: one row, with nothing to choose. The profile made for
/// the old folder stays the profile of that folder; the new folder, played
/// last, gets its own, since its saves are in no backup yet. Then nothing is
/// made twice.
#[test]
fn a_ps4_game_in_the_old_and_the_new_folder() {
    let (fixture, emulators) = card_world();
    let exe = write_file(&fixture, "emus/shadps4/shadPS4.exe", b"");
    let folder = |user: &str| format!("emus/shadps4/user/{user}/CUSA00001");
    let (old, new) = (folder("savedata/1"), folder("home/1000/savedata"));
    for dir in [&old, &new] {
        write_file(&fixture, &format!("{dir}/SAVEDATA00/data.bin"), b"x");
    }
    let past = fs::File::options()
        .write(true)
        .open(fixture.root.join(format!("{old}/SAVEDATA00/data.bin")))
        .expect("open");
    past.set_modified(std::time::UNIX_EPOCH).expect("time");
    let profile = serde_json::json!({"shadps4 - THE PLAYROOM": {
        "paths": [fixture.root.join(&old)],
        "emulator": "shadps4",
        "backup_folder_name": "Old folder"
    }});
    fs::write(
        fixture.config().join("game_save_profiles.json"),
        profile.to_string(),
    )
    .expect("profiles");
    let service = fixture.open();
    assert_eq!(
        listed_games(&service, &emulators, &exe),
        ["THE PLAYROOM"],
        "one row"
    );

    let payload = DropPayload {
        text: None,
        items: vec![DroppedItem::Local(exe.display().to_string())],
    };
    let DropView::Emulator { key, games, .. } =
        service.identify_drop_with(&payload, None, &emulators)
    else {
        panic!("expected a game list");
    };
    assert_eq!(games[0].options.len(), 1, "no question after the list");
    let pick = || {
        let mut game = games[0].options[0].clone();
        assert_eq!(game.place.as_ref().expect("place").kind, "newer");
        game.other_name = "THE PLAYROOM (newer)".into();
        let request = EmulatorProfiles {
            key: key.clone(),
            executable: None,
            games: vec![game],
        };
        service.create_emulator_profiles(&request).expect("picked")
    };
    assert_eq!(pick().added.len(), 1);
    assert_eq!((pick().added.len(), pick().skipped), (0, 1));

    let profiles = profiles_json(&fixture);
    let profiles = profiles["profiles"].as_object().expect("profiles");
    assert_eq!(profiles.len(), 2);
    let first = &profiles["shadps4 - THE PLAYROOM"];
    assert_eq!(first["backup_folder_name"], "Old folder");
    assert_eq!(saved_paths(first), [fixture.root.join(&old)]);
    let second = &profiles["shadps4 - THE PLAYROOM (newer)"];
    assert_eq!(saved_paths(second), [fixture.root.join(&new)]);
}

#[test]
fn two_ps3_users_with_the_same_game() {
    use ss_emulators::toolbox::sfo;
    two_users_make_two_profiles(
        "rpcs3",
        "emus/rpcs3/rpcs3.exe",
        [
            "emus/rpcs3/dev_hdd0/home/00000001/savedata/BLUS30443-SAVE00",
            "emus/rpcs3/dev_hdd0/home/00000002/savedata/BLUS30443-SAVE00",
        ],
        |save| {
            fs::write(
                save.join("PARAM.SFO"),
                sfo::build(&[("TITLE", "Fixture Souls")]),
            )
            .expect("sfo");
        },
        ["Fixture Souls", "Fixture Souls"],
    );
}

#[test]
fn dropped_ppsspp_rpcs3_and_vita3k_make_working_profiles() {
    use ss_emulators::toolbox::sfo;

    let fixture = Fixture::new();
    let emulators = Emulators::new(EmuContext {
        os: Os::HOST,
        environ: Environ::from_pairs([
            (
                "APPDATA",
                fixture.root.join("appdata").to_str().expect("utf-8"),
            ),
            ("HOME", fixture.root.join("home").to_str().expect("utf-8")),
        ]),
    });
    let write = |relative: &str, bytes: &[u8]| {
        let path = fixture.root.join(relative);
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        fs::write(&path, bytes).expect("write");
        path
    };

    // PPSSPP portable: one game with two save folders is one profile that
    // backs up and restores both.
    let exe = write("emus/ppsspp/PPSSPPWindows64.exe", b"");
    let psp = "emus/ppsspp/memstick/PSP/SAVEDATA";
    write(
        &format!("{psp}/ULUS10041DATA00/PARAM.SFO"),
        &sfo::build(&[("TITLE", "Fixture Racer")]),
    );
    let data = write(&format!("{psp}/ULUS10041DATA00/DATA.BIN"), b"lap 1");
    let options = write(&format!("{psp}/ULUS10041PROFILE00/DATA.BIN"), b"options");
    emulator_round(
        &fixture,
        &emulators,
        &exe,
        "ppsspp",
        "Fixture Racer",
        &[&data, &options],
    );

    // RPCS3: two save slots of one PS3 game.
    let exe = write("emus/rpcs3/rpcs3.exe", b"");
    let ps3 = "emus/rpcs3/dev_hdd0/home/00000001/savedata";
    let mut slots = Vec::new();
    for slot in ["SAVE00", "SYS"] {
        write(
            &format!("{ps3}/BLUS30443-{slot}/PARAM.SFO"),
            &sfo::build(&[("TITLE", "Fixture Souls")]),
        );
        slots.push(write(
            &format!("{ps3}/BLUS30443-{slot}/USR-DATA"),
            slot.as_bytes(),
        ));
    }
    let slot_refs: Vec<&Path> = slots.iter().map(PathBuf::as_path).collect();
    emulator_round(
        &fixture,
        &emulators,
        &exe,
        "rpcs3",
        "Fixture Souls",
        &slot_refs,
    );

    // Vita3K portable: name from the installed game.
    let exe = write("emus/vita3k/Vita3K.exe", b"");
    write(
        "emus/vita3k/portable/fs/ux0/app/PCSB00001/sce_sys/param.sfo",
        &sfo::build(&[("STITLE", "Vita"), ("TITLE", "Fixture Vita")]),
    );
    let vita = write(
        "emus/vita3k/portable/fs/ux0/user/00/savedata/PCSB00001/sdslot.dat",
        b"chapter 3",
    );
    emulator_round(
        &fixture,
        &emulators,
        &exe,
        "vita3k",
        "Fixture Vita",
        &[&vita],
    );
}

#[test]
fn dropped_ryujinx_and_azahar_make_working_profiles() {
    use ss_emulators::ryujinx::{IndexEntry, index_bytes};

    let fixture = Fixture::new();
    let emulators = Emulators::new(EmuContext {
        os: Os::HOST,
        environ: Environ::from_pairs([
            (
                "APPDATA",
                fixture.root.join("appdata").to_str().expect("utf-8"),
            ),
            ("HOME", fixture.root.join("home").to_str().expect("utf-8")),
        ]),
    });
    let write = |relative: &str, bytes: &[u8]| {
        let path = fixture.root.join(relative);
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        fs::write(&path, bytes).expect("write");
        path
    };

    // Ryujinx portable: the saves of two Switch users of one game (found
    // through the save index) are one profile.
    let exe = write("emus/ryujinx/Ryujinx.exe", b"");
    let data = "emus/ryujinx/portable";
    let mario = 0x0100_0000_0001_0000;
    write(
        &format!("{data}/bis/system/save/8000000000000000/0/imkvdb.arc"),
        &index_bytes(&[
            IndexEntry {
                save_id: 1,
                program_id: mario,
            },
            IndexEntry {
                save_id: 2,
                program_id: mario,
            },
        ]),
    );
    let first = write(
        &format!("{data}/bis/user/save/0000000000000001/0/slot"),
        b"user 1",
    );
    let second = write(
        &format!("{data}/bis/user/save/0000000000000002/0/slot"),
        b"user 2",
    );
    emulator_round(
        &fixture,
        &emulators,
        &exe,
        "ryujinx",
        "Super Mario Odyssey™",
        &[&first, &second],
    );

    // Azahar portable (`user` next to the executable): the save and the
    // game's extra data (`extdata`, unique id 00301) are one profile.
    let exe = write("emus/azahar/azahar.exe", b"");
    let zeros = "00000000000000000000000000000000";
    let sd = format!("emus/azahar/user/sdmc/Nintendo 3DS/{zeros}/{zeros}");
    let save = write(
        &format!("{sd}/title/00040000/00030100/data/00000001/main"),
        b"chapter 9",
    );
    let extdata = write(
        &format!("{sd}/extdata/00000000/00000301/user/streetpass"),
        b"3 tags",
    );
    emulator_round(
        &fixture,
        &emulators,
        &exe,
        "azahar",
        "Kid Icarus™: Uprising",
        &[&save, &extdata],
    );
}

#[test]
fn dropped_dolphin_and_cemu_make_working_profiles() {
    use ss_emulators::dolphin::{gci_bytes, wii_banner_bytes};

    let fixture = Fixture::new();
    let emulators = Emulators::new(EmuContext {
        os: Os::HOST,
        environ: Environ::from_pairs([
            (
                "APPDATA",
                fixture.root.join("appdata").to_str().expect("utf-8"),
            ),
            ("HOME", fixture.root.join("home").to_str().expect("utf-8")),
            (
                "USERPROFILE",
                fixture.root.join("home").to_str().expect("utf-8"),
            ),
        ]),
    });
    let write = |relative: &str, bytes: &[u8]| {
        let path = fixture.root.join(relative);
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        fs::write(&path, bytes).expect("write");
        path
    };

    // Dolphin portable (`portable.txt`, `User` next to the executable):
    // the two memory card files of one GameCube game and its savestate are
    // one profile; a Wii save folder is another.
    let exe = write("emus/dolphin/Dolphin.exe", b"");
    write("emus/dolphin/portable.txt", b"");
    let card = "emus/dolphin/User/GC/USA/Card A";
    let first = write(
        &format!("{card}/01-GMSE-super_mario_sunshine.gci"),
        &gci_bytes("GMSE", "01", "super_mario_sunshine"),
    );
    let second = write(
        &format!("{card}/01-GMSE-super_mario_sunshine_2.gci"),
        &gci_bytes("GMSE", "01", "super_mario_sunshine_2"),
    );
    let state = write("emus/dolphin/User/StateSaves/GMSE01.s01", b"state 1");
    emulator_round(
        &fixture,
        &emulators,
        &exe,
        "dolphin",
        "super mario sunshine",
        &[&first, &second, &state],
    );
    let wii = "emus/dolphin/User/Wii/title/00010000/524d4750";
    write(
        &format!("{wii}/data/banner.bin"),
        &wii_banner_bytes("Super Mario Galaxy", ""),
    );
    let wii_save = write(&format!("{wii}/data/GameData.bin"), b"star 120");
    emulator_round(
        &fixture,
        &emulators,
        &exe,
        "dolphin",
        "Super Mario Galaxy",
        &[&wii_save],
    );

    // Cemu portable (`portable` next to the executable): the save folders
    // of every Wii U account and `common` are one profile.
    let exe = write("emus/cemu/Cemu.exe", b"");
    let save = "emus/cemu/portable/mlc01/usr/save/00050000/10145d00/user";
    write(
        "emus/cemu/portable/mlc01/usr/title/00050000/10145d00/meta/meta.xml",
        b"<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<menu><longname_en type=\"string\">Super Mario 3D World</longname_en></menu>\n",
    );
    let account = write(&format!("{save}/80000001/save.dat"), b"world 8");
    let common = write(&format!("{save}/common/options.dat"), b"options");
    emulator_round(
        &fixture,
        &emulators,
        &exe,
        "cemu",
        "Super Mario 3D World",
        &[&account, &common],
    );
}

#[test]
fn dropped_mgba_sameboy_and_snes9x_make_working_profiles() {
    let fixture = Fixture::new();
    let emulators = Emulators::new(EmuContext {
        os: Os::HOST,
        environ: Environ::from_pairs([
            (
                "APPDATA",
                fixture.root.join("appdata").to_str().expect("utf-8"),
            ),
            ("HOME", fixture.root.join("home").to_str().expect("utf-8")),
            (
                "USERPROFILE",
                fixture.root.join("home").to_str().expect("utf-8"),
            ),
        ]),
    });
    let write = |relative: &str, bytes: &[u8]| {
        let path = fixture.root.join(relative);
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        fs::write(&path, bytes).expect("write");
        path
    };

    // mGBA portable (`portable.ini`): the save folder chosen in
    // `config.ini`; one `.sav` file is the whole save.
    let exe = write("emus/mgba/mGBA.exe", b"");
    write("emus/mgba/portable.ini", b"");
    let battery = fixture.root.join("emus/mgba/battery");
    write(
        "emus/mgba/config.ini",
        format!("[ports.qt]\nsavegamePath={}\n", battery.display()).as_bytes(),
    );
    let sav = write(
        "emus/mgba/battery/Pokemon - Emerald Version (USA, Europe).sav",
        b"badges 8",
    );
    emulator_round(
        &fixture,
        &emulators,
        &exe,
        "mgba",
        "Pokemon - Emerald Version",
        &[&sav],
    );

    // SameBoy: saves next to the ROMs in the executable's folder; the
    // `.sav` and `.srm` of one game are one profile.
    let exe = write("emus/sameboy/sameboy.exe", b"");
    write("emus/sameboy/ROMs/Zelda DX.gbc", b"rom");
    let sav = write("emus/sameboy/ROMs/Zelda DX.sav", b"hearts 14");
    let srm = write("emus/sameboy/ROMs/Zelda DX.srm", b"hearts 13");
    emulator_round(
        &fixture,
        &emulators,
        &exe,
        "sameboy",
        "Zelda DX",
        &[&sav, &srm],
    );

    // Snes9x: `Saves` next to the executable (the default `Dir:SRAM`).
    let exe = write("emus/snes9x/snes9x-x64.exe", b"");
    let srm = write("emus/snes9x/Saves/Super_Metroid (USA).srm", b"energy 99");
    emulator_round(
        &fixture,
        &emulators,
        &exe,
        "snes9x",
        "Super Metroid",
        &[&srm],
    );
}

/// The `paths` of a saved profile.
fn saved_paths(profile: &serde_json::Value) -> Vec<PathBuf> {
    profile["paths"]
        .as_array()
        .expect("paths")
        .iter()
        .map(|p| PathBuf::from(p.as_str().expect("path")))
        .collect()
}

/// The games listed on a dropped PCSX2 card, by save folder.
fn pcsx2_folders(service: &AppService, emulators: &Emulators, exe: &Path) -> Vec<String> {
    let payload = DropPayload {
        text: None,
        items: vec![DroppedItem::Local(exe.display().to_string())],
    };
    let DropView::Emulator { games, .. } = service.identify_drop_with(&payload, None, emulators)
    else {
        panic!("expected the pcsx2 game list");
    };
    let mut folders: Vec<String> = games
        .iter()
        .flat_map(|row| row.options.iter().map(|o| o.title_id.clone()))
        .collect();
    folders.sort();
    folders
}

/// Every file of the xemu title `title_id` on the disk image `image`.
fn xemu_title_files(image: &[u8], title_id: &str) -> Vec<(String, Vec<u8>)> {
    let mut files = Vec::new();
    let prefix = format!("UDATA/{title_id}/");
    let mut device = ss_xemu::Qcow2::open(image.to_vec()).expect("disk");
    let volume = ss_xemu::fatx::Volume::open_partition(&mut device, "E").expect("partition");
    volume
        .walk(&mut device, None, "", 32, &mut |device, item| {
            if let Some(rest) = item.path.strip_prefix(&prefix)
                && !item.entry.is_directory()
            {
                files.push((rest.to_owned(), volume.read_file(device, &item.entry)?));
            }
            Ok(())
        })
        .expect("walk");
    files
}

/// A fixture with user folders for the card and disk emulators.
fn card_world() -> (Fixture, Emulators) {
    let fixture = Fixture::new();
    let home = fixture.root.join("home");
    let emulators = Emulators::new(EmuContext {
        os: Os::HOST,
        environ: Environ::from_pairs([
            (
                "APPDATA",
                fixture.root.join("appdata").to_str().expect("utf-8"),
            ),
            ("HOME", home.to_str().expect("utf-8")),
            ("USERPROFILE", home.to_str().expect("utf-8")),
        ]),
    });
    (fixture, emulators)
}

fn write_file(fixture: &Fixture, relative: &str, bytes: &[u8]) -> PathBuf {
    let path = fixture.root.join(relative);
    fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
    fs::write(&path, bytes).expect("write");
    path
}

/// Drops `exe`, makes the profile of the game `title_id` and backs it up;
/// returns the profile name and id.
fn pick_and_back_up(
    service: &AppService,
    emulators: &Emulators,
    exe: &Path,
    key: &str,
    title_id: &str,
) -> (String, String) {
    let payload = DropPayload {
        text: None,
        items: vec![DroppedItem::Local(exe.display().to_string())],
    };
    let view = service.identify_drop_with(&payload, None, emulators);
    let DropView::Emulator {
        key: found_key,
        executable,
        games,
        ..
    } = view.clone()
    else {
        panic!("expected the {key} game list, got {view:?}");
    };
    assert_eq!(found_key, key);
    let option = games
        .iter()
        .flat_map(|row| &row.options)
        .find(|o| o.title_id == title_id)
        .unwrap_or_else(|| panic!("{title_id} not listed"))
        .clone();
    let request = EmulatorProfiles {
        key: key.to_owned(),
        executable,
        games: vec![option.clone()],
    };
    let added = service.create_emulator_profiles(&request).expect("added");
    assert_eq!((added.added.len(), added.skipped), (1, 0));
    let name = format!("{key} - {}", option.name);
    let profile = id(service, &name);
    let report = service
        .backup(
            std::slice::from_ref(&profile),
            false,
            BackupChoices::default(),
            &NoEvents,
        )
        .expect("backup");
    assert_eq!(report.results[0].status, OutcomeStatus::Done, "{name}");
    (name, profile)
}

fn restore_latest(service: &AppService, profile: String) {
    let report = service
        .restore(
            &RestoreRequest::Latest {
                profiles: vec![profile],
            },
            &NoEvents,
        )
        .expect("restore");
    assert_eq!(report.count(OutcomeStatus::Done), 1);
}

/// PCSX2 portable: the profile is one folder of the card. The card is then
/// swapped for another one; the restore puts back only that folder, the
/// other card's saves stay.
#[test]
fn dropped_pcsx2_makes_a_profile_of_one_card_folder() {
    use ss_emulators::fixture::ps2_card_bytes;

    let (fixture, emulators) = card_world();
    let service = fixture.open();
    let exe = write_file(&fixture, "emus/pcsx2/pcsx2-qt.exe", b"");
    write_file(&fixture, "emus/pcsx2/portable.ini", b"");
    let card = write_file(
        &fixture,
        "emus/pcsx2/memcards/Mcd001.ps2",
        &ps2_card_bytes("basic").expect("card"),
    );
    let (name, profile) = pick_and_back_up(&service, &emulators, &exe, "pcsx2", "BASLUS-20001SAVE");
    assert_eq!(name, "pcsx2 - SaveState Test  Slot 1");
    let saved = &profiles_json(&fixture)["profiles"][&name];
    assert_eq!(saved["emulator"], "PCSX2");
    assert_eq!(saved["save_dir"], "BASLUS-20001SAVE");
    assert_eq!(saved_paths(saved), std::slice::from_ref(&card));
    fs::write(&card, ps2_card_bytes("nested").expect("card")).expect("swap");
    assert_eq!(
        pcsx2_folders(&service, &emulators, &exe),
        ["NESTSAVE", "PLAIN"]
    );
    restore_latest(&service, profile);
    assert_eq!(
        pcsx2_folders(&service, &emulators, &exe),
        ["BASLUS-20001SAVE", "NESTSAVE", "PLAIN"]
    );
}

/// xemu portable: the profile is one title of the disk; the restore puts
/// back that title only.
#[test]
fn dropped_xemu_makes_a_profile_of_one_disk_title() {
    use ss_emulators::fixture::xemu_disk_bytes;

    let (fixture, emulators) = card_world();
    let service = fixture.open();
    let exe = write_file(&fixture, "emus/xemu/xemu.exe", b"");
    write_file(
        &fixture,
        "emus/xemu/xemu.toml",
        b"[sys.files]\nhdd_path = 'xbox_hdd.qcow2'\n",
    );
    let basic = xemu_disk_bytes("basic").expect("disk");
    let hdd = write_file(&fixture, "emus/xemu/xbox_hdd.qcow2", &basic);
    let (name, profile) = pick_and_back_up(&service, &emulators, &exe, "xemu", "4c410015");
    assert_eq!(name, "xemu - Mercenaries");
    let saved = &profiles_json(&fixture)["profiles"][&name];
    assert_eq!(saved["emulator"], "xemu");
    assert_eq!(saved["title_id"], "4c410015");
    assert_eq!(
        saved["hdd_path"].as_str().map(PathBuf::from),
        Some(hdd.clone())
    );
    assert_eq!(saved_paths(saved), std::slice::from_ref(&hdd));
    let newer = xemu_disk_bytes("basic-newer").expect("disk");
    assert_ne!(
        xemu_title_files(&newer, "4c410015"),
        xemu_title_files(&basic, "4c410015")
    );
    fs::write(&hdd, &newer).expect("swap");
    restore_latest(&service, profile);
    let after = fs::read(&hdd).expect("read");
    assert_eq!(
        xemu_title_files(&after, "4c410015"),
        xemu_title_files(&basic, "4c410015")
    );
    assert_eq!(
        xemu_title_files(&after, "4d530064"),
        xemu_title_files(&newer, "4d530064"),
        "the other game is not touched"
    );
}

/// A profile is one title of one disk: when the list learns the real name
/// of a game, the profile made with the old name (also by 3.x) is still the
/// profile of that game, with its name and its backups.
#[test]
fn an_xemu_profile_is_the_same_when_the_name_in_the_list_changes() {
    use ss_emulators::fixture::{with_xemu_title_meta, xemu_disk_bytes};

    let (fixture, emulators) = card_world();
    let exe = write_file(&fixture, "emus/xemu/xemu.exe", b"");
    write_file(
        &fixture,
        "emus/xemu/xemu.toml",
        b"[sys.files]\nhdd_path = 'xbox_hdd.qcow2'\n",
    );
    let basic = xemu_disk_bytes("basic").expect("disk");
    let hdd = write_file(&fixture, "emus/xemu/xbox_hdd.qcow2", &basic);
    let service = fixture.open();
    let (name, profile) = pick_and_back_up(&service, &emulators, &exe, "xemu", "4c410015");
    assert_eq!(name, "xemu - Mercenaries");
    // As 3.x left it for a game out of its table, the id in capitals.
    let mut file = profiles_json(&fixture);
    let saved = file["profiles"]["xemu - Mercenaries"].clone();
    let mut old = saved.clone();
    old["title_id"] = "4D530064".into();
    old["id"] = "4D530064".into();
    old.as_object_mut()
        .expect("profile")
        .remove("backup_folder");
    old.as_object_mut().expect("profile").remove("profile_id");
    file["profiles"]["xemu - Unknown (4d530064)"] = old;
    drop(service);
    fs::write(
        fixture.config().join("game_save_profiles.json"),
        serde_json::to_string_pretty(&file).expect("json"),
    )
    .expect("profiles");

    let mut disk = basic;
    for (title_id, name) in [
        ("4c410015", "Mercenaries: Playground of Destruction"),
        ("4d530064", "Halo 2 Multiplayer Map Pack"),
    ] {
        let meta = ss_xemu::title_meta_bytes(name);
        disk = with_xemu_title_meta(disk, title_id, &meta).expect("disk");
    }
    fs::write(&hdd, &disk).expect("swap");

    let service = fixture.open();
    let names = |service: &AppService| -> Vec<String> {
        let rows = service.profiles();
        rows.into_iter().map(|row| row.name).collect()
    };
    let before = names(&service);
    let payload = DropPayload {
        text: None,
        items: vec![DroppedItem::Local(exe.display().to_string())],
    };
    let DropView::Emulator { key, games, .. } =
        service.identify_drop_with(&payload, None, &emulators)
    else {
        panic!("expected the xemu game list");
    };
    let picked: Vec<_> = games
        .iter()
        .filter(|row| {
            row.name == "Mercenaries: Playground of Destruction"
                || row.name == "Halo 2 Multiplayer Map Pack"
        })
        .map(|row| row.options[0].clone())
        .collect();
    assert_eq!(picked.len(), 2, "the names of the disk: {games:?}");
    let request = EmulatorProfiles {
        key,
        executable: None,
        games: picked,
    };
    let done = service.create_emulator_profiles(&request).expect("done");
    assert_eq!((done.added.len(), done.joined.len()), (0, 0));
    assert_eq!(done.skipped, 2, "both games have their profile already");
    assert_eq!(names(&service), before);

    // Its backup made before the name goes back on the disk.
    restore_latest(&service, profile);
}

/// Running programs as a test decides them.
#[derive(Clone, Default)]
struct FakeProcesses(std::sync::Arc<std::sync::Mutex<Vec<&'static str>>>);

impl FakeProcesses {
    fn set(&self, names: &[&'static str]) {
        *self.0.lock().expect("lock") = names.to_vec();
    }
}

impl ss_service::ProcessList for FakeProcesses {
    fn running_names(
        &self,
    ) -> Result<std::collections::BTreeSet<String>, ss_platform::process::ProcessError> {
        let names = self.0.lock().expect("lock");
        Ok(names.iter().map(|name| (*name).to_owned()).collect())
    }
}

#[test]
fn the_restore_window_knows_the_xemu_disk_and_its_problems() {
    use ss_emulators::fixture::xemu_disk_bytes;
    use ss_service::RestoreDiskState as State;

    let (fixture, emulators) = card_world();
    let processes = FakeProcesses::default();
    let service = fixture.open().with_process_list(processes.clone());
    let exe = write_file(&fixture, "emus/xemu/xemu.exe", b"");
    write_file(
        &fixture,
        "emus/xemu/xemu.toml",
        b"[sys.files]\nhdd_path = 'xbox_hdd.qcow2'\n",
    );
    let basic = xemu_disk_bytes("basic").expect("disk");
    let hdd = write_file(&fixture, "emus/xemu/xbox_hdd.qcow2", &basic);
    let (_, profile) = pick_and_back_up(&service, &emulators, &exe, "xemu", "4c410015");
    let disk = || {
        let view = service.restore_disk(&profile).expect("known profile");
        let view = view.expect("an xemu profile");
        assert_eq!(Path::new(&view.path), hdd);
        assert_eq!(view.code.is_none(), view.state == State::Ready);
        view.state
    };
    let latest = || RestoreRequest::Latest {
        profiles: vec![profile.clone()],
    };
    assert_eq!(disk(), State::Ready);
    let preview = service.preview_restore(&latest()).expect("preview");
    assert!(preview.restores[0].xemu);

    // xemu is open: said before, and nothing is written.
    let newer = xemu_disk_bytes("basic-newer").expect("disk");
    fs::write(&hdd, &newer).expect("play");
    for name in ["xemu.exe", "xemu"] {
        processes.set(&["explorer.exe", name]);
        assert_eq!(disk(), State::XemuRunning);
        let preview = service.preview_restore(&latest()).expect("preview");
        assert!(preview.restores.is_empty());
        assert_eq!(preview.skipped[0].code, Some("xemuRunning"));
    }
    let report = service.restore(&latest(), &NoEvents).expect("report");
    assert_eq!(report.results[0].code, Some("xemuRunning"));
    assert_eq!(fs::read(&hdd).expect("read"), newer);
    // Other programs with a similar name do not count.
    processes.set(&["xemu-notes.exe"]);
    assert_eq!(disk(), State::Ready);

    // Not an Xbox disk, then no disk at all.
    fs::write(&hdd, b"not a disk").expect("damage");
    assert_eq!(disk(), State::Unusable);
    assert_eq!(fs::read(&hdd).expect("read"), b"not a disk");
    fs::remove_file(&hdd).expect("remove");
    assert_eq!(disk(), State::Missing);
}

#[test]
fn only_xemu_profiles_have_a_restore_disk() {
    let fixture = Fixture::new();
    let service = fixture.open();
    let rows = service.profiles();
    assert!(!rows.is_empty());
    for row in rows {
        assert_eq!(service.restore_disk(&row.id).expect("known"), None);
    }
    assert!(service.restore_disk("no such profile").is_err());
}

/// Every save of a Saturn backup RAM image: name and the exported `.bup`.
fn ymir_saves(image: &Path) -> Vec<(String, Vec<u8>)> {
    let ram = ss_saturn_bup::BackupRam::open(fs::read(image).expect("read")).expect("image");
    ram.saves()
        .iter()
        .map(|save| (save.name(), ram.export_vmem(&save.name()).expect("export")))
        .collect()
}

/// Drops Ymir, makes the profile of the save `save_id` of `image`, backs it
/// up, changes that save and another one in the image, then restores with a
/// new service (the profile read back from the file): only that save comes
/// back, the others stay as they are now, byte for byte.
fn ymir_round(fixture: &Fixture, emulators: &Emulators, exe: &Path, image: &Path, save_id: &str) {
    use ss_emulators::ymir::save_file;

    let service = fixture.open();
    let (name, profile) = pick_and_back_up(&service, emulators, exe, "ymir", save_id);
    let saved = &profiles_json(fixture)["profiles"][&name];
    assert_eq!(saved["emulator"], "Ymir");
    assert_eq!(saved["saturn_save_id"], save_id);
    assert_eq!(saved_paths(saved), [image.to_path_buf()]);
    let before = ymir_saves(image);
    // Play on: the picked save and another one change.
    let mut ram = ss_saturn_bup::BackupRam::open(fs::read(image).expect("read")).expect("image");
    let other = before
        .iter()
        .map(|(n, _)| n.clone())
        .find(|n| n != save_id)
        .expect("another save");
    ram.import(&save_file(save_id, "LATER", 333), true)
        .expect("change");
    ram.import(&save_file(&other, "LATER", 444), true)
        .expect("change");
    fs::write(image, ram.into_image()).expect("write");
    let changed = ymir_saves(image);
    restore_latest(&fixture.open(), profile);
    let after = ymir_saves(image);
    for (save, bytes) in &after {
        let want = if save == save_id { &before } else { &changed };
        let expected = want.iter().find(|(n, _)| n == save).map(|(_, b)| b);
        assert_eq!(Some(bytes), expected, "{save}");
    }
    assert_eq!(after.len(), before.len());
}

/// Ymir portable: a profile is one save of the console memory
/// (`state/bup-int.bin`); the restore puts back only that save, the other
/// games' saves are not touched.
#[test]
fn dropped_ymir_makes_a_profile_of_one_backup_ram_save() {
    use ss_emulators::ymir::ram_bytes;

    let (fixture, emulators) = card_world();
    let exe = write_file(&fixture, "emus/ymir/ymir-sdl3.exe", b"");
    write_file(&fixture, "emus/ymir/Ymir.toml", b"[General]\n");
    let saves = [
        ("SEGARALLY_0", "RECORDS", 300),
        ("NIGHTS_1", "DREAM", 1200),
        ("SONIC_R", "TIME", 90),
    ];
    let image = write_file(
        &fixture,
        "emus/ymir/state/bup-int.bin",
        &ram_bytes("int", false, &saves).expect("image"),
    );
    ymir_round(&fixture, &emulators, &exe, &image, "SEGARALLY_0");
    assert!(profiles_json(&fixture)["profiles"]["ymir - Sega Rally Championship"].is_object());
}

/// Ymir per-game images (`backup/games/bup-int-<game>.bin`) and
/// interleaved cartridges are read back from the profile file as Ymir
/// saves too, not as plain files.
#[test]
fn dropped_ymir_per_game_and_interleaved_images_restore_one_save() {
    use ss_emulators::ymir::ram_bytes;

    let (fixture, emulators) = card_world();
    let exe = write_file(&fixture, "emus/ymir/ymir-sdl3.exe", b"");
    write_file(&fixture, "emus/ymir/Ymir.toml", b"");
    let per_game = write_file(
        &fixture,
        "emus/ymir/backup/games/bup-int-Grandia [T-4507G].bin",
        &ram_bytes(
            "int",
            false,
            &[("GRANDIA_01", "", 900), ("GRANDIA_02", "", 900)],
        )
        .expect("image"),
    );
    ymir_round(&fixture, &emulators, &exe, &per_game, "GRANDIA_02");
    let cart = write_file(
        &fixture,
        "emus/ymir/state/bup-ext-4M.bin",
        &ram_bytes(
            "4M",
            true,
            &[("SHINING_A", "", 3000), ("RADIANT_0", "", 700)],
        )
        .expect("image"),
    );
    ymir_round(&fixture, &emulators, &exe, &cart, "SHINING_A");
    let image = fs::read(&cart).expect("read");
    assert!(
        image.iter().step_by(2).all(|&b| b == 0xFF),
        "still interleaved"
    );
}

/// `DuckStation` (Documents): a card is a plain file, backed up whole.
#[test]
fn dropped_duckstation_makes_a_profile_of_one_card_file() {
    let (fixture, emulators) = card_world();
    let service = fixture.open();
    let exe = write_file(
        &fixture,
        "emus/duckstation/duckstation-qt-x64-ReleaseLTCG.exe",
        b"",
    );
    // Windows DuckStation (older builds) uses `Documents\DuckStation`, Linux
    // DuckStation `~/.local/share/duckstation`.
    let data = if cfg!(windows) {
        "home/Documents/DuckStation"
    } else {
        "home/.local/share/duckstation"
    };
    let mcd = write_file(
        &fixture,
        &format!("{data}/memcards/Final Fantasy VII (USA)_1.mcd"),
        b"ff7 card",
    );
    let (name, profile) = pick_and_back_up(
        &service,
        &emulators,
        &exe,
        "duckstation",
        "Final Fantasy VII (USA)_1",
    );
    assert_eq!(name, "duckstation - Final Fantasy VII");
    let saved = &profiles_json(&fixture)["profiles"][&name];
    assert_eq!(saved["emulator"], "duckstation");
    assert_eq!(saved_paths(saved), std::slice::from_ref(&mcd));
    fs::write(&mcd, "broken").expect("damage");
    restore_latest(&service, profile);
    assert_eq!(fs::read(&mcd).expect("read"), b"ff7 card");
}

/// What the user picks when a game is chosen again in the list.
fn pick_again(
    service: &AppService,
    emulators: &Emulators,
    exe: &Path,
) -> ss_service::EmulatorProfilesAdded {
    let payload = DropPayload {
        text: None,
        items: vec![DroppedItem::Local(exe.display().to_string())],
    };
    let DropView::Emulator {
        key,
        executable,
        games,
        ..
    } = service.identify_drop_with(&payload, None, emulators)
    else {
        panic!("expected a game list");
    };
    let games = games
        .iter()
        .filter_map(|group| group.options.first().cloned())
        .collect();
    service
        .create_emulator_profiles(&EmulatorProfiles {
            key,
            executable,
            games,
        })
        .expect("picked")
}

/// The `DuckStation` card folder of the user, and its executable.
fn duckstation(fixture: &Fixture) -> (PathBuf, PathBuf) {
    let exe = write_file(fixture, "emus/duckstation/duckstation-qt.exe", b"");
    let data = if cfg!(windows) {
        "home/Documents/DuckStation"
    } else {
        "home/.local/share/duckstation"
    };
    let cards = fixture.root.join(data).join("memcards");
    fs::create_dir_all(&cards).expect("mkdir");
    (exe, cards)
}

#[test]
fn two_duckstation_cards_of_a_game_are_one_profile() {
    let (fixture, emulators) = card_world();
    let service = fixture.open();
    let (exe, cards) = duckstation(&fixture);
    let one = cards.join("Tekken 3 (USA)_1.mcd");
    let two = cards.join("Tekken 3 (USA)_2.mcd");
    fs::write(&one, b"player one").expect("card");
    fs::write(&two, b"player two").expect("card");
    let (name, profile) = pick_and_back_up(
        &service,
        &emulators,
        &exe,
        "duckstation",
        "Tekken 3 (USA)_1",
    );
    assert_eq!(name, "duckstation - Tekken 3");
    let saved = &profiles_json(&fixture)["profiles"][&name];
    assert_eq!(saved_paths(saved), [one.clone(), two.clone()]);
    fs::write(&one, "broken").expect("damage");
    fs::remove_file(&two).expect("lose");
    restore_latest(&service, profile);
    assert_eq!(fs::read(&one).expect("read"), b"player one");
    assert_eq!(fs::read(&two).expect("read"), b"player two");
}

/// A profile of 3.x with only the first card, renamed by the user: the
/// second card joins it, nothing else changes, and the backups with one
/// card still restore.
#[test]
fn differs_from_3x_a_second_card_joins_the_profile_made_with_one() {
    // 3.x listed the second card as a game of the same name, which was
    // then skipped because the name was taken: it was never backed up.
    let (fixture, emulators) = card_world();
    let (exe, cards) = duckstation(&fixture);
    let one = cards.join("Tekken 3 (USA)_1.mcd");
    let two = cards.join("Tekken 3 (USA)_2.mcd");
    fs::write(&one, b"player one").expect("card");
    let old = serde_json::json!({"My Tekken": {
        "paths": [one],
        "emulator": "duckstation",
        "id": "Tekken 3 (USA)_1",
        "backup_folder_name": "duckstation - Tekken 3",
        "use_profile_overrides": true,
        "overrides": {"max_backups": 9},
        "auto_backup": {"enabled": true, "mode": "interval_changed", "interval_minutes": 45},
        "something_new": [1, 2]
    }});
    let file = fixture.config().join("game_save_profiles.json");
    fs::write(&file, old.to_string()).expect("profiles");
    let service = fixture.open();
    let profile = id(&service, "My Tekken");
    let back_up = || {
        let report = service
            .backup(
                std::slice::from_ref(&profile),
                false,
                BackupChoices::default(),
                &NoEvents,
            )
            .expect("backup");
        assert_eq!(report.results[0].status, OutcomeStatus::Done);
    };
    back_up();
    let folder = fixture.root.join("backups/duckstation - Tekken 3");
    let archives = || {
        let mut names: Vec<PathBuf> = fs::read_dir(&folder)
            .expect("backups")
            .map(|e| e.expect("entry").path())
            .collect();
        names.sort();
        names
    };
    let old_backups = archives();
    assert_eq!(old_backups.len(), 1);

    // Chosen again with one card: the same profile, nothing to do.
    let again = pick_again(&service, &emulators, &exe);
    assert_eq!(
        (again.added.len(), again.joined.len(), again.skipped),
        (0, 0, 1)
    );

    // The second controller port gets a card.
    fs::write(&two, b"player two").expect("card");
    let again = pick_again(&service, &emulators, &exe);
    assert_eq!((again.added.len(), again.skipped), (0, 0));
    assert_eq!(again.joined.len(), 1);
    assert_eq!(again.joined[0].name, "My Tekken");
    assert_eq!(again.joined[0].id, profile);
    let profiles = profiles_json(&fixture);
    let profiles = profiles["profiles"].as_object().expect("profiles");
    assert_eq!(profiles.len(), 1);
    let saved = &profiles["My Tekken"];
    assert_eq!(saved_paths(saved), [one.clone(), two.clone()]);
    let kept = &old["My Tekken"];
    for key in [
        "emulator",
        "id",
        "backup_folder_name",
        "use_profile_overrides",
        "overrides",
        "something_new",
    ] {
        assert_eq!(saved[key], kept[key], "{key}");
    }
    assert_eq!(saved["auto_backup"]["interval_minutes"], 45);
    assert_eq!(archives(), old_backups);
    let again = pick_again(&service, &emulators, &exe);
    assert_eq!((again.joined.len(), again.skipped), (0, 1));

    // The backup with one card: the first card comes back, the second one
    // is left as it is.
    fs::write(&one, "broken").expect("damage");
    let request = RestoreRequest::Archive {
        profile: profile.clone(),
        archive: old_backups[0].clone(),
    };
    let preview = service.preview_restore(&request).expect("preview");
    let replaced: Vec<bool> = preview.restores[0]
        .targets
        .iter()
        .map(|target| target.replaced)
        .collect();
    assert_eq!(replaced, [true, false]);
    let report = service.restore(&request, &NoEvents).expect("restore");
    assert_eq!(report.count(OutcomeStatus::Done), 1);
    assert_eq!(fs::read(&one).expect("read"), b"player one");
    assert_eq!(fs::read(&two).expect("read"), b"player two");

    // A new backup has both.
    back_up();
    fs::write(&one, "broken").expect("damage");
    fs::write(&two, "broken").expect("damage");
    restore_latest(&service, profile.clone());
    assert_eq!(fs::read(&one).expect("read"), b"player one");
    assert_eq!(fs::read(&two).expect("read"), b"player two");
}

/// Another program (3.x, a second window) added the second card after this
/// one read the profiles: the card is not added twice, which would block
/// every restore of the profile.
#[test]
fn a_second_card_added_by_another_program_is_not_doubled() {
    let (fixture, emulators) = card_world();
    let (exe, cards) = duckstation(&fixture);
    let one = cards.join("Tekken 3 (USA)_1.mcd");
    let two = cards.join("Tekken 3 (USA)_2.mcd");
    fs::write(&one, b"player one").expect("card");
    fs::write(&two, b"player two").expect("card");
    let file = fixture.config().join("game_save_profiles.json");
    let write = |paths: &[&PathBuf]| {
        let profiles = serde_json::json!({"My Tekken": {
            "paths": paths,
            "emulator": "duckstation",
            "id": "Tekken 3 (USA)_1",
        }});
        fs::write(&file, profiles.to_string()).expect("profiles");
    };
    write(&[&one]);
    let service = fixture.open();
    let profile = id(&service, "My Tekken");
    write(&[&one, &two]);

    pick_again(&service, &emulators, &exe);
    let saved = &profiles_json(&fixture)["profiles"]["My Tekken"];
    assert_eq!(saved_paths(saved), [one.clone(), two.clone()]);

    let report = service
        .backup(
            std::slice::from_ref(&profile),
            false,
            BackupChoices::default(),
            &NoEvents,
        )
        .expect("backup");
    assert_eq!(report.results[0].status, OutcomeStatus::Done);
    fs::write(&one, "broken").expect("damage");
    fs::write(&two, "broken").expect("damage");
    restore_latest(&service, profile);
    assert_eq!(fs::read(&one).expect("read"), b"player one");
    assert_eq!(fs::read(&two).expect("read"), b"player two");
}

/// Two profiles of 3.x, one for each card (a game without region in its
/// name: "Tekken 3 1" and "Tekken 3 2"): both stay as they are.
#[test]
fn cards_that_have_a_profile_each_are_left_alone() {
    let (fixture, emulators) = card_world();
    let (exe, cards) = duckstation(&fixture);
    let mut old = serde_json::Map::new();
    for slot in [1, 2] {
        let card = cards.join(format!("Tekken 3_{slot}.mcd"));
        fs::write(&card, b"card").expect("card");
        old.insert(
            format!("duckstation - Tekken 3 {slot}"),
            serde_json::json!({"paths": [card], "emulator": "duckstation"}),
        );
    }
    let file = fixture.config().join("game_save_profiles.json");
    let old = serde_json::Value::Object(old).to_string();
    fs::write(&file, &old).expect("profiles");
    let service = fixture.open();
    let again = pick_again(&service, &emulators, &exe);
    assert_eq!(
        (again.added.len(), again.joined.len(), again.skipped),
        (0, 0, 1)
    );
    assert_eq!(fs::read_to_string(&file).expect("read"), old);
}

/// Xenia Canary portable: one profile per game with its saves and the
/// header files Canary needs to see them; both come back on restore.
#[test]
fn dropped_xenia_makes_a_profile_of_the_saves_and_headers() {
    let (fixture, emulators) = card_world();
    let exe = write_file(&fixture, "emus/canary/xenia_canary.exe", b"");
    write_file(
        &fixture,
        "emus/canary/xenia-canary.config.toml",
        b"[Storage]\n",
    );
    let title = "emus/canary/content/B13EBABEBABEBABE/4D5307E6";
    let save = write_file(
        &fixture,
        &format!("{title}/00000001/SaveGame/data.bin"),
        b"halo 3 legendary",
    );
    let header = write_file(
        &fixture,
        &format!("{title}/Headers/00000001/SaveGame.header"),
        &ss_emulators::xenia::header_bytes("Halo 3"),
    );
    // Downloads (no profile) are not saves.
    write_file(
        &fixture,
        "emus/canary/content/0000000000000000/4D5307E6/00000002/DLC/x",
        b"dlc",
    );
    emulator_round(
        &fixture,
        &emulators,
        &exe,
        "xenia",
        "Halo 3",
        &[&save, &header],
    );
    let saved = &profiles_json(&fixture)["profiles"]["xenia - Halo 3"];
    assert_eq!(
        saved_paths(saved),
        [
            fixture.root.join(format!("{title}/00000001")),
            fixture.root.join(format!("{title}/Headers")),
        ]
    );
}

/// gopher64 portable (`portable.txt`): one profile per game with every
/// save file of the ROM (EEPROM and Controller Pak); both come back on
/// restore. Save states and other files stay out.
#[test]
fn dropped_gopher64_makes_a_profile_of_every_save_file_of_a_game() {
    let (fixture, emulators) = card_world();
    let exe = write_file(&fixture, "emus/gopher64/gopher64-windows-x86_64.exe", b"");
    write_file(&fixture, "emus/gopher64/portable.txt", b"");
    let hash = "BD559006BEC96A02029773B459A402908C67DED169C12C26B39638B867F40F74";
    let save_dir = "emus/gopher64/portable_data/data/saves";
    let eep = write_file(
        &fixture,
        &format!("{save_dir}/MARIOKART64-{hash}.eep"),
        b"records",
    );
    let mpk = write_file(
        &fixture,
        &format!("{save_dir}/MARIOKART64-{hash}.mpk"),
        b"ghosts",
    );
    write_file(
        &fixture,
        &format!("emus/gopher64/portable_data/data/states/MARIOKART64-{hash}.state0"),
        b"state",
    );
    write_file(&fixture, &format!("{save_dir}/desktop.ini"), b"");
    emulator_round(
        &fixture,
        &emulators,
        &exe,
        "gopher64",
        "MARIOKART64",
        &[&eep, &mpk],
    );
    let saved = &profiles_json(&fixture)["profiles"]["gopher64 - MARIOKART64"];
    assert_eq!(saved_paths(saved), [eep, mpk]);
}

/// Mednafen next to its executable (`sav`): one profile per game with
/// both PS1 memory cards (`.0.mcr`, `.1.mcr`); both come back on restore.
/// Save states and other files stay out.
#[test]
fn dropped_mednafen_makes_a_profile_of_every_save_file_of_a_game() {
    let (fixture, emulators) = card_world();
    let exe = write_file(&fixture, "emus/mednafen/mednafen.exe", b"");
    write_file(
        &fixture,
        "emus/mednafen/mednafen.cfg",
        b";VERSION 1.32.1\nfilesys.path_sav sav\n",
    );
    let hash = "dcaa9fd4f23aaf0c29f540becf35b46f";
    let save_dir = "emus/mednafen/sav";
    let card0 = write_file(
        &fixture,
        &format!("{save_dir}/Crash Bandicoot (USA).{hash}.0.mcr"),
        b"card one",
    );
    let card1 = write_file(
        &fixture,
        &format!("{save_dir}/Crash Bandicoot (USA).{hash}.1.mcr"),
        b"card two",
    );
    write_file(
        &fixture,
        &format!("emus/mednafen/mcs/Crash Bandicoot (USA).{hash}.mc0"),
        b"state",
    );
    write_file(&fixture, &format!("{save_dir}/desktop.ini"), b"");
    emulator_round(
        &fixture,
        &emulators,
        &exe,
        "mednafen",
        "Crash Bandicoot",
        &[&card0, &card1],
    );
    let saved = &profiles_json(&fixture)["profiles"]["mednafen - Crash Bandicoot"];
    assert_eq!(saved_paths(saved), [card0, card1]);
}

/// Mednaffe (the window for Mednafen) in its own folder, with the folder
/// of `mednafen.exe` in its `mednaffe.conf`: Mednafen's saves, profile
/// named after Mednaffe as in 3.x. Windows only: Mednaffe keeps that
/// folder only there.
#[cfg(windows)]
#[test]
fn dropped_mednaffe_lists_the_saves_of_its_mednafen() {
    let (fixture, emulators) = card_world();
    let exe = write_file(&fixture, "emus/frontend/mednaffe.exe", b"");
    let emu = fixture.root.join("emus/medn-1.32");
    write_file(&fixture, "emus/medn-1.32/mednafen.exe", b"");
    write_file(
        &fixture,
        "emus/frontend/mednaffe.conf",
        format!(
            "[GUI]\nMedBaseDir={}\n",
            emu.display().to_string().replace('\\', "\\\\")
        )
        .as_bytes(),
    );
    let save = write_file(
        &fixture,
        "emus/medn-1.32/sav/Metroid (USA).ad7c407f3ef75bb9a32ee1e75d3660b2.sav",
        b"energy tanks",
    );
    emulator_round(&fixture, &emulators, &exe, "mednaffe", "Metroid", &[&save]);
    let saved = &profiles_json(&fixture)["profiles"]["mednaffe - Metroid"];
    assert_eq!(saved_paths(saved), [save]);
}

/// `DeSmuME` with its default battery folder (`Battery` next to the
/// executable): one profile per game with its `.dsv`; it comes back on
/// restore. The copy `.dsv.bak` and save states stay out.
#[test]
fn dropped_desmume_makes_a_profile_of_its_battery_save() {
    let (fixture, emulators) = card_world();
    let exe = write_file(&fixture, "emus/desmume/DeSmuME_0.9.13_x64.exe", b"");
    let save = write_file(
        &fixture,
        "emus/desmume/Battery/Mario Kart DS (USA).dsv",
        b"time trials",
    );
    write_file(
        &fixture,
        "emus/desmume/Battery/Mario Kart DS (USA).dsv.bak",
        b"older",
    );
    write_file(
        &fixture,
        "emus/desmume/States/Mario Kart DS (USA).ds1",
        b"state",
    );
    emulator_round(
        &fixture,
        &emulators,
        &exe,
        "desmume",
        "Mario Kart DS",
        &[&save],
    );
    let saved = &profiles_json(&fixture)["profiles"]["desmume - Mario Kart DS"];
    assert_eq!(saved_paths(saved), [save]);
}

/// `DeSmuME` with another battery folder in its `desmume.ini` (UTF-16, as
/// `DeSmuME` writes it): the save of that folder. Windows only: the file is
/// read only there.
#[cfg(windows)]
#[test]
fn dropped_desmume_uses_the_battery_folder_of_desmume_ini() {
    let (fixture, emulators) = card_world();
    let exe = write_file(&fixture, "emus/desmume/DeSmuME_0.9.13_x64.exe", b"");
    let ini = "[PathSettings]\r\nBattery=.\\Saves\\DS\r\n";
    let mut bytes = vec![0xFF, 0xFE];
    bytes.extend(ini.encode_utf16().flat_map(u16::to_le_bytes));
    write_file(&fixture, "emus/desmume/desmume.ini", &bytes);
    let save = write_file(
        &fixture,
        "emus/desmume/Saves/DS/Pokemon HeartGold (USA).dsv",
        b"johto",
    );
    emulator_round(
        &fixture,
        &emulators,
        &exe,
        "desmume",
        "Pokemon HeartGold",
        &[&save],
    );
    let saved = &profiles_json(&fixture)["profiles"]["desmume - Pokemon HeartGold"];
    assert_eq!(saved_paths(saved), [save]);
}

/// melonDS saving next to the ROMs, with a recent ROM in its
/// `melonDS.toml` (next to the executable): one profile with the game's
/// `.sav` and the `.sav.2` of a second melonDS window; both come back on
/// restore. The ROM and a save state stay out.
#[test]
fn dropped_melonds_makes_a_profile_of_the_save_beside_a_recent_rom() {
    let (fixture, emulators) = card_world();
    let exe = write_file(&fixture, "emus/melonDS/melonDS.exe", b"");
    let roms = fixture.root.join("roms").join("nds");
    let roms_text = roms.to_str().expect("utf-8").replace('\\', "/");
    write_file(
        &fixture,
        "emus/melonDS/melonDS.toml",
        format!(
            "RecentROM = [\"{roms_text}/Pokemon Platinum (USA).nds\"]\n\n\
             [Instance0]\nSaveFilePath = \"\"\n"
        )
        .as_bytes(),
    );
    write_file(&fixture, "roms/nds/Pokemon Platinum (USA).nds", b"rom");
    write_file(&fixture, "roms/nds/Pokemon Platinum (USA).ml1", b"state");
    let save = write_file(&fixture, "roms/nds/Pokemon Platinum (USA).sav", b"sinnoh");
    let second = write_file(
        &fixture,
        "roms/nds/Pokemon Platinum (USA).sav.2",
        b"second window",
    );
    emulator_round(
        &fixture,
        &emulators,
        &exe,
        "melonds",
        "Pokemon Platinum",
        &[&save, &second],
    );
    let saved = &profiles_json(&fixture)["profiles"]["melonds - Pokemon Platinum"];
    assert_eq!(saved_paths(saved), [save, second]);
}

/// xbased portable (its hard disk `hdd` next to the executable): one
/// profile per game, the whole `UDATA/<title id>` folder (saves and
/// `TitleMeta.xbx`); it comes back on restore. `TDATA` stays out.
#[test]
fn dropped_xbased_makes_a_profile_of_the_title_folder() {
    let (fixture, emulators) = card_world();
    let exe = write_file(&fixture, "emus/xbased/xbased.exe", b"");
    // Portable on Linux too (there only with this file).
    write_file(&fixture, "emus/xbased/portable.txt", b"");
    let title = "emus/xbased/hdd/Partition1/UDATA/4d530004";
    write_file(
        &fixture,
        &format!("{title}/TitleMeta.xbx"),
        &ss_xemu::title_meta_bytes("Halo: Combat Evolved"),
    );
    let save = write_file(
        &fixture,
        &format!("{title}/A1B2C3D4E5F6/savedata.dat"),
        b"legendary",
    );
    write_file(
        &fixture,
        "emus/xbased/hdd/Partition1/TDATA/4d530004/settings.dat",
        b"settings",
    );
    emulator_round(
        &fixture,
        &emulators,
        &exe,
        "xbased",
        "Halo: Combat Evolved",
        &[&save],
    );
    let saved = &profiles_json(&fixture)["profiles"]["xbased - Halo: Combat Evolved"];
    assert_eq!(saved_paths(saved), [fixture.root.join(title)]);
}

/// xbased with another hard disk in `xbased.ini` (`hdd=`, relative to the
/// executable's folder): the games of that disk.
#[test]
fn dropped_xbased_uses_the_hdd_of_xbased_ini() {
    let (fixture, emulators) = card_world();
    let exe = write_file(&fixture, "emus/xbased/xbased.exe", b"");
    // Portable on Linux too (there only with this file).
    write_file(&fixture, "emus/xbased/portable.txt", b"");
    write_file(
        &fixture,
        "emus/xbased/xbased.ini",
        b"scale=2\r\nhdd=..\\Xbox HDD\r\n",
    );
    let save = write_file(
        &fixture,
        "emus/Xbox HDD/Partition1/UDATA/4d530064/0123456789AB/save.dat",
        b"halo 2",
    );
    emulator_round(&fixture, &emulators, &exe, "xbased", "Halo 2", &[&save]);
    let saved = &profiles_json(&fixture)["profiles"]["xbased - Halo 2"];
    assert_eq!(
        saved_paths(saved),
        [fixture.root.join("emus/Xbox HDD/Partition1/UDATA/4d530064")]
    );
}

/// ares with a saves folder (Settings → Paths → Saves, in `settings.bml`
/// next to the executable): one profile per game with all its save files
/// (cartridge memory and clock); save states stay out.
#[test]
fn dropped_ares_makes_a_profile_of_every_save_file_of_a_game() {
    let (fixture, emulators) = card_world();
    let exe = write_file(&fixture, "emus/ares/ares.exe", b"");
    let saves_dir = fixture.root.join("Saves");
    write_file(
        &fixture,
        "emus/ares/settings.bml",
        format!(
            "Paths\n  Home\n  Saves: {}/\n  Screenshots\n",
            saves_dir.display().to_string().replace('\\', "/")
        )
        .as_bytes(),
    );
    let ram = write_file(
        &fixture,
        "Saves/Game Boy/Pokemon - Gold Version (USA, Europe).ram",
        b"pokedex",
    );
    let rtc = write_file(
        &fixture,
        "Saves/Game Boy/Pokemon - Gold Version (USA, Europe).rtc",
        b"clock",
    );
    write_file(
        &fixture,
        "Saves/Game Boy Color/Pokemon - Gold Version (USA, Europe).bs1",
        b"state",
    );
    emulator_round(
        &fixture,
        &emulators,
        &exe,
        "ares",
        "Pokemon - Gold Version",
        &[&ram, &rtc],
    );
    let saved = &profiles_json(&fixture)["profiles"]["ares - Pokemon - Gold Version"];
    assert_eq!(saved_paths(saved), [ram, rtc]);
    assert_eq!(
        saved["id"],
        "ares_game_boy_pokemon_-_gold_version__usa__europe_"
    );
}

/// ares without a saves folder writes the saves next to the ROMs, which
/// are never looked for: the page asks for the ROM folder (and says how to
/// set a saves folder in ares, as 3.x did).
#[test]
fn dropped_ares_without_a_saves_folder_asks_for_the_rom_folder() {
    let (fixture, emulators) = card_world();
    let exe = write_file(&fixture, "emus/ares/ares.exe", b"");
    write_file(
        &fixture,
        "emus/ares/settings.bml",
        b"Paths\n  Home\n  Saves\n  Screenshots\n",
    );
    write_file(&fixture, "ROMs/Tetris.gb", b"rom");
    write_file(&fixture, "ROMs/Tetris.ram", b"save");
    let service = fixture.open();
    let payload = DropPayload {
        text: None,
        items: vec![DroppedItem::Local(exe.display().to_string())],
    };
    let target = exe.display().to_string();
    assert_eq!(
        service.identify_drop_with(&payload, None, &emulators),
        DropView::RomFolder {
            key: "ares".into(),
            name: "ares".into(),
            executable: Some(target.clone()),
            target,
            searched: None,
        }
    );
}

/// `SameBoy` with the ROM folder of a `GameCube` emulator: the lone `.sav`
/// there belongs to a Game Boy Advance game and has no ROM beside it, so it
/// is not listed and the page asks for the right folder. A save without its
/// ROM in a folder of Game Boy ROMs is still listed.
#[test]
fn sameboy_leaves_out_the_saves_of_another_console() {
    let (fixture, emulators) = card_world();
    let exe = write_file(&fixture, "emus/sameboy/sameboy.exe", b"");
    write_file(&fixture, "Roms/GameCube/Moon Quest (USA).rvz", b"rom");
    write_file(&fixture, "Roms/GameCube/gb.sav", b"save");
    let folder = fixture.root.join("Roms/GameCube");
    fs::write(
        fixture.config().join("settings.json"),
        serde_json::json!({"custom_paths": {"sameboy_rom_dir": folder}}).to_string(),
    )
    .expect("settings");
    let service = fixture.open();
    let payload = DropPayload {
        text: None,
        items: vec![DroppedItem::Local(exe.display().to_string())],
    };
    let view = service.identify_drop_with(&payload, None, &emulators);
    let DropView::RomFolder { key, .. } = view else {
        panic!("expected the question of the ROM folder, got {view:?}");
    };
    assert_eq!(key, "sameboy");

    write_file(&fixture, "Roms/GameCube/Tetris (World).gb", b"rom");
    assert_eq!(listed_games(&service, &emulators, &exe), ["gb"]);
}

/// A dropped `RetroArch`: one row per game, the same game in two cores is
/// one row with a choice of core (newest first); the profile is named
/// after the core (3.x `<core> - <game>`) and keeps the save files and
/// the save states.
#[test]
fn dropped_retroarch_makes_a_profile_per_core_game() {
    let (fixture, emulators) = card_world();
    let exe = write_file(&fixture, "emus/RetroArch-Win64/retroarch.exe", b"");
    write_file(
        &fixture,
        "emus/RetroArch-Win64/retroarch.cfg",
        b"savefile_directory = \":\\saves\"\nsavestate_directory = \":\\states\"\n",
    );
    let srm = write_file(
        &fixture,
        "emus/RetroArch-Win64/saves/Gambatte/Pokemon - Gold Version (USA, Europe).srm",
        b"pokedex",
    );
    let rtc = write_file(
        &fixture,
        "emus/RetroArch-Win64/saves/Gambatte/Pokemon - Gold Version (USA, Europe).rtc",
        b"clock",
    );
    let state = write_file(
        &fixture,
        "emus/RetroArch-Win64/states/Gambatte/Pokemon - Gold Version (USA, Europe).state1",
        b"state",
    );
    let older = write_file(
        &fixture,
        "emus/RetroArch-Win64/saves/SameBoy/Pokemon - Gold Version (USA, Europe).srm",
        b"older",
    );
    let past = fs::File::options().write(true).open(&older).expect("open");
    past.set_modified(
        std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000),
    )
    .expect("mtime");
    drop(past);
    let service = fixture.open();
    let payload = DropPayload {
        text: None,
        items: vec![DroppedItem::Local(exe.display().to_string())],
    };
    let DropView::Emulator {
        key,
        executable,
        games,
        ..
    } = service.identify_drop_with(&payload, None, &emulators)
    else {
        panic!("expected the RetroArch game list");
    };
    assert_eq!(key, "retroarch");
    // One line for each core: the window shows the cores first.
    let of_core = |core: &str| {
        let row = games
            .iter()
            .find(|row| row.page.as_deref() == Some(core))
            .expect("listed");
        assert_eq!(row.name, "Pokemon - Gold Version (USA, Europe)");
        assert_eq!(row.options.len(), 1);
        row
    };
    assert_eq!(of_core("SameBoy").options[0].label, "SameBoy");
    let row = of_core("Gambatte");
    assert_eq!(row.options[0].label, "Gambatte");
    let request = EmulatorProfiles {
        key,
        executable,
        games: vec![row.options[0].clone()],
    };
    let added = service.create_emulator_profiles(&request).expect("added");
    assert_eq!((added.added.len(), added.skipped), (1, 0));
    let name = "Gambatte - Pokemon - Gold Version (USA, Europe)";
    let saved = &profiles_json(&fixture)["profiles"][name];
    assert_eq!(saved["emulator"], "retroarch");
    let files = [&rtc, &srm, &state];
    assert_eq!(saved_paths(saved), files.map(PathBuf::clone));
    let profile = id(&service, name);
    let report = service
        .backup(
            std::slice::from_ref(&profile),
            false,
            BackupChoices::default(),
            &NoEvents,
        )
        .expect("backup");
    assert_eq!(report.results[0].status, OutcomeStatus::Done);
    for file in files {
        fs::write(file, "broken").expect("damage");
    }
    let report = service
        .restore(
            &RestoreRequest::Latest {
                profiles: vec![profile],
            },
            &NoEvents,
        )
        .expect("restore");
    assert_eq!(report.count(OutcomeStatus::Done), 1);
    assert_eq!(fs::read(&srm).expect("read"), b"pokedex");
    assert_eq!(fs::read(&rtc).expect("read"), b"clock");
    assert_eq!(fs::read(&state).expect("read"), b"state");
    assert_eq!(fs::read(&older).expect("read"), b"older");
}

/// `RetroArch` set to write saves next to the games: the ROM folders are
/// never looked for, the page asks for the ROM folder (and says how to
/// change the setting).
#[test]
fn dropped_retroarch_saving_next_to_the_games_asks_for_the_rom_folder() {
    let (fixture, emulators) = card_world();
    let exe = write_file(&fixture, "emus/RetroArch-Win64/retroarch.exe", b"");
    write_file(
        &fixture,
        "emus/RetroArch-Win64/retroarch.cfg",
        b"savefiles_in_content_dir = \"true\"\n",
    );
    write_file(&fixture, "ROMs/Tetris.gb", b"rom");
    write_file(&fixture, "ROMs/Tetris.srm", b"save");
    let service = fixture.open();
    let payload = DropPayload {
        text: None,
        items: vec![DroppedItem::Local(exe.display().to_string())],
    };
    assert!(matches!(
        service.identify_drop_with(&payload, None, &emulators),
        DropView::RomFolder { key, searched: None, .. } if key == "retroarch"
    ));
}

/// Flycast (Dreamcast) with its `data` folder next to the executable: a
/// per-game VMU (`<game id>_vmu_save_A1.bin`) is one profile named after
/// the game's save; the shared VMUs (`vmu_save_A1.bin`, `vmu_save_A2.bin`)
/// are one profile together. Both come back on restore. Save states, the
/// console flash `dc_nvmem.bin` and empty VMUs stay out.
#[test]
fn dropped_flycast_makes_a_profile_per_vmu_game_and_one_for_shared_vmus() {
    use ss_emulators::toolbox::vmu;
    let (fixture, emulators) = card_world();
    let exe = write_file(&fixture, "emus/flycast/flycast.exe", b"");
    let taxi = write_file(
        &fixture,
        "emus/flycast/data/MK-51035_vmu_save_A1.bin",
        &vmu::build(&[("CRAZYTAXI___", "CRAZY TAXI")]),
    );
    let a1 = write_file(
        &fixture,
        "emus/flycast/data/vmu_save_A1.bin",
        &vmu::build(&[("SONICADV_SYS", "SONIC ADVENTURE")]),
    );
    let a2 = write_file(
        &fixture,
        "emus/flycast/data/vmu_save_A2.bin",
        &vmu::build(&[("CHUCHU_ROCKET", "ChuChu Rocket!")]),
    );
    write_file(
        &fixture,
        "emus/flycast/data/T-8111D-50_vmu_save_A1.bin",
        &vmu::build(&[]),
    );
    write_file(&fixture, "emus/flycast/data/dc_nvmem.bin", b"clock");
    write_file(&fixture, "emus/flycast/data/Crazy Taxi.state", b"state");
    emulator_round(
        &fixture,
        &emulators,
        &exe,
        "flycast",
        "CRAZY TAXI",
        &[&taxi],
    );
    let saved = &profiles_json(&fixture)["profiles"]["flycast - CRAZY TAXI"];
    assert_eq!(saved_paths(saved), [taxi]);
    assert_eq!(saved["id"], "MK-51035");
    emulator_round(
        &fixture,
        &emulators,
        &exe,
        "flycast",
        "SONIC ADVENTURE, ChuChu Rocket!",
        &[&a1, &a2],
    );
    let saved = &profiles_json(&fixture)["profiles"]["flycast - SONIC ADVENTURE, ChuChu Rocket!"];
    assert_eq!(saved_paths(saved), [a1, a2]);
}

/// Flycast arcade games (Naomi, Atomiswave): every file Flycast writes for
/// one ROM (`mvsc2.zip.nvmem`, `mvsc2.zip.eeprom`) is one profile, here in
/// the folder of `Dreamcast.SavePath` in `emu.cfg`.
#[test]
fn dropped_flycast_makes_a_profile_of_the_arcade_saves_of_a_rom() {
    let (fixture, emulators) = card_world();
    let exe = write_file(&fixture, "emus/flycast/flycast.exe", b"");
    let arcade = fixture.root.join("Arcade saves");
    // Windows Flycast keeps `emu.cfg` next to the exe, Linux Flycast in
    // `~/.config/flycast`.
    let config = if cfg!(windows) {
        "emus/flycast/emu.cfg"
    } else {
        "home/.config/flycast/emu.cfg"
    };
    write_file(
        &fixture,
        config,
        format!("[config]\nDreamcast.SavePath = {}\n", arcade.display()).as_bytes(),
    );
    let eeprom = write_file(&fixture, "Arcade saves/mvsc2.zip.eeprom", b"settings");
    let nvmem = write_file(&fixture, "Arcade saves/mvsc2.zip.nvmem", b"scores");
    write_file(&fixture, "emus/flycast/data/naomi.zip", b"bios");
    emulator_round(
        &fixture,
        &emulators,
        &exe,
        "flycast",
        "mvsc2",
        &[&eeprom, &nvmem],
    );
    let saved = &profiles_json(&fixture)["profiles"]["flycast - mvsc2"];
    assert_eq!(saved_paths(saved), [eeprom, nvmem]);
    assert_eq!(saved["id"], "mvsc2.zip");
}

fn settings_json(fixture: &Fixture) -> serde_json::Value {
    let text = fs::read_to_string(fixture.config().join("settings.json")).expect("read");
    serde_json::from_str(&text).expect("json")
}

fn rom_folder(key: &str, target: &Path, folder: &Path) -> RomFolderRequest {
    RomFolderRequest {
        key: key.into(),
        target: target.display().to_string(),
        folder: folder.display().to_string(),
    }
}

/// ares saving next to the ROMs: the user chooses the ROM folder, its
/// saves are listed and the folder is remembered, so the next drop lists
/// them without asking; the profile backs up the save next to the ROM.
#[test]
fn a_chosen_rom_folder_lists_its_saves_and_is_remembered() {
    let (fixture, emulators) = card_world();
    let exe = write_file(&fixture, "emus/ares/ares.exe", b"");
    write_file(
        &fixture,
        "emus/ares/settings.bml",
        b"Paths\n  Home\n  Saves\n  Screenshots\n",
    );
    write_file(&fixture, "ROMs/GB/Tetris.gb", b"rom");
    let ram = write_file(&fixture, "ROMs/GB/Tetris.ram", b"save");
    write_file(&fixture, "ROMs/GB/Tetris.bs1", b"state");
    let roms = fixture.root.join("ROMs");
    let service = fixture.open();

    let view = service
        .emulator_rom_folder_with(&rom_folder("ares", &exe, &roms), &emulators)
        .expect("read");
    // The names the page reads (`api/types.ts`).
    let sent = serde_json::to_value(&view).expect("json");
    assert_eq!(sent["asksRomFolder"], true, "{sent}");
    assert_eq!(sent["romFolder"], roms.display().to_string(), "{sent}");
    let DropView::Emulator {
        key,
        games,
        asks_rom_folder,
        rom_folder: shown,
        ..
    } = view
    else {
        panic!("expected the game list: {view:?}");
    };
    assert_eq!(key, "ares");
    assert!(asks_rom_folder);
    assert_eq!(shown, Some(roms.display().to_string()));
    assert_eq!(games.len(), 1);
    assert_eq!(games[0].name, "Tetris");
    assert_eq!(PathBuf::from(&games[0].options[0].save_path), ram);
    assert_eq!(games[0].options[0].extra_paths, Vec::<String>::new());

    // Remembered in the 3.x place, the other settings kept.
    let settings = settings_json(&fixture);
    assert_eq!(
        settings["custom_paths"]["ares_rom_dir"],
        roms.display().to_string()
    );
    assert_eq!(settings["theme"], "dark");

    // The next drop reads the remembered folder without asking.
    let (name, profile) = pick_and_back_up(&service, &emulators, &exe, "ares", "Tetris");
    assert_eq!(name, "ares - Tetris");
    let saved = &profiles_json(&fixture)["profiles"]["ares - Tetris"];
    assert_eq!(saved_paths(saved), std::slice::from_ref(&ram));
    fs::write(&ram, b"lost").expect("write");
    restore_latest(&service, profile);
    assert_eq!(fs::read(&ram).expect("read"), b"save");
}

/// A ROM folder without saves of the emulator: the question comes back,
/// saying where nothing was found; the folder is not remembered. Wrong
/// folders and emulators are refused.
#[test]
fn a_rom_folder_without_saves_asks_again_and_is_not_remembered() {
    let (fixture, emulators) = card_world();
    let exe = write_file(&fixture, "emus/melonDS/melonDS.exe", b"");
    write_file(&fixture, "Empty/readme.txt", b"x");
    let empty = fixture.root.join("Empty");
    let service = fixture.open();
    let view = service
        .emulator_rom_folder_with(&rom_folder("melonds", &exe, &empty), &emulators)
        .expect("read");
    assert_eq!(
        view,
        DropView::RomFolder {
            key: "melonds".into(),
            name: "melonDS".into(),
            executable: Some(exe.display().to_string()),
            target: exe.display().to_string(),
            searched: Some(empty.display().to_string()),
        }
    );
    assert!(settings_json(&fixture).get("custom_paths").is_none());

    let refused = |request: RomFolderRequest| {
        service
            .emulator_rom_folder_with(&request, &emulators)
            .expect_err("refused")
    };
    let mut relative = rom_folder("melonds", &exe, &empty);
    relative.folder = "Empty".into();
    assert!(matches!(refused(relative), ServiceError::PathNotFound(_)));
    let mut blank = rom_folder("melonds", &exe, &empty);
    blank.folder = "  ".into();
    assert!(matches!(refused(blank), ServiceError::PathEmpty));
    assert!(matches!(
        refused(rom_folder("melonds", &exe, &fixture.root.join("missing"))),
        ServiceError::PathNotFound(_)
    ));
    // yuzu never saves next to the ROMs.
    assert!(matches!(
        refused(rom_folder("yuzu", &exe, &empty)),
        ServiceError::InvalidValue("emulator")
    ));
}

/// "Forget" under the game list: only that entry of the settings goes, and
/// the answer is what the next drop shows.
#[test]
fn a_remembered_rom_folder_is_forgotten_and_nothing_else_changes() {
    let (fixture, emulators) = card_world();
    let sameboy = write_file(&fixture, "emus/SameBoy/SameBoy.exe", b"");
    write_file(&fixture, "GB/Tetris.gb", b"rom");
    let save = write_file(&fixture, "GB/Tetris.sav", b"save");
    let gb = fixture.root.join("GB");
    let mut settings = settings_json(&fixture);
    settings["custom_paths"] = json!({
        "sameboy_rom_dir": gb.display().to_string(),
        "mgba_rom_dir": "D:\\GBA",
        "other_rom_dir": "kept",
    });
    let settings_file = fixture.config().join("settings.json");
    fs::write(&settings_file, settings.to_string()).expect("settings");
    let service = fixture.open();
    let (_, profile) = pick_and_back_up(&service, &emulators, &sameboy, "sameboy", "Tetris");
    let profiles = profiles_json(&fixture);

    let request = ForgetRomFolder {
        key: "sameboy".into(),
        target: sameboy.display().to_string(),
    };
    let question = DropView::RomFolder {
        key: "sameboy".into(),
        name: "SameBoy".into(),
        executable: Some(sameboy.display().to_string()),
        target: sameboy.display().to_string(),
        searched: None,
    };
    let payload = DropPayload {
        text: None,
        items: vec![DroppedItem::Local(sameboy.display().to_string())],
    };
    // Twice: with nothing to forget the answer is the same.
    for _ in 0..2 {
        let view = service.forget_rom_folder_with(&request, &emulators);
        assert_eq!(view.expect("forgotten"), question);
        assert_eq!(
            service.identify_drop_with(&payload, None, &emulators),
            question,
            "what the next drop shows"
        );
    }
    let now = settings_json(&fixture);
    assert_eq!(
        now["custom_paths"],
        json!({"mgba_rom_dir": "D:\\GBA", "other_rom_dir": "kept"})
    );
    for (key, value) in settings.as_object().expect("settings") {
        assert!(key == "custom_paths" || now[key] == *value, "{key}");
    }
    assert_eq!(fs::read(&save).expect("save"), b"save");
    assert!(fixture.root.join("GB/Tetris.gb").is_file());
    assert_eq!(profiles_json(&fixture), profiles);
    restore_latest(&service, profile);

    // yuzu never saves next to the ROMs.
    let wrong = ForgetRomFolder {
        key: "yuzu".into(),
        target: request.target,
    };
    assert!(matches!(
        service.forget_rom_folder_with(&wrong, &emulators),
        Err(ServiceError::InvalidValue("emulator"))
    ));
}

/// The emulator's own saves stay in the list; a folder that is gone from
/// the disk is forgotten too.
#[test]
fn the_list_without_the_forgotten_rom_folder_keeps_the_other_saves() {
    let (fixture, emulators) = card_world();
    let exe = write_file(&fixture, "emus/ares/ares.exe", b"");
    let saves = fixture.root.join("Saves");
    write_file(
        &fixture,
        "emus/ares/settings.bml",
        format!(
            "Paths\n  Saves: {}/\n",
            saves.display().to_string().replace('\\', "/")
        )
        .as_bytes(),
    );
    write_file(&fixture, "Saves/Game Boy/Kirby.ram", b"own");
    write_file(&fixture, "ROMs/GB/Tetris.gb", b"rom");
    write_file(&fixture, "ROMs/GB/Tetris.ram", b"save");
    let roms = fixture.root.join("ROMs");
    let service = fixture.open();
    let listed = |view: DropView| {
        let DropView::Emulator {
            games, rom_folder, ..
        } = view
        else {
            panic!("expected the game list: {view:?}");
        };
        let names: Vec<String> = games.into_iter().map(|row| row.name).collect();
        (names, rom_folder)
    };
    let request = ForgetRomFolder {
        key: "ares".into(),
        target: exe.display().to_string(),
    };
    for gone in [false, true] {
        let read = service.emulator_rom_folder_with(&rom_folder("ares", &exe, &roms), &emulators);
        let (names, shown) = listed(read.expect("read"));
        assert_eq!(names, ["Kirby", "Tetris"]);
        assert_eq!(shown, Some(roms.display().to_string()));
        if gone {
            fs::rename(&roms, fixture.root.join("Moved")).expect("move");
        }
        let view = service.forget_rom_folder_with(&request, &emulators);
        assert_eq!(
            listed(view.expect("list")),
            (vec!["Kirby".to_owned()], None)
        );
        assert_eq!(settings_json(&fixture)["custom_paths"], json!({}));
    }
}

#[test]
fn differs_from_3x_rom_folders_are_remembered_in_custom_paths() {
    // 3.x read `custom_paths.sameboy_rom_dir` only after every guess
    // failed, never wrote it, and forgot the ROM folder chosen for mGBA,
    // Snes9x and melonDS. 4.0 reads `custom_paths.<key>_rom_dir` at every
    // drop and writes it when the user chooses a folder with saves; the
    // other keys of `custom_paths` are kept, so 3.x still reads the file.
    let (fixture, emulators) = card_world();
    let sameboy = write_file(&fixture, "emus/SameBoy/SameBoy.exe", b"");
    let mgba = write_file(&fixture, "emus/mGBA/mGBA.exe", b"");
    let gb = fixture.root.join("GB");
    write_file(&fixture, "GB/Tetris.gb", b"rom");
    let tetris = write_file(&fixture, "GB/Tetris.sav", b"save");
    let gba = fixture.root.join("GBA");
    write_file(&fixture, "GBA/Kirby.gba", b"rom");
    write_file(&fixture, "GBA/Kirby.sav", b"save");
    let mut settings = settings_json(&fixture);
    settings["custom_paths"] = json!({
        "sameboy_rom_dir": gb.display().to_string(),
        "other_rom_dir": "kept",
    });
    fs::write(
        fixture.config().join("settings.json"),
        serde_json::to_string_pretty(&settings).expect("json"),
    )
    .expect("settings");
    let service = fixture.open();

    let payload = DropPayload {
        text: None,
        items: vec![DroppedItem::Local(sameboy.display().to_string())],
    };
    let DropView::Emulator {
        games,
        rom_folder: read,
        ..
    } = service.identify_drop_with(&payload, None, &emulators)
    else {
        panic!("expected the SameBoy game list");
    };
    assert_eq!(read, Some(gb.display().to_string()));
    assert_eq!(PathBuf::from(&games[0].options[0].save_path), tetris);

    service
        .emulator_rom_folder_with(&rom_folder("mgba", &mgba, &gba), &emulators)
        .expect("read");
    assert_eq!(
        settings_json(&fixture)["custom_paths"],
        json!({
            "sameboy_rom_dir": gb.display().to_string(),
            "other_rom_dir": "kept",
            "mgba_rom_dir": gba.display().to_string(),
        })
    );
}
