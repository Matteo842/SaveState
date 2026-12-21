//! Comparison with 3.x for Xenia and Xenia Canary (Xbox 360).
//!
//! `cargo xtask parity-emulators` ran the real 3.x code on the worlds of
//! `rust/tests/fixtures/emulators/xenia/cases.json` and saved what it found
//! in `rust/tests/parity/emulators/xenia/`. Same rule as `parity.rs`:
//! recognition identical, every save 3.x finds is backed up by 4.0 with
//! the same name, every other difference is a `differs_from_3x_*` test.
//!
//! A 3.x entry was one save (`<title id>/00000001/<save>`); a 4.0 entry is
//! the whole `00000001` folder of the title (every save of the game) plus
//! `Headers`. So a 3.x save is "found" when one of the folders of a 4.0
//! entry is that save or holds it.

use std::path::{Path, PathBuf};

use serde_json::Value;
use ss_emulators::fixture;

const FAMILY: &str = "xenia";
/// The Canary profile of most worlds (`content/<XUID>`).
const USER: &str = "B13EBABEBABEBABE";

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

/// One 4.0 entry: shown name, label, folders.
type Game = (&'static str, &'static str, Vec<String>);

/// What 4.0 shows for one dropped target, and how it differs from 3.x.
#[derive(Default)]
struct Scan {
    /// Every 4.0 entry, in order.
    games: Vec<Game>,
    /// 3.x saves that are not saves (downloads, title updates): 4.0 leaves
    /// them out.
    not_saves: Vec<String>,
    /// First folders of 4.0 entries whose name differs from the 3.x one.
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

/// True when the 4.0 folder `folder` is the 3.x save `save` or holds it.
fn holds(folder: &str, save: &str) -> bool {
    save == folder || save.starts_with(&format!("{folder}/"))
}

fn check(name: &str, scans: &[Scan]) {
    if fixture::skipped_on_this_host(FAMILY, name) {
        return;
    }
    let (old, new) = run(name);
    assert_eq!(new["recognize"], old["recognize"], "{name}: recognition");
    let old_scans = old["scans"].as_array().expect("scans");
    let new_scans = new["scans"].as_array().expect("scans");
    assert_eq!(old_scans.len(), scans.len(), "{name}: scans");
    for ((o, n), want) in old_scans.iter().zip(new_scans).zip(scans) {
        let target = &o["target"];
        assert_eq!(n["key"], o["key"], "{name} {target}: emulator key");
        let new_games = n["games"].as_array().expect("games");
        let got: Vec<(String, String, Vec<String>)> = new_games
            .iter()
            .map(|g| {
                (
                    g["name"].as_str().expect("name").to_owned(),
                    g["label"].as_str().expect("label").to_owned(),
                    strs(&g["paths"]),
                )
            })
            .collect();
        let expected: Vec<(String, String, Vec<String>)> = want
            .games
            .iter()
            .map(|(n, l, p)| ((*n).to_owned(), (*l).to_owned(), p.clone()))
            .collect();
        assert_eq!(got, expected, "{name} {target}: 4.0 entries");
        // Every 3.x save is backed up by a 4.0 entry, with the same name.
        let mut covering = Vec::new();
        for old_game in o["games"].as_array().expect("games") {
            let save = old_game["paths"][0].as_str().expect("path");
            let found = new_games
                .iter()
                .find(|g| strs(&g["paths"]).iter().any(|folder| holds(folder, save)));
            if want.not_saves.iter().any(|s| s == save) {
                assert!(found.is_none(), "{name}: {save} is not a save");
                continue;
            }
            let found = found.unwrap_or_else(|| panic!("{name} {target}: 4.0 misses {save}"));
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
}

/// `<ROOT>/<rel>`.
fn at(rel: &str) -> String {
    format!("<ROOT>/{rel}")
}

/// The saves and headers of a title folder.
fn with_headers(title_dir: &str) -> Vec<String> {
    vec![
        at(&format!("{title_dir}/00000001")),
        at(&format!("{title_dir}/Headers")),
    ]
}

fn saves_of(title_dir: &str) -> Vec<String> {
    vec![at(&format!("{title_dir}/00000001"))]
}

/// Every world is checked by one test below.
#[test]
fn every_world_is_checked() {
    let checked = [
        "canary-portable",
        "appdata-3x",
        "master-documents",
        "master-portable",
        "settings-content-root",
        "linux",
        "two-profiles",
        "content-types",
    ];
    for world in worlds() {
        let name = world["name"].as_str().expect("name");
        assert!(checked.contains(&name), "world {name} is not checked");
    }
}

/// The 3.x places and names: the same saves under the same names. The
/// recognition (also of the settings file and the folder) is identical.
#[test]
fn xenia_same_saves_as_3x() {
    check(
        "appdata-3x",
        &[Scan {
            games: vec![(
                "Halo 3",
                "",
                saves_of(&format!("appdata/Xenia/content/{USER}/4D5307E6")),
            )],
            ..Scan::default()
        }],
    );
}

/// 3.x listed every save of a game as its own entry (`Campaign`,
/// `SaveGame`: two rows called "Halo 3", only one became a profile) and
/// never backed up the header files. Xenia Canary lists a save only when
/// its header file exists (`Headers/00000001/<save>.header`): a restored
/// 3.x backup was invisible to the game. 4.0: one entry per game with
/// every save and the headers.
#[test]
fn differs_from_3x_xenia_one_entry_per_game_with_headers() {
    check(
        "canary-portable",
        &[Scan {
            games: vec![(
                "Halo 3",
                "",
                with_headers(&format!("emus/xc/content/{USER}/4D5307E6")),
            )],
            ..Scan::default()
        }],
    );
}

/// Xenia (not Canary) keeps its data in `Documents\Xenia` unless it is
/// portable; 3.x looked in `%APPDATA%\Xenia`, where Xenia never writes.
#[test]
fn differs_from_3x_xenia_documents_folder() {
    check(
        "master-documents",
        &[Scan {
            games: vec![(
                "Halo 4",
                "",
                saves_of("home/Documents/Xenia/content/4D530919"),
            )],
            ..Scan::default()
        }],
    );
}

/// Xenia without profiles (`content/<title id>/00000001/<save>`): 3.x read
/// it one level too deep, so every name was `00000001` and a save with a
/// sub-folder was cut down to that sub-folder (`Nested/inner`: the files
/// of `Nested` were never backed up).
#[test]
fn differs_from_3x_xenia_layout_without_profiles() {
    let saves = saves_of("emus/xm/content/545407F2");
    check(
        "master-portable",
        &[Scan {
            renamed: vec![saves[0].clone()],
            games: vec![("Grand Theft Auto IV", "", saves)],
            ..Scan::default()
        }],
    );
}

/// The content folder moved in the settings (`[Storage] content_root`,
/// full path in Canary's file, relative in Xenia's): 3.x did not read the
/// settings files and found nothing.
#[test]
#[cfg_attr(not(windows), ignore = "Windows paths in the settings: Windows only")]
fn differs_from_3x_xenia_content_root_setting() {
    check(
        "settings-content-root",
        &[
            Scan {
                games: vec![(
                    "Halo 3",
                    "",
                    saves_of(&format!("Saves/X360/{USER}/4D5307E6")),
                )],
                ..Scan::default()
            },
            Scan {
                games: vec![("Halo 4", "", saves_of("emus/xm/saves/4D530919"))],
                ..Scan::default()
            },
        ],
    );
}

/// Linux: Xenia uses `$XDG_DATA_HOME/Xenia` (`~/.local/share/Xenia`); 3.x
/// looked only in `~/.config/xenia`, still looked at.
#[test]
fn differs_from_3x_xenia_linux_data_folder() {
    check(
        "linux",
        &[Scan {
            games: vec![
                (
                    "Halo 3",
                    "",
                    saves_of(&format!("home/.local/share/Xenia/content/{USER}/4D5307E6")),
                ),
                (
                    "Halo 4",
                    "",
                    saves_of(&format!("home/.config/xenia/content/{USER}/4D530919")),
                ),
            ],
            ..Scan::default()
        }],
    );
}

/// Two Xbox profiles with the same game: 3.x gave two entries with the
/// same id (only one could become a profile). 4.0 labels each with its
/// profile (XUID), so the GUI shows one game with two folders.
#[test]
fn differs_from_3x_xenia_two_profiles_are_labelled() {
    let other = "E030000000ABCDEF";
    check(
        "two-profiles",
        &[Scan {
            games: vec![
                (
                    "Halo 3",
                    USER,
                    saves_of(&format!("emus/xc/content/{USER}/4D5307E6")),
                ),
                (
                    "Halo 3",
                    other,
                    saves_of(&format!("emus/xc/content/{other}/4D5307E6")),
                ),
            ],
            ..Scan::default()
        }],
    );
}

/// 3.x listed every content type as a save: downloads (`00000002`) and
/// title updates (`000B0000`) too, which are not saves (and can be large).
/// A title missing from the database gets the name from its header file
/// (Canary writes the game's name there); 3.x showed the title id.
#[test]
fn differs_from_3x_xenia_only_saved_games_and_header_names() {
    let content = format!("emus/xc/content/{USER}");
    let homebrew = with_headers(&format!("{content}/ABCD1234"));
    check(
        "content-types",
        &[Scan {
            games: vec![
                ("Halo 3", "", saves_of(&format!("{content}/4D5307E6"))),
                ("Homebrew Game", "", homebrew.clone()),
            ],
            not_saves: vec![
                at(&format!("{content}/4D5307E6/00000002/DLC")),
                at(&format!("{content}/545407F2/000B0000/TU")),
            ],
            renamed: vec![homebrew[0].clone()],
        }],
    );
}
