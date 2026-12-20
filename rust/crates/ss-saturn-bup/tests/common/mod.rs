//! Fixtures shared by the tests: the synthetic backup RAM images and
//! `.bup` files that `cargo xtask parity-bup` wrote, and the 3.x results.

#![allow(dead_code)] // Each test file uses a different part.

use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use serde_json::Value;
use sha2::{Digest, Sha256};
use ss_saturn_bup::{BackupRam, SaveFile};

/// Image names of `rust/tests/fixtures/saturn-bup/rams/`.
pub const IMAGES: [&str; 10] = [
    "basic",
    "cart-32m",
    "cart-4m",
    "crosslinked",
    "empty",
    "fragmented",
    "full",
    "interleaved",
    "japanese",
    "singles",
];

pub fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The results of the 3.x code (`bup.json` or `restore_4x.json`).
pub fn parity(name: &str) -> Value {
    let path = workspace().join("tests/parity/saturn-bup").join(name);
    let text = fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The image of a synthetic backup RAM.
pub fn image(name: &str) -> Vec<u8> {
    let path = workspace()
        .join("tests/fixtures/saturn-bup/rams")
        .join(format!("{name}.bin.zip"));
    let file = File::open(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut zip = zip::ZipArchive::new(file).expect("zip");
    assert_eq!(zip.len(), 1, "{}", path.display());
    let mut data = Vec::new();
    zip.by_index(0)
        .expect("zip entry")
        .read_to_end(&mut data)
        .expect("zip data");
    data
}

pub fn open(name: &str) -> BackupRam {
    BackupRam::open(image(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

/// The bytes of a `.bup` file a restore case imports.
pub fn bup_bytes(name: &str) -> Vec<u8> {
    let path = workspace()
        .join("tests/fixtures/saturn-bup/bups")
        .join(format!("{name}.bup"));
    fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

pub fn bup(name: &str) -> SaveFile {
    SaveFile::parse(&bup_bytes(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

pub fn sha256_hex(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .fold(String::with_capacity(64), |mut text, byte| {
            let _ = write!(text, "{byte:02x}");
            text
        })
}

/// Every save of a backup RAM: name, header and data.
pub fn contents(ram: &BackupRam) -> Vec<(String, SaveFile)> {
    ram.saves()
        .iter()
        .map(|save| (save.name(), ram.export(&save.name()).expect("export")))
        .collect()
}
