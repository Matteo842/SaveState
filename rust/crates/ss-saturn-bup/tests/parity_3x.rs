//! The crate against SaveState 3.x (`emulator_utils/ymir_manager.py`),
//! run by `cargo xtask parity-bup` on synthetic backup RAM images: same
//! listing, same `.bup` files, same image after an import, except the
//! differences named `differs_from_3x_*`, each with its reason.

mod common;

use common::{IMAGES, bup, bup_bytes, contents, image, open, parity, sha256_hex};
use serde_json::Value;
use ss_saturn_bup::{BackupRam, BupError, Imported, SaveEntry, SaveFile};

/// Images 3.x reads wrongly: tests of their own below.
const NOT_COMPARED: [&str; 2] = ["crosslinked", "interleaved"];

/// (image, save) whose `.bup` differs on purpose.
const BUP_DIFFERENCES: [(&str, &str); 1] = [("japanese", "GRANDIA_01")];

/// Restore cases where the 3.x image is the 4.0 one, byte for byte. In
/// every other case 3.x writes over other saves (see below).
const SAME_IMPORT: [&str; 3] = ["empty-add", "singles-grow", "singles-shrink"];

/// Restore cases where 3.x writes the new save over blocks of other saves.
const IMPORT_OVER_OTHER_SAVES: [&str; 6] = [
    "singles-add",
    "basic-replace-first",
    "basic-replace-same-size",
    "fragmented-grow",
    "fragmented-grow-last",
    "cart-4m-grow",
];

fn results() -> Value {
    parity("bup.json")
}

fn listing(ram: &BackupRam) -> Vec<(String, String, u64)> {
    ram.saves()
        .iter()
        .map(|save| {
            (
                save.name(),
                save.header().comment_text(),
                u64::from(save.size()),
            )
        })
        .collect()
}

fn listing_3x(value: &Value) -> Vec<(String, String, u64)> {
    value
        .as_array()
        .expect("listing")
        .iter()
        .map(|save| {
            (
                save["filename"].as_str().expect("filename").to_owned(),
                save["comment"].as_str().expect("comment").to_owned(),
                save["size"].as_u64().expect("size"),
            )
        })
        .collect()
}

#[test]
fn the_fixtures_are_the_ones_3x_saw() {
    let results = results();
    for name in IMAGES {
        assert_eq!(
            sha256_hex(&image(name)),
            results["images"][name]["sha256"],
            "{name}"
        );
    }
}

#[test]
fn listing_matches_3x() {
    let results = results();
    for name in IMAGES.iter().filter(|name| !NOT_COMPARED.contains(name)) {
        let ram = open(name);
        assert_eq!(ram.damaged(), &[], "{name}");
        assert_eq!(
            listing(&ram),
            listing_3x(&results["images"][name]["listing"]),
            "{name}"
        );
    }
}

#[test]
fn bup_files_match_3x() {
    let results = results();
    let mut compared = 0;
    for name in IMAGES.iter().filter(|name| !NOT_COMPARED.contains(name)) {
        let ram = open(name);
        let extract = results["images"][name]["extract"]
            .as_object()
            .expect("extract");
        for (save, outcome) in extract {
            if !outcome["ok"].as_bool().expect("ok") || BUP_DIFFERENCES.contains(&(name, save)) {
                continue;
            }
            let bup = ram.export_vmem(save).expect("export");
            assert_eq!(sha256_hex(&bup), outcome["sha256"], "{name} {save}");
            compared += 1;
        }
    }
    assert_eq!(compared, 17);
}

/// Imports into images where 3.x does it right give the same image.
#[test]
fn imports_match_3x() {
    let results = results();
    for case in SAME_IMPORT {
        let expected = &results["restores"][case];
        assert!(expected["ok"].as_bool().expect("ok"), "{case}");
        let mut ram = open(expected["image"].as_str().expect("image"));
        ram.import(&bup(expected["bup"].as_str().expect("bup")), true)
            .unwrap_or_else(|e| panic!("{case}: {e}"));
        assert_eq!(sha256_hex(&ram.into_image()), expected["sha256"], "{case}");
    }
}

/// 3.x takes as free every block whose first byte has no "in use" bit:
/// that is true of every block of a save but its first one. So it writes
/// the new save over the other saves of the backup RAM, says the restore
/// worked, and the other games lose their saves. 4.0 uses only the blocks
/// no save lists (as the Saturn BIOS and Ymir do).
#[test]
fn differs_from_3x_import_never_writes_over_other_saves() {
    let results = results();
    for case in IMPORT_OVER_OTHER_SAVES {
        let expected = &results["restores"][case];
        let image_name = expected["image"].as_str().expect("image");
        let file = bup(expected["bup"].as_str().expect("bup"));
        let target = file.header.name();

        // 3.x: another save's `.bup` is no longer what it was.
        let before = &results["images"][image_name]["extract"];
        let after = &expected["extract"];
        assert!(expected["ok"].as_bool().expect("ok"), "{case}");
        let damaged_by_3x = before
            .as_object()
            .expect("extract")
            .iter()
            .filter(|(save, _)| **save != target)
            .any(|(save, outcome)| after[save]["sha256"] != outcome["sha256"]);
        assert!(damaged_by_3x, "{case}: 3.x no longer damages other saves");

        // 4.0: every other save is untouched, the new one reads back.
        let mut ram = open(image_name);
        let others: Vec<_> = contents(&ram)
            .into_iter()
            .filter(|(name, _)| *name != target)
            .collect();
        ram.import(&file, true)
            .unwrap_or_else(|e| panic!("{case}: {e}"));
        let ram = BackupRam::open(ram.into_image()).expect("reopen");
        assert_eq!(ram.damaged(), &[], "{case}");
        let now = contents(&ram);
        for other in &others {
            assert!(now.contains(other), "{case}: {} changed", other.0);
        }
        assert_eq!(ram.export(&target).expect("export").data, file.data);
    }
}

/// The 3.x import counts the free blocks the same wrong way, so on a full
/// backup RAM it "finds" room in the blocks of the other save and
/// overwrites it. 4.0 says there is no room and changes nothing.
#[test]
fn differs_from_3x_full_backup_ram_is_refused() {
    let results = results();
    let expected = &results["restores"]["full-no-room"];
    assert!(expected["ok"].as_bool().expect("ok"));
    assert_ne!(
        expected["extract"]["BIG_SAVE_01"]["sha256"],
        results["images"]["full"]["extract"]["BIG_SAVE_01"]["sha256"]
    );

    let mut ram = open("full");
    let before = ram.clone();
    assert_eq!(
        ram.import(&bup("too-big"), true),
        Err(BupError::NoSpace {
            needed: 104,
            available: 26
        })
    );
    assert_eq!(ram, before);
}

/// 3.x imports a `.bup` that is shorter than its header says, with the
/// data it has, and calls it a success. 4.0 refuses the file.
#[test]
fn differs_from_3x_truncated_bup_is_refused() {
    let results = results();
    let expected = &results["restores"]["basic-truncated-bup"];
    assert!(expected["ok"].as_bool().expect("ok"));
    let sonic = listing_3x(&expected["listing"])
        .into_iter()
        .find(|save| save.0 == "SONIC_R_01")
        .expect("listed");
    assert_eq!(sonic.2, 200);

    assert_eq!(
        SaveFile::parse(&bup_bytes("truncated")),
        Err(BupError::Truncated {
            expected: 0x40 + 300,
            actual: 0x40 + 200
        })
    );
}

/// 3.x writes the comment again from its text, padded with spaces; 4.0
/// writes the bytes of the `.bup` as they are (as Ymir does). Same image
/// once the padding is changed.
#[test]
fn differs_from_3x_comment_bytes_are_kept_on_import() {
    let results = results();
    let expected = &results["restores"]["empty-add-short-comment"];
    let mut ram = open("empty");
    ram.import(&bup("rally-new"), true).expect("import");
    let save = ram.find("SEGARALLY_0").expect("listed");
    assert_eq!(&save.header().comment, b"RECORDS\0\0\0");
    let first = usize::from(save.blocks()[0]) * 64;
    let mut image = ram.into_image();
    assert_ne!(sha256_hex(&image), expected["sha256"]);
    image[first + 0x10..first + 0x1A].copy_from_slice(b"RECORDS   ");
    assert_eq!(sha256_hex(&image), expected["sha256"]);
}

/// 3.x writes the `.bup` comment from its text with the trailing spaces
/// cut; 4.0 copies the bytes of the backup RAM. Same file otherwise.
#[test]
fn differs_from_3x_comment_spaces_are_kept_in_the_bup() {
    let results = results();
    let ram = open("japanese");
    let mut bup = ram.export_vmem("GRANDIA_01").expect("export");
    assert_eq!(&bup[0x1C..0x27], b"DISC 1    \0");
    bup[0x1C..0x26].copy_from_slice(b"DISC 1\0\0\0\0");
    assert_eq!(
        sha256_hex(&bup),
        results["images"]["japanese"]["extract"]["GRANDIA_01"]["sha256"]
    );
}

/// 3.x decodes a Japanese comment and cannot encode it back as Latin-1:
/// the backup of every save with a kana or kanji comment fails. 4.0 copies
/// the bytes.
#[test]
fn differs_from_3x_japanese_comments_are_backed_up() {
    let results = results();
    assert_eq!(
        results["images"]["japanese"]["extract"]["SAKURA_TAI"]["ok"],
        false
    );
    let ram = open("japanese");
    let bup = ram.export_vmem("SAKURA_TAI").expect("export");
    let file = SaveFile::parse(&bup).expect("parse");
    assert_eq!(file.header.comment_text(), "ｾｰﾌﾞﾃﾞｰﾀ");
    assert_eq!(file, ram.export("SAKURA_TAI").expect("export"));
}

/// An interleaved image (twice the size, `FF` on every even byte; Ymir
/// reads them) is "an unknown size" for 3.x: no saves, no restore.
#[test]
fn differs_from_3x_interleaved_images_are_read_and_written() {
    let results = results();
    assert_eq!(
        results["images"]["interleaved"]["listing"],
        Value::Array(Vec::new())
    );
    assert_eq!(results["restores"]["interleaved-replace"]["ok"], false);

    let mut ram = open("interleaved");
    assert!(ram.is_interleaved());
    let names: Vec<String> = ram.saves().iter().map(SaveEntry::name).collect();
    assert_eq!(names, ["PANZER_SAGA", "DAYTONA_USA"]);
    let daytona = ram.export("DAYTONA_USA").expect("export");
    let file = bup("panzer-new");
    assert_eq!(ram.import(&file, true), Ok(Imported::Replaced));
    let image = ram.into_image();
    assert_eq!(image.len(), 64 * 1024);
    assert!(image.iter().step_by(2).all(|&byte| byte == 0xFF));
    let ram = BackupRam::open(image).expect("reopen");
    assert_eq!(ram.export("PANZER_SAGA").expect("export").data, file.data);
    assert_eq!(ram.export("DAYTONA_USA").expect("export"), daytona);
}

/// Two saves that list the same block: 3.x reads both (one with the other
/// one's data) and imports into the image. 4.0 sets both aside, cannot
/// export them, and writes nothing into such an image.
#[test]
fn differs_from_3x_crossed_saves_are_damaged() {
    let results = results();
    assert_eq!(
        listing_3x(&results["images"]["crosslinked"]["listing"]).len(),
        3
    );
    assert_eq!(results["restores"]["crosslinked-add"]["ok"], true);

    let mut ram = open("crosslinked");
    let names: Vec<String> = ram.saves().iter().map(SaveEntry::name).collect();
    assert_eq!(names, ["CLEAN_C"]);
    let damaged: Vec<&str> = ram.damaged().iter().map(|d| d.name.as_str()).collect();
    assert_eq!(damaged, ["CROSS_A", "CROSS_B"]);
    assert!(matches!(ram.export("CROSS_A"), Err(BupError::Damaged(_))));
    assert!(ram.export("CLEAN_C").is_ok());
    let before = ram.clone();
    assert!(matches!(
        ram.import(&bup("rally-ten"), true),
        Err(BupError::Damaged(_))
    ));
    assert_eq!(ram, before);
}
