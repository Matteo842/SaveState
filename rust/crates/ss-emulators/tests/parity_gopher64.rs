//! Comparison with 3.x for gopher64 (Nintendo 64).
//!
//! `cargo xtask parity-emulators` ran the real 3.x code on the worlds of
//! `rust/tests/fixtures/emulators/gopher64/cases.json` and saved what it
//! found in `rust/tests/parity/emulators/gopher64/`. Same rule as
//! `parity.rs`: recognition identical, every save 3.x finds is backed up
//! by 4.0 with the same name, every other difference is a
//! `differs_from_3x_*` test.
//!
//! A 3.x entry was one save file; a 4.0 entry is every save file of one
//! game (`<name>-<hash>.eep`, `.mpk`, ...). So a 3.x save is "found" when
//! it is one of the files of a 4.0 entry.

use std::path::{Path, PathBuf};

use serde_json::Value;
use ss_emulators::fixture;

const FAMILY: &str = "gopher64";
/// `%APPDATA%\gopher64\saves` of the Windows worlds.
const SAVES: &str = "appdata/gopher64/saves";

/// The fake ROM hashes of the fixtures (SHA-256 of short words).
const SM64: &str = "8F19CAF2DD164C03741EE1674F555C53603731804F797E51031E523C4813A53D";
const SM64_E: &str = "113440DAAF7F90CB00963864D2D75D17684C8B9F0D4FE6C3171F5DAF37418E78";
const SF64: &str = "8E062E19C52DA9846D678404057AD4DE976AF97053CDE44354F9C593F693FD10";
const OOT: &str = "05533625178BC75FC41F614C2B6D8302711BF46B328B5BC32A4F5E65698CA17A";
const MK64: &str = "BD559006BEC96A02029773B459A402908C67DED169C12C26B39638B867F40F74";
const MM: &str = "8FA1DDDD53606CEB933C5C6A12E714ED41E11D37A2B7BC48E91D15B54171D033";
const FZX: &str = "41CA59A806A393A330682916BDDFE4AC47EF796A3039688820CAF8F38AB9D724";
const BK: &str = "7A7DB4726EC27397CBBD002D9819A07656CCE115B481522A6CAA6E24D4725695";
const SM64_J: &str = "7598652B9EB52DF9745BCBBC6532321E6456C65A6DF7E618A5C8CC6FFC82A7C1";
const PM: &str = "96F2F0811DF88D8FC36BBA1EBFE4E4841CE71B1E26C4AC0B77C860F26A37A763";
const GE: &str = "309D20864F274B097F64106EC08FDE76B42486D4E2F7165C7A9A233533DD8FC3";
const CBFD: &str = "614146A02D219E3F8DC73A5E31F2E4B2B39EC614094C93749E9CFA9280667C2D";
const DD: &str = "9B7ECC6EEB83ABF9ADE10FE38865DF4499BE3568DCC507AE2EC3B44989CB0093";
const SC64: &str = "8C6C62E21C34AB9A5D5E598D22C5279BE1A080762F39F72DE9A71428A8AE7571";
const BT: &str = "5E73D6D7EDD38DAEAE9F10721987E301E4D4B5421E88EB17063AC5A41B168273";
const DK64: &str = "1E4D70D716AA0429906DADCBEEB76D0378308A428F406E3E33D059EA1235E7DA";
const MP3: &str = "27656FFD5A01DC640A8F9D96A8684BE7372800BDD618FA2311B4B85478052613";
const PS: &str = "6527C9361A2F469C5275AFCB5D06E53013367CD231995DE13DC7218711388382";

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
    /// 3.x entries that are not gopher64 saves: 4.0 leaves them out.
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

/// `<ROOT>/<dir>/<game>-<hash>.<ext>` for each extension.
fn files(dir: &str, game: &str, hash: &str, exts: &[&str]) -> Vec<String> {
    exts.iter()
        .map(|ext| format!("<ROOT>/{dir}/{game}-{hash}.{ext}"))
        .collect()
}

/// Every world is checked by one test below.
#[test]
fn every_world_is_checked() {
    let checked = [
        "appdata",
        "one-game-many-files",
        "names-with-dash",
        "portable",
        "two-versions",
        "other-files",
        "linux",
        "linux-flatpak",
    ];
    for world in worlds() {
        let name = world["name"].as_str().expect("name");
        assert!(checked.contains(&name), "world {name} is not checked");
    }
}

/// The 3.x folder and names: the same saves under the same names. The
/// recognition (also of the folder) is identical.
#[test]
fn gopher64_same_as_3x() {
    check(
        "appdata",
        &Scan {
            games: vec![
                ("STARFOX64", files(SAVES, "STARFOX64", SF64, &["eep"])),
                (
                    "SUPER MARIO 64",
                    files(SAVES, "SUPER MARIO 64", SM64, &["eep"]),
                ),
            ],
            ..Scan::default()
        },
    );
}

/// gopher64 writes one file per save type of a game, all with the same
/// name (`storage.rs` `init`: `.eep`, `.sra`, `.fla`, `.mpk`, ...). 3.x
/// listed each file as its own entry (Mario Kart 64 twice: the EEPROM
/// with the records and the Controller Pak with the ghosts; only one could
/// become a profile, the other was lost). 4.0: one entry per game with
/// every file.
#[test]
fn differs_from_3x_gopher64_one_game_is_one_profile() {
    check(
        "one-game-many-files",
        &Scan {
            games: vec![
                (
                    "MARIOKART64",
                    files(SAVES, "MARIOKART64", MK64, &["eep", "mpk"]),
                ),
                (
                    "THE LEGEND OF ZELDA",
                    files(SAVES, "THE LEGEND OF ZELDA", OOT, &["sra"]),
                ),
                (
                    "ZELDA MAJORAS MASK",
                    files(SAVES, "ZELDA MAJORAS MASK", MM, &["fla", "mpk"]),
                ),
            ],
            ..Scan::default()
        },
    );
}

/// 3.x cut the name at the first `-`, but the name is the ROM header name
/// and keeps its own `-` (`F-ZERO X` became "F", `BANJO-KAZOOIE`
/// "BANJO"). 4.0 removes only the `-<hash>` gopher64 adds. A save named
/// after the game id (`NSM`: empty header name, or builds before 2025-02)
/// stays the id, as in 3.x.
#[test]
fn differs_from_3x_gopher64_names_with_a_dash() {
    let bk = files(SAVES, "BANJO-KAZOOIE", BK, &["eep"]);
    let fzx = files(SAVES, "F-ZERO X", FZX, &["sra"]);
    check(
        "names-with-dash",
        &Scan {
            games: vec![
                ("BANJO-KAZOOIE", bk.clone()),
                ("F-ZERO X", fzx.clone()),
                ("NSM", files(SAVES, "NSM", SM64_J, &["eep"])),
            ],
            renamed: vec![bk[0].clone(), fzx[0].clone()],
            ..Scan::default()
        },
    );
}

/// With `portable.txt` next to the executable gopher64 keeps its data in
/// `portable_data\data` there (`ui.rs` `get_dirs`); 3.x ignored the
/// executable and never found those saves. `%APPDATA%\gopher64\saves` is
/// still looked at. Save states (`states`) are not backed up, as in 3.x.
#[test]
fn differs_from_3x_gopher64_portable() {
    check(
        "portable",
        &Scan {
            games: vec![
                (
                    "PAPER MARIO",
                    files(
                        "emus/gopher64/portable_data/data/saves",
                        "PAPER MARIO",
                        PM,
                        &["fla"],
                    ),
                ),
                ("GOLDENEYE", files(SAVES, "GOLDENEYE", GE, &["eep"])),
            ],
            ..Scan::default()
        },
    );
}

/// Two ROMs with the same header name (two versions of a game) have two
/// saves. 3.x showed two rows with the same name, and only one could
/// become a profile (the profile name was taken). 4.0 adds the start of
/// the ROM hash to the name, so both get a profile.
#[test]
fn differs_from_3x_gopher64_two_versions_of_a_game() {
    let eu = files(SAVES, "SUPER MARIO 64", SM64_E, &["eep"]);
    let us = files(SAVES, "SUPER MARIO 64", SM64, &["eep"]);
    check(
        "two-versions",
        &Scan {
            games: vec![
                ("SUPER MARIO 64 (113440DA)", eu.clone()),
                ("SUPER MARIO 64 (8F19CAF2)", us.clone()),
            ],
            renamed: vec![eu[0].clone(), us[0].clone()],
            ..Scan::default()
        },
    );
}

/// 3.x listed every file of the folder (`desktop.ini`, notes, a copy
/// `.eep.bak`) as a game. 4.0 lists only the files gopher64 writes,
/// `.romsave` (64DD / ROM writes) and `.img` (`SummerCart64` SD card)
/// included. Sub-folders are not saves (3.x neither).
#[test]
fn differs_from_3x_gopher64_only_save_files() {
    check(
        "other-files",
        &Scan {
            games: vec![
                ("64DD GAME", files(SAVES, "64DD GAME", DD, &["romsave"])),
                ("CONKER BFD", files(SAVES, "CONKER BFD", CBFD, &["eep"])),
                (
                    "SC64 HOMEBREW",
                    files(SAVES, "SC64 HOMEBREW", SC64, &["img"]),
                ),
            ],
            not_saves: vec![
                format!("<ROOT>/{SAVES}/CONKER BFD-{CBFD}.eep.bak"),
                format!("<ROOT>/{SAVES}/desktop.ini"),
                format!("<ROOT>/{SAVES}/notes.txt"),
            ],
            ..Scan::default()
        },
    );
}

/// On Linux gopher64 keeps saves in `$XDG_DATA_HOME/gopher64/saves`
/// (default `~/.local/share`; `dirs::data_dir`), settings in
/// `~/.config/gopher64`. 3.x looked only in `~/.config/gopher64/saves`:
/// still looked at, the real folder is added. The Flatpak
/// (`io.github.gopher64.gopher64`) keeps them under `~/.var/app`; 3.x
/// found none of these. With `XDG_DATA_HOME` set, `~/.local/share` is not
/// gopher64's folder (the Yoshi's Story save there is not listed).
#[test]
fn differs_from_3x_gopher64_linux_data_folder() {
    let bt = files(".config/gopher64/saves", "BANJO-TOOIE", BT, &["eep"]);
    let bt: Vec<String> = bt
        .iter()
        .map(|p| p.replace("<ROOT>/", "<ROOT>/home/"))
        .collect();
    check(
        "linux",
        &Scan {
            games: vec![
                (
                    "DONKEY KONG 64",
                    files(
                        "home/.local/share/gopher64/saves",
                        "DONKEY KONG 64",
                        DK64,
                        &["eep"],
                    ),
                ),
                ("BANJO-TOOIE", bt.clone()),
            ],
            renamed: vec![bt[0].clone()],
            ..Scan::default()
        },
    );
    check(
        "linux-flatpak",
        &Scan {
            games: vec![
                (
                    "POKEMON STADIUM",
                    files("xdg-data/gopher64/saves", "POKEMON STADIUM", PS, &["fla"]),
                ),
                (
                    "MARIO PARTY 3",
                    files(
                        "home/.var/app/io.github.gopher64.gopher64/data/gopher64/saves",
                        "MARIO PARTY 3",
                        MP3,
                        &["eep"],
                    ),
                ),
            ],
            ..Scan::default()
        },
    );
}
