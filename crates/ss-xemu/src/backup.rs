//! Per-title backup: reads one title id folder of `E:\UDATA` and
//! everything inside, without copying the whole disk. Port of 3.x
//! `backup_title_id` and `backup_title_id_from_path`.

use std::collections::{BTreeSet, HashSet};
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

use jiff::Timestamp;
use sha2::{Digest, Sha256};

use crate::error::{Error, Result};
use crate::fatx::{DirectoryEntry, Volume};
use crate::host::HostFile;
use crate::qcow2::{BlockDevice, Qcow2};
use crate::xbsv::{DataChunk, Envelope, FatRun, GameBackup, XBSV_VERSION};

/// The area SaveState backs up (3.x default).
pub const BACKUP_AREAS: [&str; 1] = ["UDATA"];

/// Backs up `title_id` from an open image. `source_sha256` is the hash of
/// the image file (empty when unknown); `created_at` goes into the backup.
///
/// # Errors
/// Invalid title id, title not found, or the image cannot be read.
#[allow(clippy::too_many_lines)] // One 3.x function, kept step by step in its order.
pub fn backup_title<F: HostFile>(
    device: &mut Qcow2<F>,
    title_id: &str,
    source_path: &Path,
    created_at: Timestamp,
    source_sha256: impl FnOnce() -> Result<String>,
) -> Result<GameBackup> {
    let normalized = title_id.trim().to_lowercase();
    if normalized.chars().count() != 8 {
        return Err(Error::Backup(format!("Invalid Title ID: {title_id}")));
    }
    let partition = "E";
    let volume = Volume::open_partition(device, partition)?;
    let mut directory_entries: Vec<(u64, Vec<u8>)> = Vec::new();
    let mut seen_offsets = HashSet::new();
    let mut clusters = BTreeSet::new();
    let root = volume.header.root_dir_first_cluster;
    let mut found_any = false;

    let mut add_entry = |entries: &mut Vec<(u64, Vec<u8>)>, entry: &DirectoryEntry| {
        if seen_offsets.insert(entry.guest_offset) {
            entries.push((entry.guest_offset, entry.raw.clone()));
        }
    };

    for area in BACKUP_AREAS {
        let Some(area_entry) = volume.find_child(device, root, area)? else {
            continue;
        };
        if !area_entry.is_directory() {
            continue;
        }
        let mut game = volume.find_child(device, area_entry.first_cluster, &normalized)?;
        if game.is_none() {
            // The folder name on disk may use upper case.
            game = volume.find_child(device, area_entry.first_cluster, title_id)?;
        }
        let Some(game) = game.filter(DirectoryEntry::is_directory) else {
            continue;
        };
        found_any = true;
        add_entry(&mut directory_entries, &game);
        clusters.extend(volume.get_chain(device, game.first_cluster)?);
        let base = format!("{}\\{normalized}", area.to_uppercase());
        volume.walk(
            device,
            Some(game.first_cluster),
            &base,
            32,
            &mut |device, item| {
                add_entry(&mut directory_entries, &item.entry);
                if item.entry.first_cluster > 0 {
                    clusters.extend(volume.get_chain(device, item.entry.first_cluster)?);
                }
                Ok(())
            },
        )?;
    }

    if !found_any {
        return Err(Error::Backup(format!(
            "Title ID {normalized} not found in {partition}:\\{}",
            BACKUP_AREAS.join("/")
        )));
    }
    if clusters.is_empty() {
        return Err(Error::Backup(format!("No data clusters for {normalized}")));
    }

    let sorted: Vec<u64> = clusters.into_iter().collect();
    let fat_runs = build_fat_runs(&volume, device, &sorted)?;
    let mut data_chunks = Vec::with_capacity(sorted.len());
    for &cluster in &sorted {
        data_chunks.push(DataChunk {
            cluster,
            guest_offset: volume.cluster_offset(cluster)?,
            payload: volume.read_cluster(device, cluster)?,
        });
    }

    let mut ranges: Vec<(u64, u64)> = Vec::new();
    ranges.extend(
        directory_entries
            .iter()
            .map(|(offset, raw)| (*offset, raw.len() as u64)),
    );
    ranges.extend(
        fat_runs
            .iter()
            .map(|run| (run.guest_offset, run.blob.len() as u64)),
    );
    ranges.extend(
        data_chunks
            .iter()
            .map(|chunk| (chunk.guest_offset, chunk.payload.len() as u64)),
    );
    let qcow2_cluster_size = device.cluster_size();
    let qcow2_envelopes = collect_envelopes(device, &ranges, qcow2_cluster_size)?;

    let fat_entry_size = u32::try_from(volume.header.fat_entry_size).unwrap_or(4);
    let fatx_cluster_size = u32::try_from(volume.header.cluster_size).unwrap_or(u32::MAX);
    Ok(GameBackup {
        title_id: normalized,
        partition: b'E',
        source_path: source_path.to_path_buf(),
        source_sha256: source_sha256()?,
        created_at,
        fat_entry_size,
        fatx_cluster_size,
        directory_entries,
        fat_runs,
        data_chunks,
        qcow2_envelopes,
        qcow2_cluster_size: u32::try_from(qcow2_cluster_size).unwrap_or(u32::MAX),
        format_version: XBSV_VERSION,
    })
}

/// Opens the image read-only and backs up `title_id`; the image hash goes
/// into the backup, as in 3.x.
///
/// # Errors
/// See [`backup_title`], plus opening or hashing the file.
pub fn backup_title_from_path(
    path: &Path,
    title_id: &str,
    created_at: Timestamp,
) -> Result<GameBackup> {
    let file = File::open(path)?;
    let mut device = Qcow2::open(file)?;
    backup_title(&mut device, title_id, path, created_at, || {
        if path.is_file() {
            Ok(sha256_file(path)?)
        } else {
            Ok(String::new())
        }
    })
}

/// Lowercase hex SHA-256 of a file, read in 1 MiB pieces.
///
/// # Errors
/// The file cannot be read.
pub fn sha256_file(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 1024 * 1024];
    loop {
        let read = match file.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        };
        hasher.update(&buffer[..read]);
    }
    Ok(crate::xbsv::hex(&hasher.finalize()))
}

/// Whole QCOW2 clusters touched by the backed-up ranges, lowest first.
fn collect_envelopes(
    device: &mut dyn BlockDevice,
    ranges: &[(u64, u64)],
    cluster_size: u64,
) -> Result<Vec<Envelope>> {
    let mut touched = BTreeSet::new();
    for &(offset, size) in ranges {
        if size == 0 {
            continue;
        }
        let start = offset / cluster_size;
        let end = (offset + size - 1) / cluster_size;
        touched.extend(start..=end);
    }
    let mut envelopes = Vec::with_capacity(touched.len());
    for guest_cluster in touched {
        let payload = device.read_at(guest_cluster * cluster_size, cluster_size)?;
        if payload.len() as u64 != cluster_size {
            return Err(Error::Backup(format!(
                "Incomplete QCOW2 envelope read for cluster {guest_cluster}"
            )));
        }
        envelopes.push(Envelope {
            guest_cluster,
            payload,
        });
    }
    Ok(envelopes)
}

/// FAT runs of consecutive clusters, with their current FAT values.
fn build_fat_runs(
    volume: &Volume,
    device: &mut dyn BlockDevice,
    clusters: &[u64],
) -> Result<Vec<FatRun>> {
    let mut runs = Vec::new();
    let Some(&first) = clusters.first() else {
        return Ok(runs);
    };
    let entry_size = volume.header.fat_entry_size;
    let mut run_start = first;
    let mut previous = first;
    let mut values = vec![volume.read_fat_entry(device, first)?];
    let flush = |runs: &mut Vec<FatRun>, start: u64, values: &[u64]| {
        let size = usize::try_from(entry_size).unwrap_or(4);
        let blob = values
            .iter()
            .flat_map(|value| value.to_le_bytes()[..size].to_vec())
            .collect();
        runs.push(FatRun {
            first_cluster: start,
            guest_offset: volume.header.fat_offset + start * entry_size,
            blob,
        });
    };
    for &cluster in &clusters[1..] {
        if cluster == previous + 1 {
            values.push(volume.read_fat_entry(device, cluster)?);
            previous = cluster;
            continue;
        }
        flush(&mut runs, run_start, &values);
        run_start = cluster;
        previous = cluster;
        values = vec![volume.read_fat_entry(device, cluster)?];
    }
    flush(&mut runs, run_start, &values);
    Ok(runs)
}
