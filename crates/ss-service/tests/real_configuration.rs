//! SaveState on the configuration of a user, without a sandbox: a pretended
//! computer in a temporary folder, with files as 3.x writes them. Only the
//! folders of [`Computer`] are used: the passwords go to a store in memory,
//! and the real processes and registry are not looked at.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::{Value, json};
use ss_cloud::{MemorySecretStore, SecretStore};
use ss_service::{
    AppService, BackupChoices, Env, NoEvents, RestoreRequest, SANDBOX_OLD_SAVESTATE_FILE_NAME,
    ServiceError, StartupQuestion,
};

const PASSWORD: &str = "clear-password-of-3x";

struct Computer {
    _dir: tempfile::TempDir,
    root: PathBuf,
    /// SaveState 3 is open.
    old_open: Arc<AtomicBool>,
}

impl Computer {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("temp dir");
        // Resolved: on Windows the temporary folder may have a short name.
        let real = fs::canonicalize(dir.path()).expect("real path");
        let real = real.display().to_string();
        let root = PathBuf::from(real.trim_start_matches(r"\\?\"));
        fs::create_dir_all(root.join("app")).expect("mkdir");
        Self {
            _dir: dir,
            root,
            old_open: Arc::default(),
        }
    }

    /// A 3.x with two profiles, one in a group, and everything else.
    fn with_3x() -> Self {
        let computer = Self::new();
        computer.write_3x("appdata/SaveState", false);
        computer
    }

    fn write_3x(&self, config: &str, portable: bool) {
        for game in ["Alpha", "Beta"] {
            self.write(&format!("saves/{game}/slot1.sav"), &format!("{game} v1"));
        }
        fs::create_dir_all(self.path("backups")).expect("mkdir");
        let profile = |game: &str| json!({"paths": [self.path("saves").join(game)], "backup_folder_name": game});
        let mut beta = profile("Beta");
        beta["member_of_group"] = json!("Pack");
        let files: [(&str, Value); 6] = [
            (
                "settings.json",
                json!({"backup_base_dir": self.path("backups"), "max_backups": 3,
                       "portable_config_only": portable, "check_free_space_enabled": false,
                       "a_key_of_3x": "kept"}),
            ),
            (
                "game_save_profiles.json",
                json!({"__metadata__": {"version": 1, "saved_at": "2026-12-01T10:00:00"},
                       "profiles": {"Pack": {"type": "group", "profiles": ["Beta"]},
                                    "Alpha": profile("Alpha"), "Beta": beta}}),
            ),
            ("favorites_status.json", json!({"Alpha": false})),
            ("profile_notes.json", json!({"Alpha": "old note"})),
            ("locked_backups.json", json!({"locked": {}})),
            (
                "cloud_settings.json",
                json!({"active_provider": "ftp", "ftp_enabled": true, "ftp_host": "nas.local",
                       "ftp_port": 21, "ftp_username": "player", "ftp_password": PASSWORD}),
            ),
        ];
        for (name, value) in files {
            // 3.x writes with an indentation of 4: not the bytes of 4.0.
            let mut text = Vec::new();
            let format = serde_json::ser::PrettyFormatter::with_indent(b"    ");
            let mut writer = serde_json::Serializer::with_formatter(&mut text, format);
            serde::Serialize::serialize(&value, &mut writer).expect("json");
            self.write(
                &format!("{config}/{name}"),
                &String::from_utf8(text).expect("text"),
            );
        }
    }

    fn path(&self, relative: &str) -> PathBuf {
        self.root.join(relative)
    }

    fn write(&self, relative: &str, text: &str) {
        let path = self.path(relative);
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        fs::write(path, text).expect("write");
    }

    fn config(&self) -> PathBuf {
        self.path("appdata/SaveState")
    }

    fn env(&self) -> Env {
        Env {
            config_dir_arg: None,
            exe_dir: Some(self.path("app")),
            appimage: None,
            app_data_dir: Some(self.config()),
            default_backup_dir: self.path("default-backups"),
        }
    }

    /// As a release build: no sandbox.
    fn open(&self) -> AppService {
        let old_open = Arc::clone(&self.old_open);
        AppService::open_in(self.env(), None)
            .expect("open")
            .with_secret_store(Arc::new(MemorySecretStore::new()) as Arc<dyn SecretStore>)
            .with_old_savestate(move || old_open.load(Ordering::SeqCst))
    }
}

fn question(service: &AppService) -> Option<StartupQuestion> {
    service.startup(false).question
}

/// The files of `dir` (not of its folders) with their content.
fn files(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    fs::read_dir(dir)
        .expect("folder")
        .map(|entry| entry.expect("entry"))
        .filter(|entry| entry.path().is_file())
        .map(|entry| {
            (
                entry.file_name().to_string_lossy().into_owned(),
                fs::read(entry.path()).expect("read"),
            )
        })
        .collect()
}

/// The copies in `backup-v3/`, without the marks next to them.
fn copies(config: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = fs::read_dir(config.join("backup-v3"))
        .map_or_default(|entries| entries.map(|entry| entry.expect("entry").path()).collect());
    found.retain(|path| path.is_dir());
    found
}

fn id(service: &AppService, name: &str) -> String {
    service
        .profiles()
        .into_iter()
        .flat_map(|row| {
            let members = row.members.into_iter().map(|one| (one.name, one.id));
            std::iter::once((row.name, row.id)).chain(members)
        })
        .find_map(|(found, id)| (found == name).then_some(id))
        .expect("profile")
}

#[test]
fn the_first_start_copies_first_and_says_where_once() {
    let computer = Computer::with_3x();
    let before = files(&computer.config());
    let service = computer.open();
    let Some(StartupQuestion::From3x {
        copy: Some(copy),
        running: false,
    }) = question(&service)
    else {
        panic!("the copy must be told")
    };
    assert_eq!(files(Path::new(&copy)), before);
    let now = files(&computer.config());
    for (name, bytes) in &before {
        assert_eq!(&now[name], bytes, "{name} is still the one of 3.x");
    }
    assert!(Path::new(&copy).starts_with(computer.config()));

    // Not read yet: it is told again.
    assert!(question(&computer.open()).is_some());
    service.from_3x_seen();
    assert_eq!(question(&service), None);
    assert_eq!(question(&computer.open()), None);
    assert_eq!(copies(&computer.config()), [PathBuf::from(copy)]);
}

#[test]
fn everything_4_0_changes_goes_back_to_3x_byte_for_byte() {
    let computer = Computer::with_3x();
    let config = computer.config();
    let before = files(&config);
    let service = computer.open();
    let _ = question(&service);
    service.from_3x_seen();

    // Opening the cloud settings takes the password out of the file.
    service.cloud_status().expect("cloud");
    let alpha = id(&service, "Alpha");
    service.set_favorite(&alpha, true).expect("favorite");
    service.set_note(&alpha, "new note").expect("note");
    service.set_language("it").expect("settings");
    service
        .backup(
            std::slice::from_ref(&alpha),
            false,
            BackupChoices::default(),
            &NoEvents,
        )
        .expect("backup");
    let backup = service.backups(&alpha).expect("backups").remove(0);
    service
        .set_lock(&alpha, Some(Path::new(&backup.path)))
        .expect("lock");
    service
        .delete_profile(&id(&service, "Beta"))
        .expect("delete");
    let changed = files(&config);
    for (name, bytes) in &before {
        assert_ne!(&changed[name], bytes, "{name} was changed by 4.0");
    }
    let cloud = String::from_utf8_lossy(&changed["cloud_settings.json"]).into_owned();
    assert!(!cloud.contains(PASSWORD));
    // The other files 4.0 leaves there: 3.x does not know them.
    let mut new: Vec<&str> = changed.keys().map(String::as_str).collect();
    new.retain(|name| !before.contains_key(*name));
    assert_eq!(new, ["config.lock"]);
    drop(service);

    // What the instructions say: the files of the copy over the new ones.
    let all = copies(&config);
    assert_eq!(all.len(), 1, "one copy, whatever was changed: {all:?}");
    for (name, bytes) in files(&all[0]) {
        fs::write(config.join(name), bytes).expect("put back");
    }
    let mut after = files(&config);
    after.remove("config.lock");
    assert_eq!(after, before);
}

#[test]
fn one_game_is_backed_up_and_restored() {
    let computer = Computer::with_3x();
    let service = computer.open();
    let _ = question(&service);
    let alpha = id(&service, "Alpha");
    service
        .backup(
            std::slice::from_ref(&alpha),
            false,
            BackupChoices::default(),
            &NoEvents,
        )
        .expect("backup");
    computer.write("saves/Alpha/slot1.sav", "lost");
    let request = RestoreRequest::Latest {
        profiles: vec![alpha],
    };
    service.restore(&request, &NoEvents).expect("restore");
    let read = |name: &str| fs::read_to_string(computer.path(name)).expect("read");
    assert_eq!(read("saves/Alpha/slot1.sav"), "Alpha v1");
    assert_eq!(read("saves/Beta/slot1.sav"), "Beta v1");
}

#[test]
fn without_the_copy_nothing_is_written() {
    let computer = Computer::with_3x();
    let config = computer.config();
    // A file where the folder goes: as a full disk, the copy fails.
    computer.write("appdata/SaveState/backup-v3", "not a folder");
    let before = files(&config);
    let service = computer.open();
    let Some(StartupQuestion::SafetyCopyFailed { folder, detail }) = question(&service) else {
        panic!("the failure must be told")
    };
    assert_eq!(Path::new(&folder), config);
    assert!(!detail.contains(PASSWORD) && !detail.is_empty());

    let alpha = id(&service, "Alpha");
    let refused = |result: Result<(), ServiceError>| {
        let error = result.expect_err("refused");
        assert!(matches!(error, ServiceError::Store(_)), "{error}");
    };
    refused(service.set_favorite(&alpha, true));
    refused(service.set_note(&alpha, "new note"));
    refused(service.set_language("it"));
    refused(service.set_theme("light", None));
    refused(service.cloud_status().map(drop));
    refused(service.delete_profile(&alpha).map(drop));
    let mut after = files(&config);
    after.remove("config.lock");
    assert_eq!(after, before);

    // "Retry", once there is room.
    fs::remove_file(config.join("backup-v3")).expect("remove");
    service.read_again().expect("retry");
    assert!(matches!(
        question(&service),
        Some(StartupQuestion::From3x { copy: Some(_), .. })
    ));
}

#[test]
fn savestate_3_that_is_open_is_told_at_every_start() {
    let computer = Computer::with_3x();
    let service = computer.open();
    computer.old_open.store(true, Ordering::SeqCst);
    assert!(matches!(
        question(&service),
        Some(StartupQuestion::From3x {
            copy: Some(_),
            running: true
        })
    ));
    // "Continue Anyway" is for this run.
    service.from_3x_seen();
    assert_eq!(question(&service), None);
    let next = computer.open();
    assert_eq!(
        question(&next),
        Some(StartupQuestion::From3x {
            copy: None,
            running: true
        })
    );
    // Closed while the message is open: nothing is left to say.
    computer.old_open.store(false, Ordering::SeqCst);
    assert_eq!(question(&next), None);
}

#[test]
fn a_sandbox_never_looks_for_the_real_savestate_3() {
    let computer = Computer::with_3x();
    computer.old_open.store(true, Ordering::SeqCst);
    let old_open = Arc::clone(&computer.old_open);
    let service = AppService::open_in(computer.env(), Some(&computer.root))
        .expect("open")
        .with_old_savestate(move || old_open.load(Ordering::SeqCst));
    let running = || match question(&service) {
        Some(StartupQuestion::From3x { running, .. }) => running,
        other => panic!("{other:?}"),
    };
    assert!(!running());
    computer.write(SANDBOX_OLD_SAVESTATE_FILE_NAME, "");
    assert!(running());
}

#[test]
fn a_portable_3x_has_its_copy_in_its_own_folder() {
    let computer = Computer::new();
    computer.write_3x("backups/.savestate", true);
    computer.write(
        "app/.savestate_portable.json",
        &json!(computer.path("backups")).to_string(),
    );
    let config = computer.path("backups/.savestate");
    let before = files(&config);
    let service = computer.open();
    let Some(StartupQuestion::From3x {
        copy: Some(copy), ..
    }) = question(&service)
    else {
        panic!("the copy must be told")
    };
    assert!(Path::new(&copy).starts_with(&config));
    assert_eq!(files(Path::new(&copy)), before);
    assert!(!computer.config().exists(), "nothing per user");
}

#[test]
fn a_mirror_of_3x_is_copied_before_it_is_taken() {
    let computer = Computer::with_3x();
    // The mirror is all that is left of 3.x.
    fs::rename(computer.config(), computer.path("backups/.savestate")).expect("move");
    let mirror = files(&computer.path("backups/.savestate"));
    let service = computer.open();
    assert_eq!(question(&service), Some(StartupQuestion::FirstLaunch));
    let setup = serde_json::from_value(json!({
        "settings": {
            "backupBaseDir": computer.path("backups"), "createDir": false, "maxBackups": 5,
            "maxSourceSizeMb": 500, "compression": "maximum", "checkFreeSpace": true,
            "shortenPaths": true, "showProfileIcons": true, "checkUpdates": false,
            "minimizeToTray": false
        },
        "language": null, "portable": false, "restore": true
    }))
    .expect("setup");
    service.first_setup(&setup).expect("restore");
    let all = copies(&computer.config());
    assert_eq!(all.len(), 1, "{all:?}");
    assert_eq!(files(&all[0]), mirror);
    assert!(matches!(
        question(&service),
        Some(StartupQuestion::From3x { copy: Some(_), .. })
    ));
}

#[test]
fn a_new_user_hears_nothing_about_3x() {
    let computer = Computer::new();
    let service = computer.open();
    assert_eq!(question(&service), Some(StartupQuestion::FirstLaunch));
    service.use_defaults().expect("defaults");
    service.set_language("it").expect("settings");
    for _ in 0..2 {
        service
            .cloud_set_provider(ss_service::ProviderKind::Ftp)
            .expect("cloud");
    }
    assert_eq!(question(&service), None);
    assert!(!computer.config().join("backup-v3").exists());
}
