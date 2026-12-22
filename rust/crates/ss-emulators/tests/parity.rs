//! Comparison with 3.x on the synthetic emulator folders (yuzu family,
//! shadPS4, `KytyPS5`, PPSSPP, RPCS3, `Vita3K`, Ryujinx, Citra/Azahar).
//!
//! `cargo xtask parity-emulators` ran the real 3.x code on the worlds of
//! `rust/tests/fixtures/emulators/<family>/cases.json` and saved what it
//! found in `rust/tests/parity/emulators/<family>/`. These tests build the same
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

fn worlds(family: &str) -> Vec<Value> {
    let path = workspace().join(format!("tests/fixtures/emulators/{family}/cases.json"));
    let spec: Value =
        serde_json::from_str(&std::fs::read_to_string(path).expect("cases.json")).expect("json");
    spec["worlds"].as_array().expect("worlds").clone()
}

/// 3.x and 4.0 results of one world.
fn run(family: &str, name: &str) -> (Value, Value) {
    let list = worlds(family);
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
    let old_path = workspace().join(format!("tests/parity/emulators/{family}/{name}.json"));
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
    /// Save folder → every folder 4.0 backs up with it (3.x kept fewer).
    more_paths: Vec<(String, Vec<String>)>,
    /// 3.x save folders that 4.0 backs up inside another game entry (see
    /// `more_paths`) instead of as an entry of their own.
    merged: Vec<String>,
}

/// Families whose 4.0 id is the game's title id where 3.x used the save
/// folder name (see `differs_from_3x_ryujinx_id_is_the_title_id`).
const ID_IS_TITLE_ID: [&str; 1] = ["ryujinx"];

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
    check_in("yuzu", name, expected);
}

/// [`check`] for the worlds of `family`.
fn check_in(family: &str, name: &str, expected: &[Expected]) {
    if !fixture::skipped_on_this_host(family, name) {
        compare(family, name, expected);
    }
}

/// [`check_in`] on a world this computer can run.
fn compare(family: &str, name: &str, expected: &[Expected]) {
    let (old, new) = run(family, name);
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
            if exp.merged.contains(path) {
                assert!(
                    n["games"].as_array().expect("games").iter().any(|g| {
                        g["paths"]
                            .as_array()
                            .expect("paths")
                            .iter()
                            .any(|p| p == path)
                    }),
                    "{name} {target}: merged {path} is not backed up"
                );
                continue;
            }
            let new_game = new_games
                .remove(path)
                .unwrap_or_else(|| panic!("{name} {target}: 4.0 misses the 3.x save {path}"));
            let mut want = old_game.clone();
            if old_game["title_id"].is_null() && old_game["label"].is_null() {
                let label = new_game["label"].as_str().expect("label");
                if label.is_empty() {
                    // shadPS4, KytyPS5, Citra, Ryujinx in 3.x: no
                    // `title_id`, no `label` (see
                    // `differs_from_3x_sony_games_have_a_title_id`).
                    assert_eq!(new_game["title_id"], new_game["id"], "{name}: {path}");
                } else {
                    // A save from another emulator's folder: 4.0 adds the
                    // label (see `differs_from_3x_citra_other_folders`).
                    assert_eq!(new_game["title_id"], old_game["id"], "{name}: {path}");
                    assert_eq!(
                        new_game["id"],
                        format!(
                            "{}_{}",
                            old_game["id"].as_str().expect("id"),
                            label.replace(' ', "_")
                        ),
                        "{name}: {path}"
                    );
                    want["id"] = new_game["id"].clone();
                }
                want["title_id"] = new_game["title_id"].clone();
                want["label"] = new_game["label"].clone();
            }
            if ID_IS_TITLE_ID.contains(&family) {
                let id = new_game["id"].as_str().expect("id");
                assert!(
                    id == old_game["id"] || ss_emulators::toolbox::saves::is_hex_id(id, 16),
                    "{name}: {path}"
                );
                want["id"] = new_game["id"].clone();
                want["title_id"] = new_game["title_id"].clone();
            }
            if let Some((_, renamed)) = exp.renamed.iter().find(|(p, _)| p == path) {
                want["name"] = Value::from(*renamed);
            }
            if let Some((_, paths)) = exp.more_paths.iter().find(|(p, _)| p == path) {
                want["paths"] = Value::from(paths.clone());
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
    for world in worlds("yuzu") {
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
#[cfg_attr(not(windows), ignore = "Windows paths in the settings: Windows only")]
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

// ---- shadPS4 (PS4) ----

/// A shadPS4 save folder of the fixtures (`<root>/<user>/<title id>`).
fn ps4(root: &str, user: &str, title: &str) -> String {
    format!("<ROOT>/{root}/{user}/{title}")
}

const SHADPS4_SAME_AS_3X: [&str; 2] = ["portable-old-layout", "recognition"];

#[test]
fn shadps4_same_as_3x() {
    for name in SHADPS4_SAME_AS_3X {
        check_in("shadps4", name, &[]);
    }
}

#[test]
fn shadps4_every_world_is_checked() {
    let differs = [
        "portable-new-layout",
        "appdata",
        "linux-xdg",
        "moved-in-settings",
        "two-users-and-homebrew",
    ];
    for world in worlds("shadps4") {
        let name = world["name"].as_str().expect("name");
        assert!(
            SHADPS4_SAME_AS_3X.contains(&name) || differs.contains(&name),
            "shadps4 world {name} is not checked"
        );
    }
}

/// 3.x gave shadPS4 and `KytyPS5` games no `title_id` and no `label`; 4.0
/// fills `title_id` with the game's id (the same value as `id`) so every
/// emulator's games look the same to the GUI, and the label stays empty
/// (no folder label, as in 3.x). Checked on every game of every world by
/// `check_in`; this test only makes sure such worlds exist.
#[test]
fn differs_from_3x_sony_games_have_a_title_id() {
    let (old, new) = run("shadps4", "portable-old-layout");
    assert!(old["scans"][0]["games"][0]["title_id"].is_null());
    assert_eq!(new["scans"][0]["games"][0]["title_id"], "CUSA00001");
    let (old, new) = run("kyty", "portable-with-launcher");
    assert!(old["scans"][0]["games"][0]["title_id"].is_null());
    assert_eq!(new["scans"][0]["games"][0]["title_id"], "PPSA00001");
}

/// shadPS4 from v0.21 saves in `user/home/<user>/savedata/<title id>`;
/// 3.x knew only the older `user/savedata/<user>/<title id>`. Both are
/// searched (an update does not move the old saves).
#[test]
fn differs_from_3x_shadps4_new_home_layout() {
    check_in(
        "shadps4",
        "portable-new-layout",
        &[Expected {
            extra: vec![ps4("emus/shadps4/user/home", "1/savedata", "CUSA00001")],
            ..Expected::default()
        }],
    );
}

/// Without a `user` folder next to the executable shadPS4 keeps its data
/// in `%APPDATA%\shadPS4` (`path_util.cpp`); 3.x looked only next to the
/// executable and found nothing.
#[test]
fn differs_from_3x_shadps4_appdata() {
    check_in(
        "shadps4",
        "appdata",
        &[Expected {
            extra: vec![
                ps4("appdata/shadPS4/home", "1/savedata", "CUSA00002"),
                ps4("appdata/shadPS4/savedata", "1", "CUSA00001"),
            ],
            ..Expected::default()
        }],
    );
}

/// Linux: shadPS4 keeps its data in `$XDG_DATA_HOME/shadPS4` (default
/// `~/.local/share/shadPS4`); 3.x looked only next to the `AppImage`.
#[test]
fn differs_from_3x_shadps4_linux_data_folder() {
    check_in(
        "shadps4",
        "linux-xdg",
        &[Expected {
            extra: vec![ps4(
                "home/.local/share/shadPS4/home",
                "1/savedata",
                "CUSA00004",
            )],
            ..Expected::default()
        }],
    );
}

/// Save folders moved in the settings (`config.toml` `[GUI]
/// saveDataPath` up to v0.20, `config.json` `General.home_dir` from
/// v0.21) are found; 3.x did not read the settings.
#[test]
#[cfg_attr(not(windows), ignore = "Windows paths in the settings: Windows only")]
fn differs_from_3x_shadps4_moved_in_settings() {
    check_in(
        "shadps4",
        "moved-in-settings",
        &[Expected {
            extra: vec![
                ps4("D/PS4 saves", "1", "CUSA00001"),
                ps4("E/Mattèo/home", "1/savedata", "CUSA00002"),
            ],
            ..Expected::default()
        }],
    );
}

/// 3.x kept one folder per title id: the same game saved by two PS4 users
/// kept only the last one listed (here user 2), and only `CUSA` ids were
/// read. 4.0 lists both users' folders and any `PlayStation` title id
/// (homebrew such as `LAPY20001`).
#[test]
fn differs_from_3x_shadps4_two_users_and_homebrew() {
    check_in(
        "shadps4",
        "two-users-and-homebrew",
        &[Expected {
            extra: vec![
                ps4("emus/shadps4/user/savedata", "1", "CUSA00001"),
                ps4("emus/shadps4/user/savedata", "1", "LAPY20001"),
            ],
            // Two users have the game: 3.x could not tell them apart.
            renamed: vec![(
                ps4("emus/shadps4/user/savedata", "2", "CUSA00001"),
                "THE PLAYROOM (user 2)",
            )],
            ..Expected::default()
        }],
    );
}

// ---- KytyPS5 (PS5) ----

const KYTY_SAME_AS_3X: [&str; 4] = [
    "portable-with-launcher",
    "programdata-ini-qt-escapes",
    "linux-old-game-dir",
    "recognition",
];

#[test]
fn kyty_same_as_3x() {
    for name in KYTY_SAME_AS_3X {
        check_in("kyty", name, &[]);
    }
}

#[test]
fn kyty_every_world_is_checked() {
    let differs = ["launcher-in-subfolder"];
    for world in worlds("kyty") {
        let name = world["name"].as_str().expect("name");
        assert!(
            KYTY_SAME_AS_3X.contains(&name) || differs.contains(&name),
            "kyty world {name} is not checked"
        );
    }
}

/// `Kyty.ini` lives next to the launcher. When the launcher sits in a
/// folder below `kyty_emulator` (the launcher looks one folder up), 3.x
/// looked for it only next to the emulator, missed the installed game and
/// showed the save title (`ASTRO`). 4.0 also looks in the dropped folder.
#[test]
#[cfg_attr(not(windows), ignore = "Windows paths in the settings: Windows only")]
fn differs_from_3x_kyty_ini_next_to_the_launcher() {
    check_in(
        "kyty",
        "launcher-in-subfolder",
        &[Expected {
            renamed: vec![(
                "<ROOT>/emus/kyty/_SaveData/PPSA00001".to_owned(),
                "Astro Fixture",
            )],
            ..Expected::default()
        }],
    );
}

// ---- PPSSPP (PSP), RPCS3 (PS3), Vita3K (PS Vita) ----

/// Checks that every world of `family` is in `same` or `differs`, and
/// that the `same` worlds match 3.x exactly.
fn same_and_all_checked(family: &str, same: &[&str], differs: &[&str]) {
    for name in same {
        check_in(family, name, &[]);
    }
    for world in worlds(family) {
        let name = world["name"].as_str().expect("name");
        assert!(
            same.contains(&name) || differs.contains(&name),
            "{family} world {name} is not checked"
        );
    }
}

fn extra(paths: &[&str]) -> Vec<Expected> {
    vec![Expected {
        extra: paths.iter().map(|p| format!("<ROOT>/{p}")).collect(),
        ..Expected::default()
    }]
}

const PSP: &str = "home/Documents/PPSSPP/PSP/SAVEDATA";
const PSP_PORTABLE: &str = "emus/ppsspp/memstick/PSP/SAVEDATA";

#[test]
fn ppsspp_same_as_3x() {
    same_and_all_checked(
        "ppsspp",
        &["documents", "linux-flatpak"],
        &["portable", "other-save-names", "installed-txt"],
    );
}

/// 3.x gave the finder the folder of the executable but checked for a
/// file, so the portable `memstick` was never read. 4.0 reads it (the
/// Documents save 3.x showed is still there).
#[test]
fn differs_from_3x_ppsspp_portable_memstick() {
    let portable = format!("{PSP_PORTABLE}/ULUS10041DATA00");
    let exp = extra(&[&portable, &format!("{PSP_PORTABLE}/NPUH10117DATA00")]);
    let (_, new) = run("ppsspp", "portable");
    let racer = new["scans"][0]["games"]
        .as_array()
        .expect("games")
        .iter()
        .find(|g| g["id"] == "ULUS10041")
        .expect("racer")
        .clone();
    assert_eq!(racer["name"], "Fixture Racer");
    assert_eq!(
        racer["paths"],
        serde_json::json!([
            format!("<ROOT>/{portable}"),
            format!("<ROOT>/{PSP_PORTABLE}/ULUS10041PROFILE00")
        ])
    );
    check_in("ppsspp", "portable", &exp);
}

/// 3.x read only folders ending in `DATA00` or `PROFILE00`; PSP games
/// name their save folders freely (`SYSTEM`, `GAMEDATA`, ...). 4.0 reads
/// every folder that starts with a game id.
#[test]
fn differs_from_3x_ppsspp_other_save_names() {
    check_in(
        "ppsspp",
        "other-save-names",
        &extra(&[
            &format!("{PSP}/ULJM05001SYSTEM"),
            &format!("{PSP}/NPJH50465GAMEDATA"),
        ]),
    );
}

/// The memory stick folder chosen in PPSSPP's settings is written in
/// `installed.txt` next to the executable; 3.x did not read it.
#[test]
#[cfg_attr(not(windows), ignore = "Windows paths in the settings: Windows only")]
fn differs_from_3x_ppsspp_installed_txt() {
    check_in(
        "ppsspp",
        "installed-txt",
        &extra(&["E/Mattèo PSP/PSP/SAVEDATA/ULUS10041DATA00"]),
    );
}

const PS3: &str = "emus/rpcs3/dev_hdd0/home";

#[test]
fn rpcs3_same_as_3x() {
    same_and_all_checked(
        "rpcs3",
        &["portable", "appdata", "linux-xdg"],
        &["several-slots", "two-users", "moved-in-vfs-yml"],
    );
}

/// A PS3 game keeps one folder per save slot. 3.x kept only the first
/// folder of each game, so the other slots were never backed up. 4.0 puts
/// all of them in the same profile (as 3.x PPSSPP did).
#[test]
fn differs_from_3x_rpcs3_every_slot_is_backed_up() {
    let base = format!("<ROOT>/{PS3}/00000001/savedata");
    check_in(
        "rpcs3",
        "several-slots",
        &[Expected {
            more_paths: vec![(
                format!("{base}/BLUS30443-SAVE00"),
                ["SAVE00", "SAVE01", "SYS"]
                    .iter()
                    .map(|s| format!("{base}/BLUS30443-{s}"))
                    .collect(),
            )],
            ..Expected::default()
        }],
    );
}

/// 3.x read only the first PS3 user with saves (`00000001`); 4.0 reads
/// every user.
#[test]
fn differs_from_3x_rpcs3_two_users() {
    check_in(
        "rpcs3",
        "two-users",
        &extra(&[&format!("{PS3}/00000002/savedata/NPUB30001-GAME")]),
    );
}

/// RPCS3 can move its hard disk (`config/vfs.yml`, `/dev_hdd0/`); 3.x
/// did not read it.
#[test]
#[cfg_attr(not(windows), ignore = "Windows paths in the settings: Windows only")]
fn differs_from_3x_rpcs3_moved_in_vfs_yml() {
    check_in(
        "rpcs3",
        "moved-in-vfs-yml",
        &extra(&["D/PS3 hdd/home/00000001/savedata/BLUS30443-SAVE00"]),
    );
}

#[test]
fn vita3k_same_as_3x() {
    same_and_all_checked(
        "vita3k",
        &["appdata", "old-ux0-next-to-exe", "linux-xdg"],
        &["portable-fs", "moved-in-settings-and-homebrew"],
    );
}

/// Portable `Vita3K` keeps everything in `portable/fs` next to the
/// executable; 3.x did not look there.
#[test]
fn differs_from_3x_vita3k_portable_fs() {
    check_in(
        "vita3k",
        "portable-fs",
        &extra(&["emus/vita3k/portable/fs/ux0/user/00/savedata/PCSB00001"]),
    );
}

/// The `Vita3K` storage folder chosen in the settings (`config.yml`,
/// `pref-path`) is read; homebrew saves (`VITASHELL`, not `PCS…`/`NPS…`)
/// are listed. 3.x did neither.
#[test]
#[cfg_attr(not(windows), ignore = "Windows paths in the settings: Windows only")]
fn differs_from_3x_vita3k_moved_in_settings_and_homebrew() {
    let base = "E/Mattèo Vita/ux0/user/00/savedata";
    check_in(
        "vita3k",
        "moved-in-settings-and-homebrew",
        &extra(&[&format!("{base}/PCSB00001"), &format!("{base}/VITASHELL")]),
    );
}

// ---- Ryujinx (Switch) ----

const RYU: &str = "<ROOT>/appdata/Ryujinx/bis/user/save";

#[test]
fn ryujinx_same_as_3x() {
    same_and_all_checked(
        "ryujinx",
        &[
            "appdata",
            "no-index",
            "bis-next-to-exe",
            "linux-config",
            "recognition",
        ],
        &[
            "names",
            "portable-dir",
            "two-users",
            "linux-ryubing-flatpak",
        ],
    );
}

/// 3.x used the save folder name (`0000000000000001`, a counter given by
/// the emulator) as the id; 4.0 uses the game's title id, read from the
/// save index, so all the saves of one game are one entry. Saves missing
/// from the index keep the folder name.
#[test]
fn differs_from_3x_ryujinx_id_is_the_title_id() {
    let (old, new) = run("ryujinx", "appdata");
    assert_eq!(old["scans"][0]["games"][0]["id"], "0000000000000001");
    assert_eq!(new["scans"][0]["games"][0]["id"], "0100000000010000");
    assert_eq!(new["scans"][0]["games"][0]["title_id"], "0100000000010000");
    let (_, new) = run("ryujinx", "no-index");
    assert_eq!(new["scans"][0]["games"][0]["id"], "0000000000000001");
}

/// Without Ryujinx's `metadata.json` 3.x showed `Game (Title ID: …)`, and
/// `Invalid Metadata (…)` when the file was damaged; 4.0 takes the name
/// from the Switch title database then (as for yuzu). Unknown titles keep
/// the 3.x text.
#[test]
fn differs_from_3x_ryujinx_names_from_the_title_database() {
    check_in(
        "ryujinx",
        "names",
        &[Expected {
            renamed: vec![
                (format!("{RYU}/0000000000000001"), "Super Mario Odyssey™"),
                (
                    format!("{RYU}/0000000000000004"),
                    "Super Smash Bros. Ultimate",
                ),
            ],
            ..Expected::default()
        }],
    );
}

/// Ryujinx's portable mode is a `portable` folder next to the executable
/// (`AppDataManager.cs`); 3.x saw that folder but then looked for `bis`
/// next to the executable, found nothing and did not look at `AppData`
/// either. 4.0 reads the portable folder and `AppData`.
#[test]
fn differs_from_3x_ryujinx_portable_folder() {
    check_in(
        "ryujinx",
        "portable-dir",
        &extra(&[
            "emus/ryujinx/portable/bis/user/save/0000000000000001",
            "appdata/Ryujinx/bis/user/save/0000000000000001",
        ]),
    );
}

/// Two saves of one game (two Switch users) were two 3.x entries with the
/// same name, and only one could become a profile; 4.0 backs up both in
/// one profile.
#[test]
fn differs_from_3x_ryujinx_saves_of_one_game_are_one_profile() {
    check_in(
        "ryujinx",
        "two-users",
        &[Expected {
            more_paths: vec![(
                format!("{RYU}/0000000000000001"),
                vec![
                    format!("{RYU}/0000000000000001"),
                    format!("{RYU}/0000000000000003"),
                ],
            )],
            merged: vec![format!("{RYU}/0000000000000003")],
            ..Expected::default()
        }],
    );
}

/// Ryubing's Flatpak (`io.github.ryubing.Ryujinx`) keeps the data in its
/// own folder; 3.x knew only the old Ryujinx Flatpak.
#[test]
fn differs_from_3x_ryujinx_ryubing_flatpak() {
    check_in(
        "ryujinx",
        "linux-ryubing-flatpak",
        &extra(&[
            "home/.var/app/io.github.ryubing.Ryujinx/config/Ryujinx/bis/user/save/0000000000000001",
        ]),
    );
}

// ---- Citra, Azahar (3DS) ----

const Z32: &str = "00000000000000000000000000000000";

/// The save folder of a fixture 3DS save.
fn n3ds(sdmc: &str, low: &str) -> String {
    format!("{sdmc}/Nintendo 3DS/{Z32}/{Z32}/title/00040000/{low}/data/00000001")
}

#[test]
fn citra_same_as_3x() {
    same_and_all_checked(
        "citra",
        &[
            "citra-appdata",
            "azahar-appdata",
            "data-folder-only",
            "linux-xdg",
            "recognition",
        ],
        &[
            "azahar-and-citra",
            "azahar-reads-citra-folder",
            "empty-azahar-folder",
            "portable-user",
            "custom-sdmc",
            "names",
            "linux-azahar-flatpak",
            "extdata",
        ],
    );
}

/// 3.x read one data folder for both emulators: Azahar's if it existed,
/// else Citra's. So a dropped Citra showed Azahar's saves, never its own,
/// and Azahar never showed what was left in Citra's folder. 4.0 reads the
/// emulator's own folder first, then the others of the family (Azahar
/// copies Citra's and `Lime3DS`'s data on first start); saves from another
/// emulator's folder say so in the name (`… (Citra Folder)`, as the yuzu
/// family does), so the same game in two folders is two clear choices.
#[test]
fn differs_from_3x_citra_other_folders() {
    let mk7_azahar = format!("<ROOT>/{}", n3ds("appdata/Azahar/sdmc", "00030700"));
    let icarus_citra = n3ds("appdata/Citra/sdmc", "00030100");
    check_in(
        "citra",
        "azahar-and-citra",
        &[
            Expected {
                extra: vec![format!("<ROOT>/{icarus_citra}")],
                ..Expected::default()
            },
            Expected {
                extra: vec![format!("<ROOT>/{icarus_citra}")],
                renamed: vec![(mk7_azahar, "Mario Kart™ 7 (Azahar Folder)")],
                ..Expected::default()
            },
        ],
    );
    check_in(
        "citra",
        "azahar-reads-citra-folder",
        &[Expected {
            renamed: vec![(
                format!("<ROOT>/{icarus_citra}"),
                "Kid Icarus™: Uprising (Citra Folder)",
            )],
            ..Expected::default()
        }],
    );
    // An Azahar folder without saves hid Citra's saves in 3.x.
    check_in("citra", "empty-azahar-folder", &extra(&[&icarus_citra]));
}

/// Portable Citra and Azahar keep everything in `user` next to the
/// executable; the SD card can be moved in the settings
/// (`use_custom_storage`, `sdmc_directory`, read as Qt writes it:
/// `Matt\xe8o`). 3.x read neither; Linux Flatpak Azahar was not known.
#[test]
fn differs_from_3x_citra_portable_custom_and_flatpak() {
    check_in(
        "citra",
        "portable-user",
        &extra(&[&n3ds("emus/azahar/user/sdmc", "00030700")]),
    );
    check_in(
        "citra",
        "custom-sdmc",
        &extra(&[&n3ds("E/Mattèo 3DS", "00030700")]),
    );
    check_in(
        "citra",
        "linux-azahar-flatpak",
        &extra(&[&n3ds(
            "home/.var/app/org.azahar_emu.Azahar/data/azahar-emu/sdmc",
            "00030700",
        )]),
    );
}

/// 990 names of the 3DS database are on two lines; 4.0 shows one line
/// (as for Switch).
#[test]
fn differs_from_3x_citra_multi_line_names() {
    check_in(
        "citra",
        "names",
        &[Expected {
            renamed: vec![(
                format!("<ROOT>/{}", n3ds("appdata/Citra/sdmc", "00033500")),
                "The Legend of Zelda™: Ocarina of Time™ 3D",
            )],
            ..Expected::default()
        }],
    );
}

/// 3.x never backed up a game's extra data (`extdata`: `StreetPass`,
/// downloads, photos). 4.0 puts the folder whose id is the game's unique
/// id (`00030100` → `00000301`) in the same profile as the save. A folder
/// with another id (`00030700` is a title id, not a unique id; `00000999`
/// is no listed game's) is given to no game.
#[test]
fn differs_from_3x_citra_extdata_goes_with_the_save() {
    let base = format!("<ROOT>/appdata/Citra/sdmc/Nintendo 3DS/{Z32}/{Z32}");
    let icarus = format!("{base}/title/00040000/00030100/data/00000001");
    check_in(
        "citra",
        "extdata",
        &[Expected {
            more_paths: vec![(
                icarus.clone(),
                vec![icarus, format!("{base}/extdata/00000000/00000301")],
            )],
            ..Expected::default()
        }],
    );
}

const DOLPHIN_APPDATA: &str = "appdata/Dolphin Emulator";
const WII: &str = "Wii/title/00010000";

#[test]
fn dolphin_same_as_3x() {
    same_and_all_checked(
        "dolphin",
        &["appdata-gci", "registry-and-documents"],
        &[
            "portable-user-wii",
            "gc-banners-and-maker-letters",
            "moved-in-settings",
            "linux-xdg-flatpak",
        ],
    );
}

/// 3.x gave the finder the folder of the executable but checked for a
/// file, so the portable `User` folder next to Dolphin (`portable.txt`)
/// was never read. 4.0 reads it.
#[test]
fn differs_from_3x_dolphin_portable_user_folder() {
    let user = format!("emus/dolphin/User/{WII}");
    check_in(
        "dolphin",
        "portable-user-wii",
        &extra(&[&format!("{user}/524d4750"), &format!("{user}/52534250")]),
    );
    let (_, new) = run("dolphin", "portable-user-wii");
    let games = &new["scans"][0]["games"];
    assert_eq!(games[0]["name"], "52534250");
    assert_eq!(games[1]["name"], "Super Mario Galaxy");
    assert_eq!(
        games[1]["paths"][1],
        "<ROOT>/emus/dolphin/User/StateSaves/RMGP01.s01"
    );
}

/// The folders moved in Dolphin's settings (`Dolphin.ini`: the Wii NAND
/// root, the memory card folder of slot A) are read; 3.x never read the
/// file. The region folder at the end of the card folder is replaced by
/// each region, as Dolphin does.
#[test]
fn differs_from_3x_dolphin_moved_in_settings() {
    check_in(
        "dolphin",
        "moved-in-settings",
        &extra(&[
            "E/Wii NAND/title/00010000/524d4750",
            "F/GC Cards/USA/01-GMSE-super_mario_sunshine.gci",
        ]),
    );
    check_in(
        "dolphin",
        "linux-xdg-flatpak",
        &extra(&["wii/title/00010000/52534250"]),
    );
}

/// A real `GameCube` banner has the names after the 96×32 picture
/// (`0x1820`, `0x1860`); 3.x read at `0x20`/`0x60`, inside the picture,
/// and showed the id. The maker code of a `.gci` name may be letters
/// (`8P-GM4E-…`, Sega): 3.x expected two digits, so the game code became
/// `8P-GM4` and the name kept the codes; 4.0 reads the game code from the
/// file itself and the name as Dolphin writes it.
#[test]
fn differs_from_3x_dolphin_gc_banners_and_maker_letters() {
    let (old, new) = run("dolphin", "gc-banners-and-maker-letters");
    let summary = |v: &Value| -> Vec<(String, String)> {
        v["scans"][0]["games"]
            .as_array()
            .expect("games")
            .iter()
            .map(|g| {
                (
                    g["id"].as_str().expect("id").to_owned(),
                    g["name"].as_str().expect("name").to_owned(),
                )
            })
            .collect()
    };
    assert_eq!(
        summary(&old),
        [
            ("8P-GM4".into(), "8P-GM4E-MarioKart Double Dash!!".into()),
            ("GALE01".into(), "GALE01".into()),
        ]
    );
    assert_eq!(
        summary(&new),
        [
            ("GM4E".into(), "MarioKart Double Dash!!".into()),
            ("GALE01".into(), "Super Smash Bros. Melee".into()),
        ]
    );
    let paths = |v: &Value| {
        v["scans"][0]["games"]
            .as_array()
            .expect("games")
            .iter()
            .map(|g| g["paths"].clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(paths(&new), paths(&old));
    assert!(
        paths(&new)[1][0]
            .as_str()
            .is_some_and(|p| p.ends_with(&format!("{DOLPHIN_APPDATA}/GC/USA/GALE01")))
    );
}

const CEMU_SAVES: &str = "appdata/Cemu/mlc01/usr/save/00050000";

#[test]
fn cemu_same_as_3x() {
    same_and_all_checked(
        "cemu",
        &["appdata", "legacy-settings-next-to-exe", "mlc-next-to-exe"],
        &[
            "portable-folder",
            "accounts-and-common",
            "appdata-settings-and-cache",
            "linux-xdg-flatpak",
            "wine-prefix",
            "not-cemu-folders",
        ],
    );
}

/// 3.x backed up only the first folder of `user/` (the first Wii U
/// account); the other accounts and `common` (data shared by every
/// account, where many games keep their save) were never backed up. 4.0
/// backs up all of them in the same profile. A `meta.xml` name on two
/// lines becomes one line.
#[test]
fn differs_from_3x_cemu_every_account_and_common() {
    let user = format!("<ROOT>/{CEMU_SAVES}/101c9500/user");
    check_in(
        "cemu",
        "accounts-and-common",
        &[Expected {
            renamed: vec![(
                format!("{user}/80000001"),
                "The Legend of Zelda Breath of the Wild",
            )],
            more_paths: vec![(
                format!("{user}/80000001"),
                vec![
                    format!("{user}/80000001"),
                    format!("{user}/80000002"),
                    format!("{user}/common"),
                ],
            )],
            ..Expected::default()
        }],
    );
}

/// 3.x stopped at the first storage folder and read `settings.xml` only
/// next to the executable. 4.0 searches every place Cemu uses: the
/// `portable` folder of Cemu 2 (first), the `settings.xml` in `AppData`
/// (where Cemu 2 writes it) with a moved storage folder, Flatpak, and the
/// Windows Cemu under Wine (3.x meant to, but never reached that code).
/// A game not installed in the storage folder gets its name from Cemu's
/// game list cache.
#[test]
fn differs_from_3x_cemu_every_storage_folder() {
    check_in(
        "cemu",
        "portable-folder",
        &extra(&["emus/cemu/portable/mlc01/usr/save/00050000/10145d00/user/80000001"]),
    );
    check_in(
        "cemu",
        "appdata-settings-and-cache",
        &extra(&["F/mlc/usr/save/00050000/10145d00/user/80000001"]),
    );
    if !fixture::skipped_on_this_host("cemu", "appdata-settings-and-cache") {
        let (_, new) = run("cemu", "appdata-settings-and-cache");
        assert_eq!(new["scans"][0]["games"][0]["name"], "Super Mario 3D World");
    }
    check_in(
        "cemu",
        "linux-xdg-flatpak",
        &extra(&[
            "home/.var/app/info.cemu.Cemu/data/Cemu/mlc01/usr/save/00050000/10145d00/user/80000001",
        ]),
    );
    check_in(
        "cemu",
        "wine-prefix",
        &extra(&[
            "home/.wine/drive_c/users/Public/AppData/Roaming/Cemu/mlc01/usr/save/00050000/101c9500/user/80000001",
        ]),
    );
}

/// 3.x also listed folders Cemu never reads: a copy of a save folder
/// (`101c9500 copia`, shown as a second game) and, when `00050000` was
/// missing, `usr/save/common` as if it held games. 4.0 lists only the
/// Wii U save folders (8 hex digits under `00050000`).
#[test]
fn differs_from_3x_cemu_only_real_save_folders() {
    let (old, new) = run("cemu", "not-cemu-folders");
    let ids = |v: &Value, scan: usize| -> Vec<String> {
        let mut ids: Vec<String> = v["scans"][scan]["games"]
            .as_array()
            .expect("games")
            .iter()
            .map(|g| g["id"].as_str().expect("id").to_owned())
            .collect();
        ids.sort();
        ids
    };
    assert_eq!(ids(&old, 0), ["101c9500", "101c9500 copia"]);
    assert_eq!(ids(&new, 0), ["101c9500"]);
    assert_eq!(
        new["scans"][0]["games"][0]["paths"],
        old["scans"][0]["games"]
            .as_array()
            .expect("games")
            .iter()
            .find(|g| g["id"] == "101c9500")
            .expect("3.x game")["paths"]
    );
    assert_eq!(ids(&old, 1), ["10143500"]);
    assert_eq!(ids(&new, 1), Vec::<String>::new());
}

#[test]
fn mgba_same_as_3x() {
    same_and_all_checked(
        "mgba",
        &["appdata-default"],
        &["savegame-path", "recent-roms", "portable", "linux"],
    );
}

/// 3.x looked in one folder only, and found the save folder chosen in the
/// settings under a key mGBA never writes (`savedir`; mGBA writes
/// `[ports.qt] savegamePath`, `src/core/config.c`). 4.0 reads every folder
/// mGBA's settings point at: the chosen save folder, the folders of the
/// recent ROMs (`qt.ini`, `[mru]`: saves sit next to the ROM by default),
/// the last ROM folder (3.x) and `saves` (3.x); and the portable copy
/// (`portable.ini` next to the executable) and Flatpak settings, which
/// 3.x never read.
#[test]
fn differs_from_3x_mgba_every_folder_of_the_settings() {
    check_in(
        "mgba",
        "savegame-path",
        &extra(&["GBA Saves/Metroid Fusion (USA).sav"]),
    );
    check_in(
        "mgba",
        "recent-roms",
        &extra(&["handheld/Kirby - Nightmare in Dream Land.sav"]),
    );
    check_in(
        "mgba",
        "portable",
        &extra(&["emus/mgba/battery/Mario Kart - Super Circuit.sav"]),
    );
    check_in(
        "mgba",
        "linux",
        &extra(&["home/flatpak saves/Minish Cap.sav"]),
    );
    if fixture::skipped_on_this_host("mgba", "savegame-path") {
        return;
    }
    let (_, new) = run("mgba", "savegame-path");
    let names: Vec<&str> = new["scans"][0]["games"]
        .as_array()
        .expect("games")
        .iter()
        .map(|g| g["name"].as_str().expect("name"))
        .collect();
    assert!(names.contains(&"Metroid Fusion"), "{names:?}");
}

#[test]
fn snes9x_same_as_3x() {
    same_and_all_checked(
        "snes9x",
        &["portable-saves", "appdata"],
        &["conf-sram-dir", "linux-gtk", "linux-flatpak"],
    );
}

/// 3.x never read Snes9x's settings file: a battery save folder moved in
/// the settings (Windows `snes9x.conf` next to the executable,
/// `[Settings\Win\Files] Dir:SRAM`; Linux `[Files] SRAMDirectory`) was not
/// found, nor saves next to the ROMs when that folder is empty (Linux:
/// `[Files] LastDirectory`, the last ROM folder). The 3.x folders are
/// still looked at.
#[test]
fn differs_from_3x_snes9x_settings_file() {
    check_in(
        "snes9x",
        "conf-sram-dir",
        &extra(&["SNES Battery/EarthBound.srm"]),
    );
    check_in(
        "snes9x",
        "linux-gtk",
        &extra(&["home/snes roms/F-Zero.srm"]),
    );
    check_in(
        "snes9x",
        "linux-flatpak",
        &extra(&["home/sram/Kirby Super Star.srm"]),
    );
}

#[test]
fn sameboy_same_as_3x() {
    same_and_all_checked(
        "sameboy",
        &["portable", "exe-subfolder"],
        &["rom-only", "prefs-bootrom", "documents-guess", "linux"],
    );
}

/// 3.x stopped at the first folder with saves; 4.0 lists the saves of
/// every folder it looks at (here `Documents\ROMs\GB` and
/// `%APPDATA%\SameBoy\Saves`). On Linux `SameBoy` keeps `prefs.bin` in
/// `~/.local/share/SameBoy` (`SDL_GetPrefPath`); 3.x read it only from
/// `~/.config/sameboy`, so the boot ROM folder (with its saves) was missed.
#[test]
fn differs_from_3x_sameboy_every_folder() {
    check_in(
        "sameboy",
        "documents-guess",
        &extra(&["appdata/SameBoy/Saves/Mega Man.sav"]),
    );
    check_in(
        "sameboy",
        "linux",
        &extra(&["home/handheld/boot roms/Link's Awakening.sav"]),
    );
}

/// A `.sav` and a `.srm` of the same game in one folder were two 3.x
/// entries with the same id (only one could become a profile). 4.0 makes
/// them one profile with both files.
#[test]
#[cfg_attr(not(windows), ignore = "Windows paths in the settings: Windows only")]
fn differs_from_3x_sameboy_one_profile_per_game() {
    let sav = "<ROOT>/GB ROMs/Zelda DX.sav".to_owned();
    let srm = "<ROOT>/GB ROMs/Zelda DX.srm".to_owned();
    check_in(
        "sameboy",
        "prefs-bootrom",
        &[Expected {
            more_paths: vec![(sav.clone(), vec![sav, srm.clone()])],
            merged: vec![srm],
            ..Expected::default()
        }],
    );
}

/// With no save anywhere, 3.x made "profiles" of the ROM files
/// (`Wario Land.gb`): the backup copied the game, not a save, and the
/// restore wrote the ROM back. 4.0 lists only save files.
#[test]
fn differs_from_3x_sameboy_no_rom_profiles() {
    let (old, new) = run("sameboy", "rom-only");
    assert_eq!(
        old["scans"][0]["games"][0]["paths"],
        serde_json::json!(["<ROOT>/emus/sameboy/Wario Land.gb"])
    );
    assert_eq!(new["scans"][0]["games"], serde_json::json!([]));
    assert_eq!(new["scans"][0]["key"], old["scans"][0]["key"]);
    assert_eq!(new["recognize"], old["recognize"]);
}
