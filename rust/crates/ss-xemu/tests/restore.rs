//! Backup and restore of one title on a sparse Xbox disk with a real E
//! partition: same-guest, remap, undo after a failure, refusals.

mod common;

use std::fs;
use std::path::Path;

use common::{XboxDisk, created_at, e_cluster_offset, read_guest, synthetic_qcow2, title};
use ss_xemu::fatx::Volume;
use ss_xemu::restore::{check_target_writable, restore_to_device, xemu_running_error};
use ss_xemu::xbsv::{self, GameBackup};
use ss_xemu::{
    BlockDevice, Error, Qcow2, RestoreMode, RestoreOptions, backup_title, list_games,
    restore_to_path,
};

const MERCENARIES: &str = "4c410015";
const HALO: &str = "4d530064";
const BLACK: &str = "45410083";

fn big_save() -> Vec<u8> {
    (0..40_000u32)
        .map(|index| (index * 7 % 251) as u8)
        .collect()
}

/// Halo 2 first, then Mercenaries with two files (one on three clusters).
fn two_titles() -> Vec<u8> {
    let mut disk = XboxDisk::new();
    disk.add_title(&title(HALO, &[("SaveMeta.xbx", b"halo meta")]));
    disk.add_title(&title(
        MERCENARIES,
        &[("SaveMeta.xbx", b"merc meta"), ("game.sav", &big_save())],
    ));
    disk.finish()
}

fn backup_of(image: &[u8], title_id: &str) -> GameBackup {
    let mut device = Qcow2::open(image.to_vec()).expect("test fixture");
    backup_title(
        &mut device,
        title_id,
        Path::new("xbox_hdd.qcow2"),
        created_at(),
        || Ok(xbsv::sha256_hex(image)),
    )
    .expect("test fixture")
}

/// The files of a title, by name, read through FATX.
fn files_of(image: &[u8], title_id: &str) -> Vec<(String, Vec<u8>)> {
    let mut device = Qcow2::open(image.to_vec()).expect("test fixture");
    let volume = Volume::open_partition(&mut device, "E").expect("test fixture");
    let game = volume
        .list_games(&mut device, &["UDATA"])
        .expect("test fixture")
        .into_iter()
        .find(|game| game.title_id == title_id)
        .expect("test fixture");
    let mut files: Vec<_> = volume
        .list_directory(&mut device, game.entry.first_cluster)
        .expect("test fixture")
        .into_iter()
        .map(|entry| {
            let data = volume.read_file(&mut device, &entry).expect("test fixture");
            (entry.name, data)
        })
        .collect();
    files.sort();
    files
}

fn titles(image: &[u8]) -> Vec<String> {
    let mut device = Qcow2::open(image.to_vec()).expect("test fixture");
    list_games(&mut device, &["UDATA", "TDATA"])
        .expect("test fixture")
        .into_iter()
        .map(|game| game.title_id)
        .collect()
}

#[allow(clippy::unnecessary_wraps)] // The shape `RestoreOptions::available_space` wants.
fn plenty_of_space() -> std::io::Result<u64> {
    Ok(u64::MAX)
}

fn restore(
    backup: &GameBackup,
    image: Vec<u8>,
) -> (Result<ss_xemu::RestoreReport, Error>, Vec<u8>) {
    restore_with(backup, image, &mut plenty_of_space, None)
}

fn restore_with(
    backup: &GameBackup,
    image: Vec<u8>,
    space: &mut dyn FnMut() -> std::io::Result<u64>,
    fail: Option<&str>,
) -> (Result<ss_xemu::RestoreReport, Error>, Vec<u8>) {
    let mut device = Qcow2::open_writable(image).expect("test fixture");
    let mut options = RestoreOptions {
        available_space: space,
        fail_at_last_check: fail.map(str::to_owned),
    };
    let result = restore_to_device(backup, &mut device, Path::new("target.qcow2"), &mut options);
    (result, device.into_inner())
}

#[test]
fn backup_takes_only_the_title() {
    let image = two_titles();
    let backup = backup_of(&image, MERCENARIES);
    assert_eq!(backup.title_id, MERCENARIES);
    assert_eq!(backup.partition, b'E');
    assert_eq!(backup.fatx_cluster_size, 0x4000);
    assert_eq!(backup.fat_entry_size, 4);
    assert_eq!(backup.format_version, 7);
    assert_eq!(backup.qcow2_cluster_size, 0x1_0000);
    // Title folder + SaveMeta (1 cluster) + game.sav (3 clusters).
    assert_eq!(backup.data_chunks.len(), 5);
    assert_ne!(backup.qcow2_envelopes.len(), 0);
    assert_eq!(backup.source_sha256, xbsv::sha256_hex(&image));
}

#[test]
fn backup_of_a_missing_title_says_so() {
    let image = two_titles();
    let mut device = Qcow2::open(image).unwrap();
    let error = backup_title(
        &mut device,
        "0badf00d",
        Path::new("x"),
        created_at(),
        || Ok(String::new()),
    )
    .unwrap_err();
    assert_eq!(
        error.to_string(),
        "Title ID 0badf00d not found in E:\\UDATA"
    );
    let error = backup_title(&mut device, "123", Path::new("x"), created_at(), || {
        Ok(String::new())
    })
    .unwrap_err();
    assert_eq!(error.to_string(), "Invalid Title ID: 123");
}

#[test]
fn xbsv_bytes_go_and_come_back_unchanged() {
    let backup = backup_of(&two_titles(), MERCENARIES);
    let bin = xbsv::serialize(&backup).unwrap();
    let back = xbsv::deserialize(&bin, Some("xbox_hdd.qcow2".into())).unwrap();
    assert_eq!(back, backup);
    let sidecar = xbsv::sidecar(&backup, &bin, xbsv::BIN_NAME);
    let text = xbsv::sidecar_text(&sidecar);
    assert!(text.starts_with("{\n  \"format\": \"XBSV\",\n  \"version\": 7,"));
    assert!(text.ends_with("}\n"));
    assert_eq!(
        xbsv::load(&bin, Some(text.as_bytes()), None)
            .unwrap()
            .data_chunks,
        backup.data_chunks
    );
}

#[test]
fn xbsv_damage_is_reported() {
    let backup = backup_of(&two_titles(), MERCENARIES);
    let bin = xbsv::serialize(&backup).unwrap();
    let error = xbsv::deserialize(&bin[..40], None).unwrap_err();
    assert_eq!(error.to_string(), "Truncated backup");
    let error = xbsv::deserialize(&bin[..bin.len() - 1], None).unwrap_err();
    assert_eq!(error.to_string(), "Truncated backup during parse");
    let mut longer = bin.clone();
    longer.push(0);
    assert!(xbsv::deserialize(&longer, None).is_err());
    let mut wrong = bin.clone();
    wrong[0] = b'Y';
    assert!(xbsv::deserialize(&wrong, None).is_err());
    let sidecar = br#"{"sha256": "00"}"#;
    let error = xbsv::load(&bin, Some(sidecar), None).unwrap_err();
    assert!(
        error.to_string().starts_with("Backup hash mismatch: "),
        "{error}"
    );
}

#[test]
fn same_guest_restore_puts_the_old_save_back() {
    let image = two_titles();
    let backup = backup_of(&image, MERCENARIES);
    let before = files_of(&image, MERCENARIES);

    // The player saves again: new bytes in the first cluster of game.sav.
    let mut device = Qcow2::open_writable(image).unwrap();
    let chunk = backup
        .data_chunks
        .iter()
        .find(|chunk| chunk.payload.starts_with(&big_save()[..16]));
    let offset = chunk.unwrap().guest_offset;
    device.write_at(offset, b"NEWER SAVE DATA!", false).unwrap();
    let changed = device.into_inner();
    assert_ne!(files_of(&changed, MERCENARIES), before);

    let (result, after) = restore(&backup, changed);
    let report = result.unwrap();
    assert_eq!(report.mode, RestoreMode::SameGuest);
    assert!(report.verified);
    assert!(!report.rolled_back);
    assert_eq!(report.peer_titles_verified, 1);
    assert_eq!(report.data_clusters, 5);
    assert_eq!(report.envelopes_written, 0);
    assert_eq!(files_of(&after, MERCENARIES), before);
    assert_eq!(
        files_of(&after, HALO),
        [("SaveMeta.xbx".into(), b"halo meta".to_vec())]
    );
}

#[test]
fn restore_on_an_empty_disk_rebuilds_the_title() {
    let image = two_titles();
    let backup = backup_of(&image, MERCENARIES);
    // Same layout, but the clusters of Mercenaries were never written.
    let mut empty = XboxDisk::new();
    empty.add_title(&title(HALO, &[("SaveMeta.xbx", b"halo meta")]));
    let (result, after) = restore(&backup, empty.finish());
    let report = result.unwrap();
    assert_eq!(report.mode, RestoreMode::SameGuest);
    assert!(report.clusters_allocated > 0);
    assert!(report.envelopes_written > 0);
    assert_eq!(files_of(&after, MERCENARIES), files_of(&image, MERCENARIES));
    assert_eq!(titles(&after), [HALO, MERCENARIES]);
}

/// Halo 2, Black, then Mercenaries: Mercenaries is the third `UDATA` entry.
fn three_titles() -> Vec<u8> {
    let mut disk = XboxDisk::new();
    disk.add_title(&title(HALO, &[("SaveMeta.xbx", b"halo meta")]));
    disk.add_title(&title(BLACK, &[("black.sav", b"black save")]));
    disk.add_title(&title(
        MERCENARIES,
        &[("SaveMeta.xbx", b"merc meta"), ("game.sav", &big_save())],
    ));
    disk.finish()
}

/// The first byte of the first `count` slots of `UDATA` (cluster 2): the
/// name length of an entry, or 0xFF for the end marker.
fn udata_slots(image: &[u8], count: u64) -> Vec<u8> {
    (0..count)
        .map(|slot| read_guest(image, e_cluster_offset(2) + slot * 0x40, 1)[0])
        .collect()
}

#[test]
fn differs_from_3x_title_goes_to_the_first_free_udata_slot() {
    // 3.x wrote Mercenaries at slot 2, its slot on the source disk. Here
    // `UDATA` holds only Halo 2 and ends at slot 1, so 3.x could not list
    // the title and undid the restore.
    let source = three_titles();
    let mercenaries = backup_of(&source, MERCENARIES);
    let mut target = XboxDisk::new();
    target.add_title(&title(HALO, &[("SaveMeta.xbx", b"halo meta")]));
    let target = target.finish();
    assert_eq!(udata_slots(&target, 3), [8, 0xFF, 0]);

    let (result, after) = restore(&mercenaries, target.clone());
    let report = result.unwrap();
    assert_eq!(report.mode, RestoreMode::SameGuest);
    assert_eq!(report.peer_titles_verified, 1);
    assert_eq!(titles(&after), [HALO, MERCENARIES]);
    assert_eq!(
        files_of(&after, MERCENARIES),
        files_of(&source, MERCENARIES)
    );
    // Halo 2 untouched; the end marker moved one slot on.
    assert_eq!(files_of(&after, HALO), files_of(&target, HALO));
    let halo_entry = e_cluster_offset(2);
    assert_eq!(
        read_guest(&after, halo_entry, 0x40),
        read_guest(&target, halo_entry, 0x40)
    );
    assert_eq!(udata_slots(&after, 4), [8, 8, 0xFF, 0]);

    // Later restores onto the fixed disk. Black's slot on the source disk
    // (1) now holds Mercenaries: Black goes to the next free slot.
    let black = backup_of(&source, BLACK);
    let (result, after) = restore(&black, after);
    assert_eq!(result.unwrap().mode, RestoreMode::SameGuest);
    assert_eq!(titles(&after), [HALO, MERCENARIES, BLACK]);
    assert_eq!(files_of(&after, BLACK), files_of(&source, BLACK));
    assert_eq!(
        files_of(&after, MERCENARIES),
        files_of(&source, MERCENARIES)
    );
    assert_eq!(udata_slots(&after, 5), [8, 8, 8, 0xFF, 0]);
    // Mercenaries again: its entry at slot 1 is replaced, not repeated.
    let (result, after) = restore(&mercenaries, after);
    assert_eq!(result.unwrap().peer_titles_verified, 2);
    assert_eq!(titles(&after), [HALO, MERCENARIES, BLACK]);
    assert_eq!(udata_slots(&after, 5), [8, 8, 8, 0xFF, 0]);
}

#[test]
fn differs_from_3x_title_already_on_the_disk_keeps_one_entry() {
    // Mercenaries is the first `UDATA` entry here and the second in the
    // backup. 3.x added a second entry at slot 1, and the listing found the
    // old one first.
    let source = two_titles();
    let backup = backup_of(&source, MERCENARIES);
    let mut target = XboxDisk::new();
    target.add_title(&title(MERCENARIES, &[("SaveMeta.xbx", b"old merc meta")]));
    let target = target.finish();

    let (result, after) = restore(&backup, target);
    assert_eq!(result.unwrap().mode, RestoreMode::SameGuest);
    assert_eq!(titles(&after), [MERCENARIES]);
    assert_eq!(
        files_of(&after, MERCENARIES),
        files_of(&source, MERCENARIES)
    );
    assert_eq!(udata_slots(&after, 3), [8, 0xFF, 0]);
}

#[test]
fn differs_from_3x_no_udata_on_the_target_is_refused_before_writing() {
    // 3.x wrote the entry anyway, wherever its offset fell on this disk.
    let backup = backup_of(&two_titles(), MERCENARIES);
    let mut target = XboxDisk::new();
    // The root's only entry is now called XDATA.
    target.write(e_cluster_offset(1) + 2, b"X");
    let target = target.finish();
    let (result, after) = restore(&backup, target.clone());
    assert_eq!(
        result.unwrap_err().to_string(),
        "UDATA missing on target: restore impossible"
    );
    assert_eq!(after, target);
}

#[test]
fn restore_remaps_when_another_title_holds_the_clusters() {
    let image = two_titles();
    let backup = backup_of(&image, MERCENARIES);
    // Another disk: a different game sits on the clusters Mercenaries used.
    let mut other = XboxDisk::new();
    other.add_title(&title(HALO, &[("SaveMeta.xbx", b"halo meta")]));
    other.add_title(&title("45410083", &[("black.sav", &vec![0xB1; 50_000])]));
    let other = other.finish();

    let (result, after) = restore(&backup, other.clone());
    let report = result.unwrap();
    assert_eq!(report.mode, RestoreMode::Remap);
    assert_eq!(report.clusters_remapped, 5);
    assert_eq!(report.peer_titles_verified, 2);
    assert_eq!(files_of(&after, MERCENARIES), files_of(&image, MERCENARIES));
    assert_eq!(files_of(&after, "45410083"), files_of(&other, "45410083"));
    assert_eq!(titles(&after), [HALO, "45410083", MERCENARIES]);
}

#[test]
fn a_failure_after_writing_puts_the_disk_back() {
    let image = two_titles();
    let backup = backup_of(&image, MERCENARIES);
    let mut other = XboxDisk::new();
    other.add_title(&title(HALO, &[("SaveMeta.xbx", b"halo meta")]));
    other.add_title(&title("45410083", &[("black.sav", &vec![0xB1; 50_000])]));
    let other = other.finish();

    let (result, after) = restore_with(
        &backup,
        other.clone(),
        &mut plenty_of_space,
        Some("injected failure"),
    );
    let error = result.unwrap_err();
    assert_eq!(
        error.to_string(),
        "Restore failed (injected failure). HDD restored to previous state (guest undo + QCOW2 checkpoint)."
    );
    let mut device = Qcow2::open_writable(after.clone()).unwrap();
    assert!(!device.header().is_dirty());
    assert_eq!(titles(&after), [HALO, "45410083"]);
    assert_eq!(files_of(&after, "45410083"), files_of(&other, "45410083"));
    // Every guest byte the restore touched reads as before.
    let udata = e_cluster_offset(2);
    assert_eq!(
        device.read_at(udata, 0x4000).unwrap(),
        read_guest(&other, udata, 0x4000)
    );
}

#[test]
fn not_enough_free_space_stops_before_writing() {
    let image = two_titles();
    let backup = backup_of(&image, MERCENARIES);
    let mut empty = XboxDisk::new();
    empty.add_title(&title(HALO, &[("SaveMeta.xbx", b"halo meta")]));
    let empty = empty.finish();
    let mut small = || Ok(1000);
    let (result, after) = restore_with(&backup, empty.clone(), &mut small, None);
    let error = result.unwrap_err().to_string();
    assert!(
        error.starts_with("Insufficient disk space for restore (need about "),
        "{error}"
    );
    assert!(error.ends_with(" free bytes, 1000 remaining)."), "{error}");
    assert_eq!(after, empty);
}

#[test]
fn restore_to_a_file_and_its_refusals() {
    let root = tempfile::tempdir().unwrap();
    let image = two_titles();
    let backup = backup_of(&image, MERCENARIES);
    let target = root.path().join("xbox_hdd.qcow2");
    let mut space = plenty_of_space;
    let mut options = RestoreOptions {
        available_space: &mut space,
        fail_at_last_check: None,
    };

    let missing = restore_to_path(&backup, &target, &mut options).unwrap_err();
    assert_eq!(
        missing.to_string(),
        format!("Target missing: {}", target.display())
    );
    let error = check_target_writable(&target).unwrap_err();
    assert_eq!(
        error.to_string(),
        format!("HDD missing: {}", target.display())
    );

    fs::write(&target, &image).unwrap();
    check_target_writable(&target).unwrap();
    let report = restore_to_path(&backup, &target, &mut options).unwrap();
    assert_eq!(report.target_path, target);
    assert_eq!(
        files_of(&fs::read(&target).unwrap(), MERCENARIES),
        files_of(&image, MERCENARIES)
    );

    let mut dirty = synthetic_qcow2();
    dirty[72..80].copy_from_slice(&1u64.to_be_bytes());
    fs::write(&target, &dirty).unwrap();
    let error = restore_to_path(&backup, &target, &mut options).unwrap_err();
    assert!(matches!(error, Error::Restore(_)));
    assert_eq!(error.to_string(), "QCOW2 has dirty bit: write rejected");
    assert_eq!(fs::read(&target).unwrap(), dirty);

    let mut permissions = fs::metadata(&target).unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&target, permissions.clone()).unwrap();
    let error = check_target_writable(&target).unwrap_err();
    assert_eq!(
        error.to_string(),
        format!("HDD not writable (read-only?): {}", target.display())
    );
    #[allow(clippy::permissions_set_readonly_false)]
    permissions.set_readonly(false);
    fs::set_permissions(&target, permissions).unwrap();
}

#[test]
fn the_xemu_running_message_matches_3x() {
    let error = xemu_running_error(&["xemu.exe".into(), "XEMU.EXE".into(), "xemu.exe".into()]);
    assert_eq!(
        error.to_string(),
        "xemu appears to be running (XEMU.EXE, xemu.exe). Close it before copying or writing the HDD."
    );
}

#[test]
fn a_v6_backup_without_envelopes_on_a_sparse_disk_is_refused_and_undone() {
    let image = synthetic_qcow2();
    let backup = GameBackup {
        directory_entries: vec![(0x1000, vec![b'D'; 64])],
        format_version: 6,
        ..common::empty_backup()
    };
    let (result, after) = restore(&backup, image.clone());
    let error = result.unwrap_err().to_string();
    assert!(error.contains("envelopes"), "{error}");
    assert!(error.contains("HDD restored to previous state"), "{error}");
    assert_eq!(read_guest(&after, 0, 64), read_guest(&image, 0, 64));
    let device = Qcow2::open_writable(after).unwrap();
    assert!(!device.header().is_dirty());
}
