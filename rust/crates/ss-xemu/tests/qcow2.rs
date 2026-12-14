//! QCOW2 reading and writing on the small `xemu_tools` fixtures.

mod common;

use common::{
    COMPRESSED, COPIED, MAGIC, empty_qcow2, synthetic_qcow2, synthetic_qcow2_with_refcounts,
};
use ss_xemu::{BlockDevice, Error, Qcow2};

fn pattern() -> Vec<u8> {
    (0..0x1000u32)
        .map(|index| u8::try_from(index % 256).expect("byte"))
        .collect()
}

#[test]
fn reads_the_header() {
    let device = Qcow2::open(synthetic_qcow2()).unwrap();
    assert_eq!(device.header().l1_size, 1);
    assert_eq!(device.header().l1_table_offset, 0x2000);
    assert_eq!(device.cluster_size(), 0x1000);
}

#[test]
fn maps_allocated_unallocated_and_zero_clusters() {
    let mut device = Qcow2::open(synthetic_qcow2()).unwrap();
    assert_eq!(device.map_cluster(0).unwrap().host_offset, Some(0x4000));
    assert_eq!(device.map_cluster(1).unwrap().host_offset, None);
    assert!(device.map_cluster(2).unwrap().reads_as_zero);
    assert_eq!(device.map_cluster(3).unwrap().host_offset, Some(0x5000));
    assert_eq!(device.read_at(0x1000, 16).unwrap(), vec![0; 16]);
    assert_eq!(device.read_at(0x2000, 16).unwrap(), vec![0; 16]);
    assert_eq!(device.read_at(0x3000, 16).unwrap(), vec![b'D'; 16]);
}

#[test]
fn a_read_crosses_a_cluster_boundary() {
    let mut device = Qcow2::open(synthetic_qcow2()).unwrap();
    let mut expected = pattern()[0x1000 - 6..].to_vec();
    expected.extend([0; 6]);
    assert_eq!(device.read_at(0x1000 - 6, 12).unwrap(), expected);
}

#[test]
fn reads_out_of_range_are_refused() {
    let mut device = Qcow2::open(synthetic_qcow2()).unwrap();
    let size = device.size();
    assert!(matches!(device.read_at(size, 1), Err(Error::Value(_))));
    assert!(matches!(device.read_at(u64::MAX, 2), Err(Error::Value(_))));
    let count = device.cluster_count();
    assert!(matches!(device.read_cluster(count), Err(Error::Value(_))));
}

#[test]
fn opening_read_only_never_changes_the_bytes() {
    let image = synthetic_qcow2();
    let mut device = Qcow2::open(image.clone()).unwrap();
    assert_eq!(device.read_at(0, 64).unwrap(), pattern()[..64]);
    assert!(device.write_at(0, b"X", false).is_err());
    assert_eq!(device.into_inner(), image);
}

#[test]
fn a_wrong_magic_is_refused() {
    assert!(matches!(
        Qcow2::open(vec![0u8; 0x1000]),
        Err(Error::Qcow2Format(_))
    ));
}

#[test]
fn a_zero_flag_in_version_2_is_a_format_error() {
    let mut image = synthetic_qcow2();
    image[4..8].copy_from_slice(&2u32.to_be_bytes());
    let mut device = Qcow2::open(image).unwrap();
    assert!(matches!(
        device.read_at(0x2000, 1),
        Err(Error::Qcow2Format(_))
    ));
}

#[test]
fn overwrites_an_allocated_cluster() {
    let mut device = Qcow2::open_writable(synthetic_qcow2()).unwrap();
    device.write_at(0, b"HELLO", false).unwrap();
    device.flush().unwrap();
    assert_eq!(device.read_at(0, 5).unwrap(), b"HELLO");
    assert_eq!(device.read_at(5, 1).unwrap(), [5]);
}

#[test]
fn without_allocation_unallocated_and_zero_clusters_are_refused() {
    let mut device = Qcow2::open_writable(synthetic_qcow2()).unwrap();
    assert!(matches!(
        device.write_at(0x1000, b"X", false),
        Err(Error::Qcow2Write(_))
    ));
    assert!(matches!(
        device.write_at(0x2000, b"Y", false),
        Err(Error::Qcow2Write(_))
    ));
}

#[test]
fn a_write_touches_only_its_host_cluster() {
    let before = synthetic_qcow2();
    let mut device = Qcow2::open_writable(before.clone()).unwrap();
    device.write_at(0x3000, b"ZZZZ", false).unwrap();
    let after = device.into_inner();
    assert_eq!(before[..0x5000], after[..0x5000]);
    assert_eq!(&after[0x5000..0x5004], b"ZZZZ");
    assert_eq!(before[0x5004..], after[0x5004..]);
}

#[test]
fn allocates_an_unallocated_cluster() {
    let mut device = Qcow2::open_writable(synthetic_qcow2_with_refcounts()).unwrap();
    assert!(matches!(
        device.write_at(0x1000, b"NEW1", false),
        Err(Error::Qcow2Write(_))
    ));
    device.write_at(0x1000, b"NEW1", true).unwrap();
    assert_eq!(device.read_at(0x1000, 4).unwrap(), b"NEW1");
    assert!(device.clusters_allocated() >= 1);
    assert!(!device.header().is_dirty());
}

#[test]
fn allocates_a_zero_cluster() {
    let mut device = Qcow2::open_writable(synthetic_qcow2_with_refcounts()).unwrap();
    assert!(device.map_cluster(2).unwrap().reads_as_zero);
    device.write_at(0x2000, b"ZERO", true).unwrap();
    let mapping = device.map_cluster(2).unwrap();
    assert!(mapping.allocated);
    assert!(!mapping.reads_as_zero);
    assert_eq!(device.read_at(0x2000, 4).unwrap(), b"ZERO");
}

#[test]
fn a_compressed_cluster_is_rewritten_uncompressed() {
    let mut device = Qcow2::open_writable(synthetic_qcow2_with_refcounts()).unwrap();
    assert!(device.is_compressed_cluster(4).unwrap());
    // As 3.x: a plain read refuses a compressed cluster, the content
    // read decompresses it.
    assert!(matches!(
        device.read_at(0x4000, 8),
        Err(Error::Qcow2Unsupported(_))
    ));
    assert_eq!(device.read_cluster_content(4).unwrap(), vec![b'C'; 0x1000]);
    device.write_at(0x4000, b"UNC!", true).unwrap();
    assert!(!device.is_compressed_cluster(4).unwrap());
    assert_eq!(device.read_at(0x4000, 8).unwrap(), b"UNC!CCCC");
}

#[test]
fn allocation_creates_a_missing_l2_table() {
    let offset = 512 * 0x1000;
    let mut device = Qcow2::open_writable(synthetic_qcow2_with_refcounts()).unwrap();
    assert_eq!(device.raw_l2_entry(512).unwrap(), 0);
    device.write_at(offset, b"L2OK", true).unwrap();
    assert_eq!(device.read_at(offset, 4).unwrap(), b"L2OK");
    assert_ne!(device.l1_table()[1], 0);
}

#[test]
fn a_checkpoint_undoes_an_allocation() {
    let before = synthetic_qcow2();
    let mut device = Qcow2::open_writable(before.clone()).unwrap();
    let checkpoint = device.capture_host_checkpoint().unwrap();
    device.write_at(0x1000, b"NEWDATA!!", true).unwrap();
    assert!(device.host_bytes_grown() > 0);
    device.restore_host_checkpoint(&checkpoint).unwrap();
    assert!(!device.header().is_dirty());
    assert_eq!(device.read_at(0x1000, 8).unwrap(), vec![0; 8]);
    assert_eq!(device.into_inner().len(), before.len());
}

#[test]
fn a_dirty_image_is_refused_for_writing_but_still_read() {
    let mut image = synthetic_qcow2_with_refcounts();
    image[72..80].copy_from_slice(&1u64.to_be_bytes());
    let error = Qcow2::open_writable(image.clone()).unwrap_err();
    assert_eq!(error.to_string(), "QCOW2 has dirty bit: write rejected");
    let mut device = Qcow2::open(image).unwrap();
    assert_eq!(device.read_at(0, 4).unwrap(), [0, 1, 2, 3]);
}

#[test]
fn the_refcount_table_grows_when_it_is_full() {
    // 512-byte clusters, 64-bit refcounts: one block covers 64 clusters
    // and the table (one cluster) 64 blocks = 4096 clusters = 2 MiB.
    let mut image = empty_qcow2(9, 8 << 20);
    image[96..100].copy_from_slice(&6u32.to_be_bytes());
    // Rewrite the refcounts for 64-bit entries.
    let block = 2 * 512;
    image[block..block + 512].fill(0);
    let host_clusters = image.len() / 512;
    for index in 0..host_clusters {
        image[block + index * 8..block + index * 8 + 8].copy_from_slice(&1u64.to_be_bytes());
    }
    let mut device = Qcow2::open_writable(image).unwrap();
    let old_table = device.header().refcount_table_offset;
    let data = vec![0xA5; 512];
    let mut offset = 0;
    while device.host_size() < (2 << 20) + 0x1_0000 {
        device.write_at(offset, &data, true).unwrap();
        offset += 512;
    }
    assert_ne!(device.header().refcount_table_offset, old_table);
    assert!(device.header().refcount_table_clusters > 1);
    // Everything written is still there, and the image opens again.
    let image = device.into_inner();
    let mut device = Qcow2::open_writable(image).unwrap();
    assert_eq!(device.read_at(0, 512).unwrap(), data);
    assert_eq!(device.read_at(offset - 512, 512).unwrap(), data);
}

#[test]
fn refcount_orders_below_8_bits_are_not_written() {
    let mut image = synthetic_qcow2_with_refcounts();
    image[96..100].copy_from_slice(&2u32.to_be_bytes());
    let mut device = Qcow2::open_writable(image).unwrap();
    let error = device.write_at(0x1000, b"X", true).unwrap_err();
    assert!(matches!(error, Error::Qcow2Unsupported(_)), "{error}");
    assert_eq!(
        error.to_string(),
        "refcount_order=2 not supported for writing"
    );
}

#[test]
fn compressed_clusters_with_a_zlib_header_are_read_too() {
    let mut image = synthetic_qcow2_with_refcounts();
    let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
    std::io::Write::write_all(&mut encoder, &[b'Z'; 0x1000]).unwrap();
    let zlib = encoder.finish().unwrap();
    image[0x6000..0x7000].fill(0);
    image[0x6000..0x6000 + zlib.len()].copy_from_slice(&zlib);
    let entry = COMPRESSED | 0x6000;
    image[0x4000 + 32..0x4000 + 40].copy_from_slice(&entry.to_be_bytes());
    let mut device = Qcow2::open(image).unwrap();
    assert_eq!(device.read_cluster_content(4).unwrap(), vec![b'Z'; 0x1000]);
}

#[test]
fn a_garbage_compressed_cluster_is_an_error_not_a_panic() {
    let mut image = synthetic_qcow2_with_refcounts();
    image[0x6000..0x7000].fill(0xFF);
    let mut device = Qcow2::open(image).unwrap();
    assert!(device.read_cluster_content(4).is_err());
}

#[test]
fn an_l2_entry_past_the_file_is_an_error() {
    let mut image = synthetic_qcow2_with_refcounts();
    let entry = COPIED | 0x10_0000;
    image[0x4000 + 8..0x4000 + 16].copy_from_slice(&entry.to_be_bytes());
    let mut device = Qcow2::open(image).unwrap();
    assert!(device.read_at(0x1000, 4).is_err());
}

#[test]
fn the_magic_constant_is_qfi() {
    assert_eq!(&MAGIC.to_be_bytes(), b"QFI\xFB");
}
