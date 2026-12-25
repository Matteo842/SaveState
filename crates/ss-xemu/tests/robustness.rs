//! Damaged disks and backups: every operation ends with an error or a
//! result, never a panic, a hang or a huge allocation. The fuzz targets in
//! `fuzz/` try the same bodies with random input for hours (nightly only);
//! these tests are the fixed, always-run part.

#[path = "../fuzz/src/lib.rs"]
mod shared;

mod common;

use std::time::{Duration, Instant};

use common::{E_FAT, e_cluster_offset, synthetic_fatx};
use shared::{basic_disk, exercise_fatx, exercise_image, exercise_xbsv, patched};
use std::path::Path;

use ss_xemu::restore::restore_to_device;
use ss_xemu::{Qcow2, RestoreOptions, list_games, xbsv};

/// One damaged input may take at most this long (debug build).
const LIMIT: Duration = Duration::from_secs(5);

fn timed(label: &str, run: impl FnOnce()) {
    let start = Instant::now();
    run();
    let took = start.elapsed();
    assert!(took < LIMIT, "{label}: took {took:?}");
}

/// Small deterministic generator (xorshift), so a failure can be replayed.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn byte(&mut self) -> u8 {
        self.next().to_le_bytes()[0]
    }
}

/// New bytes at a guest offset.
type GuestChange = (u64, Vec<u8>);

/// The basic disk with guest bytes changed through the QCOW2 layer (so the
/// damage lands in the FAT or a folder, not in the container).
fn with_guest_bytes(changes: &[(u64, &[u8])]) -> Vec<u8> {
    let mut device = Qcow2::open_writable(basic_disk().to_vec()).expect("basic disk");
    for (offset, data) in changes {
        device.write_at(*offset, data, true).expect("guest write");
    }
    device.into_inner()
}

fn fat(cluster: u64) -> u64 {
    E_FAT + cluster * 4
}

#[test]
fn the_undamaged_disk_works() {
    // The base the damage starts from really is read and restored.
    let mut device = Qcow2::open_writable(basic_disk().to_vec()).unwrap();
    assert_eq!(
        list_games(&mut device, &["UDATA", "TDATA"]).unwrap().len(),
        3
    );
    let mut space = || Ok(u64::MAX);
    let mut options = RestoreOptions {
        available_space: &mut space,
        fail_at_last_check: None,
    };
    let report = restore_to_device(
        shared::mercenaries_backup(),
        &mut device,
        Path::new("x"),
        &mut options,
    )
    .unwrap();
    assert!(report.verified);
    timed("basic", || exercise_image(basic_disk().to_vec()));
}

#[test]
fn cyclic_fat_chains_end_with_an_error() {
    // basic: root 1, UDATA 2, TDATA 3, Halo 4-7, Mercenaries folder 8,
    // SaveMeta 9, SaveImage 10, game.sav 11-20.
    let cases: [(&str, Vec<GuestChange>); 4] = [
        (
            "UDATA points to itself",
            vec![(fat(2), 2u32.to_le_bytes().to_vec())],
        ),
        (
            "game.sav loops on two clusters",
            vec![(fat(12), 11u32.to_le_bytes().to_vec())],
        ),
        (
            "game.sav loops back to its start",
            vec![(fat(20), 11u32.to_le_bytes().to_vec())],
        ),
        (
            "the root points into UDATA",
            vec![(fat(1), 2u32.to_le_bytes().to_vec())],
        ),
    ];
    for (label, changes) in cases {
        let changes: Vec<(u64, &[u8])> = changes.iter().map(|(o, d)| (*o, d.as_slice())).collect();
        let image = with_guest_bytes(&changes);
        timed(label, || exercise_image(image));
    }
}

#[test]
fn a_folder_that_contains_itself_is_listed_once() {
    // SLOT02 (inside Mercenaries) points back to the Mercenaries folder.
    let mut device = Qcow2::open(basic_disk().to_vec()).unwrap();
    let volume = ss_xemu::fatx::Volume::open_partition(&mut device, "E").unwrap();
    let merc = volume
        .find_child(&mut device, 2, "4c410015")
        .unwrap()
        .unwrap();
    let slot = volume
        .find_child(&mut device, merc.first_cluster, "SLOT02")
        .unwrap()
        .unwrap();
    let pointer = u32::try_from(merc.first_cluster).unwrap().to_le_bytes();
    let image = with_guest_bytes(&[(slot.guest_offset + 44, &pointer)]);
    timed("folder loop", || exercise_image(image));
}

#[test]
fn damaged_qcow2_headers_are_refused() {
    let base = basic_disk();
    let header_patches: [(&str, usize, &[u8]); 12] = [
        ("version 1", 4, &[0, 0, 0, 1]),
        ("version 4", 4, &[0, 0, 0, 4]),
        ("backing file", 8, &[0, 0, 0, 0, 0, 0, 0, 0x60]),
        ("cluster bits 8", 20, &[0, 0, 0, 8]),
        ("cluster bits 31", 20, &[0, 0, 0, 31]),
        ("encrypted", 32, &[0, 0, 0, 1]),
        ("huge L1", 36, &[0x7F, 0xFF, 0xFF, 0xFF]),
        ("L1 past the end", 40, &[0, 0, 0, 0, 0x7F, 0, 0, 0]),
        (
            "refcount table past the end",
            48,
            &[0, 0, 0, 0, 0x7F, 0, 0, 0],
        ),
        ("snapshots", 60, &[0, 0, 0, 3]),
        ("refcount order 7", 96, &[0, 0, 0, 7]),
        ("short header", 100, &[0, 0, 0, 8]),
    ];
    for (label, at, bytes) in header_patches {
        let mut image = base.to_vec();
        image[at..at + bytes.len()].copy_from_slice(bytes);
        timed(label, || exercise_image(image));
    }
    timed("empty file", || exercise_image(Vec::new()));
    timed("only the magic", || exercise_image(b"QFI\xFB".to_vec()));
}

#[test]
fn damaged_l2_entries_are_errors() {
    let base = basic_disk();
    let l1 = usize::try_from(u64::from_be_bytes(base[40..48].try_into().unwrap())).unwrap();
    // The first used L1 entry points to the L2 table of the E partition.
    let entries: Vec<u64> = (0..16)
        .map(|index| {
            u64::from_be_bytes(base[l1 + index * 8..l1 + index * 8 + 8].try_into().unwrap())
        })
        .collect();
    let l2 = usize::try_from(entries.iter().find(|&&e| e != 0).unwrap() & 0x00FF_FFFF_FFFF_FE00)
        .unwrap();
    let values: [(&str, u64); 5] = [
        ("points at the header", 1 << 63),
        ("past the end of the file", (1 << 63) | 0x7F00_0000),
        ("not aligned", (1 << 63) | 0x1_0200),
        ("compressed, huge size", (1 << 62) | (0xFF << 54) | 0x1_0000),
        ("compressed past the end", (1 << 62) | 0x7F_0000_0000),
    ];
    for slot in 0..8 {
        for (label, value) in values {
            let mut image = base.to_vec();
            let at = l2 + 0xAB_E8 % 8192 * 8 + slot * 8;
            image[at..at + 8].copy_from_slice(&value.to_be_bytes());
            timed(label, || exercise_image(image));
        }
    }
}

#[test]
fn random_damage_to_the_disk_tables() {
    let mut random = Random(0x5EED_1234_ABCD_0001);
    for round in 0..120 {
        let mut patches = Vec::new();
        for _ in 0..=(random.next() % 12) {
            // Half of the time in the first 5 host clusters (header,
            // refcounts, L1, L2), else anywhere (FAT and folders included).
            let offset = if random.next().is_multiple_of(2) {
                random.next() % 0x5_0000
            } else {
                random.next() % basic_disk().len() as u64
            };
            patches.extend_from_slice(&offset.to_le_bytes()[..3]);
            patches.push(random.byte());
        }
        let image = patched(basic_disk(), &patches);
        timed(&format!("round {round}: {patches:02x?}"), || {
            exercise_image(image);
        });
    }
}

#[test]
fn random_damage_to_a_fatx_volume() {
    let base = synthetic_fatx();
    let mut random = Random(0xFA7_0000_0000_0042);
    for round in 0..300 {
        let mut data = base.clone();
        for _ in 0..=(random.next() % 8) {
            // FAT and folders live in the first 0x10000 bytes.
            let at = usize::try_from(random.next() % 0x1_0000).unwrap();
            data[at] = random.byte();
        }
        timed(&format!("fatx round {round}"), || exercise_fatx(&data));
    }
    let mut looping = base.clone();
    for cluster in 1..=4 {
        looping[0x1000 + cluster * 2..0x1000 + cluster * 2 + 2]
            .copy_from_slice(&u16::try_from(cluster % 4 + 1).unwrap().to_le_bytes());
    }
    timed("all clusters in one loop", || exercise_fatx(&looping));
    timed("too small", || exercise_fatx(&base[..0x1000]));
}

#[test]
fn damaged_xbsv_backups_are_errors() {
    let backup = shared::mercenaries_backup();
    let bin = xbsv::serialize(backup).unwrap();
    for cut in (0..200).chain((200..bin.len()).step_by(4099)) {
        timed(&format!("cut at {cut}"), || exercise_xbsv(&bin[..cut]));
    }
    let mut random = Random(0x0B5E_0000_0000_0077);
    for round in 0..200 {
        let mut data = bin[..4096.min(bin.len())].to_vec();
        for _ in 0..=(random.next() % 6) {
            let at = usize::try_from(random.next() % 200).unwrap();
            data[at] = random.byte();
        }
        timed(&format!("xbsv round {round}"), || exercise_xbsv(&data));
    }
    // Counts that promise far more entries than there are bytes.
    let mut huge = bin.clone();
    // magic 4, version 4, title 8, partition 1, two sizes 8, time 8, hash 32.
    let directory_count = 65;
    huge[directory_count..directory_count + 4].copy_from_slice(&u32::MAX.to_le_bytes());
    timed("huge directory count", || exercise_xbsv(&huge));
}

#[test]
fn a_restore_onto_a_disk_with_a_damaged_udata_rolls_back_or_fails_cleanly() {
    // The UDATA folder cluster turned into garbage.
    let garbage = vec![0x41u8; 0x4000];
    let image = with_guest_bytes(&[(e_cluster_offset(2), &garbage)]);
    timed("garbage UDATA", || exercise_image(image));
}
