//! The card in memory and the file system primitives: clusters, the FAT,
//! cluster chains, directory entries, allocation, creating and deleting.
//!
//! Layout on the card:
//! - cluster numbers in the superblock and in the indirect FAT count from
//!   the start of the card; cluster numbers in the FAT and in directory
//!   entries count from the first allocatable cluster;
//! - the FAT has one 32-bit entry per allocatable cluster: bit 31 set =
//!   used, the low 31 bits = next cluster of the chain, `0xFFFFFFFF` = end
//!   of the chain. A free entry has bit 31 clear (`0x7FFFFFFF` on a new card;
//!   after a delete it keeps the old link without bit 31);
//! - the FAT is reached through a two-level table: the indirect FAT
//!   clusters (listed in the superblock) hold the numbers of the FAT
//!   clusters;
//! - a folder is a file of 512-byte entries; entry 0 is ".", entry 1 is
//!   "..". The length of a folder (in entries) is in its own entry in the
//!   parent; for the root folder (cluster 0) it is in its "." entry.
//!
//! The order of the steps (which cluster is taken, which entries are
//! rewritten, when dates change) follows what 3.x does, because the cards
//! it writes must be byte-identical: see the tests in `tests/parity_3x.rs`.

use crate::ecc::write_spare;
use crate::entry::{DF_0400, DF_DIR, DF_EXISTS, DF_FILE, DF_RWX, ENTRY_LEN, Entry};
use crate::error::{CardError, corrupt};
use crate::superblock::Layout;
use crate::tod::Tod;

pub(crate) const CHAIN_END: u32 = 0xFFFF_FFFF;
pub(crate) const ALLOCATED: u32 = 0x8000_0000;
/// The end of a chain once freed (`CHAIN_END` without the used bit).
const FREED_END: u32 = 0x7FFF_FFFF;

/// Where an entry is: first cluster of the folder holding it, and index.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Loc {
    pub cluster: u32,
    pub index: u32,
}

/// A folder: where its own entry is, and its first cluster.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Dir {
    pub loc: Loc,
    pub first: u32,
}

/// The root folder; its own entry is its "." entry.
pub(crate) const ROOT: Dir = Dir {
    loc: Loc {
        cluster: 0,
        index: 0,
    },
    first: 0,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    File,
    Folder,
}

/// A PS2 memory card image held in memory. Reading never changes it;
/// changes stay in memory until [`MemoryCard::into_image`].
#[derive(Debug, Clone)]
pub struct MemoryCard {
    pub(crate) image: Vec<u8>,
    pub(crate) layout: Layout,
    modified: bool,
    /// FAT cluster where the search for a free cluster starts: every FAT
    /// cluster before it is full.
    fat_cursor: u32,
}

fn u32_from(bytes: &[u8], at: usize) -> u32 {
    let mut word = [0u8; 4];
    if let Some(source) = bytes.get(at..at + 4) {
        word.copy_from_slice(source);
    }
    u32::from_le_bytes(word)
}

fn as_index(value: u32) -> usize {
    usize::try_from(value).unwrap_or(usize::MAX)
}

impl MemoryCard {
    /// Reads a card image (the whole `.ps2` file).
    ///
    /// # Errors
    /// Not a card, an unsupported layout, a file too short, or a damaged
    /// root folder.
    pub fn open(image: Vec<u8>) -> Result<Self, CardError> {
        let layout = Layout::parse(&image)?;
        let card = Self {
            image,
            layout,
            modified: false,
            fat_cursor: 0,
        };
        card.check_root()?;
        Ok(card)
    }

    /// Whether the image has a spare area (error correcting codes) after
    /// each page, as PCSX2 cards do.
    pub fn has_spare_areas(&self) -> bool {
        self.layout.spare_size != 0
    }

    /// Whether anything was written since the card was opened.
    pub fn is_modified(&self) -> bool {
        self.modified
    }

    /// The image to write back to the file. After a change, the superblock
    /// is rewritten and the second backup erase block erased, as 3.x does.
    pub fn into_image(mut self) -> Vec<u8> {
        if self.modified {
            let page = self.layout.superblock_page();
            self.write_page(0, &page);
            let block = as_index(self.layout.backup_block2);
            let pages = self.layout.pages_per_erase_block;
            let raw = self.layout.raw_page_size;
            let start = block * pages * raw;
            if let Some(area) = self.image.get_mut(start..start + pages * raw) {
                area.fill(0xFF);
            }
        }
        self.image
    }

    fn check_root(&self) -> Result<(), CardError> {
        let dot = self.entry_at(Loc {
            cluster: 0,
            index: 0,
        })?;
        let dotdot = self.entry_at(Loc {
            cluster: 0,
            index: 1,
        })?;
        if dot.name != b"." || dotdot.name != b".." || !dot.is_dir() || !dotdot.is_dir() {
            return Err(corrupt("root folder damaged"));
        }
        if dot.length < 2 {
            return Err(corrupt("root folder too short"));
        }
        Ok(())
    }

    // ------------------------------------------------------------ pages

    fn write_page(&mut self, page: usize, data: &[u8]) {
        let layout = &self.layout;
        let start = page * layout.raw_page_size;
        let (page_size, spare_size) = (layout.page_size, layout.spare_size);
        if let Some(raw) = self.image.get_mut(start..start + page_size + spare_size) {
            let (target, spare) = raw.split_at_mut(page_size);
            target.copy_from_slice(&data[..page_size]);
            if spare_size != 0 {
                write_spare(target, spare);
            }
            self.modified = true;
        }
    }

    // --------------------------------------------------------- clusters

    fn check_physical(&self, physical: u32) -> Result<(), CardError> {
        if physical >= self.layout.clusters_per_card {
            return Err(corrupt(format!("cluster {physical} is outside the card")));
        }
        Ok(())
    }

    fn read_physical(&self, physical: u32) -> Result<Vec<u8>, CardError> {
        self.check_physical(physical)?;
        let layout = &self.layout;
        let mut data = Vec::with_capacity(layout.cluster_size);
        let first_page = as_index(physical) * layout.pages_per_cluster;
        for page in first_page..first_page + layout.pages_per_cluster {
            let start = page * layout.raw_page_size;
            let bytes = self
                .image
                .get(start..start + layout.page_size)
                .ok_or_else(|| corrupt("page outside the image"))?;
            data.extend_from_slice(bytes);
        }
        Ok(data)
    }

    fn write_physical(&mut self, physical: u32, data: &[u8]) -> Result<(), CardError> {
        self.check_physical(physical)?;
        let pages = self.layout.pages_per_cluster;
        let page_size = self.layout.page_size;
        let first_page = as_index(physical) * pages;
        for (offset, page) in data.chunks(page_size).take(pages).enumerate() {
            self.write_page(first_page + offset, page);
        }
        Ok(())
    }

    fn u32_in_physical(&self, physical: u32, byte: usize) -> Result<u32, CardError> {
        self.check_physical(physical)?;
        let layout = &self.layout;
        let page = as_index(physical) * layout.pages_per_cluster + byte / layout.page_size;
        let at = page * layout.raw_page_size + byte % layout.page_size;
        Ok(u32_from(&self.image, at))
    }

    fn physical_of(&self, cluster: u32) -> Result<u32, CardError> {
        if cluster >= self.layout.alloc_end {
            return Err(corrupt(format!(
                "cluster {cluster} is outside the data area"
            )));
        }
        Ok(cluster + self.layout.alloc_offset)
    }

    pub(crate) fn read_cluster(&self, cluster: u32) -> Result<Vec<u8>, CardError> {
        self.read_physical(self.physical_of(cluster)?)
    }

    fn write_cluster(&mut self, cluster: u32, data: &[u8]) -> Result<(), CardError> {
        let physical = self.physical_of(cluster)?;
        self.write_physical(physical, data)
    }

    // -------------------------------------------------------------- FAT

    /// Card cluster holding the FAT entries `fat_cluster * entries..`.
    fn fat_cluster_physical(&self, fat_cluster: u32) -> Result<u32, CardError> {
        let per = self.layout.fat_entries_per_cluster();
        let indirect = self
            .layout
            .indirect_fat
            .get(as_index(fat_cluster / per))
            .copied()
            .ok_or_else(|| corrupt("FAT larger than its index"))?;
        let physical = self.u32_in_physical(indirect, as_index(fat_cluster % per) * 4)?;
        self.check_physical(physical)?;
        Ok(physical)
    }

    fn fat_slot(&self, cluster: u32) -> Result<(u32, usize), CardError> {
        if cluster >= self.layout.alloc_end {
            return Err(corrupt(format!("FAT entry {cluster} out of range")));
        }
        let per = self.layout.fat_entries_per_cluster();
        let physical = self.fat_cluster_physical(cluster / per)?;
        Ok((physical, as_index(cluster % per) * 4))
    }

    pub(crate) fn fat_get(&self, cluster: u32) -> Result<u32, CardError> {
        let (physical, byte) = self.fat_slot(cluster)?;
        self.u32_in_physical(physical, byte)
    }

    fn fat_set(&mut self, cluster: u32, value: u32) -> Result<(), CardError> {
        let (physical, byte) = self.fat_slot(cluster)?;
        let mut data = self.read_physical(physical)?;
        data[byte..byte + 4].copy_from_slice(&value.to_le_bytes());
        self.write_physical(physical, &data)
    }

    /// Takes a free cluster: in the first FAT cluster that has one, the
    /// free entry with the smallest value (first one if several). This is
    /// the order 3.x uses; a freed chain keeps its links, so its clusters
    /// come back in chain order before never-used ones of the same FAT
    /// cluster. `None` when the card is full.
    fn allocate(&mut self) -> Result<Option<u32>, CardError> {
        let per = self.layout.fat_entries_per_cluster();
        let limit = self.layout.alloc_limit;
        let end = limit.div_ceil(per);
        let remainder = limit % per;
        while self.fat_cursor < end {
            let physical = self.fat_cluster_physical(self.fat_cursor)?;
            let mut data = self.read_physical(physical)?;
            let count = if self.fat_cursor == end - 1 && remainder != 0 {
                remainder
            } else {
                per
            };
            let mut best: Option<(usize, u32)> = None;
            for slot in 0..as_index(count) {
                let value = u32_from(&data, slot * 4);
                if best.is_none_or(|(_, smallest)| value < smallest) {
                    best = Some((slot, value));
                }
            }
            if let Some((slot, value)) = best
                && value & ALLOCATED == 0
            {
                data[slot * 4..slot * 4 + 4].copy_from_slice(&CHAIN_END.to_le_bytes());
                self.write_physical(physical, &data)?;
                let slot = u32::try_from(slot).unwrap_or(u32::MAX);
                return Ok(Some(self.fat_cursor * per + slot));
            }
            self.fat_cursor += 1;
        }
        Ok(None)
    }

    /// The first `wanted` clusters of the chain starting at `first` (fewer
    /// if the chain ends before). A link without the used bit ends the
    /// chain, as in 3.x.
    pub(crate) fn chain(&self, first: u32, wanted: usize) -> Result<Vec<u32>, CardError> {
        if wanted > as_index(self.layout.alloc_end) {
            return Err(corrupt("chain longer than the card"));
        }
        let mut clusters = Vec::with_capacity(wanted);
        let mut cluster = first;
        while cluster != CHAIN_END && clusters.len() < wanted {
            if cluster >= self.layout.alloc_end {
                return Err(corrupt(format!(
                    "cluster {cluster} is outside the data area"
                )));
            }
            clusters.push(cluster);
            if clusters.len() == wanted {
                break;
            }
            let next = self.fat_get(cluster)?;
            if next == CHAIN_END || next & ALLOCATED == 0 {
                break;
            }
            cluster = next & !ALLOCATED;
        }
        // A chain that comes back to a cluster loops: reading it would give
        // the same data twice, writing it would overwrite itself.
        let mut sorted = clusters.clone();
        sorted.sort_unstable();
        if sorted.windows(2).any(|pair| pair[0] == pair[1]) {
            return Err(corrupt("a chain of clusters loops"));
        }
        Ok(clusters)
    }

    fn free_chain(&mut self, first: u32) -> Result<(), CardError> {
        let per = self.layout.fat_entries_per_cluster();
        let mut cluster = first;
        // Every step clears the used bit of one cluster, and a cluster
        // without it ends the walk: a looping chain ends too.
        while cluster != CHAIN_END {
            self.fat_cursor = self.fat_cursor.min(cluster / per);
            let next = self.fat_get(cluster)?;
            if next & ALLOCATED == 0 {
                break;
            }
            let next = next & !ALLOCATED;
            self.fat_set(cluster, next)?;
            if next == FREED_END {
                break;
            }
            cluster = next;
        }
        Ok(())
    }

    // ----------------------------------------------------------- entries

    pub(crate) fn entry_at(&self, loc: Loc) -> Result<Entry, CardError> {
        let per = self.layout.entries_per_cluster();
        let position = as_index(loc.index / per);
        let chain = self.chain(loc.cluster, position + 1)?;
        let cluster = *chain
            .get(position)
            .ok_or_else(|| corrupt("folder shorter than its entries"))?;
        let data = self.read_cluster(cluster)?;
        let at = as_index(loc.index % per) * ENTRY_LEN;
        let bytes: &[u8; ENTRY_LEN] = data[at..at + ENTRY_LEN]
            .try_into()
            .map_err(|_| corrupt("short folder cluster"))?;
        Ok(Entry::parse(bytes))
    }

    /// All entries of a folder, as many as its length says.
    pub(crate) fn read_dir(&self, dir: Dir) -> Result<Vec<Entry>, CardError> {
        Ok(self.read_dir_clusters(dir)?.0)
    }

    /// The entries of a folder and the clusters they are in.
    pub(crate) fn read_dir_clusters(&self, dir: Dir) -> Result<(Vec<Entry>, Vec<u32>), CardError> {
        let length = as_index(self.entry_at(dir.loc)?.length);
        let per = as_index(self.layout.entries_per_cluster());
        let chain = self.chain(dir.first, length.div_ceil(per))?;
        if chain.len() * per < length {
            return Err(corrupt("folder shorter than its length"));
        }
        let mut entries = Vec::with_capacity(length);
        for &cluster in &chain {
            let data = self.read_cluster(cluster)?;
            for bytes in data.as_chunks::<ENTRY_LEN>().0 {
                if entries.len() == length {
                    break;
                }
                entries.push(Entry::parse(bytes));
            }
        }
        Ok((entries, chain))
    }

    /// The folder that holds the entry at `loc`, found from the "." entry
    /// of that folder (which says where the folder's own entry is).
    fn parent_of(&self, loc: Loc) -> Result<Dir, CardError> {
        let dot = self.entry_at(Loc {
            cluster: loc.cluster,
            index: 0,
        })?;
        Ok(Dir {
            loc: Loc {
                cluster: dot.cluster,
                index: dot.parent_index,
            },
            first: loc.cluster,
        })
    }

    /// Writes entry `index` of a folder, growing the folder by one cluster
    /// when the entry is just past its end. The folder's own entry then
    /// gets the new length and, with `touch`, the date `now`.
    fn write_entry(
        &mut self,
        dir: Dir,
        index: u32,
        entry: &Entry,
        touch: bool,
        now: Tod,
    ) -> Result<(), CardError> {
        let length = self.entry_at(dir.loc)?.length;
        let per = self.layout.entries_per_cluster();
        let position = as_index(index / per);
        let at = as_index(index % per) * ENTRY_LEN;
        let chain = self.chain(dir.first, position + 1)?;
        if let Some(&cluster) = chain.get(position) {
            let mut data = self.read_cluster(cluster)?;
            data[at..at + ENTRY_LEN].copy_from_slice(&entry.to_bytes());
            self.write_cluster(cluster, &data)?;
        } else {
            let cluster_size = self.layout.cluster_size;
            let used = (as_index(length) * ENTRY_LEN).div_ceil(cluster_size);
            let Some(&last) = chain.last() else {
                return Err(corrupt("folder without clusters"));
            };
            if chain.len() != used || position != chain.len() {
                return Err(corrupt("folder length does not match its clusters"));
            }
            let cluster = self.allocate()?.ok_or(CardError::Full)?;
            self.fat_set(last, cluster | ALLOCATED)?;
            let mut data = vec![0u8; cluster_size];
            data[at..at + ENTRY_LEN].copy_from_slice(&entry.to_bytes());
            self.write_cluster(cluster, &data)?;
        }
        let grown = (index >= length).then_some(index.saturating_add(1));
        if grown.is_some() || touch {
            self.update_entry(dir.loc, now, |own| {
                if let Some(length) = grown {
                    own.length = length;
                }
                if touch {
                    own.modified = now;
                }
            })?;
        }
        Ok(())
    }

    /// Changes the entry at `loc` and writes it back only if something
    /// changed. A new date on a file also dates its folder.
    fn update_entry(
        &mut self,
        loc: Loc,
        now: Tod,
        change: impl FnOnce(&mut Entry),
    ) -> Result<(), CardError> {
        let old = self.entry_at(loc)?;
        let mut new = old.clone();
        change(&mut new);
        if new == old {
            return Ok(());
        }
        let touch_parent = new.modified != old.modified && old.mode & DF_DIR == 0;
        let parent = self.parent_of(loc)?;
        self.write_entry(parent, loc.index, &new, touch_parent, now)
    }

    /// Adds a file or folder to `parent`, in the first unused entry or at
    /// the end. A folder gets its first cluster and its "." and ".."
    /// entries. Returns where the new entry is and the entry.
    pub(crate) fn create(
        &mut self,
        parent: Dir,
        name: &[u8],
        kind: Kind,
        now: Tod,
    ) -> Result<(Loc, Entry), CardError> {
        let entries = self.read_dir(parent)?;
        let index = entries
            .iter()
            .position(|entry| !entry.exists())
            .unwrap_or(entries.len());
        let loc = Loc {
            cluster: parent.first,
            index: u32::try_from(index).map_err(|_| corrupt("folder too long"))?,
        };
        let entry = match kind {
            Kind::Folder => {
                let cluster = self.allocate()?.ok_or(CardError::Full)?;
                Entry::new(
                    DF_DIR | DF_RWX | DF_0400 | DF_EXISTS,
                    1,
                    cluster,
                    0,
                    now,
                    name,
                )
            }
            Kind::File => Entry::new(
                DF_FILE | DF_RWX | DF_0400 | DF_EXISTS,
                0,
                CHAIN_END,
                0,
                now,
                name,
            ),
        };
        self.write_entry(parent, loc.index, &entry, true, now)?;
        if kind == Kind::Folder {
            let mode = DF_RWX | DF_0400 | DF_DIR | DF_EXISTS;
            let dot = Entry::new(mode, 0, loc.cluster, loc.index, now, b".");
            let mut data = vec![0u8; self.layout.cluster_size];
            data[..ENTRY_LEN].copy_from_slice(&dot.to_bytes());
            self.write_cluster(entry.cluster, &data)?;
            let folder = Dir {
                loc,
                first: entry.cluster,
            };
            let dotdot = Entry::new(mode, 0, 0, 0, now, b"..");
            self.write_entry(folder, 1, &dotdot, false, now)?;
        }
        Ok((loc, self.entry_at(loc)?))
    }

    /// Writes the content of a new, empty file: one cluster at a time, each
    /// taken when needed, the last one padded with zeros.
    pub(crate) fn write_file(&mut self, loc: Loc, data: &[u8], now: Tod) -> Result<(), CardError> {
        let cluster_size = self.layout.cluster_size;
        let mut previous: Option<u32> = None;
        let mut written = 0usize;
        for chunk in data.chunks(cluster_size) {
            let cluster = self.allocate()?.ok_or(CardError::Full)?;
            match previous {
                None => self.update_entry(loc, now, |entry| entry.cluster = cluster)?,
                Some(previous) => self.fat_set(previous, cluster | ALLOCATED)?,
            }
            let mut buffer = chunk.to_vec();
            buffer.resize(cluster_size, 0);
            self.write_cluster(cluster, &buffer)?;
            written += chunk.len();
            let length = u32::try_from(written).map_err(|_| CardError::Full)?;
            self.update_entry(loc, now, |entry| {
                entry.length = length;
                entry.modified = now;
            })?;
            previous = Some(cluster);
        }
        Ok(())
    }

    /// Marks the entry at `loc` as deleted and frees its clusters.
    fn delete(&mut self, loc: Loc, now: Tod) -> Result<(), CardError> {
        if loc.index < 2 {
            return Err(corrupt("cannot delete \".\" or \"..\""));
        }
        let first = self.entry_at(loc)?.cluster;
        self.update_entry(loc, now, |entry| entry.mode &= !DF_EXISTS)?;
        self.free_chain(first)
    }

    /// Deletes a folder and everything in it: the files and sub-folders in
    /// entry order, then the folder itself.
    pub(crate) fn remove_folder(
        &mut self,
        loc: Loc,
        first: u32,
        depth: usize,
        now: Tod,
    ) -> Result<(), CardError> {
        if depth > crate::folder::MAX_DEPTH {
            return Err(corrupt("folders nested too deep"));
        }
        let dir = Dir { loc, first };
        let entries = self.read_dir(dir)?;
        for (index, entry) in entries.iter().enumerate().skip(2) {
            if !entry.exists() {
                continue;
            }
            let child = Loc {
                cluster: first,
                index: u32::try_from(index).map_err(|_| corrupt("folder too long"))?,
            };
            if entry.mode & DF_DIR != 0 {
                self.remove_folder(child, entry.cluster, depth + 1, now)?;
            } else {
                self.delete(child, now)?;
            }
        }
        self.delete(loc, now)
    }
}
