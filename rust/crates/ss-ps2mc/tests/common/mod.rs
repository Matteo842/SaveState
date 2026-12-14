//! Fixtures shared by the tests: the synthetic cards and save folders that
//! `cargo xtask parity-ps2mc` made with the 3.x code, and its results.

#![allow(dead_code)] // Each test file uses a different part.

use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use serde_json::Value;
use sha2::{Digest, Sha256};
use ss_ps2mc::{SaveFile, Tod};

/// Card names of `rust/tests/fixtures/ps2mc/cards/`.
pub const CARDS: [&str; 6] = ["basic", "empty", "fragmented", "full", "nested", "noecc"];

pub fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

pub fn read_json(path: &Path) -> Value {
    let text = fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The results of the 3.x code (`ps2mc.json`) or its Shift-JIS table.
pub fn parity(name: &str) -> Value {
    read_json(&workspace().join("tests/parity/ps2mc").join(name))
}

/// The entries of a zip, in zip order.
pub fn zip_entries(path: &Path) -> Vec<(String, Vec<u8>)> {
    let file = File::open(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut zip = zip::ZipArchive::new(file).expect("zip");
    (0..zip.len())
        .map(|index| {
            let mut entry = zip.by_index(index).expect("zip entry");
            let mut data = Vec::new();
            entry.read_to_end(&mut data).expect("zip data");
            (entry.name().expect("zip entry name").into_owned(), data)
        })
        .collect()
}

/// The image of a synthetic card.
pub fn card_image(name: &str) -> Vec<u8> {
    let path = workspace()
        .join("tests/fixtures/ps2mc/cards")
        .join(format!("{name}.ps2.zip"));
    let mut entries = zip_entries(&path);
    assert_eq!(entries.len(), 1, "{}", path.display());
    entries.pop().expect("one entry").1
}

/// The save folder a restore case puts back, as 3.x walked it.
pub fn source_files(zip: &str) -> Vec<SaveFile> {
    zip_entries(&workspace().join("tests/fixtures/ps2mc").join(zip))
        .into_iter()
        .map(|(path, data)| SaveFile { path, data })
        .collect()
}

pub fn sha256_hex(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .fold(String::with_capacity(64), |mut text, byte| {
            let _ = write!(text, "{byte:02x}");
            text
        })
}

/// The clock the 3.x restores ran with.
pub fn restore_clock(results: &Value) -> Tod {
    Tod::from_unix_seconds(results["clock_restores_utc"].as_i64().expect("clock"))
}
