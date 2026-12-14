//! Synthetic images for the tests: the small QCOW2 and FATX fixtures of the
//! `xemu_tools` tests, and a sparse Xbox disk with an E partition built
//! through the crate's own writer. Never a real xemu disk.

#![allow(dead_code)]

use std::io::Write as _;
use std::path::PathBuf;

use flate2::Compression;
use flate2::write::DeflateEncoder;
use jiff::Timestamp;
use ss_xemu::fatx::Region;
use ss_xemu::xbsv::{DataChunk, FatRun, GameBackup};
use ss_xemu::{BlockDevice, Qcow2};

pub const MAGIC: u32 = 0x5146_49FB;
pub const COPIED: u64 = 1 << 63;
pub const COMPRESSED: u64 = 1 << 62;
pub const ZERO: u64 = 1;

fn put_u16(image: &mut [u8], at: u64, value: u16) {
    let at = usize::try_from(at).expect("offset");
    image[at..at + 2].copy_from_slice(&value.to_be_bytes());
}

fn put_u32(image: &mut [u8], at: u64, value: u32) {
    let at = usize::try_from(at).expect("offset");
    image[at..at + 4].copy_from_slice(&value.to_be_bytes());
}

fn put_u64(image: &mut [u8], at: u64, value: u64) {
    let at = usize::try_from(at).expect("offset");
    image[at..at + 8].copy_from_slice(&value.to_be_bytes());
}

#[allow(clippy::too_many_arguments)]
fn write_header(
    image: &mut [u8],
    cluster_bits: u32,
    virtual_size: u64,
    l1_size: u32,
    l1_offset: u64,
    refcount_table_offset: u64,
    refcount_table_clusters: u32,
) {
    put_u32(image, 0, MAGIC);
    put_u32(image, 4, 3);
    put_u32(image, 20, cluster_bits);
    put_u64(image, 24, virtual_size);
    put_u32(image, 36, l1_size);
    put_u64(image, 40, l1_offset);
    put_u64(image, 48, refcount_table_offset);
    put_u32(image, 56, refcount_table_clusters);
    put_u32(image, 96, 4);
    put_u32(image, 100, 104);
}

/// `_make_synthetic_qcow2` of `xemu_tools`: 4 KiB clusters, guest 0 and 3
/// allocated, guest 1 unallocated, guest 2 zero, refcount table empty.
pub fn synthetic_qcow2() -> Vec<u8> {
    let cluster = 0x1000u64;
    let mut image = vec![0u8; 6 * 0x1000];
    let (l1, l2) = (cluster * 2, cluster * 3);
    write_header(&mut image, 12, cluster * 8, 1, l1, cluster, 1);
    put_u64(&mut image, l1, COPIED | l2);
    put_u64(&mut image, l2, COPIED | (cluster * 4));
    put_u64(&mut image, l2 + 16, ZERO);
    put_u64(&mut image, l2 + 24, COPIED | (cluster * 5));
    for (index, byte) in image[0x4000..0x5000].iter_mut().enumerate() {
        *byte = u8::try_from(index % 256).expect("byte");
    }
    image[0x5000..0x6000].fill(b'D');
    image
}

/// Raw deflate of `data`, as QCOW2 stores a compressed cluster.
pub fn deflate(data: &[u8]) -> Vec<u8> {
    let mut encoder = DeflateEncoder::new(Vec::new(), Compression::best());
    encoder.write_all(data).expect("deflate");
    encoder.finish().expect("deflate")
}

/// `_make_synthetic_qcow2_with_refcounts`: valid 16-bit refcounts, guest
/// 0 and 3 share one host cluster, 1 unallocated, 2 zero, 4 compressed
/// (`C` * 4096), L1[1] empty (guest 512 needs a new L2 table).
pub fn synthetic_qcow2_with_refcounts() -> Vec<u8> {
    let cluster = 0x1000u64;
    let host_clusters = 7u64;
    let mut image = vec![0u8; 7 * 0x1000];
    let (table, block, l1, l2) = (cluster, cluster * 2, cluster * 3, cluster * 4);
    let (data0, compressed_host) = (cluster * 5, cluster * 6);
    write_header(&mut image, 12, cluster * 513, 2, l1, table, 1);
    put_u64(&mut image, table, block);
    for index in 0..host_clusters {
        put_u16(&mut image, block + index * 2, 1);
    }
    put_u64(&mut image, l1, COPIED | l2);
    put_u64(&mut image, l2, COPIED | data0);
    put_u64(&mut image, l2 + 16, ZERO);
    put_u64(&mut image, l2 + 24, COPIED | data0);
    let compressed = deflate(&[b'C'; 0x1000]);
    let start = usize::try_from(compressed_host).expect("offset");
    image[start..start + compressed.len()].copy_from_slice(&compressed);
    let size_bits = 12 - 8;
    let csize_shift = 62 - size_bits;
    let sectors = (compressed.len() as u64).div_ceil(512);
    put_u64(
        &mut image,
        l2 + 32,
        COMPRESSED | (sectors.saturating_sub(1) << csize_shift) | compressed_host,
    );
    for (index, byte) in image[0x5000..0x6000].iter_mut().enumerate() {
        *byte = u8::try_from(index % 256).expect("byte");
    }
    image
}

/// A FATX directory entry, as `_make_dirent`.
pub fn dirent(name: &str, attributes: u8, first_cluster: u32, file_size: u32) -> Vec<u8> {
    let mut entry = vec![0u8; 0x40];
    let encoded: Vec<u8> = name
        .chars()
        .map(|c| u8::try_from(c).expect("latin-1"))
        .collect();
    entry[0] = u8::try_from(encoded.len()).expect("name length");
    entry[1] = attributes;
    entry[2..2 + encoded.len()].copy_from_slice(&encoded);
    entry[44..48].copy_from_slice(&first_cluster.to_le_bytes());
    entry[48..52].copy_from_slice(&file_size.to_le_bytes());
    entry
}

fn put_directory(data: &mut [u8], offset: usize, entries: &[Vec<u8>]) {
    for (index, entry) in entries.iter().enumerate() {
        let start = offset + index * 0x40;
        data[start..start + 0x40].copy_from_slice(entry);
    }
    data[offset + entries.len() * 0x40] = 0xFF;
}

/// `_make_synthetic_fatx`: a 128 KiB FATX16 volume with
/// `UDATA\45410083\SaveMeta.xbx` = `test`, clusters 1-4 used.
pub fn synthetic_fatx() -> Vec<u8> {
    let mut data = vec![0u8; 0x20000];
    data[0..4].copy_from_slice(b"FATX");
    data[4..8].copy_from_slice(&0x1234_5678u32.to_le_bytes());
    data[8..12].copy_from_slice(&0x20u32.to_le_bytes());
    data[12..16].copy_from_slice(&1u32.to_le_bytes());
    let fat = 0x1000;
    data[fat..fat + 2].copy_from_slice(&0xFFF8u16.to_le_bytes());
    for cluster in 1..=4 {
        data[fat + cluster * 2..fat + cluster * 2 + 2].copy_from_slice(&0xFFFFu16.to_le_bytes());
    }
    let file_area = 0x2000;
    put_directory(&mut data, file_area, &[dirent("UDATA", 0x10, 2, 0)]);
    put_directory(
        &mut data,
        file_area + 0x4000,
        &[dirent("45410083", 0x10, 3, 0)],
    );
    put_directory(
        &mut data,
        file_area + 0x8000,
        &[dirent("SaveMeta.xbx", 0x20, 4, 4)],
    );
    data[file_area + 0xC000..file_area + 0xC004].copy_from_slice(b"test");
    data
}

/// The region the FATX fixture lives in (the whole buffer).
pub fn fixture_region() -> Region {
    Region {
        name: "T",
        offset: 0,
        size: 0x20000,
        is_fatx: true,
    }
}

pub fn created_at() -> Timestamp {
    "2026-12-13T08:00:00Z".parse().expect("time")
}

/// An empty backup of title `4c410015` on partition E, to fill in.
pub fn empty_backup() -> GameBackup {
    GameBackup {
        title_id: "4c410015".into(),
        partition: b'E',
        source_path: PathBuf::from("toy"),
        source_sha256: String::new(),
        created_at: created_at(),
        fat_entry_size: 2,
        fatx_cluster_size: 0x4000,
        directory_entries: Vec::new(),
        fat_runs: Vec::new(),
        data_chunks: Vec::new(),
        qcow2_envelopes: Vec::new(),
        qcow2_cluster_size: 0,
        format_version: 7,
    }
}

/// `_make_toy_backup`: a title folder and one `SaveMeta.xbx` (`hello`) on
/// two FATX clusters of the fixture geometry.
pub fn toy_backup(first_cluster: u64) -> GameBackup {
    let cluster_size = 0x4000u64;
    let file_area = 0x2000u64;
    let dir_cluster = first_cluster;
    let file_cluster = first_cluster + 1;
    let title_dirent = dirent(
        "4c410015",
        0x10,
        u32::try_from(dir_cluster).expect("cluster"),
        0,
    );
    let save_dirent = dirent(
        "SaveMeta.xbx",
        0x20,
        u32::try_from(file_cluster).expect("cluster"),
        5,
    );
    let mut dir_payload = vec![0u8; 0x4000];
    dir_payload[0..64].copy_from_slice(&save_dirent);
    dir_payload[64] = 0xFF;
    let mut file_payload = vec![0u8; 0x4000];
    file_payload[0..5].copy_from_slice(b"hello");
    let mut fat_blob = 0xFFFFu16.to_le_bytes().to_vec();
    fat_blob.extend_from_slice(&0xFFFFu16.to_le_bytes());
    GameBackup {
        directory_entries: vec![
            (0x100, title_dirent),
            (file_area + (dir_cluster - 1) * cluster_size, save_dirent),
        ],
        fat_runs: vec![FatRun {
            first_cluster: dir_cluster,
            guest_offset: 0x1000 + dir_cluster * 2,
            blob: fat_blob,
        }],
        data_chunks: vec![
            DataChunk {
                cluster: dir_cluster,
                guest_offset: file_area + (dir_cluster - 1) * cluster_size,
                payload: dir_payload,
            },
            DataChunk {
                cluster: file_cluster,
                guest_offset: file_area + (file_cluster - 1) * cluster_size,
                payload: file_payload,
            },
        ],
        ..empty_backup()
    }
}

// --- A sparse Xbox disk with a real E partition -------------------------

/// Partition E of the retail layout.
pub const E_OFFSET: u64 = 0xABE8_0000;
pub const E_SIZE: u64 = 0x1_312D_6000;
/// FATX32, 16 KiB clusters: FAT at +0x1000, files at +0x133000.
pub const E_FAT: u64 = E_OFFSET + 0x1000;
pub const E_FILE_AREA: u64 = E_OFFSET + 0x13_3000;
pub const FATX_CLUSTER: u64 = 0x4000;
pub const END_OF_CHAIN: u32 = 0xFFFF_FFFF;

pub fn e_cluster_offset(cluster: u64) -> u64 {
    E_FILE_AREA + (cluster - 1) * FATX_CLUSTER
}

/// An empty QCOW2 v3 image: header, refcount table, one refcount block, L1.
pub fn empty_qcow2(cluster_bits: u32, virtual_size: u64) -> Vec<u8> {
    let cluster = 1u64 << cluster_bits;
    let l2_entries = cluster / 8;
    let l1_size = virtual_size.div_ceil(cluster).div_ceil(l2_entries);
    let l1_clusters = (l1_size * 8).div_ceil(cluster);
    let host_clusters = 3 + l1_clusters;
    let mut image = vec![0u8; usize::try_from(host_clusters * cluster).expect("size")];
    write_header(
        &mut image,
        cluster_bits,
        virtual_size,
        u32::try_from(l1_size).expect("l1"),
        cluster * 3,
        cluster,
        1,
    );
    put_u64(&mut image, cluster, cluster * 2);
    for index in 0..host_clusters {
        put_u16(&mut image, cluster * 2 + index * 2, 1);
    }
    image
}

/// One file of a title folder.
pub struct SaveFile {
    pub name: &'static str,
    pub data: Vec<u8>,
}

/// One title folder under `E:\UDATA`.
pub struct Title {
    pub id: &'static str,
    pub files: Vec<SaveFile>,
}

pub fn title(id: &'static str, files: &[(&'static str, &[u8])]) -> Title {
    Title {
        id,
        files: files
            .iter()
            .map(|&(name, data)| SaveFile {
                name,
                data: data.to_vec(),
            })
            .collect(),
    }
}

/// Builds a sparse Xbox disk (64 KiB QCOW2 clusters) with partition E
/// formatted and the given titles under `UDATA`, clusters handed out in
/// order from `first_free`. Returns the image bytes.
pub struct XboxDisk {
    pub image: Qcow2<Vec<u8>>,
    next_cluster: u64,
    udata_entries: Vec<Vec<u8>>,
}

impl XboxDisk {
    pub fn new() -> Self {
        Self::with_first_free(3)
    }

    /// Clusters 1 (root) and 2 (`UDATA`) are always used; titles start at
    /// `first_free`.
    pub fn with_first_free(first_free: u64) -> Self {
        let image = empty_qcow2(16, E_OFFSET + E_SIZE);
        let mut disk = Self {
            image: Qcow2::open_writable(image).expect("empty image"),
            next_cluster: first_free,
            udata_entries: Vec::new(),
        };
        let mut header = vec![0u8; 16];
        header[0..4].copy_from_slice(b"FATX");
        header[4..8].copy_from_slice(&0xCAFE_F00Du32.to_le_bytes());
        header[8..12].copy_from_slice(&32u32.to_le_bytes());
        header[12..16].copy_from_slice(&1u32.to_le_bytes());
        disk.write(E_OFFSET, &header);
        disk.fat(0, 0xFFFF_FFF8);
        disk.fat(1, END_OF_CHAIN);
        disk.fat(2, END_OF_CHAIN);
        disk.directory(1, &[dirent("UDATA", 0x10, 2, 0)]);
        disk.directory(2, &[]);
        disk
    }

    pub fn write(&mut self, offset: u64, data: &[u8]) {
        self.image.write_at(offset, data, true).expect("write");
    }

    pub fn fat(&mut self, cluster: u64, value: u32) {
        self.write(E_FAT + cluster * 4, &value.to_le_bytes());
    }

    fn directory(&mut self, cluster: u64, entries: &[Vec<u8>]) {
        let mut data = vec![0u8; usize::try_from(FATX_CLUSTER).expect("size")];
        put_directory(&mut data, 0, entries);
        self.write(e_cluster_offset(cluster), &data);
    }

    fn take_cluster(&mut self) -> u64 {
        let cluster = self.next_cluster;
        self.next_cluster += 1;
        cluster
    }

    /// Moves the next free cluster on (to leave a hole).
    pub fn skip_clusters(&mut self, count: u64) {
        self.next_cluster += count;
    }

    /// Adds a title folder with its files (each file in a chain of
    /// clusters) and rewrites the `UDATA` directory.
    pub fn add_title(&mut self, title: &Title) -> &mut Self {
        let dir_cluster = self.take_cluster();
        self.fat(dir_cluster, END_OF_CHAIN);
        let mut entries = Vec::new();
        for file in &title.files {
            let clusters = (file.data.len() as u64).div_ceil(FATX_CLUSTER).max(1);
            let first = self.next_cluster;
            for index in 0..clusters {
                let cluster = self.take_cluster();
                let next = if index + 1 == clusters {
                    END_OF_CHAIN
                } else {
                    u32::try_from(cluster + 1).expect("cluster")
                };
                self.fat(cluster, next);
                let start = usize::try_from(index * FATX_CLUSTER).expect("offset");
                let end =
                    (start + usize::try_from(FATX_CLUSTER).expect("size")).min(file.data.len());
                if start < end {
                    let chunk = file.data[start..end].to_vec();
                    self.write(e_cluster_offset(cluster), &chunk);
                }
            }
            entries.push(dirent(
                file.name,
                0x20,
                u32::try_from(first).expect("cluster"),
                u32::try_from(file.data.len()).expect("size"),
            ));
        }
        self.directory(dir_cluster, &entries);
        self.udata_entries.push(dirent(
            title.id,
            0x10,
            u32::try_from(dir_cluster).expect("cluster"),
            0,
        ));
        let udata = self.udata_entries.clone();
        self.directory(2, &udata);
        self
    }

    pub fn finish(self) -> Vec<u8> {
        self.image.into_inner()
    }
}

/// A guest read on a finished image.
pub fn read_guest(image: &[u8], offset: u64, len: u64) -> Vec<u8> {
    let mut device = Qcow2::open(image.to_vec()).expect("open");
    device.read_at(offset, len).expect("read")
}
