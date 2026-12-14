//! The game title in `icon.sys`, the file the console reads to show a save.
//!
//! ```text
//! 0x00  "PS2D"
//! 0x06  u16  byte offset where the second line of the title starts
//! 0xC0  68 B title in Shift-JIS, ended by a zero byte
//! ```
//! The file is 964 bytes; the rest (colours, lights, icon file names) is
//! not needed by SaveState.

use unicode_normalization::UnicodeNormalization;

use crate::shift_jis::decode;

pub(crate) const ICON_SYS_NAME: &[u8] = b"icon.sys";
pub(crate) const ICON_SYS_LEN: u32 = 964;
const MAGIC: &[u8; 4] = b"PS2D";
const TITLE_AT: usize = 0xC0;
const TITLE_LEN: usize = 68;

/// The two lines of a save's title, decoded as 3.x does (an invalid byte
/// becomes U+FFFD).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IconTitle {
    pub first_line: String,
    pub second_line: String,
}

impl IconTitle {
    /// The title of a 964-byte `icon.sys`; `None` for any other size or a
    /// wrong magic, as 3.x.
    pub(crate) fn parse(data: &[u8]) -> Option<Self> {
        if data.len() != ICON_SYS_LEN as usize || !data.starts_with(MAGIC) {
            return None;
        }
        let split = usize::from(u16::from_le_bytes([data[6], data[7]]));
        let field = &data[TITLE_AT..TITLE_AT + TITLE_LEN];
        let end = field
            .iter()
            .position(|&byte| byte == 0)
            .unwrap_or(TITLE_LEN);
        let title = &field[..end];
        let split = split.min(title.len());
        Some(Self {
            first_line: decode(&title[..split]),
            second_line: decode(&title[split..]),
        })
    }

    /// Both lines joined by a space, without spaces at the ends (the
    /// spaces Python's `str.strip` removes).
    pub fn joined(&self) -> String {
        format!("{} {}", self.first_line, self.second_line)
            .trim_matches(is_python_space)
            .to_owned()
    }
}

/// Python's `str.isspace`: Unicode white space plus the separators
/// U+001C..U+001F.
fn is_python_space(c: char) -> bool {
    c.is_whitespace() || ('\u{1C}'..='\u{1F}').contains(&c)
}

/// Unicode NFKC: full-width letters and digits become normal ones.
pub(crate) fn nfkc(text: &str) -> String {
    text.nfkc().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn icon(title: &[u8], split: u16) -> Vec<u8> {
        let mut data = vec![0u8; ICON_SYS_LEN as usize];
        data[..4].copy_from_slice(MAGIC);
        data[6..8].copy_from_slice(&split.to_le_bytes());
        data[TITLE_AT..TITLE_AT + title.len()].copy_from_slice(title);
        data
    }

    #[test]
    fn two_lines_split_at_the_offset() {
        let title = IconTitle::parse(&icon(b"Game Title Part 2", 11)).expect("title");
        assert_eq!(title.first_line, "Game Title ");
        assert_eq!(title.second_line, "Part 2");
        assert_eq!(title.joined(), "Game Title  Part 2");
    }

    #[test]
    fn wrong_size_or_magic_gives_no_title() {
        let mut data = icon(b"X", 0);
        assert!(IconTitle::parse(&data[..900]).is_none());
        data[0] = b'Q';
        assert!(IconTitle::parse(&data).is_none());
    }

    #[test]
    fn full_width_text_is_normalised() {
        assert_eq!(nfkc("ＦＩＮＡＬ１"), "FINAL1");
        assert_eq!(" \u{1F}a\u{3000}".trim_matches(is_python_space), "a");
    }
}
