//! Comparison with 3.x on the synthetic yuzu-family folders.
//!
//! `cargo xtask parity-emulators` ran the real 3.x code on the worlds of
//! `rust/tests/fixtures/emulators/yuzu/cases.json` and saved what it found
//! in `rust/tests/parity/emulators/yuzu/`. These tests build the same
//! worlds and run 4.0 on them.
//!
//! The rule for emulators (03-piano-migrazione.md, phase 3):
//! - recognition (which emulator a path is) is Matteo's choice: identical;
//! - every save 3.x finds, 4.0 finds too (same folder);
//! - any other difference is listed here, world by world, in a
//!   `differs_from_3x_*` test that says why.
//!
//! The order of the list is not compared: the GUI sorts games by name and
//! the folders of one game by the newest save (3.x
//! `EmulatorGameSelectionDialog`), so the crate's order is not what the
//! user sees.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::Value;
use ss_emulators::fixture::{self, DEFAULT_USER};

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

fn worlds() -> Vec<Value> {
    let path = workspace().join("tests/fixtures/emulators/yuzu/cases.json");
    let spec: Value =
        serde_json::from_str(&std::fs::read_to_string(path).expect("cases.json")).expect("json");
    spec["worlds"].as_array().expect("worlds").clone()
}

/// 3.x and 4.0 results of one world.
fn run(name: &str) -> (Value, Value) {
    let list = worlds();
    let (index, world) = list
        .iter()
        .enumerate()
        .find(|(_, w)| w["name"] == name)
        .unwrap_or_else(|| panic!("no world {name}"));
    let tmp = tempfile::tempdir().expect("tempdir");
    // Neutral folder name, as in the xtask (recognition reads the path).
    let root = tmp.path().join(format!("w{:02}", index + 1));
    fixture::build_world(world, &root).expect("build world");
    let new = fixture::run_world(world, &root);
    let old_path = workspace().join(format!("tests/parity/emulators/yuzu/{name}.json"));
    let old: Value = serde_json::from_str(
        &std::fs::read_to_string(&old_path)
            .unwrap_or_else(|e| panic!("{}: {e}", old_path.display())),
    )
    .expect("json");
    (old, new)
}

/// The save folder of a fixture save, as the results write it.
fn save(nand: &str, title: &str) -> String {
    format!("<ROOT>/{nand}/user/save/0000000000000000/{DEFAULT_USER}/{title}")
}

/// What 4.0 may do differently in one scan of a world.
#[derive(Default)]
struct Expected {
    /// Save folders only 4.0 finds.
    extra: Vec<String>,
    /// Save folder → the name 4.0 shows instead of the 3.x one.
    renamed: Vec<(String, &'static str)>,
}

fn by_path(games: &Value) -> BTreeMap<String, Value> {
    games
        .as_array()
        .expect("games")
        .iter()
        .map(|g| (g["paths"][0].as_str().expect("path").to_owned(), g.clone()))
        .collect()
}

/// Checks a world: recognition identical, and for each scan (in order)
/// 4.0 = 3.x plus exactly the expected differences.
fn check(name: &str, expected: &[Expected]) {
    let (old, new) = run(name);
    // The fixture `.lnk` files hold Windows drive paths: only checked on
    // Windows (3.x reads shortcuts only there too).
    let keep = |r: &&Value| {
        cfg!(windows)
            || !r["path"].as_str().is_some_and(|p| {
                Path::new(p)
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
            })
    };
    let recognized = |v: &Value| -> Vec<Value> {
        v["recognize"]
            .as_array()
            .expect("recognize")
            .iter()
            .filter(keep)
            .cloned()
            .collect()
    };
    assert_eq!(
        recognized(&new),
        recognized(&old),
        "{name}: recognition differs"
    );
    let old_scans = old["scans"].as_array().expect("scans");
    let new_scans = new["scans"].as_array().expect("scans");
    assert_eq!(old_scans.len(), new_scans.len());
    for (i, (o, n)) in old_scans.iter().zip(new_scans).enumerate() {
        let target = &o["target"];
        assert_eq!(n["key"], o["key"], "{name} {target}: emulator key");
        let none = Expected::default();
        let exp = expected.get(i).unwrap_or(&none);
        let old_games = by_path(&o["games"]);
        let mut new_games = by_path(&n["games"]);
        for (path, old_game) in &old_games {
            let new_game = new_games
                .remove(path)
                .unwrap_or_else(|| panic!("{name} {target}: 4.0 misses the 3.x save {path}"));
            let mut want = old_game.clone();
            if let Some((_, renamed)) = exp.renamed.iter().find(|(p, _)| p == path) {
                want["name"] = Value::from(*renamed);
            }
            assert_eq!(new_game, want, "{name} {target}: {path}");
        }
        let mut extra: Vec<&String> = new_games.keys().collect();
        let mut want_extra: Vec<&String> = exp.extra.iter().collect();
        extra.sort();
        want_extra.sort();
        assert_eq!(extra, want_extra, "{name} {target}: saves only 4.0 finds");
        for (path, _) in &exp.renamed {
            assert!(
                old_games.contains_key(path),
                "{name}: renamed {path} not found by 3.x"
            );
        }
    }
}

/// Worlds where 4.0 shows exactly what 3.x shows (labels, ids and names
/// included).
const SAME_AS_3X: [&str; 8] = [
    "yuzu-appdata",
    "yuzu-portable-nand",
    "citron-release-user",
    "eden-and-yuzu",
    "eglantine-custom-nand",
    "lichii-portable",
    "linux-config-nand",
    "recognition",
];

#[test]
fn same_as_3x() {
    for name in SAME_AS_3X {
        check(name, &[]);
    }
}

/// Every world is checked by `same_as_3x` or by one `differs_from_3x_*`
/// test below.
#[test]
fn every_world_is_checked() {
    let differs = [
        "yuzu-and-citron-appdata",
        "yuzu-portable-user",
        "custom-nand-qt5-escape",
        "names",
        "linux-native",
        "linux-flatpak",
        "linux-eden-xdg-custom-nand",
    ];
    for world in worlds() {
        let name = world["name"].as_str().expect("name");
        assert!(
            SAME_AS_3X.contains(&name) || differs.contains(&name),
            "world {name} is not checked"
        );
    }
}

/// yuzu and Citron now search each other's folder too, like the Eden
/// family always did. 3.x looked only at the first folder found, and for a
/// dropped yuzu it tried Citron's first: with both installed, yuzu's own
/// saves were never shown.
#[test]
fn differs_from_3x_yuzu_and_citron_search_both_folders() {
    check(
        "yuzu-and-citron-appdata",
        &[
            Expected {
                extra: vec![save("appdata/yuzu/nand", "0100000000010000")],
                ..Expected::default()
            },
            Expected {
                extra: vec![save("appdata/yuzu/nand", "0100000000010000")],
                ..Expected::default()
            },
        ],
    );
}

/// The real yuzu portable layout is `user/nand` next to the executable.
/// 3.x saw the `user` folder, then looked for `nand` next to the
/// executable and found nothing, and it did not look at `AppData` either.
/// 4.0 finds the portable saves and the `AppData` ones.
#[test]
fn differs_from_3x_yuzu_portable_user_folder() {
    check(
        "yuzu-portable-user",
        &[Expected {
            extra: vec![
                save("emus/yuzu-portable/user/nand", "0100000000010000"),
                save("appdata/yuzu/nand", "01007EF00011E000"),
            ],
            ..Expected::default()
        }],
    );
}

/// Qt 5 writes characters outside ASCII as `\xHHHH` in `qt-config.ini`
/// (`C:/Users/Matt\xe8o/nand`). 3.x used the text as it was, so a NAND
/// folder moved to a path with accents was never found.
#[test]
fn differs_from_3x_custom_nand_with_qt_escapes() {
    check(
        "custom-nand-qt5-escape",
        &[Expected {
            extra: vec![save("Mattèo/nand", "0100000000010000")],
            ..Expected::default()
        }],
    );
}

/// Names: a database name on two lines becomes one line (3.x put the line
/// break in the profile name); a `control.nacp` is read at its real
/// layout (3.x read the wrong offset and always fell back to
/// `Game (<id>)`).
#[test]
fn differs_from_3x_names() {
    check(
        "names",
        &[Expected {
            renamed: vec![
                (
                    save("appdata/yuzu/nand", "010003301573A000"),
                    "Creature in the Well ◎謎の古代遺跡◎ (Yuzu Folder)",
                ),
                (
                    save("appdata/yuzu/nand", "01FFFFFFFFFFE000"),
                    "Fixture Quest (Yuzu Folder)",
                ),
            ],
            ..Expected::default()
        }],
    );
}

/// Linux yuzu keeps settings in `~/.config/yuzu` and saves in
/// `~/.local/share/yuzu`. 3.x stopped at the first folder that existed
/// (the settings one) and found no saves.
#[test]
fn differs_from_3x_linux_data_folder() {
    check(
        "linux-native",
        &[Expected {
            extra: vec![save("home/.local/share/yuzu/nand", "0100000000010000")],
            ..Expected::default()
        }],
    );
}

/// yuzu Flatpak keeps saves in `~/.var/app/org.yuzu_emu.yuzu/data/yuzu`;
/// 3.x looked only in `.../config/yuzu`.
#[test]
fn differs_from_3x_linux_flatpak_data_folder() {
    check(
        "linux-flatpak",
        &[Expected {
            extra: vec![save(
                "home/.var/app/org.yuzu_emu.yuzu/data/yuzu/nand",
                "0100000000010000",
            )],
            ..Expected::default()
        }],
    );
}

/// Linux Eden: 4.0 follows `$XDG_DATA_HOME` (3.x always used
/// `~/.local/share`) and reads the settings where Eden writes them,
/// `~/.config/eden/qt-config.ini` (3.x looked for
/// `~/.config/eden/config/qt-config.ini`), so a moved NAND folder is found.
#[test]
fn differs_from_3x_linux_xdg_data_home_and_settings() {
    check(
        "linux-eden-xdg-custom-nand",
        &[Expected {
            extra: vec![
                save("xdg-data/eden/nand", "0100000000010000"),
                save("switch/nand", "01007EF00011E000"),
            ],
            ..Expected::default()
        }],
    );
}
