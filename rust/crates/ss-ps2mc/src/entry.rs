//! Directory entries: 512 bytes each.
//!
//! ```text
//! 0x00 u16  mode (flags below)
//! 0x02 u16  unused
//! 0x04 u32  length: bytes for a file, entries for a folder
//! 0x08 8 B  created (time of day)
//! 0x10 u32  first cluster
//! 0x14 u32  for the "." entry of a folder: index of the folder's own entry
//!           in its parent (the parent's first cluster is at 0x10)
//! 0x18 8 B  modified (time of day)
//! 0x20 u32  attributes
//! 0x24 28 B unused
//! 0x40      name, ended by a zero byte
//! ```
//!
//! An entry is read field by field and written back from the fields: the
//! unused bytes and whatever follows the end of the name become zero. The
//! 3.x code (mymc+) writes entries the same way, and the cards it writes
//! must be byte-identical to ours.

use crate::tod::Tod;

pub(crate) const ENTRY_LEN: usize = 512;
const NAME_AT: usize = 0x40;

pub(crate) const DF_READ: u16 = 0x0001;
pub(crate) const DF_WRITE: u16 = 0x0002;
pub(crate) const DF_EXECUTE: u16 = 0x0004;
pub(crate) const DF_RWX: u16 = DF_READ | DF_WRITE | DF_EXECUTE;
pub(crate) const DF_FILE: u16 = 0x0010;
pub(crate) const DF_DIR: u16 = 0x0020;
/// Set on everything the console creates; its meaning is not documented.
pub(crate) const DF_0400: u16 = 0x0400;
pub(crate) const DF_EXISTS: u16 = 0x8000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Entry {
    pub mode: u16,
    pub unused: u16,
    pub length: u32,
    pub created: Tod,
    pub cluster: u32,
    pub parent_index: u32,
    pub modified: Tod,
    pub attributes: u32,
    /// Up to the first zero byte.
    pub name: Vec<u8>,
}

fn u16_at(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

impl Entry {
    /// Reads an entry from exactly [`ENTRY_LEN`] bytes.
    pub fn parse(bytes: &[u8; ENTRY_LEN]) -> Self {
        let name_area = &bytes[NAME_AT..];
        let end = name_area
            .iter()
            .position(|&byte| byte == 0)
            .unwrap_or(name_area.len());
        Self {
            mode: u16_at(bytes, 0x00),
            unused: u16_at(bytes, 0x02),
            length: u32_at(bytes, 0x04),
            created: Tod::from_bytes(&bytes[0x08..0x10]),
            cluster: u32_at(bytes, 0x10),
            parent_index: u32_at(bytes, 0x14),
            modified: Tod::from_bytes(&bytes[0x18..0x20]),
            attributes: u32_at(bytes, 0x20),
            name: name_area[..end].to_vec(),
        }
    }

    pub fn to_bytes(&self) -> [u8; ENTRY_LEN] {
        let mut bytes = [0u8; ENTRY_LEN];
        bytes[0x00..0x02].copy_from_slice(&self.mode.to_le_bytes());
        bytes[0x02..0x04].copy_from_slice(&self.unused.to_le_bytes());
        bytes[0x04..0x08].copy_from_slice(&self.length.to_le_bytes());
        bytes[0x08..0x10].copy_from_slice(&self.created.to_bytes());
        bytes[0x10..0x14].copy_from_slice(&self.cluster.to_le_bytes());
        bytes[0x14..0x18].copy_from_slice(&self.parent_index.to_le_bytes());
        bytes[0x18..0x20].copy_from_slice(&self.modified.to_bytes());
        bytes[0x20..0x24].copy_from_slice(&self.attributes.to_le_bytes());
        let name = &self.name[..self.name.len().min(ENTRY_LEN - NAME_AT)];
        bytes[NAME_AT..NAME_AT + name.len()].copy_from_slice(name);
        bytes
    }

    pub fn exists(&self) -> bool {
        self.mode & DF_EXISTS != 0
    }

    /// An existing folder (not also marked as a file).
    pub fn is_dir(&self) -> bool {
        self.mode & (DF_FILE | DF_DIR | DF_EXISTS) == DF_DIR | DF_EXISTS
    }

    /// An existing file (not also marked as a folder).
    pub fn is_file(&self) -> bool {
        self.mode & (DF_FILE | DF_DIR | DF_EXISTS) == DF_FILE | DF_EXISTS
    }

    /// A new entry as the console creates it, with both dates set to `now`.
    pub fn new(
        mode: u16,
        length: u32,
        cluster: u32,
        parent_index: u32,
        now: Tod,
        name: &[u8],
    ) -> Self {
        Self {
            mode,
            unused: 0,
            length,
            created: now,
            cluster,
            parent_index,
            modified: now,
            attributes: 0,
            name: name.to_vec(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unused_bytes_and_the_name_tail_are_cleared_when_written() {
        let mut raw = [0xEEu8; ENTRY_LEN];
        raw[NAME_AT..NAME_AT + 4].copy_from_slice(b"SAV\0");
        let entry = Entry::parse(&raw);
        assert_eq!(entry.name, b"SAV");
        let written = entry.to_bytes();
        assert_eq!(&written[0x24..0x40], &[0u8; 28]);
        assert_eq!(written[0x08], 0, "unused byte of the date");
        assert!(written[NAME_AT + 3..].iter().all(|&byte| byte == 0));
        assert_eq!(Entry::parse(&written), entry);
    }

    #[test]
    fn a_name_without_end_byte_fills_the_whole_area() {
        let raw = [b'A'; ENTRY_LEN];
        assert_eq!(Entry::parse(&raw).name.len(), ENTRY_LEN - NAME_AT);
    }
}
