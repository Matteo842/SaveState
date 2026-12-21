//! Comparison with 3.x for `DeSmuME` (Nintendo DS).
//!
//! `cargo xtask parity-emulators` ran the real 3.x code on the worlds of
//! `rust/tests/fixtures/emulators/desmume/cases.json` and saved what it
//! found in `rust/tests/parity/emulators/desmume/`. Same rule as
//! `parity.rs`: recognition identical, every save 3.x finds is backed up
//! by 4.0 with the same name, every other difference is a
//! `differs_from_3x_*` test.
//!
//! `DeSmuME` writes one file per game (`<ROM name>.dsv`), so a 3.x entry
//! and a 4.0 entry are both one file.

use std::path::{Path, PathBuf};

use serde_json::Value;
use ss_emulators::fixture;

const FAMILY: &str = "desmume";
/// The default battery folder, `.\Battery` next to the executable.
const BATTERY: &str = "emus/desmume/Battery";
/// `%APPDATA%\DeSmuME` of the Windows worlds.
const APPDATA: &str = "appdata/DeSmuME";

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

fn worlds() -> Vec<Value> {
    let path = workspace().join(format!("tests/fixtures/emulators/{FAMILY}/cases.json"));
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
    let old_path = workspace().join(format!("tests/parity/emulators/{FAMILY}/{name}.json"));
    let old: Value = serde_json::from_str(&std::fs::read_to_string(&old_path).expect("3.x result"))
        .expect("json");
    (old, new)
}

/// One 4.0 entry: shown name, files.
type Game = (&'static str, Vec<String>);

/// What 4.0 shows for the dropped executable, and how it differs from 3.x.
#[derive(Default)]
struct Scan {
    /// Every 4.0 entry, in order.
    games: Vec<Game>,
    /// 3.x entries that are not `DeSmuME` saves: 4.0 leaves them out.
    not_saves: Vec<String>,
    /// First files of 4.0 entries whose name differs from the 3.x one.
    renamed: Vec<String>,
}

fn strs(value: &Value) -> Vec<String> {
    value
        .as_array()
        .expect("array")
        .iter()
        .map(|v| v.as_str().expect("text").to_owned())
        .collect()
}

fn check(name: &str, want: &Scan) {
    if fixture::skipped_on_this_host(FAMILY, name) {
        return;
    }
    let (old, new) = run(name);
    assert_eq!(new["recognize"], old["recognize"], "{name}: recognition");
    let old_scans = old["scans"].as_array().expect("scans");
    let new_scans = new["scans"].as_array().expect("scans");
    assert_eq!((old_scans.len(), new_scans.len()), (1, 1), "{name}: scans");
    let (o, n) = (&old_scans[0], &new_scans[0]);
    assert_eq!(n["key"], o["key"], "{name}: emulator key");
    let new_games = n["games"].as_array().expect("games");
    let got: Vec<(String, Vec<String>)> = new_games
        .iter()
        .map(|g| {
            // Every 4.0 entry: no folder label, id = title id = save name.
            assert_eq!(g["label"], "", "{name}: label");
            assert_eq!(g["id"], g["title_id"], "{name}: id");
            (
                g["name"].as_str().expect("name").to_owned(),
                strs(&g["paths"]),
            )
        })
        .collect();
    let expected: Vec<(String, Vec<String>)> = want
        .games
        .iter()
        .map(|(n, p)| ((*n).to_owned(), p.clone()))
        .collect();
    assert_eq!(got, expected, "{name}: 4.0 entries");
    // Every 3.x save is backed up by a 4.0 entry, with the same name.
    let mut covering = Vec::new();
    for old_game in o["games"].as_array().expect("games") {
        let save = old_game["paths"][0].as_str().expect("path");
        let found = new_games
            .iter()
            .find(|g| strs(&g["paths"]).iter().any(|file| file == save));
        if want.not_saves.iter().any(|s| s == save) {
            assert!(found.is_none(), "{name}: {save} is not a save");
            continue;
        }
        let found = found.unwrap_or_else(|| panic!("{name}: 4.0 misses {save}"));
        let first = found["paths"][0].as_str().expect("path").to_owned();
        if !want.renamed.contains(&first) {
            assert_eq!(found["name"], old_game["name"], "{name}: name of {save}");
        }
        covering.push(first);
    }
    for path in &want.renamed {
        assert!(
            covering.contains(path),
            "{name}: renamed {path} is not a 3.x save"
        );
    }
    for path in &want.not_saves {
        assert!(
            o["games"]
                .as_array()
                .expect("games")
                .iter()
                .any(|g| g["paths"][0] == path.as_str()),
            "{name}: {path} is not a 3.x entry"
        );
    }
}

/// `<ROOT>/<dir>/<game>.dsv`.
fn dsv(dir: &str, game: &str) -> Vec<String> {
    vec![format!("<ROOT>/{dir}/{game}.dsv")]
}

/// Every world is checked by one test below.
#[test]
fn every_world_is_checked() {
    let checked = [
        "portable",
        "appdata",
        "ini-absolute",
        "ini-relative",
        "names",
        "two-regions",
        "same-save-two-folders",
        "linux",
        "linux-flatpak",
    ];
    for world in worlds() {
        let name = world["name"].as_str().expect("name");
        assert!(checked.contains(&name), "world {name} is not checked");
    }
}

/// The default battery folder next to the executable (`.\Battery`, no
/// `desmume.ini`) and the 3.x `%APPDATA%\DeSmuME\Battery|Saves`: the same
/// saves under the same names. The copy `.dsv.bak`, a no$gba `.sav`,
/// `desktop.ini` and save states are not saves, in 3.x neither. The
/// recognition (also of the folder) is identical.
#[test]
fn desmume_same_as_3x() {
    check(
        "portable",
        &Scan {
            games: vec![
                ("Mario Kart DS", dsv(BATTERY, "Mario Kart DS (USA)")),
                (
                    "Professor Layton and the Curious Village",
                    dsv(BATTERY, "Professor Layton and the Curious Village (Europe)"),
                ),
            ],
            ..Scan::default()
        },
    );
    check(
        "appdata",
        &Scan {
            games: vec![
                (
                    "Animal Crossing - Wild World",
                    dsv(
                        &format!("{APPDATA}/Battery"),
                        "Animal Crossing - Wild World (USA)",
                    ),
                ),
                (
                    "Kirby - Canvas Curse",
                    dsv(&format!("{APPDATA}/Saves"), "Kirby - Canvas Curse (USA)"),
                ),
            ],
            ..Scan::default()
        },
    );
}

/// `DeSmuME` keeps its battery folder in `desmume.ini` next to the
/// executable (`[PathSettings] Battery`, written in UTF-16 by
/// `WritePrivateProfileStringW`; Config > Path Settings). 3.x never read
/// it: a folder picked there (here `saves\nds`, or `.\Saves\DS` relative
/// to the executable) was never found. 4.0 reads it; the 3.x folders are
/// still looked at (`Battery` keeps Metroid). The ROM folder (`Roms`) is
/// not looked at.
#[test]
fn differs_from_3x_desmume_battery_folder_of_desmume_ini() {
    check(
        "ini-absolute",
        &Scan {
            games: vec![(
                "Pokemon HeartGold",
                dsv("saves/nds", "Pokemon HeartGold (USA)"),
            )],
            ..Scan::default()
        },
    );
    check(
        "ini-relative",
        &Scan {
            games: vec![
                (
                    "The World Ends with You",
                    dsv("emus/desmume/Saves/DS", "The World Ends with You (USA)"),
                ),
                (
                    "Metroid Prime Hunters",
                    dsv(BATTERY, "Metroid Prime Hunters (USA)"),
                ),
            ],
            ..Scan::default()
        },
    );
}

/// 3.x had its own name rule for `DeSmuME`: only one region (`(USA)`) or
/// language list (`(En,Fr)`) at the very end was removed, so `(USA)
/// (Rev 1)` and `(USA, Australia)` stayed in the name, and
/// `(Europe) (En,Fr,De,Es,It)` lost only the languages; `_` stayed. 4.0
/// cleans the name as for the other emulators that name saves after the
/// ROM (mGBA, Snes9x, Mednafen: everything from the first bracket, `_`
/// as spaces).
#[test]
fn differs_from_3x_desmume_names_like_other_rom_emulators() {
    let mk = dsv(BATTERY, "Mario Kart DS (USA, Australia)");
    let nsmb = dsv(BATTERY, "New Super Mario Bros. (Europe) (En,Fr,De,Es,It)");
    let pt = dsv(BATTERY, "Pokemon - Platinum Version (USA) (Rev 1)");
    let sm = dsv(BATTERY, "Super_Mario_64_DS");
    check(
        "names",
        &Scan {
            games: vec![
                ("Mario Kart DS", mk.clone()),
                ("New Super Mario Bros", nsmb.clone()),
                ("Pokemon - Platinum Version", pt.clone()),
                ("Super Mario 64 DS", sm.clone()),
            ],
            renamed: vec![mk[0].clone(), nsmb[0].clone(), pt[0].clone(), sm[0].clone()],
            ..Scan::default()
        },
    );
}

/// Two ROMs of one game (USA and Europe) have two saves. 3.x showed both
/// as "Pokemon Platinum", and only one could become a profile (the
/// profile name was taken). 4.0 keeps the whole ROM name for both.
#[test]
fn differs_from_3x_desmume_two_regions_of_a_game() {
    let eu = dsv(BATTERY, "Pokemon Platinum (Europe)");
    let us = dsv(BATTERY, "Pokemon Platinum (USA)");
    check(
        "two-regions",
        &Scan {
            games: vec![
                ("Pokemon Platinum (Europe)", eu.clone()),
                ("Pokemon Platinum (USA)", us.clone()),
            ],
            renamed: vec![eu[0].clone(), us[0].clone()],
            ..Scan::default()
        },
    );
}

/// The same save name in `DeSmuME`'s battery folder and in the 3.x
/// `%APPDATA%\DeSmuME\Battery`: `DeSmuME` uses only the one of its battery
/// folder. 3.x listed both with the same name (only one could become a
/// profile); 4.0 lists the one `DeSmuME` uses, as for the other emulators.
#[test]
fn differs_from_3x_desmume_same_save_in_two_folders() {
    let (old, new) = run("same-save-two-folders");
    let old_paths: Vec<&Value> = old["scans"][0]["games"]
        .as_array()
        .expect("games")
        .iter()
        .map(|g| &g["paths"][0])
        .collect();
    assert_eq!(
        old_paths,
        [
            "<ROOT>/emus/desmume/Battery/Nintendogs (USA).dsv",
            "<ROOT>/appdata/DeSmuME/Battery/Nintendogs (USA).dsv",
        ]
    );
    assert_eq!(new["recognize"], old["recognize"]);
    let games = new["scans"][0]["games"].as_array().expect("games");
    assert_eq!(games.len(), 1);
    assert_eq!(games[0]["name"], "Nintendogs");
    assert_eq!(
        games[0]["paths"],
        serde_json::json!(["<ROOT>/emus/desmume/Battery/Nintendogs (USA).dsv"])
    );
}

/// On Linux the GTK and CLI builds keep the saves straight in
/// `$XDG_CONFIG_HOME/desmume` (default `~/.config/desmume`; `path.cpp`
/// `LoadModulePath`), not in a `Battery` sub-folder; the Flatpak
/// (`org.desmume.DeSmuME`) in `~/.var/app/<id>/config/desmume`. 3.x looked
/// only in `Battery` and `saves` below them: still looked at, the real
/// folders are added. Save states (`.ds0`) and `config.cfg` are not saves.
/// With `XDG_CONFIG_HOME` set, `~/.config/desmume` is not `DeSmuME`'s folder
/// (Tetris there is not listed).
#[test]
fn differs_from_3x_desmume_linux_config_folder() {
    let dq = dsv("home/.config/desmume/Battery", "Dragon Quest IX (Japan)");
    check(
        "linux",
        &Scan {
            games: vec![
                (
                    "Chrono Trigger",
                    dsv("home/.config/desmume", "Chrono Trigger (USA)"),
                ),
                ("Dragon Quest IX", dq),
            ],
            ..Scan::default()
        },
    );
    check(
        "linux-flatpak",
        &Scan {
            games: vec![
                (
                    "Picross DS",
                    dsv("xdg-config/desmume", "Picross DS (Europe)"),
                ),
                (
                    "Elite Beat Agents",
                    dsv(
                        "home/.var/app/org.desmume.DeSmuME/config/desmume",
                        "Elite Beat Agents (USA)",
                    ),
                ),
            ],
            ..Scan::default()
        },
    );
}
