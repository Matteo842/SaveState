//! Comparison with 3.x for Ymir (Sega Saturn).
//!
//! `cargo xtask parity-emulators` ran the real 3.x code on the worlds of
//! `rust/tests/fixtures/emulators/ymir/cases.json` (synthetic backup RAM
//! images, never real ones) and saved what it found in
//! `rust/tests/parity/emulators/ymir/`. Same rule as `parity.rs`:
//! recognition identical, every save 3.x finds is found by 4.0 with the
//! same `saturn_save_id`, every other difference is a `differs_from_3x_*`
//! test.
//!
//! One difference is everywhere: a 3.x entry holds the folder of the
//! image (`.../state`), a 4.0 entry the image itself (`.../bup-int.bin`).
//! See [`differs_from_3x_profile_is_the_image_not_its_folder`].

use std::path::{Path, PathBuf};

use serde_json::Value;
use ss_emulators::fixture;

const FAMILY: &str = "ymir";
/// The portable profile folder of the worlds.
const PORTABLE: &str = "<ROOT>/emus/ymir";
/// The installed profile folder of the Windows worlds.
const INSTALLED: &str = "<ROOT>/appdata/StrikerX3/Ymir";

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

fn worlds() -> Vec<Value> {
    let path = workspace().join(format!("tests/fixtures/emulators/{FAMILY}/cases.json"));
    let spec: Value =
        serde_json::from_str(&std::fs::read_to_string(path).expect("cases.json")).expect("json");
    spec["worlds"].as_array().expect("worlds").clone()
}

/// One entry of the list, 3.x or 4.0.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Entry {
    name: String,
    label: String,
    paths: Vec<String>,
    /// The save in the backup RAM (3.x `saturn_save_id`); empty for plain
    /// files.
    save: String,
}

fn entries(scan: &Value) -> Vec<Entry> {
    scan["games"]
        .as_array()
        .expect("games")
        .iter()
        .map(|g| Entry {
            name: g["name"].as_str().unwrap_or_default().to_owned(),
            label: g["label"].as_str().unwrap_or_default().to_owned(),
            paths: g["paths"]
                .as_array()
                .expect("paths")
                .iter()
                .map(|p| p.as_str().expect("path").to_owned())
                .collect(),
            save: g["saturn_save_id"].as_str().unwrap_or_default().to_owned(),
        })
        .collect()
}

/// 3.x and 4.0 entries of the one drop of world `name`; the recognition
/// and the emulator key are checked to be the same.
fn run(name: &str) -> (Vec<Entry>, Vec<Entry>) {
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
    assert_eq!(new["recognize"], old["recognize"], "{name}: recognition");
    let (o, n) = (&old["scans"][0], &new["scans"][0]);
    assert_eq!(n["key"], o["key"], "{name}: emulator key");
    assert_eq!(n["key"], "ymir", "{name}: emulator key");
    (entries(o), entries(n))
}

/// A 4.0 entry of one save in a backup RAM image.
fn save(name: &str, label: &str, image: &str, save_id: &str) -> Entry {
    Entry {
        name: name.to_owned(),
        label: label.to_owned(),
        paths: vec![image.to_owned()],
        save: save_id.to_owned(),
    }
}

/// A 4.0 entry of plain files.
fn files(name: &str, paths: &[String]) -> Entry {
    Entry {
        name: name.to_owned(),
        label: String::new(),
        paths: paths.to_vec(),
        save: String::new(),
    }
}

fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or(path, |(dir, _)| dir)
}

/// Every save 3.x lists is listed by 4.0 with the same name and
/// `saturn_save_id`, on an image in the folder 3.x gave; every plain 3.x
/// entry is backed up by a 4.0 entry (the same folder, or its files).
/// `except`: 3.x entries 4.0 drops on purpose (by 3.x name).
fn covers_3x(world: &str, old: &[Entry], new: &[Entry], except: &[&str]) {
    for entry in old {
        if except.contains(&entry.name.as_str()) {
            continue;
        }
        let found = if entry.save.is_empty() {
            let folder = &entry.paths[0];
            new.iter().any(|n| {
                n.save.is_empty()
                    && n.paths
                        .iter()
                        .any(|p| p == folder || parent(p) == folder.as_str())
            })
        } else {
            new.iter().any(|n| {
                n.save == entry.save
                    && n.name == entry.name
                    && entry.paths.iter().any(|dir| parent(&n.paths[0]) == dir)
            })
        };
        assert!(
            found,
            "{world}: 3.x entry {entry:?} not found in 4.0 {new:#?}"
        );
    }
}

#[test]
fn installed_ymir_lists_each_save_of_the_internal_memory() {
    let (old, new) = run("installed");
    let image = format!("{INSTALLED}/state/bup-int.bin");
    assert_eq!(
        new,
        [
            save(
                "Sega Rally Championship",
                "bup-int.bin",
                &image,
                "SEGARALLY_0"
            ),
            save("NiGHTS into Dreams", "bup-int.bin", &image, "NIGHTS_1"),
            save("Sonicjam", "bup-int.bin", &image, "SONICJAM_01"),
            files(
                "SEGARALLY 0 (Exported)",
                &[format!("{INSTALLED}/backup/exported")]
            ),
        ]
    );
    covers_3x("installed", &old, &new, &[]);
}

#[test]
fn portable_ymir_lists_the_internal_memory_and_the_cartridge() {
    let (old, new) = run("portable");
    let int = format!("{PORTABLE}/state/bup-int.bin");
    let ext = format!("{PORTABLE}/state/bup-ext-32M.bin");
    assert_eq!(
        new,
        [
            save(
                "Sega Rally Championship",
                "bup-int.bin",
                &int,
                "SEGARALLY_0"
            ),
            save("Panzer Dragoon", "bup-int.bin", &int, "PANZER_01"),
            save(
                "Sega Rally Championship",
                "bup-ext-32M.bin",
                &ext,
                "SEGARALLY_0"
            ),
            save("Dezaemon2", "bup-ext-32M.bin", &ext, "DEZAEMON2"),
        ]
    );
    covers_3x("portable", &old, &new, &[]);
}

#[test]
fn linux_ymir_uses_xdg_data_home() {
    let (old, new) = run("linux-xdg");
    assert_eq!(
        new,
        [save(
            "Sonic R",
            "bup-int.bin",
            "<ROOT>/xdg-data/StrikerX3/Ymir/state/bup-int.bin",
            "SONIC_R"
        )]
    );
    covers_3x("linux-xdg", &old, &new, &[]);
}

#[test]
fn folders_3x_are_still_looked_at() {
    let (old, new) = run("folders-3x");
    let state = format!("{PORTABLE}/state");
    assert_eq!(
        new,
        [
            save(
                "Sonic R",
                "bup-int.bin",
                &format!("{PORTABLE}/backup/bup-int.bin"),
                "SONIC_R"
            ),
            save(
                "Shining Force III",
                "bup-ext-4M.bin",
                &format!("{PORTABLE}/bup-ext-4M.bin"),
                "SHINING_A"
            ),
            files(
                "NIGHTS 1, SONIC R (Exported)",
                &[format!("{PORTABLE}/backup/exported")]
            ),
            files(
                "NIGHTS 1, SONIC R (Exported)",
                &[
                    format!("{state}/NIGHTS_1_20261201_0900.bup"),
                    format!("{state}/SONIC_R_20261201_0901.ymbup"),
                ]
            ),
            files(
                "Panzer",
                &[format!("{state}/Panzer.bcr"), format!("{state}/Panzer.bkr")]
            ),
        ]
    );
    // 3.x named both exported entries after the first file only.
    covers_3x("folders-3x", &old, &new, &[]);
}

/// 3.x gave the folder of the image (`.../state`) as the profile path, so
/// its own Ymir backup (which looks for `bup-int.bin` or `bup-ext*` among
/// the paths) never ran: the whole folder was zipped, and a restore put
/// back every save of every game (and Ymir's other state files) as they
/// were. 4.0 gives the image and the save, so only that save is backed up
/// and restored.
#[test]
fn differs_from_3x_profile_is_the_image_not_its_folder() {
    let (old, new) = run("installed");
    assert_eq!(old[0].paths, [format!("{INSTALLED}/state")]);
    assert_eq!(old[0].save, "SEGARALLY_0");
    assert_eq!(new[0].paths, [format!("{INSTALLED}/state/bup-int.bin")]);
    assert_eq!(new[0].save, "SEGARALLY_0");
}

/// 3.x kept one save name over all images (the first found) and only the
/// last `bup-int.bin` of all folders: a save on both the console memory
/// and the cartridge, or in both the portable and the installed folder,
/// showed once or not at all. 4.0 lists every image; the same save on two
/// images is one game with two choices in the window (labels).
#[test]
fn differs_from_3x_every_image_is_listed() {
    let (old, new) = run("portable");
    let sega_old: Vec<&Entry> = old.iter().filter(|e| e.save == "SEGARALLY_0").collect();
    let sega_new: Vec<&Entry> = new.iter().filter(|e| e.save == "SEGARALLY_0").collect();
    assert_eq!((sega_old.len(), sega_new.len()), (1, 2));

    let (old, new) = run("installed-and-portable");
    assert_eq!(old.len(), 1, "3.x: only the installed image");
    assert_eq!(old[0].save, "NIGHTS_1");
    let installed = format!("{INSTALLED}/state/bup-int.bin");
    assert_eq!(
        new,
        [
            save(
                "Grandia",
                "bup-int.bin",
                &format!("{PORTABLE}/state/bup-int.bin"),
                "GRANDIA_01"
            ),
            // The second `bup-int.bin` is told apart by its whole path
            // (the world root is replaced, the label is not).
            Entry {
                label: new[1].label.clone(),
                ..save("NiGHTS into Dreams", "", &installed, "NIGHTS_1")
            },
        ]
    );
    assert!(
        new[1]
            .label
            .replace('\\', "/")
            .ends_with("StrikerX3/Ymir/state/bup-int.bin")
    );
    covers_3x("installed-and-portable", &old, &new, &[]);

    let (old, new) = run("linux");
    assert_eq!(old.len(), 1, "3.x: no Flatpak folder");
    let flatpak =
        "<ROOT>/home/.var/app/io.github.strikerx3.ymir/data/StrikerX3/Ymir/state/bup-int.bin";
    assert_eq!(new.len(), 2);
    assert_eq!(new[1].paths, [flatpak]);
    assert_eq!(new[1].save, "NIGHTS_1");
    covers_3x("linux", &old, &new, &[]);
}

/// Ymir can keep one image per game (`backup/games/bup-int-<game>.bin`,
/// cartridges `bup-ext-32M-<game>.bin`) and move the images and folders in
/// its settings (`Ymir.toml`). 3.x looked at neither.
#[test]
fn differs_from_3x_per_game_and_settings_images() {
    let (old, new) = run("per-game");
    assert_eq!(old.len(), 1);
    let games = format!("{PORTABLE}/backup/games");
    assert_eq!(
        new,
        [
            save(
                "Sonic R",
                "bup-int.bin",
                &format!("{PORTABLE}/state/bup-int.bin"),
                "SONIC_R"
            ),
            save(
                "Dezaemon2",
                "bup-ext-32M-Dezaemon 2 [T-4402G].bin",
                &format!("{games}/bup-ext-32M-Dezaemon 2 [T-4402G].bin"),
                "DEZAEMON2"
            ),
            save(
                "Grandia",
                "bup-int-Grandia [T-4507G].bin",
                &format!("{games}/bup-int-Grandia [T-4507G].bin"),
                "GRANDIA_01"
            ),
        ]
    );
    covers_3x("per-game", &old, &new, &[]);

    if fixture::skipped_on_this_host(FAMILY, "settings-paths") {
        return;
    }
    let (old, new) = run("settings-paths");
    assert_eq!(old, []);
    assert_eq!(
        new,
        [
            save(
                "Sonic R",
                "my-int.bin",
                "<ROOT>/saturn/state/my-int.bin",
                "SONIC_R"
            ),
            save(
                "Radiant Silvergun",
                "big.bin",
                "<ROOT>/saturn/carts/big.bin",
                "RADIANT_0"
            ),
        ]
    );
}

/// 3.x looked at `backup/exported` only when `backup` itself held a save
/// file; Ymir keeps nothing there by default (the images are in `state`),
/// so the exported saves were missed.
#[test]
fn differs_from_3x_exported_saves_found_on_their_own() {
    let (old, new) = run("installed");
    assert!(old.iter().all(|e| !e.name.contains("Exported")));
    assert!(new.iter().any(|e| e.name == "SEGARALLY 0 (Exported)"));
}

/// Exported saves: 3.x named the entry after the first file only
/// (`NIGHTS 1 (Exported)` for a folder with Sonic R too) and, for
/// `.bup` files left next to the images, backed up the whole folder (the
/// images too). 4.0 names every save and takes only those files.
#[test]
fn differs_from_3x_exported_saves_named_and_taken_alone() {
    let (old, new) = run("folders-3x");
    let old_state = old
        .iter()
        .find(|e| {
            e.paths == [format!("{PORTABLE}/state")]
                && e.save.is_empty()
                && e.name.contains("Exported")
        })
        .expect("3.x state exports");
    assert_eq!(old_state.name, "NIGHTS 1 (Exported)");
    let new_state = &new[3];
    assert_eq!(new_state.name, "NIGHTS 1, SONIC R (Exported)");
    assert!(
        new_state
            .paths
            .iter()
            .all(|p| matches!(p.rsplit_once('.'), Some((_, "bup" | "ymbup"))))
    );
}

/// A memory with no save (`empty`) or one 3.x cannot read (`interleaved`,
/// the format of other emulators that Ymir reads) gave a 3.x entry
/// "Saturn Backup RAM" of the whole folder. 4.0: an empty memory has
/// nothing to back up (no entry); the interleaved one is read, save by
/// save.
#[test]
fn differs_from_3x_no_whole_folder_entry() {
    let (old, new) = run("empty");
    assert_eq!(old.len(), 1);
    assert_eq!(old[0].name, "Saturn Backup RAM");
    assert_eq!(new, []);

    let (old, new) = run("interleaved");
    assert_eq!(old[0].name, "Saturn Backup RAM");
    assert_eq!(
        new,
        [save(
            "Sega Rally Championship",
            "bup-int.bin",
            &format!("{PORTABLE}/state/bup-int.bin"),
            "SEGARALLY_0"
        )]
    );
}

/// Names: 3.x took a name of its table found anywhere in the save name,
/// or containing it, and had two catch-all names; 4.0 takes the whole name
/// or the longest table name it starts with. Saves of different games that
/// get the same name show their save name too: 3.x gave both the same
/// profile name, so the second one could never be added.
#[test]
fn differs_from_3x_names() {
    let (old, new) = run("names");
    let names = |list: &[Entry]| -> Vec<(String, String)> {
        list.iter()
            .map(|e| (e.save.clone(), e.name.clone()))
            .collect()
    };
    let pairs = |list: &[(&str, &str)]| -> Vec<(String, String)> {
        list.iter()
            .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
            .collect()
    };
    assert_eq!(
        names(&old),
        pairs(&[
            ("SAKURA_01", "Sakura Taisen"),
            ("SAKURA_02", "Sakura Taisen"),
            ("VIRTUAON_01", "Virtua Game"),
            ("SEGAAGES_GF", "Sega Game"),
            ("DAY", "Daytona USA"),
        ])
    );
    assert_eq!(
        names(&new),
        pairs(&[
            ("SAKURA_01", "Sakura Taisen (SAKURA_01)"),
            ("SAKURA_02", "Sakura Taisen (SAKURA_02)"),
            ("VIRTUAON_01", "Virtuaon"),
            ("SEGAAGES_GF", "Segaages GF"),
            ("DAY", "Day"),
        ])
    );
}
