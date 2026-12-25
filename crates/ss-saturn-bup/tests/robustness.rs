//! Damaged and unusual backup RAM images: every operation ends with an
//! error or a checked result, never a panic, a hang or a write over
//! another save.

// The test data is made from counters and a small random generator:
// cutting them to a byte is what is wanted.
#![allow(clippy::cast_possible_truncation)]

mod common;

use common::{IMAGES, contents, image, open};
use ss_saturn_bup::{BackupRam, BupError, Capacity, Imported, SaveFile, SaveHeader};

fn header(name: &[u8], comment: &[u8]) -> SaveHeader {
    let mut filename = [0; 11];
    filename[..name.len()].copy_from_slice(name);
    let mut text = [0; 10];
    text[..comment.len()].copy_from_slice(comment);
    SaveHeader {
        filename,
        comment: text,
        language: 1,
        date: 23_700_000,
    }
}

fn save(name: &[u8], size: usize, seed: u8) -> SaveFile {
    SaveFile {
        header: header(name, b"TEST"),
        data: (0..size)
            .map(|i| (i as u8).wrapping_mul(31).wrapping_add(seed))
            .collect(),
    }
}

/// A small xorshift, so the "random" cases are the same at every run.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, limit: usize) -> usize {
        (self.next() % limit as u64) as usize
    }
}

#[test]
fn every_capacity_fills_up_and_reads_back() {
    for capacity in Capacity::ALL {
        let mut ram = BackupRam::formatted(capacity, false);
        let mut random = Random(0x5A7_0000 + capacity.block_size() as u64);
        let mut written = Vec::new();
        for index in 0..200u8 {
            let name = format!("SAVE_{index:03}");
            let size = random.below(capacity.bytes() / 20);
            let file = save(name.as_bytes(), size, index);
            let before = ram.clone();
            match ram.import(&file, true) {
                Ok(Imported::Added) => written.push(file),
                Ok(Imported::Replaced) => panic!("{name} was not there"),
                Err(BupError::NoSpace { .. }) => {
                    assert_eq!(ram, before);
                    break;
                }
                Err(error) => panic!("{name}: {error}"),
            }
        }
        assert!(written.len() > 3, "{capacity:?}");
        let ram = BackupRam::open(ram.into_image()).expect("reopen");
        assert_eq!(ram.damaged(), &[]);
        for file in &written {
            assert_eq!(&ram.export(&file.header.name()).expect("export"), file);
        }
    }
}

#[test]
fn replacing_reuses_the_blocks_in_their_order() {
    let mut ram = open("fragmented");
    let old = ram.find("DDDD_SAVE").expect("listed").blocks().to_vec();
    // DDDD_SAVE filled the hole left by AAAA_SAVE, then went on after the
    // other saves: its blocks are not in order of number.
    assert!(old.windows(2).any(|pair| pair[1] != pair[0] + 1));
    ram.import(&save(b"DDDD_SAVE", 2400, 9), true)
        .expect("import");
    let new = ram.find("DDDD_SAVE").expect("listed").blocks().to_vec();
    assert_eq!(new[..old.len()], old[..]);
    assert!(new.len() > old.len());
}

#[test]
fn a_smaller_save_frees_and_clears_its_last_blocks() {
    let mut ram = open("basic");
    let old = ram.find("NIGHTS_DATA").expect("listed").blocks().to_vec();
    let free = ram.free_blocks();
    ram.import(&save(b"NIGHTS_DATA", 100, 3), true)
        .expect("import");
    let new = ram.find("NIGHTS_DATA").expect("listed").blocks().to_vec();
    assert_eq!(new, old[..new.len()]);
    assert_eq!(ram.free_blocks(), free + old.len() - new.len());
    let image = ram.into_image();
    for &block in &old[new.len()..] {
        let at = usize::from(block) * 64;
        assert!(image[at..at + 64].iter().all(|&byte| byte == 0), "{block}");
    }
}

#[test]
fn import_without_overwrite_or_name() {
    let mut ram = open("basic");
    let before = ram.clone();
    assert_eq!(
        ram.import(&save(b"SEGARALLY_0", 10, 1), false),
        Err(BupError::SaveExists("SEGARALLY_0".into()))
    );
    assert_eq!(ram.import(&save(b"", 10, 1), true), Err(BupError::NoName));
    assert_eq!(
        ram.import(&save(b"   ", 10, 1), true),
        Err(BupError::NoName)
    );
    assert_eq!(ram, before);
    assert_eq!(
        ram.export("NOT_THERE"),
        Err(BupError::SaveNotFound("NOT_THERE".into()))
    );
}

/// 3.x writes the name of the `.bup` it restores; a 3.x `.bup` has lost
/// the trailing spaces of the name. 4.0 keeps the name bytes of the save
/// it replaces: the game looks its save up by those bytes.
#[test]
fn differs_from_3x_replace_keeps_the_name_bytes() {
    let mut ram = BackupRam::formatted(Capacity::Internal, false);
    let mut spaced = save(b"GAME    ", 50, 1);
    spaced.header.filename = *b"GAME       ";
    ram.import(&spaced, true).expect("import");
    let from_3x = save(b"GAME", 70, 2);
    assert_eq!(ram.import(&from_3x, true), Ok(Imported::Replaced));
    assert_eq!(ram.saves().len(), 1);
    assert_eq!(&ram.saves()[0].header().filename, b"GAME       ");
    assert_eq!(ram.export("GAME").expect("export").data, from_3x.data);
}

/// 3.x leaves out a save whose name is empty; Ymir lists it, and its
/// blocks are in use. 4.0 lists it too (it cannot be a profile's save).
#[test]
fn differs_from_3x_saves_without_a_name_are_listed() {
    let mut ram = BackupRam::formatted(Capacity::Internal, false);
    ram.import(&save(b"NAMED", 300, 1), true).expect("import");
    let mut image = ram.into_image();
    image[2 * 64 + 4..2 * 64 + 15].fill(0);
    let ram = BackupRam::open(image).expect("open");
    assert_eq!(ram.saves().len(), 1);
    assert_eq!(ram.saves()[0].name(), "");
    assert_eq!(ram.free_blocks(), 510 - 6);
}

#[test]
fn unformatted_or_foreign_images_are_refused() {
    assert_eq!(BackupRam::open(Vec::new()), Err(BupError::UnknownSize(0)));
    assert_eq!(
        BackupRam::open(vec![0; 1000]),
        Err(BupError::UnknownSize(1000))
    );
    // Ymir formats these when it starts: nothing on them is trusted.
    assert_eq!(
        BackupRam::open(vec![0; 32 * 1024]),
        Err(BupError::NotFormatted)
    );
    let mut image = image("basic");
    image[64 + 10] = 1;
    assert_eq!(BackupRam::open(image), Err(BupError::NotFormatted));
    let mut image = self::image("basic");
    image[40] = b'x';
    assert_eq!(BackupRam::open(image), Err(BupError::NotFormatted));
    // All FF: "interleaved", 16 KiB once read, not a backup RAM size.
    assert_eq!(
        BackupRam::open(vec![0xFF; 32 * 1024]),
        Err(BupError::UnknownSize(32 * 1024))
    );
}

/// The block list of `NIGHTS_DATA` (block 5 of `basic`, 35 blocks) damaged
/// in every way: each gives a damaged entry and no panic.
#[test]
fn broken_block_lists_are_damaged_entries() {
    let start = 5 * 64;
    let cases: [(&str, usize, [u8; 2]); 6] = [
        ("past the end", start + 0x22, [0x02, 0x00]),
        ("block 1", start + 0x22, [0x00, 0x01]),
        ("its own first block", start + 0x22, [0x00, 0x05]),
        ("a block twice", start + 0x24, [0x00, 0x06]),
        ("cut short", start + 0x24, [0x00, 0x00]),
        ("huge size", start + 0x1E, [0x7F, 0xFF]),
    ];
    for (label, at, bytes) in cases {
        let mut image = image("basic");
        image[at..at + 2].copy_from_slice(&bytes);
        let mut ram = BackupRam::open(image).expect(label);
        let damaged: Vec<&str> = ram.damaged().iter().map(|d| d.name.as_str()).collect();
        assert_eq!(damaged, ["NIGHTS_DATA"], "{label}");
        assert!(
            matches!(ram.export("NIGHTS_DATA"), Err(BupError::Damaged(_))),
            "{label}"
        );
        assert!(ram.export("SEGARALLY_0").is_ok(), "{label}");
        assert!(
            matches!(
                ram.import(&save(b"NEW", 10, 1), true),
                Err(BupError::Damaged(_))
            ),
            "{label}"
        );
    }
}

/// Random bytes changed in the first blocks of every fixture: open, list,
/// export everything, import one save. Errors are fine; an import that
/// works leaves the other saves as they were.
#[test]
fn random_damage_never_panics() {
    let mut random = Random(0x0123_4567_89AB_CDEF);
    for name in IMAGES {
        let original = image(name);
        let interleaved = name == "interleaved";
        for _ in 0..300 {
            let mut image = original.clone();
            for _ in 0..=random.below(8) {
                let mut at = random.below(image.len().min(8192));
                if interleaved {
                    at |= 1;
                }
                image[at] = random.next() as u8;
            }
            let Ok(mut ram) = BackupRam::open(image) else {
                continue;
            };
            for save in ram.saves().to_vec() {
                let _ = ram.export_vmem(&save.name());
            }
            let before = contents(&ram);
            let file = save(b"FUZZ_SAVE", random.below(3000), 7);
            if ram.import(&file, true).is_ok() {
                let ram = BackupRam::open(ram.into_image()).expect("reopen");
                let after = contents(&ram);
                for other in before.iter().filter(|(n, _)| n != "FUZZ_SAVE") {
                    assert!(after.contains(other), "{name}: {} changed", other.0);
                }
            }
        }
    }
}
