//! The header of one save: name, comment, language and date, kept as the
//! raw bytes the Saturn BIOS wrote, plus the text SaveState shows.

/// Bytes of a save name on the backup RAM.
pub const FILENAME_LEN: usize = 11;
/// Bytes of a save comment on the backup RAM.
pub const COMMENT_LEN: usize = 10;

/// The header of a save, as stored on the backup RAM.
///
/// The name and the comment are kept as bytes: they are copied back
/// unchanged on restore (3.x decoded and re-encoded them, see
/// [`text_3x`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveHeader {
    pub filename: [u8; FILENAME_LEN],
    pub comment: [u8; COMMENT_LEN],
    /// 0 Japanese, 1 English, 2 French, 3 German, 4 Spanish, 5 Italian
    /// (other values exist: Ymir and this crate keep them as they are).
    pub language: u8,
    /// Minutes since 1980-01-01 00:00, local time of the console.
    pub date: u32,
}

impl SaveHeader {
    /// The save name as 3.x reads it: the name a 3.x profile stores in
    /// `saturn_save_id`, and the one the saves are found by.
    pub fn name(&self) -> String {
        text_3x(&self.filename)
    }

    /// The comment as 3.x shows it.
    pub fn comment_text(&self) -> String {
        text_3x(&self.comment)
    }
}

/// Text of a name or comment the way 3.x decodes it: Shift-JIS (Python's
/// `shift_jis` codec), or Latin-1 when that fails, then trailing NULs and
/// spaces removed. Kept identical because the 3.x profiles store names
/// made this way.
pub fn text_3x(bytes: &[u8]) -> String {
    let decoded = ss_ps2mc::decode_shift_jis(bytes);
    // A strict decode fails exactly where the lenient one puts U+FFFD:
    // no valid Shift-JIS byte sequence decodes to it.
    let text = if decoded.contains('\u{FFFD}') {
        bytes.iter().map(|&byte| char::from(byte)).collect()
    } else {
        decoded
    };
    text.trim_end_matches(['\0', ' ']).to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_trimmed_like_3x() {
        assert_eq!(text_3x(b"SEGARALLY_0"), "SEGARALLY_0");
        assert_eq!(text_3x(b"GAME\0\0\0\0\0\0\0"), "GAME");
        assert_eq!(text_3x(b"RECORDS   "), "RECORDS");
        // A NUL inside the name is kept, as in Python.
        assert_eq!(text_3x(b"AB\0CD\0\0\0\0\0\0"), "AB\0CD");
    }

    #[test]
    fn katakana_or_latin1() {
        // Half-width katakana: valid Shift-JIS.
        assert_eq!(text_3x(&[0xBB, 0xB0, 0xC4, 0xDE, 0, 0]), "ｻｰﾄﾞ");
        // A lead byte cut at the end: Shift-JIS fails, Latin-1 is used.
        assert_eq!(text_3x(&[b'A', 0x82]), "A\u{82}");
    }
}
