//! The ROM folder the user chose, for the emulators that write saves next
//! to the ROMs (`ss_emulators::find_in_rom_folder`). Every folder is a
//! temporary sandbox.
//!
//! 3.x asked for a ROM folder only for melonDS, mGBA and Snes9x
//! (`drop_event_logic.py`, `_prompt_for_emulator_rom_dir_and_find_profiles`)
//! and then passed it to the emulator's search as if it were the
//! executable's folder: mGBA ignored it, Snes9x looked for `Saves` inside
//! it, melonDS guessed more folders from it. The `differs_from_3x_*` tests
//! say what 4.0 does instead.

use std::fs;
use std::path::Path;

use ss_emulators::{EmulatorGame, asks_for_rom_folder, find_in_rom_folder};

fn touch(root: &Path, rel: &str) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
    fs::write(path, b"x").expect("write");
}

/// `(name, files below the root)` of each game.
fn shown(root: &Path, games: &[EmulatorGame]) -> Vec<(String, Vec<String>)> {
    games
        .iter()
        .map(|g| {
            let files = g
                .folders()
                .map(|f| {
                    f.strip_prefix(root)
                        .expect("inside")
                        .to_string_lossy()
                        .replace('\\', "/")
                })
                .collect();
            (g.game_name.clone(), files)
        })
        .collect()
}

fn has_ending(file: &str, extension: &str) -> bool {
    Path::new(file)
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(extension))
}

fn found(key: &str, root: &Path) -> Vec<(String, Vec<String>)> {
    let games = find_in_rom_folder(key, root).expect("asks for a ROM folder");
    assert!(games.iter().all(|g| g.emulator == key));
    shown(root, &games)
}

fn one(name: &str, files: &[&str]) -> (String, Vec<String>) {
    (
        name.to_owned(),
        files.iter().map(|f| (*f).to_owned()).collect(),
    )
}

/// A shared ROM folder, one sub-folder per system, as many users keep it.
fn shared_rom_folder(root: &Path) {
    for rel in [
        "GBA/Pokemon - Emerald Version (USA, Europe).gba",
        "GBA/Pokemon - Emerald Version (USA, Europe).sav",
        "GB/Tetris (World) (En,Ja).gb",
        "GB/Tetris (World) (En,Ja).sav",
        "GB/Tetris (World) (En,Ja).srm",
        "SNES/Super Mario World (USA).sfc",
        "SNES/Super Mario World (USA).srm",
        "NDS/New Super Mario Bros. (USA).nds",
        "NDS/New Super Mario Bros. (USA).sav",
        "NDS/New Super Mario Bros. (USA).sav.2",
        "N64/Mario Kart 64 (USA).z64",
        "N64/Mario Kart 64 (USA).eeprom",
        "N64/Mario Kart 64 (USA).bs1",
        "Music/Intro.wav",
        "Notes/readme.txt",
    ] {
        touch(root, rel);
    }
}

#[test]
fn only_the_emulators_that_save_next_to_roms_ask() {
    for key in ["mgba", "sameboy", "snes9x", "melonds", "ares", "retroarch"] {
        assert!(asks_for_rom_folder(key), "{key}");
    }
    // Saves always in their own folder (or not ported, or unknown).
    for key in ["yuzu", "dolphin", "desmume", "pcsx2", "not-an-emulator"] {
        assert!(!asks_for_rom_folder(key), "{key}");
        let tmp = tempfile::tempdir().expect("tempdir");
        assert_eq!(find_in_rom_folder(key, tmp.path()), None, "{key}");
    }
}

#[test]
fn each_emulator_takes_only_its_own_saves() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path();
    shared_rom_folder(root);
    assert_eq!(
        found("mgba", root),
        [
            one(
                "Pokemon - Emerald Version",
                &["GBA/Pokemon - Emerald Version (USA, Europe).sav"]
            ),
            one("Tetris", &["GB/Tetris (World) (En,Ja).sav"]),
        ]
    );
    assert_eq!(
        found("sameboy", root),
        [one(
            "Tetris (World)",
            &[
                "GB/Tetris (World) (En,Ja).sav",
                "GB/Tetris (World) (En,Ja).srm"
            ]
        )]
    );
    assert_eq!(
        found("snes9x", root),
        [one(
            "Super Mario World",
            &["SNES/Super Mario World (USA).srm"]
        )]
    );
    // The save of a second melonDS window goes with the game.
    assert_eq!(
        found("melonds", root),
        [one(
            "New Super Mario Bros",
            &[
                "NDS/New Super Mario Bros. (USA).sav",
                "NDS/New Super Mario Bros. (USA).sav.2"
            ]
        )]
    );
}

#[test]
fn ares_and_retroarch_take_the_saves_of_every_system() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path();
    shared_rom_folder(root);
    // ares: what ares writes next to a ROM; not the save state `.bs1`,
    // not a `.wav` of another program.
    let ares: Vec<String> = found("ares", root)
        .into_iter()
        .flat_map(|(_, files)| files)
        .collect();
    assert!(ares.contains(&"N64/Mario Kart 64 (USA).eeprom".to_owned()));
    assert!(ares.contains(&"GB/Tetris (World) (En,Ja).sav".to_owned()));
    assert!(
        !ares
            .iter()
            .any(|f| has_ending(f, "bs1") || has_ending(f, "wav"))
    );
    // RetroArch: `.srm` (and `.rtc`) of every core.
    assert_eq!(
        found("retroarch", root),
        [
            // Only a language list is taken off the name (as for
            // `RetroArch`'s own saves folder).
            one(
                "Super Mario World (USA)",
                &["SNES/Super Mario World (USA).srm"]
            ),
            one("Tetris (World)", &["GB/Tetris (World) (En,Ja).srm"]),
        ]
    );
}

#[test]
fn an_empty_or_missing_folder_has_no_games() {
    let tmp = tempfile::tempdir().expect("tempdir");
    assert_eq!(find_in_rom_folder("melonds", tmp.path()), Some(Vec::new()));
    let missing = tmp.path().join("missing");
    assert_eq!(find_in_rom_folder("mgba", &missing), Some(Vec::new()));
}

#[test]
fn differs_from_3x_mgba_reads_the_chosen_folder() {
    // 3.x passed the chosen folder to `find_mgba_profiles`, which ignores
    // its argument: the saves next to the ROMs were never found. 4.0
    // reads the chosen folder.
    let tmp = tempfile::tempdir().expect("tempdir");
    touch(tmp.path(), "Kirby.gba");
    touch(tmp.path(), "Kirby.sav");
    assert_eq!(found("mgba", tmp.path()), [one("Kirby", &["Kirby.sav"])]);
}

#[test]
fn differs_from_3x_snes9x_reads_the_saves_next_to_the_roms() {
    // 3.x took the chosen folder for the executable's folder and looked
    // only in its `Saves` sub-folder. 4.0 reads the folder and two levels
    // below it.
    let tmp = tempfile::tempdir().expect("tempdir");
    touch(tmp.path(), "Zelda.sfc");
    touch(tmp.path(), "Zelda.srm");
    touch(tmp.path(), "USA/Mario.srm");
    assert_eq!(
        found("snes9x", tmp.path()),
        [
            one("Mario", &["USA/Mario.srm"]),
            one("Zelda", &["Zelda.srm"])
        ]
    );
}

#[test]
fn differs_from_3x_melonds_reads_only_the_chosen_folder() {
    // 3.x took the chosen folder for the executable's folder and guessed
    // ROM folders from it and from every drive (what froze the PC). 4.0
    // reads the chosen folder only, at most two levels down.
    let tmp = tempfile::tempdir().expect("tempdir");
    let chosen = tmp.path().join("DS");
    touch(&chosen, "Mario.nds");
    touch(&chosen, "Mario.sav");
    touch(&chosen, "a/b/c/Deep.sav");
    touch(tmp.path(), "Beside.sav");
    assert_eq!(found("melonds", &chosen), [one("Mario", &["Mario.sav"])]);
}
