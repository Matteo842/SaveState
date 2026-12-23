//! Comparison with 3.x for Flycast standalone (Dreamcast, Naomi,
//! Atomiswave).
//!
//! `cargo xtask parity-emulators` ran the real 3.x code on the worlds of
//! `rust/tests/fixtures/emulators/flycast/cases.json` and saved what it
//! found in `rust/tests/parity/emulators/flycast/`. Same rule as
//! `parity.rs`: recognition identical, every save 3.x finds is backed up
//! by 4.0, every other difference is a `differs_from_3x_*` test.
//!
//! 3.x made one entry per file name inside a VMU image (`SONICADV_SYS`),
//! each backing up the whole image; 4.0 makes one entry per game (all its
//! files) and one for the shared VMUs, so names differ almost everywhere.

use std::path::{Path, PathBuf};

use serde_json::Value;
use ss_emulators::fixture;

const FAMILY: &str = "flycast";
/// The data folder next to the executable (Windows).
const DATA: &str = "emus/flycast/data";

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
    /// Every 4.0 entry, in order: shown name, files.
    games: Vec<(&'static str, Vec<String>)>,
    /// Files of 3.x entries that Flycast does not use: 4.0 leaves them out.
    not_saves: Vec<String>,
    /// Files of 3.x entries whose 4.0 entry has another name.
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

/// `<ROOT>/<path>`.
fn at(path: &str) -> String {
    format!("<ROOT>/{path}")
}

/// `<ROOT>/<DATA>/<file>`.
fn data(file: &str) -> String {
    at(&format!("{DATA}/{file}"))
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
            // Every 4.0 entry: no folder label, id = title id.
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
    // Every 3.x save is backed up by a 4.0 entry.
    let old_games = o["games"].as_array().expect("games");
    for old_game in old_games {
        let save = old_game["paths"][0].as_str().expect("path");
        let found = new_games
            .iter()
            .find(|g| strs(&g["paths"]).iter().any(|file| file == save));
        if want.not_saves.iter().any(|s| s == save) {
            assert!(found.is_none(), "{name}: {save} is not a save");
            continue;
        }
        let found = found.unwrap_or_else(|| panic!("{name}: 4.0 misses {save}"));
        if found["name"] != old_game["name"] {
            assert!(
                want.renamed.iter().any(|r| r == save),
                "{name}: {save} renamed from {} to {}",
                old_game["name"],
                found["name"]
            );
        }
    }
    for path in want.renamed.iter().chain(&want.not_saves) {
        assert!(
            old_games.iter().any(|g| g["paths"][0] == path.as_str()),
            "{name}: {path} is not a 3.x entry"
        );
    }
}

/// Every world is checked by one test below.
#[test]
fn every_world_is_checked() {
    let checked = [
        "portable-default",
        "legacy-rom-vmu",
        "arcade",
        "settings-folders",
        "old-config-folder",
        "folders-3x",
        "retroarch-folder-3x",
        "linux",
        "same-names",
        "empty-vmus",
    ];
    for world in worlds() {
        let name = world["name"].as_str().expect("name");
        assert!(checked.contains(&name), "world {name} is not checked");
    }
}

/// Only empty VMUs (Flycast creates one for every game started and every
/// VMU plugged in): nothing to back up, in 3.x neither. The recognition
/// (also of the folder) is identical.
#[test]
fn flycast_same_as_3x() {
    check("empty-vmus", &Scan::default());
}

/// The default layout: `data` next to the executable, a per-game VMU
/// (`<game id>_vmu_save_A1.bin`, "Per-game VMU A1" is on by default) and
/// the shared VMUs. 3.x made one entry per file name inside a VMU
/// (`SONICADV_SYS`, `CRAZYTAXI_00`: two entries backing up the same
/// `vmu_save_A1.bin`, so restoring one also restored the other). 4.0 makes
/// one entry per game, named with the description the game wrote in its
/// save (the name the Dreamcast shows: `CRAZY TAXI`), and one entry with
/// every shared VMU (all games on the same files), called after the games on
/// them, as the `RetroArch` Flycast core. Empty VMUs, save states, the console flash
/// `dc_nvmem.bin` and the BIOS are not saves (in 3.x neither).
#[test]
fn differs_from_3x_flycast_one_entry_per_game() {
    check(
        "portable-default",
        &Scan {
            games: vec![
                ("CRAZY TAXI", vec![data("MK-51035_vmu_save_A1.bin")]),
                ("SONIC ADVENTURE, CRAZY TAXI", vec![data("vmu_save_A1.bin")]),
            ],
            renamed: vec![data("MK-51035_vmu_save_A1.bin"), data("vmu_save_A1.bin")],
            ..Scan::default()
        },
    );
}

/// Older Flycast named the per-game VMU after the ROM file
/// (`Crazy Taxi (USA).gdi_vmu_save_A1.bin`, still read by Flycast): 4.0
/// names the game after the ROM, cleaned as for the other emulators; 3.x
/// showed the file name inside the VMU (`CRAZYTAXI_00`). Two games with
/// the same name are told apart: the ROMs keep their whole name, game ids
/// are added after the name. 3.x showed names that looked alike
/// (`CRAZYTAXI_00`, `CRAZYTAXI_01`).
#[test]
fn differs_from_3x_flycast_names() {
    let taxi = data("Crazy Taxi (USA).gdi_vmu_save_A1.bin");
    let soul = data("Soul Calibur (USA).cdi_vmu_save_A1.bin");
    check(
        "legacy-rom-vmu",
        &Scan {
            games: vec![
                ("Crazy Taxi", vec![taxi.clone()]),
                ("Soul Calibur", vec![soul.clone()]),
            ],
            renamed: vec![taxi, soul],
            ..Scan::default()
        },
    );
    let eu = data("Crazy Taxi (Europe).cdi_vmu_save_A1.bin");
    let us = data("Crazy Taxi (USA).gdi_vmu_save_A1.bin");
    let jp = data("HDR-0001_vmu_save_A1.bin");
    let na = data("MK-51000_vmu_save_A1.bin");
    check(
        "same-names",
        &Scan {
            games: vec![
                ("Crazy Taxi (Europe)", vec![eu.clone()]),
                ("Crazy Taxi (USA)", vec![us.clone()]),
                ("SONIC ADVENTURE (HDR-0001)", vec![jp.clone()]),
                ("SONIC ADVENTURE (MK-51000)", vec![na.clone()]),
            ],
            renamed: vec![eu, us, jp, na],
            ..Scan::default()
        },
    );
}

/// Naomi and Atomiswave games keep their saves in files named after the
/// ROM file: `.nvmem` (settings, scores), `.nvmem2` (Atomiswave),
/// `.eeprom`, `-main.nvmem`/`-main.eeprom` (Derby Owners Club). 3.x did
/// not look at them; 4.0 makes one entry per ROM with all its files. The
/// BIOS files (`naomi.zip`, `awbios.zip`) are not saves.
#[test]
fn differs_from_3x_flycast_arcade_saves() {
    check(
        "arcade",
        &Scan {
            games: vec![
                (
                    "derbyoc",
                    vec![
                        data("derbyoc.zip-main.eeprom"),
                        data("derbyoc.zip-main.nvmem"),
                    ],
                ),
                (
                    "kofxi",
                    vec![
                        data("kofxi.zip.eeprom"),
                        data("kofxi.zip.nvmem"),
                        data("kofxi.zip.nvmem2"),
                    ],
                ),
                (
                    "mvsc2",
                    vec![data("mvsc2.zip.eeprom"), data("mvsc2.zip.nvmem")],
                ),
            ],
            ..Scan::default()
        },
    );
}

/// The folders of `emu.cfg` (Settings > General: `Dreamcast.VMUPath`,
/// `Dreamcast.SavePath`) and the old VMUs Flycast still reads from its
/// config folder (the executable's folder on Windows). 3.x read neither:
/// it stopped at the empty `data` folder and found nothing.
#[test]
fn differs_from_3x_flycast_folders_of_emu_cfg() {
    check(
        "settings-folders",
        &Scan {
            games: vec![
                ("ikaruga", vec![at("Arcade saves/ikaruga.zip.nvmem")]),
                ("SKIES OF ARCADIA", vec![at("VMU/MK-51052_vmu_save_A1.bin")]),
            ],
            ..Scan::default()
        },
    );
    check(
        "old-config-folder",
        &Scan {
            games: vec![(
                "PHANTASY STAR ONLINE",
                vec![at("emus/flycast/vmu_save_A1.bin")],
            )],
            ..Scan::default()
        },
    );
}

/// The 3.x folders (`Documents\Flycast\saves`, ...) are still looked at,
/// but only for the files Flycast writes there: 3.x also listed `.vms`
/// files (`SONIC2.VMS`: a single save exported from a VMU, which Flycast
/// does not read) and VMUs in any sub-folder (`backup`), which Flycast
/// never uses. The `RetroArch` saves folder (`saves\Flycast`, first in the
/// 3.x list) belongs to the `RetroArch` port, which finds those VMUs.
#[test]
fn differs_from_3x_flycast_only_files_flycast_uses() {
    let saves = "home/Documents/Flycast/saves";
    check(
        "folders-3x",
        &Scan {
            games: vec![(
                "JET SET RADIO",
                vec![at(&format!("{saves}/vmu_save_A1.bin"))],
            )],
            not_saves: vec![
                at(&format!("{saves}/SONIC2.VMS")),
                at(&format!("{saves}/backup/vmu_save_A1.bin")),
            ],
            renamed: vec![at(&format!("{saves}/vmu_save_A1.bin"))],
        },
    );
    check(
        "retroarch-folder-3x",
        &Scan {
            not_saves: vec![at("appdata/RetroArch/saves/Flycast/vmu_save_A1.bin")],
            ..Scan::default()
        },
    );
}

/// On Linux Flycast keeps its saves in `$XDG_DATA_HOME/flycast` (default
/// `~/.local/share/flycast`, `core/linux-dist/main.cpp`), the Flatpak
/// (`org.flycast.Flycast`) in `~/.var/app/<id>/data/flycast`. 3.x looked
/// in `data` sub-folders of them (and of `~/.config/flycast`), where
/// Flycast does not write: it found only the VMU in
/// `~/.config/flycast/data`, still listed (with the other shared VMU).
#[test]
fn differs_from_3x_flycast_linux_folders() {
    let share = "home/.local/share/flycast";
    let old = at("home/.config/flycast/data/vmu_save_B1.bin");
    check(
        "linux",
        &Scan {
            games: vec![
                (
                    "ChuChu Rocket!",
                    vec![at(&format!("{share}/MK-51048_vmu_save_A1.bin"))],
                ),
                (
                    "SAKURA TAISEN, POWER STONE 2",
                    vec![at(&format!("{share}/vmu_save_A1.bin")), old.clone()],
                ),
                (
                    "SAMBA DE AMIGO",
                    vec![at(
                        "home/.var/app/org.flycast.Flycast/data/flycast/MK-51049_vmu_save_A1.bin",
                    )],
                ),
            ],
            renamed: vec![old],
            ..Scan::default()
        },
    );
}
