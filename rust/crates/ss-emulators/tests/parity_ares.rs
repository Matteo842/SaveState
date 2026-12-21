//! Comparison with 3.x for ares (many systems).
//!
//! `cargo xtask parity-emulators` ran the real 3.x code on the worlds of
//! `rust/tests/fixtures/emulators/ares/cases.json` and saved what it found
//! in `rust/tests/parity/emulators/ares/`. Same rule as `parity.rs`:
//! recognition identical, every save 3.x finds is backed up by 4.0 with the
//! same id, every other difference is a `differs_from_3x_*` test.
//!
//! A 3.x entry and a 4.0 entry are both the save files of one game in one
//! system folder; 4.0 may have more files in it (endings 3.x did not
//! know). `saves_path_not_set` is true when the GUI asks the user to set
//! the saves folder in ares (3.x: its finder returned `None`).
//!
//! Names: 3.x listed `<game> (<system>)`, but the profile it made was
//! named after its second step (the games of one system): `<game>`. 4.0
//! lists every system at once with that name, so a 4.0 name is the 3.x
//! one without the system, unless listed in `renamed`.

use std::path::{Path, PathBuf};

use serde_json::Value;
use ss_emulators::fixture;

const FAMILY: &str = "ares";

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

/// What 4.0 shows for the dropped executable, and how it differs from 3.x.
#[derive(Default)]
struct Scan {
    /// The GUI asks to set the saves folder (no game list).
    not_set: bool,
    /// 3.x asked it when 4.0 does not, or the other way round.
    not_set_differs: bool,
    /// Every 4.0 entry in order: shown name and files (relative to the
    /// world's root).
    games: Vec<(&'static str, Vec<&'static str>)>,
    /// Files of 3.x entries that are not ares saves: 4.0 leaves them out.
    not_saves: Vec<&'static str>,
    /// First files of 3.x entries whose 4.0 name is not the 3.x name
    /// without the system.
    renamed: Vec<&'static str>,
}

fn root_rel(path: &str) -> String {
    format!("<ROOT>/{path}")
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
    assert_eq!(n["saves_path_not_set"], want.not_set, "{name}: not set");
    assert_eq!(
        o["saves_path_not_set"],
        want.not_set != want.not_set_differs,
        "{name}: not set in 3.x"
    );
    let new_games = n["games"].as_array().expect("games");
    let got: Vec<(String, Vec<String>)> = new_games
        .iter()
        .map(|g| {
            // Every 4.0 entry: no folder label, id = title id.
            assert_eq!(g["label"], "", "{name}: label");
            assert_eq!(g["id"], g["title_id"], "{name}: id");
            let paths = g["paths"].as_array().expect("paths");
            (
                g["name"].as_str().expect("name").to_owned(),
                paths
                    .iter()
                    .map(|p| p.as_str().expect("path").to_owned())
                    .collect(),
            )
        })
        .collect();
    let expected: Vec<(String, Vec<String>)> = want
        .games
        .iter()
        .map(|(n, files)| ((*n).to_owned(), files.iter().map(|f| root_rel(f)).collect()))
        .collect();
    assert_eq!(got, expected, "{name}: 4.0 entries");
    // Every 3.x save is backed up by a 4.0 entry, with the same id.
    let old_games = o["games"].as_array().expect("games");
    for old_game in old_games {
        let old_paths = old_game["paths"].as_array().expect("paths");
        let first = old_paths[0].as_str().expect("path");
        let found = new_games.iter().find(|g| {
            g["paths"]
                .as_array()
                .expect("paths")
                .contains(&old_paths[0])
        });
        if want.not_saves.iter().any(|s| root_rel(s) == first) {
            assert!(found.is_none(), "{name}: {first} is not an ares save");
            continue;
        }
        let found = found.unwrap_or_else(|| panic!("{name}: 4.0 misses {first}"));
        for path in old_paths {
            assert!(
                found["paths"].as_array().expect("paths").contains(path),
                "{name}: 4.0 misses {path}"
            );
        }
        assert_eq!(found["id"], old_game["id"], "{name}: id of {first}");
        let (new_name, old_name) = (
            found["name"].as_str().expect("name"),
            old_game["name"].as_str().expect("name"),
        );
        let same = new_name == old_name || old_name.starts_with(&format!("{new_name} ("));
        let renamed = want.renamed.iter().any(|r| root_rel(r) == first);
        assert_eq!(
            !same, renamed,
            "{name}: name of {first}: {old_name} → {new_name}"
        );
    }
    for file in want.renamed.iter().chain(&want.not_saves) {
        assert!(
            old_games
                .iter()
                .any(|g| g["paths"][0] == root_rel(file).as_str()),
            "{name}: {file} is not a 3.x entry"
        );
    }
}

/// Every world is checked by one test below.
#[test]
fn every_world_is_checked() {
    let checked = [
        "no-settings",
        "saves-empty",
        "saves-missing-key",
        "portable",
        "localappdata",
        "appdata",
        "exe-before-localappdata",
        "saves-folder-missing",
        "systems",
        "same-names",
        "no-final-slash",
        "broken-bml",
        "linux",
        "linux-config-3x",
    ];
    let names: Vec<String> = worlds()
        .iter()
        .map(|w| w["name"].as_str().expect("name").to_owned())
        .collect();
    assert_eq!(names, checked);
}

/// The 4.0 entries of the saves of every world (`Saves/...`): 3.x missed
/// Golden Sun (`.flash`) and Super Mario 64 (`.eeprom`).
fn common_games() -> Vec<(&'static str, Vec<&'static str>)> {
    vec![
        (
            "Crash Bandicoot",
            vec!["Saves/PlayStation/Crash Bandicoot (USA).card"],
        ),
        (
            "Golden Sun",
            vec!["Saves/Game Boy Advance/Golden Sun (USA, Europe).flash"],
        ),
        (
            "Phantasy Star IV",
            vec!["Saves/Mega Drive/Phantasy Star IV (USA).ram"],
        ),
        (
            "Pokemon - Gold Version",
            vec![
                "Saves/Game Boy/Pokemon - Gold Version (USA, Europe).ram",
                "Saves/Game Boy/Pokemon - Gold Version (USA, Europe).rtc",
            ],
        ),
        (
            "Super Mario 64",
            vec!["Saves/Nintendo 64/Super Mario 64 (USA).eeprom"],
        ),
        (
            "Super Mario World",
            vec!["Saves/Super Famicom/Super Mario World (USA).ram"],
        ),
    ]
}

/// The 3.x entries of the common saves, left out by 4.0 (see
/// `differs_from_3x_broken_settings_file_is_ignored`).
const COMMON_3X: [&str; 4] = [
    "Saves/PlayStation/Crash Bandicoot (USA).card",
    "Saves/Mega Drive/Phantasy Star IV (USA).ram",
    "Saves/Game Boy/Pokemon - Gold Version (USA, Europe).ram",
    "Saves/Super Famicom/Super Mario World (USA).ram",
];

/// No `settings.bml`, an empty `Saves` or none: ares writes next to the
/// ROMs; both ask to set the saves folder (the ROM folders are never
/// searched).
#[test]
fn no_saves_folder_asks_to_set_it() {
    let not_set = Scan {
        not_set: true,
        ..Scan::default()
    };
    for world in ["no-settings", "saves-empty", "saves-missing-key"] {
        check(world, &not_set);
    }
    // The settings next to the executable win, as in ares.
    check("exe-before-localappdata", &not_set);
}

/// The saves folder of `settings.bml`, next to the executable or in the
/// user folders, Linux `~/.local/share/ares`.
#[test]
fn saves_folder_of_the_settings() {
    for world in ["localappdata", "appdata", "linux"] {
        check(
            world,
            &Scan {
                games: common_games(),
                ..Scan::default()
            },
        );
    }
}

/// All the save files of a game are one entry; endings ares writes that
/// 3.x did not know (`.eeprom`, `.flash`, Controller Pak `.pak`) are in
/// it. Save states (`.bs1`, `.bsu`) and `desktop.ini` are not; a folder
/// that is not a system (`Shaders`) is not looked at.
#[test]
#[cfg_attr(not(windows), ignore = "Windows paths in the settings: Windows only")]
fn differs_from_3x_every_save_ending_of_ares() {
    let mut games = common_games();
    games.insert(
        2,
        (
            "Link's Awakening DX",
            vec!["Saves/Game Boy/Link's Awakening DX (USA).ram"],
        ),
    );
    games.insert(
        3,
        (
            "Mario Kart 64",
            vec![
                "Saves/Nintendo 64/Mario Kart 64 (USA).eeprom",
                "Saves/Nintendo 64/Mario Kart 64 (USA).pak",
            ],
        ),
    );
    check(
        "portable",
        &Scan {
            games,
            ..Scan::default()
        },
    );
}

/// 3.x asked to set the saves folder also when the folder set in ares
/// does not exist yet (nothing played since): the folder is set, so 4.0
/// says "no games found".
#[test]
fn differs_from_3x_missing_saves_folder_is_no_games() {
    check(
        "saves-folder-missing",
        &Scan {
            not_set_differs: true,
            ..Scan::default()
        },
    );
}

/// The folders ares really makes (`Mega CD`, `Atari 2600`, `Famicom Disk
/// System`, `Nintendo 64DD`, `WonderSwan Color`, ...: names with spaces)
/// and the console's own memory (`Mega CD.bram`, the saves of every Mega
/// CD game). Not saves: a folder ares does not make (`GameBoy`, in the
/// 3.x list), files at the top of the saves folder, the DIP switches
/// `.dip`.
#[test]
#[cfg_attr(not(windows), ignore = "Windows paths in the settings: Windows only")]
fn differs_from_3x_systems_of_ares() {
    check(
        "systems",
        &Scan {
            games: vec![
                (
                    "F-Zero X Expansion Kit",
                    vec!["Saves/Nintendo 64DD/F-Zero X Expansion Kit (Japan).disk"],
                ),
                (
                    "Final Fantasy",
                    vec!["Saves/WonderSwan Color/Final Fantasy (Japan).eeprom"],
                ),
                ("Kirby", vec!["Saves/Game Boy/Kirby (USA).srm"]),
                (
                    "Mario Adventure",
                    vec!["Saves/Famicom/Mario Adventure (USA).external.eeprom"],
                ),
                ("Mega CD", vec!["Saves/Mega CD/Mega CD.bram"]),
                ("Pitfall!", vec!["Saves/Atari 2600/Pitfall! (USA).eeprom"]),
                (
                    "SNK vs. Capcom",
                    vec!["Saves/Neo Geo Pocket Color/SNK vs. Capcom (World).sav"],
                ),
                ("WonderSwan", vec!["Saves/WonderSwan/WonderSwan.eeprom"]),
                ("Zelda", vec!["Saves/Famicom/Zelda (USA).ram"]),
                (
                    "Zelda no Densetsu",
                    vec![
                        "Saves/Famicom Disk System/Zelda no Densetsu (Japan).d1a",
                        "Saves/Famicom Disk System/Zelda no Densetsu (Japan).d1b",
                    ],
                ),
            ],
            not_saves: vec!["Saves/GameBoy/Old Game.sav", "Saves/loose.sav"],
            ..Scan::default()
        },
    );
}

/// Two games with the same name: the whole ROM name, then the system
/// (3.x: always the system, and its profile name was the same for both,
/// so only one could become a profile).
#[test]
#[cfg_attr(not(windows), ignore = "Windows paths in the settings: Windows only")]
fn differs_from_3x_same_names() {
    check(
        "same-names",
        &Scan {
            games: vec![
                ("Tetris (Famicom)", vec!["Saves/Famicom/Tetris.ram"]),
                ("Tetris (Game Boy)", vec!["Saves/Game Boy/Tetris.ram"]),
                (
                    "Zelda (Europe)",
                    vec!["Saves/Super Famicom/Zelda (Europe).ram"],
                ),
                ("Zelda (USA)", vec!["Saves/Game Boy/Zelda (USA).ram"]),
            ],
            renamed: vec![
                "Saves/Super Famicom/Zelda (Europe).ram",
                "Saves/Game Boy/Zelda (USA).ram",
            ],
            ..Scan::default()
        },
    );
}

/// A saves folder written by hand without the final `/`: ares joins the
/// system to it as text (`SavesGame Boy`), and writes there; 3.x looked
/// in `Saves/Game Boy`.
#[test]
#[cfg_attr(not(windows), ignore = "Windows paths in the settings: Windows only")]
fn differs_from_3x_saves_folder_joined_as_ares_does() {
    check(
        "no-final-slash",
        &Scan {
            games: vec![("Tetris", vec!["SavesGame Boy/Tetris (World).ram"])],
            not_saves: vec!["Saves/Game Boy/Tetris.ram"],
            ..Scan::default()
        },
    );
}

/// A `settings.bml` that is not valid BML: ares does not read it (it says
/// so and runs with its defaults, saving next to the ROMs); 3.x read the
/// `Saves` line anyway.
#[test]
fn differs_from_3x_broken_settings_file_is_ignored() {
    check(
        "broken-bml",
        &Scan {
            not_set: true,
            not_set_differs: true,
            not_saves: COMMON_3X.to_vec(),
            ..Scan::default()
        },
    );
}

/// Linux: ares keeps `settings.bml` in `~/.local/share/ares`; 3.x read
/// `~/.config/ares` first (a folder ares does not use) and showed the
/// saves of an old settings file there.
#[test]
fn differs_from_3x_linux_settings_in_the_data_folder() {
    check(
        "linux-config-3x",
        &Scan {
            games: common_games(),
            not_saves: vec!["OldSaves/Game Boy/Tetris.ram"],
            ..Scan::default()
        },
    );
}
