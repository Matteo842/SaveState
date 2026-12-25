//! A Saturn backup RAM image: the internal one (`bup-int.bin`, 32 KiB) or
//! an external cartridge (`bup-ext-*.bin`, 4 to 32 Mbit), as the Saturn
//! BIOS and Ymir write it (Ymir `libs/ymir-core/src/ymir/sys/backup_ram.cpp`).
//!
//! The memory is cut into blocks (64 bytes inside the console, 512 or 1024
//! on a cartridge):
//!
//! - block 0: `BackUpRam Format` repeated; block 1: zeros;
//! - the first block of a save: `80 00 00 00`, name (11 bytes), language,
//!   comment (10 bytes), date and data size (big-endian), then from 0x22
//!   the block list: the other blocks of the save as 16-bit numbers and a
//!   `0000` at the end, then the data;
//! - every other block of the save: 4 reserved bytes, then more block list
//!   or data. A list too long for the first block goes on in the next
//!   blocks of the save, in list order.
//!
//! An image may be "interleaved": twice the size, the real bytes at odd
//! offsets and `FF` at even ones (how the bus sees the memory). Ymir reads
//! both; an interleaved image is written back interleaved.
//!
//! Everything is checked when the image is opened. A save whose block list
//! is broken (blocks out of range, used twice, too few for its size) is
//! listed in [`BackupRam::damaged`]; it cannot be exported, and no save is
//! written into a backup RAM that has one.

use crate::error::BupError;
use crate::file::{SaveFile, array, be_u32};
use crate::header::{COMMENT_LEN, FILENAME_LEN, SaveHeader};

/// The text that fills block 0, 16 bytes repeated.
pub const FORMAT_TEXT: [u8; 16] = *b"BackUpRam Format";

/// Bytes at the start of a save's first block before its block list:
/// in-use flag (4), name (11), language (1), comment (10), date (4), size (4).
const FIRST_BLOCK_HEADER: usize = 0x22;
/// The 4 reserved bytes at the start of every other block.
const RESERVED: usize = 4;

/// The sizes Ymir accepts, with their block size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Capacity {
    /// 256 Kbit, inside the console (`bup-int.bin`).
    Internal,
    /// 4 Mbit cartridge (`bup-ext-4M.bin`).
    External4Mbit,
    /// 8 Mbit cartridge (`bup-ext-8M.bin`).
    External8Mbit,
    /// 16 Mbit cartridge (`bup-ext-16M.bin`).
    External16Mbit,
    /// 32 Mbit cartridge (`bup-ext-32M.bin`).
    External32Mbit,
}

impl Capacity {
    pub const ALL: [Self; 5] = [
        Self::Internal,
        Self::External4Mbit,
        Self::External8Mbit,
        Self::External16Mbit,
        Self::External32Mbit,
    ];

    /// Size of the memory in bytes (not interleaved).
    pub fn bytes(self) -> usize {
        match self {
            Self::Internal => 32 * 1024,
            Self::External4Mbit => 512 * 1024,
            Self::External8Mbit => 1024 * 1024,
            Self::External16Mbit => 2 * 1024 * 1024,
            Self::External32Mbit => 4 * 1024 * 1024,
        }
    }

    pub fn block_size(self) -> usize {
        match self {
            Self::Internal => 64,
            Self::External4Mbit | Self::External8Mbit | Self::External16Mbit => 512,
            Self::External32Mbit => 1024,
        }
    }

    pub fn total_blocks(self) -> usize {
        self.bytes() / self.block_size()
    }

    fn of_size(bytes: usize) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|capacity| capacity.bytes() == bytes)
    }
}

/// One save on the backup RAM.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveEntry {
    header: SaveHeader,
    size: u32,
    blocks: Vec<u16>,
}

impl SaveEntry {
    pub fn header(&self) -> &SaveHeader {
        &self.header
    }

    /// See [`SaveHeader::name`].
    pub fn name(&self) -> String {
        self.header.name()
    }

    /// Size of the data in bytes.
    pub fn size(&self) -> u32 {
        self.size
    }

    /// The blocks of the save, the first one (with the header) first.
    pub fn blocks(&self) -> &[u16] {
        &self.blocks
    }

    /// Blocks taken on the backup RAM (written into `.bup` files).
    ///
    /// # Panics
    /// Never: a backup RAM has at most 4096 blocks.
    pub fn block_count(&self) -> u16 {
        u16::try_from(self.blocks.len()).expect("at most 4096 blocks")
    }
}

/// A block that starts like a save but cannot be read as one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DamagedEntry {
    /// The block with the save header.
    pub block: u16,
    /// The name in that header (3.x text), possibly garbage.
    pub name: String,
    /// What is wrong, for the log.
    pub problem: String,
}

/// What [`BackupRam::import`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Imported {
    /// The save was not on the backup RAM.
    Added,
    /// A save with the same name was replaced.
    Replaced,
}

/// A backup RAM image in memory. Nothing is written to disk: the caller
/// reads the file and writes [`BackupRam::into_image`] back in one step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupRam {
    /// The memory, not interleaved.
    data: Vec<u8>,
    interleaved: bool,
    capacity: Capacity,
    saves: Vec<SaveEntry>,
    damaged: Vec<DamagedEntry>,
}

impl BackupRam {
    /// Reads a backup RAM image and checks every save on it.
    ///
    /// # Errors
    /// [`BupError::UnknownSize`] or [`BupError::NotFormatted`]. Damaged
    /// saves are not an error here: see [`BackupRam::damaged`].
    pub fn open(image: Vec<u8>) -> Result<Self, BupError> {
        let length = image.len() as u64;
        // As Ymir `CheckInterleaved`: every even byte is FF. A plain image
        // never passes, its first byte is the 'B' of the format text.
        let interleaved = image.len() >= 2 && image.iter().step_by(2).all(|&byte| byte == 0xFF);
        let data = if interleaved {
            image.into_iter().skip(1).step_by(2).collect()
        } else {
            image
        };
        let capacity = Capacity::of_size(data.len()).ok_or(BupError::UnknownSize(length))?;
        Self::from_data(data, interleaved, capacity)
    }

    /// A freshly formatted backup RAM (what Ymir writes for a new file).
    pub fn formatted(capacity: Capacity, interleaved: bool) -> Self {
        let mut data = vec![0; capacity.bytes()];
        for (index, byte) in data[..capacity.block_size()].iter_mut().enumerate() {
            *byte = FORMAT_TEXT[index % FORMAT_TEXT.len()];
        }
        Self {
            data,
            interleaved,
            capacity,
            saves: Vec::new(),
            damaged: Vec::new(),
        }
    }

    fn from_data(data: Vec<u8>, interleaved: bool, capacity: Capacity) -> Result<Self, BupError> {
        let block_size = capacity.block_size();
        let header_ok = data[..block_size]
            .iter()
            .enumerate()
            .all(|(index, &byte)| byte == FORMAT_TEXT[index % FORMAT_TEXT.len()])
            && data[block_size..2 * block_size]
                .iter()
                .all(|&byte| byte == 0);
        if !header_ok {
            return Err(BupError::NotFormatted);
        }
        let (saves, damaged) = scan(&data, capacity);
        Ok(Self {
            data,
            interleaved,
            capacity,
            saves,
            damaged,
        })
    }

    /// The image to write back to the file, interleaved if it was.
    pub fn into_image(self) -> Vec<u8> {
        if self.interleaved {
            self.data
                .into_iter()
                .flat_map(|byte| [0xFF, byte])
                .collect()
        } else {
            self.data
        }
    }

    pub fn capacity(&self) -> Capacity {
        self.capacity
    }

    pub fn is_interleaved(&self) -> bool {
        self.interleaved
    }

    /// The saves, in block order (the order 3.x and Ymir list them).
    pub fn saves(&self) -> &[SaveEntry] {
        &self.saves
    }

    /// Save headers whose save cannot be read.
    pub fn damaged(&self) -> &[DamagedEntry] {
        &self.damaged
    }

    /// Blocks not used by any save.
    pub fn free_blocks(&self) -> usize {
        self.capacity.total_blocks() - 2 - self.saves.iter().map(|s| s.blocks.len()).sum::<usize>()
    }

    /// The first save named `name` (see [`SaveHeader::name`]).
    pub fn find(&self, name: &str) -> Option<&SaveEntry> {
        self.saves.iter().find(|save| save.name() == name)
    }

    /// The header and data of the save `name`.
    ///
    /// # Errors
    /// [`BupError::SaveNotFound`], or [`BupError::Damaged`] when the only
    /// header with that name belongs to a damaged save.
    pub fn export(&self, name: &str) -> Result<SaveFile, BupError> {
        Ok(self.entry(name)?.1)
    }

    /// The save `name` as a `.bup` file (what 3.x puts in a backup).
    ///
    /// # Errors
    /// As [`BackupRam::export`].
    pub fn export_vmem(&self, name: &str) -> Result<Vec<u8>, BupError> {
        let (blocks, file) = self.entry(name)?;
        Ok(file.to_vmem(blocks))
    }

    fn entry(&self, name: &str) -> Result<(u16, SaveFile), BupError> {
        if let Some(save) = self.find(name) {
            return Ok((
                save.block_count(),
                SaveFile {
                    header: save.header.clone(),
                    data: read_data(&self.data, self.capacity.block_size(), save),
                },
            ));
        }
        if let Some(damaged) = self.damaged.iter().find(|entry| entry.name == name) {
            return Err(BupError::Damaged(format!(
                "save {name:?} at block {}: {}",
                damaged.block, damaged.problem
            )));
        }
        Err(BupError::SaveNotFound(name.to_owned()))
    }

    /// Writes `file` into the backup RAM. A save with the same name is
    /// replaced when `overwrite` is set; it keeps its blocks (in their
    /// order) and its name bytes, more blocks are taken from the free
    /// ones, lowest first, as Ymir does.
    ///
    /// The new image is read back and checked before it replaces this
    /// one: every other save and every byte outside the save's blocks are
    /// unchanged, and the save reads back as `file`.
    ///
    /// # Errors
    /// [`BupError::Damaged`] (some save on the backup RAM is damaged),
    /// [`BupError::NoName`], [`BupError::SaveExists`], [`BupError::NoSpace`],
    /// [`BupError::WriteCheck`]. The backup RAM is then unchanged.
    pub fn import(&mut self, file: &SaveFile, overwrite: bool) -> Result<Imported, BupError> {
        if let Some(damaged) = self.damaged.first() {
            return Err(BupError::Damaged(format!(
                "save {:?} at block {}: {}",
                damaged.name, damaged.block, damaged.problem
            )));
        }
        let name = file.header.name();
        if name.is_empty() {
            return Err(BupError::NoName);
        }
        let existing = self.saves.iter().position(|save| save.name() == name);
        if existing.is_some() && !overwrite {
            return Err(BupError::SaveExists(name));
        }

        let block_size = self.capacity.block_size();
        let total = self.capacity.total_blocks();
        let needed = blocks_needed(file.data.len(), block_size);
        let mut used = vec![false; total];
        used[0] = true;
        used[1] = true;
        for save in &self.saves {
            for &block in &save.blocks {
                used[usize::from(block)] = true;
            }
        }
        let old_blocks: Vec<u16> = existing.map_or_else(Vec::new, |i| self.saves[i].blocks.clone());
        let mut blocks: Vec<u16> = old_blocks.iter().copied().take(needed).collect();
        let free: Vec<u16> = (2..total)
            .filter(|&block| !used[block])
            .filter_map(|block| u16::try_from(block).ok())
            .collect();
        let available = old_blocks.len() + free.len();
        if available < needed {
            return Err(BupError::NoSpace {
                needed: needed as u64,
                available: available as u64,
            });
        }
        blocks.extend(free.iter().copied().take(needed - blocks.len()));

        let mut header = file.header.clone();
        if let Some(index) = existing {
            // The game looks its save up by these exact bytes; a 3.x
            // backup may hold them with the trailing spaces removed.
            header.filename = self.saves[index].header.filename;
        }
        let mut data = self.data.clone();
        write_save(&mut data, block_size, &blocks, &header, &file.data);
        // Blocks the old save no longer needs are cleared (3.x clears them
        // too; Ymir leaves the old bytes in them).
        for &block in old_blocks.iter().skip(needed) {
            let base = usize::from(block) * block_size;
            data[base..base + block_size].fill(0);
        }

        let expected = SaveFile {
            header,
            data: file.data.clone(),
        };
        let checked = self.check_written(data, &blocks, &old_blocks, &expected)?;
        *self = checked;
        Ok(if existing.is_some() {
            Imported::Replaced
        } else {
            Imported::Added
        })
    }

    /// Reads `data` back as a backup RAM and compares it with `self`.
    fn check_written(
        &self,
        data: Vec<u8>,
        new_blocks: &[u16],
        old_blocks: &[u16],
        expected: &SaveFile,
    ) -> Result<Self, BupError> {
        let fail = |detail: String| BupError::WriteCheck(detail);
        let block_size = self.capacity.block_size();
        let mut touched = vec![false; self.capacity.total_blocks()];
        for &block in new_blocks.iter().chain(old_blocks) {
            touched[usize::from(block)] = true;
        }
        for (block, touched) in touched.into_iter().enumerate() {
            let range = block * block_size..(block + 1) * block_size;
            if !touched && data[range.clone()] != self.data[range] {
                return Err(fail(format!("block {block} changed")));
            }
        }
        let written = Self::from_data(data, self.interleaved, self.capacity)
            .map_err(|error| fail(error.to_string()))?;
        if let Some(damaged) = written.damaged.first() {
            return Err(fail(format!(
                "block {}: {}",
                damaged.block, damaged.problem
            )));
        }
        let target = new_blocks[0];
        let replaced = old_blocks.first().copied();
        for save in &self.saves {
            if Some(save.blocks[0]) == replaced {
                continue;
            }
            let same = written.saves.iter().find(|s| s.blocks[0] == save.blocks[0]);
            let unchanged = same.is_some_and(|other| {
                other == save
                    && read_data(&written.data, block_size, other)
                        == read_data(&self.data, block_size, save)
            });
            if !unchanged {
                return Err(fail(format!("save at block {} changed", save.blocks[0])));
            }
        }
        let others = self.saves.len() - usize::from(replaced.is_some());
        let Some(new) = written.saves.iter().find(|save| save.blocks[0] == target) else {
            return Err(fail("the new save is not listed".to_owned()));
        };
        if written.saves.len() != others + 1
            || new.blocks != new_blocks
            || new.header != expected.header
            || read_data(&written.data, block_size, new) != expected.data
        {
            return Err(fail(
                "the new save does not read back as written".to_owned(),
            ));
        }
        Ok(written)
    }
}

/// The fewest blocks that hold the header, the block list (one entry per
/// block, the last one `0000`) and `size` bytes of data: every block gives
/// `block_size - 4` bytes. Same count as Ymir `Import` and 3.x.
fn blocks_needed(size: usize, block_size: usize) -> usize {
    (size + FIRST_BLOCK_HEADER - RESERVED).div_ceil(block_size - RESERVED - 2)
}

fn be_u16(data: &[u8], at: usize) -> u16 {
    u16::from_be_bytes([data[at], data[at + 1]])
}

/// Every save header on the backup RAM, in block order, as Ymir
/// `RebuildFileList`: a block whose first 4 bytes are `80 00 00 00`.
fn scan(data: &[u8], capacity: Capacity) -> (Vec<SaveEntry>, Vec<DamagedEntry>) {
    let block_size = capacity.block_size();
    let total = capacity.total_blocks();
    // Ymir and 3.x skip a header with a size this large.
    let size_limit = data.len() - 2 * block_size;
    let mut saves = Vec::new();
    let mut damaged = Vec::new();
    for block in 2..total {
        let at = block * block_size;
        if data[at] & 0x80 == 0 || data[at + 1..at + 4] != [0, 0, 0] {
            continue;
        }
        let header = SaveHeader {
            filename: array(&data[at + 0x04..at + 0x04 + FILENAME_LEN]),
            comment: array(&data[at + 0x10..at + 0x10 + COMMENT_LEN]),
            language: data[at + 0x0F],
            date: be_u32(data, at + 0x1A),
        };
        let size = be_u32(data, at + 0x1E);
        let block_number = u16::try_from(block).unwrap_or(u16::MAX);
        let name = header.name();
        let mut problem = |problem: String| {
            damaged.push(DamagedEntry {
                block: block_number,
                name: name.clone(),
                problem,
            });
        };
        if size as usize >= size_limit {
            problem(format!("data size {size} is larger than the backup RAM"));
            continue;
        }
        match block_list(data, block_size, total, block_number) {
            Err(detail) => problem(detail),
            Ok(blocks) if blocks_needed(size as usize, block_size) > blocks.len() => {
                problem(format!("{} blocks cannot hold {size} bytes", blocks.len()));
            }
            Ok(blocks) => saves.push(SaveEntry {
                header,
                size,
                blocks,
            }),
        }
    }

    // A block in two saves: at least one of them is wrong, and nobody can
    // tell which. Both are set aside.
    let mut owner: Vec<Option<usize>> = vec![None; total];
    let mut crossed = vec![false; saves.len()];
    for (index, save) in saves.iter().enumerate() {
        for &block in &save.blocks {
            match owner[usize::from(block)] {
                Some(other) => {
                    crossed[other] = true;
                    crossed[index] = true;
                }
                None => owner[usize::from(block)] = Some(index),
            }
        }
    }
    let mut kept = Vec::new();
    for (save, crossed) in saves.into_iter().zip(crossed) {
        if crossed {
            damaged.push(DamagedEntry {
                block: save.blocks[0],
                name: save.name(),
                problem: "shares blocks with another save".to_owned(),
            });
        } else {
            kept.push(save);
        }
    }
    damaged.sort_by_key(|entry| entry.block);
    (kept, damaged)
}

/// The block list of the save starting at `start`, `start` first, as Ymir
/// `ReadBlockList` reads it, but every entry is checked: a number out of
/// range or a block given twice is an error (Ymir stops there and keeps
/// the list read so far).
fn block_list(
    data: &[u8],
    block_size: usize,
    total: usize,
    start: u16,
) -> Result<Vec<u16>, String> {
    let mut list = vec![start];
    let mut seen = vec![false; total];
    seen[usize::from(start)] = true;
    let mut at = usize::from(start) * block_size + FIRST_BLOCK_HEADER;
    let mut next_block = 1;
    loop {
        let next = be_u16(data, at);
        if next == 0 {
            return Ok(list);
        }
        let index = usize::from(next);
        if index < 2 || index >= total {
            return Err(format!("the block list points to block {next}"));
        }
        if seen[index] {
            return Err(format!("the block list has block {next} twice"));
        }
        seen[index] = true;
        list.push(next);
        at += 2;
        if at.is_multiple_of(block_size) {
            // The list goes on in the next block of the save.
            let Some(&block) = list.get(next_block) else {
                return Err("the block list runs past its blocks".to_owned());
            };
            at = usize::from(block) * block_size + RESERVED;
            next_block += 1;
        }
    }
}

/// The data of a checked save, as Ymir `BuildFile`: the block list is
/// skipped (one entry per block), then the data is read in list order.
fn read_data(data: &[u8], block_size: usize, save: &SaveEntry) -> Vec<u8> {
    let mut out = Vec::with_capacity(save.size as usize);
    let mut list_left = save.blocks.len() * 2;
    let mut left = save.size as usize;
    for (index, &block) in save.blocks.iter().enumerate() {
        if left == 0 {
            break;
        }
        let base = usize::from(block) * block_size;
        let end = base + block_size;
        let mut from = base
            + if index == 0 {
                FIRST_BLOCK_HEADER
            } else {
                RESERVED
            };
        let skip = list_left.min(end - from);
        list_left -= skip;
        from += skip;
        let take = (end - from).min(left);
        out.extend_from_slice(&data[from..from + take]);
        left -= take;
    }
    out
}

/// Writes a save into `blocks` (enough of them, the first gets the
/// header), as Ymir `Import`. The reserved bytes of the other blocks are
/// set to zero (Ymir leaves them, the BIOS and 3.x write zeros), and the
/// rest of the last block is zero.
fn write_save(
    data: &mut [u8],
    block_size: usize,
    blocks: &[u16],
    header: &SaveHeader,
    payload: &[u8],
) {
    let mut stream: Vec<u8> = Vec::with_capacity(blocks.len() * 2 + payload.len());
    for &block in &blocks[1..] {
        stream.extend_from_slice(&block.to_be_bytes());
    }
    stream.extend_from_slice(&[0, 0]);
    stream.extend_from_slice(payload);
    let size = u32::try_from(payload.len()).unwrap_or(u32::MAX);

    let mut rest = stream.as_slice();
    for (index, &block) in blocks.iter().enumerate() {
        let base = usize::from(block) * block_size;
        let end = base + block_size;
        let mut at = base + RESERVED;
        data[base..at].copy_from_slice(&[if index == 0 { 0x80 } else { 0 }, 0, 0, 0]);
        if index == 0 {
            data[at..at + FILENAME_LEN].copy_from_slice(&header.filename);
            data[base + 0x0F] = header.language;
            data[base + 0x10..base + 0x10 + COMMENT_LEN].copy_from_slice(&header.comment);
            data[base + 0x1A..base + 0x1E].copy_from_slice(&header.date.to_be_bytes());
            data[base + 0x1E..base + 0x22].copy_from_slice(&size.to_be_bytes());
            at = base + FIRST_BLOCK_HEADER;
        }
        let take = rest.len().min(end - at);
        data[at..at + take].copy_from_slice(&rest[..take]);
        rest = &rest[take..];
        data[at + take..end].fill(0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn block_counts_match_ymir() {
        // Ymir: the loop in `Import` (header 30 bytes, 2 bytes of block
        // list per block, block_size - 4 bytes per block).
        fn ymir(size: usize, block_size: usize) -> usize {
            let data_size = block_size - 4;
            let mut remaining = size + 30;
            let mut blocks = 0;
            while remaining > 0 {
                blocks += 1;
                remaining += 2;
                remaining = remaining.saturating_sub(data_size);
            }
            blocks
        }
        for block_size in [64, 512, 1024] {
            for size in 0..5000 {
                assert_eq!(
                    blocks_needed(size, block_size),
                    ymir(size, block_size),
                    "{size}"
                );
            }
        }
    }

    #[test]
    fn formatted_image_opens_empty() {
        for capacity in Capacity::ALL {
            for interleaved in [false, true] {
                let image = BackupRam::formatted(capacity, interleaved).into_image();
                assert_eq!(image.len(), capacity.bytes() << u8::from(interleaved));
                let ram = BackupRam::open(image).unwrap();
                assert_eq!(ram.capacity(), capacity);
                assert_eq!(ram.is_interleaved(), interleaved);
                assert_eq!(ram.saves(), &[]);
                assert_eq!(ram.free_blocks(), capacity.total_blocks() - 2);
            }
        }
    }
}
