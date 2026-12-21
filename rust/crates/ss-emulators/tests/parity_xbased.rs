//! Comparison with 3.x for xbased (original Xbox).
//!
//! `cargo xtask parity-emulators` ran the real 3.x code on the worlds of
//! `rust/tests/fixtures/emulators/xbased/cases.json` and saved what it
//! found in `rust/tests/parity/emulators/xbased/`. Same rule as
//! `parity.rs`: recognition identical, every save 3.x finds is backed up
//! by 4.0 with the same name, every other difference is a
//! `differs_from_3x_*` test.
//!
//! xbased keeps one folder per game (`<hdd>/Partition1/UDATA/<title
//! id>`), so a 3.x entry and a 4.0 entry are both one folder.

use std::path::{Path, PathBuf};

use serde_json::Value;
use ss_emulators::fixture;

const FAMILY: &str = "xbased";
/// The default hard disk next to the executable (`hdd`).
const UDATA: &str = "emus/xbased/hdd/Partition1/UDATA";
/// The hard disk of `~/.local/share/xbased` (Linux worlds).
const LINUX_UDATA: &str = "home/.local/share/xbased/hdd/Partition1/UDATA";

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

/// One 4.0 entry: shown name, folder.
type Game = (&'static str, String);

/// What 4.0 shows for the dropped executable, and how it differs from 3.x.
#[derive(Default)]
struct Scan {
    /// Every 4.0 entry, in order.
    games: Vec<Game>,
    /// 3.x entries that are not the folder xbased uses: 4.0 leaves them
    /// out.
    not_saves: Vec<String>,
    /// Folders of 4.0 entries whose name differs from the 3.x one.
    renamed: Vec<String>,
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
    let got: Vec<(String, String)> = new_games
        .iter()
        .map(|g| {
            // Every 4.0 entry: no folder label, id = title id, one folder.
            assert_eq!(g["label"], "", "{name}: label");
            assert_eq!(g["id"], g["title_id"], "{name}: id");
            let paths = g["paths"].as_array().expect("paths");
            assert_eq!(paths.len(), 1, "{name}: one folder");
            (
                g["name"].as_str().expect("name").to_owned(),
                paths[0].as_str().expect("path").to_owned(),
            )
        })
        .collect();
    let expected: Vec<(String, String)> = want
        .games
        .iter()
        .map(|(n, p)| ((*n).to_owned(), p.clone()))
        .collect();
    assert_eq!(got, expected, "{name}: 4.0 entries");
    // Every 3.x save is backed up by a 4.0 entry, with the same name and id.
    for old_game in o["games"].as_array().expect("games") {
        let folder = old_game["paths"][0].as_str().expect("path");
        let found = new_games.iter().find(|g| g["paths"][0] == folder);
        if want.not_saves.iter().any(|s| s == folder) {
            assert!(found.is_none(), "{name}: {folder} is not used by xbased");
            continue;
        }
        let found = found.unwrap_or_else(|| panic!("{name}: 4.0 misses {folder}"));
        assert_eq!(found["id"], old_game["id"], "{name}: id of {folder}");
        if !want.renamed.iter().any(|r| r == folder) {
            assert_eq!(found["name"], old_game["name"], "{name}: name of {folder}");
        }
    }
    for folder in want.renamed.iter().chain(&want.not_saves) {
        assert!(
            o["games"]
                .as_array()
                .expect("games")
                .iter()
                .any(|g| g["paths"][0] == folder.as_str()),
            "{name}: {folder} is not a 3.x entry"
        );
    }
}

/// `<ROOT>/<udata>/<title id>`.
fn title(udata: &str, id: &str) -> String {
    format!("<ROOT>/{udata}/{id}")
}

/// Every world is checked by one test below.
#[test]
fn every_world_is_checked() {
    let checked = [
        "portable",
        "appdata",
        "portable-over-appdata",
        "ini-absolute",
        "ini-relative",
        "ini-relative-appdata",
        "names",
        "two-regions",
        "linux",
        "linux-portable",
        "linux-not-portable",
        "config-variable",
    ];
    for world in worlds() {
        let name = world["name"].as_str().expect("name");
        assert!(checked.contains(&name), "world {name} is not checked");
    }
}

/// The hard disk next to the executable (`hdd`), else the one of
/// `%APPDATA%\xbased` (a copy that cannot write in its folder), only the
/// first that exists: the same games, folders and names as 3.x. Names
/// come from `TitleMeta.xbx`, else the small Xbox table (Halo 2, `ToeJam`
/// & Earl III), else `Unknown (<TITLE ID>)`. Folders that are not title
/// ids, files in `UDATA`, `TDATA` and save states are not listed, in 3.x
/// neither. The recognition (also of the folder) is identical.
#[test]
fn xbased_same_as_3x() {
    check(
        "portable",
        &Scan {
            games: vec![
                ("Halo 2", title(UDATA, "4d530064")),
                ("Halo: Combat Evolved", title(UDATA, "4d530004")),
                ("Ninja Gaiden", title(UDATA, "54430006")),
                ("ToeJam & Earl III", title(UDATA, "5345000f")),
                ("Unknown (4C410099)", title(UDATA, "4c410099")),
            ],
            ..Scan::default()
        },
    );
    let appdata = "appdata/xbased/hdd/Partition1/UDATA";
    check(
        "appdata",
        &Scan {
            games: vec![
                ("Halo: Combat Evolved", title(appdata, "4d530004")),
                ("Mercenaries", title(appdata, "4c410015")),
            ],
            ..Scan::default()
        },
    );
    check(
        "portable-over-appdata",
        &Scan {
            games: vec![("Halo 2", title(UDATA, "4d530064"))],
            ..Scan::default()
        },
    );
}

/// `hdd=` of `xbased.ini` (absolute, or relative to the executable's
/// folder, here the data folder too), and another settings file named by
/// `XBASED_CONFIG`: the same as 3.x. The default `hdd` folder is then not
/// looked at.
#[test]
fn xbased_hdd_setting_same_as_3x() {
    check(
        "ini-absolute",
        &Scan {
            games: vec![(
                "Mercenaries",
                title("xbox/hdd/Partition1/UDATA", "4c410015"),
            )],
            ..Scan::default()
        },
    );
    check(
        "ini-relative",
        &Scan {
            games: vec![(
                "Forza Motorsport",
                title("emus/Xbox HDD/Partition1/UDATA", "4d53006e"),
            )],
            ..Scan::default()
        },
    );
    check(
        "config-variable",
        &Scan {
            games: vec![(
                "Forza Motorsport",
                title("alt-hdd/Partition1/UDATA", "4d53006e"),
            )],
            ..Scan::default()
        },
    );
}

/// Linux: `~/.local/share/xbased`, or the `AppImage`'s folder when a
/// `portable.txt` is there (it wins over the other one): the same as 3.x.
#[test]
fn xbased_linux_same_as_3x() {
    check(
        "linux",
        &Scan {
            games: vec![("Black", title(LINUX_UDATA, "45410083"))],
            ..Scan::default()
        },
    );
    check(
        "linux-portable",
        &Scan {
            games: vec![("Halo: Combat Evolved", title(UDATA, "4d530004"))],
            ..Scan::default()
        },
    );
}

/// xbased uses a relative `hdd=` as written: relative to the folder it
/// was started in, the executable's folder. 3.x joined it to the data
/// folder, so with the settings in `%APPDATA%\xbased` (a copy in a folder
/// it cannot write) 3.x looked in `%APPDATA%\xbased\disk` and found
/// nothing. 4.0 looks next to the executable first, then where 3.x did.
#[test]
fn differs_from_3x_xbased_relative_hdd_from_the_executable_folder() {
    check(
        "ini-relative-appdata",
        &Scan {
            games: vec![(
                "Black",
                title("emus/xbased/disk/Partition1/UDATA", "45410083"),
            )],
            ..Scan::default()
        },
    );
}

/// Names: `TitleName` trimmed, an empty one falls back to the table, a
/// folder in capitals is found too: as in 3.x. 4.0 also turns runs of
/// spaces inside a name into one (as for every other emulator), 3.x kept
/// them (`Star Wars  Knights...` with two spaces).
#[test]
fn differs_from_3x_xbased_names_white_space() {
    let kotor = title(UDATA, "4d530004");
    check(
        "names",
        &Scan {
            games: vec![
                ("Forza Motorsport", title(UDATA, "4D53006E")),
                (
                    "Mercenaries: Playground of Destruction",
                    title(UDATA, "4c410015"),
                ),
                ("NFS Underground 2", title(UDATA, "4541005a")),
                ("Star Wars Knights of the Old Republic", kotor.clone()),
            ],
            renamed: vec![kotor],
            ..Scan::default()
        },
    );
}

/// Two games with the same `TitleName` (two regions of one game): 3.x
/// showed both as "Halo", and only one could become a profile (the
/// profile name was taken). 4.0 adds the title id to both.
#[test]
fn differs_from_3x_xbased_two_games_with_one_name() {
    let us = title(UDATA, "4d530004");
    let eu = title(UDATA, "4d530005");
    check(
        "two-regions",
        &Scan {
            games: vec![
                ("Halo (4D530004)", us.clone()),
                ("Halo (4D530005)", eu.clone()),
            ],
            renamed: vec![us, eu],
            ..Scan::default()
        },
    );
}

/// Linux without `portable.txt`: xbased uses `~/.local/share/xbased` only.
/// 3.x looked at the executable's folder first and, finding an old hard
/// disk there, never reached the one xbased uses (Black was missing).
/// 4.0 looks at the folder of xbased first; the executable's folder is
/// still looked at when that one has no hard disk.
#[test]
fn differs_from_3x_xbased_linux_without_portable_txt() {
    check(
        "linux-not-portable",
        &Scan {
            games: vec![("Black", title(LINUX_UDATA, "45410083"))],
            not_saves: vec![title(UDATA, "4d530004")],
            ..Scan::default()
        },
    );
}
