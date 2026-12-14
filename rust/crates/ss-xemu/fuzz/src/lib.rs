//! Shared by the fuzz targets and by `tests/robustness.rs` (included there
//! with `#[path]`): the base disks and what SaveState does with a disk.
//! Every step may fail with an error; none may panic, hang or allocate
//! without bound.

#![allow(dead_code)] // Each user takes only some of the functions.

use std::fs::File;
use std::io::Read;
use std::path::PathBuf;
use std::sync::OnceLock;

use flate2::read::GzDecoder;
use ss_xemu::fatx::{MemoryDevice, Region, Volume};
use ss_xemu::xbsv::{self, GameBackup};
use ss_xemu::{BlockDevice, Qcow2, RestoreOptions, backup_title, list_games};

/// Titles a damaged disk is asked about.
const TITLES: [&str; 3] = ["4c410015", "4d530064", "45410083"];
/// At most this many files are read from a damaged disk.
const MAX_FILES: usize = 64;

/// `rust/tests/fixtures/xemu`, found from the crate that compiles this file.
fn fixtures() -> PathBuf {
    let start = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    start
        .ancestors()
        .map(|dir| dir.join("tests").join("fixtures").join("xemu"))
        .find(|dir| dir.is_dir())
        .unwrap_or_else(|| panic!("no tests/fixtures/xemu above {}", start.display()))
}

/// A synthetic disk of `tests/fixtures/xemu/` (see `cargo xtask parity-xemu`).
///
/// # Panics
/// The fixture is missing or not gzip.
pub fn base_disk(name: &str) -> Vec<u8> {
    let path = fixtures().join(format!("{name}.qcow2.gz"));
    let file = File::open(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut image = Vec::new();
    GzDecoder::new(file).read_to_end(&mut image).expect("gzip");
    image
}

/// `basic.qcow2` (Halo 2 and Mercenaries), read once.
pub fn basic_disk() -> &'static [u8] {
    static DISK: OnceLock<Vec<u8>> = OnceLock::new();
    DISK.get_or_init(|| base_disk("basic"))
}

/// The Mercenaries backup of `basic.qcow2`, made once.
pub fn mercenaries_backup() -> &'static GameBackup {
    static BACKUP: OnceLock<GameBackup> = OnceLock::new();
    BACKUP.get_or_init(|| {
        let mut device = Qcow2::open(basic_disk().to_vec()).expect("basic disk");
        backup_title(
            &mut device,
            "4c410015",
            std::path::Path::new("basic.qcow2"),
            jiff::Timestamp::UNIX_EPOCH,
            || Ok(String::new()),
        )
        .expect("backup")
    })
}

/// `base` with patches from `data`: every 4 bytes are an offset (3 bytes,
/// taken modulo the image size) and the byte to write there.
pub fn patched(base: &[u8], data: &[u8]) -> Vec<u8> {
    let mut image = base.to_vec();
    for patch in data.as_chunks::<4>().0 {
        let offset =
            usize::from(patch[0]) | usize::from(patch[1]) << 8 | usize::from(patch[2]) << 16;
        let at = offset % image.len();
        image[at] = patch[3];
    }
    image
}

/// Everything SaveState reads from a disk: the title list, every file of
/// partition E, a backup of each title. Then a restore onto it.
pub fn exercise_image(image: Vec<u8>) {
    read_everything(&image);
    restore_onto(image);
}

fn read_everything(image: &[u8]) {
    let Ok(mut device) = Qcow2::open(image.to_vec()) else {
        return;
    };
    let _ = list_games(&mut device, &["UDATA", "TDATA"]);
    if let Ok(volume) = Volume::open_partition(&mut device, "E") {
        let mut files = 0;
        let _ = volume.walk(&mut device, None, "", 32, &mut |device, item| {
            if !item.entry.is_directory() && files < MAX_FILES {
                files += 1;
                let _ = volume.read_file(device, &item.entry);
            }
            Ok(())
        });
        for title in TITLES {
            let _ = volume.collect_title_clusters(&mut device, title);
        }
        let _ = volume.find_free_clusters(&mut device, 8);
    }
    for title in TITLES {
        let _ = backup_title(
            &mut device,
            title,
            std::path::Path::new("x.qcow2"),
            jiff::Timestamp::UNIX_EPOCH,
            || Ok(String::new()),
        );
    }
    let first = device.header().virtual_size / device.cluster_size().max(1);
    for guest_cluster in [
        0,
        1,
        first.saturating_sub(1),
        0xABE8_0000 / device.cluster_size().max(1),
    ] {
        let _ = device.read_cluster_content(guest_cluster);
        let _ = device.map_cluster(guest_cluster);
    }
    let size = device.size();
    let _ = device.read_at(size.saturating_sub(100), 200);
}

fn restore_onto(image: Vec<u8>) {
    let Ok(mut device) = Qcow2::open_writable(image) else {
        return;
    };
    let mut space = || Ok(u64::MAX);
    let mut options = RestoreOptions {
        available_space: &mut space,
        fail_at_last_check: None,
    };
    let _ = ss_xemu::restore::restore_to_device(
        mercenaries_backup(),
        &mut device,
        std::path::Path::new("x.qcow2"),
        &mut options,
    );
}

/// Any bytes as a FATX volume: header, FAT, folders, chains.
pub fn exercise_fatx(data: &[u8]) {
    if data.len() < 0x2000 {
        return;
    }
    let mut device = MemoryDevice {
        data: data.to_vec(),
    };
    let region = Region {
        name: "T",
        offset: 0,
        size: data.len() as u64,
        is_fatx: true,
    };
    let Ok(volume) = Volume::open(&mut device, region) else {
        return;
    };
    let _ = volume.list_games(&mut device, &["UDATA", "TDATA"]);
    let mut files = 0;
    let _ = volume.walk(&mut device, None, "", 32, &mut |device, item| {
        if !item.entry.is_directory() && files < MAX_FILES {
            files += 1;
            let _ = volume.read_file(device, &item.entry);
        }
        Ok(())
    });
    let root = volume.header.root_dir_first_cluster;
    let _ = volume.find_directory_slot(&mut device, root);
    let _ = volume.find_free_clusters(&mut device, 3);
    for title in TITLES {
        let _ = volume.collect_title_clusters(&mut device, title);
    }
}

/// Any bytes as an XBSV backup, with and without a sidecar.
pub fn exercise_xbsv(data: &[u8]) {
    if let Ok(backup) = xbsv::deserialize(data, None) {
        let _ = xbsv::serialize(&backup);
    }
    let _ = xbsv::load(data, Some(data), None);
}
