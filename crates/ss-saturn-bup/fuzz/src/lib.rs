//! Shared by the fuzz targets: the base image and what SaveState does with
//! a backup RAM. Every step may fail with an error; none may panic or hang.

use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::sync::OnceLock;

use ss_saturn_bup::{BackupRam, SaveFile, SaveHeader};

/// Bytes at the start of the image where damage matters: the header
/// blocks and the first saves (block lists included).
const METADATA_BYTES: usize = 8192;

/// A synthetic image of `tests/fixtures/saturn-bup/rams/`.
///
/// # Panics
/// The fixture is missing or not a zip.
pub fn base_image(name: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../tests/fixtures/saturn-bup/rams")
        .join(format!("{name}.bin.zip"));
    let file = File::open(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut zip = zip::ZipArchive::new(file).expect("zip");
    let mut entry = zip.by_index(0).expect("zip entry");
    let mut image = Vec::new();
    entry.read_to_end(&mut image).expect("zip data");
    image
}

/// `basic.bin` (four saves, one with a block list over three blocks),
/// read once.
pub fn basic_image() -> &'static [u8] {
    static IMAGE: OnceLock<Vec<u8>> = OnceLock::new();
    IMAGE.get_or_init(|| base_image("basic"))
}

/// The base image with patches from `data`: every 3 bytes are an offset
/// (2 bytes, into the first blocks) and the byte to write there.
pub fn patched(data: &[u8]) -> Vec<u8> {
    let mut image = basic_image().to_vec();
    for patch in data.as_chunks::<3>().0 {
        let offset = usize::from(patch[0]) | usize::from(patch[1]) << 8;
        image[offset % METADATA_BYTES] = patch[2];
    }
    image
}

/// Lists, exports every save, imports one, writes the image and lists it
/// again.
pub fn exercise(image: Vec<u8>) {
    let Ok(mut ram) = BackupRam::open(image) else {
        return;
    };
    for save in ram.saves().to_vec() {
        let _ = ram.export_vmem(&save.name());
    }
    let name = ram
        .saves()
        .first()
        .map_or_else(|| "NEW_SAVE".to_owned(), ss_saturn_bup::SaveEntry::name);
    let mut filename = [0; 11];
    let bytes = name.as_bytes();
    let length = bytes.len().min(11);
    filename[..length].copy_from_slice(&bytes[..length]);
    let file = SaveFile {
        header: SaveHeader {
            filename,
            comment: *b"FUZZ\0\0\0\0\0\0",
            language: 1,
            date: 0,
        },
        data: vec![7; 700],
    };
    let _ = ram.import(&file, true);
    if let Ok(ram) = BackupRam::open(ram.into_image()) {
        let _ = ram.saves();
    }
}
