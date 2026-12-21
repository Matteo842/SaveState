//! Comparison with 3.x for Mednafen (many systems) and its window
//! Mednaffe.
//!
//! `cargo xtask parity-emulators` ran the real 3.x code on the worlds of
//! `rust/tests/fixtures/emulators/mednafen/cases.json` and saved what it
//! found in `rust/tests/parity/emulators/mednafen/`. Same rule as
//! `parity.rs`: recognition identical, every save 3.x finds is backed up
//! by 4.0 with the same name, every other difference is a
//! `differs_from_3x_*` test.
//!
//! A 3.x entry was every file with one name before the last extension; a
//! 4.0 entry is every save file of one game (`<ROM>.<hash>.0.mcr`,
//! `.1.mcr`, ...). So a 3.x save is "found" when each of its files is one
//! of the files of a 4.0 entry.

use std::path::{Path, PathBuf};

use serde_json::Value;
use ss_emulators::fixture;

const FAMILY: &str = "mednafen";
/// `sav` next to `mednafen.exe` of the Windows worlds.
const SAV: &str = "emus/mednafen/sav";

/// The fake game hashes of the fixtures (MD5 of short words).
const METROID: &str = "ad7c407f3ef75bb9a32ee1e75d3660b2";
const ZELDA: &str = "6006cd7b11193da30f24257bda8a2088";
const CRASH: &str = "dcaa9fd4f23aaf0c29f540becf35b46f";
const TEKKEN: &str = "f0469bd9863874c02e1e9a7e43255959";
const PANZER: &str = "e42810f4e86fb91c891256db2e7d67de";
const NIGHTS: &str = "e464f52dcb978889c8a485db2b255f49";
const FF7_1: &str = "9e3728144b3ccc5f985c5b0b60bc0aa6";
const FF7_2: &str = "7bbae28d8f5b087fa72f26006b647229";
const TETRIS_1: &str = "735eb38ed298bafa7ebea9eaf184a68d";
const TETRIS_2: &str = "bb18f07aa79873c47259340b73a2e698";
const SONIC: &str = "bb5459bf19132d4dc1340654c17331df";
const BOMBERMAN: &str = "9b05f329dc9db43d94f6c42edeacad70";
const CASTLEVANIA: &str = "413cfaf1b9027320c607480e4fb65732";
const MARIO: &str = "de2f15d014d40b93578d255e6221fd60";
const POKEMON: &str = "00bfc8c729f5d4d529a412b12c58ddd2";
const RIDGE: &str = "56c97903eddc9534396c7249d2e5aa1f";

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
    /// Files of 3.x entries that are not Mednafen saves: 4.0 leaves them
    /// out.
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
    // Every file of every 3.x entry is backed up by a 4.0 entry, with the
    // same name.
    let mut covering = Vec::new();
    let mut old_files = Vec::new();
    for old_game in o["games"].as_array().expect("games") {
        for save in strs(&old_game["paths"]) {
            old_files.push(save.clone());
            let found = new_games.iter().find(|g| strs(&g["paths"]).contains(&save));
            if want.not_saves.contains(&save) {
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
    }
    for path in &want.renamed {
        assert!(
            covering.contains(path),
            "{name}: renamed {path} is not a 3.x save"
        );
    }
    for path in &want.not_saves {
        assert!(old_files.contains(path), "{name}: {path} is not a 3.x file");
    }
}

/// `<ROOT>/<dir>/<rom>.<hash>.<ext>` for each extension (in name order).
fn files(dir: &str, rom: &str, hash: &str, exts: &[&str]) -> Vec<String> {
    exts.iter()
        .map(|ext| format!("<ROOT>/{dir}/{rom}.{hash}.{ext}"))
        .collect()
}

/// Every world is checked by one test below.
#[test]
fn every_world_is_checked() {
    let checked = [
        "portable",
        "psx-memory-cards",
        "saturn-many-files",
        "config-absolute-path",
        "config-relative-path",
        "old-config-09x",
        "other-files",
        "two-dumps",
        "mednafen-home",
        "system-override",
        "linux",
        "mednaffe-next-to-mednafen",
        "mednaffe-conf",
    ];
    for world in worlds() {
        let name = world["name"].as_str().expect("name");
        assert!(checked.contains(&name), "world {name} is not checked");
    }
}

/// The 3.x folders (`sav` next to the executable, `filesys.path_sav` of
/// `mednafen.cfg` absolute or relative, `mednafen-09x.cfg` alone) and
/// names: the same saves under the same names. With a `filesys.path_sav`
/// that exists, `sav` is not looked at (Gradius is not listed), as in 3.x
/// and Mednafen. The recognition (also of the folder) is identical.
#[test]
fn mednafen_same_as_3x() {
    check(
        "portable",
        &Scan {
            games: vec![
                (
                    "Legend of Zelda, The",
                    files(SAV, "Legend of Zelda, The (USA)", ZELDA, &["sav"]),
                ),
                ("Metroid", files(SAV, "Metroid (USA)", METROID, &["sav"])),
            ],
            ..Scan::default()
        },
    );
    check(
        "config-absolute-path",
        &Scan {
            games: vec![(
                "Sonic the Hedgehog",
                files(
                    "My Saves/Mednafen",
                    "Sonic the Hedgehog (USA, Europe)",
                    SONIC,
                    &["sav"],
                ),
            )],
            ..Scan::default()
        },
    );
    check(
        "config-relative-path",
        &Scan {
            games: vec![(
                "Bomberman '93",
                files(
                    "emus/mednafen/saves",
                    "Bomberman '93 (USA)",
                    BOMBERMAN,
                    &["sav"],
                ),
            )],
            ..Scan::default()
        },
    );
    check(
        "old-config-09x",
        &Scan {
            games: vec![(
                "Castlevania",
                files(
                    "emus/mednafen/old-saves",
                    "Castlevania (USA)",
                    CASTLEVANIA,
                    &["sav"],
                ),
            )],
            ..Scan::default()
        },
    );
}

/// The PS1 module writes one file per memory card, `<ROM>.<hash>.0.mcr`
/// and `.1.mcr` (`psx.cpp`: `%d.mcr`). 3.x cut only the last extension,
/// so each card was its own entry: two rows "Crash Bandicoot" (only one
/// could become a profile, the other card was lost), and for a ROM name
/// without brackets the hash and the card number stayed in the name
/// (`Tekken 3.f0469bd9….0`). 4.0: one entry per game with both cards,
/// name without hash.
#[test]
fn differs_from_3x_mednafen_memory_cards_are_one_game() {
    let tekken = files(SAV, "Tekken 3", TEKKEN, &["0.mcr", "1.mcr"]);
    check(
        "psx-memory-cards",
        &Scan {
            games: vec![
                (
                    "Crash Bandicoot",
                    files(SAV, "Crash Bandicoot (USA)", CRASH, &["0.mcr", "1.mcr"]),
                ),
                ("Tekken 3", tekken.clone()),
            ],
            renamed: vec![tekken[0].clone()],
            ..Scan::default()
        },
    );
}

/// The Saturn module writes the internal backup RAM (`.bkr`), the backup
/// RAM cartridge (`.bcr`) and the clock (`.smpc`) of a game with one name:
/// one game, as in 3.x (same name before the last extension).
#[test]
fn mednafen_saturn_files_are_one_game() {
    check(
        "saturn-many-files",
        &Scan {
            games: vec![
                (
                    "NiGHTS into Dreams",
                    files(SAV, "NiGHTS into Dreams (USA)", NIGHTS, &["bkr"]),
                ),
                (
                    "Panzer Dragoon Saga",
                    files(
                        SAV,
                        "Panzer Dragoon Saga (Europe) (Disc 1)",
                        PANZER,
                        &["bcr", "bkr", "smpc"],
                    ),
                ),
            ],
            ..Scan::default()
        },
    );
}

/// 3.x listed every file of the folder as a game (`desktop.ini`, notes)
/// and put save states (`.mcs`, kept in `mcs`, not `sav`, unless moved)
/// in the profile. 4.0 lists only the save files Mednafen writes.
#[test]
fn differs_from_3x_mednafen_only_save_files() {
    check(
        "other-files",
        &Scan {
            games: vec![(
                "Super Mario World",
                files(SAV, "Super Mario World (USA)", MARIO, &["srm"]),
            )],
            not_saves: vec![
                format!("<ROOT>/{SAV}/desktop.ini"),
                format!("<ROOT>/{SAV}/notes.txt"),
                format!("<ROOT>/{SAV}/Super Mario World (USA).{MARIO}.mcs"),
            ],
            ..Scan::default()
        },
    );
}

/// Two games whose names are the same once cleaned (the discs of one
/// game, each with its own memory cards; two dumps of one ROM) were two
/// rows with one name in 3.x, and only one could become a profile. 4.0
/// shows the whole ROM file name (`(Disc 1)`), and the start of the hash
/// when that is the same too.
#[test]
fn differs_from_3x_mednafen_same_name_twice() {
    let disc1 = files(SAV, "Final Fantasy VII (USA) (Disc 1)", FF7_1, &["0.mcr"]);
    let disc2 = files(SAV, "Final Fantasy VII (USA) (Disc 2)", FF7_2, &["0.mcr"]);
    let tetris1 = files(SAV, "Tetris", TETRIS_1, &["sav"]);
    let tetris2 = files(SAV, "Tetris", TETRIS_2, &["sav"]);
    check(
        "two-dumps",
        &Scan {
            games: vec![
                ("Final Fantasy VII (USA) (Disc 1)", disc1.clone()),
                ("Final Fantasy VII (USA) (Disc 2)", disc2.clone()),
                ("Tetris (735eb38e)", tetris1.clone()),
                ("Tetris (bb18f07a)", tetris2.clone()),
            ],
            renamed: vec![
                disc1[0].clone(),
                disc2[0].clone(),
                tetris1[0].clone(),
                tetris2[0].clone(),
            ],
            ..Scan::default()
        },
    );
}

/// Mednafen's base folder is `MEDNAFEN_HOME` when it is set
/// (`GetBaseDirectory`); 3.x looked only next to the executable and found
/// nothing. The GBA save and its EEPROM (`.sav`, `.eep`) are one game.
#[test]
fn differs_from_3x_mednafen_home_variable() {
    check(
        "mednafen-home",
        &Scan {
            games: vec![(
                "Pokemon - Emerald Version",
                files(
                    "medhome/sav",
                    "Pokemon - Emerald Version (USA)",
                    POKEMON,
                    &["eep", "sav"],
                ),
            )],
            ..Scan::default()
        },
    );
}

/// A system override file (`psx.cfg` next to `mednafen.cfg`) can move the
/// saves of that system (`LoadCommonPost` reads it when a game starts);
/// 3.x read only `mednafen.cfg`.
#[test]
fn differs_from_3x_mednafen_system_override() {
    check(
        "system-override",
        &Scan {
            games: vec![
                ("Metroid", files(SAV, "Metroid (USA)", METROID, &["sav"])),
                (
                    "Ridge Racer",
                    files(
                        "emus/mednafen/sav-psx",
                        "Ridge Racer (USA)",
                        RIDGE,
                        &["0.mcr"],
                    ),
                ),
            ],
            ..Scan::default()
        },
    );
}

/// On Linux (and macOS) Mednafen keeps everything in `~/.mednafen`; 3.x
/// looked next to the executable (`/usr/bin`) and found nothing.
#[test]
fn differs_from_3x_mednafen_linux_home() {
    let base = "home/.mednafen/sav";
    check(
        "linux",
        &Scan {
            games: vec![
                (
                    "Crash Bandicoot",
                    files(base, "Crash Bandicoot (USA)", CRASH, &["0.mcr"]),
                ),
                (
                    "Sonic the Hedgehog",
                    files(base, "Sonic the Hedgehog (USA, Europe)", SONIC, &["sav"]),
                ),
            ],
            ..Scan::default()
        },
    );
}

/// The list id of a game: 3.x `mednafen_<file name without the last
/// extension, lower case>` (one per file name, so the two cards of a PS1
/// game had two ids); 4.0 the save name Mednafen gave the game
/// (`<ROM>.<hash>`), the same as the title id. Only stored in the profile.
#[test]
fn differs_from_3x_mednafen_list_id() {
    let (old, new) = run("portable");
    let old_ids: Vec<&str> = old["scans"][0]["games"]
        .as_array()
        .expect("games")
        .iter()
        .map(|g| g["id"].as_str().expect("id"))
        .collect();
    let new_ids: Vec<&str> = new["scans"][0]["games"]
        .as_array()
        .expect("games")
        .iter()
        .map(|g| g["id"].as_str().expect("id"))
        .collect();
    assert_eq!(
        old_ids,
        [
            format!("mednafen_legend of zelda, the (usa).{ZELDA}"),
            format!("mednafen_metroid (usa).{METROID}"),
        ]
    );
    assert_eq!(
        new_ids,
        [
            format!("Legend of Zelda, The (USA).{ZELDA}"),
            format!("Metroid (USA).{METROID}"),
        ]
    );
}

/// Mednaffe next to `mednafen.exe` (its first place on Windows): the
/// Mednafen saves of that folder, as in 3.x (same finder).
#[test]
fn mednaffe_same_as_3x() {
    let dir = "emus/medn-1.32/sav";
    check(
        "mednaffe-next-to-mednafen",
        &Scan {
            games: vec![
                (
                    "Crash Bandicoot",
                    files(dir, "Crash Bandicoot (USA)", CRASH, &["0.mcr"]),
                ),
                ("Metroid", files(dir, "Metroid (USA)", METROID, &["sav"])),
            ],
            ..Scan::default()
        },
    );
}

/// Mednaffe in another folder keeps the folder of `mednafen.exe` the user
/// picked in its `mednaffe.conf` (`[GUI] MedBaseDir`); 3.x looked only
/// next to `mednaffe.exe` and found nothing.
#[test]
#[cfg_attr(not(windows), ignore = "Windows paths in the settings: Windows only")]
fn differs_from_3x_mednaffe_reads_its_mednafen_folder() {
    check(
        "mednaffe-conf",
        &Scan {
            games: vec![(
                "Sonic the Hedgehog",
                files(
                    "emus/medn-1.32/sav",
                    "Sonic the Hedgehog (USA, Europe)",
                    SONIC,
                    &["sav"],
                ),
            )],
            ..Scan::default()
        },
    );
}
