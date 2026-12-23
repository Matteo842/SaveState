//! FATX, the filesystem of the original Xbox hard disk, read through guest
//! offsets. Port of 3.x `xemu_lab/fatx.py` (the parts SaveState uses).
//!
//! Every walk is bounded: cluster chains stop on a cycle or after as many
//! clusters as the partition has, and a directory is listed once even if
//! the tree loops back to it.

use std::collections::HashSet;
use std::ops::ControlFlow;

use crate::error::{Error, Result};
use crate::qcow2::BlockDevice;

pub const SECTOR_SIZE: u64 = 0x200;
pub const HEADER_SIZE: u64 = 0x1000;
pub const PAGE_SIZE: u64 = 0x1000;
pub const DIRENT_SIZE: u64 = 0x40;
const DIRENT_LEN: usize = 0x40;
pub const MAX_NAME: u8 = 42;
const FATX16_CLUSTER_LIMIT: u64 = 0xFFF0;

pub const DIRENT_NEVER_USED: u8 = 0x00;
pub const DIRENT_DELETED: u8 = 0xE5;
pub const DIRENT_END: u8 = 0xFF;
pub const DIRECTORY_ATTRIBUTE: u8 = 0x10;

/// One area of the retail Xbox disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Region {
    pub name: &'static str,
    pub offset: u64,
    pub size: u64,
    pub is_fatx: bool,
}

impl Region {
    pub fn end(&self) -> u64 {
        self.offset + self.size
    }

    pub fn contains(&self, guest_offset: u64) -> bool {
        self.offset <= guest_offset && guest_offset < self.end()
    }
}

/// Fixed retail layout (same table as 3.x). Partition E holds the saves.
pub const XBOX_REGIONS: [Region; 6] = [
    Region {
        name: "CONFIG",
        offset: 0x0000_0000,
        size: 0x0008_0000,
        is_fatx: false,
    },
    Region {
        name: "X",
        offset: 0x0008_0000,
        size: 0x2EE0_0000,
        is_fatx: true,
    },
    Region {
        name: "Y",
        offset: 0x2EE8_0000,
        size: 0x2EE0_0000,
        is_fatx: true,
    },
    Region {
        name: "Z",
        offset: 0x5DC8_0000,
        size: 0x2EE0_0000,
        is_fatx: true,
    },
    Region {
        name: "C",
        offset: 0x8CA8_0000,
        size: 0x1F40_0000,
        is_fatx: true,
    },
    Region {
        name: "E",
        offset: 0xABE8_0000,
        size: 0x1_312D_6000,
        is_fatx: true,
    },
];

/// The region called `name` (any case), as 3.x `get_region`.
pub fn region(name: &str) -> Option<Region> {
    let upper = name.to_uppercase();
    XBOX_REGIONS
        .iter()
        .copied()
        .find(|region| region.name == upper)
}

/// Python `str.casefold()` for the names a FATX entry can hold (Latin-1):
/// lower case, plus the two letters whose fold differs (`ß` and `µ`).
pub fn casefold(text: &str) -> String {
    let mut folded = String::with_capacity(text.len());
    for character in text.chars().flat_map(char::to_lowercase) {
        match character {
            'ß' => folded.push_str("ss"),
            'µ' => folded.push('μ'),
            other => folded.push(other),
        }
    }
    folded
}

/// A title id directory name: exactly 8 hexadecimal digits.
pub fn is_title_id_name(name: &str) -> bool {
    name.len() == 8 && name.bytes().all(|byte| byte.is_ascii_hexdigit())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FatxHeader {
    pub serial_number: u32,
    pub sectors_per_cluster: u32,
    pub cluster_size: u64,
    pub root_dir_first_cluster: u64,
    pub max_clusters: u64,
    pub data_cluster_count: u64,
    pub fat_entry_size: u64,
    pub fat_size: u64,
    pub fat_offset: u64,
    pub file_area_offset: u64,
}

impl FatxHeader {
    pub fn is_fat16(&self) -> bool {
        self.fat_entry_size == 2
    }

    pub fn last_cluster_marker(&self) -> u64 {
        if self.is_fat16() { 0xFFFF } else { 0xFFFF_FFFF }
    }

    pub fn reserved_cluster_start(&self) -> u64 {
        if self.is_fat16() { 0xFFF0 } else { 0xFFFF_FFF0 }
    }

    /// First FAT value that ends a chain.
    pub fn end_of_chain_start(&self) -> u64 {
        if self.is_fat16() { 0xFFF8 } else { 0xFFFF_FFF8 }
    }
}

/// A directory entry as stored (64 bytes) and where it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirectoryEntry {
    /// Decoded as Latin-1, as 3.x.
    pub name: String,
    pub attributes: u8,
    pub first_cluster: u64,
    pub file_size: u64,
    pub guest_offset: u64,
    pub directory_cluster: u64,
    pub raw: Vec<u8>,
}

impl DirectoryEntry {
    pub fn is_directory(&self) -> bool {
        self.attributes & DIRECTORY_ATTRIBUTE != 0
    }
}

/// An entry met while walking a tree, with its path from the start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeEntry {
    pub path: String,
    pub entry: DirectoryEntry,
}

/// A title id folder under `UDATA` or `TDATA`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameDirectory {
    pub area: String,
    pub title_id: String,
    pub entry: DirectoryEntry,
}

/// One FATX partition. Holds no device: every method takes the device, so
/// the same device can be read and written in between.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Volume {
    pub partition: Region,
    pub header: FatxHeader,
}

fn bounds(message: impl Into<String>) -> Error {
    Error::FatxBounds(message.into())
}

fn format(message: impl Into<String>) -> Error {
    Error::FatxFormat(message.into())
}

fn le_u32(data: &[u8], at: usize) -> u32 {
    let mut bytes = [0u8; 4];
    bytes.copy_from_slice(&data[at..at + 4]);
    u32::from_le_bytes(bytes)
}

fn is_valid_name(name: &[u8]) -> bool {
    if name.is_empty() || name == b"." || name == b".." {
        return false;
    }
    name.iter()
        .all(|&byte| byte >= 0x20 && !b"\"*+,/:;<=>?\\|".contains(&byte))
}

fn latin1(bytes: &[u8]) -> String {
    bytes.iter().map(|&byte| char::from(byte)).collect()
}

/// What [`Volume::for_each_entry`] calls for each entry.
pub type EntryVisitor<'a> =
    dyn FnMut(&mut dyn BlockDevice, DirectoryEntry) -> Result<ControlFlow<()>> + 'a;

impl Volume {
    /// Opens the partition called `name` (`E` for the saves).
    ///
    /// # Errors
    /// Unknown or non-FATX region, or see [`Volume::open`].
    pub fn open_partition(device: &mut dyn BlockDevice, name: &str) -> Result<Self> {
        let partition =
            region(name).ok_or_else(|| Error::Value(format!("Unknown Xbox region: {name}")))?;
        Self::open(device, partition)
    }

    /// Reads the FATX header of `partition` and works out the FAT layout.
    ///
    /// # Errors
    /// The partition does not fit the disk, has no FATX magic, or its
    /// header is not valid.
    pub fn open(device: &mut dyn BlockDevice, partition: Region) -> Result<Self> {
        if !partition.is_fatx {
            return Err(Error::Value(format!(
                "{} is not a FATX partition",
                partition.name
            )));
        }
        if partition.end() > device.size() {
            return Err(bounds(format!(
                "Partition {} extends beyond guest disk",
                partition.name
            )));
        }
        let raw = device.read_at(partition.offset, HEADER_SIZE)?;
        if &raw[..4] != b"FATX" {
            return Err(format(format!(
                "Missing FATX magic in {} @ 0x{:x}",
                partition.name, partition.offset
            )));
        }
        let serial_number = le_u32(&raw, 4);
        let sectors_per_cluster = le_u32(&raw, 8);
        let root_cluster = u64::from(le_u32(&raw, 12));
        if sectors_per_cluster == 0 || !sectors_per_cluster.is_power_of_two() {
            return Err(format(format!(
                "Invalid SectorsPerCluster: {sectors_per_cluster}"
            )));
        }
        if sectors_per_cluster > 0x80 {
            return Err(format(format!(
                "SectorsPerCluster too large: {sectors_per_cluster}"
            )));
        }

        let cluster_size = u64::from(sectors_per_cluster) * SECTOR_SIZE;
        let data_clusters = partition.size / cluster_size;
        let max_clusters = data_clusters + 1;
        let fat_entry_size = if max_clusters < FATX16_CLUSTER_LIMIT {
            2
        } else {
            4
        };
        let fat_size = (max_clusters * fat_entry_size).next_multiple_of(PAGE_SIZE);
        let fat_offset = partition.offset + HEADER_SIZE;
        let file_area_offset = fat_offset + fat_size;
        // Signed, as Python: a FAT larger than the partition gives a
        // negative count, reported by the checks below.
        let data_cluster_count = (i128::from(partition.end()) - i128::from(file_area_offset))
            .div_euclid(i128::from(cluster_size));
        if root_cluster < 1 || i128::from(root_cluster) > data_cluster_count {
            return Err(format(format!(
                "RootDirFirstCluster out of range: {root_cluster}"
            )));
        }
        let data_cluster_count = u64::try_from(data_cluster_count)
            .ok()
            .filter(|&count| count > 0)
            .ok_or_else(|| format("FAT occupies the entire partition"))?;

        Ok(Self {
            partition,
            header: FatxHeader {
                serial_number,
                sectors_per_cluster,
                cluster_size,
                root_dir_first_cluster: root_cluster,
                max_clusters,
                data_cluster_count,
                fat_entry_size,
                fat_size,
                fat_offset,
                file_area_offset,
            },
        })
    }

    /// The FAT value of a cluster.
    ///
    /// # Errors
    /// Out of the FAT, or the device read failed.
    pub fn read_fat_entry(&self, device: &mut dyn BlockDevice, cluster: u64) -> Result<u64> {
        let offset = self.fat_entry_offset(cluster)?;
        let raw = device.read_at(offset, self.header.fat_entry_size)?;
        Ok(raw
            .iter()
            .rev()
            .fold(0u64, |value, &byte| (value << 8) | u64::from(byte)))
    }

    /// Guest offset of a data cluster.
    ///
    /// # Errors
    /// Not a data cluster of this partition.
    pub fn cluster_offset(&self, cluster: u64) -> Result<u64> {
        if cluster < 1 || cluster > self.header.data_cluster_count {
            return Err(bounds(format!("Data cluster out of range: {cluster}")));
        }
        let offset = self.header.file_area_offset + (cluster - 1) * self.header.cluster_size;
        if offset + self.header.cluster_size > self.partition.end() {
            return Err(bounds(format!(
                "Cluster {cluster} beyond partition {}",
                self.partition.name
            )));
        }
        Ok(offset)
    }

    /// The data cluster holding a guest offset, if any.
    pub fn cluster_for_offset(&self, guest_offset: u64) -> Option<u64> {
        if !self.partition.contains(guest_offset) || guest_offset < self.header.file_area_offset {
            return None;
        }
        let cluster = (guest_offset - self.header.file_area_offset) / self.header.cluster_size + 1;
        (cluster <= self.header.data_cluster_count).then_some(cluster)
    }

    /// Reads a data cluster.
    ///
    /// # Errors
    /// See [`Volume::cluster_offset`] and the device read.
    pub fn read_cluster(&self, device: &mut dyn BlockDevice, cluster: u64) -> Result<Vec<u8>> {
        let offset = self.cluster_offset(cluster)?;
        device.read_at(offset, self.header.cluster_size)
    }

    /// The clusters of a chain, in order. Stops with an error on a cycle,
    /// an out-of-range link, a free entry or a reserved marker.
    ///
    /// # Errors
    /// See above.
    pub fn get_chain(&self, device: &mut dyn BlockDevice, first_cluster: u64) -> Result<Vec<u64>> {
        let count = self.header.data_cluster_count;
        if first_cluster < 1 || first_cluster > count {
            return Err(bounds(format!(
                "First cluster out of range: {first_cluster}"
            )));
        }
        let limit = count;
        let mut chain = Vec::new();
        let mut seen = HashSet::new();
        let mut current = first_cluster;
        loop {
            if seen.contains(&current) {
                return Err(format(format!("FAT cycle detected at cluster {current}")));
            }
            if current < 1 || current > count {
                return Err(bounds(format!("FAT chain points out of range: {current}")));
            }
            if chain.len() as u64 >= limit {
                return Err(format(format!(
                    "FAT chain exceeds limit of {limit} clusters"
                )));
            }
            seen.insert(current);
            chain.push(current);
            let next = self.read_fat_entry(device, current)?;
            if next == 0 {
                return Err(format(format!("FAT chain broken after cluster {current}")));
            }
            if next >= self.header.end_of_chain_start() {
                break;
            }
            if next >= self.header.reserved_cluster_start() {
                return Err(format(format!(
                    "Unexpected FAT marker 0x{next:x} after cluster {current}"
                )));
            }
            current = next;
        }
        Ok(chain)
    }

    /// Calls `visit` for each entry of a directory, in order, until it
    /// breaks. Like the 3.x generator: the chain is read first, then each
    /// cluster only when the listing reaches it.
    ///
    /// # Errors
    /// A bad chain, a bad entry, or a device read.
    pub fn for_each_entry(
        &self,
        device: &mut dyn BlockDevice,
        first_cluster: u64,
        visit: &mut EntryVisitor<'_>,
    ) -> Result<()> {
        for directory_cluster in self.get_chain(device, first_cluster)? {
            let data = self.read_cluster(device, directory_cluster)?;
            let base = self.cluster_offset(directory_cluster)?;
            for (index, raw) in data.chunks(DIRENT_LEN).enumerate() {
                match raw[0] {
                    DIRENT_NEVER_USED | DIRENT_END => return Ok(()),
                    DIRENT_DELETED => continue,
                    _ => {}
                }
                let guest_offset = base + index as u64 * DIRENT_SIZE;
                if let Some(entry) = self.parse_entry(raw, guest_offset, directory_cluster)?
                    && visit(device, entry)?.is_break()
                {
                    return Ok(());
                }
            }
        }
        Ok(())
    }

    /// Every entry of a directory.
    ///
    /// # Errors
    /// See [`Volume::for_each_entry`].
    pub fn list_directory(
        &self,
        device: &mut dyn BlockDevice,
        first_cluster: u64,
    ) -> Result<Vec<DirectoryEntry>> {
        let mut entries = Vec::new();
        self.for_each_entry(device, first_cluster, &mut |_, entry| {
            entries.push(entry);
            Ok(ControlFlow::Continue(()))
        })?;
        Ok(entries)
    }

    fn parse_entry(
        &self,
        raw: &[u8],
        guest_offset: u64,
        directory_cluster: u64,
    ) -> Result<Option<DirectoryEntry>> {
        if raw.len() as u64 != DIRENT_SIZE {
            return Err(format("Truncated directory entry"));
        }
        let name_len = raw[0];
        if !(1..=MAX_NAME).contains(&name_len) {
            return Ok(None);
        }
        let attributes = raw[1];
        if attributes & !0x37 != 0 {
            return Err(format(format!(
                "Invalid directory entry attributes @ 0x{guest_offset:x}: 0x{attributes:02x}"
            )));
        }
        let name_bytes = &raw[2..2 + usize::from(name_len)];
        if !is_valid_name(name_bytes) {
            return Err(format(format!(
                "Invalid directory entry name @ 0x{guest_offset:x}"
            )));
        }
        let first_cluster = u64::from(le_u32(raw, 44));
        let file_size = u64::from(le_u32(raw, 48));
        if first_cluster > self.header.data_cluster_count {
            return Err(format(format!(
                "FirstCluster out of range @ 0x{guest_offset:x}: {first_cluster}"
            )));
        }
        if attributes & DIRECTORY_ATTRIBUTE != 0 && first_cluster == 0 {
            return Ok(None);
        }
        Ok(Some(DirectoryEntry {
            name: latin1(name_bytes),
            attributes,
            first_cluster,
            file_size,
            guest_offset,
            directory_cluster,
            raw: raw.to_vec(),
        }))
    }

    /// The first entry of a directory with this name (case-insensitive).
    ///
    /// # Errors
    /// See [`Volume::for_each_entry`].
    pub fn find_child(
        &self,
        device: &mut dyn BlockDevice,
        directory_cluster: u64,
        name: &str,
    ) -> Result<Option<DirectoryEntry>> {
        let folded = casefold(name);
        let mut found = None;
        self.for_each_entry(device, directory_cluster, &mut |_, entry| {
            if casefold(&entry.name) == folded {
                found = Some(entry);
                return Ok(ControlFlow::Break(()));
            }
            Ok(ControlFlow::Continue(()))
        })?;
        Ok(found)
    }

    /// Walks a tree depth-first in the order of 3.x `walk`, calling `visit`
    /// for each entry. A directory already listed is not listed again, and
    /// the walk goes at most `max_depth` levels down.
    ///
    /// # Errors
    /// A directory that cannot be listed, or the error of `visit`.
    pub fn walk(
        &self,
        device: &mut dyn BlockDevice,
        first_cluster: Option<u64>,
        base_path: &str,
        max_depth: u32,
        visit: &mut dyn FnMut(&mut dyn BlockDevice, TreeEntry) -> Result<()>,
    ) -> Result<()> {
        let root = first_cluster.unwrap_or(self.header.root_dir_first_cluster);
        let mut stack = vec![(root, base_path.to_owned(), 0u32)];
        let mut visited = HashSet::new();
        while let Some((directory_cluster, parent_path, depth)) = stack.pop() {
            if !visited.insert(directory_cluster) {
                continue;
            }
            let entries = self.list_directory(device, directory_cluster)?;
            let mut directories = Vec::new();
            for entry in entries {
                let path = if parent_path.is_empty() {
                    entry.name.clone()
                } else {
                    format!("{parent_path}/{}", entry.name)
                };
                if entry.is_directory() && entry.first_cluster > 0 && depth < max_depth {
                    directories.push((entry.first_cluster, path.clone(), depth + 1));
                }
                visit(device, TreeEntry { path, entry })?;
            }
            stack.extend(directories.into_iter().rev());
        }
        Ok(())
    }

    /// The title id folders under the given areas (`UDATA`, `TDATA`).
    ///
    /// # Errors
    /// An area that cannot be listed.
    pub fn list_games(
        &self,
        device: &mut dyn BlockDevice,
        areas: &[&str],
    ) -> Result<Vec<GameDirectory>> {
        let mut games = Vec::new();
        let root = self.header.root_dir_first_cluster;
        for &area in areas {
            let Some(area_entry) = self.find_child(device, root, area)? else {
                continue;
            };
            if !area_entry.is_directory() {
                continue;
            }
            self.for_each_entry(device, area_entry.first_cluster, &mut |_, entry| {
                if entry.is_directory() && is_title_id_name(&entry.name) {
                    games.push(GameDirectory {
                        area: area.to_uppercase(),
                        title_id: entry.name.to_lowercase(),
                        entry,
                    });
                }
                Ok(ControlFlow::Continue(()))
            })?;
        }
        Ok(games)
    }

    /// The content of a file.
    ///
    /// # Errors
    /// A directory, a broken chain, or a chain shorter than the size.
    pub fn read_file(
        &self,
        device: &mut dyn BlockDevice,
        entry: &DirectoryEntry,
    ) -> Result<Vec<u8>> {
        if entry.is_directory() {
            return Err(Error::FatxKind(entry.name.clone()));
        }
        if entry.file_size == 0 {
            return Ok(Vec::new());
        }
        if entry.first_cluster == 0 {
            return Err(format(format!(
                "Non-empty file {} has no first cluster",
                entry.name
            )));
        }
        let mut remaining = entry.file_size;
        let mut data = Vec::new();
        for cluster in self.get_chain(device, entry.first_cluster)? {
            let chunk = self.read_cluster(device, cluster)?;
            let take = remaining.min(chunk.len() as u64);
            data.extend_from_slice(&chunk[..usize::try_from(take).unwrap_or(chunk.len())]);
            remaining -= take;
            if remaining == 0 {
                break;
            }
        }
        if remaining != 0 {
            return Err(format(format!("File {} larger than FAT chain", entry.name)));
        }
        Ok(data)
    }

    /// The first `limit` bytes of a file (all of it when shorter). Reads
    /// only those bytes, and only the part of the chain they are in: a
    /// damaged size or chain costs nothing. Not in 3.x.
    ///
    /// # Errors
    /// A directory, or a chain that ends or breaks before the last byte.
    pub fn read_start(
        &self,
        device: &mut dyn BlockDevice,
        entry: &DirectoryEntry,
        limit: u64,
    ) -> Result<Vec<u8>> {
        if entry.is_directory() {
            return Err(Error::FatxKind(entry.name.clone()));
        }
        let mut remaining = entry.file_size.min(limit);
        let mut cluster = entry.first_cluster;
        let mut data = Vec::new();
        while remaining > 0 {
            let take = remaining.min(self.header.cluster_size);
            let offset = self.cluster_offset(cluster)?;
            data.extend(device.read_at(offset, take)?);
            remaining -= take;
            if remaining > 0 {
                cluster = self.read_fat_entry(device, cluster)?;
            }
        }
        Ok(data)
    }

    /// True for a data cluster whose FAT entry is 0.
    ///
    /// # Errors
    /// The FAT cannot be read.
    pub fn is_cluster_free(&self, device: &mut dyn BlockDevice, cluster: u64) -> Result<bool> {
        if cluster < 1 || cluster > self.header.data_cluster_count {
            return Ok(false);
        }
        Ok(self.read_fat_entry(device, cluster)? == 0)
    }

    /// The first `count` free data clusters, lowest first. Changes nothing.
    ///
    /// # Errors
    /// Not enough free clusters, or the FAT cannot be read.
    pub fn find_free_clusters(&self, device: &mut dyn BlockDevice, count: u64) -> Result<Vec<u64>> {
        if count == 0 {
            return Err(Error::Value("count must be > 0".into()));
        }
        let mut found = Vec::new();
        for cluster in 1..=self.header.data_cluster_count {
            if self.read_fat_entry(device, cluster)? == 0 {
                found.push(cluster);
                if found.len() as u64 >= count {
                    return Ok(found);
                }
            }
        }
        Err(bounds(format!(
            "Insufficient free FATX clusters: need {count}, found {}",
            found.len()
        )))
    }

    /// Guest offset of the FAT entry of a cluster.
    ///
    /// # Errors
    /// Out of the FAT.
    pub fn fat_entry_offset(&self, cluster: u64) -> Result<u64> {
        if cluster >= self.header.max_clusters {
            return Err(bounds(format!("FAT cluster out of range: {cluster}")));
        }
        Ok(self.header.fat_offset + cluster * self.header.fat_entry_size)
    }

    /// A FAT value as stored (little endian, 2 or 4 bytes).
    ///
    /// # Errors
    /// The value does not fit.
    pub fn encode_fat_entry(&self, value: u64) -> Result<Vec<u8>> {
        let size = usize::try_from(self.header.fat_entry_size).unwrap_or(4);
        if size < 8 && value >> (size * 8) != 0 {
            return Err(Error::Value("int too big to convert".into()));
        }
        Ok(value.to_le_bytes()[..size].to_vec())
    }

    /// A slot where a new entry can go: free, deleted, or the end marker.
    /// Returns `(guest offset, directory cluster)`. The directory is never
    /// made longer.
    ///
    /// # Errors
    /// The directory is full, or cannot be read.
    pub fn find_directory_slot(
        &self,
        device: &mut dyn BlockDevice,
        directory_first_cluster: u64,
    ) -> Result<(u64, u64)> {
        for directory_cluster in self.get_chain(device, directory_first_cluster)? {
            let data = self.read_cluster(device, directory_cluster)?;
            let base = self.cluster_offset(directory_cluster)?;
            for (index, raw) in data.chunks(DIRENT_LEN).enumerate() {
                if matches!(raw[0], DIRENT_NEVER_USED | DIRENT_END | DIRENT_DELETED) {
                    return Ok((base + index as u64 * DIRENT_SIZE, directory_cluster));
                }
            }
        }
        Err(bounds(format!(
            "No free slot in directory (first_cluster={directory_first_cluster})"
        )))
    }

    /// True when `guest_offset` is a slot of the directory that a listing
    /// reaches (the end marker included) and that holds no entry: never
    /// used, deleted, or the end marker. Not in 3.x.
    ///
    /// # Errors
    /// The directory cannot be read.
    pub fn is_reachable_free_slot(
        &self,
        device: &mut dyn BlockDevice,
        directory_first_cluster: u64,
        guest_offset: u64,
    ) -> Result<bool> {
        for directory_cluster in self.get_chain(device, directory_first_cluster)? {
            let data = self.read_cluster(device, directory_cluster)?;
            let base = self.cluster_offset(directory_cluster)?;
            for (index, raw) in data.chunks(DIRENT_LEN).enumerate() {
                if base + index as u64 * DIRENT_SIZE == guest_offset {
                    return Ok(matches!(
                        raw[0],
                        DIRENT_NEVER_USED | DIRENT_END | DIRENT_DELETED
                    ));
                }
                if matches!(raw[0], DIRENT_NEVER_USED | DIRENT_END) {
                    return Ok(false);
                }
            }
        }
        Ok(false)
    }

    /// The data clusters of a title id under `UDATA`: its folder and
    /// everything inside. Empty when the title is not there.
    ///
    /// # Errors
    /// A chain or directory that cannot be read.
    pub fn collect_title_clusters(
        &self,
        device: &mut dyn BlockDevice,
        title_id: &str,
    ) -> Result<HashSet<u64>> {
        let normalized = title_id.trim().to_lowercase();
        let root = self.header.root_dir_first_cluster;
        let Some(area) = self.find_child(device, root, "UDATA")? else {
            return Ok(HashSet::new());
        };
        if !area.is_directory() {
            return Ok(HashSet::new());
        }
        let mut game = self.find_child(device, area.first_cluster, &normalized)?;
        if game.is_none() {
            game = self.find_child(device, area.first_cluster, title_id)?;
        }
        let Some(game) = game.filter(DirectoryEntry::is_directory) else {
            return Ok(HashSet::new());
        };
        let mut clusters: HashSet<u64> = self
            .get_chain(device, game.first_cluster)?
            .into_iter()
            .collect();
        self.walk(
            device,
            Some(game.first_cluster),
            &normalized,
            32,
            &mut |device, item| {
                if item.entry.first_cluster > 0 {
                    clusters.extend(self.get_chain(device, item.entry.first_cluster)?);
                }
                Ok(())
            },
        )?;
        Ok(clusters)
    }
}

/// A guest disk in memory, for tests and fuzzing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MemoryDevice {
    pub data: Vec<u8>,
}

impl BlockDevice for MemoryDevice {
    fn size(&self) -> u64 {
        self.data.len() as u64
    }

    fn read_at(&mut self, offset: u64, len: u64) -> Result<Vec<u8>> {
        let end = offset.checked_add(len);
        match end {
            Some(end) if end <= self.size() => {
                // In range, so both fit in usize.
                let start = usize::try_from(offset).unwrap_or(usize::MAX);
                let end = usize::try_from(end).unwrap_or(usize::MAX);
                Ok(self.data[start..end].to_vec())
            }
            _ => Err(Error::Value("read out of range".into())),
        }
    }
}
