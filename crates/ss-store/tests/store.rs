//! `ConfigStore`: reading (missing, broken, too new, unreadable files),
//! saving (lock, `backup-v3/` copy, atomic write) and the `.savestate` mirror.
//! Everything happens inside a temporary root; every reported path is
//! checked to be inside it.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use common::{TestRoot, fixture, names_in, now, settings_3x, settings_with_backup_dir};
use ss_model::{
    FolderName, ModelError, Overrides, Profile, ProfileId, ProfileKind, ProfileSet, ProfilesFormat,
    SaveProfile, SaveSource,
};
use ss_store::{
    ConfigLocation, ConfigStore, FILES_3X, FOLDERS_3X, FileStatus, LocationKind, MirrorOutcome,
    PORTABLE_POINTER_FILE_NAME, Retry, StoreError,
};

const NO_PAUSE: Retry = Retry {
    attempts: 5,
    pause: Duration::ZERO,
};

fn open(root: &TestRoot) -> ConfigStore {
    let location = ConfigLocation::resolve(&root.env()).expect("resolve");
    ConfigStore::open(location, &root.default_backups()).with_retry(NO_PAUSE)
}

/// Backup folder named in the test settings.
fn backups(root: &TestRoot) -> PathBuf {
    root.path().join("backups")
}

fn mirror(root: &TestRoot) -> PathBuf {
    backups(root).join(".savestate")
}

/// `AppData` with 3.x `settings.json` (backup folder inside the root) and,
/// if given, a profile fixture.
fn app_data_3x(root: &TestRoot, profiles_fixture: Option<&str>) {
    root.write(
        root.app_data().join("settings.json"),
        &settings_with_backup_dir("settings-full.json", &backups(root)),
    );
    if let Some(name) = profiles_fixture {
        root.write(
            root.app_data().join("game_save_profiles.json"),
            &fixture(name),
        );
    }
}

fn saves_profile(name: &str, path: &Path) -> Profile {
    Profile {
        id: ProfileId::random(),
        name: name.to_owned(),
        kind: ProfileKind::Saves(SaveProfile {
            backup_folder: FolderName::from_profile_name(name),
            source: SaveSource::Files {
                paths: vec![path.to_path_buf()],
            },
            overrides: Overrides::default(),
            auto_backup: None,
        }),
        extra: serde_json::Map::new(),
    }
}

fn add(root: &TestRoot, name: &str) -> impl FnOnce(&mut ProfileSet) {
    let profile = saves_profile(name, &root.path().join("saves").join(name));
    move |set: &mut ProfileSet| set.profiles.push(profile)
}

fn read(path: &Path) -> Vec<u8> {
    fs::read(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

fn corrupt_copies(dir: &Path, file_name: &str) -> Vec<String> {
    let prefix = format!("{file_name}.corrupt-");
    names_in(dir)
        .into_iter()
        .filter(|name| name.starts_with(&prefix))
        .collect()
}

// --- Reading -------------------------------------------------------------

#[test]
fn opening_3x_files_changes_nothing_on_disk() {
    let root = TestRoot::new();
    app_data_3x(&root, Some("profiles-basic.json"));
    let before = names_in(&root.app_data());

    let store = open(&root);

    assert_eq!(store.settings_status(), &FileStatus::Read);
    assert_eq!(store.profiles_status(), &FileStatus::Read);
    assert_eq!(store.profiles_format(), Some(ProfilesFormat::V1));
    assert!(store.profiles().find_by_name("Lantern Keep").is_some());
    assert_eq!(store.settings().max_backups, 5);
    assert!(!store.is_first_launch());
    assert_eq!(names_in(&root.app_data()), before);
    assert!(!mirror(&root).exists());
}

#[test]
fn first_launch_is_a_missing_settings_file_in_app_data() {
    let root = TestRoot::new();

    let store = open(&root);

    assert_eq!(store.settings_status(), &FileStatus::Missing);
    assert_eq!(store.profiles_status(), &FileStatus::Missing);
    assert!(store.is_first_launch());
    assert_eq!(store.settings().backup_base_dir, root.default_backups());
    // Opening creates nothing, not even the folder.
    assert!(!root.app_data().exists());
}

#[test]
fn differs_from_3x_broken_settings_are_not_a_first_launch() {
    // Bug 11: 3.x treats a broken settings.json as a first launch, shows the
    // first-run dialog and overwrites the file. 4.0 keeps a copy, uses the
    // defaults for this run and says the file was broken.
    let root = TestRoot::new();
    let path = root.write(
        root.app_data().join("settings.json"),
        &fixture("settings-corrupt.json"),
    );

    let store = open(&root);

    let FileStatus::Corrupt {
        copy: Some(copy), ..
    } = store.settings_status()
    else {
        panic!("{:?}", store.settings_status());
    };
    assert!(!store.is_first_launch());
    assert_eq!(read(copy), read(&path));
    assert_eq!(store.settings().backup_base_dir, root.default_backups());
}

#[test]
fn a_broken_file_is_copied_aside_once() {
    let root = TestRoot::new();
    root.write(
        root.app_data().join("game_save_profiles.json"),
        &fixture("profiles-corrupt.json"),
    );

    let first = open(&root);
    let _second = open(&root);

    assert!(matches!(
        first.profiles_status(),
        FileStatus::Corrupt { copy: Some(_), .. }
    ));
    assert_eq!(first.profiles(), &ProfileSet::default());
    assert_eq!(
        corrupt_copies(&root.app_data(), "game_save_profiles.json").len(),
        1
    );
}

#[test]
fn differs_from_3x_a_byte_order_mark_is_accepted() {
    // A file saved by an old Notepad starts with a byte order mark; 3.x
    // cannot parse it and treats the file as broken.
    let root = TestRoot::new();
    let text = format!("\u{feff}{}", settings_3x(&backups(&root), false));
    root.write(root.app_data().join("settings.json"), &text);

    let store = open(&root);

    assert_eq!(store.settings_status(), &FileStatus::Read);
    assert_eq!(store.settings().backup_base_dir, backups(&root));
}

#[test]
fn a_file_of_a_newer_savestate_is_never_overwritten() {
    let root = TestRoot::new();
    let text = r#"{"__metadata__": {"version": 3}, "profiles": {}}"#;
    let path = root.write(root.app_data().join("game_save_profiles.json"), text);

    let mut store = open(&root);
    assert_eq!(store.profiles_status(), &FileStatus::TooNew { version: 3 });

    let error = store
        .update_profiles(&now(), add(&root, "New"))
        .expect_err("refused");
    assert!(matches!(error, StoreError::NotWritable { .. }), "{error}");
    assert_eq!(read(&path), text.as_bytes());
}

#[test]
fn a_file_that_cannot_be_read_is_never_overwritten() {
    // A folder named settings.json cannot be read as a file on any system.
    let root = TestRoot::new();
    fs::create_dir_all(root.app_data().join("settings.json")).expect("folder");

    let mut store = open(&root);
    assert!(matches!(
        store.settings_status(),
        FileStatus::Unreadable { .. }
    ));
    assert!(!store.is_first_launch());

    let error = store.update_settings(&now(), |_| {}).expect_err("refused");
    assert!(matches!(error, StoreError::NotWritable { .. }), "{error}");
    assert!(root.app_data().join("settings.json").is_dir());
}

#[test]
fn differs_from_3x_portable_settings_missing_is_not_a_first_launch() {
    // The pointer is there but the backup drive is not (yet): 3.x waits 15 s
    // and then starts the first-run setup; 4.0 never calls this a first launch.
    let root = TestRoot::new();
    let backup_root = root.path().join("usb");
    let pointer = serde_json::to_string(&backup_root.to_string_lossy()).expect("JSON");
    root.write(root.exe_dir().join(PORTABLE_POINTER_FILE_NAME), &pointer);

    let store = open(&root);

    assert!(matches!(
        store.location().kind,
        LocationKind::Portable { .. }
    ));
    assert_eq!(store.settings_status(), &FileStatus::Missing);
    assert!(!store.is_first_launch());
    // Without settings, the backup folder is the one named by the pointer.
    assert_eq!(store.settings().backup_base_dir, backup_root);
}

#[test]
fn differs_from_3x_the_fallback_folder_is_only_read() {
    let root = TestRoot::new();
    let legacy = root.default_backups().join(".savestate");
    root.write(
        legacy.join("settings.json"),
        &settings_3x(&root.default_backups(), true),
    );
    root.write(
        legacy.join("game_save_profiles.json"),
        &fixture("profiles-corrupt.json"),
    );

    let mut store = open(&root);

    assert_eq!(store.location().kind, LocationKind::LegacyPortable);
    assert_eq!(store.settings_status(), &FileStatus::Read);
    // Read-only: not even the copy of the broken file is written.
    assert!(matches!(
        store.profiles_status(),
        FileStatus::Corrupt { copy: None, .. }
    ));
    assert_eq!(
        corrupt_copies(&legacy, "game_save_profiles.json"),
        Vec::<String>::new()
    );
    let error = store
        .update_profiles(&now(), add(&root, "New"))
        .expect_err("read-only");
    assert!(matches!(error, StoreError::ReadOnlyLocation(_)), "{error}");
    assert_eq!(
        names_in(&legacy),
        ["game_save_profiles.json", "settings.json"]
    );
}

#[test]
fn leftover_temporary_files_are_ignored() {
    let root = TestRoot::new();
    app_data_3x(&root, Some("profiles-basic.json"));
    root.write(
        root.app_data().join("game_save_profiles.json.1a2b3c4d.tmp"),
        "{ half written",
    );

    let store = open(&root);

    assert_eq!(store.profiles_status(), &FileStatus::Read);
}

// --- Saving --------------------------------------------------------------

#[test]
fn the_first_change_copies_the_3x_files_into_backup_v3() {
    let root = TestRoot::new();
    app_data_3x(&root, Some("profiles-basic.json"));
    root.write(
        root.app_data().join("favorites_status.json"),
        r#"{"Lantern Keep": true}"#,
    );
    root.write(
        root.app_data().join("cloud_settings.json"),
        r#"{"ftp_password": "secret"}"#,
    );
    let originals: Vec<(String, Vec<u8>)> = names_in(&root.app_data())
        .into_iter()
        .map(|name| {
            let bytes = read(&root.app_data().join(&name));
            (name, bytes)
        })
        .collect();

    let mut store = open(&root);
    let report = store
        .update_profiles(&now(), add(&root, "New Game"))
        .expect("save");
    root.assert_report_inside(&report);

    let copy = root.app_data().join("backup-v3").join("20261212_170550");
    assert_eq!(report.backup_v3.as_deref(), Some(copy.as_path()));
    for (name, bytes) in &originals {
        assert_eq!(&read(&copy.join(name)), bytes, "{name}");
    }
    assert_eq!(names_in(&copy).len(), originals.len());

    // The profile file is 4.0 now: the next change makes no new copy.
    let report = store
        .update_profiles(&now(), add(&root, "Second"))
        .expect("save");
    assert_eq!(report.backup_v3, None);
    // settings.json is still the 3.x one, and it is in that copy.
    for max_backups in [4, 6] {
        let report = store
            .update_settings(&now(), |settings| settings.max_backups = max_backups)
            .expect("save");
        assert_eq!(report.backup_v3, None);
    }
    assert_eq!(names_in(&root.app_data().join("backup-v3")).len(), 1);
}

/// Everything 3.x keeps in its folder, as it writes it.
fn whole_3x(root: &TestRoot) {
    app_data_3x(root, Some("profiles-groups.json"));
    for (name, text) in [
        ("favorites_status.json", r#"{"Moss Rally": true}"#),
        ("cloud_settings.json", r#"{"ftp_password": "secret"}"#),
        (
            "locked_backups.json",
            r#"{"Moss Rally": "Backup_Moss Rally_1.zip"}"#,
        ),
        ("profile_notes.json", "{\r\n  \"Moss Rally\": \"note\"\r\n}"),
        ("backup_notes.json", "{}"),
        ("steam_cloud_cache.json", "{}"),
        ("custom_icons/rally.png", "not really a picture"),
        ("google_drive_token.pickle", "login"),
        ("logs/savestate.log", "a line"),
    ] {
        root.write(root.app_data().join(name), text);
    }
}

fn copies(root: &TestRoot) -> Vec<String> {
    names_in(&root.app_data().join("backup-v3"))
}

#[test]
fn the_safety_copy_has_everything_of_3x_and_is_made_once() {
    let root = TestRoot::new();
    whole_3x(&root);
    let store = open(&root);

    let copy = store.safety_copy(&now()).expect("copy").expect("3.x");
    assert!(copy.made);
    assert!(!copy.is_told());
    let mut expected: Vec<&str> = FILES_3X.iter().chain(FOLDERS_3X).copied().collect();
    expected.sort_unstable();
    assert_eq!(names_in(&copy.folder), expected);
    for name in FILES_3X.iter().chain(&["custom_icons/rally.png"]) {
        assert_eq!(
            read(&copy.folder.join(name)),
            read(&root.app_data().join(name)),
            "{name}"
        );
    }

    copy.mark_told().expect("mark");
    let later = "2026-12-13T09:00:00+01:00[+01:00]".parse().expect("time");
    let again = open(&root).safety_copy(&later).expect("look").expect("3.x");
    assert!(!again.made && again.is_told());
    assert_eq!(again.folder, copy.folder);
    assert_eq!(copies(&root), ["20261212_170550", "20261212_170550.told"]);
}

#[test]
fn using_3x_again_makes_a_new_copy_and_keeps_the_first() {
    let root = TestRoot::new();
    whole_3x(&root);
    let mut store = open(&root);
    let first = store.safety_copy(&now()).expect("copy").expect("3.x");
    first.mark_told().expect("mark");
    let settings = read(&first.folder.join("settings.json"));
    store
        .update_profiles(&now(), add(&root, "New"))
        .expect("save");
    store
        .update_settings(&now(), |settings| settings.max_backups = 9)
        .expect("save");
    let cloud = root.app_data().join("cloud_settings.json");
    root.write(cloud, r#"{"active_provider": "ftp"}"#);
    assert_eq!(store.safety_copy(&now()).expect("look"), None, "all is 4.0");
    let last = store.last_safety_copy().expect("still known");
    assert_eq!(last.folder, first.folder);
    assert!(last.is_told());

    app_data_3x(&root, Some("profiles-basic.json"));
    let second = open(&root).safety_copy(&now()).expect("copy").expect("3.x");
    assert!(second.made && !second.is_told());
    assert_ne!(second.folder, first.folder);
    assert_eq!(read(&first.folder.join("settings.json")), settings);
}

#[test]
fn the_passwords_that_4_0_takes_out_are_copied_first() {
    let root = TestRoot::new();
    whole_3x(&root);
    let mut store = open(&root);
    store
        .update_profiles(&now(), add(&root, "New"))
        .expect("save");
    store.update_settings(&now(), |_| {}).expect("save");
    // 3.x wrote it once more, with another password.
    let cloud = root.app_data().join("cloud_settings.json");
    root.write(&cloud, r#"{"webdav_password": "other"}"#);
    let copy = store.safety_copy(&now()).expect("copy").expect("3.x");
    assert!(copy.made);
    assert_eq!(read(&copy.folder.join("cloud_settings.json")), read(&cloud));
    // As 4.0 writes it: nothing to copy.
    root.write(&cloud, r#"{"active_provider": "ftp"}"#);
    assert_eq!(store.safety_copy(&now()).expect("look"), None);
}

#[test]
fn an_interrupted_copy_does_not_count() {
    let root = TestRoot::new();
    whole_3x(&root);
    for name in ["settings.json", "game_save_profiles.json"] {
        let bytes = read(&root.app_data().join(name));
        let partial = root.app_data().join("backup-v3/20261212_170550.partial");
        root.write(partial.join(name), &String::from_utf8(bytes).expect("text"));
    }
    let store = open(&root);
    assert_eq!(store.last_safety_copy(), None);
    let copy = store.safety_copy(&now()).expect("copy").expect("3.x");
    assert!(copy.made);
    assert!(copy.folder.join("cloud_settings.json").is_file());
}

#[test]
fn broken_3x_files_are_copied_as_they_are() {
    let root = TestRoot::new();
    root.write(root.app_data().join("settings.json"), "{ half");
    root.write(root.app_data().join("game_save_profiles.json"), "");
    let copy = open(&root).safety_copy(&now()).expect("copy").expect("3.x");
    assert_eq!(read(&copy.folder.join("settings.json")), b"{ half");
    assert_eq!(read(&copy.folder.join("game_save_profiles.json")), b"");
}

/// Going back to 3.x: the files of the copy over those of 4.0.
#[test]
fn the_copy_put_back_gives_the_3x_files_byte_for_byte() {
    let root = TestRoot::new();
    whole_3x(&root);
    let names = || FILES_3X.iter().chain(&["custom_icons/rally.png"]);
    let before: Vec<Vec<u8>> = names()
        .map(|name| read(&root.app_data().join(name)))
        .collect();
    let mut store = open(&root);
    let copy = store.safety_copy(&now()).expect("copy").expect("3.x");
    store
        .update_profiles(&now(), add(&root, "New"))
        .expect("save");
    store
        .update_settings(&now(), |settings| settings.max_backups = 9)
        .expect("save");
    for name in names() {
        let there = root.app_data().join(name);
        if !["settings.json", "game_save_profiles.json"].contains(name) {
            root.write(&there, "{}  changed by 4.0");
        }
        assert_ne!(read(&there), read(&copy.folder.join(name)), "{name}");
        fs::copy(copy.folder.join(name), &there).expect("put back");
    }
    let after: Vec<Vec<u8>> = names()
        .map(|name| read(&root.app_data().join(name)))
        .collect();
    assert_eq!(before, after);
}

#[test]
fn no_backup_v3_copy_on_a_fresh_install() {
    let root = TestRoot::new();
    let mut store = open(&root);

    let report = store
        .update_profiles(&now(), add(&root, "New"))
        .expect("save");

    assert_eq!(report.backup_v3, None);
    assert!(!root.app_data().join("backup-v3").exists());
}

#[test]
fn a_failed_backup_v3_copy_stops_the_save() {
    let root = TestRoot::new();
    app_data_3x(&root, Some("profiles-basic.json"));
    // A file where the folder should be: the copy cannot be made.
    root.write(root.app_data().join("backup-v3"), "not a folder");
    let before = read(&root.app_data().join("game_save_profiles.json"));

    let mut store = open(&root);
    let error = store
        .update_profiles(&now(), add(&root, "New"))
        .expect_err("must fail");

    assert!(matches!(error, StoreError::BackupV3 { .. }), "{error}");
    assert_eq!(
        read(&root.app_data().join("game_save_profiles.json")),
        before
    );
}

#[test]
fn saved_profiles_are_read_back_the_same() {
    let root = TestRoot::new();
    app_data_3x(&root, Some("profiles-groups.json"));

    let mut store = open(&root);
    store
        .update_profiles(&now(), add(&root, "New Game"))
        .expect("save");
    let saved = store.profiles().clone();

    let reopened = open(&root);
    assert_eq!(reopened.profiles_format(), Some(ProfilesFormat::V2));
    assert_eq!(reopened.profiles(), &saved);
    // Atomic writes leave no temporary files behind.
    assert_eq!(
        names_in(&root.app_data()),
        [
            "backup-v3",
            "config.lock",
            "game_save_profiles.json",
            "settings.json"
        ]
    );
}

#[test]
fn two_profiles_with_the_same_name_are_refused() {
    let root = TestRoot::new();
    app_data_3x(&root, Some("profiles-basic.json"));
    let path = root.app_data().join("game_save_profiles.json");
    let before = read(&path);

    let mut store = open(&root);
    let error = store
        .update_profiles(&now(), add(&root, "Lantern Keep"))
        .expect_err("duplicate");

    assert!(
        matches!(error, StoreError::Model(ModelError::DuplicateName(_))),
        "{error}"
    );
    assert_eq!(read(&path), before);
}

#[test]
fn a_change_starts_from_what_another_savestate_saved_meanwhile() {
    let root = TestRoot::new();
    let mut gui = open(&root);
    let mut cli = open(&root);

    cli.update_profiles(&now(), add(&root, "From CLI"))
        .expect("cli save");
    gui.update_profiles(&now(), add(&root, "From GUI"))
        .expect("gui save");

    let reopened = open(&root);
    assert!(reopened.profiles().find_by_name("From CLI").is_some());
    assert!(reopened.profiles().find_by_name("From GUI").is_some());
}

#[test]
fn two_writers_at_the_same_time_lose_nothing() {
    let root = TestRoot::new();
    let writers: Vec<_> = ["A", "B"]
        .into_iter()
        .map(|writer| {
            let location = ConfigLocation::resolve(&root.env()).expect("resolve");
            let default_backups = root.default_backups();
            let saves = root.path().join("saves");
            thread::spawn(move || {
                let mut store = ConfigStore::open(location, &default_backups).with_retry(NO_PAUSE);
                for n in 0..20 {
                    let profile = saves_profile(&format!("{writer}{n}"), &saves.join(writer));
                    store
                        .update_profiles(&now(), move |set| set.profiles.push(profile))
                        .expect("save");
                }
            })
        })
        .collect();
    for writer in writers {
        writer.join().expect("writer thread");
    }

    assert_eq!(open(&root).profiles().profiles.len(), 40);
}

// --- Mirror --------------------------------------------------------------

#[test]
fn the_mirror_gets_the_same_bytes_after_the_main_file() {
    let root = TestRoot::new();
    app_data_3x(&root, Some("profiles-basic.json"));
    let mut store = open(&root);

    let report = store
        .update_profiles(&now(), add(&root, "New"))
        .expect("save");
    root.assert_report_inside(&report);
    let main = root.app_data().join("game_save_profiles.json");
    assert!(
        matches!(&report.mirror, MirrorOutcome::Written { path, .. } if *path == mirror(&root).join("game_save_profiles.json"))
    );
    assert_eq!(
        read(&mirror(&root).join("game_save_profiles.json")),
        read(&main)
    );

    let report = store
        .update_settings(&now(), |settings| settings.max_backups = 7)
        .expect("save");
    root.assert_report_inside(&report);
    assert_eq!(
        read(&mirror(&root).join("settings.json")),
        read(&root.app_data().join("settings.json"))
    );
}

#[test]
fn mirror_snapshots_follow_mirror_rotation_keep() {
    let root = TestRoot::new();
    root.write(
        root.app_data().join("settings.json"),
        &serde_json::json!({
            "backup_base_dir": backups(&root),
            "mirror_rotation_keep": 2,
        })
        .to_string(),
    );
    for old in ["20261201_080000", "20261202_080000", "20261203_080000"] {
        root.write(
            mirror(&root).join(format!("game_save_profiles-{old}.json")),
            "{}",
        );
    }

    let mut store = open(&root);
    let report = store
        .update_profiles(&now(), add(&root, "New"))
        .expect("save");

    let snapshot = mirror(&root).join("game_save_profiles-20261212_170550.json");
    assert_eq!(
        report.mirror,
        MirrorOutcome::Written {
            path: mirror(&root).join("game_save_profiles.json"),
            snapshot: Some(snapshot.clone()),
        }
    );
    assert_eq!(
        read(&snapshot),
        read(&root.app_data().join("game_save_profiles.json"))
    );
    assert_eq!(
        names_in(&mirror(&root)),
        [
            "game_save_profiles-20261203_080000.json",
            "game_save_profiles-20261212_170550.json",
            "game_save_profiles.json",
        ]
    );
}

#[test]
fn portable_mode_has_no_separate_mirror() {
    let root = TestRoot::new();
    let backup_root = root.path().join("usb");
    let pointer = serde_json::to_string(&backup_root.to_string_lossy()).expect("JSON");
    root.write(root.exe_dir().join(PORTABLE_POINTER_FILE_NAME), &pointer);
    root.write(
        backup_root.join(".savestate").join("settings.json"),
        &settings_3x(&backup_root, true),
    );

    let mut store = open(&root);
    let report = store
        .update_profiles(&now(), add(&root, "New"))
        .expect("save");

    root.assert_report_inside(&report);
    assert_eq!(report.mirror, MirrorOutcome::SameFolder);
    assert!(!backup_root.join(".savestate").join(".savestate").exists());
}

#[test]
fn differs_from_3x_the_mirror_is_never_replaced_from_a_broken_main_file() {
    // The broken main file starts from an empty list; the mirror may be the
    // only good copy left, so it stays as it is for the whole session.
    let root = TestRoot::new();
    root.write(
        root.app_data().join("settings.json"),
        &settings_3x(&backups(&root), false),
    );
    root.write(
        root.app_data().join("game_save_profiles.json"),
        &fixture("profiles-corrupt.json"),
    );
    let good_mirror = root.write(
        mirror(&root).join("game_save_profiles.json"),
        &fixture("profiles-basic.json"),
    );

    let mut store = open(&root);
    for name in ["First", "Second"] {
        let report = store
            .update_profiles(&now(), add(&root, name))
            .expect("save");
        assert_eq!(
            report.mirror,
            MirrorOutcome::KeptOld {
                path: good_mirror.clone()
            }
        );
    }
    assert_eq!(
        read(&good_mirror),
        fixture("profiles-basic.json").as_bytes()
    );

    // Next run the main file reads fine: the mirror follows it again.
    let mut next_run = open(&root);
    let report = next_run
        .update_profiles(&now(), add(&root, "Third"))
        .expect("save");
    assert!(
        matches!(report.mirror, MirrorOutcome::Written { .. }),
        "{:?}",
        report.mirror
    );
}

#[test]
fn a_first_launch_does_not_replace_an_old_mirror() {
    // New PC or reinstall: AppData is empty, the backup folder still has the
    // mirror of the old configuration. Saving the first-run settings must
    // not overwrite it.
    let root = TestRoot::new();
    let old = root.write(
        root.default_backups()
            .join(".savestate")
            .join("settings.json"),
        &settings_3x(&root.default_backups(), false),
    );

    let mut store = open(&root);
    assert!(store.is_first_launch());
    let report = store.update_settings(&now(), |_| {}).expect("save");

    assert_eq!(report.mirror, MirrorOutcome::KeptOld { path: old.clone() });
    assert_eq!(
        read(&old),
        settings_3x(&root.default_backups(), false).as_bytes()
    );
}

#[test]
fn differs_from_3x_the_mirror_holds_no_secrets() {
    // 3.x also copies cloud_settings.json (with FTP/WebDAV passwords) into the
    // mirror; 4.0 writes only settings and profiles there.
    let root = TestRoot::new();
    app_data_3x(&root, Some("profiles-basic.json"));
    root.write(
        root.app_data().join("cloud_settings.json"),
        r#"{"ftp_password": "secret"}"#,
    );

    let mut store = open(&root);
    store
        .update_settings(&now(), |_| {})
        .expect("save settings");
    store
        .update_profiles(&now(), add(&root, "New"))
        .expect("save profiles");

    // settings-full.json keeps 10 snapshots, hence the third file.
    assert_eq!(
        names_in(&mirror(&root)),
        [
            "game_save_profiles-20261212_170550.json",
            "game_save_profiles.json",
            "settings.json",
        ]
    );
    for name in names_in(&mirror(&root)) {
        let text = String::from_utf8(read(&mirror(&root).join(&name))).expect("UTF-8");
        assert!(!text.contains("secret"), "{name}");
    }
}

#[test]
fn a_mirror_failure_does_not_undo_the_save() {
    let root = TestRoot::new();
    app_data_3x(&root, Some("profiles-basic.json"));
    // The backup folder is a file: the mirror cannot be written.
    fs::create_dir_all(root.path()).expect("root");
    fs::write(backups(&root), "not a folder").expect("file");

    let mut store = open(&root);
    let report = store
        .update_profiles(&now(), add(&root, "New"))
        .expect("save");

    assert!(
        matches!(report.mirror, MirrorOutcome::Failed { .. }),
        "{:?}",
        report.mirror
    );
    assert!(open(&root).profiles().find_by_name("New").is_some());
}
