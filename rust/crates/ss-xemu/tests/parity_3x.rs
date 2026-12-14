//! Byte-for-byte comparison with the 3.x `xemu_lab`.
//!
//! `cargo xtask parity-xemu` ran the Python 3.x on synthetic xemu disks and
//! saved the disks (`rust/tests/fixtures/xemu/*.qcow2.gz`) and what 3.x did
//! with them (`rust/tests/parity/xemu/xemu.json`). These tests do the same
//! with the Rust code and compare: title lists, every file of partition E,
//! the XBSV backup bytes and sidecar, and for each restore the report or
//! the error and the SHA-256 of the whole disk after it. Python is not run
//! here.

use std::fs;
use std::io::Read as _;
use std::path::{Path, PathBuf};

use flate2::read::GzDecoder;
use jiff::Timestamp;
use serde_json::{Map, Value, json};
use ss_xemu::fatx::Volume;
use ss_xemu::restore::check_target_writable;
use ss_xemu::xbsv::{self, GameBackup};
use ss_xemu::{
    BlockDevice, Error, Qcow2, RestoreOptions, RestoreReport, backup_title, list_games,
    restore_to_path,
};

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

fn parity() -> Value {
    let path = workspace().join("tests/parity/xemu/xemu.json");
    serde_json::from_str(&fs::read_to_string(&path).expect("xemu.json")).expect("json")
}

fn disk(name: &str) -> Vec<u8> {
    let path = workspace().join(format!("tests/fixtures/xemu/{name}.qcow2.gz"));
    let mut data = Vec::new();
    GzDecoder::new(fs::File::open(&path).expect("fixture"))
        .read_to_end(&mut data)
        .expect("gzip");
    data
}

fn created_at(parity: &Value) -> Timestamp {
    parity["created_at"]
        .as_str()
        .expect("created_at")
        .parse()
        .expect("time")
}

fn error_json(error: &Error) -> Value {
    json!({"class": error.python_class(), "message": error.to_string()})
}

fn listed(image: &[u8], areas: &[&str]) -> Value {
    let result = Qcow2::open(image.to_vec()).and_then(|mut device| list_games(&mut device, areas));
    match result {
        Ok(games) => json!({"games": games.iter().map(|game| json!({
            "title_id": game.title_id,
            "name": game.name,
            "area": game.area,
            "first_cluster": game.first_cluster,
        })).collect::<Vec<_>>()}),
        Err(error) => json!({"error": error_json(&error)}),
    }
}

/// Every entry of partition E, as the 3.x `walk`, with the SHA-256 of
/// each file.
fn tree(image: &[u8]) -> Value {
    let mut entries = Vec::new();
    let result = Qcow2::open(image.to_vec()).and_then(|mut device| {
        let volume = Volume::open_partition(&mut device, "E")?;
        volume.walk(&mut device, None, "", 32, &mut |device, item| {
            let entry = &item.entry;
            let mut record = json!({
                "path": item.path,
                "directory": entry.is_directory(),
                "size": entry.file_size,
                "first_cluster": entry.first_cluster,
                "guest_offset": entry.guest_offset,
            });
            if !entry.is_directory() {
                match volume.read_file(device, entry) {
                    Ok(data) => record["sha256"] = xbsv::sha256_hex(&data).into(),
                    Err(error) => record["error"] = error_json(&error),
                }
            }
            entries.push(record);
            Ok(())
        })
    });
    let mut out = json!({ "entries": entries });
    if let Err(error) = result {
        out["error"] = error_json(&error);
    }
    out
}

#[test]
fn the_disks_are_the_ones_3x_used() {
    let parity = parity();
    for (name, expected) in parity["images"].as_object().unwrap() {
        let image = disk(name);
        assert_eq!(xbsv::sha256_hex(&image), expected["sha256"], "{name}");
        assert_eq!(image.len() as u64, expected["size"], "{name}");
    }
}

#[test]
fn title_lists_match_3x() {
    let parity = parity();
    for (name, expected) in parity["images"].as_object().unwrap() {
        let image = disk(name);
        assert_eq!(
            listed(&image, &["UDATA"]),
            expected["titles_udata"],
            "{name}"
        );
        assert_eq!(
            listed(&image, &["UDATA", "TDATA"]),
            expected["titles_all"],
            "{name}"
        );
    }
}

#[test]
fn every_file_matches_3x() {
    let parity = parity();
    for (name, expected) in parity["images"].as_object().unwrap() {
        assert_eq!(tree(&disk(name)), expected["tree"], "{name}");
    }
}

fn backup_of(image: &[u8], title_id: &str, created: Timestamp) -> Result<GameBackup, Error> {
    let mut device = Qcow2::open(image.to_vec())?;
    backup_title(
        &mut device,
        title_id,
        Path::new("xbox_hdd.qcow2"),
        created,
        || Ok(xbsv::sha256_hex(image)),
    )
}

fn summary(backup: &GameBackup) -> Value {
    json!({
        "directory_entries": backup.directory_entries.len(),
        "fat_runs": backup.fat_runs.iter()
            .map(|run| json!([run.first_cluster, run.guest_offset, run.blob.len()]))
            .collect::<Vec<_>>(),
        "data_clusters": backup.data_chunks.iter().map(|chunk| chunk.cluster).collect::<Vec<_>>(),
        "envelopes": backup.qcow2_envelopes.iter().map(|e| e.guest_cluster).collect::<Vec<_>>(),
        "qcow2_cluster_size": backup.qcow2_cluster_size,
    })
}

/// The sidecar without the two fields that depend on where the file was:
/// `source_path`, and `bin_file` (3.x writes a temporary name there, 4.0
/// writes `xemu_save.bin`: intended difference).
fn comparable_sidecar(sidecar: &Map<String, Value>) -> Map<String, Value> {
    let mut sidecar = sidecar.clone();
    sidecar.remove("source_path");
    sidecar.remove("bin_file");
    sidecar
}

#[test]
fn backups_match_3x_byte_for_byte() {
    let parity = parity();
    let created = created_at(&parity);
    for (case, expected) in parity["backups"].as_object().unwrap() {
        let image = disk(expected["disk"].as_str().unwrap());
        let title_id = expected["title_id"].as_str().unwrap();
        match backup_of(&image, title_id, created) {
            Err(error) => assert_eq!(error_json(&error), expected["error"], "{case}"),
            Ok(backup) => {
                assert!(
                    expected.get("error").is_none(),
                    "{case}: 3.x failed, Rust did not"
                );
                let bin = xbsv::serialize(&backup).unwrap();
                assert_eq!(xbsv::sha256_hex(&bin), expected["xbsv_sha256"], "{case}");
                assert_eq!(bin.len() as u64, expected["xbsv_size"], "{case}");
                assert_eq!(summary(&backup), expected["summary"], "{case}");
                let sidecar = xbsv::sidecar(&backup, &bin, xbsv::BIN_NAME);
                assert_eq!(sidecar["bin_file"], "xemu_save.bin");
                let python = expected["sidecar"].as_object().unwrap();
                assert_eq!(
                    comparable_sidecar(&sidecar),
                    comparable_sidecar(python),
                    "{case}"
                );
                assert_eq!(
                    xbsv::deserialize(&bin, None).unwrap().data_chunks,
                    backup.data_chunks
                );
            }
        }
    }
}

fn report_json(report: &RestoreReport) -> Value {
    json!({
        "title_id": report.title_id,
        "directory_entries": report.directory_entries,
        "fat_bytes": report.fat_bytes,
        "data_clusters": report.data_clusters,
        "verified": report.verified,
        "clusters_allocated": report.clusters_allocated,
        "host_bytes_grown": report.host_bytes_grown,
        "allocate_used": report.allocate_used,
        "envelopes_written": report.envelopes_written,
        "mode": report.mode.as_str(),
        "clusters_remapped": report.clusters_remapped,
        "rolled_back": report.rolled_back,
        "peer_titles_verified": report.peer_titles_verified,
    })
}

/// The XBSV bytes and sidecar the restore reads, as SaveState 3.x hands
/// them over: the backup as made, or turned into a version 6 backup.
fn backup_files(parity: &Value, case: &str, variant: &str) -> (Vec<u8>, String) {
    let expected = &parity["backups"][case];
    let image = disk(expected["disk"].as_str().expect("parity record"));
    let mut backup = backup_of(
        &image,
        expected["title_id"].as_str().expect("parity record"),
        created_at(parity),
    )
    .expect("parity record");
    if variant == "v6" {
        backup.qcow2_envelopes.clear();
        backup.qcow2_cluster_size = 0;
        backup.format_version = 6;
    }
    let bin = xbsv::serialize(&backup).expect("parity record");
    let sidecar = xbsv::sidecar_text(&xbsv::sidecar(&backup, &bin, xbsv::BIN_NAME));
    (bin, sidecar)
}

/// Restores 3.x gets wrong and 4.0 does on purpose another way, checked by
/// `differs_from_3x_restore_onto_an_empty_udata`. 3.x wrote the title's
/// `UDATA` entry at its slot on the source disk (slot 1); the `UDATA` of
/// disk `empty` ends at slot 0, so 3.x could not list the title and undid
/// the restore.
const DIFFERS_FROM_3X: [&str; 2] = ["empty", "empty-failure"];

/// Runs the restore of parity case `case` on a copy of its target disk in
/// `root`, as SaveState 3.x calls it. Returns the result and the disk after.
fn run_restore(parity: &Value, case: &str, root: &Path) -> (Result<RestoreReport, Error>, Vec<u8>) {
    let expected = &parity["restores"][case];
    let (bin, sidecar) = backup_files(
        parity,
        expected["backup"].as_str().expect("parity record"),
        expected["variant"].as_str().expect("parity record"),
    );
    assert_eq!(
        xbsv::sha256_hex(&bin),
        expected["xbsv_sha256"],
        "{case}: backup bytes"
    );
    let backup = xbsv::load(&bin, Some(sidecar.as_bytes()), None).expect("backup");
    let target = root.join(format!("{case}.qcow2"));
    let image = disk(expected["target"].as_str().expect("parity record"));
    fs::write(&target, image).expect("target copy");
    let result = restore_onto(
        &backup,
        &target,
        expected["free_space"].as_u64(),
        expected["inject_failure"].as_bool().expect("parity record"),
    );
    (result, fs::read(&target).expect("target after"))
}

/// Restores `backup` into the image file `target`; `free` is the free
/// space reported (unlimited when None).
fn restore_onto(
    backup: &GameBackup,
    target: &Path,
    free: Option<u64>,
    inject_failure: bool,
) -> Result<RestoreReport, Error> {
    let mut space = || Ok(free.unwrap_or(u64::MAX));
    let mut options = RestoreOptions {
        available_space: &mut space,
        fail_at_last_check: inject_failure.then(|| "injected failure".to_owned()),
    };
    check_target_writable(target).and_then(|()| restore_to_path(backup, target, &mut options))
}

#[test]
fn restores_match_3x_byte_for_byte() {
    let parity = parity();
    let root = tempfile::tempdir().unwrap();
    for (case, expected) in parity["restores"].as_object().unwrap() {
        if DIFFERS_FROM_3X.contains(&case.as_str()) {
            continue;
        }
        let (result, after) = run_restore(&parity, case, root.path());
        match result {
            Ok(report) => {
                assert!(
                    expected.get("error").is_none(),
                    "{case}: 3.x failed with {}",
                    expected["error"]
                );
                assert_eq!(report_json(&report), expected["report"], "{case}");
            }
            Err(error) => assert_eq!(error_json(&error), expected["error"], "{case}"),
        }
        assert_eq!(
            after.len() as u64,
            expected["after_size"],
            "{case}: size after"
        );
        assert_eq!(
            xbsv::sha256_hex(&after),
            expected["after_sha256"],
            "{case}: bytes after"
        );
        assert_eq!(
            listed(&after, &["UDATA", "TDATA"]),
            expected["titles_after"],
            "{case}"
        );
    }
}

/// The entries of `tree` whose path starts with `prefix`.
fn entries_under(tree: &Value, prefix: &str) -> Vec<Value> {
    tree["entries"]
        .as_array()
        .expect("tree entries")
        .iter()
        .filter(|entry| {
            entry["path"]
                .as_str()
                .is_some_and(|path| path.starts_with(prefix))
        })
        .cloned()
        .collect()
}

#[test]
fn differs_from_3x_restore_onto_an_empty_udata() {
    let parity = parity();
    let root = tempfile::tempdir().unwrap();
    for case in DIFFERS_FROM_3X {
        let message = parity["restores"][case]["error"]["message"]
            .as_str()
            .unwrap();
        assert!(
            message.contains("Title ID 4c410015 not visible in FATX after restore"),
            "{case}: {message}"
        );
    }
    let empty = &parity["images"]["empty"];
    let basic = &parity["images"]["basic"];
    let mercenaries = "UDATA/4c410015";

    // "empty": Mercenaries goes to the first slot of `UDATA`, at the same
    // clusters as on disk "basic" it came from, and the next slot becomes
    // the end marker.
    let (result, after) = run_restore(&parity, "empty", root.path());
    let report = result.unwrap();
    assert_eq!(report.mode.as_str(), "same-guest");
    assert_eq!(report.peer_titles_verified, 0);
    let listed_in_basic: Vec<Value> = basic["titles_udata"]["games"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|game| game["title_id"] == "4c410015")
        .cloned()
        .collect();
    assert_eq!(listed_in_basic.len(), 1);
    assert_eq!(
        listed(&after, &["UDATA", "TDATA"]),
        json!({ "games": listed_in_basic })
    );
    let mut device = Qcow2::open(after.clone()).unwrap();
    let volume = Volume::open_partition(&mut device, "E").unwrap();
    let udata_cluster = empty["tree"]["entries"][0]["first_cluster"]
        .as_u64()
        .unwrap();
    let first_slot = volume.cluster_offset(udata_cluster).unwrap();
    assert_eq!(device.read_at(first_slot + 0x40, 1).unwrap(), [0xFF]);
    // Every file of Mercenaries as on "basic"; only the offset of the
    // title's own entry differs. The rest of the disk is as before.
    let mut expected = entries_under(&basic["tree"], mercenaries);
    expected[0]["guest_offset"] = first_slot.into();
    let after_tree = tree(&after);
    let after_entries = after_tree["entries"].as_array().unwrap();
    let empty_entries = empty["tree"]["entries"].as_array().unwrap();
    assert_eq!(after_entries[..empty_entries.len()], empty_entries[..]);
    assert_eq!(after_entries[empty_entries.len()..], expected[..]);

    // Later restores onto the fixed disk. Halo 2 had slot 0 on "basic",
    // now held by Mercenaries: Halo 2 goes to the next free slot, and
    // Mercenaries again replaces its own entry.
    let target = root.path().join("fixed.qcow2");
    fs::write(&target, &after).unwrap();
    let load = |name: &str| {
        let (bin, sidecar) = backup_files(&parity, name, "v7");
        xbsv::load(&bin, Some(sidecar.as_bytes()), None).unwrap()
    };
    let report = restore_onto(&load("basic-halo"), &target, None, false).unwrap();
    assert_eq!(report.mode.as_str(), "same-guest");
    assert_eq!(report.peer_titles_verified, 1);
    let report = restore_onto(&load("basic-merc"), &target, None, false).unwrap();
    assert_eq!(report.peer_titles_verified, 1);
    let after = fs::read(&target).unwrap();
    let after_tree = tree(&after);
    for title in [mercenaries, "UDATA/4d530064"] {
        let mut expected = entries_under(&basic["tree"], title);
        let mut actual = entries_under(&after_tree, title);
        for entries in [&mut expected, &mut actual] {
            entries[0].as_object_mut().unwrap().remove("guest_offset");
        }
        assert_eq!(actual, expected, "{title}");
    }
    let games: Vec<Value> = listed(&after, &["UDATA"])["games"]
        .as_array()
        .unwrap()
        .iter()
        .map(|game| game["title_id"].clone())
        .collect();
    assert_eq!(games, [json!("4c410015"), json!("4d530064")]);
    let mut device = Qcow2::open(after).unwrap();
    assert_eq!(device.read_at(first_slot + 0x80, 1).unwrap(), [0xFF]);

    // "empty-failure": a failure at the last check still puts the disk back.
    let (result, after) = run_restore(&parity, "empty-failure", root.path());
    assert_eq!(
        result.unwrap_err().to_string(),
        "Restore failed (injected failure). HDD restored to previous state (guest undo + QCOW2 checkpoint)."
    );
    assert_eq!(listed(&after, &["UDATA", "TDATA"]), empty["titles_all"]);
    assert_eq!(tree(&after), empty["tree"]);
    let expected = &parity["restores"]["empty-failure"];
    assert_eq!(after.len() as u64, expected["after_size"]);
    assert_eq!(xbsv::sha256_hex(&after), expected["after_sha256"]);
}

#[test]
fn the_3x_zip_holds_the_same_xbsv_bytes() {
    let parity = parity();
    let zip = &parity["zip_3x"];
    assert_eq!(
        zip["members"],
        json!(["savestate/manifest.json", "xemu_save.bin", "xemu_save.json"])
    );
    assert_eq!(
        zip["xbsv_sha256"],
        parity["backups"]["basic-merc"]["xbsv_sha256"]
    );
    assert!(
        workspace()
            .join("tests/parity/xemu/backup_3x.zip")
            .is_file()
    );
}

#[test]
fn reading_a_disk_never_changes_it() {
    let image = disk("basic");
    let mut device = Qcow2::open(image.clone()).unwrap();
    let size = device.size();
    let _ = device.read_at(size - 512, 512).unwrap();
    let _ = backup_of(&image, "4c410015", Timestamp::UNIX_EPOCH).unwrap();
    assert_eq!(device.into_inner(), image);
}
