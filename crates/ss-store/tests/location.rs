//! `ConfigLocation::resolve` as a table: one row per combination of
//! `--config-dir`, pointer (present, broken, next to the `.AppImage`),
//! `settings.json` in `AppData` (missing, portable on/off, broken) and the 3.x
//! fallback `<default backup folder>/.savestate`.

mod common;

use std::path::{Path, PathBuf};

use common::{TestRoot, settings_3x};
use ss_store::{
    ConfigLocation, Env, LocationError, LocationKind, LocationNote, PORTABLE_POINTER_FILE_NAME,
};

fn pointer_file(root: &TestRoot) -> PathBuf {
    root.exe_dir().join(PORTABLE_POINTER_FILE_NAME)
}

fn write_pointer(root: &TestRoot, json: &str) {
    root.write(pointer_file(root), json);
}

/// Pointer text naming `folder` as a JSON string.
fn pointer_to(folder: &Path) -> String {
    serde_json::to_string(&folder.to_string_lossy()).expect("JSON")
}

fn portable_backups(root: &TestRoot) -> PathBuf {
    root.path().join("portable-backups")
}

fn write_app_data_settings(root: &TestRoot, portable: bool) {
    root.write(
        root.app_data().join("settings.json"),
        &settings_3x(&root.path().join("appdata-backups"), portable),
    );
}

fn write_legacy_settings(root: &TestRoot, portable: bool) {
    root.write(
        root.default_backups()
            .join(".savestate")
            .join("settings.json"),
        &settings_3x(&root.default_backups(), portable),
    );
}

fn portable(pointer: PathBuf, backup_root: PathBuf, notes: Vec<LocationNote>) -> ConfigLocation {
    ConfigLocation {
        dir: backup_root.join(".savestate"),
        kind: LocationKind::Portable {
            pointer,
            backup_root,
        },
        notes,
    }
}

fn app_data(root: &TestRoot, notes: Vec<LocationNote>) -> ConfigLocation {
    ConfigLocation {
        dir: root.app_data(),
        kind: LocationKind::AppData,
        notes,
    }
}

fn legacy(root: &TestRoot, notes: Vec<LocationNote>) -> ConfigLocation {
    ConfigLocation {
        dir: root.default_backups().join(".savestate"),
        kind: LocationKind::LegacyPortable,
        notes,
    }
}

fn pointer_unreadable(root: &TestRoot) -> LocationNote {
    LocationNote::PointerUnreadable {
        pointer: pointer_file(root),
    }
}

fn flag_without_pointer(root: &TestRoot) -> LocationNote {
    LocationNote::PortableFlagWithoutPointer {
        pointer: pointer_file(root),
    }
}

type Setup = fn(&TestRoot) -> Env;
type Expect = fn(&TestRoot) -> ConfigLocation;

const ROWS: &[(&str, Setup, Expect)] = &[
    (
        "nothing on disk: first launch in AppData",
        |root| root.env(),
        |root| app_data(root, vec![]),
    ),
    (
        "--config-dir wins over everything",
        |root| {
            write_pointer(root, &pointer_to(&portable_backups(root)));
            write_app_data_settings(root, true);
            Env {
                config_dir_arg: Some(root.path().join("explicit")),
                ..root.env()
            }
        },
        |root| ConfigLocation {
            dir: root.path().join("explicit"),
            kind: LocationKind::Explicit,
            notes: vec![],
        },
    ),
    (
        "pointer as a JSON string (what 3.x writes)",
        |root| {
            write_pointer(root, &pointer_to(&portable_backups(root)));
            root.env()
        },
        |root| portable(pointer_file(root), portable_backups(root), vec![]),
    ),
    (
        "pointer as an object with backup_base_dir",
        |root| {
            let text = serde_json::json!({ "backup_base_dir": portable_backups(root) }).to_string();
            write_pointer(root, &text);
            root.env()
        },
        |root| portable(pointer_file(root), portable_backups(root), vec![]),
    ),
    (
        "pointer as an object with path only",
        |root| {
            let text = serde_json::json!({ "backup_base_dir": "", "path": portable_backups(root) })
                .to_string();
            write_pointer(root, &text);
            root.env()
        },
        |root| portable(pointer_file(root), portable_backups(root), vec![]),
    ),
    (
        "pointer that is not JSON: ignored, noted",
        |root| {
            write_pointer(root, "D:\\not json");
            root.env()
        },
        |root| app_data(root, vec![pointer_unreadable(root)]),
    ),
    (
        "pointer with an empty string: ignored, noted",
        |root| {
            write_pointer(root, "\"\"");
            root.env()
        },
        |root| app_data(root, vec![pointer_unreadable(root)]),
    ),
    (
        "AppData says portable and the pointer is there",
        |root| {
            write_app_data_settings(root, true);
            write_pointer(root, &pointer_to(&portable_backups(root)));
            root.env()
        },
        |root| portable(pointer_file(root), portable_backups(root), vec![]),
    ),
    (
        "AppData says portable, no pointer: AppData, noted",
        |root| {
            write_app_data_settings(root, true);
            root.env()
        },
        |root| app_data(root, vec![flag_without_pointer(root)]),
    ),
    (
        "AppData says portable, pointer broken: AppData, both noted",
        |root| {
            write_app_data_settings(root, true);
            write_pointer(root, "{}");
            root.env()
        },
        |root| {
            app_data(
                root,
                vec![pointer_unreadable(root), flag_without_pointer(root)],
            )
        },
    ),
    (
        "AppData settings not portable, no pointer",
        |root| {
            write_app_data_settings(root, false);
            root.env()
        },
        |root| app_data(root, vec![]),
    ),
    (
        "broken AppData settings, no pointer: AppData, noted",
        |root| {
            root.write(root.app_data().join("settings.json"), "{ broken");
            root.env()
        },
        |root| {
            app_data(
                root,
                vec![LocationNote::AppDataSettingsUnreadable {
                    path: root.app_data().join("settings.json"),
                }],
            )
        },
    ),
    (
        "APPIMAGE file exists: pointer next to it",
        |root| {
            let appimage = root.write("apps/SaveState.AppImage", "fake image");
            root.write(
                root.path().join("apps").join(PORTABLE_POINTER_FILE_NAME),
                &pointer_to(&portable_backups(root)),
            );
            Env {
                appimage: Some(appimage),
                ..root.env()
            }
        },
        |root| {
            portable(
                root.path().join("apps").join(PORTABLE_POINTER_FILE_NAME),
                portable_backups(root),
                vec![],
            )
        },
    ),
    (
        "APPIMAGE file exists: a pointer next to the program is not used",
        |root| {
            let appimage = root.write("apps/SaveState.AppImage", "fake image");
            write_pointer(root, &pointer_to(&portable_backups(root)));
            Env {
                appimage: Some(appimage),
                ..root.env()
            }
        },
        |root| app_data(root, vec![]),
    ),
    (
        "APPIMAGE names a missing file: pointer next to the program",
        |root| {
            write_pointer(root, &pointer_to(&portable_backups(root)));
            Env {
                appimage: Some(root.path().join("missing.AppImage")),
                ..root.env()
            }
        },
        |root| portable(pointer_file(root), portable_backups(root), vec![]),
    ),
    (
        "no AppData settings, no pointer, portable settings in the default backup folder",
        |root| {
            write_legacy_settings(root, true);
            root.env()
        },
        |root| legacy(root, vec![]),
    ),
    (
        "AppData says portable, no pointer, portable settings in the default backup folder",
        |root| {
            write_app_data_settings(root, true);
            write_legacy_settings(root, true);
            root.env()
        },
        |root| legacy(root, vec![flag_without_pointer(root)]),
    ),
    (
        "broken AppData settings and portable settings in the default backup folder",
        |root| {
            root.write(root.app_data().join("settings.json"), "[]");
            write_legacy_settings(root, true);
            root.env()
        },
        |root| {
            legacy(
                root,
                vec![LocationNote::AppDataSettingsUnreadable {
                    path: root.app_data().join("settings.json"),
                }],
            )
        },
    ),
    (
        "settings in the default backup folder that are not portable: not used",
        |root| {
            write_legacy_settings(root, false);
            root.env()
        },
        |root| app_data(root, vec![]),
    ),
];

#[test]
fn resolve_table() {
    for (name, setup, expect) in ROWS {
        let root = TestRoot::new();
        let env = setup(&root);
        let got = ConfigLocation::resolve(&env).unwrap_or_else(|error| panic!("{name}: {error}"));
        assert_eq!(got, expect(&root), "{name}");
        root.assert_inside(&got.dir);
    }
}

#[test]
fn differs_from_3x_pointer_wins_over_app_data_saying_not_portable() {
    // 3.x reads the pointer only when AppData settings are missing or say
    // "portable": a copy of SaveState with a pointer (say on a USB stick)
    // would open the AppData configuration of this PC. In 4.0 the pointer
    // next to the program always decides (02-architettura-rust.md §3.3).
    let root = TestRoot::new();
    write_app_data_settings(&root, false);
    write_pointer(&root, &pointer_to(&portable_backups(&root)));

    let got = ConfigLocation::resolve(&root.env()).expect("resolve");

    let want = portable(
        pointer_file(&root),
        portable_backups(&root),
        vec![LocationNote::PointerOverridesAppData {
            app_data_settings: root.app_data().join("settings.json"),
        }],
    );
    assert_eq!(got, want);
}

#[test]
fn differs_from_3x_fallback_folder_is_ignored_when_app_data_says_not_portable() {
    // 3.x also opens <default backup folder>/.savestate when AppData says
    // "not portable" and that folder says "portable". 4.0 keeps AppData.
    let root = TestRoot::new();
    write_app_data_settings(&root, false);
    write_legacy_settings(&root, true);

    let got = ConfigLocation::resolve(&root.env()).expect("resolve");

    assert_eq!(got, app_data(&root, vec![]));
}

#[test]
fn differs_from_3x_relative_pointer_is_relative_to_its_folder() {
    // 3.x joins a relative pointer to the current folder, which depends on
    // how the program was started (shortcut, Playnite, terminal).
    let root = TestRoot::new();
    write_pointer(&root, "\"../portable-backups\"");

    let got = ConfigLocation::resolve(&root.env()).expect("resolve");

    let backup_root = root.exe_dir().join("../portable-backups");
    assert_eq!(got.dir, backup_root.join(".savestate"));
    assert_eq!(
        got.kind,
        LocationKind::Portable {
            pointer: pointer_file(&root),
            backup_root
        }
    );
}

#[test]
fn resolve_creates_nothing() {
    // 3.x creates the portable folder while deciding; 4.0 only reads. A
    // pointer to a drive that is not connected still means "portable".
    let root = TestRoot::new();
    let missing_drive = root.path().join("usb-not-connected");
    write_pointer(&root, &pointer_to(&missing_drive));

    let got = ConfigLocation::resolve(&root.env()).expect("resolve");

    assert_eq!(got.dir, missing_drive.join(".savestate"));
    assert!(!missing_drive.exists());
    assert!(!root.app_data().exists());
}

#[test]
fn no_folder_at_all_is_an_error() {
    let root = TestRoot::new();
    let env = Env {
        app_data_dir: None,
        ..root.env()
    };
    assert_eq!(
        ConfigLocation::resolve(&env),
        Err(LocationError::NoConfigDir)
    );
}

#[cfg(windows)]
#[test]
fn pointer_fixtures_of_3x_are_read() {
    for name in [
        "portable-pointer-string.json",
        "portable-pointer-object.json",
    ] {
        let root = TestRoot::new();
        write_pointer(&root, &common::fixture(name));
        let got = ConfigLocation::resolve(&root.env()).expect(name);
        assert_eq!(
            got.dir,
            PathBuf::from(r"F:\PortableSaves\.savestate"),
            "{name}"
        );
    }
}
