//! Damaged cards: every operation ends with an error or a result, never a
//! panic, a hang or a huge allocation. The fuzz targets in `fuzz/` try the
//! same with random input; these tests are the fixed, always-run part.

mod common;

use std::time::{Duration, Instant};

use common::card_image;
use ss_ps2mc::{CardError, MemoryCard, SaveFile, Tod};

const RAW_PAGE: usize = 528; // The fixture cards have error correcting codes.
const PAGE: usize = 512;
const PAGES_PER_CLUSTER: usize = 2;
const EXISTS: u16 = 0x8000;
const ALLOCATED: u32 = 0x8000_0000;

fn u32_at(image: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(image[at..at + 4].try_into().expect("4 bytes"))
}

fn set_u32(image: &mut [u8], at: usize, value: u32) {
    image[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

/// Image offset of byte `byte` of physical cluster `cluster`.
fn physical_offset(cluster: u32, byte: usize) -> usize {
    let page = cluster as usize * PAGES_PER_CLUSTER + byte / PAGE;
    page * RAW_PAGE + byte % PAGE
}

/// Image offset of the FAT entry of data cluster `cluster`.
fn fat_offset(image: &[u8], cluster: u32) -> usize {
    let per = 256; // FAT entries in a 1 KiB cluster.
    let indirect = u32_at(image, 0x50);
    let fat_cluster = u32_at(
        image,
        physical_offset(indirect, (cluster / per) as usize * 4),
    );
    physical_offset(fat_cluster, (cluster % per) as usize * 4)
}

/// Image offset of the entry (in use) called `name`; entries are one page.
fn entry_offset(image: &[u8], name: &[u8]) -> usize {
    let mut wanted = name.to_vec();
    wanted.push(0);
    (0..image.len() / RAW_PAGE)
        .map(|page| page * RAW_PAGE)
        .find(|&at| {
            let mode = u16::from_le_bytes([image[at], image[at + 1]]);
            mode & EXISTS != 0 && image[at + 0x40..].starts_with(&wanted)
        })
        .unwrap_or_else(|| panic!("no entry {}", String::from_utf8_lossy(name)))
}

fn small_save() -> Vec<SaveFile> {
    vec![
        SaveFile {
            path: "DATA".into(),
            data: vec![7; 3000],
        },
        SaveFile {
            path: "SUB/MORE".into(),
            data: vec![9; 10],
        },
    ]
}

fn now() -> Tod {
    Tod::from_unix_seconds(1_800_000_000)
}

/// Runs everything SaveState does with a card; returns how many steps
/// ended with an error.
fn exercise(image: Vec<u8>) -> usize {
    let mut errors = 0;
    let Ok(mut card) = MemoryCard::open(image) else {
        return 1;
    };
    match card.save_folders() {
        Ok(folders) => {
            for folder in &folders {
                let _ = folder.display_name();
                errors += usize::from(card.export_folder(&folder.name).is_err());
            }
            let name = folders
                .first()
                .map_or("NEWSAVE", |folder| folder.name.as_str())
                .to_owned();
            errors += usize::from(card.replace_folder(&name, &small_save(), now()).is_err());
        }
        Err(_) => errors += 1,
    }
    let image = card.into_image();
    errors
        + usize::from(
            MemoryCard::open(image)
                .and_then(|card| card.save_folders())
                .is_err(),
        )
}

fn corrupt_error<T: std::fmt::Debug>(result: Result<T, CardError>) {
    match result {
        Err(CardError::Corrupt(_)) => {}
        other => panic!("expected a damaged-card error, got {other:?}"),
    }
}

#[test]
fn a_chain_that_loops_is_an_error() {
    let mut image = card_image("basic");
    let entry = entry_offset(&image, b"alpha"); // 1025 bytes: two clusters.
    let cluster = u32_at(&image, entry + 0x10);
    let fat = fat_offset(&image, cluster);
    set_u32(&mut image, fat, ALLOCATED | cluster);
    let mut card = MemoryCard::open(image).unwrap();
    corrupt_error(card.export_folder("BASLUS-20001SAVE"));
    assert_eq!(card.save_folders().unwrap().len(), 7);
    // Deleting the damaged save to restore over it ends too.
    let _ = card.replace_folder("BASLUS-20001SAVE", &small_save(), now());
}

#[test]
fn a_chain_into_the_reserved_area_is_an_error() {
    let mut image = card_image("basic");
    let entry = entry_offset(&image, b"alpha");
    let cluster = u32_at(&image, entry + 0x10);
    let fat = fat_offset(&image, cluster);
    // 8135 (0x1FC7) is the first cluster after the data area of an 8 MB card.
    set_u32(&mut image, fat, ALLOCATED | 0x1FC7);
    corrupt_error(
        MemoryCard::open(image)
            .unwrap()
            .export_folder("BASLUS-20001SAVE"),
    );
}

#[test]
fn two_files_sharing_clusters_are_an_error() {
    let mut image = card_image("basic");
    let alpha = entry_offset(&image, b"alpha");
    let zeta = entry_offset(&image, b"Zeta");
    let cluster = u32_at(&image, alpha + 0x10);
    set_u32(&mut image, zeta + 0x10, cluster);
    corrupt_error(
        MemoryCard::open(image)
            .unwrap()
            .export_folder("BASLUS-20001SAVE"),
    );
}

#[test]
fn a_huge_file_length_is_an_error_without_reading_it() {
    let mut image = card_image("basic");
    let entry = entry_offset(&image, b"alpha");
    set_u32(&mut image, entry + 4, u32::MAX);
    let started = Instant::now();
    corrupt_error(
        MemoryCard::open(image)
            .unwrap()
            .export_folder("BASLUS-20001SAVE"),
    );
    assert!(started.elapsed() < Duration::from_secs(2));
}

#[test]
fn a_huge_folder_length_is_an_error() {
    let mut image = card_image("basic");
    // The first entry of the root folder (".") holds its length.
    let root = u32_at(&image, 0x34) + u32_at(&image, 0x3C);
    set_u32(&mut image, physical_offset(root, 4), u32::MAX);
    corrupt_error(MemoryCard::open(image).unwrap().save_folders());
}

#[test]
fn a_save_folder_that_is_the_root_folder_is_listed_but_not_exported() {
    let mut image = card_image("basic");
    let entry = entry_offset(&image, b"BASLUS-20001SAVE");
    let root = u32_at(&image, 0x3C);
    set_u32(&mut image, entry + 0x10, root);
    let card = MemoryCard::open(image).unwrap();
    let folders = card.save_folders().unwrap();
    assert_eq!(folders[0].name, "BASLUS-20001SAVE");
    assert_eq!(folders[0].title, None);
    assert!(card.export_folder("BASLUS-20001SAVE").is_err());
}

#[test]
fn folders_nested_in_a_circle_end() {
    let mut image = card_image("nested");
    // DEEP points back at the first cluster of NESTSAVE.
    let save = u32_at(&image, entry_offset(&image, b"NESTSAVE") + 0x10);
    let deep = entry_offset(&image, b"DEEP");
    set_u32(&mut image, deep + 0x10, save);
    let mut card = MemoryCard::open(image).unwrap();
    corrupt_error(card.export_folder("NESTSAVE"));
    let _ = card.replace_folder("NESTSAVE", &small_save(), now());
}

#[test]
fn not_a_card() {
    assert!(matches!(
        MemoryCard::open(Vec::new()),
        Err(CardError::NotACard)
    ));
    assert!(matches!(
        MemoryCard::open(vec![0; 8_650_752]),
        Err(CardError::NotACard)
    ));
    let mut image = card_image("basic");
    image.truncate(1_000_000);
    assert!(matches!(
        MemoryCard::open(image),
        Err(CardError::Truncated { .. })
    ));
}

#[test]
fn absurd_superblock_values_are_refused() {
    // (offset, value): page size, pages per cluster, clusters per card,
    // allocation offset, allocation end, second backup block (the one a
    // write erases), FAT index.
    let cases: [(usize, u32, bool); 9] = [
        (0x28, 0, true),
        (0x28, 0xFFFF, true),
        (0x2A, 0, true),
        (0x2A, 0xFFFF, true),
        (0x30, u32::MAX, false),
        (0x34, u32::MAX, false),
        (0x38, u32::MAX, false),
        (0x44, u32::MAX, false),
        (0x50, u32::MAX, false),
    ];
    for (at, value, is_u16) in cases {
        let mut image = card_image("basic");
        if is_u16 {
            image[at..at + 2].copy_from_slice(&u16::try_from(value).unwrap().to_le_bytes());
        } else {
            set_u32(&mut image, at, value);
        }
        assert!(MemoryCard::open(image).is_err(), "{at:#x} = {value:#x}");
    }
}

/// A small, fixed random generator (xorshift), so failures repeat.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, limit: usize) -> usize {
        usize::try_from(self.next() % limit as u64).expect("below a usize")
    }
}

/// Random bytes changed in the superblock, the FAT and the first folders:
/// never a panic, and every run is quick.
#[test]
fn random_damage_never_panics() {
    let mut random = Random(0x5EED_CA4D);
    let mut slowest = Duration::ZERO;
    let mut errors = 0;
    for name in ["basic", "fragmented", "nested"] {
        let original = card_image(name);
        for _ in 0..100 {
            let mut image = original.clone();
            for _ in 0..=random.below(4) {
                let page = random.below(260);
                let at = page * RAW_PAGE + random.below(PAGE);
                image[at] = match random.below(4) {
                    0 => 0xFF,
                    1 => 0,
                    2 => image[at] ^ (1 << random.below(8)),
                    _ => u8::try_from(random.below(256)).unwrap(),
                };
            }
            let started = Instant::now();
            errors += exercise(image);
            slowest = slowest.max(started.elapsed());
        }
    }
    assert!(errors > 0, "no damage was noticed: the test is not testing");
    assert!(slowest < Duration::from_secs(10), "slowest run {slowest:?}");
}

/// Random save folders (names, sub-folders, sizes up to 200 KiB) restored
/// onto an empty card: each is refused with an error and leaves the card
/// as it was, or reads back exactly as written. `fuzz/` has the same check
/// with any input.
#[test]
fn random_save_folders_read_back_as_written() {
    const NAMES: [&str; 8] = ["icon.sys", "DATA", "a", "SUB", "Zeta", "_x", "B~1", "SUB2"];
    let mut random = Random(0xF11E_5EED);
    let empty = card_image("empty");
    let mut refused = 0;
    for _ in 0..60 {
        let mut files: Vec<SaveFile> = (0..=random.below(12))
            .map(|_| {
                let depth = random.below(3);
                let path = (0..=depth)
                    .map(|_| NAMES[random.below(NAMES.len())])
                    .collect::<Vec<_>>()
                    .join("/");
                let size = [0, 1, 1023, 1024, 1025, 70_000, 200_000][random.below(7)];
                SaveFile {
                    path,
                    data: vec![u8::try_from(random.below(256)).unwrap(); size],
                }
            })
            .collect();
        let mut card = MemoryCard::open(empty.clone()).unwrap();
        if card.replace_folder("RANDOM", &files, now()).is_err() {
            assert!(!card.is_modified());
            refused += 1;
            continue;
        }
        let card = MemoryCard::open(card.into_image()).unwrap();
        files.sort_by(|a, b| ss_ps2mc::walk_order(&a.path, &b.path));
        assert_eq!(card.export_folder("RANDOM").unwrap(), files);
    }
    assert!(refused < 60, "every random save was refused");
}
