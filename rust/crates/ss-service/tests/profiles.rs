//! Deleting profiles, groups, the restore of a loose zip, the configuration
//! moves (import from the mirror, portable mode), Steam Cloud and Minecraft,
//! through the service on a temporary sandbox. The Steam store is a local
//! fake; nothing here reads the real configuration, Steam or Minecraft.

use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::thread;

use serde_json::{Value, json};
use ss_service::{
    AppService, BackupChoices, GroupEdit, GroupSettingsEdit, NoEvents, OutcomeStatus,
    RestoreRequest, SANDBOX_MARKER_FILE_NAME, ServiceConfig, ServiceError, SteamStore,
    minecraft_worlds_with,
};
use ss_sources::py::Environ;

static STAY: AtomicBool = AtomicBool::new(false);

struct Fixture {
    _dir: tempfile::TempDir,
    root: PathBuf,
}

impl Fixture {
    /// Sandbox with Alpha and Beta (both starred, Alpha with a note).
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("temp dir");
        let root = dir.path().join("sandbox");
        fs::create_dir_all(root.join("config")).expect("mkdir");
        fs::create_dir_all(root.join("backups")).expect("mkdir");
        fs::write(root.join(SANDBOX_MARKER_FILE_NAME), "test").expect("marker");
        for (game, text) in [("alpha", "alpha v1"), ("beta", "beta v1")] {
            let saves = root.join("saves").join(game);
            fs::create_dir_all(&saves).expect("mkdir");
            fs::write(saves.join("slot1.sav"), text).expect("save");
        }
        let fixture = Self { _dir: dir, root };
        let settings = json!({
            "backup_base_dir": fixture.backups(),
            "max_backups": 5,
            "check_free_space_enabled": false
        });
        fixture.write("config/settings.json", &settings);
        fixture.write(
            "config/game_save_profiles.json",
            &json!({
                "__metadata__": {"version": 1, "saved_at": "2026-12-01T10:00:00"},
                "profiles": {
                    "Alpha": {"paths": [fixture.root.join("saves/alpha")], "backup_folder_name": "Alpha"},
                    "Beta": {"paths": [fixture.root.join("saves/beta")], "backup_folder_name": "Beta"}
                }
            }),
        );
        fixture.write(
            "config/favorites_status.json",
            &json!({"Alpha": true, "Beta": true}),
        );
        fixture.write("config/profile_notes.json", &json!({"Alpha": "boss next"}));
        fixture
    }

    fn write(&self, relative: &str, value: &Value) {
        let path = self.root.join(relative);
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        fs::write(path, value.to_string()).expect("write");
    }

    fn read(&self, relative: &str) -> Value {
        serde_json::from_slice(&fs::read(self.root.join(relative)).expect("read")).expect("json")
    }

    fn config(&self) -> PathBuf {
        self.root.join("config")
    }

    fn backups(&self) -> PathBuf {
        self.root.join("backups")
    }

    fn open(&self) -> AppService {
        AppService::open(ServiceConfig {
            config_dir: Some(self.config()),
            sandbox_root: Some(self.root.clone()),
        })
        .expect("open")
    }
}

fn id_of(service: &AppService, name: &str) -> String {
    service
        .profiles()
        .into_iter()
        .flat_map(|row| {
            let members: Vec<(String, String)> = row
                .members
                .iter()
                .map(|member| (member.name.clone(), member.id.clone()))
                .collect();
            std::iter::once((row.name, row.id)).chain(members)
        })
        .find(|(row_name, _)| row_name == name)
        .map(|(_, id)| id)
        .expect("profile")
}

fn names(service: &AppService) -> Vec<String> {
    service.profiles().into_iter().map(|row| row.name).collect()
}

fn back_up(service: &AppService, name: &str) -> PathBuf {
    let report = service
        .backup(
            &[id_of(service, name)],
            false,
            BackupChoices::default(),
            &NoEvents,
        )
        .expect("backup");
    assert_eq!(report.results[0].status, OutcomeStatus::Done, "{report:?}");
    PathBuf::from(report.results[0].archive.clone().expect("zip"))
}

/// The rows the window shows while a slow disk counts the backups: the same
/// ones, in the same order.
#[test]
fn the_list_without_backups_is_the_same_list() {
    let fixture = Fixture::new();
    let service = fixture.open();
    back_up(&service, "Beta");
    let mut rows = serde_json::to_value(service.profiles()).expect("rows");
    let quick = serde_json::to_value(service.profiles_without_backups()).expect("rows");
    assert_eq!(rows[1]["backupCount"], 1);
    assert_ne!(rows, quick);
    rows[1]["backupCount"] = json!(0);
    rows[1]["lastBackup"] = Value::Null;
    assert_eq!(rows, quick);
}

#[test]
fn a_deleted_profile_keeps_its_backups() {
    let fixture = Fixture::new();
    let service = fixture.open();
    let zip = back_up(&service, "Alpha");

    let deleted = service
        .delete_profile(&id_of(&service, "Alpha"))
        .expect("delete");
    assert_eq!(deleted.name, "Alpha");
    assert!(!deleted.backup_folder_removed);
    assert_eq!(deleted.backups_kept, 1);
    assert!(
        zip.is_file(),
        "3.x: deleting a profile never deletes backups"
    );
    assert_eq!(names(&service), ["Beta"]);
}

#[test]
fn an_empty_backup_folder_goes_with_its_profile() {
    let fixture = Fixture::new();
    fs::create_dir_all(fixture.backups().join("Beta")).expect("mkdir");
    let service = fixture.open();
    let deleted = service
        .delete_profile(&id_of(&service, "Beta"))
        .expect("delete");
    assert!(deleted.backup_folder_removed);
    assert!(!fixture.backups().join("Beta").exists());
}

#[test]
fn differs_from_3x_the_empty_folder_removed_is_the_profiles_own() {
    // 3.x looked at <backups>/<profile name>: for a name with characters a
    // folder cannot have, that is not the profile's folder.
    let fixture = Fixture::new();
    fixture.write(
        "config/game_save_profiles.json",
        &json!({
            "__metadata__": {"version": 1, "saved_at": "2026-12-01T10:00:00"},
            "profiles": {"Who: Me?": {"paths": [fixture.root.join("saves/alpha")], "backup_folder_name": "Who Me"}}
        }),
    );
    fs::create_dir_all(fixture.backups().join("Who Me")).expect("mkdir");
    let service = fixture.open();
    let deleted = service
        .delete_profile(&id_of(&service, "Who: Me?"))
        .expect("delete");
    assert!(deleted.backup_folder_removed);
    assert!(!fixture.backups().join("Who Me").exists());
}

#[test]
fn differs_from_3x_a_deleted_profile_leaves_no_star_or_note() {
    // 3.x left the star and the note behind: a new profile with the same
    // name started as a favorite with the old note.
    let fixture = Fixture::new();
    let service = fixture.open();
    service
        .delete_profile(&id_of(&service, "Alpha"))
        .expect("delete");
    assert_eq!(
        fixture.read("config/favorites_status.json"),
        json!({"Beta": true})
    );
    assert_eq!(fixture.read("config/profile_notes.json"), json!({}));
}

#[test]
fn a_group_is_made_changed_and_deleted_without_its_members() {
    let fixture = Fixture::new();
    let service = fixture.open();
    let settings = GroupSettingsEdit {
        enabled: true,
        max_backups: Some(3),
        compression: Some("stored".to_owned()),
        max_source_size_mb: Some(-1),
    };
    // 3.x strips the name; members by name, a name twice counts once.
    let group = service
        .create_group(
            "  Pack ",
            &["Alpha".to_owned(), "Beta".to_owned(), "Alpha".to_owned()],
            Some(&settings),
        )
        .expect("create");
    assert_eq!(names(&service), ["Pack"], "members are shown in the group");
    let row = &service.profiles()[0];
    assert!(row.is_group);
    assert_eq!(row.members.len(), 2);

    service
        .update_group(&GroupEdit {
            group: group.clone(),
            name: Some("Bundle".to_owned()),
            members: Some(vec!["Beta".to_owned()]),
            settings: Some(GroupSettingsEdit::default()),
            icon: None,
        })
        .expect("edit");
    let mut shown = names(&service);
    shown.sort();
    assert_eq!(shown, ["Alpha", "Bundle"], "Alpha left the group");

    let deleted = service.delete_profile(&group).expect("delete");
    assert!(deleted.was_group);
    assert_eq!(deleted.ungrouped, ["Beta"]);
    let mut shown = names(&service);
    shown.sort();
    assert_eq!(shown, ["Alpha", "Beta"], "3.x: the members stay");
}

#[test]
fn the_last_member_takes_its_group_with_it() {
    let fixture = Fixture::new();
    let service = fixture.open();
    service
        .create_group("Solo", &["Alpha".to_owned()], None)
        .expect("create");
    let deleted = service
        .delete_profile(&id_of(&service, "Alpha"))
        .expect("delete");
    assert_eq!(deleted.group_deleted.as_deref(), Some("Solo"));
    assert_eq!(names(&service), ["Beta"]);
}

#[test]
fn group_rules_of_3x() {
    let fixture = Fixture::new();
    let service = fixture.open();
    service
        .create_group("Pack", &["Alpha".to_owned()], None)
        .expect("create");
    let error = |result: Result<String, ServiceError>| result.expect_err("refused").code();
    assert_eq!(
        error(service.create_group("Other", &["Alpha".to_owned()], None)),
        "alreadyInGroup"
    );
    assert_eq!(
        error(service.create_group("Outer", &["Pack".to_owned()], None)),
        "nestedGroup"
    );
    assert_eq!(
        error(service.create_group("Empty", &[], None)),
        "groupWithoutMembers"
    );
    assert_eq!(
        error(service.create_group("Pack", &["Beta".to_owned()], None)),
        "profileExists"
    );
    assert_eq!(
        error(service.create_group(" ", &["Beta".to_owned()], None)),
        "profileNameEmpty"
    );
    let too_many = GroupSettingsEdit {
        enabled: true,
        max_backups: Some(1000),
        ..GroupSettingsEdit::default()
    };
    assert_eq!(
        error(service.create_group("Big", &["Beta".to_owned()], Some(&too_many))),
        "invalidValue"
    );
    assert_eq!(
        error(service.update_group(&GroupEdit {
            group: id_of(&service, "Beta"),
            name: Some("X".to_owned()),
            ..GroupEdit::default()
        })),
        "notAGroup"
    );
}

#[test]
fn differs_from_3x_an_unknown_member_is_refused() {
    // 3.x left an unknown name out without a word: a typo made a smaller
    // group than asked.
    let fixture = Fixture::new();
    let service = fixture.open();
    let error = service
        .create_group("Pack", &["Alpha".to_owned(), "Alhpa".to_owned()], None)
        .expect_err("refused");
    assert_eq!(error.code(), "unknownProfile");
    assert_eq!(names(&service).len(), 2, "nothing was saved");
}

#[test]
fn a_loose_zip_goes_back_without_its_profile() {
    let fixture = Fixture::new();
    let service = fixture.open();
    let zip = back_up(&service, "Alpha");
    service
        .delete_profile(&id_of(&service, "Alpha"))
        .expect("delete");
    let slot = fixture.root.join("saves/alpha/slot1.sav");
    fs::write(&slot, "alpha v2").expect("change");

    let request = RestoreRequest::Loose { archive: zip };
    let preview = service.preview_restore(&request).expect("preview");
    assert_eq!(preview.restores.len(), 1);
    assert_eq!(preview.restores[0].profile, "Alpha", "the manifest name");
    let report = service.restore(&request, &NoEvents).expect("restore");
    assert_eq!(report.results[0].status, OutcomeStatus::Done);
    assert_eq!(fs::read_to_string(&slot).expect("read"), "alpha v1");
}

#[test]
fn a_loose_zip_that_needs_a_profile_says_why() {
    let fixture = Fixture::new();
    let service = fixture.open();
    let code = |manifest: Option<Value>| {
        let archive = fixture.root.join("loose.zip");
        let mut zip = zip::ZipWriter::new(fs::File::create(&archive).expect("zip"));
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file("slot1.sav", options).expect("entry");
        if let Some(manifest) = manifest {
            zip.start_file("savestate/manifest.json", options)
                .expect("entry");
            zip.write_all(manifest.to_string().as_bytes())
                .expect("manifest");
        }
        zip.finish().expect("finish");
        service
            .preview_restore(&RestoreRequest::Loose { archive })
            .expect_err("refused")
            .code()
    };
    let paths = json!([fixture.root.join("saves/alpha")]);
    assert_eq!(code(None), "looseNoPlace");
    assert_eq!(code(Some(json!({"paths": []}))), "looseNoPlace");
    assert_eq!(
        code(Some(json!({"paths": paths, "platform": "Elsewhere"}))),
        "looseOtherSystem"
    );
    assert_eq!(
        code(Some(json!({"paths": paths, "handler": "pcsx2"}))),
        "looseEmulator"
    );
}

#[test]
fn a_loose_zip_never_writes_outside_the_sandbox() {
    let fixture = Fixture::new();
    let outside = tempfile::tempdir().expect("temp dir");
    let save = outside.path().join("slot.sav");
    fs::write(&save, "outside v1").expect("save");
    fixture.write(
        "config/game_save_profiles.json",
        &json!({
            "__metadata__": {"version": 1, "saved_at": "2026-12-01T10:00:00"},
            "profiles": {"Far": {"paths": [outside.path()], "backup_folder_name": "Far"}}
        }),
    );
    let service = fixture.open();
    let zip = back_up(&service, "Far");
    fs::write(&save, "outside v2").expect("change");

    let error = service
        .restore(&RestoreRequest::Loose { archive: zip }, &NoEvents)
        .expect_err("outside");
    assert_eq!(error.code(), "outsideSandbox");
    assert_eq!(fs::read_to_string(&save).expect("read"), "outside v2");
}

#[test]
fn the_mirror_is_imported_and_the_old_files_kept() {
    let fixture = Fixture::new();
    // What another computer's SaveState left in the backup folder.
    let mirror = "backups/.savestate";
    fixture.write(
        &format!("{mirror}/game_save_profiles.json"),
        &json!({
            "__metadata__": {"version": 1, "saved_at": "2026-12-01T10:00:00"},
            "profiles": {"Gamma": {"paths": [fixture.root.join("saves/alpha")]}}
        }),
    );
    fixture.write(
        &format!("{mirror}/favorites_status.json"),
        &json!({"Gamma": true}),
    );
    let service = fixture.open();
    let report = service.import_config_from_mirror().expect("import");
    assert!(
        report
            .copied
            .iter()
            .any(|name| name == "game_save_profiles.json")
    );
    assert_eq!(names(&service), ["Gamma"]);
    assert_eq!(
        fixture.read("config/favorites_status.json"),
        json!({"Gamma": true})
    );
    let kept: Vec<String> = fs::read_dir(fixture.config())
        .expect("list")
        .map(|entry| {
            entry
                .expect("entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .filter(|name| name.contains(".bak-"))
        .collect();
    assert!(
        kept.iter()
            .any(|name| name.starts_with("game_save_profiles.json.bak-")),
        "{kept:?}"
    );
    assert!(
        kept.iter()
            .any(|name| name.starts_with("favorites_status.json.bak-")),
        "{kept:?}"
    );
}

#[test]
fn differs_from_3x_a_broken_mirror_file_imports_nothing() {
    // 3.x copied the broken file and the next start began from defaults.
    let fixture = Fixture::new();
    fs::create_dir_all(fixture.backups().join(".savestate")).expect("mkdir");
    fs::write(
        fixture.backups().join(".savestate/game_save_profiles.json"),
        "{ not json",
    )
    .expect("write");
    let service = fixture.open();
    let error = service.import_config_from_mirror().expect_err("broken");
    assert_eq!(error.code(), "configBrokenCopy");
    let mut shown = names(&service);
    shown.sort();
    assert_eq!(shown, ["Alpha", "Beta"]);
}

#[test]
fn differs_from_3x_imported_settings_keep_the_flag_of_their_place() {
    // 3.x imported the portable flag of the other computer into the
    // per-user folder, which then waited for a pointer that was not there.
    let fixture = Fixture::new();
    fixture.write(
        "backups/.savestate/settings.json",
        &json!({"backup_base_dir": fixture.backups(), "portable_config_only": true, "max_backups": 9}),
    );
    let service = fixture.open();
    service.import_config_from_mirror().expect("import");
    let settings = fixture.read("config/settings.json");
    assert_eq!(settings["max_backups"], 9);
    assert_eq!(settings["portable_config_only"], false);
}

#[test]
fn portable_mode_moves_the_configuration_and_back() {
    let fixture = Fixture::new();
    let service = fixture.open();
    let pointer = fixture.root.join("program/.savestate_portable.json");
    let app_data = fixture.root.join("appdata");

    let report = service.set_portable(true, &pointer, &app_data).expect("on");
    let portable = fixture.backups().join(".savestate");
    assert_eq!(report.to, portable.display().to_string());
    assert!(portable.join("game_save_profiles.json").is_file());
    assert_eq!(
        fixture.read("backups/.savestate/settings.json")["portable_config_only"],
        true
    );
    // 3.x writes the backup folder as a JSON string.
    let written: Value =
        serde_json::from_slice(&fs::read(&pointer).expect("pointer")).expect("json");
    assert_eq!(written, json!(fixture.backups()));
    assert_eq!(
        service
            .set_portable(true, &pointer, &app_data)
            .expect_err("again")
            .code(),
        "configAlreadyThere"
    );

    // Started again from the portable folder, then back.
    let service = AppService::open(ServiceConfig {
        config_dir: Some(portable.clone()),
        sandbox_root: Some(fixture.root.clone()),
    })
    .expect("open");
    let report = service
        .set_portable(false, &pointer, &app_data)
        .expect("off");
    assert_eq!(report.to, app_data.display().to_string());
    assert!(!pointer.exists(), "the pointer is deleted");
    assert!(app_data.join("game_save_profiles.json").is_file());
    assert_eq!(
        fixture.read("appdata/settings.json")["portable_config_only"],
        false
    );
    assert_eq!(
        fixture.read("backups/.savestate/settings.json")["portable_config_only"],
        false,
        "the mirror is never taken for the configuration again"
    );
}

#[test]
fn differs_from_3x_portable_mode_moves_the_notes_and_keeps_what_it_replaces() {
    // 3.x left the notes behind and overwrote a file already there.
    let fixture = Fixture::new();
    fixture.write(
        "backups/.savestate/profile_notes.json",
        &json!({"Old": "x"}),
    );
    let service = fixture.open();
    let report = service
        .set_portable(
            true,
            &fixture.root.join("program/.savestate_portable.json"),
            &fixture.root.join("appdata"),
        )
        .expect("on");
    assert_eq!(
        fixture.read("backups/.savestate/profile_notes.json"),
        json!({"Alpha": "boss next"})
    );
    assert!(
        report
            .kept
            .iter()
            .any(|kept| kept.contains("profile_notes.json.bak-")),
        "{report:?}"
    );
}

#[test]
fn the_pointer_stays_inside_the_sandbox() {
    let fixture = Fixture::new();
    let outside = tempfile::tempdir().expect("temp dir");
    let pointer = outside.path().join(".savestate_portable.json");
    let service = fixture.open();
    let error = service
        .set_portable(true, &pointer, &fixture.root.join("appdata"))
        .expect_err("outside");
    assert_eq!(error.code(), "outsideSandbox");
    assert!(!pointer.exists());
    assert!(!fixture.backups().join(".savestate/settings.json").exists());
}

/// A fake Steam store: answers from `answers` by app id, in order of the
/// questions; `429` answers "too many questions".
fn fake_store(answers: Vec<(u16, Value)>) -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let url = format!(
        "http://{}/api/appdetails",
        listener.local_addr().expect("addr")
    );
    let asked = Arc::new(Mutex::new(Vec::new()));
    let seen = asked.clone();
    thread::spawn(move || {
        for (status, body) in answers {
            let Ok((mut stream, _)) = listener.accept() else {
                return;
            };
            let mut request = [0u8; 4096];
            let read = stream.read(&mut request).unwrap_or(0);
            let line = String::from_utf8_lossy(&request[..read])
                .lines()
                .next()
                .unwrap_or_default()
                .to_owned();
            seen.lock().expect("lock").push(line);
            let body = body.to_string();
            let reply = format!(
                "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(reply.as_bytes());
        }
    });
    (url, asked)
}

#[test]
fn steam_cloud_asks_only_what_the_cache_does_not_know() {
    let fixture = Fixture::new();
    fixture.write(
        "config/steam_cloud_cache.json",
        &json!({"70": {"has_cloud_saves": false, "source": "store_api", "checked_at": "x"}}),
    );
    let (url, asked) = fake_store(vec![(
        200,
        json!({"220": {"success": true, "data": {"categories": [{"id": 23}]}}}),
    )]);
    let service = fixture.open();
    let ids = ["70".to_owned(), "220".to_owned()];

    // Without a store only the cache is read.
    let rows = service
        .steam_cloud(&ids, None, false, &STAY, &mut |_| {})
        .expect("cache");
    assert_eq!(rows[0].cloud, Some(false));
    assert_eq!(rows[1].cloud, None);

    let rows = service
        .steam_cloud(&ids, Some(&SteamStore::at(&url)), false, &STAY, &mut |_| {})
        .expect("ask");
    assert_eq!((rows[0].cloud, rows[0].asked), (Some(false), false));
    assert_eq!((rows[1].cloud, rows[1].asked), (Some(true), true));
    let asked = asked.lock().expect("lock").clone();
    assert_eq!(asked.len(), 1);
    assert!(asked[0].contains("appids=220"), "{asked:?}");
    let cache = fixture.read("config/steam_cloud_cache.json");
    assert_eq!(cache["220"]["has_cloud_saves"], true);
    assert_eq!(cache["70"]["has_cloud_saves"], false);
}

#[test]
fn too_many_questions_stop_the_asking() {
    let fixture = Fixture::new();
    let (url, asked) = fake_store(vec![
        (
            200,
            json!({"1": {"success": true, "data": {"categories": []}}}),
        ),
        (429, json!({})),
        (
            200,
            json!({"3": {"success": true, "data": {"categories": []}}}),
        ),
    ]);
    let service = fixture.open();
    let ids = ["1".to_owned(), "2".to_owned(), "3".to_owned()];
    let rows = service
        .steam_cloud(&ids, Some(&SteamStore::at(&url)), true, &STAY, &mut |_| {})
        .expect("ask");
    assert_eq!(rows[0].cloud, Some(false));
    assert_eq!((rows[1].cloud, rows[1].asked), (None, false));
    assert_eq!((rows[2].cloud, rows[2].asked), (None, false));
    assert_eq!(asked.lock().expect("lock").len(), 2);
}

/// A Minecraft `level.dat`: gzip NBT with `Data.LevelName`.
fn level_dat(name: &str) -> Vec<u8> {
    let mut nbt = vec![10, 0, 0]; // root compound, empty name
    nbt.extend([10, 0, 4]);
    nbt.extend(b"Data");
    nbt.extend([8, 0, 9]);
    nbt.extend(b"LevelName");
    let length = u16::try_from(name.len()).expect("short name");
    nbt.extend(length.to_be_bytes());
    nbt.extend(name.as_bytes());
    nbt.extend([0, 0]); // end of Data, end of root
    let mut packed = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    packed.write_all(&nbt).expect("gzip");
    packed.finish().expect("gzip")
}

fn world(saves: &Path, folder: &str, name: &str) {
    fs::create_dir_all(saves.join(folder)).expect("mkdir");
    fs::write(saves.join(folder).join("level.dat"), level_dat(name)).expect("level.dat");
}

#[test]
fn minecraft_worlds_of_the_launcher_and_of_prism() {
    let dir = tempfile::tempdir().expect("temp dir");
    let home = dir.path().join("home");
    let appdata = dir.path().join("appdata");
    let (vanilla, prism) = if cfg!(windows) {
        (appdata.join(".minecraft"), appdata.join("PrismLauncher"))
    } else {
        (
            home.join(".minecraft"),
            home.join(".local/share/PrismLauncher"),
        )
    };
    world(&vanilla.join("saves"), "New World", "Zeta Base");
    world(&vanilla.join("saves"), "w2", "alpha camp");
    let instance = prism.join("instances/1.21");
    fs::create_dir_all(&instance).expect("mkdir");
    fs::write(instance.join("instance.cfg"), "[General]\nname=Modded\n").expect("cfg");
    world(&instance.join("minecraft/saves"), "Mods", "Mod World");

    let environ = Environ::from_pairs([
        ("HOME", home.to_str().expect("utf-8")),
        ("APPDATA", appdata.to_str().expect("utf-8")),
    ]);
    let sources = minecraft_worlds_with(&environ);
    assert_eq!(sources.len(), 2, "{sources:?}");
    assert_eq!(sources[0].launcher, "vanilla");
    let worlds: Vec<&str> = sources[0]
        .worlds
        .iter()
        .map(|world| world.world_name.as_str())
        .collect();
    assert_eq!(worlds, ["alpha camp", "Zeta Base"], "sorted, any case");
    assert_eq!(sources[1].launcher, "prism");
    assert_eq!(sources[1].label, "Prism: Modded");
    assert_eq!(sources[1].worlds[0].world_name, "Mod World");
}
