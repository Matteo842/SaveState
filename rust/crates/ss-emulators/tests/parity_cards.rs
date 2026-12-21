//! Comparison with 3.x for the emulators whose saves are memory cards or
//! a disk image: PCSX2 (PS2), xemu (Xbox), `DuckStation` (PS1).
//!
//! `cargo xtask parity-emulators` ran the real 3.x code on the worlds of
//! `rust/tests/fixtures/emulators/<family>/cases.json` (cards and disks are
//! copies of the synthetic `ps2mc` and `xemu` fixtures) and saved what it
//! found in `rust/tests/parity/emulators/<family>/`. Same rule as
//! `parity.rs`: recognition identical, every save 3.x finds is found by
//! 4.0 with the same name, every other difference is a `differs_from_3x_*`
//! test below.
//!
//! A PCSX2 game is one folder of one card and an xemu game one title of
//! one disk, so a game is told apart by its first path plus the folder
//! (`save_dir`) or the title id, not by the path alone.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::Value;
use ss_emulators::fixture;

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
    let old: Value = serde_json::from_str(&std::fs::read_to_string(&old_path).expect("3.x result"))
        .expect("json");
    (old, new)
}

fn text<'a>(game: &'a Value, key: &str) -> &'a str {
    game[key].as_str().unwrap_or_default()
}

/// The key of a game: its first path, plus the folder on the card or the
/// title on the disk.
fn game_key(family: &str, game: &Value) -> String {
    let path = game["paths"][0].as_str().expect("path");
    match family {
        "pcsx2" => format!("{path}#{}", text(game, "save_dir").trim_end_matches('/')),
        "xemu" => format!("{path}#{}", text(game, "title_id")),
        _ => path.to_owned(),
    }
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// What 4.0 gives for a game 3.x found, from the 3.x values: the name and
/// paths stay; ids and labels are the 4.0 ones described in
/// `differs_from_3x_ids_and_labels`.
fn expected_new(family: &str, old: &Value, new: &Value) -> Value {
    let mut want = old.clone();
    let path = old["paths"][0].as_str().expect("path");
    match family {
        "pcsx2" => {
            let save_dir = text(old, "save_dir").trim_end_matches('/');
            let label = text(new, "label");
            assert!(
                label == file_name(path) || label.starts_with(&format!("{} (", file_name(path))),
                "{path}: label {label}"
            );
            want["save_dir"] = Value::from(save_dir);
            want["title_id"] = Value::from(save_dir);
            want["label"] = Value::from(label);
            want["id"] = Value::from(format!("{save_dir}_{label}"));
        }
        "xemu" => {
            want["label"] = Value::from("");
        }
        _ => {
            let stem = file_name(path)
                .rsplit_once('.')
                .map_or(path, |(stem, _)| stem);
            want["title_id"] = Value::from(stem);
            want["label"] = Value::from("");
            want["id"] = Value::from(stem);
        }
    }
    want
}

/// Checks a world: recognition identical; every 3.x game found by 4.0 as
/// [`expected_new`] says; the games only 4.0 finds are exactly the ones on
/// `extra_paths` (each of them gives at least one).
fn check(family: &str, name: &str, extra_paths: &[&str]) {
    if fixture::skipped_on_this_host(family, name) {
        return;
    }
    let (old, new) = run(family, name);
    assert_eq!(new["recognize"], old["recognize"], "{name}: recognition");
    let old_scans = old["scans"].as_array().expect("scans");
    let new_scans = new["scans"].as_array().expect("scans");
    assert_eq!(old_scans.len(), new_scans.len());
    for (o, n) in old_scans.iter().zip(new_scans) {
        assert_eq!(n["key"], o["key"], "{name}: emulator key");
        let by_key = |games: &Value| -> BTreeMap<String, Value> {
            games
                .as_array()
                .expect("games")
                .iter()
                .map(|g| (game_key(family, g), g.clone()))
                .collect()
        };
        let old_games = by_key(&o["games"]);
        let mut new_games = by_key(&n["games"]);
        for (key, old_game) in &old_games {
            let new_game = new_games
                .remove(key)
                .unwrap_or_else(|| panic!("{name}: 4.0 misses the 3.x save {key}"));
            assert_eq!(
                new_game,
                expected_new(family, old_game, &new_game),
                "{name}: {key}"
            );
        }
        for (key, game) in &new_games {
            let path = game["paths"][0].as_str().expect("path");
            assert!(
                extra_paths.iter().any(|p| path == format!("<ROOT>/{p}")),
                "{name}: unexpected 4.0 save {key}"
            );
        }
        for path in extra_paths {
            assert!(
                new_games
                    .values()
                    .any(|g| g["paths"][0] == format!("<ROOT>/{path}")),
                "{name}: 4.0 finds nothing in {path}"
            );
        }
    }
}

/// Every world of `family` is in one of the lists.
fn all_checked(family: &str, checked: &[&str]) {
    let mut names: Vec<String> = worlds(family)
        .iter()
        .map(|w| w["name"].as_str().expect("name").to_owned())
        .collect();
    let mut checked: Vec<String> = checked.iter().map(|&n| n.to_owned()).collect();
    names.sort();
    checked.sort();
    assert_eq!(names, checked, "{family}: worlds without a test");
}

// --- PCSX2 ---------------------------------------------------------------

const PCSX2_SAME_AS_3X: [&str; 3] = ["documents-default", "dropped-card-folder", "linux-config"];

#[test]
fn pcsx2_same_as_3x() {
    for name in PCSX2_SAME_AS_3X {
        check("pcsx2", name, &[]);
    }
}

#[test]
fn pcsx2_every_world_is_checked() {
    let mut all = PCSX2_SAME_AS_3X.to_vec();
    all.extend(["portable", "settings-card-folder", "linux-flatpak"]);
    all_checked("pcsx2", &all);
}

/// 3.x got the executable's folder and looked for `.ps2` files right
/// there, so a portable PCSX2 (`portable.ini`, cards in `memcards/`) was
/// never found. 4.0 uses the data folder as PCSX2 does.
#[test]
fn differs_from_3x_pcsx2_portable() {
    check("pcsx2", "portable", &["emus/pcsx2/memcards/Mcd001.ps2"]);
}

/// 3.x read only `PCSX2_ui.ini` keys that no PCSX2 writes
/// (`MemoryCardA`/`B`), so a card folder moved in the settings was never
/// found. 4.0 reads `PCSX2.ini` `[Folders] MemoryCards` and the slot
/// cards; the default `memcards` folder (where 3.x looked) is still
/// listed.
#[test]
#[cfg_attr(not(windows), ignore = "Windows paths in the settings: Windows only")]
fn differs_from_3x_pcsx2_card_folder_from_settings() {
    check(
        "pcsx2",
        "settings-card-folder",
        &["PS2 Cards/Mcd001.ps2", "Other/Slot2.ps2"],
    );
}

/// 3.x on Linux looked only in `~/.config/PCSX2`; the Flatpak build keeps
/// its data in `~/.var/app/net.pcsx2.PCSX2/config/PCSX2`.
#[test]
fn differs_from_3x_pcsx2_linux_flatpak() {
    check(
        "pcsx2",
        "linux-flatpak",
        &["home/.var/app/net.pcsx2.PCSX2/config/PCSX2/memcards/Mcd001.ps2"],
    );
}

/// The profile of a PCSX2 game backs up only its folder on the card. 3.x
/// stored `save_dir` but wrote `emulator: "pcsx2"`, and its card handler
/// runs only for `"PCSX2"`: the whole card was backed up and restored
/// (other games' saves on it went back in time). 4.0 writes the profile
/// the card handler reads (`EmulatorSave::Pcsx2Memcard`).
#[test]
fn differs_from_3x_pcsx2_profile_is_one_folder() {
    let world = &worlds("pcsx2")[0];
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path().join("w01");
    fixture::build_world(world, &root).expect("build world");
    let emulators = ss_emulators::Emulators::new(fixture::context(world, &root));
    let exe = root.join("emus/pcsx2/pcsx2-qt.exe");
    let ss_emulators::EmulatorScan::Games(games) =
        emulators.find_profiles("pcsx2", exe.to_str().expect("utf-8"))
    else {
        panic!("pcsx2 is ported");
    };
    let game = games
        .iter()
        .find(|g| g.title_id == "BASLUS-20001SAVE")
        .expect("listed");
    assert_eq!(
        game.to_save(),
        ss_model::EmulatorSave::Pcsx2Memcard {
            card: root.join("home/Documents/PCSX2/memcards/Mcd001.ps2"),
            save_dir: "BASLUS-20001SAVE".into(),
        }
    );
}

// --- xemu ------------------------------------------------------------------

const XEMU_SAME_AS_3X: [&str; 7] = [
    "portable",
    "appdata-relative",
    "portable-wins",
    "unreadable-disk",
    "linux-xdg-data",
    "linux-flatpak",
    "linux-config",
];

/// Same disk, titles and names as 3.x in every world (the label is `""`
/// where 3.x had none).
#[test]
fn xemu_same_as_3x() {
    for name in XEMU_SAME_AS_3X {
        check("xemu", name, &[]);
    }
}

#[test]
fn xemu_every_world_is_checked() {
    all_checked("xemu", &XEMU_SAME_AS_3X);
}

// --- DuckStation -----------------------------------------------------------

const DUCKSTATION_SAME_AS_3X: [&str; 1] = ["documents"];

#[test]
fn duckstation_same_as_3x() {
    for name in DUCKSTATION_SAME_AS_3X {
        check("duckstation", name, &[]);
    }
}

#[test]
fn duckstation_every_world_is_checked() {
    let mut all = DUCKSTATION_SAME_AS_3X.to_vec();
    all.extend(["portable", "localappdata", "settings-card-folder", "linux"]);
    all_checked("duckstation", &all);
}

/// 3.x ignored the executable and looked only in `Documents`: a portable
/// `DuckStation` (`portable.txt`) was never found. 4.0 lists the portable
/// cards and still the ones in `Documents`.
#[test]
fn differs_from_3x_duckstation_portable() {
    check(
        "duckstation",
        "portable",
        &["emus/duckstation/memcards/shared_card_1.mcd"],
    );
}

/// Newer `DuckStation` builds keep their data in `%LOCALAPPDATA%`; 3.x did
/// not look there.
#[test]
fn differs_from_3x_duckstation_localappdata() {
    check(
        "duckstation",
        "localappdata",
        &["localappdata/DuckStation/memcards/Crash Bandicoot (USA)_1.mcd"],
    );
}

/// 3.x did not read `settings.ini`: a card folder moved there
/// (`[MemoryCards] Directory`) or a slot card kept elsewhere (`Card2Path`)
/// was never found. The default `memcards` (where 3.x looked) is still
/// listed.
#[test]
#[cfg_attr(not(windows), ignore = "Windows paths in the settings: Windows only")]
fn differs_from_3x_duckstation_card_folder_from_settings() {
    check(
        "duckstation",
        "settings-card-folder",
        &[
            "PS1 Cards/Spyro the Dragon (USA)_1.mcd",
            "Elsewhere/slot 2.mcd",
        ],
    );
}

/// 3.x on Linux took only the first folder that exists, and put the
/// Flatpak config folder first (here it found only Tekken 3); 4.0 lists
/// every one: `~/.local/share/duckstation` (where `DuckStation` writes) and
/// the Flatpak data folder too.
#[test]
fn differs_from_3x_duckstation_linux_every_folder() {
    check(
        "duckstation",
        "linux",
        &[
            "home/.local/share/duckstation/memcards/shared_card_1.mcd",
            "home/.var/app/org.duckstation.DuckStation/data/duckstation/memcards/Metal Gear Solid (USA)_1.mcd",
        ],
    );
}

// --- ids and labels --------------------------------------------------------

/// The list ids are the 4.0 ones (an id only tells the rows of the list
/// apart; no backup reads it):
/// - PCSX2: 3.x `pcsx2_<card>_<folder>` becomes `<folder>_<card file>`,
///   with the title id = the folder on the card and the label = the card
///   file, so the same save on two cards is one game with two cards to
///   choose from (3.x showed two rows with the same name, and the second
///   profile was skipped as "already there");
/// - `DuckStation`: 3.x `duckstation_<cleaned name>` becomes the file name
///   without `.mcd` (as mGBA, `SameBoy`, Snes9x).
///
/// Checked world by world in `check`; here one of each, spelled out.
#[test]
fn differs_from_3x_ids_and_labels() {
    let (old, new) = run("pcsx2", "documents-default");
    let pick = |v: &Value, id: &str| {
        v["scans"][0]["games"]
            .as_array()
            .expect("games")
            .iter()
            .find(|g| g["id"] == id)
            .cloned()
            .unwrap_or_else(|| panic!("no {id}"))
    };
    let old_game = pick(&old, "pcsx2_Mcd002_nestsave");
    let new_game = pick(&new, "NESTSAVE_Mcd002.ps2");
    assert_eq!(new_game["name"], old_game["name"]);
    assert_eq!(new_game["title_id"], "NESTSAVE");
    assert_eq!(new_game["label"], "Mcd002.ps2");
    // The copy of the same card is the same game on another card.
    let copy = pick(&new, "NESTSAVE_Copy.ps2");
    assert_eq!(copy["title_id"], new_game["title_id"]);

    let (old, new) = run("duckstation", "documents");
    let old_game = pick(&old, "duckstation_shared_card_1");
    let new_game = pick(&new, "shared_card_1");
    assert_eq!(new_game["name"], old_game["name"]);
    assert_eq!(new_game["name"], "shared card 1");
}
