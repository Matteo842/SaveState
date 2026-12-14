//! The superblock (page 0) and the layout of the card derived from it.
//!
//! ```text
//! 0x000 28 B  "Sony PS2 Memory Card Format "
//! 0x01C 12 B  format version ("1.2.0.0")
//! 0x028 u16   page size (512)
//! 0x02A u16   pages per cluster (2)
//! 0x02C u16   pages per erase block (16)
//! 0x02E u16   0xFF00
//! 0x030 u32   clusters per card
//! 0x034 u32   first allocatable cluster (after the FAT)
//! 0x038 u32   number of allocatable clusters
//! 0x03C u32   first cluster of the root folder (always 0)
//! 0x040 u32   backup erase block 1
//! 0x044 u32   backup erase block 2
//! 0x048 8 B   unused
//! 0x050 32 u32  indirect FAT clusters
//! 0x0D0 32 u32  bad erase blocks
//! 0x150 u8    card type (2), u8 card flags (0x2B), 2 bytes unused
//! ```
//!
//! On the file, each page is followed by its spare area (error correcting
//! codes): 512 + 16 bytes per page for PCSX2 cards. Some tools write cards
//! without spare areas; the file size tells which kind it is.

use crate::ecc::spare_size;
use crate::error::CardError;

pub(crate) const MAGIC: &[u8; 28] = b"Sony PS2 Memory Card Format ";
pub(crate) const SUPERBLOCK_LEN: usize = 0x154;
const MAX_INDIRECT_FAT_CLUSTERS: usize = 32;
/// The largest image accepted: PCSX2 cards go up to 64 MB (69 MB with the
/// spare areas). Larger values are a damaged superblock, not a card.
const MAX_IMAGE_BYTES: u64 = 256 * 1024 * 1024;
const MAX_CLUSTER_SIZE: usize = 16 * 1024;

#[derive(Debug, Clone)]
pub(crate) struct Layout {
    pub page_size: usize,
    /// 0 for a card without spare areas.
    pub spare_size: usize,
    pub raw_page_size: usize,
    pub pages_per_cluster: usize,
    pub pages_per_erase_block: usize,
    pub cluster_size: usize,
    pub clusters_per_card: u32,
    /// First cluster of the allocatable area; FAT cluster numbers are
    /// counted from here, other cluster numbers from the start of the card.
    pub alloc_offset: u32,
    /// Number of allocatable clusters (entries of the FAT that can be used).
    pub alloc_end: u32,
    /// Allocation never goes past this cluster: the two backup erase
    /// blocks at the end of the card are not for files.
    pub alloc_limit: u32,
    pub backup_block2: u32,
    pub indirect_fat: [u32; MAX_INDIRECT_FAT_CLUSTERS],
    /// The superblock as read, to write it back.
    pub raw: [u8; SUPERBLOCK_LEN],
}

fn u16_at(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

impl Layout {
    /// Reads and checks the superblock of `image`.
    ///
    /// # Errors
    /// Not a card, a layout that cannot be right, or a file too short.
    pub fn parse(image: &[u8]) -> Result<Self, CardError> {
        let raw: [u8; SUPERBLOCK_LEN] = image
            .get(..SUPERBLOCK_LEN)
            .and_then(|head| head.try_into().ok())
            .ok_or(CardError::NotACard)?;
        if &raw[..MAGIC.len()] != MAGIC {
            return Err(CardError::NotACard);
        }
        let page_size = usize::from(u16_at(&raw, 0x28));
        let pages_per_cluster = usize::from(u16_at(&raw, 0x2A));
        let pages_per_erase_block = usize::from(u16_at(&raw, 0x2C));
        let clusters_per_card = u32_at(&raw, 0x30);
        let alloc_offset = u32_at(&raw, 0x34);
        let alloc_end = u32_at(&raw, 0x38);
        let backup_block1 = u32_at(&raw, 0x40);
        let backup_block2 = u32_at(&raw, 0x44);

        if !(512..=4096).contains(&page_size) || page_size % 128 != 0 {
            return Err(CardError::Unsupported("page size"));
        }
        if pages_per_cluster == 0 || pages_per_erase_block == 0 || pages_per_erase_block > 1024 {
            return Err(CardError::Unsupported("pages per cluster or erase block"));
        }
        let cluster_size = page_size * pages_per_cluster;
        if cluster_size > MAX_CLUSTER_SIZE || cluster_size % 512 != 0 {
            return Err(CardError::Unsupported("cluster size"));
        }
        let total_pages = u64::from(clusters_per_card) * pages_per_cluster as u64;
        let with_spare = (page_size + spare_size(page_size)) as u64;
        if clusters_per_card == 0 || total_pages * with_spare > MAX_IMAGE_BYTES {
            return Err(CardError::Unsupported("card size"));
        }
        if alloc_end == 0
            || alloc_offset >= clusters_per_card
            || u64::from(alloc_offset) + u64::from(alloc_end) > u64::from(clusters_per_card)
        {
            return Err(CardError::Unsupported("allocatable area"));
        }
        let backup_end = (u64::from(backup_block2) + 1) * pages_per_erase_block as u64;
        if backup_end > total_pages {
            return Err(CardError::Unsupported("backup erase block"));
        }

        let entries_per_cluster = (cluster_size / 4) as u64;
        let fat_clusters = u64::from(alloc_end).div_ceil(entries_per_cluster);
        let indirect_clusters = fat_clusters.div_ceil(entries_per_cluster);
        if indirect_clusters > MAX_INDIRECT_FAT_CLUSTERS as u64 {
            return Err(CardError::Unsupported("FAT size"));
        }
        let mut indirect_fat = [0u32; MAX_INDIRECT_FAT_CLUSTERS];
        for (index, slot) in indirect_fat.iter_mut().enumerate() {
            *slot = u32_at(&raw, 0x50 + index * 4);
            if (index as u64) < indirect_clusters && *slot >= clusters_per_card {
                return Err(CardError::Unsupported("indirect FAT cluster"));
            }
        }

        let raw_with_spare = total_pages * with_spare;
        let raw_without_spare = total_pages * page_size as u64;
        let actual = image.len() as u64;
        let spare_size = if actual >= raw_with_spare {
            spare_size(page_size)
        } else if actual >= raw_without_spare {
            0
        } else {
            return Err(CardError::Truncated {
                expected: raw_without_spare,
                actual,
            });
        };

        // As the 3.x code: the first backup block is where allocation ends.
        let first_backup_cluster = u64::from(backup_block1.min(backup_block2))
            * pages_per_erase_block as u64
            / pages_per_cluster as u64;
        let limit = first_backup_cluster
            .saturating_sub(u64::from(alloc_offset))
            .min(u64::from(alloc_end));
        let alloc_limit = u32::try_from(limit).unwrap_or(0);

        Ok(Self {
            page_size,
            spare_size,
            raw_page_size: page_size + spare_size,
            pages_per_cluster,
            pages_per_erase_block,
            cluster_size,
            clusters_per_card,
            alloc_offset,
            alloc_end,
            alloc_limit,
            backup_block2,
            indirect_fat,
            raw,
        })
    }

    /// FAT entries in one cluster.
    pub fn fat_entries_per_cluster(&self) -> u32 {
        u32::try_from(self.cluster_size / 4).unwrap_or(u32::MAX)
    }

    /// Directory entries in one cluster.
    pub fn entries_per_cluster(&self) -> u32 {
        u32::try_from(self.cluster_size / 512).unwrap_or(u32::MAX)
    }

    /// Page 0 as written after a change: the values read, with the unused
    /// fields, card type and flags set as a freshly formatted card has
    /// them, then zeros up to the page size (as 3.x writes it).
    pub fn superblock_page(&self) -> Vec<u8> {
        let mut page = vec![0u8; self.page_size];
        page[..0x2E].copy_from_slice(&self.raw[..0x2E]);
        page[0x2E..0x30].copy_from_slice(&0xFF00u16.to_le_bytes());
        page[0x30..0x48].copy_from_slice(&self.raw[0x30..0x48]);
        page[0x50..0x150].copy_from_slice(&self.raw[0x50..0x150]);
        page[0x150] = 2;
        page[0x151] = 0x2B;
        page
    }
}
