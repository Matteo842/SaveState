//! Comparison with 3.x for melonDS (Nintendo DS).
//!
//! `cargo xtask parity-emulators` ran the real 3.x code on the worlds of
//! `rust/tests/fixtures/emulators/melonds/cases.json` and saved what it
//! found in `rust/tests/parity/emulators/melonds/`. Same rule as
//! `parity.rs`: recognition identical, every save 3.x finds where
//! melonDS's settings point is backed up by 4.0 with the same name, every
//! other difference is a `differs_from_3x_*` test.
//!
//! The 3.x search was not ported (approved with Matteo on 2026-12-20): it
//! guessed ROM folders (next to the executable, `~/Games`, `~/Desktop`,
//! ..., folders of every drive) and walked them 3 levels deep, which froze
//! the PC. 4.0 reads only what melonDS writes in its settings. The 3.x run
//! here is kept inside each world (folders outside it look missing).

use std::path::{Path, PathBuf};

use serde_json::Value;
use ss_emulators::fixture;

const FAMILY: &str = "melonds";
/// The ROM folder of most worlds, one 3.x guessed (`~/Games/nds`).
const NDS: &str = "home/Games/nds";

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
    /// 3.x entries that melonDS does not use (an old save next to the ROM
    /// while a save folder is set): 4.0 leaves them out.
    not_saves: Vec<String>,
    /// First files of 4.0 entries whose name differs from the 3.x one.
    renamed: Vec<String>,
    /// 4.0 answers `SavesNextToRoms`.
    saves_next_to_roms: bool,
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
    assert_eq!(
        n["saves_path_not_set"], want.saves_next_to_roms,
        "{name}: saves next to the ROMs"
    );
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
    // Every 3.x save is backed up by a 4.0 entry, with the same name and
    // the same id.
    let mut covering = Vec::new();
    for old_game in o["games"].as_array().expect("games") {
        let save = old_game["paths"][0].as_str().expect("path");
        let found = new_games
            .iter()
            .find(|g| strs(&g["paths"]).iter().any(|file| file == save));
        if want.not_saves.iter().any(|s| s == save) {
            assert!(found.is_none(), "{name}: {save} is not used by melonDS");
            continue;
        }
        let found = found.unwrap_or_else(|| panic!("{name}: 4.0 misses {save}"));
        assert_eq!(found["id"], old_game["id"], "{name}: id of {save}");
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

/// `<ROOT>/<dir>/<game>.sav`.
fn sav(dir: &str, game: &str) -> Vec<String> {
    vec![format!("<ROOT>/{dir}/{game}.sav")]
}

/// Every world is checked by one test below.
#[test]
fn every_world_is_checked() {
    let checked = [
        "recent-roms",
        "legacy-ini",
        "settings-folders",
        "save-folder",
        "save-folder-relative",
        "no-settings",
        "archive-zst-instances",
        "names",
        "linux",
        "linux-flatpak",
    ];
    for world in worlds() {
        let name = world["name"].as_str().expect("name");
        assert!(checked.contains(&name), "world {name} is not checked");
    }
}

/// `melonDS.toml` next to the executable points at the ROMs (recent ROMs
/// and the last ROM folder) and saves go next to them: 4.0 finds what 3.x
/// found there by guessing `~/Games/nds`, under the same names. The
/// recent ROMs come first, then the other saves of the last ROM folder; a
/// save state (`.ml1`) is not a save. The recognition (also of the
/// folder) is identical. On Linux (`~/.config/melonDS/melonDS.toml`) the
/// same.
#[test]
fn melonds_same_as_3x_when_settings_point_at_the_roms() {
    check(
        "recent-roms",
        &Scan {
            games: vec![
                ("Pokemon Platinum", sav(NDS, "Pokemon Platinum (USA)")),
                ("Mario Kart DS", sav(NDS, "Mario Kart DS (USA)")),
                ("Kirby Squeak Squad", sav(NDS, "Kirby Squeak Squad (USA)")),
            ],
            ..Scan::default()
        },
    );
    check(
        "linux",
        &Scan {
            games: vec![(
                "Chrono Trigger",
                sav("home/Roms/nds", "Chrono Trigger (USA)"),
            )],
            ..Scan::default()
        },
    );
}

/// 3.x read `melonDS.ini` with Python's `configparser`, which fails on the
/// real file (no `[section]`), and never read `melonDS.toml` (1.0): a ROM
/// outside the guessed folders was never found. 4.0 reads the settings
/// where melonDS keeps them: the 0.9.x `melonDS.ini` (`RecentROM_0`,
/// `LastROMFolder`), the `portable` folder next to the executable and
/// `%LOCALAPPDATA%\melonDS\melonDS`. Layton and Elite Beat Agents are new;
/// what 3.x found stays.
#[test]
#[cfg_attr(not(windows), ignore = "Windows paths in the settings: Windows only")]
fn differs_from_3x_melonds_reads_its_settings() {
    check(
        "legacy-ini",
        &Scan {
            games: vec![
                (
                    "Professor Layton and the Curious Village",
                    sav(
                        "roms/Nintendo DS",
                        "Professor Layton and the Curious Village (Europe)",
                    ),
                ),
                (
                    "Advance Wars - Dual Strike",
                    sav("home/Desktop/DS", "Advance Wars - Dual Strike (USA)"),
                ),
            ],
            ..Scan::default()
        },
    );
    check(
        "settings-folders",
        &Scan {
            games: vec![
                ("Picross DS", sav("home/Desktop/NDS", "Picross DS (Europe)")),
                (
                    "Elite Beat Agents",
                    sav("library", "Elite Beat Agents (USA)"),
                ),
            ],
            ..Scan::default()
        },
    );
}

/// With a save folder set in melonDS (Config > Path settings,
/// `[Instance0] SaveFilePath`), melonDS writes every save there: 4.0
/// reads only that folder (not its sub-folders), absolute or relative to
/// the executable. 3.x never read it: it showed an old save next to a
/// guessed ROM that melonDS no longer uses, and missed the real ones.
#[test]
fn differs_from_3x_melonds_save_folder_of_its_settings() {
    check(
        "save-folder",
        &Scan {
            games: vec![(
                "Animal Crossing - Wild World",
                sav("saves/melonDS", "Animal Crossing - Wild World (USA)"),
            )],
            not_saves: sav(NDS, "Old Game (USA)"),
            ..Scan::default()
        },
    );
    check(
        "save-folder-relative",
        &Scan {
            games: vec![(
                "The World Ends with You",
                sav("emus/melonDS/saves", "The World Ends with You (USA)"),
            )],
            ..Scan::default()
        },
    );
}

/// No settings file (melonDS's default: saves next to the ROMs, no ROM
/// remembered): 3.x guessed `~/Games/nds`, walked it and found `HeartGold`.
/// 4.0 never guesses folders (the 3.x guessing froze Matteo's PC): it
/// answers `SavesNextToRoms` and lists nothing. The ROM folder question is
/// a later step.
#[test]
fn differs_from_3x_melonds_no_guessed_folders() {
    let (old, new) = run("no-settings");
    assert_eq!(new["recognize"], old["recognize"]);
    let (o, n) = (&old["scans"][0], &new["scans"][0]);
    assert_eq!(
        o["games"][0]["paths"],
        serde_json::json!(sav(NDS, "Pokemon HeartGold (USA)"))
    );
    assert_eq!(o["saves_path_not_set"], false);
    assert_eq!(n["key"], "melonds");
    assert_eq!(n["games"], serde_json::json!([]));
    assert_eq!(n["saves_path_not_set"], true);
}

/// Saves of recent ROMs as melonDS names them: a ROM inside an archive
/// (`Pokemon.zip|Pokemon Black (USA).nds`) saves next to the archive under
/// the name of the file inside it; `Zelda (Europe).nds.zst` saves as
/// `Zelda (Europe).sav`. 3.x kept a `.sav` only with a ROM of the same
/// name next to it: both were missed. The save of a second melonDS window
/// (`.sav.2`) is in the game's profile (3.x did not see it).
#[test]
#[cfg_attr(not(windows), ignore = "Windows paths in the settings: Windows only")]
fn differs_from_3x_melonds_archives_and_other_windows() {
    let mut tetris = sav(NDS, "Tetris DS (USA)");
    tetris.push(format!("<ROOT>/{NDS}/Tetris DS (USA).sav.2"));
    check(
        "archive-zst-instances",
        &Scan {
            games: vec![
                ("Pokemon Black", sav(NDS, "Pokemon Black (USA)")),
                (
                    "Zelda - Spirit Tracks",
                    sav(NDS, "Zelda - Spirit Tracks (Europe)"),
                ),
                ("Tetris DS", tetris),
            ],
            ..Scan::default()
        },
    );
}

/// 3.x had its own name rule for melonDS (the one of its `DeSmuME`): only
/// one region (`(USA)`) or language list at the very end was removed, so
/// `(USA, Australia)` stayed in the name and `(Europe) (En,Fr,De,Es,It)`
/// lost only the languages; `_` stayed; two ROMs of one game (USA and
/// Europe) were both "Pokemon Platinum" (only one could become a
/// profile). 4.0 cleans the name as for `DeSmuME`, mGBA and Snes9x and
/// keeps the whole ROM name when two would be the same.
#[test]
#[cfg_attr(not(windows), ignore = "Windows paths in the settings: Windows only")]
fn differs_from_3x_melonds_names_like_other_rom_emulators() {
    let mk = sav(NDS, "Mario Kart DS (USA, Australia)");
    let nsmb = sav(NDS, "New Super Mario Bros. (Europe) (En,Fr,De,Es,It)");
    let eu = sav(NDS, "Pokemon Platinum (Europe)");
    let us = sav(NDS, "Pokemon Platinum (USA)");
    let sm = sav(NDS, "Super_Mario_64_DS");
    check(
        "names",
        &Scan {
            games: vec![
                ("Mario Kart DS", mk.clone()),
                ("New Super Mario Bros", nsmb.clone()),
                ("Pokemon Platinum (Europe)", eu.clone()),
                ("Pokemon Platinum (USA)", us.clone()),
                ("Super Mario 64 DS", sm.clone()),
            ],
            renamed: vec![
                mk[0].clone(),
                nsmb[0].clone(),
                eu[0].clone(),
                us[0].clone(),
                sm[0].clone(),
            ],
            ..Scan::default()
        },
    );
}

/// Linux: 3.x looked only at `~/.config/melonDS/melonDS.ini`. melonDS uses
/// `$XDG_CONFIG_HOME/melonDS` (here `xdg-config`, so `~/.config/melonDS`
/// is not its folder: Nintendogs there is not listed) and the Flatpak
/// `~/.var/app/net.kuribo64.melonDS/config/melonDS`: both read. Kirby (in
/// a folder 3.x guessed) stays, Dragon Quest IX (recent ROM of the
/// Flatpak) is new.
#[test]
fn differs_from_3x_melonds_linux_settings_folders() {
    check(
        "linux-flatpak",
        &Scan {
            games: vec![
                (
                    "Kirby Mass Attack",
                    sav("home/Emulation/roms/nds", "Kirby Mass Attack (USA)"),
                ),
                (
                    "Dragon Quest IX",
                    sav("media/DS", "Dragon Quest IX (Japan)"),
                ),
            ],
            ..Scan::default()
        },
    );
}
