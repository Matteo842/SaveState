//! Switch `control.nacp`: the game's control data, read for its name.
//!
//! Layout (switchbrew "NACP Format"): the file is 0x4000 bytes and starts
//! with 16 `ApplicationTitle` entries of 0x300 bytes, one per language
//! (American English, British English, Japanese, French, German, Latin
//! American Spanish, Spanish, Italian, Dutch, Canadian French, Portuguese,
//! Russian, Korean, Traditional Chinese, Simplified Chinese, Brazilian
//! Portuguese). Each entry is a 0x200-byte UTF-8 name and a 0x100-byte
//! publisher, both ended by a zero byte.
//!
//! 3.x read 16 entries of 0x100 bytes from offset 0x3000, where the ISBN
//! and other fields are, so it never found the real name.

use std::path::Path;

/// Size of the whole file.
pub const NACP_SIZE: usize = 0x4000;
const TITLE_ENTRIES: usize = 16;
const TITLE_ENTRY_SIZE: usize = 0x300;
const NAME_SIZE: usize = 0x200;

/// The game name: the first language entry with a non-empty name. `None`
/// when the data is too short to hold the title entries or every name is
/// empty or not UTF-8.
pub fn title(data: &[u8]) -> Option<String> {
    if data.len() < TITLE_ENTRIES * TITLE_ENTRY_SIZE {
        return None;
    }
    (0..TITLE_ENTRIES).find_map(|index| {
        let start = index * TITLE_ENTRY_SIZE;
        let field = &data[start..start + NAME_SIZE];
        let end = field.iter().position(|&b| b == 0).unwrap_or(NAME_SIZE);
        let name = std::str::from_utf8(&field[..end]).ok()?.trim();
        (!name.is_empty()).then(|| name.to_owned())
    })
}

/// [`title`] of the file at `path`.
pub fn read_title(path: &Path) -> Option<String> {
    title(&std::fs::read(path).ok()?)
}

/// Builds a NACP with the given names (index = language) and publishers.
/// Used by tests and fixtures.
#[doc(hidden)]
pub fn build(names: &[&str], publisher: &str) -> Vec<u8> {
    let mut data = vec![0u8; NACP_SIZE];
    for (index, name) in names.iter().enumerate().take(TITLE_ENTRIES) {
        let start = index * TITLE_ENTRY_SIZE;
        let bytes = name.as_bytes();
        let n = bytes.len().min(NAME_SIZE - 1);
        data[start..start + n].copy_from_slice(&bytes[..n]);
        if !name.is_empty() {
            let p = publisher.as_bytes();
            let m = p.len().min(0xff);
            data[start + NAME_SIZE..start + NAME_SIZE + m].copy_from_slice(&p[..m]);
        }
    }
    data
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_non_empty_language_wins() {
        let data = build(&["", "", "ゼルダの伝説", "La Légende"], "Nintendo");
        assert_eq!(title(&data).as_deref(), Some("ゼルダの伝説"));
        assert_eq!(
            title(&build(&["Zelda"], "Nintendo")).as_deref(),
            Some("Zelda")
        );
    }

    #[test]
    fn empty_short_or_bad_data_gives_none() {
        assert_eq!(title(&build(&[], "")), None);
        assert_eq!(title(&[0u8; 0x100]), None);
        let mut bad = build(&["x"], "");
        bad[0] = 0xff;
        assert_eq!(title(&bad), None);
    }

    #[test]
    fn differs_from_3x_name_is_read_from_the_title_entries() {
        // 3.x looked at offset 0x3000 (ISBN and other fields): a real NACP
        // gave no name there, so 3.x showed "Game (<id>)".
        let data = build(&["Fixture Quest"], "SaveState");
        assert!(data[0x3000..0x3100].iter().all(|&b| b == 0));
        assert_eq!(title(&data).as_deref(), Some("Fixture Quest"));
    }
}
