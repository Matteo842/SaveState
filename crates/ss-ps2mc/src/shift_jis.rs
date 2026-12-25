//! Shift-JIS decoding the way Python's `shift_jis` codec does it with
//! `errors="replace"` (3.x decodes save titles with it), so the names
//! SaveState shows are the same in 3.x and 4.0.
//!
//! - bytes below 0x80 are ASCII; 0xA1..=0xDF are half-width katakana;
//! - a lead byte 0x81..=0x9F or 0xE0..=0xEA with a trail byte
//!   0x40..=0xFC (not 0x7F) is a JIS X 0208 character;
//! - anything else, or a pair JIS X 0208 does not define, is U+FFFD for
//!   one byte, and decoding goes on with the next byte.
//!
//! The JIS X 0208 table comes from `encoding_rs` (the WHATWG table). That
//! table also has the NEC and IBM extensions (Python has not) and maps
//! six characters differently; both are handled below. The test
//! `tests/parity_3x.rs` checks every byte pair against Python's own table.

use encoding_rs::SHIFT_JIS;

const REPLACEMENT: char = '\u{FFFD}';

/// Pairs where Python's JIS X 0208 table and the WHATWG table differ.
const PYTHON_MAPPING: [((u8, u8), char); 6] = [
    ((0x81, 0x60), '\u{301C}'), // WAVE DASH (WHATWG: FULLWIDTH TILDE)
    ((0x81, 0x61), '\u{2016}'), // DOUBLE VERTICAL LINE (WHATWG: PARALLEL TO)
    ((0x81, 0x7C), '\u{2212}'), // MINUS SIGN (WHATWG: FULLWIDTH HYPHEN-MINUS)
    ((0x81, 0x91), '\u{00A2}'), // CENT SIGN (WHATWG: FULLWIDTH)
    ((0x81, 0x92), '\u{00A3}'), // POUND SIGN (WHATWG: FULLWIDTH)
    ((0x81, 0xCA), '\u{00AC}'), // NOT SIGN (WHATWG: FULLWIDTH)
];

fn is_lead(byte: u8) -> bool {
    matches!(byte, 0x81..=0x9F | 0xE0..=0xEA)
}

fn is_trail(byte: u8) -> bool {
    matches!(byte, 0x40..=0x7E | 0x80..=0xFC)
}

/// The JIS X 0208 character of a valid lead and trail byte, if defined.
pub(crate) fn pair(lead: u8, trail: u8) -> Option<char> {
    if !is_lead(lead) || !is_trail(trail) {
        return None;
    }
    if let Some((_, c)) = PYTHON_MAPPING.iter().find(|(key, _)| *key == (lead, trail)) {
        return Some(*c);
    }
    // Row 13 (lead 0x87) holds only NEC extensions.
    if lead == 0x87 {
        return None;
    }
    let bytes = [lead, trail];
    let text = SHIFT_JIS.decode_without_bom_handling_and_without_replacement(&bytes)?;
    let mut chars = text.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) => Some(c),
        _ => None,
    }
}

/// Decodes `bytes`; never fails.
pub(crate) fn decode(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len());
    let mut at = 0;
    while let Some(&byte) = bytes.get(at) {
        match byte {
            0x00..=0x7F => {
                text.push(char::from(byte));
                at += 1;
            }
            0xA1..=0xDF => {
                text.push(char::from_u32(0xFF61 + u32::from(byte - 0xA1)).unwrap_or(REPLACEMENT));
                at += 1;
            }
            _ => {
                if let Some(c) = bytes.get(at + 1).and_then(|&trail| pair(byte, trail)) {
                    text.push(c);
                    at += 2;
                } else {
                    text.push(REPLACEMENT);
                    at += 1;
                }
            }
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ascii_katakana_and_kanji() {
        let bytes = [b'A', 0xB1, 0x83, 0x66, 0x81, 0x5B, 0x83, 0x5E, 0x88, 0x9F];
        assert_eq!(decode(&bytes), "Aｱデータ亜");
    }

    #[test]
    fn python_mappings_differ_from_whatwg() {
        assert_eq!(decode(&[0x81, 0x60, 0x81, 0x7C]), "\u{301C}\u{2212}");
    }

    #[test]
    fn bad_bytes_are_replaced_one_at_a_time() {
        // 0x80 alone, a lead with a bad trail (the trail is then read
        // again), a NEC character, a lead at the end.
        assert_eq!(
            decode(&[0x80, 0x81, 0x20, 0x87, 0x40, 0x82]),
            "\u{FFFD}\u{FFFD} \u{FFFD}@\u{FFFD}"
        );
    }
}
