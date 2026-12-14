//! Any list of files restored onto an empty card: either an error, or the
//! save reads back exactly as written.
#![no_main]

use std::sync::OnceLock;

use libfuzzer_sys::fuzz_target;
use ss_ps2mc::{MemoryCard, SaveFile, walk_order};

fn empty_card() -> &'static [u8] {
    static CARD: OnceLock<Vec<u8>> = OnceLock::new();
    CARD.get_or_init(|| ss_ps2mc_fuzz::base_card("empty"))
}

/// Records of [path length, path..., size low, size high]; the data of a
/// file is its size repeated.
fn files(mut data: &[u8]) -> Vec<SaveFile> {
    let mut files = Vec::new();
    while let Some((&length, rest)) = data.split_first() {
        let length = usize::from(length % 48);
        if rest.len() < length + 2 {
            break;
        }
        let path = String::from_utf8_lossy(&rest[..length]).into_owned();
        let size = usize::from(rest[length]) | usize::from(rest[length + 1]) << 8;
        files.push(SaveFile {
            path,
            data: vec![rest[length]; size * 4],
        });
        data = &rest[length + 2..];
    }
    files
}

fuzz_target!(|data: &[u8]| {
    let mut files = files(data);
    let mut card = MemoryCard::open(empty_card().to_vec()).expect("the empty card opens");
    if card
        .replace_folder("FUZZSAVE", &files, ss_ps2mc_fuzz::now())
        .is_err()
    {
        assert!(!card.is_modified(), "a failed restore changed the card");
        return;
    }
    let card = MemoryCard::open(card.into_image()).expect("the written card opens");
    let read = card
        .export_folder("FUZZSAVE")
        .expect("the written save exports");
    files.sort_by(|a, b| walk_order(&a.path, &b.path));
    assert_eq!(read, files);
});
