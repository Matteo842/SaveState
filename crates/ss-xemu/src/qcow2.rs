//! Guest-aware QCOW2 block device: read, overwrite, and opt-in
//! allocate-on-write. Port of 3.x `xemu_lab/qcow2.py`.
//!
//! Everything above this module works with guest disk offsets (positions on
//! the emulated Xbox disk). Only this module maps them to positions in the
//! `.qcow2` file, through the L1 and L2 tables. Allocation (new L2 tables,
//! new data clusters, refcounts) is done here without QEMU, with the same
//! steps in the same order as 3.x, so the same restore gives the same file
//! byte for byte.

use std::collections::{HashMap, HashSet, VecDeque};

use crate::error::{Error, Result};
use crate::host::HostFile;
use crate::inflate::{Inflated, inflate_cluster};

pub const QCOW2_MAGIC: u32 = 0x5146_49FB;
const MIN_CLUSTER_BITS: u32 = 9;
const MAX_CLUSTER_BITS: u32 = 21;
const MAX_L1_BYTES: u64 = 32 * 1024 * 1024;
const MAX_CACHED_L2_TABLES: usize = 32;

pub const OFLAG_COPIED: u64 = 1 << 63;
pub const OFLAG_COMPRESSED: u64 = 1 << 62;
pub const OFLAG_ZERO: u64 = 1;
pub const OFFSET_MASK: u64 = 0x00FF_FFFF_FFFF_FE00;

pub const INCOMPAT_DIRTY: u64 = 1 << 0;
pub const INCOMPAT_CORRUPT: u64 = 1 << 1;
pub const INCOMPAT_EXTERNAL_DATA: u64 = 1 << 2;
pub const INCOMPAT_COMPRESSION_TYPE: u64 = 1 << 3;
pub const INCOMPAT_EXTENDED_L2: u64 = 1 << 4;
const KNOWN_INCOMPAT: u64 = INCOMPAT_DIRTY
    | INCOMPAT_CORRUPT
    | INCOMPAT_EXTERNAL_DATA
    | INCOMPAT_COMPRESSION_TYPE
    | INCOMPAT_EXTENDED_L2;

/// Header offsets written by the allocator.
const REFCOUNT_TABLE_OFFSET_FIELD: u64 = 48;
const REFCOUNT_TABLE_CLUSTERS_FIELD: u64 = 56;
const INCOMPATIBLE_FEATURES_FIELD: u64 = 72;

/// What the guest-aware readers need: the guest disk size and reads at
/// guest offsets.
pub trait BlockDevice {
    /// Guest disk size in bytes.
    fn size(&self) -> u64;

    /// Reads `len` bytes at a guest offset.
    ///
    /// # Errors
    /// Out of range, or the container cannot be read there.
    fn read_at(&mut self, offset: u64, len: u64) -> Result<Vec<u8>>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Header {
    pub version: u32,
    pub backing_file_offset: u64,
    pub backing_file_size: u32,
    pub cluster_bits: u32,
    pub cluster_size: u64,
    pub virtual_size: u64,
    pub crypt_method: u32,
    pub l1_size: u32,
    pub l1_table_offset: u64,
    pub refcount_table_offset: u64,
    pub refcount_table_clusters: u32,
    pub snapshot_count: u32,
    pub snapshots_offset: u64,
    pub incompatible_features: u64,
    pub compatible_features: u64,
    pub autoclear_features: u64,
    pub refcount_order: u32,
    pub header_length: u32,
    pub compression_type: u8,
}

impl Header {
    pub fn is_dirty(&self) -> bool {
        self.incompatible_features & INCOMPAT_DIRTY != 0
    }
}

/// Where a guest cluster lives in the container.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClusterMapping {
    pub guest_cluster: u64,
    pub guest_offset: u64,
    pub host_offset: Option<u64>,
    pub allocated: bool,
    pub reads_as_zero: bool,
}

/// QCOW2 metadata and host size, taken before allocating, to undo a failed
/// restore. Guest data is not copied: new clusters go at the end of the
/// file and disappear when it is cut back.
#[derive(Debug, Clone)]
pub struct HostCheckpoint {
    pub host_size: u64,
    pub incompatible_features: u64,
    pub l1_table_offset: u64,
    pub l1_raw: Vec<u8>,
    pub l2_blobs: Vec<(u64, Vec<u8>)>,
    pub refcount_table_offset: u64,
    pub refcount_table_clusters: u32,
    pub refcount_table_raw: Vec<u8>,
    pub refcount_block_blobs: Vec<(u64, Vec<u8>)>,
}

/// Small LRU cache of L2 tables, keyed by L1 index (same size and eviction
/// as 3.x, so even a damaged image behaves the same).
#[derive(Debug, Default)]
struct L2Cache {
    tables: HashMap<u64, Vec<u64>>,
    order: VecDeque<u64>,
}

impl L2Cache {
    fn get(&mut self, l1_index: u64) -> Option<&Vec<u64>> {
        if self.tables.contains_key(&l1_index) {
            self.touch(l1_index);
        }
        self.tables.get(&l1_index)
    }

    fn insert(&mut self, l1_index: u64, table: Vec<u64>) {
        self.tables.insert(l1_index, table);
        self.touch(l1_index);
        while self.order.len() > MAX_CACHED_L2_TABLES {
            if let Some(oldest) = self.order.pop_front() {
                self.tables.remove(&oldest);
            }
        }
    }

    fn touch(&mut self, l1_index: u64) {
        self.order.retain(|&index| index != l1_index);
        self.order.push_back(l1_index);
    }

    fn remove(&mut self, l1_index: u64) {
        self.tables.remove(&l1_index);
        self.order.retain(|&index| index != l1_index);
    }

    fn clear(&mut self) {
        self.tables.clear();
        self.order.clear();
    }
}

/// An open QCOW2 image. Opened with [`Qcow2::open`] it has no way to write;
/// with [`Qcow2::open_writable`] it can overwrite and allocate.
#[derive(Debug)]
pub struct Qcow2<F> {
    file: F,
    host_size: u64,
    header: Header,
    l1_table: Vec<u64>,
    l2_cache: L2Cache,
    writable: bool,
    refcount_table: Vec<u64>,
    clusters_allocated: u64,
    host_bytes_grown: u64,
    metadata_dirty: bool,
}

fn be_u32(data: &[u8], at: usize) -> u32 {
    let mut bytes = [0u8; 4];
    bytes.copy_from_slice(&data[at..at + 4]);
    u32::from_be_bytes(bytes)
}

fn be_u64(data: &[u8], at: usize) -> u64 {
    let mut bytes = [0u8; 8];
    bytes.copy_from_slice(&data[at..at + 8]);
    u64::from_be_bytes(bytes)
}

fn format(message: impl Into<String>) -> Error {
    Error::Qcow2Format(message.into())
}

fn unsupported(message: impl Into<String>) -> Error {
    Error::Qcow2Unsupported(message.into())
}

fn write_error(message: impl Into<String>) -> Error {
    Error::Qcow2Write(message.into())
}

fn usize_of(value: u64) -> Result<usize> {
    usize::try_from(value).map_err(|_| format("Invalid host range"))
}

impl<F: HostFile> Qcow2<F> {
    /// Opens an image for reading only.
    ///
    /// # Errors
    /// The header, the L1 table or its coverage are not valid.
    pub fn open(mut file: F) -> Result<Self> {
        let host_size = file.host_len()?;
        let mut device = Self::empty(file, host_size);
        device.header = device.read_header()?;
        device.l1_table = device.read_l1_table()?;
        device.validate_l1_coverage()?;
        Ok(device)
    }

    /// Opens an image for writing. Refused when the dirty bit is set (QEMU
    /// was killed, or an earlier write did not finish).
    ///
    /// # Errors
    /// As [`Qcow2::open`], plus the dirty bit and a missing refcount table.
    pub fn open_writable(mut file: F) -> Result<Self> {
        let host_size = file.host_len()?;
        let mut device = Self::empty(file, host_size);
        device.writable = true;
        device.header = device.read_header()?;
        device.l1_table = device.read_l1_table()?;
        device.validate_l1_coverage()?;
        if device.header.is_dirty() {
            return Err(write_error("QCOW2 has dirty bit: write rejected"));
        }
        device.refcount_table = device.read_refcount_table()?;
        Ok(device)
    }

    fn empty(file: F, host_size: u64) -> Self {
        Self {
            file,
            host_size,
            header: Header {
                version: 0,
                backing_file_offset: 0,
                backing_file_size: 0,
                cluster_bits: MIN_CLUSTER_BITS,
                cluster_size: 1 << MIN_CLUSTER_BITS,
                virtual_size: 0,
                crypt_method: 0,
                l1_size: 0,
                l1_table_offset: 0,
                refcount_table_offset: 0,
                refcount_table_clusters: 0,
                snapshot_count: 0,
                snapshots_offset: 0,
                incompatible_features: 0,
                compatible_features: 0,
                autoclear_features: 0,
                refcount_order: 4,
                header_length: 72,
                compression_type: 0,
            },
            l1_table: Vec::new(),
            l2_cache: L2Cache::default(),
            writable: false,
            refcount_table: Vec::new(),
            clusters_allocated: 0,
            host_bytes_grown: 0,
            metadata_dirty: false,
        }
    }

    /// Gives the file back (closing the image).
    pub fn into_inner(self) -> F {
        self.file
    }

    pub fn header(&self) -> &Header {
        &self.header
    }

    pub fn cluster_size(&self) -> u64 {
        self.header.cluster_size
    }

    pub fn cluster_count(&self) -> u64 {
        self.header.virtual_size.div_ceil(self.header.cluster_size)
    }

    pub fn host_size(&self) -> u64 {
        self.host_size
    }

    pub fn clusters_allocated(&self) -> u64 {
        self.clusters_allocated
    }

    pub fn host_bytes_grown(&self) -> u64 {
        self.host_bytes_grown
    }

    pub fn is_writable(&self) -> bool {
        self.writable
    }

    /// The L1 table as kept in memory.
    pub fn l1_table(&self) -> &[u64] {
        &self.l1_table
    }

    /// Reads one guest cluster (shorter at the end of a disk whose size is
    /// not a multiple of the cluster size).
    ///
    /// # Errors
    /// Out of range, compressed, or not readable.
    pub fn read_cluster(&mut self, guest_cluster: u64) -> Result<Vec<u8>> {
        if guest_cluster >= self.cluster_count() {
            return Err(Error::Value("Guest cluster beyond virtual size".into()));
        }
        let guest_offset = guest_cluster * self.cluster_size();
        let len = self
            .cluster_size()
            .min(self.header.virtual_size - guest_offset);
        self.read_guest(guest_offset, len)
    }

    /// Where a guest cluster lives, without reading its data.
    ///
    /// # Errors
    /// Out of range, compressed (not readable here), or invalid metadata.
    pub fn map_cluster(&mut self, guest_cluster: u64) -> Result<ClusterMapping> {
        let guest_offset = guest_cluster.saturating_mul(self.cluster_size());
        let l2_entry = self.raw_l2_entry(guest_cluster)?;
        let unallocated = ClusterMapping {
            guest_cluster,
            guest_offset,
            host_offset: None,
            allocated: false,
            reads_as_zero: true,
        };
        if l2_entry == 0 {
            return Ok(unallocated);
        }
        if l2_entry & OFLAG_COMPRESSED != 0 {
            return Err(unsupported(format!(
                "Guest cluster {guest_cluster} compressed: read not supported"
            )));
        }
        if self.header.version == 2 && l2_entry & OFLAG_ZERO != 0 {
            return Err(format(format!(
                "Invalid ZERO bit in QCOW2 v2 at cluster {guest_cluster}"
            )));
        }
        let reserved = l2_entry & !(OFLAG_COPIED | OFLAG_ZERO | OFFSET_MASK);
        if reserved != 0 {
            return Err(format(format!(
                "L2 entry for cluster {guest_cluster} has reserved bits: 0x{reserved:x}"
            )));
        }
        let reads_as_zero = l2_entry & OFLAG_ZERO != 0;
        let host_offset = l2_entry & OFFSET_MASK;
        if host_offset == 0 {
            return Ok(unallocated);
        }
        self.validate_host_cluster_offset(host_offset, "data cluster", "Data cluster")?;
        Ok(ClusterMapping {
            guest_cluster,
            guest_offset,
            host_offset: Some(host_offset),
            allocated: true,
            reads_as_zero,
        })
    }

    /// The L2 descriptor of a guest cluster (0 when the L1 entry is empty).
    ///
    /// # Errors
    /// Out of range or invalid metadata.
    pub fn raw_l2_entry(&mut self, guest_cluster: u64) -> Result<u64> {
        if guest_cluster >= self.cluster_count() {
            return Err(Error::Value("Guest cluster beyond virtual size".into()));
        }
        let entries_per_l2 = self.cluster_size() / 8;
        let l1_index = guest_cluster / entries_per_l2;
        let l2_index = guest_cluster % entries_per_l2;
        let Some(&l1_entry) = usize::try_from(l1_index)
            .ok()
            .and_then(|index| self.l1_table.get(index))
        else {
            return Err(format("L1 table does not cover the guest disk"));
        };
        if l1_entry == 0 {
            return Ok(0);
        }
        let reserved = l1_entry & !(OFLAG_COPIED | OFFSET_MASK);
        if reserved != 0 {
            return Err(format(format!(
                "L1 entry {l1_index} has reserved bits: 0x{reserved:x}"
            )));
        }
        let l2_table_offset = l1_entry & OFFSET_MASK;
        self.validate_host_cluster_offset(l2_table_offset, "L2 table", "L2 table")?;
        let table = self.l2_table(l1_index, l2_table_offset)?;
        Ok(table[usize_of(l2_index)?])
    }

    /// True when the guest cluster is stored compressed.
    ///
    /// # Errors
    /// See [`Qcow2::raw_l2_entry`].
    pub fn is_compressed_cluster(&mut self, guest_cluster: u64) -> Result<bool> {
        Ok(self.raw_l2_entry(guest_cluster)? & OFLAG_COMPRESSED != 0)
    }

    /// The compressed bytes of a guest cluster, as stored (not decompressed).
    ///
    /// # Errors
    /// Not compressed, or the size or position is not valid.
    pub fn read_compressed_payload(&mut self, guest_cluster: u64) -> Result<Vec<u8>> {
        let entry = self.raw_l2_entry(guest_cluster)?;
        if entry & OFLAG_COMPRESSED == 0 {
            return Err(Error::Value(format!(
                "Guest cluster {guest_cluster} is not compressed"
            )));
        }
        let size_bits = self.header.cluster_bits - 8;
        let csize_shift = 62 - size_bits;
        let host_offset_mask = (1u64 << csize_shift) - 1;
        let additional_sector_mask = (1u64 << size_bits) - 1;
        let host_offset = entry & host_offset_mask;
        let additional_sectors = (entry >> csize_shift) & additional_sector_mask;
        let compressed_size = (additional_sectors + 1) * 512 - (host_offset & 511);
        if compressed_size > self.cluster_size() * 2 {
            return Err(format(format!(
                "Invalid compressed size: {compressed_size}"
            )));
        }
        self.read_exact_host(host_offset, compressed_size)
    }

    fn read_guest(&mut self, offset: u64, len: u64) -> Result<Vec<u8>> {
        self.validate_guest_range(offset, len)?;
        let mut result = vec![0u8; usize_of(len)?];
        let cluster_size = self.cluster_size();
        let mut done = 0u64;
        while done < len {
            let guest_offset = offset + done;
            let guest_cluster = guest_offset / cluster_size;
            let in_cluster = guest_offset % cluster_size;
            let chunk = (len - done).min(cluster_size - in_cluster);
            let mapping = self.map_cluster(guest_cluster)?;
            if mapping.allocated
                && !mapping.reads_as_zero
                && let Some(host_offset) = mapping.host_offset
            {
                let data = self.read_exact_host(host_offset + in_cluster, chunk)?;
                let start = usize_of(done)?;
                result[start..start + data.len()].copy_from_slice(&data);
            }
            done += chunk;
        }
        Ok(result)
    }

    #[allow(clippy::too_many_lines)] // One 3.x function: the checks stay in its order.
    fn read_header(&mut self) -> Result<Header> {
        let prefix = self.read_exact_host(0, 72)?;
        let magic = be_u32(&prefix, 0);
        let version = be_u32(&prefix, 4);
        if magic != QCOW2_MAGIC {
            return Err(format("Invalid QCOW2 magic"));
        }
        if version != 2 && version != 3 {
            return Err(unsupported(format!("Unsupported QCOW2 version {version}")));
        }
        let backing_file_offset = be_u64(&prefix, 8);
        let backing_file_size = be_u32(&prefix, 16);
        let cluster_bits = be_u32(&prefix, 20);
        let virtual_size = be_u64(&prefix, 24);
        let crypt_method = be_u32(&prefix, 32);
        let l1_size = be_u32(&prefix, 36);
        let l1_table_offset = be_u64(&prefix, 40);
        let refcount_table_offset = be_u64(&prefix, 48);
        let refcount_table_clusters = be_u32(&prefix, 56);
        let snapshot_count = be_u32(&prefix, 60);
        let snapshots_offset = be_u64(&prefix, 64);

        if !(MIN_CLUSTER_BITS..=MAX_CLUSTER_BITS).contains(&cluster_bits) {
            return Err(format(format!("cluster_bits out of range: {cluster_bits}")));
        }
        let cluster_size = 1u64 << cluster_bits;
        if virtual_size == 0 {
            return Err(format("Invalid virtual size"));
        }
        if crypt_method != 0 {
            return Err(unsupported("Encrypted QCOW2 not supported"));
        }
        if backing_file_offset != 0 || backing_file_size != 0 {
            return Err(unsupported("QCOW2 backing file not supported"));
        }
        if l1_size == 0 {
            return Err(format("Empty L1 table"));
        }
        if u64::from(l1_size) * 8 > MAX_L1_BYTES {
            return Err(format("L1 table exceeds safety limit"));
        }
        if l1_table_offset == 0 {
            return Err(format("Null L1 table offset"));
        }
        if !l1_table_offset.is_multiple_of(cluster_size) {
            return Err(format("L1 table not cluster-aligned"));
        }

        let mut header = Header {
            version,
            backing_file_offset,
            backing_file_size,
            cluster_bits,
            cluster_size,
            virtual_size,
            crypt_method,
            l1_size,
            l1_table_offset,
            refcount_table_offset,
            refcount_table_clusters,
            snapshot_count,
            snapshots_offset,
            incompatible_features: 0,
            compatible_features: 0,
            autoclear_features: 0,
            refcount_order: 4,
            header_length: 72,
            compression_type: 0,
        };
        if version == 3 {
            let version3 = self.read_exact_host(72, 32)?;
            let incompatible = be_u64(&version3, 0);
            header.incompatible_features = incompatible;
            header.compatible_features = be_u64(&version3, 8);
            header.autoclear_features = be_u64(&version3, 16);
            header.refcount_order = be_u32(&version3, 24);
            header.header_length = be_u32(&version3, 28);
            let header_length = header.header_length;

            if header_length < 104 || u64::from(header_length) > cluster_size {
                return Err(format(format!("Invalid v3 header length: {header_length}")));
            }
            if !header_length.is_multiple_of(8) {
                return Err(format(format!(
                    "Unaligned v3 header length: {header_length}"
                )));
            }
            if u64::from(header_length) > self.host_size {
                return Err(format("Header beyond end of host file"));
            }
            if header.refcount_order > 6 {
                return Err(format(format!(
                    "Invalid refcount_order: {}",
                    header.refcount_order
                )));
            }
            if header_length >= 112 {
                let additional = self.read_exact_host(104, 8)?;
                header.compression_type = additional[0];
                if additional[1..].iter().any(|&byte| byte != 0) {
                    return Err(format("Non-zero QCOW2 v3 header padding"));
                }
            }
            let unknown = incompatible & !KNOWN_INCOMPAT;
            if unknown != 0 {
                return Err(unsupported(format!(
                    "Unknown incompatible features: 0x{unknown:x}"
                )));
            }
            if incompatible & INCOMPAT_CORRUPT != 0 {
                return Err(format("QCOW2 marked corrupt"));
            }
            if incompatible & INCOMPAT_EXTERNAL_DATA != 0 {
                return Err(unsupported("QCOW2 with external data file not supported"));
            }
            if incompatible & INCOMPAT_EXTENDED_L2 != 0 {
                return Err(unsupported("QCOW2 with extended L2 entries not supported"));
            }
            if incompatible & INCOMPAT_COMPRESSION_TYPE != 0 {
                if header.compression_type == 0 {
                    return Err(format("compression type feature without non-default type"));
                }
                return Err(unsupported(format!(
                    "Unsupported QCOW2 compression type {}",
                    header.compression_type
                )));
            }
            if header.compression_type != 0 {
                return Err(format(
                    "compression_type present without incompatible feature",
                ));
            }
        }
        Ok(header)
    }

    fn read_l1_table(&mut self) -> Result<Vec<u64>> {
        let byte_count = u64::from(self.header.l1_size) * 8;
        let end = self.header.l1_table_offset.checked_add(byte_count);
        if end.is_none_or(|end| end > self.host_size) {
            return Err(format("Truncated L1 table"));
        }
        let raw = self.read_exact_host(self.header.l1_table_offset, byte_count)?;
        Ok(raw
            .as_chunks::<8>()
            .0
            .iter()
            .map(|entry| u64::from_be_bytes(*entry))
            .collect())
    }

    fn validate_l1_coverage(&self) -> Result<()> {
        let entries_per_l2 = self.cluster_size() / 8;
        let required = self.cluster_count().div_ceil(entries_per_l2);
        let len = self.l1_table.len() as u64;
        if len < required {
            return Err(format(format!("L1 table too short: {len} < {required}")));
        }
        Ok(())
    }

    fn l2_table(&mut self, l1_index: u64, l2_table_offset: u64) -> Result<&Vec<u64>> {
        if self.l2_cache.get(l1_index).is_none() {
            let raw = self.read_exact_host(l2_table_offset, self.cluster_size())?;
            let table = raw
                .as_chunks::<8>()
                .0
                .iter()
                .map(|entry| u64::from_be_bytes(*entry))
                .collect();
            self.l2_cache.insert(l1_index, table);
        }
        self.l2_cache
            .tables
            .get(&l1_index)
            .ok_or_else(|| format("L2 cache lost a table"))
    }

    fn validate_host_cluster_offset(&self, offset: u64, label: &str, title: &str) -> Result<()> {
        if offset == 0 {
            return Err(format(format!("Null offset for {label}")));
        }
        if !offset.is_multiple_of(self.cluster_size()) {
            return Err(format(format!(
                "Unaligned offset for {label}: 0x{offset:x}"
            )));
        }
        if offset + self.cluster_size() > self.host_size {
            return Err(format(format!("{title} beyond host file")));
        }
        Ok(())
    }

    fn validate_guest_range(&self, offset: u64, len: u64) -> Result<()> {
        let size = self.header.virtual_size;
        if offset > size || len > size - offset {
            return Err(Error::Value("Read beyond guest disk size".into()));
        }
        Ok(())
    }

    fn read_exact_host(&mut self, offset: u64, len: u64) -> Result<Vec<u8>> {
        if offset > self.host_size {
            return Err(format("Invalid host range"));
        }
        if len > self.host_size - offset {
            return Err(format("Read beyond end of host file"));
        }
        let mut data = vec![0u8; usize_of(len)?];
        let read = self.file.read_at(offset, &mut data)?;
        if read != data.len() {
            return Err(format(format!(
                "Truncated host read: requested {len}, got {read}"
            )));
        }
        Ok(data)
    }

    // ----- writing -------------------------------------------------------

    /// Overwrites guest bytes. Without `allocate`, every cluster touched
    /// must already be allocated, not zero and not compressed; with
    /// `allocate`, missing clusters are created first (inside a dirty-bit
    /// session when none is open).
    ///
    /// # Errors
    /// Out of range, a cluster that cannot be written, or I/O.
    pub fn write_at(&mut self, offset: u64, data: &[u8], allocate: bool) -> Result<()> {
        self.validate_guest_range(offset, data.len() as u64)?;
        self.require_writable()?;
        if data.is_empty() {
            return Ok(());
        }
        let cluster_size = self.cluster_size();
        let mut guest_clusters = Vec::new();
        let mut cursor = 0u64;
        let len = data.len() as u64;
        while cursor < len {
            let guest_offset = offset + cursor;
            let in_cluster = guest_offset % cluster_size;
            guest_clusters.push(guest_offset / cluster_size);
            cursor += (len - cursor).min(cluster_size - in_cluster);
        }

        if allocate {
            let nested = self.metadata_dirty;
            if !nested {
                self.begin_metadata_mutation()?;
            }
            let result = (|| {
                for &guest_cluster in &guest_clusters {
                    self.ensure_allocated(guest_cluster)?;
                }
                self.write_payload_chunks(offset, data)?;
                if !nested {
                    self.flush()?;
                }
                Ok(())
            })();
            if nested {
                return result;
            }
            // Python `finally`: the session ends even after an error, and an
            // error while ending replaces the first one.
            let ended = self.end_metadata_mutation();
            return ended.and(result);
        }

        for &guest_cluster in &guest_clusters {
            self.require_writable_mapping(guest_cluster)?;
        }
        self.write_payload_chunks(offset, data)
    }

    /// True when the cluster cannot simply be overwritten (unallocated,
    /// zero or compressed).
    ///
    /// # Errors
    /// Out of range or invalid metadata.
    pub fn needs_allocation(&mut self, guest_cluster: u64) -> Result<bool> {
        if self.is_compressed_cluster(guest_cluster)? {
            return Ok(true);
        }
        let mapping = self.map_cluster(guest_cluster)?;
        Ok(!mapping.allocated || mapping.reads_as_zero)
    }

    /// A guest cluster's content, decompressed when needed.
    ///
    /// # Errors
    /// Out of range, a bad compressed payload, or invalid metadata.
    pub fn read_cluster_content(&mut self, guest_cluster: u64) -> Result<Vec<u8>> {
        if self.is_compressed_cluster(guest_cluster)? {
            return self.decompressed_cluster(guest_cluster);
        }
        let mapping = self.map_cluster(guest_cluster)?;
        if !mapping.allocated || mapping.reads_as_zero {
            return Ok(vec![0u8; usize_of(self.cluster_size())?]);
        }
        self.read_cluster(guest_cluster)
    }

    fn decompressed_cluster(&mut self, guest_cluster: u64) -> Result<Vec<u8>> {
        let compressed = self.read_compressed_payload(guest_cluster)?;
        let cluster_size = usize_of(self.cluster_size())?;
        match inflate_cluster(&compressed, cluster_size) {
            Inflated::Data(data) if data.len() == cluster_size => Ok(data),
            Inflated::Data(data) => Err(format(format!(
                "Compressed cluster {guest_cluster}: expected {cluster_size} bytes, got {}",
                data.len()
            ))),
            Inflated::TooLarge => Err(format(format!(
                "Compressed cluster {guest_cluster}: expected {cluster_size} bytes, got more"
            ))),
            Inflated::Invalid(detail) => {
                Err(format(format!("Cluster decompression failed: {detail}")))
            }
        }
    }

    /// Writes a whole guest cluster.
    ///
    /// # Errors
    /// `data` is not one cluster long, or see [`Qcow2::write_at`].
    pub fn write_guest_cluster(
        &mut self,
        guest_cluster: u64,
        data: &[u8],
        allocate: bool,
    ) -> Result<()> {
        if data.len() as u64 != self.cluster_size() {
            return Err(Error::Value(format!(
                "write_guest_cluster requires {} bytes, got {}",
                self.cluster_size(),
                data.len()
            )));
        }
        self.write_at(
            guest_cluster.saturating_mul(self.cluster_size()),
            data,
            allocate,
        )
    }

    /// Makes sure a guest cluster is allocated and can be overwritten: a
    /// compressed cluster is decompressed into a new one, an unallocated or
    /// zero cluster gets a new zero-filled one.
    ///
    /// # Errors
    /// Snapshots, non-default compression, or the allocation failed.
    pub fn ensure_allocated(&mut self, guest_cluster: u64) -> Result<ClusterMapping> {
        self.require_writable()?;
        if guest_cluster >= self.cluster_count() {
            return Err(Error::Value("Guest cluster beyond virtual size".into()));
        }
        if self.header.snapshot_count != 0 {
            return Err(unsupported(
                "Allocate-on-write not supported with QCOW2 snapshots",
            ));
        }
        if self.header.compression_type != 0 {
            return Err(unsupported(
                "Non-default QCOW2 compression not supported in allocate",
            ));
        }
        if self.is_compressed_cluster(guest_cluster)? {
            // The old compressed payload stays orphaned (as in 3.x).
            let data = self.decompressed_cluster(guest_cluster)?;
            return self.allocate_normal_cluster(guest_cluster, &data);
        }
        let mapping = self.map_cluster(guest_cluster)?;
        if mapping.allocated && !mapping.reads_as_zero {
            return Ok(mapping);
        }
        let zeros = vec![0u8; usize_of(self.cluster_size())?];
        self.allocate_normal_cluster(guest_cluster, &zeros)
    }

    /// Flushes and waits for the disk.
    ///
    /// # Errors
    /// Not writable, or I/O.
    pub fn flush(&mut self) -> Result<()> {
        self.require_writable()?;
        self.file.sync()?;
        Ok(())
    }

    /// Runs `body` inside a metadata session: dirty bit on before, flush and
    /// dirty bit off after. When `body` fails the dirty bit stays on, so the
    /// image is refused for writing until [`Qcow2::restore_host_checkpoint`]
    /// undoes the work.
    ///
    /// # Errors
    /// The error of `body`, or of the session itself.
    pub fn allocating<T>(&mut self, body: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        let nested = self.metadata_dirty;
        if !nested {
            self.begin_metadata_mutation()?;
        }
        match body(self) {
            Ok(value) => {
                if !nested {
                    let finished = self.flush().and_then(|()| self.end_metadata_mutation());
                    if let Err(error) = finished {
                        let _ = self.flush();
                        return Err(error);
                    }
                }
                Ok(value)
            }
            Err(error) => {
                if !nested {
                    let _ = self.flush();
                }
                Err(error)
            }
        }
    }

    /// Takes the metadata needed to undo an allocation.
    ///
    /// # Errors
    /// Not writable, or the metadata cannot be read.
    pub fn capture_host_checkpoint(&mut self) -> Result<HostCheckpoint> {
        self.require_writable()?;
        let cluster_size = self.cluster_size();
        let l1_raw = self.read_exact_host(
            self.header.l1_table_offset,
            u64::from(self.header.l1_size) * 8,
        )?;
        let mut l2_blobs = Vec::new();
        for index in 0..self.l1_table.len() {
            let entry = self.l1_table[index];
            if entry == 0 {
                continue;
            }
            let l2_offset = entry & OFFSET_MASK;
            if l2_offset == 0 {
                continue;
            }
            l2_blobs.push((l2_offset, self.read_exact_host(l2_offset, cluster_size)?));
        }

        let refcount_bytes = u64::from(self.header.refcount_table_clusters) * cluster_size;
        let refcount_raw =
            self.read_exact_host(self.header.refcount_table_offset, refcount_bytes)?;
        let mut block_blobs = Vec::new();
        let mut seen = HashSet::new();
        for entry in refcount_raw.as_chunks::<8>().0 {
            let block_offset = be_u64(entry, 0) & OFFSET_MASK;
            if block_offset == 0 || seen.contains(&block_offset) {
                continue;
            }
            if block_offset + cluster_size > self.host_size {
                continue;
            }
            seen.insert(block_offset);
            block_blobs.push((
                block_offset,
                self.read_exact_host(block_offset, cluster_size)?,
            ));
        }

        Ok(HostCheckpoint {
            host_size: self.host_size,
            incompatible_features: self.header.incompatible_features,
            l1_table_offset: self.header.l1_table_offset,
            l1_raw,
            l2_blobs,
            refcount_table_offset: self.header.refcount_table_offset,
            refcount_table_clusters: self.header.refcount_table_clusters,
            refcount_table_raw: refcount_raw,
            refcount_block_blobs: block_blobs,
        })
    }

    /// Puts the metadata back and cuts the file to its old size: undoes a
    /// failed allocation.
    ///
    /// # Errors
    /// Not writable, or I/O.
    pub fn restore_host_checkpoint(&mut self, checkpoint: &HostCheckpoint) -> Result<()> {
        self.require_writable()?;
        self.file.set_len(checkpoint.host_size)?;
        self.host_size = checkpoint.host_size;

        self.write_exact_host(
            REFCOUNT_TABLE_OFFSET_FIELD,
            &checkpoint.refcount_table_offset.to_be_bytes(),
        )?;
        self.write_exact_host(
            REFCOUNT_TABLE_CLUSTERS_FIELD,
            &checkpoint.refcount_table_clusters.to_be_bytes(),
        )?;
        self.write_exact_host(
            checkpoint.refcount_table_offset,
            &checkpoint.refcount_table_raw,
        )?;
        for (offset, blob) in &checkpoint.refcount_block_blobs {
            self.write_exact_host(*offset, blob)?;
        }
        self.write_exact_host(checkpoint.l1_table_offset, &checkpoint.l1_raw)?;
        for (offset, blob) in &checkpoint.l2_blobs {
            self.write_exact_host(*offset, blob)?;
        }

        self.header = self.read_header()?;
        self.l1_table = self.read_l1_table()?;
        self.l2_cache.clear();
        self.refcount_table = self.read_refcount_table()?;
        self.metadata_dirty = false;
        let was_dirty = checkpoint.incompatible_features & INCOMPAT_DIRTY != 0;
        self.set_dirty_bit(was_dirty)?;
        if !was_dirty {
            self.set_dirty_bit(false)?;
        }
        self.flush()?;
        self.clusters_allocated = 0;
        self.host_bytes_grown = 0;
        Ok(())
    }

    fn write_payload_chunks(&mut self, offset: u64, payload: &[u8]) -> Result<()> {
        let cluster_size = self.cluster_size();
        let len = payload.len() as u64;
        let mut cursor = 0u64;
        while cursor < len {
            let guest_offset = offset + cursor;
            let guest_cluster = guest_offset / cluster_size;
            let in_cluster = guest_offset % cluster_size;
            let chunk = (len - cursor).min(cluster_size - in_cluster);
            let mapping = self.require_writable_mapping(guest_cluster)?;
            let host_offset = mapping.host_offset.ok_or_else(|| {
                write_error(format!("Guest cluster {guest_cluster} has no host offset"))
            })?;
            let start = usize_of(cursor)?;
            let end = usize_of(cursor + chunk)?;
            self.write_exact_host(host_offset + in_cluster, &payload[start..end])?;
            cursor += chunk;
        }
        Ok(())
    }

    fn require_writable(&self) -> Result<()> {
        if self.writable {
            Ok(())
        } else {
            Err(write_error("Block device not open for writing"))
        }
    }

    /// The mapping of a cluster that can be overwritten as it is.
    ///
    /// # Errors
    /// Compressed, unallocated or zero.
    pub fn require_writable_mapping(&mut self, guest_cluster: u64) -> Result<ClusterMapping> {
        if self.is_compressed_cluster(guest_cluster)? {
            return Err(unsupported(format!(
                "Guest cluster {guest_cluster} compressed: write not supported (use allocate=True)"
            )));
        }
        let mapping = self.map_cluster(guest_cluster)?;
        if !mapping.allocated || mapping.reads_as_zero {
            return Err(write_error(format!(
                "Guest cluster {guest_cluster} unallocated or zero: allocate-on-write not enabled (use allocate=True)"
            )));
        }
        if mapping.host_offset.is_none() {
            return Err(write_error(format!(
                "Guest cluster {guest_cluster} has no host offset"
            )));
        }
        Ok(mapping)
    }

    fn allocate_normal_cluster(
        &mut self,
        guest_cluster: u64,
        initial_data: &[u8],
    ) -> Result<ClusterMapping> {
        if initial_data.len() as u64 != self.cluster_size() {
            return Err(Error::Value(
                "initial_data must be exactly one cluster".into(),
            ));
        }
        self.ensure_l2_table(guest_cluster)?;
        let host_offset = self.alloc_host_clusters(1)?;
        self.write_exact_host(host_offset, initial_data)?;
        self.set_l2_entry(guest_cluster, OFLAG_COPIED | host_offset)?;
        self.clusters_allocated += 1;
        Ok(ClusterMapping {
            guest_cluster,
            guest_offset: guest_cluster * self.cluster_size(),
            host_offset: Some(host_offset),
            allocated: true,
            reads_as_zero: false,
        })
    }

    fn ensure_l2_table(&mut self, guest_cluster: u64) -> Result<()> {
        let entries_per_l2 = self.cluster_size() / 8;
        let l1_index = guest_cluster / entries_per_l2;
        let index = usize::try_from(l1_index).unwrap_or(usize::MAX);
        let Some(&l1_entry) = self.l1_table.get(index) else {
            return Err(format("L1 index beyond table"));
        };
        if l1_entry != 0 {
            return Ok(());
        }
        let l2_offset = self.alloc_host_clusters(1)?;
        let zeros = vec![0u8; usize_of(self.cluster_size())?];
        self.write_exact_host(l2_offset, &zeros)?;
        self.set_l1_entry(index, OFLAG_COPIED | l2_offset)
    }

    fn set_l1_entry(&mut self, index: usize, entry: u64) -> Result<()> {
        self.l1_table[index] = entry;
        let offset = self.header.l1_table_offset + index as u64 * 8;
        self.write_exact_host(offset, &entry.to_be_bytes())?;
        self.l2_cache.remove(index as u64);
        Ok(())
    }

    fn set_l2_entry(&mut self, guest_cluster: u64, entry: u64) -> Result<()> {
        let entries_per_l2 = self.cluster_size() / 8;
        let l1_index = guest_cluster / entries_per_l2;
        let l2_index = guest_cluster % entries_per_l2;
        let l1_entry = self.l1_table[usize_of(l1_index)?];
        if l1_entry == 0 {
            return Err(write_error(format!(
                "L2 table missing for guest cluster {guest_cluster}"
            )));
        }
        let l2_table_offset = l1_entry & OFFSET_MASK;
        self.write_exact_host(l2_table_offset + l2_index * 8, &entry.to_be_bytes())?;
        self.l2_cache.remove(l1_index);
        Ok(())
    }

    fn read_refcount_table(&mut self) -> Result<Vec<u64>> {
        let offset = self.header.refcount_table_offset;
        let clusters = self.header.refcount_table_clusters;
        if offset == 0 || clusters == 0 {
            return Err(format("Refcount table missing"));
        }
        let byte_count = u64::from(clusters) * self.cluster_size();
        if offset
            .checked_add(byte_count)
            .is_none_or(|end| end > self.host_size)
        {
            return Err(format("Truncated refcount table"));
        }
        let raw = self.read_exact_host(offset, byte_count)?;
        Ok(raw
            .as_chunks::<8>()
            .0
            .iter()
            .map(|entry| u64::from_be_bytes(*entry))
            .collect())
    }

    fn refcount_bits(&self) -> u64 {
        1u64 << self.header.refcount_order
    }

    fn refcount_block_entries(&self) -> u64 {
        self.cluster_size() * 8 / self.refcount_bits()
    }

    fn alloc_host_clusters(&mut self, count: u64) -> Result<u64> {
        self.align_host_size()?;
        let offset = self.host_size;
        self.append_raw_clusters(count)?;
        for index in 0..count {
            self.set_refcount(offset + index * self.cluster_size(), 1)?;
        }
        Ok(offset)
    }

    fn align_host_size(&mut self) -> Result<()> {
        let remainder = self.host_size % self.cluster_size();
        if remainder != 0 {
            self.append_raw_bytes(self.cluster_size() - remainder)?;
        }
        Ok(())
    }

    fn append_raw_clusters(&mut self, count: u64) -> Result<u64> {
        let offset = self.host_size;
        self.append_raw_bytes(count * self.cluster_size())?;
        Ok(offset)
    }

    fn append_raw_bytes(&mut self, size: u64) -> Result<()> {
        if size == 0 {
            return Ok(());
        }
        let zeros = vec![0u8; usize_of(size)?];
        self.file.write_at(self.host_size, &zeros)?;
        self.host_size += size;
        self.host_bytes_grown += size;
        Ok(())
    }

    fn set_refcount(&mut self, host_offset: u64, value: u64) -> Result<()> {
        if !host_offset.is_multiple_of(self.cluster_size()) {
            return Err(format(format!(
                "Unaligned refcount offset: 0x{host_offset:x}"
            )));
        }
        let bits = self.refcount_bits();
        if bits < 64 && value >= 1u64 << bits {
            return Err(write_error(format!("Invalid refcount value: {value}")));
        }
        let cluster_index = host_offset / self.cluster_size();
        let entries = self.refcount_block_entries();
        let table_index = cluster_index / entries;
        let block_index = cluster_index % entries;
        while table_index >= self.refcount_table.len() as u64 {
            self.grow_refcount_table()?;
        }
        let mut block_offset = self.refcount_table[usize_of(table_index)?] & OFFSET_MASK;
        if block_offset == 0 {
            block_offset = self.allocate_refcount_block(table_index)?;
        }
        self.write_refcount_entry(block_offset, block_index, value)
    }

    fn allocate_refcount_block(&mut self, table_index: u64) -> Result<u64> {
        let block_offset = self.append_raw_clusters(1)?;
        let zeros = vec![0u8; usize_of(self.cluster_size())?];
        self.write_exact_host(block_offset, &zeros)?;
        self.refcount_table[usize_of(table_index)?] = block_offset;
        let entry_offset = self.header.refcount_table_offset + table_index * 8;
        self.write_exact_host(entry_offset, &block_offset.to_be_bytes())?;

        // The block counts itself.
        let block_cluster = block_offset / self.cluster_size();
        let entries = self.refcount_block_entries();
        if block_cluster / entries == table_index {
            self.write_refcount_entry(block_offset, block_cluster % entries, 1)?;
        } else {
            self.set_refcount(block_offset, 1)?;
        }
        Ok(block_offset)
    }

    /// A refcount table one cluster longer, at the end of the file; the old
    /// table stays orphaned (as in 3.x).
    fn grow_refcount_table(&mut self) -> Result<()> {
        let cluster_size = self.cluster_size();
        let old_clusters = u64::from(self.header.refcount_table_clusters);
        let new_clusters = old_clusters + 1;
        let new_offset = self.append_raw_clusters(new_clusters)?;
        let old_raw = self.read_exact_host(
            self.header.refcount_table_offset,
            old_clusters * cluster_size,
        )?;
        self.write_exact_host(new_offset, &old_raw)?;
        let padding = vec![0u8; usize_of(cluster_size)?];
        self.write_exact_host(new_offset + old_raw.len() as u64, &padding)?;

        let new_clusters_field = u32::try_from(new_clusters)
            .map_err(|_| Error::Value("'I' format requires 0 <= number <= 4294967295".into()))?;
        self.write_exact_host(REFCOUNT_TABLE_OFFSET_FIELD, &new_offset.to_be_bytes())?;
        self.write_exact_host(
            REFCOUNT_TABLE_CLUSTERS_FIELD,
            &new_clusters_field.to_be_bytes(),
        )?;
        self.header = self.read_header()?;

        let new_entries = usize_of(new_clusters * (cluster_size / 8))?;
        if self.refcount_table.len() < new_entries {
            self.refcount_table.resize(new_entries, 0);
        }
        for index in 0..new_clusters {
            self.set_refcount(new_offset + index * cluster_size, 1)?;
        }
        Ok(())
    }

    fn write_refcount_entry(
        &mut self,
        block_offset: u64,
        block_index: u64,
        value: u64,
    ) -> Result<()> {
        // Narrowing is exact: set_refcount checked that `value` fits.
        #[allow(clippy::cast_possible_truncation)]
        let (data, offset) = match self.refcount_bits() {
            16 => (
                (value as u16).to_be_bytes().to_vec(),
                block_offset + block_index * 2,
            ),
            32 => (
                (value as u32).to_be_bytes().to_vec(),
                block_offset + block_index * 4,
            ),
            64 => (value.to_be_bytes().to_vec(), block_offset + block_index * 8),
            8 => (vec![value as u8], block_offset + block_index),
            _ => {
                return Err(unsupported(format!(
                    "refcount_order={} not supported for writing",
                    self.header.refcount_order
                )));
            }
        };
        self.write_exact_host(offset, &data)
    }

    fn begin_metadata_mutation(&mut self) -> Result<()> {
        if self.metadata_dirty {
            return Ok(());
        }
        self.set_dirty_bit(true)?;
        self.metadata_dirty = true;
        Ok(())
    }

    fn end_metadata_mutation(&mut self) -> Result<()> {
        if !self.metadata_dirty {
            return Ok(());
        }
        self.flush()?;
        self.set_dirty_bit(false)?;
        self.metadata_dirty = false;
        self.flush()
    }

    fn set_dirty_bit(&mut self, dirty: bool) -> Result<()> {
        if self.header.version < 3 {
            return Ok(());
        }
        let mut features = self.header.incompatible_features;
        if dirty {
            features |= INCOMPAT_DIRTY;
        } else {
            features &= !INCOMPAT_DIRTY;
        }
        self.write_exact_host(INCOMPATIBLE_FEATURES_FIELD, &features.to_be_bytes())?;
        self.header.incompatible_features = features;
        Ok(())
    }

    fn write_exact_host(&mut self, offset: u64, data: &[u8]) -> Result<()> {
        self.require_writable()?;
        let len = data.len() as u64;
        if offset > self.host_size {
            return Err(format("Write beyond end of host file"));
        }
        if len > self.host_size - offset {
            return Err(format(
                "Write beyond end of host file (extend first with allocate)",
            ));
        }
        self.file.write_at(offset, data)?;
        Ok(())
    }
}

impl<F: HostFile> BlockDevice for Qcow2<F> {
    fn size(&self) -> u64 {
        self.header.virtual_size
    }

    fn read_at(&mut self, offset: u64, len: u64) -> Result<Vec<u8>> {
        self.read_guest(offset, len)
    }
}
