//! The 4.0 card code against SaveState 3.x (mymc+), run as a black-box
//! oracle by `cargo xtask parity-ps2mc` on synthetic cards. The cards and
//! the save folders are in `rust/tests/fixtures/ps2mc/`, the 3.x results in
//! `rust/tests/parity/ps2mc/`.
//!
//! What must hold:
//! - the same save folders and the same names as 3.x shows;
//! - the same files when a save is exported (backup);
//! - after a restore, a card byte-identical to the one 3.x writes;
//! - where 3.x has a bug, a `differs_from_3x_*` test names it.

mod common;

use std::fs;

use common::{CARDS, card_image, parity, restore_clock, sha256_hex, source_files, workspace};
use serde_json::Value;
use ss_ps2mc::{CardError, MemoryCard, SaveFile, decode_shift_jis};

/// Restores where 3.x does not write a correct card; each has its own
/// `differs_from_3x_*` test below.
const RESTORES_3X_GETS_WRONG: [&str; 2] = ["replace-nested-save", "card-too-full"];

fn open(name: &str) -> MemoryCard {
    MemoryCard::open(card_image(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

fn restore_case(results: &Value, case: &str) -> Value {
    results["restores"]
        .as_array()
        .expect("restores")
        .iter()
        .find(|restore| restore["case"] == case)
        .unwrap_or_else(|| panic!("no restore case {case}"))
        .clone()
}

fn listing(card: &MemoryCard) -> Vec<String> {
    card.save_folders()
        .expect("save folders")
        .into_iter()
        .map(|folder| format!("{}/", folder.name))
        .collect()
}

/// (path, size, SHA-256) of files, as `ps2mc.json` lists exports.
fn summary(files: &[SaveFile]) -> Vec<(String, u64, String)> {
    files
        .iter()
        .map(|file| {
            (
                file.path.clone(),
                file.data.len() as u64,
                sha256_hex(&file.data),
            )
        })
        .collect()
}

fn summary_3x(files: &Value) -> Vec<(String, u64, String)> {
    files
        .as_array()
        .expect("files")
        .iter()
        .map(|file| {
            (
                file["path"].as_str().expect("path").to_owned(),
                file["size"].as_u64().expect("size"),
                file["sha256"].as_str().expect("sha256").to_owned(),
            )
        })
        .collect()
}

/// Runs one restore case of `ps2mc.json` with the 4.0 code.
fn restore_4x(
    results: &Value,
    restore: &Value,
    files: &[SaveFile],
) -> Result<MemoryCard, CardError> {
    let mut card = open(restore["target_card"].as_str().expect("target card"));
    let save_dir = restore["save_dir"].as_str().expect("save dir");
    card.replace_folder(save_dir, files, restore_clock(results))?;
    Ok(card)
}

/// Keeps a card that differs from the 3.x one, for comparing by hand with
/// `rust/target/ps2mc-oracle/<case>.ps2`.
fn keep_mismatch(case: &str, image: &[u8]) -> String {
    let folder = workspace().join("target/ps2mc-mismatch");
    let path = folder.join(format!("{case}.ps2"));
    let _ = fs::create_dir_all(&folder);
    let _ = fs::write(&path, image);
    path.display().to_string()
}

#[test]
fn the_fixture_cards_are_the_ones_3x_wrote() {
    let results = parity("ps2mc.json");
    for name in CARDS {
        let expected = &results["cards"][name];
        let image = card_image(name);
        assert_eq!(
            Some(image.len() as u64),
            expected["size"].as_u64(),
            "{name}"
        );
        assert_eq!(sha256_hex(&image), expected["sha256"], "{name}");
        let card = MemoryCard::open(image).unwrap();
        assert_eq!(
            Some(card.has_spare_areas()),
            expected["ecc"].as_bool(),
            "{name}"
        );
    }
}

#[test]
fn save_folders_and_names_match_3x() {
    let results = parity("ps2mc.json");
    for name in CARDS {
        let folders = open(name).save_folders().unwrap();
        let expected = results["cards"][name]["listing"].as_array().unwrap();
        assert_eq!(folders.len(), expected.len(), "{name}");
        for (folder, expected) in folders.iter().zip(expected) {
            assert_eq!(format!("{}/", folder.name), expected["save_dir"], "{name}");
            assert_eq!(
                folder.display_name(),
                expected["name"],
                "{name}/{}",
                folder.name
            );
        }
    }
}

#[test]
fn exported_files_match_3x() {
    let results = parity("ps2mc.json");
    let mut compared = 0;
    for name in CARDS {
        let card = open(name);
        let exports = results["cards"][name]["exports"].as_object().unwrap();
        for (folder, expected) in exports {
            if (name, folder.as_str()) == ("nested", "NESTSAVE") {
                continue; // differs_from_3x_export_keeps_sub_folders
            }
            let files = card.export_folder(folder).unwrap();
            assert_eq!(summary(&files), summary_3x(expected), "{name}/{folder}");
            compared += 1;
        }
    }
    assert!(compared >= 15, "only {compared} exports compared");
}

/// 3.x builds the path of a sub-folder without a `/`, so it looks for
/// `SAVE/SUB*` again and again and saves none of the files inside:
/// a backup of a save with sub-folders silently loses them.
#[test]
fn differs_from_3x_export_keeps_sub_folders() {
    let results = parity("ps2mc.json");
    let by_3x = summary_3x(&results["cards"]["nested"]["exports"]["NESTSAVE"]);
    let paths_3x: Vec<&str> = by_3x.iter().map(|file| file.0.as_str()).collect();
    assert_eq!(paths_3x, ["icon.sys", "TOP"]);

    let files = open("nested").export_folder("NESTSAVE").unwrap();
    // The whole folder: the tree of `nested-into-empty-card` is the same
    // save plus one empty file.
    let mut written = source_files("sources/nested-into-empty-card.zip");
    written.retain(|file| file.path != "SUB/EMPTYFILE");
    assert_eq!(summary(&files), summary(&written));
    assert!(files.iter().any(|file| file.path == "SUB/DEEP/LEAF"));
}

#[test]
fn reading_a_card_changes_nothing() {
    for name in CARDS {
        let image = card_image(name);
        let card = MemoryCard::open(image.clone()).unwrap();
        for folder in card.save_folders().unwrap() {
            card.export_folder(&folder.name).unwrap();
        }
        assert!(!card.is_modified(), "{name}");
        assert!(card.into_image() == image, "{name}");
    }
}

#[test]
fn restored_cards_are_byte_identical_to_3x() {
    let results = parity("ps2mc.json");
    let mut compared = Vec::new();
    for restore in results["restores"].as_array().unwrap() {
        let case = restore["case"].as_str().unwrap();
        if RESTORES_3X_GETS_WRONG.contains(&case) {
            continue;
        }
        assert_eq!(
            restore["ok"], true,
            "{case}: 3.x failed: {}",
            restore["message"]
        );
        let files = source_files(restore["source_zip"].as_str().unwrap());
        let card = restore_4x(&results, restore, &files).unwrap_or_else(|e| panic!("{case}: {e}"));
        assert_eq!(
            listing(&card),
            restore["listing_after"].as_array().unwrap().clone(),
            "{case}"
        );
        let image = card.into_image();
        if sha256_hex(&image) != restore["card_sha256"] {
            let kept = keep_mismatch(case, &image);
            panic!("{case}: card differs from 3.x; 4.0 card kept at {kept}");
        }
        compared.push(case.to_owned());
    }
    assert_eq!(compared.len(), 8, "{compared:?}");
}

/// The card is the same whatever order the files come in (a zip may list
/// them in any order).
#[test]
fn restore_does_not_depend_on_the_order_of_the_files() {
    let results = parity("ps2mc.json");
    for case in [
        "same-card-replace",
        "grow-in-fragmented",
        "nested-into-empty-card",
    ] {
        let restore = restore_case(&results, case);
        let mut files = source_files(restore["source_zip"].as_str().unwrap());
        files.reverse();
        let third = files.len() / 3;
        files.rotate_left(third);
        let image = restore_4x(&results, &restore, &files).unwrap().into_image();
        assert_eq!(sha256_hex(&image), restore["card_sha256"], "{case}");
    }
}

/// A restored save reads back as the files that were restored.
#[test]
fn a_restored_save_exports_as_written() {
    let results = parity("ps2mc.json");
    for restore in results["restores"].as_array().unwrap() {
        let case = restore["case"].as_str().unwrap();
        if case == "card-too-full" {
            continue;
        }
        let mut written = source_files(restore["source_zip"].as_str().unwrap());
        let card = restore_4x(&results, restore, &written).unwrap();
        let card = MemoryCard::open(card.into_image()).unwrap();
        let read = card
            .export_folder(restore["save_dir"].as_str().unwrap())
            .unwrap();
        written.sort_by(|a, b| ss_ps2mc::walk_order(&a.path, &b.path));
        assert_eq!(read, written, "{case}");
    }
}

/// 3.x deletes the old save with a function that fails on a sub-folder
/// (it joins text and bytes): the restore stops with an error after part
/// of the old save is already deleted, and that half-deleted card is
/// written. 4.0 replaces the whole save.
#[test]
fn differs_from_3x_replacing_a_save_with_sub_folders() {
    let results = parity("ps2mc.json");
    let restore = restore_case(&results, "replace-nested-save");
    assert_eq!(restore["ok"], false);
    assert_eq!(restore["card_changed"], true);

    let before = open("nested");
    let plain = before.export_folder("PLAIN").unwrap();
    let files = source_files(restore["source_zip"].as_str().unwrap());
    let card = restore_4x(&results, &restore, &files).unwrap();
    let card = MemoryCard::open(card.into_image()).unwrap();
    assert_eq!(listing(&card), listing(&before));
    assert_eq!(
        summary(&card.export_folder("NESTSAVE").unwrap()),
        summary(&files)
    );
    assert_eq!(card.export_folder("PLAIN").unwrap(), plain);
}

/// 3.x writes as much of the save as fits, cuts the last file short and
/// reports "Restore successful". 4.0 refuses the restore and leaves the
/// card as it was.
#[test]
fn differs_from_3x_a_full_card_is_left_unchanged() {
    let results = parity("ps2mc.json");
    let restore = restore_case(&results, "card-too-full");
    assert_eq!(restore["ok"], true);
    assert_eq!(restore["card_changed"], true);

    let image = card_image("full");
    let mut card = MemoryCard::open(image.clone()).unwrap();
    let files = source_files(restore["source_zip"].as_str().unwrap());
    let error = card
        .replace_folder("NEWSAVE", &files, restore_clock(&results))
        .unwrap_err();
    assert!(matches!(error, CardError::Full), "{error}");
    assert!(!card.is_modified());
    assert!(card.into_image() == image);
}

fn hex_bytes(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&text[at..at + 2], 16).expect("hex"))
        .collect()
}

/// Save titles are Shift-JIS; every byte and every two-byte sequence
/// decodes as in Python's codec, and so do 300 random strings.
#[test]
fn shift_jis_matches_python() {
    let table = parity("shift_jis.json");
    let single: Vec<char> = table["single"].as_str().unwrap().chars().collect();
    assert_eq!(single.len(), 256);
    for byte in 0..=255u8 {
        assert_eq!(
            decode_shift_jis(&[byte]),
            single[usize::from(byte)].to_string(),
            "{byte:02X}"
        );
    }

    let pairs = table["pairs"].as_object().unwrap();
    let mut characters = 0;
    for lead in 0x80..=0xFFu8 {
        if (0xA1..=0xDF).contains(&lead) {
            continue;
        }
        let row: Vec<char> = pairs
            .get(&format!("{lead:02X}"))
            .map_or_else(Vec::new, |row| row.as_str().unwrap().chars().collect());
        for trail in 0..=0xFFu8 {
            let defined = usize::from(trail)
                .checked_sub(0x40)
                .and_then(|at| row.get(at))
                .filter(|c| **c != '\0');
            let expected = match defined {
                Some(c) => {
                    characters += 1;
                    c.to_string()
                }
                None => format!("\u{FFFD}{}", single[usize::from(trail)]),
            };
            assert_eq!(
                decode_shift_jis(&[lead, trail]),
                expected,
                "{lead:02X} {trail:02X}"
            );
        }
    }
    assert!(
        characters > 6000,
        "only {characters} characters in the table"
    );

    for sample in table["samples"].as_array().unwrap() {
        let bytes = hex_bytes(sample["bytes"].as_str().unwrap());
        assert_eq!(
            decode_shift_jis(&bytes),
            sample["text"],
            "{}",
            sample["bytes"]
        );
    }
}
