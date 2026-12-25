//! `PlayStation` `PARAM.SFO` files: the game title of a PSP, PS3 or PS Vita
//! save or game.
//!
//! The format (same on every console that uses it), little endian:
//! - header (20 bytes): magic `\0PSF`, version, start of the key table,
//!   start of the data table, number of entries;
//! - one index entry (16 bytes) per value: key offset (u16), format (u16),
//!   used length (u32), reserved length (u32), data offset (u32);
//! - formats: `0x0004` UTF-8 without terminator, `0x0204` UTF-8 ended by
//!   `\0`, `0x0404` unsigned 32-bit integer.
//!
//! Every version is read (3.x refused files whose version was not 1.1).
//! Offsets are checked: a damaged file gives `None`, never a panic.

use std::path::{Path, PathBuf};

use crate::toolbox::names;

/// Format of a UTF-8 value without terminator.
const FMT_TEXT_RAW: u16 = 0x0004;
/// Format of a UTF-8 value ended by `\0`.
const FMT_TEXT: u16 = 0x0204;
/// Format of a 32-bit integer.
const FMT_INT: u16 = 0x0404;

const MAGIC: &[u8; 4] = b"\0PSF";
const HEADER_LEN: usize = 20;
const ENTRY_LEN: usize = 16;

/// One value of a `PARAM.SFO`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SfoValue {
    Text(String),
    Int(u32),
    Bytes(Vec<u8>),
}

/// A parsed `PARAM.SFO`: its keys and values, in file order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sfo {
    pub entries: Vec<(String, SfoValue)>,
}

fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(data.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

fn offset(data: &[u8], at: usize) -> Option<usize> {
    usize::try_from(u32_at(data, at)?).ok()
}

/// UTF-8 text up to the first `\0`; bytes that are not UTF-8 are dropped
/// (3.x `decode('utf-8', errors='ignore')`).
fn text(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end])
        .chars()
        .filter(|&c| c != char::REPLACEMENT_CHARACTER)
        .collect()
}

impl Sfo {
    /// Parses a `PARAM.SFO`. `None` when the magic is wrong or a table
    /// lies outside the file.
    pub fn parse(data: &[u8]) -> Option<Self> {
        if data.get(..4)? != MAGIC {
            return None;
        }
        let key_table = offset(data, 8)?;
        let data_table = offset(data, 12)?;
        let count = offset(data, 16)?;
        let mut entries = Vec::new();
        for index in 0..count {
            let at = HEADER_LEN.checked_add(index.checked_mul(ENTRY_LEN)?)?;
            let key_at = key_table.checked_add(usize::from(u16_at(data, at)?))?;
            let format = u16_at(data, at + 2)?;
            let len = offset(data, at + 4)?;
            let value_at = data_table.checked_add(offset(data, at + 12)?)?;
            let key = text(data.get(key_at..)?);
            let bytes = data.get(value_at..value_at.checked_add(len)?)?;
            let value = match format {
                FMT_TEXT | FMT_TEXT_RAW => SfoValue::Text(text(bytes)),
                FMT_INT if bytes.len() >= 4 => SfoValue::Int(u32_at(bytes, 0)?),
                _ => SfoValue::Bytes(bytes.to_vec()),
            };
            entries.push((key, value));
        }
        Some(Self { entries })
    }

    /// Reads and parses the file at `path`.
    pub fn read(path: &Path) -> Option<Self> {
        Self::parse(&std::fs::read(path).ok()?)
    }

    /// The text value of `key`.
    pub fn text(&self, key: &str) -> Option<&str> {
        self.entries.iter().find_map(|(k, v)| match v {
            SfoValue::Text(text) if k == key => Some(text.as_str()),
            _ => None,
        })
    }

    /// The first of `keys` with a non-empty text, cleaned for display
    /// (white space collapsed, so a title on two lines becomes one line).
    pub fn title(&self, keys: &[&str]) -> Option<String> {
        keys.iter()
            .filter_map(|key| self.text(key))
            .map(names::clean_title)
            .find(|title| !title.is_empty())
    }
}

/// The game title (`TITLE`) of the `PARAM.SFO` at `path`, when the file
/// exists and has a non-empty one.
pub fn read_title(path: &Path) -> Option<String> {
    Sfo::read(path)?.title(&["TITLE"])
}

/// The first non-empty `TITLE` of the `<folder>/<file_name>` files of
/// `folders`, in order.
pub fn first_title<'a>(
    folders: impl IntoIterator<Item = &'a PathBuf>,
    file_name: &str,
) -> Option<String> {
    folders
        .into_iter()
        .find_map(|folder| read_title(&folder.join(file_name)))
}

/// A `PARAM.SFO` with the given text values (format `0x0204`, version
/// 1.1, 4-byte aligned), as the consoles write it. Used by the tests and
/// the parity fixtures.
///
/// # Panics
/// When the values do not fit the format (over 4 GiB, or keys over 64 KiB).
pub fn build(values: &[(&str, &str)]) -> Vec<u8> {
    let mut keys = Vec::new();
    let mut data = Vec::new();
    let mut index = Vec::new();
    for (key, value) in values {
        let mut bytes = value.as_bytes().to_vec();
        bytes.push(0);
        let max_len = bytes.len().next_multiple_of(4);
        let to_u32 = |n: usize| u32::try_from(n).expect("small fixture");
        index.extend_from_slice(&u16::try_from(keys.len()).expect("small").to_le_bytes());
        index.extend_from_slice(&FMT_TEXT.to_le_bytes());
        index.extend_from_slice(&to_u32(bytes.len()).to_le_bytes());
        index.extend_from_slice(&to_u32(max_len).to_le_bytes());
        index.extend_from_slice(&to_u32(data.len()).to_le_bytes());
        keys.extend_from_slice(key.as_bytes());
        keys.push(0);
        bytes.resize(max_len, 0);
        data.extend_from_slice(&bytes);
    }
    keys.resize(keys.len().next_multiple_of(4), 0);
    let key_table = HEADER_LEN + index.len();
    let data_table = key_table + keys.len();
    let to_u32 = |n: usize| u32::try_from(n).expect("small fixture");
    let mut out = Vec::with_capacity(data_table + data.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&0x0101_u32.to_le_bytes());
    out.extend_from_slice(&to_u32(key_table).to_le_bytes());
    out.extend_from_slice(&to_u32(data_table).to_le_bytes());
    out.extend_from_slice(&to_u32(values.len()).to_le_bytes());
    out.extend_from_slice(&index);
    out.extend_from_slice(&keys);
    out.extend_from_slice(&data);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_of_text_values() {
        let data = build(&[
            ("CATEGORY", "MS"),
            ("SAVEDATA_TITLE", "Slot 1"),
            ("TITLE", "Fixture\nQuest™"),
        ]);
        let sfo = Sfo::parse(&data).expect("parse");
        assert_eq!(sfo.text("CATEGORY"), Some("MS"));
        assert_eq!(sfo.title(&["TITLE"]).as_deref(), Some("Fixture Quest™"));
        assert_eq!(
            sfo.title(&["MISSING", "SAVEDATA_TITLE"]).as_deref(),
            Some("Slot 1")
        );
    }

    #[test]
    fn integers_and_raw_text() {
        // One 0x0404 integer and one 0x0004 text without terminator.
        let mut data = Vec::new();
        data.extend_from_slice(MAGIC);
        data.extend_from_slice(&0x0101_u32.to_le_bytes());
        data.extend_from_slice(&52_u32.to_le_bytes()); // key table
        data.extend_from_slice(&68_u32.to_le_bytes()); // data table
        data.extend_from_slice(&2_u32.to_le_bytes());
        for (key, fmt, len, off) in [(0_u16, FMT_INT, 4_u32, 0_u32), (10, FMT_TEXT_RAW, 3, 4)] {
            data.extend_from_slice(&key.to_le_bytes());
            data.extend_from_slice(&fmt.to_le_bytes());
            data.extend_from_slice(&len.to_le_bytes());
            data.extend_from_slice(&len.to_le_bytes());
            data.extend_from_slice(&off.to_le_bytes());
        }
        data.extend_from_slice(b"ATTRIBUTE\0TITLE\0");
        data.extend_from_slice(&7_u32.to_le_bytes());
        data.extend_from_slice(b"Abc");
        let sfo = Sfo::parse(&data).expect("parse");
        assert_eq!(sfo.entries[0], ("ATTRIBUTE".to_owned(), SfoValue::Int(7)));
        assert_eq!(sfo.text("TITLE"), Some("Abc"));
    }

    #[test]
    fn damaged_files_give_nothing() {
        let good = build(&[("TITLE", "Fixture")]);
        assert_eq!(Sfo::parse(b"PSF\0"), None);
        assert_eq!(Sfo::parse(&good[..good.len() - 4]), None);
        let mut huge = good.clone();
        huge[16..20].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(Sfo::parse(&huge), None);
        for cut in 0..good.len() {
            let _ = Sfo::parse(&good[..cut]);
        }
    }

    #[test]
    fn differs_from_3x_any_version_is_read() {
        // 3.x (sfo_utils.py) refused files whose version was not 1.1.
        let mut data = build(&[("TITLE", "Fixture")]);
        data[4..8].copy_from_slice(&0x0102_u32.to_le_bytes());
        assert_eq!(
            Sfo::parse(&data)
                .and_then(|s| s.title(&["TITLE"]))
                .as_deref(),
            Some("Fixture")
        );
    }
}
