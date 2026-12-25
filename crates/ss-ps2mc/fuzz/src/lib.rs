//! Shared by the fuzz targets: the base card and what SaveState does with
//! a card. Every step may fail with an error; none may panic or hang.

use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::sync::OnceLock;

use ss_ps2mc::{MemoryCard, SaveFile, Tod};

/// Raw pages (528 bytes) at the start of the card that hold the
/// superblock, the FAT and the first folders: where damage matters.
const METADATA_PAGES: usize = 260;
const RAW_PAGE: usize = 528;

/// A synthetic card of `tests/fixtures/ps2mc/cards/`.
///
/// # Panics
/// The fixture is missing or not a zip.
pub fn base_card(name: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../tests/fixtures/ps2mc/cards")
        .join(format!("{name}.ps2.zip"));
    let file = File::open(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut zip = zip::ZipArchive::new(file).expect("zip");
    let mut entry = zip.by_index(0).expect("zip entry");
    let mut image = Vec::new();
    entry.read_to_end(&mut image).expect("zip data");
    image
}

/// `basic.ps2` (seven saves), read once.
pub fn basic_card() -> &'static [u8] {
    static CARD: OnceLock<Vec<u8>> = OnceLock::new();
    CARD.get_or_init(|| base_card("basic"))
}

/// The base card with patches from `data`: every 4 bytes are an offset
/// (3 bytes, into the metadata pages) and the byte to write there.
pub fn patched(data: &[u8]) -> Vec<u8> {
    let mut image = basic_card().to_vec();
    for patch in data.as_chunks::<4>().0 {
        let offset =
            usize::from(patch[0]) | usize::from(patch[1]) << 8 | usize::from(patch[2]) << 16;
        image[offset % (METADATA_PAGES * RAW_PAGE)] = patch[3];
    }
    image
}

pub fn now() -> Tod {
    Tod::from_unix_seconds(1_800_000_000)
}

/// Lists, exports every save, replaces the first one, writes the image
/// and lists it again.
pub fn exercise(image: Vec<u8>) {
    let Ok(mut card) = MemoryCard::open(image) else {
        return;
    };
    let Ok(folders) = card.save_folders() else {
        return;
    };
    for folder in &folders {
        let _ = folder.display_name();
        let _ = card.export_folder(&folder.name);
    }
    let files = [SaveFile {
        path: "DATA".into(),
        data: vec![7; 3000],
    }];
    let name = folders
        .first()
        .map_or("NEWSAVE", |folder| folder.name.as_str())
        .to_owned();
    let _ = card.replace_folder(&name, &files, now());
    if let Ok(card) = MemoryCard::open(card.into_image()) {
        let _ = card.save_folders();
    }
}
