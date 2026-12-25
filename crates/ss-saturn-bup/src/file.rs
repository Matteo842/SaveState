//! One save as a file: the `.bup` format ("Vmem", what Ymir exports and
//! 3.x puts in its backups) and Ymir's own `.ymbup` (`YmBP`, read only:
//! Ymir can import it, neither Ymir nor SaveState writes it by default).
//!
//! `.bup`, all numbers big-endian (Ymir `backup_memory_view.cpp`, from
//! slinga-homebrew Save-Game-Extractor `bup_header.h`):
//!
//! | Offset | Size | Field |
//! |---|---|---|
//! | 00 | 4 | "Vmem" |
//! | 04 | 4 | save id (0) |
//! | 08 | 4 | BUP function call counts (0) |
//! | 0C | 4 | zeros |
//! | 10 | 12 | name, 11 bytes + NUL |
//! | 1C | 11 | comment, 10 bytes + NUL |
//! | 27 | 1 | language |
//! | 28 | 4 | date (minutes since 1980) |
//! | 2C | 4 | data size in bytes |
//! | 30 | 2 | blocks the save used on the backup RAM |
//! | 32 | 2 | zeros |
//! | 34 | 4 | date again (for other tools) |
//! | 38 | 8 | zeros |
//! | 40 | ... | data |
//!
//! `.ymbup`: `YmBP`, name (11), language, comment (10), date and size as
//! little-endian 32-bit numbers, data from 0x22.

use crate::error::BupError;
use crate::header::{COMMENT_LEN, FILENAME_LEN, SaveHeader};

/// Magic of a `.bup` file.
pub const VMEM_MAGIC: [u8; 4] = *b"Vmem";
/// Magic of a `.ymbup` file.
pub const YMBP_MAGIC: [u8; 4] = *b"YmBP";

const VMEM_DATA: usize = 0x40;
const YMBP_DATA: usize = 0x22;

/// A save with its header and data, as exported from a backup RAM.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveFile {
    pub header: SaveHeader,
    pub data: Vec<u8>,
}

impl SaveFile {
    /// Reads a `.bup` or `.ymbup` file. Bytes after the data are ignored,
    /// as Ymir does.
    ///
    /// # Errors
    /// [`BupError::NotASaveFile`] for another magic, [`BupError::Truncated`]
    /// when the file is shorter than its header says.
    pub fn parse(bytes: &[u8]) -> Result<Self, BupError> {
        match bytes.get(..4) {
            Some(magic) if magic == VMEM_MAGIC => Self::parse_vmem(bytes),
            Some(magic) if magic == YMBP_MAGIC => Self::parse_ymbup(bytes),
            _ => Err(BupError::NotASaveFile),
        }
    }

    fn parse_vmem(bytes: &[u8]) -> Result<Self, BupError> {
        need(bytes, VMEM_DATA)?;
        let size = be_u32(bytes, 0x2C);
        let data = data_at(bytes, VMEM_DATA, size)?;
        Ok(Self {
            header: SaveHeader {
                filename: array(&bytes[0x10..0x10 + FILENAME_LEN]),
                comment: array(&bytes[0x1C..0x1C + COMMENT_LEN]),
                language: bytes[0x27],
                date: be_u32(bytes, 0x28),
            },
            data,
        })
    }

    fn parse_ymbup(bytes: &[u8]) -> Result<Self, BupError> {
        need(bytes, YMBP_DATA)?;
        let size = u32::from_le_bytes(array(&bytes[0x1E..0x22]));
        let data = data_at(bytes, YMBP_DATA, size)?;
        Ok(Self {
            header: SaveHeader {
                filename: array(&bytes[0x04..0x04 + FILENAME_LEN]),
                comment: array(&bytes[0x10..0x10 + COMMENT_LEN]),
                language: bytes[0x0F],
                date: u32::from_le_bytes(array(&bytes[0x1A..0x1E])),
            },
            data,
        })
    }

    /// The `.bup` file of this save. `blocks` is the number of blocks the
    /// save takes on the backup RAM it came from (Ymir writes it too).
    ///
    /// # Panics
    /// Never for a save read from a backup RAM: its data is at most 4 MiB.
    pub fn to_vmem(&self, blocks: u16) -> Vec<u8> {
        let size = u32::try_from(self.data.len()).expect("a save is smaller than 4 GiB");
        let mut out = Vec::with_capacity(VMEM_DATA + self.data.len());
        out.extend_from_slice(&VMEM_MAGIC);
        out.extend_from_slice(&[0; 12]);
        out.extend_from_slice(&self.header.filename);
        out.push(0);
        out.extend_from_slice(&self.header.comment);
        out.push(0);
        out.push(self.header.language);
        out.extend_from_slice(&self.header.date.to_be_bytes());
        out.extend_from_slice(&size.to_be_bytes());
        out.extend_from_slice(&blocks.to_be_bytes());
        out.extend_from_slice(&[0; 2]);
        out.extend_from_slice(&self.header.date.to_be_bytes());
        out.extend_from_slice(&[0; 8]);
        debug_assert_eq!(out.len(), VMEM_DATA);
        out.extend_from_slice(&self.data);
        out
    }
}

fn need(bytes: &[u8], length: usize) -> Result<(), BupError> {
    if bytes.len() < length {
        return Err(BupError::Truncated {
            expected: length as u64,
            actual: bytes.len() as u64,
        });
    }
    Ok(())
}

fn data_at(bytes: &[u8], start: usize, size: u32) -> Result<Vec<u8>, BupError> {
    let end = start as u64 + u64::from(size);
    if (bytes.len() as u64) < end {
        return Err(BupError::Truncated {
            expected: end,
            actual: bytes.len() as u64,
        });
    }
    // `end` fits: it is at most the length of `bytes`.
    Ok(bytes[start..start + size as usize].to_vec())
}

pub(crate) fn be_u32(bytes: &[u8], at: usize) -> u32 {
    u32::from_be_bytes(array(&bytes[at..at + 4]))
}

pub(crate) fn array<const N: usize>(bytes: &[u8]) -> [u8; N] {
    let mut out = [0; N];
    out.copy_from_slice(bytes);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> SaveFile {
        SaveFile {
            header: SaveHeader {
                filename: *b"SEGARALLY_0",
                comment: *b"RECORDS\0\0\0",
                language: 1,
                date: 0x00AB_CDEF,
            },
            data: (0..=200).collect(),
        }
    }

    #[test]
    fn vmem_round_trip() {
        let file = sample();
        let bytes = file.to_vmem(5);
        assert_eq!(&bytes[..4], b"Vmem");
        assert_eq!(&bytes[0x10..0x1C], b"SEGARALLY_0\0");
        assert_eq!(&bytes[0x1C..0x27], b"RECORDS\0\0\0\0");
        assert_eq!(bytes[0x27], 1);
        assert_eq!(&bytes[0x28..0x2C], &[0x00, 0xAB, 0xCD, 0xEF]);
        assert_eq!(&bytes[0x2C..0x30], &[0, 0, 0, 201]);
        assert_eq!(&bytes[0x30..0x32], &[0, 5]);
        assert_eq!(&bytes[0x34..0x38], &[0x00, 0xAB, 0xCD, 0xEF]);
        assert_eq!(bytes.len(), 0x40 + 201);
        assert_eq!(SaveFile::parse(&bytes), Ok(file));
    }

    #[test]
    fn ymbup_is_read() {
        let file = sample();
        let mut bytes = b"YmBP".to_vec();
        bytes.extend_from_slice(&file.header.filename);
        bytes.push(file.header.language);
        bytes.extend_from_slice(&file.header.comment);
        bytes.extend_from_slice(&file.header.date.to_le_bytes());
        bytes.extend_from_slice(&201u32.to_le_bytes());
        bytes.extend_from_slice(&file.data);
        assert_eq!(SaveFile::parse(&bytes), Ok(file));
    }

    #[test]
    fn short_or_foreign_files_are_refused() {
        let bytes = sample().to_vmem(5);
        assert_eq!(
            SaveFile::parse(&bytes[..bytes.len() - 1]),
            Err(BupError::Truncated {
                expected: 0x40 + 201,
                actual: 0x40 + 200
            })
        );
        assert!(matches!(
            SaveFile::parse(&bytes[..0x20]),
            Err(BupError::Truncated { .. })
        ));
        assert_eq!(SaveFile::parse(b"PK\x03\x04"), Err(BupError::NotASaveFile));
        assert_eq!(SaveFile::parse(b""), Err(BupError::NotASaveFile));
        // Extra bytes after the data are ignored (Ymir does the same).
        let mut longer = bytes.clone();
        longer.extend_from_slice(b"junk");
        assert_eq!(SaveFile::parse(&longer), SaveFile::parse(&bytes));
    }
}
