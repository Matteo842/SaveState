//! Saturn backup RAM images (`bup-int.bin` and `bup-ext-*.bin` of Ymir),
//! written from the format as the Saturn BIOS and Ymir write it. Only what
//! SaveState needs:
//!
//! - [`BackupRam::saves`]: the saves on the backup RAM;
//! - [`BackupRam::export_vmem`]: one save as a `.bup` file (backup);
//! - [`BackupRam::import`]: put one save back, replacing the old one
//!   (restore), with [`SaveFile::parse`] to read a `.bup` or `.ymbup`.
//!
//! The crate works on the whole image in memory and does no file I/O: the
//! caller reads the file and writes [`BackupRam::into_image`] back in one
//! step, so a failed restore never leaves a half-written file. An import
//! is read back and checked in memory before it is kept.
//!
//! `tests/parity_3x.rs` compares the listing, the `.bup` files and the
//! imports with what SaveState 3.x does on the same synthetic images; every
//! intended difference from 3.x is named in a `differs_from_3x_*` test.

mod error;
mod file;
mod header;
mod ram;

pub use error::BupError;
pub use file::{SaveFile, VMEM_MAGIC, YMBP_MAGIC};
pub use header::{COMMENT_LEN, FILENAME_LEN, SaveHeader, text_3x};
pub use ram::{BackupRam, Capacity, DamagedEntry, FORMAT_TEXT, Imported, SaveEntry};
