//! Comparison with 3.x for `RetroArch`.
//!
//! `cargo xtask parity-emulators` ran the real 3.x code on the worlds of
//! `rust/tests/fixtures/emulators/retroarch/cases.json` and saved what it
//! found in `rust/tests/parity/emulators/retroarch/`. 3.x first listed the
//! cores, then the games of the chosen core: the oracle opened every core
//! in turn, so its result is every profile 3.x could make, with `label` =
//! the core and `profile` = the profile name (`<core> - <game>`).
//!
//! Same rule as `parity.rs`: recognition identical, every save 3.x finds
//! is backed up by a 4.0 entry (a file, or the folder it is in) with the
//! same profile name, every other difference is a `differs_from_3x_*`
//! test. `saves_path_not_set` is true when the GUI asks the user to stop
//! writing saves next to the games (3.x never did).

use std::path::{Path, PathBuf};

use serde_json::Value;
use ss_emulators::fixture;

const FAMILY: &str = "retroarch";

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
    /// The GUI asks to stop saving next to the games (no game list).
    not_set: bool,
    /// Every 4.0 entry in order: profile name and files (relative to the
    /// program folder `emus/RetroArch-Win64`, or to the root with `/`).
    games: Vec<(&'static str, Vec<&'static str>)>,
    /// First files of 3.x entries 4.0 does not list (another folder is
    /// the one `RetroArch` uses).
    not_listed: Vec<&'static str>,
    /// First files of 3.x entries whose 4.0 profile name differs.
    renamed: Vec<&'static str>,
}

const PROGRAM: &str = "emus/RetroArch-Win64";

fn root_rel(path: &str) -> String {
    match path.strip_prefix('/') {
        Some(rest) => format!("<ROOT>/{rest}"),
        None => format!("<ROOT>/{PROGRAM}/{path}"),
    }
}

/// True when the 4.0 path `new` backs up the 3.x path `old` (the same
/// file, or a folder holding it).
fn covers(new: &str, old: &str) -> bool {
    new == old || old.starts_with(&format!("{new}/"))
}

fn paths(game: &Value) -> Vec<&str> {
    game["paths"]
        .as_array()
        .expect("paths")
        .iter()
        .map(|p| p.as_str().expect("path"))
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
    assert_eq!(o["saves_path_not_set"], false, "{name}: 3.x never asks");
    assert_eq!(n["saves_path_not_set"], want.not_set, "{name}: not set");
    let new_games = n["games"].as_array().expect("games");
    let got: Vec<(String, Vec<String>)> = new_games
        .iter()
        .map(|g| {
            (
                g["profile"].as_str().expect("profile").to_owned(),
                paths(g).into_iter().map(str::to_owned).collect(),
            )
        })
        .collect();
    let expected: Vec<(String, Vec<String>)> = want
        .games
        .iter()
        .map(|(n, files)| ((*n).to_owned(), files.iter().map(|f| root_rel(f)).collect()))
        .collect();
    assert_eq!(got, expected, "{name}: 4.0 entries");
    // Every 3.x save is backed up by a 4.0 entry with the same name.
    for old_game in o["games"].as_array().expect("games") {
        let old_paths = paths(old_game);
        let first = old_paths[0];
        let found = new_games.iter().find(|g| {
            paths(g).iter().any(|p| covers(p, first))
                && old_game.get("save_dir").is_none_or(|dir| {
                    g["save_dir"].as_str().map(|d| format!("{d}/"))
                        == dir.as_str().map(str::to_owned)
                })
        });
        if want.not_listed.iter().any(|s| root_rel(s) == first) {
            assert!(found.is_none(), "{name}: {first} is not listed by 4.0");
            continue;
        }
        let found = found.unwrap_or_else(|| panic!("{name}: 4.0 misses {first}"));
        for path in &old_paths {
            assert!(
                paths(found).iter().any(|p| covers(p, path)),
                "{name}: 4.0 misses {path}"
            );
        }
        let renamed = want.renamed.iter().any(|s| root_rel(s) == first);
        assert_eq!(
            found["profile"] != old_game["profile"],
            renamed,
            "{name}: profile of {first}: 4.0 {} 3.x {}",
            found["profile"],
            old_game["profile"]
        );
    }
    for listed in want.not_listed.iter().chain(&want.renamed) {
        assert!(
            o["games"]
                .as_array()
                .expect("games")
                .iter()
                .any(|g| paths(g)[0] == root_rel(listed)),
            "{name}: {listed} is not a 3.x entry"
        );
    }
}

#[test]
fn every_world_is_checked() {
    let mut names: Vec<String> = worlds()
        .iter()
        .map(|w| w["name"].as_str().expect("name").to_owned())
        .collect();
    names.sort();
    let mut checked = vec![
        "appdata-config",
        "config-3x-folder",
        "core-folder",
        "dreamcast-vmu",
        "linux-flatpak",
        "linux-native",
        "missing-saves-setting",
        "no-config",
        "not-sorted",
        "portable-default",
        "ps1-cards",
        "ps2-cards",
        "same-game-two-cores",
        "saves-next-to-roms",
        "sorted-by-rom-folder",
    ];
    checked.sort_unstable();
    assert_eq!(names, checked);
}

/// Same games and profile names as 3.x.
#[test]
fn same_as_3x() {
    check(
        "no-config",
        &Scan {
            games: vec![(
                "mGBA - Metroid Fusion (USA)",
                vec!["saves/mGBA/Metroid Fusion (USA).srm"],
            )],
            ..Scan::default()
        },
    );
    check(
        "missing-saves-setting",
        &Scan {
            games: vec![("Snes9x - Mario (USA)", vec!["saves/Snes9x/Mario (USA).srm"])],
            ..Scan::default()
        },
    );
    check(
        "not-sorted",
        &Scan {
            games: vec![(
                "RetroArch - Kirby (USA)",
                vec!["saves/Kirby (USA).srm", "states/Kirby (USA).state"],
            )],
            ..Scan::default()
        },
    );
    // The same game in three cores: three profiles; the GUI shows one
    // row with a choice of core.
    check(
        "same-game-two-cores",
        &Scan {
            games: vec![
                (
                    "Gambatte - Tetris (World)",
                    vec!["saves/Gambatte/Tetris (World).srm"],
                ),
                (
                    "SameBoy - Tetris (World)",
                    vec!["saves/SameBoy/Tetris (World).srm"],
                ),
                (
                    "mGBA - Tetris (World)",
                    vec!["saves/mGBA/Tetris (World).srm"],
                ),
            ],
            ..Scan::default()
        },
    );
    check(
        "linux-native",
        &Scan {
            games: vec![(
                "mGBA - Metroid Fusion (USA)",
                vec![
                    "/home/.config/retroarch/saves/mGBA/Metroid Fusion (USA).srm",
                    "/home/.config/retroarch/states/mGBA/Metroid Fusion (USA).state",
                ],
            )],
            ..Scan::default()
        },
    );
    check(
        "linux-flatpak",
        &Scan {
            games: vec![(
                "Genesis Plus GX - Sonic the Hedgehog (USA, Europe)",
                vec![
                    "/home/.var/app/org.libretro.RetroArch/config/retroarch/saves/Genesis Plus GX/Sonic the Hedgehog (USA, Europe).srm",
                ],
            )],
            ..Scan::default()
        },
    );
    // Every game on the LRPS2 shared card, as the PCSX2 port lists them.
    check(
        "ps2-cards",
        &Scan {
            games: ps2_card_games(),
            ..Scan::default()
        },
    );
}

fn ps2_card_games() -> Vec<(&'static str, Vec<&'static str>)> {
    let (_, new) = run("ps2-cards");
    let names: Vec<String> = new["scans"][0]["games"]
        .as_array()
        .expect("games")
        .iter()
        .map(|g| g["profile"].as_str().expect("profile").to_owned())
        .collect();
    names
        .into_iter()
        .map(|n| {
            let files = if n == "Snes9x - Mario (USA)" {
                vec!["saves/Snes9x/Mario (USA).srm"]
            } else {
                vec!["system/pcsx2/memcards/Mcd001.ps2"]
            };
            (&*n.leak(), files)
        })
        .collect()
}

/// 3.x made one profile per state file name: `Game.state1.png` was the
/// game `Game.state1`, `Game.state.auto` the game `Game.state`. 4.0 puts
/// every save file and save state of a ROM in the profile of that game.
#[test]
fn differs_from_3x_states_join_their_game() {
    check(
        "portable-default",
        &Scan {
            games: vec![
                ("RetroArch - Old Game", vec!["saves/Old Game.srm"]),
                (
                    "Snes9x - Only States (USA)",
                    vec!["states/Snes9x/Only States (USA).state"],
                ),
                (
                    "Gambatte - Pokemon - Gold Version (USA, Europe)",
                    vec![
                        "saves/Gambatte/Pokemon - Gold Version (USA, Europe).rtc",
                        "saves/Gambatte/Pokemon - Gold Version (USA, Europe).srm",
                    ],
                ),
                (
                    "Snes9x - Super Mario World (USA)",
                    vec![
                        "saves/Snes9x/Super Mario World (USA).srm",
                        "states/Snes9x/Super Mario World (USA).state.auto",
                        "states/Snes9x/Super Mario World (USA).state1",
                        "states/Snes9x/Super Mario World (USA).state1.png",
                    ],
                ),
                ("Snes9x - Zelda", vec!["saves/Snes9x/Zelda (En,Fr,De).srm"]),
            ],
            renamed: vec![
                "states/Snes9x/Super Mario World (USA).state.auto",
                "states/Snes9x/Super Mario World (USA).state1.png",
            ],
            ..Scan::default()
        },
    );
}

/// `RetroArch` on Windows reads `%APPDATA%\retroarch.cfg` when there is
/// none next to the program; 3.x did not look there and showed the
/// default folder instead of the one chosen in `RetroArch`.
#[test]
#[cfg_attr(not(windows), ignore = "Windows paths in the settings: Windows only")]
fn differs_from_3x_settings_in_appdata() {
    check(
        "appdata-config",
        &Scan {
            games: vec![(
                "Snes9x - Chrono Trigger (USA)",
                vec!["/custom-saves/Snes9x/Chrono Trigger (USA).srm"],
            )],
            not_listed: vec!["saves/Snes9x/Secret of Mana (USA).srm"],
            ..Scan::default()
        },
    );
}

/// A leading `:` is the program's folder for `RetroArch`; 3.x took the
/// folder of `retroarch.cfg`, so a file in `%APPDATA%\RetroArch` (a place
/// only 3.x looked in, kept) pointed somewhere `RetroArch` does not save.
#[test]
fn differs_from_3x_colon_is_the_program_folder() {
    check(
        "config-3x-folder",
        &Scan {
            games: vec![(
                "Snes9x - Secret of Mana (USA)",
                vec!["saves/Snes9x/Secret of Mana (USA).srm"],
            )],
            not_listed: vec!["/appdata/RetroArch/saves/Snes9x/Chrono Trigger (USA).srm"],
            ..Scan::default()
        },
    );
}

/// "Write Saves to Content Directory" on: `RetroArch` saves next to the
/// games, never scanned; 3.x showed the old files of the saves folder,
/// which `RetroArch` no longer uses, as if they were the saves.
#[test]
fn differs_from_3x_saves_next_to_the_games() {
    check(
        "saves-next-to-roms",
        &Scan {
            not_set: true,
            not_listed: vec!["saves/Snes9x/Old Save (USA).srm"],
            ..Scan::default()
        },
    );
}

/// Sorted by game folder and core (`saves/SNES/Snes9x`): 3.x took the
/// game folder for the core (`SNES - Mario`), 4.0 names the core.
#[test]
fn differs_from_3x_sorted_by_game_folder() {
    check(
        "sorted-by-rom-folder",
        &Scan {
            games: vec![(
                "Snes9x - Mario (USA)",
                vec![
                    "saves/SNES/Snes9x/Mario (USA).srm",
                    "states/SNES/Snes9x/Mario (USA).state",
                ],
            )],
            renamed: vec!["saves/SNES/Snes9x/Mario (USA).srm"],
            ..Scan::default()
        },
    );
}

/// PS1 memory cards: 3.x listed each card file as its own game with the
/// card number in the name (`Crash Bandicoot (USA)_1`), twice (under the
/// core and under a `DuckStation` entry, which is not a `RetroArch` core),
/// and `Tekken 3 (USA).1.mcr` apart from `Tekken 3 (USA).srm`. 4.0: one
/// profile per game with all its cards.
#[test]
fn differs_from_3x_ps1_cards_join_their_game() {
    check(
        "ps1-cards",
        &Scan {
            games: vec![
                (
                    "SwanStation - Crash Bandicoot (USA)",
                    vec![
                        "saves/SwanStation/Crash Bandicoot (USA)_1.mcd",
                        "saves/SwanStation/Crash Bandicoot (USA)_2.mcd",
                    ],
                ),
                (
                    "Beetle PSX HW - Tekken 3 (USA)",
                    vec![
                        "saves/Beetle PSX HW/Tekken 3 (USA).1.mcr",
                        "saves/Beetle PSX HW/Tekken 3 (USA).srm",
                    ],
                ),
            ],
            renamed: vec![
                "saves/SwanStation/Crash Bandicoot (USA)_1.mcd",
                "saves/SwanStation/Crash Bandicoot (USA)_2.mcd",
                "saves/Beetle PSX HW/Tekken 3 (USA).1.mcr",
            ],
            ..Scan::default()
        },
    );
}

/// Dreamcast (Flycast core): 3.x looked for VMU files only with `vmu`,
/// `save`, ... in the name and not in `system/dc`, where Flycast keeps
/// the shared VMUs: it found nothing. 4.0 lists the game VMUs with their
/// game and the shared VMUs as one entry.
#[test]
fn differs_from_3x_dreamcast_vmus() {
    check(
        "dreamcast-vmu",
        &Scan {
            games: vec![
                (
                    "Flycast - Sonic Adventure (USA)",
                    vec!["saves/Flycast/Sonic Adventure (USA).A1.bin"],
                ),
                ("Flycast - vmu_save", vec!["system/dc/vmu_save_A1.bin"]),
            ],
            ..Scan::default()
        },
    );
}

/// A folder a core makes in its saves folder (PPSSPP `PSP`): 3.x made a
/// profile of every file in it (`DATA`, `PARAM`), 4.0 one with the whole
/// folder.
#[test]
fn differs_from_3x_core_folders_are_one_entry() {
    check(
        "core-folder",
        &Scan {
            games: vec![("PPSSPP - PSP", vec!["saves/PPSSPP/PSP"])],
            renamed: vec![
                "saves/PPSSPP/PSP/SAVEDATA/ULUS10041DATA00/DATA.BIN",
                "saves/PPSSPP/PSP/SAVEDATA/ULUS10041DATA00/PARAM.SFO",
            ],
            ..Scan::default()
        },
    );
}
